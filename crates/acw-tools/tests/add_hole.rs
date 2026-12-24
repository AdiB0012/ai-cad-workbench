//! ACW-56 (F-503, F-501, AD-04, AD-13): `add_hole` on the command path.
//! The call names the kind and the size; the core takes the numbers from
//! the part's fit table in `targets.lock` and returns them as the
//! measurements, with `FIT_UNCALIBRATED` while the table is a default.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, ProjectState, Transactions};
use acw_tools::edit::to_input;
use acw_tools::{
    CommandPath, Confirmation, Context, CoreExecutor, Envelope, ErrorCode, Geometry, MemoryLog,
    Phase, Registry, Request, Sinks, ToolError, Unchecked,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-22T10:00:00Z";

/// A stand-in for the worker. An extrude of a sketch makes a body of 100
/// mm² times its distance and names `<id>.start`, `<id>.end` and
/// `<id>.side[<entity>]`. A hole takes 1 mm³ per point and names
/// `<id>[<point>].wall` for each, with `.floor` when it is blind, `.nut`
/// for a captive nut, and `.seat` and `.opening` for a bearing seat. A
/// pattern or a mirror names `<id>.face` and changes nothing.
struct Kernel;

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let mut points: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut volume: Option<f64> = None;
        let mut made = Vec::new();
        for feature in request["features"].as_array().unwrap() {
            let id = feature["id"].as_str().unwrap();
            let mut names = Vec::new();
            match feature["type"].as_str().unwrap() {
                "sketch" => {
                    let entities = feature["entities"].as_array().unwrap();
                    let ids = |only_points: bool| {
                        entities
                            .iter()
                            .filter(|e| !only_points || e.get("point").is_some())
                            .map(|e| e["id"].as_str().unwrap().to_string())
                            .collect::<Vec<_>>()
                    };
                    points.insert(format!("{id}#points"), ids(true));
                    points.insert(id.to_string(), ids(false));
                }
                "extrude" => {
                    *volume.get_or_insert(0.0) += 100.0 * feature["distance_mm"].as_f64().unwrap();
                    names.push(format!("{id}.start"));
                    names.push(format!("{id}.end"));
                    for entity in &points[feature["profile"].as_str().unwrap()] {
                        names.push(format!("{id}.side[{entity}]"));
                    }
                }
                "hole" => {
                    let at: Vec<String> = match feature.get("points") {
                        Some(list) => list
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|p| p["id"].as_str().unwrap().to_string())
                            .collect(),
                        None => points[&format!("{}#points", feature["sketch"].as_str().unwrap())]
                            .clone(),
                    };
                    for p in &at {
                        *volume.get_or_insert(0.0) -= 1.0;
                        names.push(format!("{id}[{p}].wall"));
                        match feature["kind"].as_str().unwrap() {
                            "captive_nut" => names.push(format!("{id}[{p}].nut")),
                            "bearing_seat" => {
                                names.push(format!("{id}[{p}].seat"));
                                names.push(format!("{id}[{p}].opening"));
                            }
                            _ if feature["through"] == false => {
                                names.push(format!("{id}[{p}].floor"));
                            }
                            _ => {}
                        }
                    }
                }
                "pattern" | "mirror" => names.push(format!("{id}.face")),
                other => panic!("the stand-in builds no {other}"),
            }
            made.push(json!({ "id": id, "faces_made": names }));
        }
        let bodies = match volume {
            Some(v) => json!({ "main": { "volume_mm3": v, "bbox_mm": {
                "min": [0.0, 0.0, 0.0], "max": [60.0, 40.0, 10.0], "size": [60.0, 40.0, 10.0] } } }),
            None => json!({}),
        };
        Ok(json!({ "part": request["part"], "bodies": bodies, "features": made, "references": [] }))
    }

    fn query(&mut self, _: &Value) -> Result<Value, ToolError> {
        Err(ToolError::denied("the stand-in answers no query"))
    }
}

fn request<'a>(
    tool: &'a str,
    input: &'a Value,
    confirmation: Option<&'a Confirmation>,
) -> Request<'a> {
    Request {
        tool,
        input,
        confirmation,
        at: AT,
    }
}

fn hand(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    // The user's own click, where the tool asks for one.
    let confirmation = path
        .registry()
        .check(&Context::user(), tool, &input)
        .ok()
        .map(|checked| Confirmation::user_clicked(&checked));
    let based_on = path.transactions().revision();
    path.hand(
        request(tool, &input, confirmation.as_ref()),
        tool,
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    )
}

fn ok(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let envelope = hand(path, tool, input);
    assert!(envelope.ok, "{tool}: {envelope:?}");
    envelope
}

/// An empty part `plate`, made for PLA on a P1S when `target` says so.
/// With `calibrated`, its fit table is one measured on the user's printer,
/// with a hole shrink of 0.1 mm per side.
fn state(target: bool, calibrated: bool) -> ProjectState {
    let mut state = ProjectState::new();
    state
        .apply(&ChangeSet::default().set_part(
            "plate",
            json!({ "schema_version": 1, "part": "plate", "bodies": [], "features": [] }),
        ))
        .unwrap();
    if !target {
        return state;
    }
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Unchecked),
        Transactions::new(state, 0),
    );
    ok(
        &mut path,
        "set_target",
        json!({ "printer": "bambu-lab-p1s", "material": "pla" }),
    );
    let mut state = path.transactions().state().clone();
    if calibrated {
        let name = state.default_target().unwrap().to_string();
        let mut pinned = state.target(&name).unwrap().clone();
        pinned["fit_table"]["calibration"] = json!("calibrated");
        pinned["fit_table"]["hole_shrink_mm"] = json!(0.1);
        state
            .apply(&ChangeSet::default().set_target(&name, pinned))
            .unwrap();
    }
    state
}

/// A 60 x 40 x 10 mm plate with a sketch `marks` of two points on its top.
fn plate(target: bool, calibrated: bool) -> CommandPath {
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Kernel),
        Transactions::new(state(target, calibrated), 1),
    );
    let line = |e: &str, a: [f64; 2], b: [f64; 2]| json!({ "id": e, "line": { "from_mm": a, "to_mm": b } });
    ok(
        &mut path,
        "add_sketch",
        json!({
            "part": "plate", "id": "outline", "intent": "The plate's outline", "on": { "plane": "XY" },
            "entities": [
                line("e_front", [0.0, 0.0], [60.0, 0.0]),
                line("e_right", [60.0, 0.0], [60.0, 40.0]),
                line("e_back", [60.0, 40.0], [0.0, 40.0]),
                line("e_left", [0.0, 40.0], [0.0, 0.0]),
            ]
        }),
    );
    ok(
        &mut path,
        "add_extrude",
        json!({ "part": "plate", "id": "plate", "intent": "The plate", "profile": "outline",
                "distance_mm": 10, "operation": "new" }),
    );
    ok(
        &mut path,
        "add_sketch",
        json!({
            "part": "plate", "id": "marks", "intent": "Where the bearings go",
            "on": { "face": "plate.end" },
            "entities": [
                { "id": "left", "point": { "at_mm": [15, 20] } },
                { "id": "right", "point": { "at_mm": [45, 20] } }
            ]
        }),
    );
    path
}

/// An `add_hole` call on the plate's top at points `a` and `b`, with
/// `fields` on top.
fn hole(id: &str, fields: Value) -> Value {
    let mut input = json!({
        "part": "plate", "id": id, "intent": format!("The {id}"), "on": { "face": "plate.end" },
        "at": [{ "id": "a", "at_mm": [10, 10] }, { "id": "b", "at_mm": [50, 10] }]
    });
    for (key, value) in fields.as_object().unwrap() {
        input[key] = value.clone();
    }
    input
}

fn written(path: &CommandPath, id: &str) -> Value {
    path.transactions().state().part("plate").unwrap()["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == id)
        .unwrap()
        .clone()
}

#[test]
fn a_heat_insert_takes_its_numbers_from_the_pinned_fit_table() {
    let mut path = plate(true, false);
    let made = ok(
        &mut path,
        "add_hole",
        hole("inserts", json!({ "kind": "heat_insert", "size": "M3" })),
    );
    // M3 insert (M3x5.7): maker's hole 4.0 mm plus twice P1S PLA's hole
    // shrink at 4 mm (0.202 mm), as deep as the maker's hole, 6.7 mm.
    assert_eq!(made.measure["hole_d_mm"], json!(4.404));
    assert_eq!(made.measure["hole_depth_mm"], json!(6.7));
    assert_eq!(
        made.measure["fit_source"],
        json!("default:bambu-lab-p1s/pla")
    );
    assert_eq!(made.measure["holes"], json!(["a", "b"]));
    assert_eq!(made.measure["volume_change_mm3"], json!(-2.0));
    assert_eq!(
        made.measure["faces_made"],
        json!([
            "inserts[a].wall",
            "inserts[a].floor",
            "inserts[b].wall",
            "inserts[b].floor"
        ])
    );
    for key in ["nut_flats_mm", "nut_depth_mm", "opening_d_mm"] {
        assert!(made.measure.get(key).is_none(), "{key}");
    }
    // F-501: a default table is flagged.
    assert_eq!(made.warnings.len(), 1, "{:?}", made.warnings);
    let warning = &made.warnings[0];
    assert_eq!(warning.code, "FIT_UNCALIBRATED");
    assert_eq!(warning.part.as_deref(), Some("plate"));
    assert_eq!(warning.feature.as_deref(), Some("inserts"));

    // The graph keeps the kind and size, never the numbers (AD-04).
    assert_eq!(
        written(&path, "inserts"),
        json!({ "type": "hole", "id": "inserts", "intent": "feature.plate.inserts",
                "on": { "face": "plate.end" },
                "at": [{ "id": "a", "at": ["10 mm", "10 mm"] }, { "id": "b", "at": ["50 mm", "10 mm"] }],
                "kind": "heat_insert", "size": "M3" })
    );
}

#[test]
fn a_calibrated_table_changes_the_numbers_and_drops_the_flag() {
    let mut path = plate(true, true);
    let made = ok(
        &mut path,
        "add_hole",
        hole("inserts", json!({ "kind": "heat_insert", "size": "M3" })),
    );
    assert_eq!(made.measure["hole_d_mm"], json!(4.217));
    assert_eq!(
        made.measure["fit_source"],
        json!("calibrated:bambu-lab-p1s/pla")
    );
    assert!(made.warnings.is_empty(), "{:?}", made.warnings);
}

#[test]
fn a_plain_hole_needs_no_target_and_gives_its_own_numbers() {
    let mut path = plate(false, false);
    let made = ok(
        &mut path,
        "add_hole",
        hole(
            "vents",
            json!({ "kind": "plain", "diameter_mm": 2.5, "depth_mm": 4 }),
        ),
    );
    assert_eq!(made.measure["hole_d_mm"], json!(2.5));
    assert_eq!(made.measure["hole_depth_mm"], json!(4.0));
    assert_eq!(made.measure["fit_source"], json!("input"));
    assert!(made.warnings.is_empty(), "{:?}", made.warnings);

    let through = ok(
        &mut path,
        "add_hole",
        hole(
            "drain",
            json!({ "kind": "plain", "diameter_mm": 2, "depth_mm": "through" }),
        ),
    );
    assert!(through.measure.get("hole_depth_mm").is_none());
    assert_eq!(written(&path, "drain")["depth"], json!("through"));
}

#[test]
fn a_captive_nut_reports_its_pocket_and_a_clearance_hole_goes_through() {
    let mut path = plate(true, false);
    let nut = ok(
        &mut path,
        "add_hole",
        hole("nuts", json!({ "kind": "captive_nut", "size": "M3" })),
    );
    // Clearance hole 3 + 2 x 0.4; pocket across flats 5.5 + 2 x 0.19,
    // the hole shrink at 5.5 mm, as deep as an ISO 4032 M3 nut, 2.4 mm.
    assert_eq!(nut.measure["hole_d_mm"], json!(3.8));
    assert!(nut.measure.get("hole_depth_mm").is_none());
    assert_eq!(nut.measure["nut_flats_mm"], json!(5.88));
    assert_eq!(nut.measure["nut_depth_mm"], json!(2.4));
    assert_eq!(nut.warnings[0].code, "FIT_UNCALIBRATED");

    let clearance = ok(
        &mut path,
        "add_hole",
        hole(
            "screws",
            json!({ "kind": "clearance", "size": "M3",
                    "at": [{ "id": "c", "at_mm": [30, 30] }] }),
        ),
    );
    assert_eq!(clearance.measure["hole_d_mm"], json!(3.8));
    assert!(clearance.measure.get("hole_depth_mm").is_none());
    assert_eq!(clearance.measure["holes"], json!(["c"]));
}

#[test]
fn a_bearing_seat_at_a_sketch_s_points_reports_its_opening() {
    let mut path = plate(true, false);
    let seat = ok(
        &mut path,
        "add_hole",
        json!({ "part": "plate", "id": "seats", "intent": "Seats for the axle bearings",
                "on": { "face": "plate.end" }, "at": { "sketch": "marks" },
                "kind": "bearing_seat", "size": "608ZZ" }),
    );
    // 608: outer 22 + 2 x (0.088 hole shrink at 22 mm - 0.05 press), as
    // deep as it is wide (7 mm), the opening at the shoulder's middle,
    // 19.6, plus 2 x 0.088.
    assert_eq!(seat.measure["hole_d_mm"], json!(22.076));
    assert_eq!(seat.measure["hole_depth_mm"], json!(7.0));
    assert_eq!(seat.measure["opening_d_mm"], json!(19.776));
    assert_eq!(seat.measure["holes"], json!(["left", "right"]));
    assert_eq!(
        seat.measure["faces_made"],
        json!([
            "seats[left].wall",
            "seats[left].seat",
            "seats[left].opening",
            "seats[right].wall",
            "seats[right].seat",
            "seats[right].opening"
        ])
    );
}

#[test]
fn a_hole_by_kind_without_a_target_is_refused_before_the_model_changes() {
    let mut path = plate(false, false);
    let refused = hand(
        &mut path,
        "add_hole",
        hole("inserts", json!({ "kind": "heat_insert", "size": "M3" })),
    );
    let err = refused.error.unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert!(err.message.contains("fit table"), "{}", err.message);
    assert!(err.message.contains("set_target"), "{}", err.message);
    assert!(
        path.transactions().state().part("plate").unwrap()["features"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["id"] != "inserts")
    );
}

#[test]
fn the_call_never_gives_a_fit_critical_number() {
    let mut path = plate(true, false);
    let cases = [
        (
            json!({ "kind": "heat_insert", "size": "M3", "diameter_mm": 4.2 }),
            "diameter_mm",
        ),
        (
            json!({ "kind": "tapped", "size": "M3", "depth_mm": 6 }),
            "depth_mm",
        ),
        (json!({ "kind": "bearing_seat" }), "size"),
        (json!({ "kind": "plain", "size": "M3" }), "size"),
    ];
    for (fields, field) in cases {
        let err = hand(&mut path, "add_hole", hole("h", fields.clone()))
            .error
            .unwrap();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{fields}");
        assert_eq!(
            err.field.as_deref(),
            Some(field),
            "{fields}: {}",
            err.message
        );
    }
    // A size the tables do not hold, and a bearing with no seat.
    for size in ["M7", "MR85ZZ"] {
        let err = hand(
            &mut path,
            "add_hole",
            hole("h", json!({ "kind": "bearing_seat", "size": size })),
        )
        .error
        .unwrap();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{size}");
    }
}

#[test]
fn an_agent_turn_adds_a_tapped_hole_and_set_feature_reads_it_back() {
    let mut path = plate(true, false);
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Act);
    let revision = path.transactions().revision();
    path.begin(&agent, revision, AT, &mut log).unwrap();
    let input = hole("taps", json!({ "kind": "tapped", "size": "M3" }));
    let made = path.call(&agent, request("add_hole", &input, None), &mut log);
    assert!(made.ok, "{made:?}");
    // Tap drill M3 - 0.5 mm pitch, plus 2 x 0.214, the hole shrink at
    // 2.5 mm; two diameters deep.
    assert_eq!(made.measure["hole_d_mm"], json!(2.928));
    assert_eq!(made.measure["hole_depth_mm"], json!(6.0));

    let feature = path.transactions().view().part("plate").unwrap()["features"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    let mut read = to_input(&feature);
    read["part"] = json!("plate");
    read["intent"] = input["intent"].clone();
    let registry = Registry::new();
    assert_eq!(
        registry.read("add_hole", &read).unwrap(),
        registry.read("add_hole", &input).unwrap()
    );
}

/// F-505: a roof and a bridge are options of the hole. An edit sets and
/// takes them away, and the fit stays the one of the round hole.
#[test]
fn a_hole_gets_and_loses_a_roof_and_a_bridge() {
    let mut path = plate(true, false);
    let round = ok(
        &mut path,
        "add_hole",
        hole("nuts", json!({ "kind": "captive_nut", "size": "M3" })),
    );
    let roof = json!({ "shape": "teardrop", "toward_deg": 90 });
    let set = |path: &mut CommandPath, set: Value| {
        ok(
            path,
            "set_feature",
            json!({ "part": "plate", "id": "nuts", "set": set }),
        )
    };
    set(&mut path, json!({ "roof": roof, "bridge": true }));
    let feature = written(&path, "nuts");
    assert_eq!(
        feature["roof"],
        json!({ "shape": "teardrop", "toward": "90 deg" })
    );
    assert_eq!(feature["bridge"], json!(true));
    // As the add tool takes them, so the next edit reads them back.
    let read = to_input(&feature);
    assert_eq!(
        read["roof"],
        json!({ "shape": "teardrop", "toward_deg": 90.0 })
    );
    assert_eq!(read["bridge"], json!(true));
    set(&mut path, json!({ "roof": null, "bridge": false }));
    let feature = written(&path, "nuts");
    assert!(feature.get("roof").is_none() && feature.get("bridge").is_none());

    let printable = ok(
        &mut path,
        "add_hole",
        hole(
            "more",
            json!({ "kind": "captive_nut", "size": "M3", "roof": roof, "bridge": true }),
        ),
    );
    assert_eq!(printable.measure["hole_d_mm"], round.measure["hole_d_mm"]);
    // Half the nozzle: this target's printer names no layer height.
    assert_eq!(printable.measure["bridge_mm"], json!(0.2));
    assert!(round.measure.get("bridge_mm").is_none());
    let sideways = json!({ "part": "plate", "id": "nuts",
                           "set": { "roof": roof, "kind": "bearing_seat", "size": "623" } });
    assert_eq!(
        hand(&mut path, "set_feature", sideways).error.unwrap().code,
        ErrorCode::InvalidInput
    );
}

#[test]
fn an_edit_or_a_copy_of_a_hole_on_default_fits_is_flagged_too() {
    // F-501: set_feature that makes a plain hole a heat insert, and a
    // pattern that copies it, are flagged as add_hole is.
    for calibrated in [false, true] {
        let mut path = plate(true, calibrated);
        ok(
            &mut path,
            "add_hole",
            hole("vents", json!({ "kind": "plain", "diameter_mm": 2.5 })),
        );
        let edited = ok(
            &mut path,
            "set_feature",
            json!({ "part": "plate", "id": "vents",
                    "set": { "kind": "heat_insert", "size": "M3",
                             "diameter_mm": null, "depth_mm": null } }),
        );
        let copied = ok(
            &mut path,
            "add_pattern",
            json!({ "part": "plate", "id": "rows", "intent": "A second row",
                    "features": ["vents"],
                    "linear": { "direction": { "axis": "Y" }, "count": 2, "spacing_mm": 15 } }),
        );
        for (envelope, at) in [(&edited, "vents"), (&copied, "rows")] {
            let flags: Vec<_> = envelope
                .warnings
                .iter()
                .filter(|w| w.code == "FIT_UNCALIBRATED")
                .collect();
            if calibrated {
                assert!(flags.is_empty(), "{at}: {flags:?}");
            } else {
                assert_eq!(flags.len(), 1, "{at}: {:?}", envelope.warnings);
                assert_eq!(flags[0].part.as_deref(), Some("plate"));
                assert_eq!(flags[0].feature.as_deref(), Some(at));
            }
        }
    }
    // A plain hole, and a copy of one, have no fit table to flag.
    let mut path = plate(true, false);
    let plain = ok(
        &mut path,
        "add_hole",
        hole("vents", json!({ "kind": "plain", "diameter_mm": 2.5 })),
    );
    assert!(plain.warnings.is_empty(), "{:?}", plain.warnings);
    let wider = ok(
        &mut path,
        "set_feature",
        json!({ "part": "plate", "id": "vents", "set": { "diameter_mm": 3 } }),
    );
    assert!(wider.warnings.is_empty(), "{:?}", wider.warnings);
}

//! ACW-56 (F-503, F-501, AD-04, AD-13): `add_pin`, `add_alignment_pin`,
//! `add_dovetail` and `add_snap_fit` on the command path. Both ends of a
//! joint take the same layout and fit class. The male end is built as the
//! call gives it; the core sizes the female end from the part's fit table
//! in `targets.lock`, returns its numbers as the measurements, and flags a
//! default table. A snap fit's hook takes its thickness from the part's
//! material instead.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, ProjectState, Transactions};
use acw_tools::edit::to_input;
use acw_tools::{
    CommandPath, Confirmation, Context, CoreExecutor, Envelope, ErrorCode, Geometry, MemoryLog,
    Phase, Registry, Request, Sinks, ToolError, Unchecked,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-22T10:00:00Z";

/// A stand-in for the worker. An extrude makes a body of 100 mm² times its
/// distance and names `<id>.start`, `<id>.end` and `<id>.side[<entity>]`.
/// A pin adds 1 mm³ at each point and its hole takes 1 mm³ away; they
/// name `<id>[<point>].outer` and `.top`, or `.wall` and `.floor`, with
/// `.chamfer` when the request has one. A dovetail adds or takes 10 mm³
/// and names `<id>.top` or `<id>.floor` and its flanks. A snap fit's hook
/// adds 5 mm³ at each point and its catch takes 5 mm³ away; they name
/// `<id>[<point>].side[front]` and `.top`, or `.side[front]` and `.floor`.
/// A pattern names `<id>.face` and changes nothing.
struct Kernel;

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let mut volume: Option<f64> = None;
        let mut made = Vec::new();
        let mut sides = std::collections::BTreeMap::new();
        for feature in request["features"].as_array().unwrap() {
            let id = feature["id"].as_str().unwrap();
            let mut names = Vec::new();
            match feature["type"].as_str().unwrap() {
                "sketch" => {
                    let ids: Vec<String> = feature["entities"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|e| e["id"].as_str().unwrap().to_string())
                        .collect();
                    sides.insert(id.to_string(), ids);
                }
                "extrude" => {
                    *volume.get_or_insert(0.0) += 100.0 * feature["distance_mm"].as_f64().unwrap();
                    names.push(format!("{id}.start"));
                    names.push(format!("{id}.end"));
                    for entity in &sides[feature["profile"].as_str().unwrap()] {
                        names.push(format!("{id}.side[{entity}]"));
                    }
                }
                "pin" | "alignment_pin" => {
                    let pin = feature["end"] == "pin";
                    for p in feature["points"].as_array().unwrap() {
                        let p = p["id"].as_str().unwrap();
                        *volume.get_or_insert(0.0) += if pin { 1.0 } else { -1.0 };
                        let roles = if pin {
                            ["outer", "top"]
                        } else {
                            ["wall", "floor"]
                        };
                        for role in roles {
                            names.push(format!("{id}[{p}].{role}"));
                        }
                        if feature.get("chamfer_mm").is_some() {
                            names.push(format!("{id}[{p}].chamfer"));
                        }
                    }
                }
                "dovetail" => {
                    let tail = feature["end"] == "tail";
                    *volume.get_or_insert(0.0) += if tail { 10.0 } else { -10.0 };
                    names.push(format!("{id}.{}", if tail { "top" } else { "floor" }));
                    names.push(format!("{id}.side[left]"));
                    names.push(format!("{id}.side[right]"));
                }
                "snap_fit" => {
                    let hook = feature["end"] == "hook";
                    for p in feature["points"].as_array().unwrap() {
                        let p = p["id"].as_str().unwrap();
                        *volume.get_or_insert(0.0) += if hook { 5.0 } else { -5.0 };
                        names.push(format!("{id}[{p}].side[front]"));
                        names.push(format!("{id}[{p}].{}", if hook { "top" } else { "floor" }));
                    }
                }
                "pattern" => names.push(format!("{id}.face")),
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

/// An empty part `plate`, made for PLA on a P1S when `target` says so,
/// with a fit table measured on the user's printer when `calibrated` says
/// so: its sliding fit is 0.15 mm.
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
        pinned["fit_table"]["sliding_mm"] = json!(0.15);
        state
            .apply(&ChangeSet::default().set_target(&name, pinned))
            .unwrap();
    }
    state
}

/// A 60 x 40 x 10 mm plate.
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
    path
}

/// A pin call on the plate's top at points `a` and `b`, with `fields` on
/// top.
fn pin(id: &str, fields: Value) -> Value {
    let mut input = json!({
        "part": "plate", "id": id, "intent": format!("The {id}"), "on": { "face": "plate.end" },
        "at": [{ "id": "a", "at_mm": [10, 10] }, { "id": "b", "at_mm": [50, 10] }],
        "end": "hole", "diameter_mm": 4, "length_mm": 6, "fit": "sliding"
    });
    for (key, value) in fields.as_object().unwrap() {
        input[key] = value.clone();
    }
    input
}

/// A dovetail call across the plate's top, with `fields` on top.
fn dovetail(id: &str, fields: Value) -> Value {
    let mut input = json!({
        "part": "plate", "id": id, "intent": format!("The {id}"), "on": { "face": "plate.end" },
        "from_mm": [0, 20], "to_mm": [60, 20], "end": "slot", "depth_mm": 3, "fit": "sliding"
    });
    for (key, value) in fields.as_object().unwrap() {
        input[key] = value.clone();
    }
    input
}

/// A snap fit call on the plate's top at points `a` and `b`, with `fields`
/// on top.
fn snap(id: &str, fields: Value) -> Value {
    let mut input = json!({
        "part": "plate", "id": id, "intent": format!("The {id}"), "on": { "face": "plate.end" },
        "at": [{ "id": "a", "at_mm": [10, 10] }, { "id": "b", "at_mm": [50, 10] }],
        "end": "catch", "toward_deg": 90, "length_mm": 15, "width_mm": 6, "undercut_mm": 1.2,
        "use": "once", "fit": "sliding"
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

fn flags(envelope: &Envelope) -> Vec<&acw_tools::Warning> {
    envelope
        .warnings
        .iter()
        .filter(|w| w.code == "FIT_UNCALIBRATED")
        .collect()
}

#[test]
fn a_pin_is_built_as_the_call_gives_it_without_a_target() {
    let mut path = plate(false, false);
    let made = ok(&mut path, "add_pin", pin("pins", json!({ "end": "pin" })));
    assert_eq!(made.measure["d_mm"], json!(4.0));
    assert_eq!(made.measure["length_mm"], json!(6.0));
    assert!(made.measure.get("chamfer_mm").is_none());
    assert_eq!(made.measure["fit_source"], json!("input"));
    assert_eq!(made.measure["pins"], json!(["a", "b"]));
    assert_eq!(made.measure["volume_change_mm3"], json!(2.0));
    assert_eq!(
        made.measure["faces_made"],
        json!([
            "pins[a].outer",
            "pins[a].top",
            "pins[b].outer",
            "pins[b].top"
        ])
    );
    assert!(made.warnings.is_empty(), "{:?}", made.warnings);
    // The graph keeps the layout and the fit class, never a hole's numbers.
    assert_eq!(
        written(&path, "pins"),
        json!({ "type": "pin", "id": "pins", "intent": "feature.plate.pins",
                "on": { "face": "plate.end" },
                "at": [{ "id": "a", "at": ["10 mm", "10 mm"] }, { "id": "b", "at": ["50 mm", "10 mm"] }],
                "end": "pin", "diameter": "4 mm", "length": "6 mm", "fit": "sliding" })
    );
}

#[test]
fn a_pins_hole_takes_the_fit_from_the_pinned_table() {
    let mut path = plate(true, false);
    let made = ok(&mut path, "add_pin", pin("holes", json!({})));
    // Sliding on P1S PLA, 0.20 mm per side: 4 + 0.4 wide, 6 + 0.2 deep.
    assert_eq!(made.measure["d_mm"], json!(4.4));
    assert_eq!(made.measure["length_mm"], json!(6.2));
    assert_eq!(
        made.measure["fit_source"],
        json!("default:bambu-lab-p1s/pla")
    );
    let flagged = flags(&made);
    assert_eq!(flagged.len(), 1, "{:?}", made.warnings);
    assert_eq!(flagged[0].feature.as_deref(), Some("holes"));
    assert!(
        flagged[0]
            .message
            .as_deref()
            .unwrap()
            .starts_with("the numbers of \"holes\" come from target"),
        "{:?}",
        flagged[0].message
    );

    // A calibrated table changes the numbers and drops the flag.
    let mut path = plate(true, true);
    let made = ok(&mut path, "add_pin", pin("holes", json!({})));
    assert_eq!(made.measure["d_mm"], json!(4.3));
    assert_eq!(
        made.measure["fit_source"],
        json!("calibrated:bambu-lab-p1s/pla")
    );
    assert!(flags(&made).is_empty(), "{:?}", made.warnings);
}

#[test]
fn an_alignment_pin_takes_a_dowel_size_and_its_chamfer() {
    let mut path = plate(true, false);
    let made = ok(
        &mut path,
        "add_alignment_pin",
        pin("dowels", json!({ "end": "pin" })),
    );
    assert_eq!(made.measure["chamfer_mm"], json!(0.63));
    assert!(
        made.measure["faces_made"]
            .as_array()
            .unwrap()
            .contains(&json!("dowels[a].chamfer"))
    );
    assert_eq!(written(&path, "dowels")["type"], "alignment_pin");
    let sockets = ok(&mut path, "add_alignment_pin", pin("sockets", json!({})));
    assert_eq!(sockets.measure["d_mm"], json!(4.4));
    assert_eq!(sockets.measure["chamfer_mm"], json!(0.63));
    assert_eq!(flags(&sockets).len(), 1);

    // Never the nearest size: the refusal lists the sizes there are.
    let err = hand(
        &mut path,
        "add_alignment_pin",
        pin("odd", json!({ "end": "pin", "diameter_mm": 4.5 })),
    )
    .error
    .unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    // The core builds the feature, so the field is the graph's (Appendix A, 2.15).
    assert_eq!(err.field.as_deref(), Some("diameter"));
    assert!(
        err.message.contains("there is no alignment pin \"4.5 mm\""),
        "{}",
        err.message
    );
}

#[test]
fn a_dovetail_reports_its_tail_or_slot() {
    let mut path = plate(true, false);
    let tail = ok(
        &mut path,
        "add_dovetail",
        dovetail("rail", json!({ "end": "tail" })),
    );
    assert_eq!(tail.measure["neck_mm"], json!(12.0));
    assert_eq!(tail.measure["wide_mm"], json!(15.464));
    assert_eq!(tail.measure["depth_mm"], json!(3.0));
    assert_eq!(tail.measure["extend_mm"], json!(0.0));
    assert_eq!(tail.measure["fit_source"], json!("input"));
    assert!(flags(&tail).is_empty());
    assert_eq!(
        written(&path, "rail"),
        json!({ "type": "dovetail", "id": "rail", "intent": "feature.plate.rail",
                "on": { "face": "plate.end" }, "from": ["0 mm", "20 mm"], "to": ["60 mm", "20 mm"],
                "end": "tail", "depth": "3 mm", "fit": "sliding" })
    );

    let slot = ok(
        &mut path,
        "add_dovetail",
        dovetail("groove", json!({ "width_mm": 8 })),
    );
    // Sliding, 0.2 mm: the flanks move out 0.2 / sin 60 at the face.
    assert_eq!(slot.measure["neck_mm"], json!(8.462));
    assert_eq!(slot.measure["depth_mm"], json!(3.2));
    assert_eq!(slot.measure["extend_mm"], json!(0.2));
    assert_eq!(
        slot.measure["fit_source"],
        json!("default:bambu-lab-p1s/pla")
    );
    assert_eq!(flags(&slot).len(), 1);
}

#[test]
fn a_snap_fits_hook_takes_its_thickness_from_the_material() {
    let mut path = plate(true, false);
    let hook = ok(
        &mut path,
        "add_snap_fit",
        snap("clips", json!({ "end": "hook" })),
    );
    // PLA's strain limit, 1.357 %: 0.67 x 0.01357 x 15² / 1.2 mm thick.
    assert_eq!(hook.measure["thickness_mm"], json!(1.704));
    assert_eq!(hook.measure["root_fillet_mm"], json!(0.852));
    assert_eq!(hook.measure["lead_mm"], json!(2.078));
    assert_eq!(hook.measure["strain_pct"], json!(1.357));
    assert_eq!(hook.measure["fit_source"], json!("material:pla"));
    assert_eq!(hook.measure["snaps"], json!(["a", "b"]));
    assert!(hook.measure.get("depth_mm").is_none());
    // A hook takes no fit table, so a default one flags nothing.
    assert!(flags(&hook).is_empty(), "{:?}", hook.warnings);
    // The graph keeps the layout, the use and the fit class, never a
    // thickness.
    assert_eq!(
        written(&path, "clips"),
        json!({ "type": "snap_fit", "id": "clips", "intent": "feature.plate.clips",
                "on": { "face": "plate.end" },
                "at": [{ "id": "a", "at": ["10 mm", "10 mm"] }, { "id": "b", "at": ["50 mm", "10 mm"] }],
                "end": "hook", "toward": "90 deg", "length": "15 mm", "width": "6 mm",
                "undercut": "1.2 mm", "use": "once", "fit": "sliding" })
    );

    // Repeated use bends it to 60 % of the limit.
    let again = ok(
        &mut path,
        "add_snap_fit",
        snap("latches", json!({ "end": "hook", "use": "repeated" })),
    );
    assert_eq!(again.measure["thickness_mm"], json!(1.022));
    assert_eq!(again.measure["strain_pct"], json!(0.814));
}

#[test]
fn a_snap_fits_catch_takes_the_fit_from_the_pinned_table() {
    let mut path = plate(true, false);
    let catch = ok(&mut path, "add_snap_fit", snap("catches", json!({})));
    // Sliding on P1S PLA, 0.20 mm per side and at the floor.
    assert_eq!(catch.measure["width_mm"], json!(6.4));
    assert_eq!(catch.measure["length_mm"], json!(2.478));
    assert_eq!(catch.measure["depth_mm"], json!(1.4));
    assert_eq!(
        catch.measure["fit_source"],
        json!("default:bambu-lab-p1s/pla")
    );
    assert!(catch.measure.get("thickness_mm").is_none());
    assert_eq!(flags(&catch).len(), 1, "{:?}", catch.warnings);
    assert_eq!(flags(&catch)[0].feature.as_deref(), Some("catches"));

    let mut path = plate(true, true);
    let catch = ok(&mut path, "add_snap_fit", snap("catches", json!({})));
    assert_eq!(catch.measure["width_mm"], json!(6.3));
    assert_eq!(catch.measure["depth_mm"], json!(1.35));
    assert!(flags(&catch).is_empty(), "{:?}", catch.warnings);
}

#[test]
fn a_hook_without_a_material_or_too_stubby_is_refused() {
    let mut path = plate(false, false);
    let err = hand(
        &mut path,
        "add_snap_fit",
        snap("clips", json!({ "end": "hook" })),
    )
    .error
    .unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.field.as_deref(), Some("end"));
    assert!(err.message.contains("material"), "{}", err.message);
    assert!(err.message.contains("set_target"), "{}", err.message);

    // A short arm with a deep undercut would be thicker than it is long.
    let mut path = plate(true, false);
    let err = hand(
        &mut path,
        "add_snap_fit",
        snap(
            "stub",
            json!({ "end": "hook", "length_mm": 2, "undercut_mm": 0.01 }),
        ),
    )
    .error
    .unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    // The core builds the feature, so the field is the graph's.
    assert_eq!(err.field.as_deref(), Some("length"));
    assert!(
        err.message.contains("thicker than it is long"),
        "{}",
        err.message
    );
}

#[test]
fn a_female_end_without_a_target_is_refused_before_the_model_changes() {
    for (tool, input) in [
        ("add_pin", pin("holes", json!({}))),
        ("add_alignment_pin", pin("holes", json!({}))),
        ("add_dovetail", dovetail("holes", json!({}))),
        ("add_snap_fit", snap("holes", json!({}))),
    ] {
        let mut path = plate(false, false);
        let err = hand(&mut path, tool, input).error.unwrap();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{tool}");
        assert!(err.message.contains("fit table"), "{tool}: {}", err.message);
        assert!(
            err.message.contains("set_target"),
            "{tool}: {}",
            err.message
        );
        assert!(
            path.transactions().state().part("plate").unwrap()["features"]
                .as_array()
                .unwrap()
                .iter()
                .all(|f| f["id"] != "holes")
        );
    }
}

#[test]
fn a_call_is_checked_before_the_core() {
    let mut path = plate(true, false);
    for (tool, input, field) in [
        ("add_pin", pin("p", json!({ "fit": "snug" })), "fit"),
        ("add_pin", pin("p", json!({ "end": "peg" })), "end"),
        (
            "add_pin",
            pin("p", json!({ "diameter_mm": 0 })),
            "diameter_mm",
        ),
        (
            "add_pin",
            pin(
                "p",
                json!({ "at": [{ "id": "a", "at_mm": [1, 1] }, { "id": "a", "at_mm": [2, 2] }] }),
            ),
            "at[1].id",
        ),
        ("add_pin", pin("p", json!({ "hole_d_mm": 4.2 })), ""),
        (
            "add_dovetail",
            dovetail("d", json!({ "to_mm": [0, 20] })),
            "to_mm",
        ),
        ("add_dovetail", dovetail("d", json!({ "fit": null })), ""),
        ("add_snap_fit", snap("s", json!({ "end": "barb" })), "end"),
        ("add_snap_fit", snap("s", json!({ "use": "often" })), "use"),
        (
            "add_snap_fit",
            snap("s", json!({ "undercut_mm": -1 })),
            "undercut_mm",
        ),
        (
            "add_snap_fit",
            snap("s", json!({ "toward_deg": "north" })),
            "toward_deg",
        ),
        ("add_snap_fit", snap("s", json!({ "thickness_mm": 2 })), ""),
    ] {
        let err = hand(&mut path, tool, input.clone()).error.unwrap();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{input}");
        if !field.is_empty() {
            assert_eq!(
                err.field.as_deref(),
                Some(field),
                "{input}: {}",
                err.message
            );
        }
    }
}

#[test]
fn an_agent_turn_adds_a_joint_and_set_feature_reads_it_back() {
    for (tool, input) in [
        ("add_pin", pin("holes", json!({ "fit": "press" }))),
        ("add_alignment_pin", pin("holes", json!({ "end": "pin" }))),
        (
            "add_dovetail",
            dovetail("holes", json!({ "width_mm": { "expr": "4 mm * 2" } })),
        ),
        (
            "add_snap_fit",
            snap(
                "holes",
                json!({ "end": "hook", "toward_deg": -90, "use": "repeated" }),
            ),
        ),
    ] {
        let mut path = plate(true, false);
        let mut log = MemoryLog::default();
        let agent = Context::agent(Phase::Act);
        let revision = path.transactions().revision();
        path.begin(&agent, revision, AT, &mut log).unwrap();
        let made = path.call(&agent, request(tool, &input, None), &mut log);
        assert!(made.ok, "{tool}: {made:?}");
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
            registry.read(tool, &read).unwrap(),
            registry.read(tool, &input).unwrap(),
            "{tool}"
        );
    }
}

#[test]
fn an_edit_or_a_copy_of_a_female_end_on_default_fits_is_flagged_too() {
    let mut path = plate(true, false);
    ok(&mut path, "add_pin", pin("pins", json!({ "end": "pin" })));
    let edited = ok(
        &mut path,
        "set_feature",
        json!({ "part": "plate", "id": "pins", "set": { "end": "hole" } }),
    );
    assert_eq!(flags(&edited).len(), 1, "{:?}", edited.warnings);
    let copied = ok(
        &mut path,
        "add_pattern",
        json!({ "part": "plate", "id": "rows", "intent": "A second row",
                "features": ["pins"],
                "linear": { "direction": { "axis": "Y" }, "count": 2, "spacing_mm": 15 } }),
    );
    assert_eq!(flags(&copied).len(), 1, "{:?}", copied.warnings);
    assert_eq!(flags(&copied)[0].feature.as_deref(), Some("rows"));
}

#[test]
fn set_feature_turns_and_resizes_a_snap_fit() {
    let mut path = plate(true, false);
    ok(
        &mut path,
        "add_snap_fit",
        snap("clips", json!({ "end": "hook" })),
    );
    let edited = ok(
        &mut path,
        "set_feature",
        json!({ "part": "plate", "id": "clips",
                "set": { "toward_deg": 180, "undercut_mm": 0.6, "use": "repeated" } }),
    );
    let feature = written(&path, "clips");
    assert_eq!(feature["toward"], json!("180 deg"));
    assert_eq!(feature["undercut"], json!("0.6 mm"));
    assert_eq!(feature["use"], json!("repeated"));
    // A hook takes no fit table, so the edit flags nothing; a catch does.
    assert!(flags(&edited).is_empty(), "{:?}", edited.warnings);
    let catch = ok(
        &mut path,
        "set_feature",
        json!({ "part": "plate", "id": "clips", "set": { "end": "catch" } }),
    );
    assert_eq!(flags(&catch).len(), 1, "{:?}", catch.warnings);
}

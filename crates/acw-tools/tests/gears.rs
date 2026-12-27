//! ACW-97 (F-410, F-902): `add_gear` and `gear_mesh` on the command path.
//! The call names the pitch and the teeth. The gear's circles, its bore and
//! the distance of a pair come from the rules engine (AD-04), and the
//! distance is a parameter that follows the teeth (F-102).

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use acw_core::rebuild::part_request;
use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, ProjectState, Transactions};
use acw_rules::fit::default_table;
use acw_rules::gear;
use acw_tools::edit::{field_at, to_input};
use acw_tools::on_model::sizes_at;
use acw_tools::{
    CommandPath, CoreExecutor, Envelope, Geometry, MemoryLog, Registry, Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-27T10:00:00Z";

/// A stand-in for the worker, which keeps what it was asked to build. Every
/// body has 1000 mm³ for each of its features, and a box of 40 mm.
#[derive(Clone, Default)]
struct Kernel(Arc<Mutex<Vec<Value>>>);

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.0.lock().unwrap().push(request.clone());
        let (mut volume, mut made, mut bought) = (0.0, Vec::new(), serde_json::Map::new());
        for feature in request["features"].as_array().unwrap() {
            let id = feature["id"].as_str().unwrap();
            let mut names: Vec<String> = Vec::new();
            if feature["type"] == "gear" {
                let mut roles = vec!["start", "end", "teeth"];
                if feature["bore"].is_object() {
                    roles.push("bore");
                }
                names = roles.iter().map(|role| format!("{id}.{role}")).collect();
                if feature["bought"] == true {
                    let counts: serde_json::Map<_, _> =
                        names.iter().map(|n| (n.clone(), json!(1))).collect();
                    bought.insert(id.into(), json!({ "names": counts }));
                } else {
                    volume += 1000.0;
                }
            }
            made.push(json!({ "id": id, "faces_made": names }));
        }
        let mut bodies = json!({});
        if volume > 0.0 {
            bodies["main"] = json!({ "volume_mm3": volume, "bbox_mm": {
                "min": [-20.0, -20.0, 0.0], "max": [20.0, 20.0, 6.0], "size": [40.0, 40.0, 6.0] } });
        }
        Ok(
            json!({ "part": request["part"], "bodies": bodies, "standard_parts": bought,
                   "features": made, "references": [] }),
        )
    }

    fn query(&mut self, _: &Value) -> Result<Value, ToolError> {
        Err(ToolError::denied("the stand-in answers no query"))
    }
}

fn hand(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let based_on = path.transactions().revision();
    let request = Request {
        tool,
        input: &input,
        confirmation: None,
        at: AT,
    };
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    path.hand(request, tool, based_on, &mut sinks)
}

fn ok(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let envelope = hand(path, tool, input);
    assert!(envelope.ok, "{tool}: {envelope:?}");
    envelope
}

/// The field and the message a call is refused with.
fn refused(path: &mut CommandPath, tool: &str, input: Value) -> (String, String) {
    let envelope = hand(path, tool, input);
    let err = envelope.error.unwrap_or_else(|| panic!("{tool} is taken"));
    (err.field.clone().unwrap_or_default(), err.message.clone())
}

/// Two parts without a feature, for `material` on a P1S.
fn parts(material: &str) -> CommandPath {
    let empty =
        |part: &str| json!({ "schema_version": 1, "part": part, "bodies": [], "features": [] });
    let target = json!({
        "printer": { "id": "bambu-lab-p1s" },
        "material": acw_rules::builtin_material(material).unwrap().unwrap(),
        "fit_table": default_table("bambu-lab-p1s", material).unwrap().unwrap(),
    });
    let change = ChangeSet::default()
        .set_target("print", target)
        .set_default_target(Some("print"))
        .set_part("motor_mount", empty("motor_mount"))
        .set_part("spur", empty("spur"));
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Kernel::default()),
        Transactions::new(state, 1),
    )
}

fn patched(mut base: Value, patch: Value) -> Value {
    for (key, value) in patch.as_object().unwrap() {
        if value.is_null() {
            base.as_object_mut().unwrap().remove(key);
        } else {
            base[key] = value.clone();
        }
    }
    base
}

/// The printed spur gear of the ticket.
fn spur(patch: Value) -> Value {
    patched(
        json!({ "part": "spur", "id": "gear", "intent": "Drives the rear axle",
                "on": { "plane": "XY" }, "teeth": 80, "diametral_pitch": 48, "width_mm": 6,
                "bore": { "diameter_mm": 5 } }),
        patch,
    )
}

/// The motor's metal pinion.
fn pinion(patch: Value) -> Value {
    patched(
        json!({ "part": "motor_mount", "id": "pinion", "intent": "The pinion on the motor",
                "on": { "plane": "XY" }, "teeth": 20, "diametral_pitch": 48, "width_mm": 8,
                "bore": { "diameter_mm": 3.17 }, "bought": true }),
        patch,
    )
}

fn mesh(patch: Value) -> Value {
    patched(
        json!({ "name": "drive", "pinion": { "part": "motor_mount", "id": "pinion" },
                "gear": { "part": "spur", "id": "gear" } }),
        patch,
    )
}

/// Both gears, and their pair.
fn paired(patch: Value) -> (CommandPath, Envelope) {
    let mut path = parts("pla");
    ok(&mut path, "add_gear", spur(json!({})));
    ok(&mut path, "add_gear", pinion(json!({})));
    let made = ok(&mut path, "gear_mesh", mesh(patch));
    (path, made)
}

fn feature(path: &CommandPath, part: &str, id: &str) -> Value {
    let graph = path.transactions().state().part(part).unwrap();
    let mut features = graph["features"].as_array().unwrap().iter();
    features.find(|f| f["id"] == id).unwrap().clone()
}

/// What a parameter comes to, in mm, degrees or as a plain number.
fn value(path: &CommandPath, name: &str) -> f64 {
    let values = path.transactions().state().params().evaluate();
    values
        .value(name)
        .unwrap_or_else(|| panic!("no {name}: {:?}", values.errors))
        .value
}

fn formula(path: &CommandPath, name: &str) -> String {
    let params = path.transactions().state().params();
    params.source(name).unwrap().to_string()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

// ---- add_gear -----------------------------------------------------------------

#[test]
fn a_gear_says_its_circles_and_its_bore() {
    let mut path = parts("pla");
    let made = ok(&mut path, "add_gear", spur(json!({})));
    // The measures are the catalogue example's, but for the bore's flat.
    let example = Registry::new().find("add_gear").unwrap().example().measure;
    for key in ["module_mm", "pitch_d_mm", "tip_d_mm", "root_d_mm"] {
        assert_eq!(made.measure[key], example[key], "{key}");
    }
    let shrink = default_table("bambu-lab-p1s", "pla")
        .unwrap()
        .unwrap()
        .hole_shrink_at_mm(5.0);
    assert!(close(
        made.measure["bore_d_mm"].as_f64().unwrap(),
        5.0 + 2.0 * shrink
    ));
    assert_eq!(made.measure["fit_source"], "default:bambu-lab-p1s/pla");
    assert_eq!(
        made.warnings
            .iter()
            .map(|w| w.code.as_str())
            .collect::<Vec<_>>(),
        ["FIT_UNCALIBRATED"]
    );

    // The first solid of the body is new, and the file says so.
    let kept = feature(&path, "spur", "gear");
    let intent = kept["intent"].clone();
    assert_eq!(
        kept,
        json!({ "type": "gear", "id": "gear", "intent": intent, "on": { "plane": "XY" },
                "teeth": 80, "diametral_pitch": 48, "width": "6 mm",
                "bore": { "diameter": "5 mm" }, "operation": "new" })
    );
    // The next one joins it.
    let hub = spur(json!({ "id": "hub", "on": { "face": "gear.end" }, "teeth": 30 }));
    ok(&mut path, "add_gear", hub);
    assert_eq!(feature(&path, "spur", "hub")["operation"], "add");
}

#[test]
fn a_bought_gear_has_no_volume_and_keeps_its_bore() {
    let mut path = parts("pla");
    let made = ok(&mut path, "add_gear", pinion(json!({})));
    assert!(
        made.measure.get("volume_mm3").is_none(),
        "{:?}",
        made.measure
    );
    assert_eq!(made.measure["bore_d_mm"], json!(3.17));
    assert_eq!(made.measure["fit_source"], "input");
    assert_eq!(
        made.measure["faces_made"],
        json!(["pinion.start", "pinion.end", "pinion.teeth", "pinion.bore"])
    );
    // Few teeth on a bought gear are its maker's work.
    let few = ok(
        &mut path,
        "set_feature",
        json!({ "part": "motor_mount", "id": "pinion", "set": { "teeth": 12 } }),
    );
    assert!(few.warnings.is_empty(), "{:?}", few.warnings);
    let kept = feature(&path, "motor_mount", "pinion");
    assert_eq!(
        (&kept["teeth"], &kept["bought"]),
        (&json!(12), &json!(true))
    );
    assert!(kept.get("operation").is_none());
}

#[test]
fn few_teeth_on_a_printed_gear_warn_that_they_are_undercut() {
    let mut path = parts("pla");
    let warned = |made: &Envelope| made.warnings.iter().any(|w| w.code == "GEAR_UNDERCUT");
    let few = ok(
        &mut path,
        "add_gear",
        spur(json!({ "teeth": 12, "module_mm": 1, "diametral_pitch": null })),
    );
    assert!(warned(&few), "{:?}", few.warnings);
    // The pitch has no part in it: at one width, a coarser one leaves fewer
    // teeth.
    let says = few.warnings.iter().find(|w| w.code == "GEAR_UNDERCUT");
    let says = says.unwrap().message.as_deref().unwrap();
    assert!(
        says.contains("more teeth") && !says.contains("pitch"),
        "{says}"
    );
    let enough = spur(json!({ "id": "other", "body": "second", "teeth": 18 }));
    assert!(!warned(&ok(&mut path, "add_gear", enough)));
}

#[test]
fn a_gear_needs_one_pitch_and_its_edits_keep_the_rules() {
    let mut path = parts("pla");
    for (patch, field, says) in [
        (json!({ "module_mm": 0.5 }), "module_mm", "not both"),
        (
            json!({ "diametral_pitch": null }),
            "module_mm",
            "needs its pitch",
        ),
        (
            json!({ "operation": "cut" }),
            "operation",
            "unknown variant",
        ),
        (json!({ "teeth": 4 }), "teeth", "8 to 200 teeth"),
    ] {
        let (at, message) = refused(&mut path, "add_gear", spur(patch));
        assert_eq!(at, field, "{message}");
        assert!(message.contains(says), "{message}");
    }
    ok(&mut path, "add_gear", spur(json!({})));
    // From 48 pitch to a module: the one goes, the other comes.
    let set = json!({ "diametral_pitch": null, "module_mm": 1, "pressure_angle_deg": 25 });
    ok(
        &mut path,
        "set_feature",
        json!({ "part": "spur", "id": "gear", "set": set }),
    );
    let kept = feature(&path, "spur", "gear");
    assert_eq!(
        (&kept["module"], &kept["pressure_angle"]),
        (&json!("1 mm"), &json!("25 deg"))
    );
    let input = to_input(&kept);
    assert_eq!(field_at(&input, "bore.diameter_mm"), Some(&json!(5.0)));
    assert_eq!(field_at(&input, "pressure_angle_deg"), Some(&json!(25.0)));
}

#[test]
fn a_click_on_a_gear_shows_the_sizes_it_can_change() {
    let mut path = parts("pla");
    ok(&mut path, "add_gear", spur(json!({})));
    let state = path.transactions().state();
    let faces = ["gear.start", "gear.end", "gear.teeth", "gear.bore"];
    let sizes = sizes_at(
        state,
        "spur",
        &state.params().evaluate(),
        &json!({ "feature": "gear" }),
        faces.into_iter(),
    );
    let told: Vec<_> = sizes
        .iter()
        .map(|s| (s.name.as_str(), s.field.as_deref(), s.moves))
        .collect();
    // The bore follows from the shaft and the fit, so it is no number to
    // type. Neither is the size over the teeth, which the teeth give.
    assert!(
        told.contains(&("width_mm", Some("width_mm"), Some(1.0))),
        "{told:?}"
    );
    assert!(told.contains(&("bore.diameter_mm", None, None)), "{told:?}");
    assert_eq!(told.len(), 2, "{told:?}");
}

/// A correction from a print (F-904) is of one fit. Another fit of the bore
/// is sized from the table again; the same one, written or not, keeps it.
#[test]
fn another_fit_of_the_bore_drops_its_correction() {
    let mut path = parts("pla");
    ok(&mut path, "add_gear", spur(json!({})));
    let correction = json!({ "printer": "bambu-lab-p1s", "material": "pla",
                             "value": "hole_shrink", "per_side": "0.2 mm", "size": "5 mm" });
    let mut state = path.transactions().state().clone();
    let mut graph = state.part("spur").unwrap().clone();
    graph["features"][0]["fit_correction"] = correction.clone();
    let corrected = ChangeSet::default().set_part("spur", graph);
    state.apply(&corrected).unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Kernel::default()),
        Transactions::new(state, 1),
    );
    let mut edited = |set: Value| {
        let set = json!({ "part": "spur", "id": "gear", "set": set });
        ok(&mut path, "set_feature", set);
        feature(&path, "spur", "gear")
    };
    let sliding = json!({ "bore": { "diameter_mm": 5, "fit": "sliding" }, "width_mm": 7 });
    assert_eq!(edited(sliding)["fit_correction"], correction);
    let press = edited(json!({ "bore": { "diameter_mm": 5, "fit": "press" } }));
    assert!(press.get("fit_correction").is_none(), "{press}");
}

#[test]
fn the_bore_says_what_it_is_made_of() {
    let mut path = parts("pla");
    ok(
        &mut path,
        "add_gear",
        spur(json!({ "bore": { "diameter_mm": 5, "fit": "press" } })),
    );
    let why = |path: &mut CommandPath, field: &str| {
        let asked = json!({ "part": "spur", "feature": "gear", "field": field });
        ok(path, "explain_value", asked).measure
    };
    let bore = why(&mut path, "bore.diameter_mm");
    let number = &bore["numbers"][0];
    let terms: Vec<_> = number["from"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["what"].as_str().unwrap())
        .collect();
    assert_eq!(
        (&number["name"], terms),
        (
            &json!("bore.diameter_mm"),
            vec!["given", "hole_shrink", "seat_press"]
        )
    );
    assert_eq!(why(&mut path, "bore")["numbers"], bore["numbers"]);
    assert!(why(&mut path, "width_mm").get("numbers").is_none());
}

// ---- gear_mesh ----------------------------------------------------------------

/// The numbers of the ticket: 26.4583 mm by the formula, and the play on
/// top. A printed gear brings half its table's sliding clearance.
#[test]
fn a_pair_of_the_ticket_stands_at_the_distance_of_the_formula() {
    let (path, made) = paired(json!({ "backlash_mm": 0 }));
    assert_eq!(made.measure["nominal_mm"], json!(26.458_333));
    assert!(close(
        made.measure["centre_mm"].as_f64().unwrap(),
        25.4 / 48.0 * 100.0 / 2.0
    ));
    assert_eq!(
        formula(&path, "drive_centre"),
        "(drive_pinion_teeth + drive_gear_teeth) * 25.4 mm / 48 / 2"
    );

    let (path, made) = paired(json!({}));
    let table = default_table("bambu-lab-p1s", "pla").unwrap().unwrap();
    let play = gear::backlash(25.4 / 48.0, &[table.sliding_mm]);
    assert_eq!(made.measure["backlash_mm"], json!(play));
    let more = play / (2.0 * 20.0_f64.to_radians().tan());
    let centre = value(&path, "drive_centre");
    assert!((centre - 26.4583 - more).abs() < 0.005, "{centre}");
    assert!(close(centre, made.measure["centre_mm"].as_f64().unwrap()));
    assert_eq!(
        (&made.measure["ratio"], made.warnings.len()),
        (&json!(4.0), 0)
    );
    assert_eq!(
        made.measure["parameters"],
        json!([
            "drive_centre",
            "drive_pinion_teeth",
            "drive_gear_teeth",
            "drive_turn"
        ])
    );
    // The second gear's teeth stand in the first one's gaps, but for whole
    // teeth.
    let turn = value(&path, "drive_turn").rem_euclid(360.0 / 80.0);
    assert!(close(turn, gear::interlock_deg(20, 0.0, 80, 0.0)), "{turn}");
}

/// The gears take their teeth from the pair's parameters, so a change of
/// one moves everything that stands at the distance (F-102).
#[test]
fn the_distance_follows_the_teeth() {
    let (mut path, _) = paired(json!({ "toward_deg": 90 }));
    assert_eq!(
        feature(&path, "motor_mount", "pinion")["teeth"],
        "drive_pinion_teeth"
    );
    assert_eq!(feature(&path, "spur", "gear")["teeth"], "drive_gear_teeth");
    let before = value(&path, "drive_centre");
    let wider = json!({ "name": "drive_pinion_teeth", "value": "24" });
    let changed = ok(&mut path, "set_parameter", wider);
    assert_eq!(changed.affected, ["motor_mount"]);
    let after = value(&path, "drive_centre");
    assert!(
        close(after - before, 4.0 * 25.4 / 48.0 / 2.0),
        "{before} {after}"
    );
    // As if the pair had been worked out for the new pinion.
    let turn = value(&path, "drive_turn").rem_euclid(360.0 / 80.0);
    assert!(
        close(turn, gear::interlock_deg(24, 0.0, 80, 90.0)),
        "{turn}"
    );
    let again = ok(&mut path, "gear_mesh", mesh(json!({ "toward_deg": 90 })));
    assert!((again.measure["centre_mm"].as_f64().unwrap() - after).abs() < 0.005);

    // Both gears still build, and undoing the pair gives the plain numbers
    // back.
    let state = path.transactions().state();
    let request = part_request(state, "motor_mount", &state.params().evaluate()).unwrap();
    assert_eq!(request.unwrap()["features"][0]["teeth"], json!(24));
}

#[test]
fn a_range_of_pinions_gives_the_ends_of_the_motors_slot() {
    let (path, made) = paired(json!({ "pinion_teeth": { "from": 18, "to": 22 } }));
    let (from, to) = (
        value(&path, "drive_centre_min"),
        value(&path, "drive_centre_max"),
    );
    let module = 25.4 / 48.0;

    // The smallest pinion without play, the largest with twice as much.
    assert!(close(from, module * 98.0 / 2.0), "{from}");
    assert!(to > module * 102.0 / 2.0 + 0.2, "{to}");
    assert!(close(
        made.measure["slot_length_mm"].as_f64().unwrap(),
        to - from
    ));
    let centre = value(&path, "drive_centre");
    assert!(from < centre && centre < to);
    // It follows the spur gear's teeth as the distance does.
    assert_eq!(
        formula(&path, "drive_centre_min"),
        "(18 + drive_gear_teeth) * 25.4 mm / 48 / 2"
    );

    let (mut path, _) = paired(json!({}));
    for (range, says) in [
        ((24, 30), "not from 24 to 30"),
        ((22, 18), "more than the largest"),
        ((5, 22), "8 to 200 teeth, not 5"),
        ((18, 300), "8 to 200 teeth, not 300"),
    ] {
        let range = json!({ "pinion_teeth": { "from": range.0, "to": range.1 } });
        let (field, message) = refused(&mut path, "gear_mesh", mesh(range));
        assert_eq!(field, "pinion_teeth");
        assert!(message.contains(says), "{message}");
    }
}

/// Without a range, the slots of an earlier call would keep its pitch and its
/// play: they go, unless something stands on them.
#[test]
fn a_call_without_pinions_leaves_no_old_slots() {
    let range = json!({ "pinion_teeth": { "from": 18, "to": 22 } });
    let (mut path, _) = paired(range.clone());
    let has = |path: &CommandPath, name: &str| {
        let state = path.transactions().state();
        let record = format!("parameter.{name}");
        assert_eq!(
            state.params().source(name).is_some(),
            state.intents().any(|(id, _)| id == record),
            "{name} and its record"
        );
        state.params().source(name).is_some()
    };
    assert!(has(&path, "drive_centre_min") && has(&path, "drive_centre_max"));
    ok(&mut path, "gear_mesh", mesh(json!({ "backlash_mm": 0.3 })));
    assert!(!has(&path, "drive_centre_min") && !has(&path, "drive_centre_max"));

    ok(&mut path, "gear_mesh", mesh(range.clone()));
    let slot = json!({ "name": "slot_l", "value": "drive_centre_max - drive_centre_min" });
    ok(&mut path, "set_parameter", slot);
    let (field, message) = refused(&mut path, "gear_mesh", mesh(json!({})));
    assert_eq!(field, "pinion_teeth");
    assert!(message.contains("the parameter slot_l"), "{message}");
    ok(&mut path, "gear_mesh", mesh(range));
}

/// A name belongs to the two gears it was given for. Another pinion under it
/// would change the first one's teeth, and a parameter of the user's is
/// theirs.
#[test]
fn a_name_that_is_taken_is_no_name_for_another_pair() {
    let range = json!({ "pinion_teeth": { "from": 18, "to": 26 } });
    let (mut path, _) = paired(range.clone());
    ok(
        &mut path,
        "add_gear",
        pinion(json!({ "id": "pinion2", "teeth": 25 })),
    );
    let second = json!({ "pinion": { "part": "motor_mount", "id": "pinion2" } });
    let (field, message) = refused(&mut path, "gear_mesh", mesh(second.clone()));
    assert_eq!(field, "name");
    assert!(message.contains("not of these two gears"), "{message}");
    assert!(close(value(&path, "drive_pinion_teeth"), 20.0));
    ok(
        &mut path,
        "gear_mesh",
        mesh(patched(second.clone(), json!({ "name": "fast" }))),
    );
    assert_eq!(
        feature(&path, "motor_mount", "pinion2")["teeth"],
        "fast_pinion_teeth"
    );

    // The same two gears again, also after the pinion got a plain number.
    let teeth = |id: &str, teeth: Value| json!({ "part": "motor_mount", "id": id, "set": { "teeth": teeth } });
    ok(&mut path, "set_feature", teeth("pinion", json!(24)));
    ok(&mut path, "gear_mesh", mesh(range));
    assert!(close(value(&path, "drive_pinion_teeth"), 24.0));
    // Unless another gear counts on that number.
    let follows = json!({ "expr": "drive_pinion_teeth" });
    ok(&mut path, "set_feature", teeth("pinion2", follows));
    ok(&mut path, "set_feature", teeth("pinion", json!(22)));
    let (field, message) = refused(&mut path, "gear_mesh", mesh(json!({})));
    assert_eq!(field, "name");
    assert!(message.contains("motor_mount/pinion2 takes"), "{message}");

    // The pair of a pinion that is gone leaves its name to the next.
    ok(&mut path, "set_feature", teeth("pinion2", json!(26)));
    let gone = json!({ "part": "motor_mount", "id": "pinion" });
    ok(&mut path, "delete_feature", gone);
    ok(&mut path, "gear_mesh", mesh(second));
    assert!(close(value(&path, "drive_pinion_teeth"), 26.0));

    let own = json!({ "name": "axle_centre", "value": "100 mm", "intent": "Where the axle is" });
    ok(&mut path, "set_parameter", own);
    let pinion2 = json!({ "name": "axle", "pinion": { "part": "motor_mount", "id": "pinion2" } });
    assert_eq!(refused(&mut path, "gear_mesh", mesh(pinion2)).0, "name");
    assert_eq!(formula(&path, "axle_centre"), "100 mm");
}

/// Teeth and a module that are parameters already stay the user's own, and
/// so does what the user calls them.
#[test]
fn a_pair_keeps_the_parameters_its_gears_have() {
    let mut path = parts("pla");
    for (name, value) in [("spur_t", "80"), ("winch_m", "1 mm")] {
        ok(
            &mut path,
            "set_parameter",
            json!({ "name": name, "value": value }),
        );
    }
    let module = json!({ "diametral_pitch": null, "module_mm": { "expr": "winch_m" } });
    let teeth = patched(module.clone(), json!({ "teeth": { "expr": "spur_t / 2" } }));
    ok(&mut path, "add_gear", spur(teeth));
    ok(
        &mut path,
        "add_gear",
        pinion(patched(module, json!({ "turn_deg": 9, "bore": null }))),
    );
    let made = ok(
        &mut path,
        "gear_mesh",
        mesh(json!({ "backlash_mm": 0, "intent": "The winch's gears" })),
    );
    assert_eq!(
        made.measure["parameters"],
        json!(["drive_centre", "drive_pinion_teeth", "drive_turn"])
    );
    assert_eq!(
        formula(&path, "drive_centre"),
        "(drive_pinion_teeth + (spur_t / 2)) * winch_m / 2"
    );
    assert!(close(value(&path, "drive_centre"), 30.0));
    let turn = value(&path, "drive_turn").rem_euclid(9.0);
    assert!(close(turn, gear::interlock_deg(20, 9.0, 40, 0.0)), "{turn}");

    // The parameter says what it is, for whoever asks (F-208).
    let why = ok(
        &mut path,
        "explain_value",
        json!({ "parameter": "drive_centre" }),
    );
    let reason = why.measure["reason"]["text"].as_str().unwrap();
    assert!(
        reason.starts_with("The winch's gears. The distance between the axes of"),
        "{reason}"
    );
}

#[test]
fn a_pair_that_cannot_run_is_refused_with_the_reason() {
    let mut path = parts("pla");
    ok(&mut path, "add_gear", spur(json!({})));
    ok(
        &mut path,
        "add_gear",
        pinion(json!({ "diametral_pitch": 64 })),
    );
    ok(
        &mut path,
        "add_gear",
        pinion(json!({ "id": "steep", "pressure_angle_deg": 14.5 })),
    );
    ok(&mut path, "add_gear", pinion(json!({ "id": "good" })));
    ok(
        &mut path,
        "set_parameter",
        json!({ "name": "taken_centre", "value": "90 deg" }),
    );
    let at = |id: &str| json!({ "pinion": { "part": "motor_mount", "id": id } });
    for (patch, field, says) in [
        (json!({}), "gear", "one is 64 pitch, the other 48 pitch"),
        (at("steep"), "gear", "same pressure angle"),
        (at("nothing"), "pinion.id", "it has pinion, steep, good"),
        (
            json!({ "pinion": { "part": "wing", "id": "p" } }),
            "pinion.part",
            "no part",
        ),
        (
            json!({ "pinion": { "part": "spur", "id": "gear" } }),
            "gear",
            "two",
        ),
        (
            patched(at("good"), json!({ "backlash_mm": 3 })),
            "backlash_mm",
            "no longer reach",
        ),
        (
            patched(at("good"), json!({ "backlash_mm": -1 })),
            "backlash_mm",
            "no backlash",
        ),
        (
            patched(at("good"), json!({ "name": "taken" })),
            "name",
            "not of these two gears",
        ),
    ] {
        let (at, message) = refused(&mut path, "gear_mesh", mesh(patch));
        assert_eq!(at, field, "{message}");
        assert!(message.contains(says), "{message}");
    }
    let revision = path.transactions().revision();
    ok(
        &mut path,
        "set_feature",
        json!({ "part": "motor_mount", "id": "good", "suppressed": true }),
    );
    let (_, message) = refused(&mut path, "gear_mesh", mesh(at("good")));
    assert!(message.contains("suppressed"), "{message}");
    assert_eq!(path.transactions().revision(), revision + 1);
}

/// Too much play leaves too few teeth in touch.
#[test]
fn a_pair_that_would_run_rough_warns() {
    let warned = |made: &Envelope| made.warnings.iter().any(|w| w.code == "GEAR_CONTACT_LOW");
    assert!(!warned(&paired(json!({})).1));
    let (_, made) = paired(json!({ "backlash_mm": 0.5 }));
    assert!(warned(&made), "{:?}", made.measure);
}

/// F-413: the gears of a layout become real ones, and the pair keeps the
/// layout's own parameters, which its skeleton hangs on.
#[test]
fn a_pair_takes_over_the_parameters_of_its_layout() {
    let catalog = acw_print::Catalog::builtin().unwrap();
    let selection = catalog.default_selection("bambu-lab-p1s").unwrap();
    let target = serde_json::to_value(catalog.resolve(&selection).unwrap()).unwrap();
    let change = ChangeSet::default().set_target("print", target);
    let mut state = ProjectState::new();
    state
        .apply(&change.set_default_target(Some("print")))
        .unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Kernel::default()),
        Transactions::new(state, 1),
    );
    ok(&mut path, "start_layout", json!({ "layout": "f1_pan_car" }));
    let planned = value(&path, "drive_centre");
    for part in ["motor_mount", "spur"] {
        ok(&mut path, "create_part", json!({ "part": part }));
    }
    let pitch = json!({ "diametral_pitch": 32, "teeth": { "expr": "drive_pinion_teeth" } });
    ok(&mut path, "add_gear", pinion(pitch));
    ok(
        &mut path,
        "add_gear",
        spur(json!({ "diametral_pitch": 32, "teeth": 113, "bore": null })),
    );
    let made = ok(&mut path, "gear_mesh", mesh(json!({})));
    // One of the two is bought, so the pair needs less play than two printed
    // gears, and the motor's axis follows.
    let centre = value(&path, "drive_centre");
    assert!(close(made.measure["centre_mm"].as_f64().unwrap(), centre));
    assert!(centre < planned && planned - centre < 0.5);
    assert_eq!(
        feature(&path, "spur", "gear")["teeth"],
        json!("drive_gear_teeth")
    );
    assert!(made.warnings.iter().all(|w| w.code != "LAYOUT_RULE"));
    // Fewer teeth move the motor, and the rule holds.
    let fewer = json!({ "name": "drive_gear_teeth", "value": "90" });
    let set = ok(&mut path, "set_parameter", fewer);
    assert!(set.warnings.iter().all(|w| w.code != "LAYOUT_RULE"));
    let state = path.transactions().state();
    assert!(state.layout().misses(state).is_empty());
    // A motor that stays where it was leaves the mesh.
    let stays = json!({ "name": "drive_centre", "value": format!("{centre} mm") });
    let set = ok(&mut path, "set_parameter", stays);
    let broken = set.warnings.iter().find(|w| w.code == "LAYOUT_RULE");
    assert_eq!(broken.unwrap().reference.as_deref(), Some("gears"));
}

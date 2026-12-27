//! Pins, alignment pins and dovetails (F-503): the male end is built as
//! the graph gives it, and the female end takes its clearance from the fit
//! table of the part's manufacturing target, as `targets.lock` pins it
//! (AD-04, AD-13). The worker receives only the numbers.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use acw_core::fits::FitSize;
use acw_core::rebuild::{Build, part_build, part_request};
use acw_core::{ChangeSet, Error, Intent, ProjectState};
use acw_rules::fit::{Calibration, FitTable, default_table};
use acw_rules::hole::FitValue;
use acw_rules::joint::{DovetailEnd, PinEnd, PinKind};
use serde_json::{Value, json};

const TARGET: &str = "bambu_lab_p1s_pla";

/// A 60 x 40 x 10 mm plate, then `joint` on its top.
fn graph(joint: Value) -> Value {
    json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"],
        "features": [
            { "type": "sketch", "id": "s", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [
                  { "id": "a", "line": { "from": ["-30 mm", "-20 mm"], "to": ["30 mm", "-20 mm"] } },
                  { "id": "b", "line": { "from": ["30 mm", "-20 mm"], "to": ["30 mm", "20 mm"] } },
                  { "id": "c", "line": { "from": ["30 mm", "20 mm"], "to": ["-30 mm", "20 mm"] } },
                  { "id": "d", "line": { "from": ["-30 mm", "20 mm"], "to": ["-30 mm", "-20 mm"] } }
              ] },
            { "type": "extrude", "id": "plate", "intent": "i-2", "profile": "s",
              "distance": "10 mm", "operation": "new" },
            joint
        ]
    })
}

/// A pin feature of `kind` at two points of the plate's top, patched by
/// `patch`.
fn pin(kind: &str, patch: Value) -> Value {
    let mut base = json!({
        "type": kind, "id": "j", "intent": "i-3", "on": { "face": "plate.end" },
        "at": [{ "id": "a", "at": ["-15 mm", "5 mm"] }, { "id": "b", "at": ["15 mm", "5 mm"] }],
        "end": "hole", "diameter": "4 mm", "length": "6 mm", "fit": "sliding"
    });
    patched(&mut base, patch);
    base
}

/// A dovetail across the plate's top, patched by `patch`.
fn dovetail(patch: Value) -> Value {
    let mut base = json!({
        "type": "dovetail", "id": "j", "intent": "i-3", "on": { "face": "plate.end" },
        "from": ["-30 mm", "0 mm"], "to": ["30 mm", "0 mm"],
        "end": "slot", "depth": "3 mm", "fit": "sliding"
    });
    patched(&mut base, patch);
    base
}

fn patched(base: &mut Value, patch: Value) {
    if let (Value::Object(b), Value::Object(patch)) = (base, patch) {
        for (key, value) in patch {
            if value.is_null() {
                b.remove(&key);
            } else {
                b.insert(key, value);
            }
        }
    }
}

/// A target as `targets.lock` pins it, with the PLA material and `table`.
fn target(table: &FitTable) -> Value {
    let pla = acw_rules::builtin_material("pla").unwrap().unwrap();
    json!({ "printer": { "id": "bambu-lab-p1s" }, "material": pla, "fit_table": table })
}

/// The P1S default for PLA: press 0.10, sliding 0.20, loose 0.40 mm.
fn pla_default() -> FitTable {
    default_table("bambu-lab-p1s", "pla").unwrap().unwrap()
}

fn state(graph: Value, target: Option<Value>) -> ProjectState {
    let mut change = ChangeSet::default().set_part("plate", graph);
    for id in ["i-1", "i-2", "i-3"] {
        change = change.add_intent(
            id,
            Intent {
                part: Some("plate".into()),
                feature: None,
                text: format!("why {id}"),
                author: acw_core::Author::User,
                at: "2026-12-22T00:00:00Z".into(),
            },
        );
    }
    if let Some(target) = target {
        change = change
            .set_target(TARGET, target)
            .set_default_target(Some(TARGET));
    }
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    state
}

fn built(joint: Value, table: Option<&FitTable>) -> Arc<Build> {
    let state = state(graph(joint), table.map(target));
    let values = state.params().evaluate();
    part_build(&state, "plate", &values).unwrap().unwrap()
}

fn request(build: &Build) -> &Value {
    &build.request["features"][2]
}

fn refused(state: &ProjectState) -> (String, String, String) {
    let values = state.params().evaluate();
    match part_request(state, "plate", &values).unwrap_err() {
        Error::Feature {
            feature,
            field,
            message,
            ..
        } => (feature, field, message),
        other => panic!("not a feature error: {other:?}"),
    }
}

#[test]
fn a_pin_is_built_as_the_graph_gives_it_and_needs_no_target() {
    let build = built(pin("pin", json!({ "end": "pin" })), None);
    let p = request(&build);
    assert_eq!(p["type"], "pin");
    assert_eq!(p["end"], "pin");
    assert_eq!(
        (p["diameter_mm"].clone(), p["length_mm"].clone()),
        (json!(4.0), json!(6.0))
    );
    assert!(p.get("chamfer_mm").is_none());
    assert!(p.get("fit").is_none(), "the worker gets numbers only");
    assert_eq!(p["points"][1]["id"], "b");
    assert!(build.fits.is_empty());
}

#[test]
fn a_pins_hole_grows_by_the_fit_from_the_table() {
    // Sliding, 0.20 mm per side: 4 + 0.4 wide, 6 + 0.2 deep.
    let build = built(pin("pin", json!({})), Some(&pla_default()));
    let h = request(&build);
    assert_eq!(h["end"], "hole");
    assert_eq!(
        (h["diameter_mm"].clone(), h["length_mm"].clone()),
        (json!(4.4), json!(6.2))
    );
    assert_eq!(build.fits.len(), 1);
    let fit = &build.fits[0];
    assert_eq!((fit.feature.as_str(), fit.target.as_str()), ("j", TARGET));
    assert_eq!(fit.fit_source, "default:bambu-lab-p1s/pla");
    assert!(!fit.is_calibrated());
    assert_eq!(fit.size.uses(), [FitValue::Sliding]);
    let FitSize::Pin(size) = &fit.size else {
        panic!("not a pin: {:?}", fit.size)
    };
    assert_eq!((size.kind, size.end), (PinKind::Joint, PinEnd::Hole));

    // A calibrated table changes the numbers and the feature's hash.
    let mut table = pla_default();
    table.calibration = Calibration::Calibrated;
    table.sliding_mm = 0.15;
    let calibrated = built(pin("pin", json!({})), Some(&table));
    assert_eq!(request(&calibrated)["diameter_mm"], json!(4.3));
    assert!(calibrated.fits[0].is_calibrated());
    assert_ne!(request(&build)["hash"], request(&calibrated)["hash"]);

    let press = built(pin("pin", json!({ "fit": "press" })), Some(&pla_default()));
    assert_eq!(request(&press)["diameter_mm"], json!(4.2));
    assert_eq!(press.fits[0].size.uses(), [FitValue::Press]);
}

#[test]
fn an_alignment_pin_takes_its_chamfer_from_the_rules_engine() {
    let table = pla_default();
    let pin_end = built(pin("alignment_pin", json!({ "end": "pin" })), None);
    let p = request(&pin_end);
    assert_eq!(p["type"], "alignment_pin");
    assert_eq!(p["chamfer_mm"], json!(0.63));
    let hole_end = built(pin("alignment_pin", json!({})), Some(&table));
    let h = request(&hole_end);
    assert_eq!(
        (h["diameter_mm"].clone(), h["chamfer_mm"].clone()),
        (json!(4.4), json!(0.63))
    );
    let FitSize::Pin(size) = &hole_end.fits[0].size else {
        panic!("not a pin")
    };
    assert_eq!(size.kind, PinKind::Alignment);
}

#[test]
fn a_dovetail_sends_its_tail_or_slot_in_numbers() {
    let tail = built(dovetail(json!({ "end": "tail" })), None);
    let t = request(&tail);
    assert_eq!(t["end"], "tail");
    assert_eq!(t["from_mm"], json!([-30.0, 0.0]));
    assert_eq!(t["to_mm"], json!([30.0, 0.0]));
    assert_eq!(
        (
            t["neck_mm"].clone(),
            t["wide_mm"].clone(),
            t["depth_mm"].clone()
        ),
        (json!(12.0), json!(15.464), json!(3.0))
    );
    assert_eq!(t["extend_mm"], json!(0.0));
    assert!(tail.fits.is_empty());

    let slot = built(dovetail(json!({})), Some(&pla_default()));
    let s = request(&slot);
    assert_eq!(
        (
            s["neck_mm"].clone(),
            s["wide_mm"].clone(),
            s["depth_mm"].clone()
        ),
        (json!(12.462), json!(16.157), json!(3.2))
    );
    assert_eq!(s["extend_mm"], json!(0.2));
    let FitSize::Dovetail(size) = &slot.fits[0].size else {
        panic!("not a dovetail")
    };
    assert_eq!(size.end, DovetailEnd::Slot);

    let narrow = built(dovetail(json!({ "end": "tail", "width": "6 mm" })), None);
    assert_eq!(request(&narrow)["neck_mm"], json!(6.0));
}

/// F-504: the end of a dovetail that leans at 45 degrees. The slot's leans the
/// same way, the fit away from the tail's.
#[test]
fn a_dovetail_may_lean_at_one_end() {
    let flat = built(dovetail(json!({ "end": "tail" })), None);
    for left_out in ["sloped", "slope"] {
        assert!(request(&flat).get(left_out).is_none(), "{left_out}");
    }
    let tail = built(dovetail(json!({ "end": "tail", "sloped": "end" })), None);
    assert_eq!(request(&tail)["sloped"], "end");
    assert_eq!(
        request(&tail)["slope"],
        json!({ "extend_mm": 1.0, "planes": [{ "past_mm": 0.0, "falls": [0.0, 1.0] }] })
    );
    let slot = built(dovetail(json!({ "sloped": "start" })), Some(&pla_default()));
    assert_eq!(request(&slot)["sloped"], "start");
    let past = &request(&slot)["slope"]["planes"][0]["past_mm"];
    let past = past.as_f64().unwrap() / 2f64.sqrt();
    assert!((0.2..0.201).contains(&past), "{past}");

    let short = dovetail(json!({ "end": "tail", "sloped": "end", "to": ["-27 mm", "0 mm"] }));
    let (_, field, message) = refused(&state(graph(short), None));
    assert_eq!(field, "sloped");
    assert!(
        message.contains("runs further than it is deep"),
        "{message}"
    );
}

#[test]
fn a_female_end_without_a_usable_table_is_refused_at_its_end() {
    let (feature, field, msg) = refused(&state(graph(pin("pin", json!({}))), None));
    assert_eq!((feature.as_str(), field.as_str()), ("j", "end"));
    assert!(
        msg.starts_with(
            "a pin's hole takes its numbers from the part's fit table, and part \"plate\" has \
             no manufacturing target"
        ),
        "{msg}"
    );
    let (_, field, msg) = refused(&state(graph(dovetail(json!({}))), None));
    assert_eq!(field, "end");
    assert!(
        msg.starts_with("a dovetail's slot takes its numbers"),
        "{msg}"
    );
    // The table of another material is never used.
    let petg = default_table("bambu-lab-p1s", "petg").unwrap().unwrap();
    let (_, _, msg) = refused(&state(graph(pin("pin", json!({}))), Some(target(&petg))));
    assert!(msg.contains("its fit table is for petg"), "{msg}");
}

#[test]
fn a_suppressed_female_end_takes_nothing_from_the_table() {
    let build = built(pin("pin", json!({ "suppressed": true })), None);
    assert_eq!(build.request["features"].as_array().unwrap().len(), 2);
    assert!(build.fits.is_empty());
}

#[test]
fn joint_inputs_that_cannot_be_built_are_refused_at_their_field() {
    let table = pla_default();
    for (joint, field, says) in [
        (
            pin("alignment_pin", json!({ "diameter": "4.2 mm" })),
            "diameter",
            "there is no alignment pin \"4.2 mm\"; the sizes are 2 mm",
        ),
        (
            pin(
                "alignment_pin",
                json!({ "diameter": "6 mm", "length": "1 mm" }),
            ),
            "length",
            "chamfered 1.2 mm at its tip, so it must be longer than that",
        ),
        (
            pin("pin", json!({ "diameter": "0 mm" })),
            "diameter",
            "it must be above zero",
        ),
        (
            pin("pin", json!({ "at": [] })),
            "at",
            "needs one or more points",
        ),
        (
            pin(
                "pin",
                json!({ "at": { "interface": "mount", "item": "hole_points", "side": "base" } }),
            ),
            "at.interface",
            "the project has no interface \"mount\"",
        ),
        (
            dovetail(json!({ "to": ["-30 mm", "0 mm"] })),
            "to",
            "from and to are the same point",
        ),
        (dovetail(json!({ "depth": "-1 mm" })), "depth", "above zero"),
        (dovetail(json!({ "width": "0 mm" })), "width", "above zero"),
    ] {
        let (_, got, message) = refused(&state(graph(joint.clone()), Some(target(&table))));
        assert_eq!(got, field, "{joint}: {message}");
        assert!(message.contains(says), "{joint}: {message}");
    }
}

#[test]
fn a_joints_names_are_checked_before_the_rebuild() {
    let with = |joint: Value, alias: &str| {
        let mut g = graph(joint);
        g["aliases"] = json!({ "x": alias });
        state(g, Some(target(&pla_default())))
    };
    for (joint, alias) in [
        (pin("pin", json!({ "end": "pin" })), "j[a].outer"),
        (pin("pin", json!({ "end": "pin" })), "j[b].top"),
        (pin("pin", json!({})), "j[a].wall"),
        (pin("pin", json!({})), "j[a].floor"),
        (
            pin("alignment_pin", json!({ "end": "pin" })),
            "j[a].chamfer",
        ),
        (pin("alignment_pin", json!({})), "j[b].chamfer"),
        (dovetail(json!({ "end": "tail" })), "j.top"),
        (dovetail(json!({ "end": "tail" })), "j.side[left]"),
        (dovetail(json!({})), "j.floor"),
        (dovetail(json!({})), "j.side[right]"),
        (dovetail(json!({})), "j.start"),
    ] {
        let state = with(joint.clone(), alias);
        let values = state.params().evaluate();
        assert!(part_request(&state, "plate", &values).is_ok(), "{alias}");
    }
    for (joint, alias, says) in [
        (
            pin("pin", json!({ "end": "pin" })),
            "j[a].wall",
            "a pin makes [<point id>].outer and .top",
        ),
        (
            pin("pin", json!({})),
            "j[a].chamfer",
            "a pin's hole makes [<point id>].wall and .floor",
        ),
        (pin("pin", json!({})), "j[c].wall", "it has no point \"c\""),
        (pin("pin", json!({})), "j.wall", "a pin's hole makes"),
        (
            dovetail(json!({ "end": "tail" })),
            "j.floor",
            "a dovetail's tail makes top",
        ),
        (
            dovetail(json!({})),
            "j.top",
            "a dovetail's slot makes floor",
        ),
        (
            dovetail(json!({})),
            "j.side[up]",
            "a dovetail's slot makes floor",
        ),
    ] {
        let (_, field, msg) = refused(&with(joint.clone(), alias));
        assert_eq!(field, "aliases.x", "{alias}");
        assert!(msg.contains(says), "{alias}: {msg}");
    }
}

#[test]
fn a_pattern_copies_a_joint() {
    let mut g = graph(pin("pin", json!({ "end": "pin" })));
    g["features"].as_array_mut().unwrap().push(json!({
        "type": "pattern", "id": "row", "intent": "i-3", "features": ["j"],
        "linear": { "direction": { "axis": "X" }, "count": 2, "spacing": "5 mm" }
    }));
    let state = state(g, None);
    let values = state.params().evaluate();
    assert!(part_request(&state, "plate", &values).is_ok());
}

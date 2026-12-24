//! The fixes for what the print checks find (F-505), on the real geometry
//! worker: each kind on a part of `golden/printing`, made for PLA on a P1S.
//! Every fix offered is taken as the user takes it, and the checks say what
//! it promised. The rebuilt shapes are in `golden/printing/expected` and in
//! `workers/tests/test_printable_holes.py`.
//!
//! The tests need the geometry worker's Python in `ACW_PYTHON`, as those of
//! `rebuild.rs` do.

// Tests may unwrap (.claude/rules/rust.md).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
#[path = "common/printing.rs"]
mod printing;
mod window;

use std::time::{Duration, Instant};

use acw_core::transaction::NoJournal;
use acw_tools::{Actor, CommandPath, Fix, MemoryLog, Request, Sinks};
use printing::{AT, checked, finding, found, hand, number, printing};
use serde_json::{Value, json};
use window::Run;

const TURN: &str = "Turn the part: lay it on ";

/// Every fix the app finds for what `check` finds at `part`.
fn fixes(path: &mut CommandPath, part: &str, check: &str) -> Vec<Fix> {
    let check = serde_json::from_value(json!(check)).unwrap();
    let mut search = path.finding(part, check).unwrap().expect("a finding");
    while path.search_finding(&mut search) {}
    search.fixes()
}

fn labels(fixes: &[Fix]) -> Vec<&str> {
    fixes.iter().map(|fix| fix.label.as_str()).collect()
}

/// Takes `fix` as one change and says what the checks find of `part` then,
/// which has to be what the fix promised.
fn take(path: &mut CommandPath, part: &str, fix: &Fix) -> Vec<(String, String, Vec<String>)> {
    let requests: Vec<Request<'_>> = fix
        .calls
        .iter()
        .map(|call| Request {
            tool: &call.tool,
            input: &call.input,
            confirmation: None,
            at: AT,
        })
        .collect();
    let based_on = path.transactions().revision();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    for made in path.hand_all(&requests, &fix.label, based_on, AT, &mut sinks) {
        assert!(made.ok, "{part}: {}: {:?}", fix.label, made.error);
    }
    let now = checked(path, &json!({ "part": part }));
    let promised = serde_json::to_value(&fix.result).unwrap();
    let results = now["results"].as_array().unwrap();
    assert!(
        results.contains(&promised),
        "{part}: {}: {results:?}",
        fix.label
    );
    found(&now)
}

/// Takes the last change back.
fn undo(path: &mut CommandPath) {
    let based_on = path.transactions().revision();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    path.undo(Actor::User, based_on, AT, &mut sinks).unwrap();
}

/// Checks that `part` gets the fixes `offered` for what `check` finds, and
/// that nothing is left to find after any of them.
fn offers(path: &mut CommandPath, part: &str, check: &str, offered: &[&str]) -> Vec<Fix> {
    let before = path.transactions().state().clone();
    let all = fixes(path, part, check);
    assert_eq!(labels(&all), offered, "{part}: {check}");
    // The search changes nothing.
    assert_eq!(path.transactions().state(), &before, "{part}");
    for fix in &all {
        assert_eq!(take(path, part, fix), [], "{part}: {}", fix.label);
        undo(path);
        assert_eq!(
            path.transactions().state().part(part),
            before.part(part),
            "{part}: one undo takes {} back",
            fix.label
        );
    }
    all
}

/// The radius of `face`, as the kernel measures it.
fn radius(path: &mut CommandPath, part: &str, face: &str) -> f64 {
    let input = json!({ "part": part, "what": "radius", "refs": [{ "face": face }] });
    let answer = path.read(
        Request {
            tool: "measure",
            input: &input,
            confirmation: None,
            at: AT,
        },
        &mut MemoryLog::default(),
    );
    assert!(answer.ok, "{:?}", answer.error);
    answer.measure["radius_mm"].as_f64().unwrap()
}

/// Adds a part of a plate of 40 x 20 x 8 mm, and `features` of it.
fn plate(path: &mut CommandPath, part: &str, features: &[(&str, Value)]) {
    let mut calls = vec![
        ("create_part", json!({})),
        (
            "add_sketch",
            json!({ "id": "outline", "intent": "The plate", "on": { "plane": "XY" }, "entities": [
                { "id": "r", "rect": { "centre_mm": [20, 10], "length_mm": 40, "width_mm": 20 } }
            ] }),
        ),
        (
            "add_extrude",
            json!({ "id": "plate", "intent": "The plate", "profile": "outline",
                    "distance_mm": 8, "operation": "new" }),
        ),
    ];
    calls.extend(features.iter().cloned());
    for (tool, mut input) in calls {
        input["part"] = json!(part);
        let made = hand(path, tool, &input);
        assert!(made.ok, "{part}: {tool}: {:?}", made.error);
    }
}

/// A hole of `fields` in the flat face `on` of a [`plate`], 10 mm from two
/// of its edges. A hole in the underside is drilled upward.
fn hole(id: &str, on: &str, fields: Value) -> (&'static str, Value) {
    let y = if on == "plate.end" { 10 } else { -10 };
    let mut input = json!({ "id": id, "intent": "A hole in the plate", "on": { "face": on },
                            "at": [{ "id": "a", "at_mm": [10, y] }] });
    for (key, value) in fields.as_object().unwrap() {
        input[key] = value.clone();
    }
    ("add_hole", input)
}

/// The ticket's bracket, a mount for a motor with a 13 mm bore: "Fix…"
/// previews the first fix, and a second click takes it.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_motor_bracket_passes_with_its_first_fix() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let part = "motor_bracket";
    let all = checked(&mut path, &json!({ "part": part }));
    let bore = finding("horizontal_hole", "warn", &["bore.side[rim]"]);
    assert_eq!(found(&all), [bore]);
    offers(
        &mut path,
        part,
        "horizontal_hole",
        &[
            "Give bore a teardrop top",
            "Give bore a flat top",
            "Turn the part: lay it on foot.side[f2]",
        ],
    );
    // The motor still fits: the round part of the hole keeps its size.
    assert!((radius(&mut path, part, "bore.side[rim]") - 6.5).abs() < 1e-6);
    let first = &fixes(&mut path, part, "horizontal_hole")[0];
    assert_eq!(take(&mut path, part, first), []);
    assert!((radius(&mut path, part, "bore.side[rim]") - 6.5).abs() < 1e-6);
    // Nothing is left to fix.
    let check = serde_json::from_value(json!("horizontal_hole")).unwrap();
    assert!(path.finding(part, check).unwrap().is_none());
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_finding_gets_the_fixes_that_apply_to_it() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let turned = |face: &str| format!("{TURN}{face}");
    let chamfer = "Make round a chamfer of the same size instead of a fillet";
    let bridge = "Close head with one layer, to be drilled out after the print";
    let block_end = turned("block.end");

    // Only turning helps a slot's roof, a ledge, a tooth in the air and a
    // closed hollow.
    offers(&mut path, "bridge_over", "bridge", &[&block_end]);
    offers(
        &mut path,
        "overhang_over",
        "overhang",
        &[&turned("arm.end")],
    );
    offers(&mut path, "island_over", "island", &[&turned("frame.end")]);
    offers(&mut path, "hollow_over", "bridge", &[&block_end]);
    offers(&mut path, "hollow_over", "trapped_volume", &[&block_end]);

    // Of two edges only the one at the bottom hangs over, so the one on top
    // stays round.
    let turn = turned("plate.side[e2]");
    let all = offers(&mut path, "fillet_over", "overhang", &[chamfer, &turn]);
    let tools: Vec<&str> = all[0].calls.iter().map(|call| call.tool.as_str()).collect();
    assert_eq!(tools, ["set_feature", "add_chamfer"]);
    assert_eq!(all[0].calls[1].input["distance_mm"], 2.0);

    // The wall's thickness is one number, the width of the rib's rectangle.
    // It grows to two walls of 0.42 mm (F-501).
    let wider = "Set rib_sketch's width to 0.84 mm instead of 0.6 mm";
    let all = offers(&mut path, "wall_over", "min_wall", &[wider]);
    take(&mut path, "wall_over", &all[0]);
    let now = checked(&mut path, &json!({ "part": "wall_over" }));
    assert!((number(&now, "min_wall", "value_mm") - 0.84).abs() < 1e-6);

    let turn = turned("plate.end");
    offers(&mut path, "counterbore_over", "overhang", &[bridge, &turn]);
}

/// The holes that open downward, by kind and by the order they were made in.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_hole_that_opens_downward_gets_a_bridge() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let under = "plate.start";
    let turn = &format!("{TURN}plate.end");
    let closed =
        |hole: &str| format!("Close {hole} with one layer, to be drilled out after the print");
    let head = json!({ "kind": "plain", "diameter_mm": 6.5, "depth_mm": 3 });
    let screw = json!({ "kind": "clearance", "size": "M3" });

    let nut = json!({ "kind": "captive_nut", "size": "M3" });
    plate(&mut path, "nut", &[hole("pocket", under, nut)]);
    offers(&mut path, "nut", "overhang", &[&closed("pocket"), turn]);

    // The screw's hole is drilled into the floor of its head: its first
    // layer stays.
    let into = [
        hole("head", under, head.clone()),
        hole("screw", "head[a].floor", screw.clone()),
    ];
    plate(&mut path, "into", &into);
    offers(&mut path, "into", "overhang", &[&closed("screw"), turn]);

    // The screw's hole comes from above, after the head's: the head moves
    // behind it, so there is a hole to close.
    let later = [hole("head", under, head), hole("screw", "plate.end", screw)];
    plate(&mut path, "later", &later);
    let all = offers(&mut path, "later", "overhang", &[&closed("head"), turn]);
    assert_eq!(all[0].calls[0].input["move_after"], "screw");

    // A layer over the seat of a bearing 10 mm wide would span more than the
    // 10 mm a bridge may.
    let seat = json!({ "kind": "bearing_seat", "size": "623" });
    plate(&mut path, "seat", &[hole("seat", under, seat)]);
    offers(&mut path, "seat", "overhang", &[turn]);
}

/// The assistant asks for the same list with `check_printability`.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_check_lists_the_fixes_when_asked() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let plain = checked(&mut path, &json!({ "part": "motor_bracket" }));
    assert!(!plain.contains_key("fixes"));
    let asked = checked(
        &mut path,
        &json!({ "part": "motor_bracket", "fixes": true }),
    );
    assert_eq!(asked["results"], plain["results"]);
    let offered = fixes(&mut path, "motor_bracket", "horizontal_hole");
    let listed: Vec<Value> = offered
        .iter()
        .map(|fix| json!({ "check": "horizontal_hole", "label": fix.label, "calls": fix.calls }))
        .collect();
    assert_eq!(asked["fixes"], json!(listed));

    // Only for the checks asked for, and none for what the user accepted or
    // what finds nothing.
    let one = json!({ "part": "hollow_over", "checks": ["trapped_volume"], "fixes": true });
    let one = checked(&mut path, &one);
    let of: Vec<&Value> = one["fixes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|fix| &fix["check"])
        .collect();
    assert_eq!(of, ["trapped_volume"]);
    let clean = checked(
        &mut path,
        &json!({ "part": "roof_teardrop", "fixes": true }),
    );
    assert_eq!(clean["fixes"], json!([]));
    let accept = json!({ "part": "motor_bracket", "check": "horizontal_hole",
                         "reason": "It is reamed after the print" });
    let made = hand(&mut path, "accept_warning", &accept);
    assert!(made.ok, "{:?}", made.error);
    let accepted = checked(
        &mut path,
        &json!({ "part": "motor_bracket", "fixes": true }),
    );
    assert_eq!(accepted["fixes"], json!([]));
}

/// A finding with several places gets one fix for all of them, and a copy is
/// fixed at the feature it copies.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn one_fix_covers_every_place_of_a_finding() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let made = |path: &mut CommandPath, tool: &str, input: Value| {
        let made = hand(path, tool, &input);
        assert!(made.ok, "{tool}: {:?}", made.error);
    };

    // Two bores in one sketch, and a hole feature repeated once.
    let part = "hole_over";
    let circle =
        |id: &str, x: f64| json!({ "id": id, "circle": { "centre_mm": [x, 6], "d_mm": 7 } });
    let rims = [circle("rim", 6.0), circle("second", 18.0)];
    let edit = json!({ "part": part, "id": "bore_sketch", "upsert": rims });
    made(&mut path, "edit_sketch", edit);
    let drilled = json!({ "part": part, "id": "pin", "intent": "A pin sits here",
                          "on": { "face": "block.end" }, "kind": "plain", "diameter_mm": 6.6,
                          "at": [{ "id": "a", "at_mm": [6, 15] }] });
    made(&mut path, "add_hole", drilled);
    let row = json!({ "part": part, "id": "row", "intent": "A second pin", "features": ["pin"],
                      "linear": { "direction": { "axis": "X" }, "spacing_mm": 12, "count": 2 } });
    made(&mut path, "add_pattern", row);
    let all = checked(&mut path, &json!({ "part": part }));
    let four = [
        "bore.side[rim]",
        "bore.side[second]",
        "pin[a].wall",
        "row[1]/pin[a].wall",
    ];
    assert_eq!(found(&all), [finding("horizontal_hole", "warn", &four)]);
    let turn = format!("{TURN}block.end");
    let labels = [
        "Give bore and pin a teardrop top",
        "Give bore and pin a flat top",
        &turn,
    ];
    let all = offers(&mut path, part, "horizontal_hole", &labels);
    let tools: Vec<&str> = all[0].calls.iter().map(|call| call.tool.as_str()).collect();
    assert_eq!(tools, ["edit_sketch", "set_feature"]);

    // A thickness that is a parameter changes there, so what the rib is made
    // of stays tied to it (F-102).
    made(
        &mut path,
        "set_parameter",
        json!({ "name": "rib_t", "intent": "How thick the rib is", "value": "0.7 mm" }),
    );
    let edit = json!({ "part": "wall_over", "id": "rib_sketch", "upsert": [
        { "id": "r", "rect": { "centre_mm": [20, 10], "length_mm": 30, "width_mm": { "expr": "rib_t" } } }
    ] });
    made(&mut path, "edit_sketch", edit);
    let thicker = "Set rib_t to 0.84 mm instead of 0.7 mm";
    let all = offers(&mut path, "wall_over", "min_wall", &[thicker]);
    assert_eq!(all[0].calls[0].tool, "set_parameter");
}

/// A roof that comes out of the part is not offered. Fixes that bring a
/// finding of their own, or that the part does not rebuild with, are in the
/// test above: a seat 10 mm wide, and a counterbore that comes first.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_fix_that_harms_the_part_is_not_offered() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let turn = &format!("{TURN}block.end");
    let bore = |path: &mut CommandPath, z: f64| {
        let input = json!({ "part": "hole_over", "id": "bore_sketch", "upsert": [
            { "id": "rim", "circle": { "centre_mm": [12, z], "d_mm": 8 } }
        ] });
        let made = hand(path, "edit_sketch", &input);
        assert!(made.ok, "{:?}", made.error);
    };
    // 1 mm of the block is above the hole: a teardrop's tip, 1.66 mm above
    // it, would come out at the top.
    bore(&mut path, 15.0);
    let flat = "Give bore a flat top";
    offers(&mut path, "hole_over", "horizontal_hole", &[flat, turn]);
    bore(&mut path, 14.0);
    let teardrop = "Give bore a teardrop top";
    let all = [teardrop, flat, turn];
    offers(&mut path, "hole_over", "horizontal_hole", &all);
}

/// Waits until `done` says so of the window's slices.
fn wait_for(run: &Run, done: impl Fn(&Value) -> bool) -> Value {
    let asked = Instant::now();
    loop {
        let slices = run.slices();
        if done(&slices) {
            return slices;
        }
        assert!(asked.elapsed() < Duration::from_secs(180), "{slices:#}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The bracket of the ticket, made in the app and fixed there with two
/// clicks: "Fix…" shows the first fix as a preview, and "Apply" keeps it.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn two_clicks_fix_a_motor_bracket_in_the_window() {
    let scratch = tempfile::tempdir().unwrap();
    let run = window::start(scratch.path(), None);
    let part = "motor_bracket";
    run.edit("create_part", json!({ "part": part }));
    let made = |tool: &str, mut input: Value| {
        input["part"] = json!(part);
        run.edit(tool, input);
    };
    let entity =
        json!({ "id": "r", "rect": { "centre_mm": [0, 16], "length_mm": 32, "width_mm": 32 } });
    made(
        "add_sketch",
        json!({ "id": "plate_sketch", "intent": "The upright plate", "on": { "plane": "XZ" },
                "entities": [entity] }),
    );
    made(
        "add_extrude",
        json!({ "id": "plate", "intent": "The upright plate", "profile": "plate_sketch",
                "distance_mm": 5, "operation": "new" }),
    );
    let bore = json!({ "id": "bore", "intent": "The motor's collar sits in it",
                       "on": { "face": "plate.end" }, "kind": "plain", "diameter_mm": 13,
                       "at": [{ "id": "a", "at_mm": [0, 16] }] });
    made("add_hole", bore);
    let finding = |slices: &Value| -> Option<Value> {
        let checked = slices["checks"]
            .as_array()?
            .iter()
            .find(|c| c["part"] == part)?;
        (checked["state"] == "checked").then(|| {
            let mut results = checked["results"].as_array().unwrap().iter();
            results
                .find(|r| r["check"] == "horizontal_hole")
                .unwrap()
                .clone()
        })
    };
    let slices = wait_for(&run, |slices| finding(slices).is_some());
    assert_eq!(finding(&slices).unwrap()["status"], "warn");
    let steps = run.undo();

    // Nothing to fix: no search.
    let args = json!({ "part": part, "check": "bridge" });
    assert_eq!(
        run.invoke("fix_finding", args).unwrap_err()["code"],
        "no_finding"
    );
    assert_eq!(run.slices()["fixes"], Value::Null);

    // The first click.
    let args = json!({ "part": part, "check": "horizontal_hole" });
    run.invoke("fix_finding", args.clone()).unwrap();
    let slices = wait_for(&run, |slices| slices["fixes"]["searching"] == false);
    let fixes = &slices["fixes"];
    assert_eq!(fixes["error"], Value::Null);
    assert_eq!(fixes["finding"]["part"], part);
    assert_eq!(fixes["finding"]["result"]["value_mm"], 13.0);
    let kinds: Vec<&Value> = fixes["fixes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| &f["kind"])
        .collect();
    assert_eq!(kinds, ["roof", "roof", "turn"]);
    assert_eq!(fixes["fixes"][0]["result"]["status"], "pass");
    // The preview is there without another click, and nothing is kept yet.
    assert_eq!(fixes["previewing"], 0);
    assert_ne!(slices["preview"], Value::Null);
    assert_eq!(run.undo(), steps);
    let again = run.invoke("fix_finding", args).unwrap_err();
    assert_eq!(again["code"], "fix_waiting");

    // A look back at the part keeps the fixes on offer and opens none.
    run.invoke("fix_back", json!({})).unwrap();
    let slices = run.slices();
    assert_eq!(slices["fixes"]["previewing"], Value::Null);
    assert_eq!(slices["preview"], Value::Null);
    run.invoke("fix_preview", json!({ "index": 0 })).unwrap();

    // The second click.
    let label = "Give bore a teardrop top";
    run.invoke("fix_accept", json!({ "label": label })).unwrap();
    let slices = wait_for(&run, |slices| finding(slices).is_some());
    assert_eq!(finding(&slices).unwrap()["status"], "pass");
    assert_eq!(slices["fixes"], Value::Null);
    assert_eq!(run.undo()[0], label);
    assert_eq!(
        run.undo().as_array().unwrap().len(),
        steps.as_array().unwrap().len() + 1
    );
    wait_for(&run, |_| run.status(part) == "checked");
    // Nothing holds the part back from the slicer any more.
    run.export_slicer(part);
    wait_for(&run, |_| run.status(part) == "print_ready");
    run.stop();
}

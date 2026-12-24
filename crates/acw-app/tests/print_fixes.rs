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
    let outline =
        json!({ "id": "r", "rect": { "centre_mm": [20, 10], "length_mm": 40, "width_mm": 20 } });
    body(path, part, ("plate", "XY", 8, outline), features);
}

/// Adds a part with a body `(id, plane, distance_mm, outline)`, and
/// `features` of it.
fn body(
    path: &mut CommandPath,
    part: &str,
    (id, plane, distance_mm, outline): (&str, &str, u32, Value),
    features: &[(&str, Value)],
) {
    let mut calls = vec![
        ("create_part", json!({})),
        (
            "add_sketch",
            json!({ "id": "outline", "intent": "The body", "on": { "plane": plane },
                    "entities": [outline] }),
        ),
        (
            "add_extrude",
            json!({ "id": id, "intent": "The body", "profile": "outline",
                    "distance_mm": distance_mm, "operation": "new" }),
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
    plate(&mut path, "nut", &[hole("pocket", under, nut.clone())]);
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

    // A bearing's seat gets a shoulder in steps: one layer over it would span
    // more than the 10 mm a bridge may.
    let steps = "Build the shoulder of seat in steps";
    let seat = json!({ "kind": "bearing_seat", "size": "623" });
    plate(&mut path, "seat", &[hole("seat", under, seat.clone())]);
    offers(&mut path, "seat", "overhang", &[steps, turn]);

    // One fix for the whole finding, though its holes are of two kinds.
    let mut nut = hole("pocket", under, nut);
    nut.1["at"][0]["at_mm"] = json!([30, -10]);
    plate(&mut path, "both", &[hole("seat", under, seat), nut]);
    let both = "Close pocket with one layer, to be drilled out after the print, and build the \
                shoulder of seat in steps";
    offers(&mut path, "both", "overhang", &[both, turn]);
}

/// A seat for bearing `size` in the middle of the face `on`.
fn seat(id: &str, on: &str, size: &str) -> (&'static str, Value) {
    let input = json!({ "id": id, "intent": "The wheel runs on this bearing", "on": { "face": on },
                        "at": [{ "id": "a", "at_mm": [0, 0] }],
                        "kind": "bearing_seat", "size": size });
    ("add_hole", input)
}

/// Adds a round hub `long_mm` long, with `features` of it.
fn hub(path: &mut CommandPath, part: &str, d_mm: f64, long_mm: u32, features: &[(&str, Value)]) {
    let outline = json!({ "id": "rim", "circle": { "centre_mm": [0, 0], "d_mm": d_mm } });
    body(path, part, ("hub", "XY", long_mm, outline), features);
}

/// ACW-202: a wheel turns on two bearings, one in each end of its hub.
/// However the hub lies, one seat opens downward, so turning it does not
/// help.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_hub_with_a_bearing_in_each_end_passes_with_its_fix() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let steps = |seat: &str| format!("Build the shoulder of {seat} in steps");
    let low_hangs = [finding("overhang", "warn", &["low[a].seat"])];

    // Made in either order, the opening of one seat runs through the other.
    for (part, seats) in [
        (
            "top_first",
            [
                seat("top", "hub.end", "625"),
                seat("low", "hub.start", "625"),
            ],
        ),
        (
            "low_first",
            [
                seat("low", "hub.start", "625"),
                seat("top", "hub.end", "625"),
            ],
        ),
    ] {
        hub(&mut path, part, 24.0, 16, &seats);
        let before = checked(&mut path, &json!({ "part": part }));
        assert_eq!(found(&before), low_hangs, "{part}");
        offers(&mut path, part, "overhang", &[&steps("low")]);
    }

    // The bearings stand on the seats already. The seat becomes four pieces,
    // and they still stand on it as on one face.
    let bearing = |id: &str, hole: &str| {
        let input = json!({ "id": id, "intent": "The wheel runs on it", "kind": "bearing",
                            "size": "625", "on": { "face": format!("{hole}[a].seat") },
                            "at": { "hole": hole } });
        ("add_standard_part", input)
    };
    let seats = [
        seat("top", "hub.end", "625"),
        seat("low", "hub.start", "625"),
        bearing("upper", "top"),
        bearing("lower", "low"),
    ];
    hub(&mut path, "with_bearings", 24.0, 16, &seats);
    offers(&mut path, "with_bearings", "overhang", &[&steps("low")]);
    let stepped = json!({ "part": "with_bearings", "feature": "low", "set": { "bridge": true } });
    let made = hand(&mut path, "set_feature", &stepped);
    assert!(made.ok, "{:?}", made.error);
    let warned: Vec<_> = made.warnings.iter().map(|w| w.code.as_str()).collect();
    assert!(!warned.contains(&"REF_MOVED"), "{warned:?}");

    // A mirrored seat gets its steps where it was made.
    let mirrored = [
        seat("top", "hub.end", "625"),
        (
            "add_mirror",
            json!({ "id": "other", "intent": "The same bearing in the other end",
                    "features": ["top"], "plane": { "plane": "XY", "offset_mm": 8 } }),
        ),
    ];
    hub(&mut path, "mirrored", 24.0, 16, &mirrored);
    offers(&mut path, "mirrored", "overhang", &[&steps("top")]);

    // The assistant gets the call that mends it from the check, and the hub
    // passes once it has made it.
    let asked = checked(&mut path, &json!({ "part": "top_first", "fixes": true }));
    let fix = &asked["fixes"][0];
    assert_eq!(fix["check"], "overhang");
    assert!(fix.get("left").is_none(), "{fix}");
    let call = &fix["calls"][0];
    assert_eq!(call["tool"], "set_feature");
    assert_eq!(call["input"]["set"], json!({ "bridge": true }));
    let made = hand(&mut path, "set_feature", &call["input"]);
    assert!(made.ok, "{:?}", made.error);
    let now = checked(&mut path, &json!({ "part": "top_first", "fixes": true }));
    assert_eq!(found(&now), []);
    assert_eq!(now["fixes"], json!([]));
}

/// The steps are straight bridges, and up to 10 mm of those print.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_hub_for_a_small_bearing_prints_without_support() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let standard = acw_rules::standard::builtin().unwrap();
    let mut wide = Vec::new();
    // The narrowest shoulder and the widest, the smallest seat and the
    // largest that passes, and those that are too wide.
    for name in ["623", "694", "625", "609", "629", "6200"] {
        let (_, bearing) = standard.bearing(name).unwrap();
        let part = format!("hub_{name}");
        let mut low = seat("low", "hub.start", name);
        low.1["bridge"] = json!(true);
        let long_mm = (2.0 * bearing.width_mm).ceil() as u32 + 6;
        let across_mm = bearing.outer_d_mm + 8.0;
        let seats = [seat("top", "hub.end", name), low];
        hub(&mut path, &part, across_mm, long_mm, &seats);
        if !found(&checked(&mut path, &json!({ "part": part }))).is_empty() {
            wide.push(name);
        }
    }
    // These span 10.4 and 15.0 mm.
    assert_eq!(wide, ["629", "6200"]);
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

/// A roof that comes out at a copy of the hole, or runs into another hole of
/// the same feature, leaves a slit that no print check sees.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_roof_that_comes_out_at_any_place_of_a_hole_is_not_offered() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    // A block of 40 x 20 x 40 mm whose front has X and Z for its frame.
    let square =
        json!({ "id": "r", "rect": { "centre_mm": [20, 20], "length_mm": 40, "width_mm": 40 } });
    let block = |path: &mut CommandPath, part: &str, features: &[(&str, Value)]| {
        body(path, part, ("block", "XZ", 20, square.clone()), features);
    };
    let bore = |heights: &[f64]| {
        let points: Vec<Value> = ["a", "b"]
            .iter()
            .zip(heights)
            .map(|(id, z)| json!({ "id": id, "at_mm": [20, z] }))
            .collect();
        let bore = json!({ "id": "bore", "intent": "A pin sits here", "on": { "face": "block.end" },
                           "kind": "plain", "diameter_mm": 8, "at": points });
        ("add_hole", bore)
    };
    let row = |spacing_mm: f64| {
        let row = json!({ "id": "row", "intent": "A second pin", "features": ["bore"],
                          "linear": { "direction": { "axis": "Z" }, "spacing_mm": spacing_mm,
                                      "count": 2 } });
        ("add_pattern", row)
    };
    let turn = &format!("{TURN}block.end");
    let teardrop = "Give bore a teardrop top";
    let flat = "Give bore a flat top";
    let asked = "horizontal_hole";

    // The copy ends 1 mm under the top, where a teardrop's tip needs 1.66 mm.
    block(&mut path, "copy_out", &[bore(&[15.0]), row(20.0)]);
    offers(&mut path, "copy_out", asked, &[flat, turn]);
    block(&mut path, "copy_in", &[bore(&[15.0]), row(18.0)]);
    offers(&mut path, "copy_in", asked, &[teardrop, flat, turn]);

    // The lower of two holes would run into the one above it, as one of the
    // feature's own points and as a copy.
    block(&mut path, "two_points", &[bore(&[15.0, 24.5])]);
    offers(&mut path, "two_points", asked, &[flat, turn]);
    block(&mut path, "two_copies", &[bore(&[15.0]), row(9.5)]);
    offers(&mut path, "two_copies", asked, &[flat, turn]);

    // A round knob on its side, drilled across near its top: the tip would
    // cut the round face open that the hole goes in and out by.
    let round = json!({ "id": "rim", "circle": { "centre_mm": [0, 20], "d_mm": 40 } });
    let across = |z: f64| {
        [
            (
                "add_sketch",
                json!({ "id": "pin", "intent": "The pin", "on": { "plane": "YZ" }, "entities": [
                    { "id": "c", "circle": { "centre_mm": [-10, z], "d_mm": 8 } }
                ] }),
            ),
            (
                "add_extrude",
                json!({ "id": "bore", "intent": "The pin", "profile": "pin", "distance_mm": 60,
                        "direction": "symmetric", "operation": "cut" }),
            ),
        ]
    };
    for (part, z, offered) in [
        ("knob_out", 35.0, &[flat][..]),
        ("knob_in", 30.0, &[teardrop, flat][..]),
    ] {
        body(
            &mut path,
            part,
            ("knob", "XZ", 20, round.clone()),
            &across(z),
        );
        let all = fixes(&mut path, part, asked);
        let roofs: Vec<&str> = labels(&all)
            .into_iter()
            .filter(|l| l.starts_with("Give"))
            .collect();
        assert_eq!(roofs, offered, "{part}");
    }
}

/// A wall that would grow over the gap beside it is left as it is, though
/// every check would pass then.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_wall_does_not_grow_into_the_next_one() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let wall = |id: &str, y: f64, width_mm: f64| {
        let sketch = format!("{id}_sketch");
        [
            (
                "add_sketch",
                json!({ "id": sketch, "intent": "A wall", "on": { "face": "plate.end" }, "entities": [
                    { "id": "r", "rect": { "centre_mm": [20, y], "length_mm": 30, "width_mm": width_mm } }
                ] }),
            ),
            (
                "add_extrude",
                json!({ "id": id, "intent": "A wall", "profile": sketch, "distance_mm": 6,
                        "operation": "add" }),
            ),
        ]
    };
    let thicker = "Set rib_sketch's width to 0.84 mm instead of 0.6 mm";
    // The rib grows by 0.12 mm to each side; the gap is 0.1 mm, or 1 mm.
    for (part, y, offered) in [("near", 11.4, &[][..]), ("far", 12.3, &[thicker][..])] {
        let [a, b] = wall("rib", 10.0, 0.6);
        let [c, d] = wall("rail", y, 2.0);
        plate(&mut path, part, &[a, b, c, d]);
        offers(&mut path, part, "min_wall", offered);
    }
}

/// A text too small to be read gets the height its letters need. Lying
/// another way does not help it, so that is not tried.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_small_text_grows_to_the_height_its_letters_need() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let text = json!({ "id": "label", "intent": "Which side it is", "on": { "face": "plate.end" },
                       "text": "L", "style": "engraved", "height_mm": 3, "depth_mm": 0.4,
                       "at_mm": [20, 10] });
    plate(&mut path, "labelled", &[("add_text", text)]);
    let now = checked(&mut path, &json!({ "part": "labelled" }));
    let needed = number(&now, "text_size", "limit_mm");
    assert!(needed > 3.0);
    let taller = format!("Set label's height to {needed} mm instead of 3 mm");
    offers(&mut path, "labelled", "text_size", &[&taller]);
}

/// An alias of a rounding points at the chamfer that takes its place.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_chamfer_keeps_the_fillet_s_aliases() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let aliases = |path: &CommandPath, part: &str| {
        path.transactions().state().part(part).unwrap()["aliases"].clone()
    };
    let named = |path: &mut CommandPath, part: &str, alias: &str, face: &str| {
        let made = hand(
            path,
            "set_alias",
            &json!({ "part": part, "alias": alias, "face": face }),
        );
        assert!(made.ok, "{:?}", made.error);
    };
    let overhang = "overhang";

    // Of two edges one becomes a chamfer of its own.
    named(&mut path, "fillet_over", "lower", "round.face[bottom]");
    named(&mut path, "fillet_over", "upper", "round.face[top]");
    let all = fixes(&mut path, "fillet_over", overhang);
    let tools: Vec<&str> = all[0].calls.iter().map(|call| call.tool.as_str()).collect();
    let moved = ["set_alias", "set_feature", "add_chamfer", "set_alias"];
    assert_eq!(tools, moved);
    assert_eq!(take(&mut path, "fillet_over", &all[0]), []);
    assert_eq!(
        aliases(&path, "fillet_over"),
        json!({ "lower": "round_chamfer.face[bottom]", "upper": "round.face[top]" })
    );

    // A fillet of that one edge becomes one, with its id.
    let round = json!({ "id": "round", "intent": "Kind to the hand", "radius_mm": 2,
                        "edges": [{ "id": "bottom", "edge": ["plate.start", "plate.side[r.south]"] }] });
    plate(&mut path, "one_edge", &[("add_fillet", round)]);
    named(&mut path, "one_edge", "lower", "round.face[bottom]");
    let all = fixes(&mut path, "one_edge", overhang);
    let tools: Vec<&str> = all[0].calls.iter().map(|call| call.tool.as_str()).collect();
    assert_eq!(tools, ["delete_feature", "add_chamfer", "set_alias"]);
    assert_eq!(take(&mut path, "one_edge", &all[0]), []);
    assert_eq!(
        aliases(&path, "one_edge"),
        json!({ "lower": "round.face[bottom]" })
    );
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

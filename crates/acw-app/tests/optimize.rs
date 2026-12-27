//! "Optimize for printing" (F-505, F-506) on the real geometry worker: the
//! best way to lay a part down with the changes it still needs, on the parts
//! of `golden/printing`, made for PLA on a P1S.
//!
//! The tests need the geometry worker's Python in `ACW_PYTHON`, as those of
//! `rebuild.rs` do.

// Tests may unwrap (.claude/rules/rust.md).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
#[path = "common/printing.rs"]
mod printing;
mod window;

use std::collections::BTreeSet;

use acw_tools::CommandPath;
use acw_tools::optimize::{Choice, Left, Optimization};
use printing::{body, checked, finding, found, hand, make, plate, printing, undo};
use serde_json::{Value, json};

/// What the app finds for `part`.
fn optimized(path: &mut CommandPath, part: &str) -> Optimization {
    let before = path.transactions().state().clone();
    let mut search = path.optimization(part);
    while path.optimize(&mut search) {}
    assert!(search.stopped().is_none(), "{part}: {:?}", search.stopped());
    // The search changes nothing.
    assert_eq!(path.transactions().state(), &before, "{part}");
    search
}

fn best(search: &Optimization) -> &Choice {
    &search.choices()[search.best()]
}

fn labels(choice: &Choice) -> Vec<&str> {
    let changes = choice.changes.iter();
    changes.map(|change| change.label.as_str()).collect()
}

fn left(choice: &Choice) -> Vec<String> {
    choice.left.iter().map(Left::label).collect()
}

/// Makes the changes `kept` of `choice`, all of them without, and says what
/// the checks find of `part` then.
fn take(
    path: &mut CommandPath,
    part: &str,
    choice: &Choice,
    kept: Option<&[usize]>,
) -> Vec<(String, String, Vec<String>)> {
    let all: BTreeSet<usize> = (0..choice.changes.len()).collect();
    let kept = kept.map_or(all, |kept| kept.iter().copied().collect());
    make(path, "Optimize", &choice.calls(&kept));
    found(&checked(path, &json!({ "part": part })))
}

/// The ticket's acceptance: the motor bracket of the mockup loses its
/// warning and its support in one click, and one undo takes it all back.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_motor_bracket_loses_its_warning_and_its_support() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let part = "motor_bracket";
    let search = optimized(&mut path, part);
    let looked = search.looked();
    assert!(looked.way.as_ref().unwrap().support_mm3 > 100.0);
    let bore = &looked.results.as_ref().unwrap()[1];
    assert_eq!(bore.check.to_string(), "horizontal_hole");

    // As it stands, the bore gets a teardrop. On its back it needs none,
    // and it prints better: only the chamfer at the plate is left.
    let foot = "Give the 4 edges the part stands on a chamfer of 0.4 mm";
    let [stands, lies] = search.choices() else {
        panic!("{:?}", search.choices().len());
    };
    assert_eq!(labels(stands), ["Give bore a teardrop top", foot]);
    assert_eq!(labels(lies), [foot]);
    assert_eq!(search.best(), 1);
    let before = path.transactions().state().clone();
    for choice in [stands, lies] {
        assert!(choice.needed() && choice.left.is_empty() && choice.open.is_empty());
        assert_eq!(choice.after.support_mm3, 0.0);
        assert_eq!(take(&mut path, part, choice, None), []);
        // What was tried is what the calls make.
        let made = path.transactions().state();
        assert_eq!(made.part(part), choice.state.part(part));
        undo(&mut path);
        assert_eq!(path.transactions().state().part(part), before.part(part));
    }
}

/// Every part of the golden project ends without a finding and without
/// support, and the good ones stay as they are. It is two tests, which run
/// side by side.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn every_golden_part_prints_without_support_after_it() {
    prints_without_support(0, &["hollow_ok"]);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn every_other_golden_part_does_too() {
    prints_without_support(1, &["rim_ok"]);
}

/// Optimizes every second golden part from the one at `first` on; those of
/// `stay` need nothing.
fn prints_without_support(first: usize, stay: &[&str]) {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let parts: Vec<String> = path
        .transactions()
        .state()
        .part_ids()
        .skip(first)
        .step_by(2)
        .map(str::to_string)
        .collect();
    let mut good = Vec::new();
    for part in &parts {
        let search = optimized(&mut path, part);
        let choice = best(&search);
        assert!(choice.open.is_empty(), "{part}: {:?}", choice.open);
        assert_eq!(choice.after.support_mm3, 0.0, "{part}");
        // The score never falls by a turn that is not worth it.
        if let Some(now) = &search.looked().way {
            assert!(choice.after.score > now.score - 1.0, "{part}");
        }
        if !choice.needed() {
            good.push(part.as_str());
            continue;
        }
        let rest = take(&mut path, part, choice, None);
        assert_eq!(rest, [], "{part}: {:?}", labels(choice));
        undo(&mut path);
    }
    assert_eq!(good, stay);
}

/// A part that is good says so: nothing is needed, and the tool changes
/// nothing. The chamfer at the plate is only offered.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_part_that_is_good_changes_nothing() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let search = optimized(&mut path, "hollow_ok");
    let choice = best(&search);
    assert!(!choice.needed() && choice.turn.is_none());
    assert_eq!(
        labels(choice),
        ["Give the 4 edges the part stands on a chamfer of 0.4 mm"]
    );

    let before = path.transactions().state().clone();
    let answer = hand(&mut path, "optimize_part", &json!({ "part": "hollow_ok" }));
    assert!(answer.ok, "{answer:?}");
    assert_eq!(answer.measure["already_good"], true);
    assert_eq!(answer.measure["changes"], json!([]));
    assert_eq!(answer.measure["before"], answer.measure["after"]);
    assert_eq!(path.transactions().state(), &before);
}

/// The assistant's tool makes all of it as one change.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_tool_makes_the_best_way_with_its_changes() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let part = "motor_bracket";
    let answer = hand(&mut path, "optimize_part", &json!({ "part": part }));
    assert!(answer.ok, "{answer:?}");
    path.registry().conforms("optimize_part", &answer).unwrap();
    let measure = Value::Object(answer.measure.clone());
    assert_eq!(measure["already_good"], false);
    assert_eq!(measure["before"]["lies"], "foot.start");
    assert_eq!(measure["after"]["lies"], "foot.side[f2]");
    assert_eq!(measure["after"]["support_mm3"], 0.0);
    assert!(measure["after"]["score"].as_f64() > measure["before"]["score"].as_f64());
    assert_eq!(measure["findings"], json!([]));
    let made = &measure["changes"];
    assert_eq!(made.as_array().unwrap().len(), 1, "{made}");
    assert_eq!(found(&checked(&mut path, &json!({ "part": part }))), []);
    undo(&mut path);

    let answer = hand(&mut path, "optimize_part", &json!({ "part": "nothing" }));
    assert!(!answer.ok);
}

/// A size that another part goes by stays, and the list says so. The same
/// size grows where the part has it alone.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_size_other_parts_go_by_is_left_alone() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let made = hand(
        &mut path,
        "set_parameter",
        &json!({ "name": "sheet", "value": "0.6 mm" }),
    );
    assert!(made.ok, "{made:?}");
    let sheet = |width: Value| json!({ "id": "r", "rect": { "centre_mm": [20, 0], "length_mm": 40, "width_mm": width } });
    let of_sheet = json!({ "expr": "sheet" });
    let fin = ("fin", "XY", 6, sheet(of_sheet.clone()));
    body(&mut path, "fin", fin, &[]);
    // It stands in the project by one of the faces that move as it grows. Its
    // own place is no other part's.
    for (tool, input) in [
        (
            "set_skeleton",
            json!({ "name": "rail", "plane": { "plane": "XZ", "offset_mm": 50 },
                    "intent": "The fin lies against it" }),
        ),
        (
            "place_part",
            json!({ "part": "fin", "on": { "skeleton": "rail" }, "anchor": { "face": "fin.side[r.north]" },
                    "intent": "It lies against the rail" }),
        ),
    ] {
        let made = hand(&mut path, tool, &input);
        assert!(made.ok, "{tool}: {made:?}");
    }
    // As it stands. Flat on the plate it has no wall to be too thin.
    let stands = |search: &Optimization| search.choices()[0].clone();
    let alone = stands(&optimized(&mut path, "fin"));
    assert!(alone.open.is_empty(), "{:?}", alone.open);
    assert_eq!(labels(&alone)[0], "Set sheet to 0.84 mm instead of 0.6 mm");

    // The slot of the holder takes the fin.
    let slot = json!({ "id": "slot", "intent": "Takes the fin", "on": { "face": "plate.end" },
                       "entities": [{ "id": "s", "rect": { "centre_mm": [20, 10], "length_mm": 30, "width_mm": of_sheet } }] });
    let cut = json!({ "id": "cut", "intent": "Takes the fin", "profile": "slot",
                      "distance_mm": 4, "operation": "cut" });
    plate(
        &mut path,
        "holder",
        &[("add_sketch", slot), ("add_extrude", cut)],
    );
    let search = optimized(&mut path, "fin");
    let choice = &stands(&search);
    let open: Vec<_> = choice.open.iter().map(|r| r.check.to_string()).collect();
    assert_eq!(open, ["min_wall"]);
    assert_eq!(
        left(choice),
        [
            "outline's width stays 0.6 mm: holder depends on sheet too",
            // It stands on 0.6 mm: a chamfer at both sides would leave nothing.
            "The edges on the plate stay: a chamfer would leave too little of the part on it"
        ]
    );
    assert!(best(&search).turn.is_some() && best(&search).open.is_empty());
}

/// F-505 with the main load named: the inside corner gets half the thinner
/// wall as its radius, and the change can be left out without the one that
/// stands on it.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn an_inside_corner_across_the_load_is_rounded() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let part = "corner_over";
    let search = optimized(&mut path, part);
    let choice = best(&search);
    assert_eq!(
        labels(choice)[0],
        "Round one inside corner with a radius of 3 mm"
    );
    assert_eq!(choice.changes[1].needs, [0]);
    assert_eq!(take(&mut path, part, choice, None), []);
    undo(&mut path);
    // Without either, the note on the corner is back.
    let corner = finding("sharp_corner", "note", &["post.side[e2]", "post.side[e3]"]);
    assert_eq!(take(&mut path, part, choice, Some(&[])), [corner]);
}

/// In the window: one click finds the best way and previews it, the user
/// picks another and leaves a change out, and Apply is one undo step.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn one_click_optimizes_a_motor_bracket_in_the_window() {
    let scratch = tempfile::tempdir().unwrap();
    let run = window::start(scratch.path(), None);
    let part = "motor_bracket";
    run.edit("create_part", json!({ "part": part }));
    let made = |tool: &str, mut input: Value| {
        input["part"] = json!(part);
        run.edit(tool, input);
    };
    // An upright plate with a bore for the motor's collar, on a wide foot.
    let foot =
        json!({ "id": "r", "rect": { "centre_mm": [0, 0], "length_mm": 40, "width_mm": 40 } });
    let upright =
        json!({ "id": "r", "rect": { "centre_mm": [0, 21], "length_mm": 32, "width_mm": 32 } });
    for (id, plane, entity, distance, operation) in [
        ("foot", "XY", foot, 5, "new"),
        ("plate", "XZ", upright, 5, "add"),
    ] {
        let sketch = format!("{id}_sketch");
        made(
            "add_sketch",
            json!({ "id": sketch, "intent": "Holds the motor", "on": { "plane": plane },
                    "entities": [entity] }),
        );
        made(
            "add_extrude",
            json!({ "id": id, "intent": "Holds the motor", "profile": sketch,
                    "distance_mm": distance, "operation": operation }),
        );
    }
    let bore = json!({ "id": "bore", "intent": "The motor's collar sits in it",
                       "on": { "face": "plate.end" }, "kind": "plain", "diameter_mm": 13,
                       "at": [{ "id": "a", "at_mm": [0, 21] }] });
    made("add_hole", bore);
    let worst = |slices: &Value, of: &str| -> Option<Value> {
        let all = if of == "model" {
            &slices["checks"]
        } else {
            &slices["preview"]["checks"]
        };
        let checked = all.as_array()?.iter().find(|c| c["part"] == part)?;
        let scored = checked["orientation"]["scoring"] == false;
        (checked["state"] == "checked" && scored).then(|| checked["worst"].clone())
    };
    let slices = run.wait_for(|slices| worst(slices, "model").is_some());
    assert_eq!(worst(&slices, "model").unwrap(), "warn");
    let steps = run.undo();
    let pick = |cmd: &str, args: Value| run.invoke(cmd, args);
    assert_eq!(
        pick("optimize_start", json!({ "part": "nothing" })).unwrap_err()["code"],
        "part_gone"
    );
    assert_eq!(
        pick("optimize_way", json!({ "index": 0 })).unwrap_err()["code"],
        "no_optimization"
    );

    // The click. The best way shows as a preview without another one, and
    // nothing is kept yet.
    pick("optimize_start", json!({ "part": part })).unwrap();
    let slices = run.wait_for(|slices| slices["optimize"]["searching"] == false);
    let found = &slices["optimize"];
    assert_eq!(found["stopped"], Value::Null, "{found}");
    assert_eq!(found["previewing"], true);
    assert_eq!(found["findings"][0]["check"], "horizontal_hole");
    assert_eq!(found["picked"], found["best"]);
    let choices = found["choices"].as_array().unwrap();
    assert_eq!(choices[0]["turned"], false);
    assert_eq!(choices[0]["changes"][0]["kind"], "roof");
    assert_eq!(choices[0]["changes"][0]["check"], "horizontal_hole");
    assert_eq!(run.undo(), steps);
    let waits = pick("optimize_start", json!({ "part": part })).unwrap_err();
    assert_eq!(waits["code"], "optimize_waiting");

    // The way it lies now, with every change it needs, and then without the
    // roof of the bore: the warning is back in the preview.
    pick("optimize_way", json!({ "index": 0 })).unwrap();
    let slices = run.wait_for(|slices| worst(slices, "preview").is_some());
    assert_eq!(worst(&slices, "preview").unwrap(), "pass");
    let all = slices["optimize"]["kept"].as_array().unwrap().len();
    assert_eq!(
        all,
        slices["optimize"]["choices"][0]["changes"]
            .as_array()
            .unwrap()
            .len()
    );
    pick("optimize_change", json!({ "index": 0, "keep": false })).unwrap();
    let slices = run.wait_for(|slices| worst(slices, "preview").is_some());
    assert_eq!(worst(&slices, "preview").unwrap(), "warn");
    assert_eq!(slices["optimize"]["kept"][0], 1);
    // Without any change nothing waits, and there is nothing to apply.
    for index in 1..all {
        pick("optimize_change", json!({ "index": index, "keep": false })).unwrap();
    }
    let slices = run.slices();
    assert_eq!(slices["optimize"]["previewing"], false);
    assert_eq!(slices["preview"], Value::Null);
    let nothing = pick("optimize_accept", json!({ "label": "Optimize" })).unwrap_err();
    assert_eq!(nothing["code"], "no_optimization");
    for index in 0..all {
        pick("optimize_change", json!({ "index": index, "keep": true })).unwrap();
    }

    let label = "Optimize Motor bracket for printing";
    pick("optimize_accept", json!({ "label": label })).unwrap();
    let slices = run.wait_for(|slices| worst(slices, "model").is_some());
    assert_eq!(worst(&slices, "model").unwrap(), "pass");
    assert_eq!(slices["optimize"], Value::Null);
    assert_eq!(run.undo()[0], label);
    assert_eq!(
        run.undo().as_array().unwrap().len(),
        steps.as_array().unwrap().len() + 1
    );

    // A second one finds nothing to do; an edit ends it.
    pick("optimize_start", json!({ "part": part })).unwrap();
    run.wait_for(|slices| slices["optimize"]["searching"] == false);
    pick("optimize_dismiss", json!({})).unwrap();
    assert_eq!(run.slices()["optimize"], Value::Null);
    pick("optimize_start", json!({ "part": part })).unwrap();
    let foot = json!({ "part": part, "id": "foot", "set": { "distance_mm": 6 } });
    run.edit("set_feature", foot);
    assert_eq!(run.slices()["optimize"], Value::Null);
    run.stop();
}

//! A print that went wrong (F-907) on the real geometry worker: the changes
//! that answer each kind of failure, on the parts of `golden/printing` made
//! for PLA on a P1S, and the whole way through the window.
//!
//! The tests need the geometry worker's Python in `ACW_PYTHON`, as those of
//! `rebuild.rs` do.

// Tests may unwrap (.claude/rules/rust.md).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
#[path = "common/printing.rs"]
mod printing;
mod window;

use std::sync::Arc;

use acw_checks::acceptance::is_new;
use acw_checks::{CheckResult, Status};
use acw_core::prints::Cause;
use acw_gateway::testing::{Script, Scripted};
use acw_gateway::{ChatRequest, Part};
use acw_tools::optimize::Left;
use acw_tools::{CommandPath, FailureSearch, fixable};
use printing::{checked, hand, make, printing, undo};
use serde_json::{Value, json};

/// What answers a print of `part` that went wrong by `cause`.
fn answers(path: &mut CommandPath, part: &str, cause: Cause) -> FailureSearch {
    let before = path.transactions().state().clone();
    let mut search = path.print_failure(part, cause);
    while path.search_print_failure(&mut search) {}
    assert!(search.stopped().is_none(), "{part}: {:?}", search.stopped());
    // The search changes nothing.
    assert_eq!(path.transactions().state(), &before, "{part}");
    search
}

fn labels(search: &FailureSearch) -> Vec<&str> {
    let cures = search.cures().iter();
    cures.map(|cure| cure.fix.label.as_str()).collect()
}

fn results(path: &mut CommandPath, part: &str) -> Vec<CheckResult> {
    let measure = checked(path, &json!({ "part": part }));
    serde_json::from_value(measure["results"].clone()).unwrap()
}

/// Each change works when it is made: the checks find nothing they did not
/// find before, or just the warning the change names.
fn each_works(cause: Cause) {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    for part in [
        "motor_bracket",
        "overhang_over",
        "wall_over",
        "hollow_over",
        "counterbore_over",
        "island_over",
    ] {
        let search = answers(&mut path, part, cause);
        let before = results(&mut path, part);
        for cure in search.cures() {
            assert!(!cure.sources.is_empty(), "{part}: {}", cure.fix.label);
            make(&mut path, "A change after a failed print", &cure.fix.calls);
            let new: Vec<CheckResult> = results(&mut path, part)
                .into_iter()
                .filter(fixable)
                .filter(|now| is_new(before.iter().find(|was| was.check == now.check), now))
                .collect();
            let named: Vec<CheckResult> = cure.brings.iter().cloned().collect();
            assert_eq!(new, named, "{part}: {}", cure.fix.label);
            undo(&mut path);
        }
    }
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn what_answers_a_part_that_came_off_works() {
    each_works(Cause::CameOff);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn what_answers_a_lifted_corner_works() {
    each_works(Cause::CornerLifted);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn what_answers_something_that_sagged_works() {
    each_works(Cause::Sagged);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn what_answers_a_break_along_a_layer_works() {
    each_works(Cause::BrokeAlongLayer);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn what_answers_a_break_elsewhere_works() {
    each_works(Cause::BrokeElsewhere);
}

/// Without a named load the ways to lie go by the part's shape, not by its
/// longest side alone: this slab stood on its edge, with the layers along its
/// longest side, and still broke between two of them. So something pulled
/// across them, and lying flat helps. A load the user names decides alone.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_part_that_broke_across_its_longest_side_is_laid_down_too() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let part = "slab";
    let sides =
        json!({ "id": "r", "rect": { "centre_mm": [0, 0], "length_mm": 60, "width_mm": 55 } });
    for (tool, input) in [
        ("create_part", json!({ "part": part })),
        (
            "add_sketch",
            json!({ "part": part, "id": "outline", "intent": "The slab", "on": { "plane": "XY" },
                    "entities": [sides] }),
        ),
        (
            "add_extrude",
            json!({ "part": part, "id": "body", "intent": "The slab", "profile": "outline",
                    "distance_mm": 10, "operation": "new" }),
        ),
        (
            "set_target",
            json!({ "part": part, "printer": "bambu-lab-p1s", "material": "pla" }),
        ),
        ("set_orientation", json!({ "part": part, "up": "+Y" })),
    ] {
        let made = hand(&mut path, tool, &input);
        assert!(made.ok, "{tool}: {made:?}");
    }
    let mut turned = |load: Option<&str>| {
        if let Some(load) = load {
            let input = json!({ "part": part, "load": load });
            assert!(hand(&mut path, "set_orientation", &input).ok);
        }
        let search = answers(&mut path, part, Cause::BrokeAlongLayer);
        let found = search.load().unwrap();
        assert_eq!(found.named, load.is_some());
        assert_eq!(found.axis.name(), load.unwrap_or("X"));
        labels(&search)
            .iter()
            .any(|label| label.starts_with("Turn"))
    };
    assert!(turned(None));
    assert!(!turned(Some("X")));
    assert!(turned(Some("Y")));
}

/// The ticket's acceptance on the motor bracket of the mockup: each kind of
/// failure has at least one change, or the design is not its cause.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn each_failure_of_the_motor_bracket_has_an_answer() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let part = "motor_bracket";
    let on_its_back = "Turn the part: lay it on foot.side[f2]";
    let foot = "Give the 4 edges the part stands on a chamfer of 0.4 mm";
    let petg = "Print it in PETG instead of PLA";
    let expected: [(Cause, &[&str]); 6] = [
        (Cause::CameOff, &[on_its_back]),
        (Cause::CornerLifted, &[foot, on_its_back]),
        (Cause::Sagged, &["Give bore a teardrop top", on_its_back]),
        (Cause::Strings, &[]),
        (Cause::BrokeAlongLayer, &[on_its_back, petg]),
        (Cause::BrokeElsewhere, &[petg]),
    ];
    for (cause, changes) in expected {
        let search = answers(&mut path, part, cause);
        assert_eq!(labels(&search), changes, "{cause:?}");
        assert_eq!(search.may_be_the_design(), !changes.is_empty(), "{cause:?}");
        let outside = acw_tools::print_failure::not_the_design(cause);
        assert!(!outside.is_empty(), "{cause:?}");
    }
    // The longest side takes the most of the load nobody named.
    let search = answers(&mut path, part, Cause::BrokeAlongLayer);
    let load = search.load().unwrap();
    assert_eq!(
        serde_json::to_value(load.axis).unwrap(),
        json!("X"),
        "{load:?}"
    );
    assert!(!load.named);
    let search = answers(&mut path, part, Cause::CornerLifted);
    assert_eq!(search.load(), None);
}

/// A wall that printed and then broke gets as thick as one that carries a
/// load, although the checks find nothing wrong with it. The load the user
/// named says which way the layers should run.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn what_broke_gets_thicker_walls_and_rounded_corners() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let search = answers(&mut path, "wall_over", Cause::BrokeElsewhere);
    assert_eq!(
        labels(&search),
        [
            "Round 2 inside corners with a radius of 2 mm",
            "Set rib_sketch's width to 2 mm instead of 0.6 mm",
            "Print it in PETG instead of PLA",
        ]
    );

    let search = answers(&mut path, "corner_over", Cause::BrokeAlongLayer);
    let load = search.load().unwrap();
    assert!(load.named, "{load:?}");
    assert_eq!(serde_json::to_value(load.axis).unwrap(), json!("Z"));
    assert_eq!(labels(&search)[0], "Turn the part: lay it on post.end");

    // What stays says why.
    let search = answers(&mut path, "rim_over", Cause::BrokeElsewhere);
    let left: Vec<String> = search.left().iter().map(Left::label).collect();
    assert_eq!(
        left,
        ["The corner between head.start and foot.side[c] stays: a screw's washer needs the room"]
    );
}

/// A part of ABS that lifted gets a plastic that pulls less, with the heat
/// each stands. One of PLA gets none: nothing pulls less.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn another_material_answers_what_the_shape_does_not() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let of = |search: &FailureSearch| -> Option<Value> {
        let cures = search.cures().iter();
        let mut of = cures.map(|cure| serde_json::to_value(&cure.fix.action).unwrap());
        of.find(|action| action["kind"] == "material")
    };
    let search = answers(&mut path, "hole_ok", Cause::CornerLifted);
    assert_eq!(of(&search), None);

    let abs = json!({ "part": "hole_ok", "material": "abs" });
    assert!(hand(&mut path, "set_target", &abs).ok);
    let other = of(&answers(&mut path, "hole_ok", Cause::CornerLifted)).unwrap();
    assert_eq!(other["name"], "PETG");
    assert_eq!([&other["was_heat_c"], &other["heat_c"]], [87.0, 71.0]);
    // PETG holds more across its layers than ABS too.
    let stronger = of(&answers(&mut path, "hole_ok", Cause::BrokeAlongLayer)).unwrap();
    assert_eq!([&stronger["was_z_mpa"], &stronger["z_mpa"]], [28.0, 35.0]);
}

/// A photo of 64 x 48 pixels on the user's disk.
fn a_photo(folder: &std::path::Path) -> std::path::PathBuf {
    let path = folder.join("IMG_0042.jpg");
    let photo = image::RgbImage::from_pixel(64, 48, image::Rgb([200, 120, 40]));
    photo.save(&path).unwrap();
    path
}

/// The text of the last message in `request`, and how many images it has.
fn sent(request: &ChatRequest) -> (String, usize) {
    let parts = &request.messages.last().unwrap().parts;
    let texts = parts.iter().filter_map(|part| match part {
        Part::Text(text) => Some(text.as_str()),
        _ => None,
    });
    let images = parts.iter().filter(|p| matches!(p, Part::Image(_)));
    (texts.collect::<Vec<_>>().join("\n"), images.count())
}

/// The whole way in the window: a print of a bracket in PLA breaks along a
/// layer, the user says so with a photo, looks at a change, takes it, prints
/// again, and the new record names the failed one. The assistant gets the
/// photo only on the click that says so.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_failed_print_leads_to_a_changed_part_and_the_next_print_names_it() {
    let scratch = tempfile::tempdir().unwrap();
    let model = Arc::new(Scripted::new(
        "scripted",
        [Script::reply(&["One."]), Script::reply(&["Two."])],
    ));
    let run = window::start(scratch.path(), Some(model.clone()));
    let part = "arm";
    run.edit("create_part", json!({ "part": part }));
    let entity =
        json!({ "id": "r", "rect": { "centre_mm": [0, 0], "length_mm": 10, "width_mm": 12 } });
    run.edit(
        "add_sketch",
        json!({ "part": part, "id": "outline", "intent": "The arm", "on": { "plane": "XY" },
                "entities": [entity] }),
    );
    run.edit(
        "add_extrude",
        json!({ "part": part, "id": "body", "intent": "The arm", "profile": "outline",
                "distance_mm": 60, "operation": "new" }),
    );
    let pla = json!({ "printer": "bambu-lab-p1s", "material": "pla" });
    run.change(
        "edit_call",
        json!({ "tool": "set_target", "input": pla, "label": "Target", "confirmed": true }),
    );
    run.wait_for(|_| run.status(part) == "checked" || run.status(part) == "print_ready");

    // F-907: the photo waits in the cache until the record names it.
    let photo = acw_app::photo::take(&run.project, &a_photo(scratch.path())).unwrap();
    let kept = run.project.join("references").join(&photo.file);
    assert!(!kept.exists());
    let failed = json!({ "part": part, "result": "failed", "note": "Snapped at the foot",
                         "failure": { "cause": "broke_along_layer", "photo": photo.file } });
    run.edit("record_print", failed);
    assert!(kept.is_file());
    let ignored = std::fs::read_to_string(run.project.join("references/.gitignore")).unwrap();
    assert!(ignored.contains("/*.jpg") && !ignored.contains(&photo.file));
    let print = run.part(part)["prints"][0].clone();
    assert_eq!(print["failure"]["cause"], "broke_along_layer");
    assert_eq!(
        print["failure"]["photo"],
        json!({ "file": photo.file, "missing": false })
    );
    assert_eq!(print["answers"], Value::Null);
    let record = print["id"].as_u64().unwrap();

    // The changes that answer it. None shows by itself.
    let none = run
        .invoke("fix_print", json!({ "record": 77 }))
        .unwrap_err();
    assert_eq!(none["code"], "no_print_failure");
    run.invoke("fix_print", json!({ "record": record }))
        .unwrap();
    let slices = run.wait_for(|slices| slices["fixes"]["searching"] == false);
    let fixes = &slices["fixes"];
    assert_eq!(
        (&fixes["error"], &fixes["finding"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(fixes["previewing"], Value::Null);
    let about = &fixes["print"];
    assert_eq!(about["part"], part);
    assert_eq!(about["cause"], "broke_along_layer");
    assert_eq!(about["note"], "Snapped at the foot");
    assert_eq!(about["changed"], false);
    assert_eq!(about["load"], json!({ "axis": "Z", "named": false }));
    assert_eq!(
        about["outside"][0]["sources"][0]["url"]
            .as_str()
            .map(|u| u.starts_with("https://")),
        Some(true)
    );
    let listed = fixes["fixes"].as_array().unwrap();
    let remedies: Vec<&Value> = listed.iter().map(|fix| &fix["remedy"]).collect();
    assert_eq!(remedies, ["along_layers", "stronger"], "{listed:#?}");

    // The assistant hears what the app found, and sees no photo.
    let ask = |photo: bool| {
        let before = model.requests().len();
        run.invoke(
            "chat_ask_print",
            json!({ "text": "Why did it break?", "photo": photo }),
        )
        .unwrap();
        run.wait_for(|slices| slices["chat"]["turn"] == Value::Null);
        assert_eq!(model.requests().len(), before + 1);
        sent(model.requests().last().unwrap())
    };
    let (text, images) = ask(false);
    assert_eq!(images, 0);
    for said in [
        "it broke along a layer",
        "\"Snapped at the foot\"",
        "There is no photo with this message.",
        "The app went by its shape: most of the load along Z, its longest side,",
        "1. Turn the part: lay it on ",
        "\"tool\":\"set_orientation\"",
        "2. Print it in PETG instead of PLA",
        "\"material\":\"petg\"",
        "slicer: the nozzle is too cold",
        "Why did it break?",
    ] {
        assert!(text.contains(said), "{said:?} is not in {text}");
    }

    // With the click that says so it gets the photo, and the conversation
    // counts as one that read text from outside (NF-12).
    run.invoke("fix_print", json!({ "record": record }))
        .unwrap();
    run.wait_for(|slices| slices["fixes"]["searching"] == false);
    let (text, images) = ask(true);
    assert_eq!(images, 1);
    assert!(text.contains("Their photo of the print is attached."));
    let slices = run.slices();
    let message = &slices["chat"]["messages"][2];
    assert_eq!(message["text"], "Why did it break?");
    assert_eq!(message["images"][0]["name"], "print.jpg");
    assert!(
        message["facts"]
            .as_str()
            .unwrap()
            .starts_with("[From the app")
    );

    // The user takes the other material, which its own click confirms.
    run.invoke("fix_print", json!({ "record": record }))
        .unwrap();
    run.wait_for(|slices| slices["fixes"]["searching"] == false);
    run.invoke("fix_preview", json!({ "index": 1 })).unwrap();
    let steps = run.undo().as_array().unwrap().len();
    run.invoke("fix_accept", json!({ "label": "Print the arm in PETG" }))
        .unwrap();
    assert_eq!(run.undo().as_array().unwrap().len(), steps + 1);
    assert_eq!(
        run.part(part)["made_for"]["target"]["material"]["id"],
        "petg"
    );
    run.wait_for(|_| run.status(part) == "checked" || run.status(part) == "print_ready");

    // The next print names the one it answers, also after the project opens
    // again.
    run.edit("record_print", json!({ "part": part, "result": "ok" }));
    let look = || {
        let print = run.part(part)["prints"][0].clone();
        assert_eq!(print["answers"]["id"], record);
        assert_eq!(print["answers"]["cause"], "broke_along_layer");
    };
    look();
    run.invoke("project_close", json!({})).unwrap();
    run.invoke("project_open", json!({ "folder": run.project }))
        .unwrap();
    look();
    assert!(kept.is_file());

    // It broke later: the record says so, and what does not fit is no
    // failure of the print.
    let second = run.part(part)["prints"][0]["id"].clone();
    run.edit(
        "report_failure",
        json!({ "record": second, "cause": "broke_elsewhere" }),
    );
    let print = run.part(part)["prints"][0].clone();
    assert_eq!(
        (&print["result"], &print["failure"]["photo"]),
        (&json!("failed"), &Value::Null)
    );
    run.edit(
        "report_failure",
        json!({ "record": second, "cause": "does_not_fit" }),
    );
    let print = run.part(part)["prints"][0].clone();
    assert_eq!(
        (&print["result"], &print["failure"]),
        (&json!("ok"), &Value::Null)
    );

    // A clone lacks the photo, since git leaves it out. The same one picked
    // again is back, and what the form says beside it can be saved without.
    run.invoke("project_close", json!({})).unwrap();
    std::fs::remove_dir_all(run.project.join(".cache")).unwrap();
    std::fs::remove_file(&kept).unwrap();
    run.invoke("project_open", json!({ "folder": run.project }))
        .unwrap();
    let missing = || run.part(part)["prints"][1]["failure"]["photo"]["missing"].clone();
    assert_eq!(missing(), true);
    let said = json!({ "record": record, "cause": "broke_along_layer", "photo": photo.file });
    run.edit("report_failure", said.clone());
    assert_eq!(missing(), true);
    let again = acw_app::photo::take(&run.project, &a_photo(scratch.path())).unwrap();
    assert_eq!(again.file, photo.file);
    run.edit("report_failure", said);
    assert!(kept.is_file());
    assert_eq!(missing(), false);
    run.stop();
}

/// The checks of a part whose print went wrong stay as they are: a failure is
/// about the print, not the part.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_part_that_passes_every_check_can_still_fail() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let part = "hollow_ok";
    let failed = json!({ "part": part, "result": "failed", "failure": { "cause": "strings" } });
    assert!(hand(&mut path, "record_print", &failed).ok);
    let now = results(&mut path, part);
    assert!(now.iter().all(|r| r.status != Status::Fail));
    let search = answers(&mut path, part, Cause::Strings);
    assert!(search.cures().is_empty() && !search.may_be_the_design());
}

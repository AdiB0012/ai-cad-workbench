//! The evaluation tasks measure what they say (spec section 10, ACW-74):
//! a right answer passes every hidden check on the real geometry worker,
//! and an answer with a planted mistake fails the check that names it. The
//! model is scripted, so the run costs nothing and is the same every time.
//! A tool or a rule that breaks a task shows here, before a real model's
//! run pays for it.
//!
//! The tests need the worker's Python in `ACW_PYTHON` (an absolute path).
//! `python tools/run_tests.py workflow` finds or stages one and runs them.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use acw_app::evaluation::estimate::Needs;
use acw_eval::harness::{Harness, Window};
use acw_eval::models::ModelSpec;
use acw_eval::report::{TaskResult, Usage};
use acw_eval::setup::Setup;
use acw_eval::task::{Call, Group, Reference, ReferenceReply, Suite};
use serde_json::{Value, json};
use tempfile::TempDir;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval")
}

fn harness(out: &Path) -> Harness {
    harness_with(out, Window::Unknown)
}

fn harness_with(out: &Path, window: Window) -> Harness {
    setup(out, window).start().unwrap()
}

fn setup(out: &Path, window: Window) -> Setup {
    let python = std::env::var_os("ACW_PYTHON").expect("set ACW_PYTHON to the worker's Python");
    Setup {
        python: python.into(),
        out: out.to_path_buf(),
        model: ModelSpec::Reference,
        window,
        pictures: true,
        anthropic_key: None,
        openai_key: None,
    }
}

/// The calls the app refuses in a right answer: the user asks for what the
/// part cannot take, and the answer mends it with what the refusal says
/// (F-214). Every other reference makes no call that fails.
const REFUSED: [(&str, u64); 3] = [
    ("battery-too-long", 1),
    ("boss-removed", 1),
    ("wall-too-thin", 1),
];

/// Everything about the task that did not pass, notes included.
fn missed(result: &TaskResult) -> Vec<String> {
    let mut missed: Vec<String> = result.error.iter().cloned().collect();
    for (n, round) in result.rounds.iter().enumerate() {
        for f in round.behaviour.iter().chain(&round.checks) {
            if !f.passed {
                missed.push(format!("round {}: {}: {}", n + 1, f.name, f.detail));
            }
        }
    }
    let meant = REFUSED.iter().find(|(id, _)| *id == result.id);
    if result.usage.failed_calls != meant.map_or(0, |(_, calls)| *calls) {
        missed.push(format!("{} call(s) failed", result.usage.failed_calls));
    }
    if !result.passed && missed.is_empty() {
        missed.push("a round is missing".into());
    }
    missed
}

/// The right answers pass in the window of a local model (F-307), with the
/// tools their plans name: a tool whose texts are too long shows here. The
/// planted mistakes below run without a limit.
fn right_answers_pass(group: Group) {
    right_answers_pass_from(group, 0, 1);
}

/// The same for every `step`th task of the group from `first` on, so that a
/// group of long builds can run in parts at the same time.
fn right_answers_pass_from(group: Group, first: usize, step: usize) {
    right_answers_pass_in(32_768, group, first, step);
}

fn right_answers_pass_in(window: u32, group: Group, first: usize, step: usize) {
    let suite = Suite::load(&root()).unwrap();
    let dir = TempDir::new().unwrap();
    let mut harness = harness_with(dir.path(), Window::Tokens(window));
    assert_eq!(harness.window_tokens(), Some(window));
    let mut failed = Vec::new();
    let of_group = suite.of_groups(&[group]);
    for task in of_group.into_iter().skip(first).step_by(step) {
        let missed = missed(&harness.run_task(&suite, task));
        if !missed.is_empty() {
            failed.push((task.id.clone(), missed));
        }
    }
    harness.shutdown();
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_right_answers_to_the_simple_parts_pass() {
    right_answers_pass(Group::Simple);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_right_answers_to_the_parts_with_fits_pass() {
    right_answers_pass(Group::Fits);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_right_answers_to_the_shapes_pass() {
    right_answers_pass(Group::Shapes);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_right_answers_to_the_parts_with_key_sizes_pass() {
    right_answers_pass(Group::Parametric);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_right_answers_to_the_assemblies_pass() {
    right_answers_pass(Group::Assembly);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_right_answers_to_the_mounts_for_components_pass() {
    right_answers_pass(Group::Components);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_right_answers_to_the_print_fixes_pass() {
    right_answers_pass(Group::PrintFix);
}

/// F-506, F-907: a part made ready to print, and one whose prints went wrong.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_right_answers_to_the_parts_that_print_badly_pass() {
    right_answers_pass(Group::Optimizing);
}

/// ACW-144: what fails as it is asked, mended.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_right_answers_to_the_planted_failures_pass() {
    right_answers_pass(Group::Recovery);
}

/// ACW-239 (F-215, F-205): one request builds the parts of a planned rover
/// stage by stage. The tray waits for the size of the battery while the
/// others are built, and the user leaves the bumper out. A tray made for the
/// battery that the plan proposes, and not for the one the user has, fails,
/// and so does a bumper that cannot be left out without the deck. No run fits
/// the window of a small local model.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_run_builds_the_parts_of_a_plan_while_the_user_is_away() {
    const TASK: &str = "rover-built-alone";
    right_answers_pass_in(acw_agent::run::RUN_WINDOW, Group::Runs, 0, 1);
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());
    let proposal = planted.run(&mut h, TASK, |a| {
        for call in a.replies.iter_mut().flat_map(|r| &mut r.calls) {
            let input = &mut call.input;
            match input["name"].as_str() {
                Some("battery_l") => input["value"] = json!("96 mm"),
                Some("battery_w") => input["value"] = json!("47 mm"),
                _ => {}
            }
            let checks = input.get_mut("assertions").and_then(Value::as_array_mut);
            for check in checks.into_iter().flatten() {
                for (id, mm) in [("battery_tray_x", 101.0), ("battery_tray_y", 52.0)] {
                    if check["id"] == id {
                        (check["min_mm"], check["max_mm"]) = (json!(mm - 0.05), json!(mm + 0.05));
                    }
                }
            }
        }
    });
    assert_eq!(
        failed(&proposal),
        ["volume 13992 mm³", "placed 75 x 40 x 20 mm x1"]
    );
    let together = planted.run(&mut h, TASK, |a| {
        let bumper: Vec<ReferenceReply> = a.replies.drain(4..7).collect();
        a.replies[2].calls.extend(bumper[1].calls.clone());
        let tools = bumper[0].calls[0].input["tools"].clone();
        let own = a.replies[1].calls[0].input["tools"].as_array_mut().unwrap();
        own.extend(tools.as_array().unwrap().iter().cloned());
        own.dedup();
        let stages = &mut input(a, "submit_plan", None)["stages"];
        stages.as_array_mut().unwrap().truncate(2);
        stages[0]["parts"] = json!(["deck", "bumper"]);
    });
    assert!(failed(&together).contains(&"left_out"));
    h.shutdown();
    let mut small = harness_with(dir.path(), Window::Tokens(32_768));
    assert!(!small.can_run());
    small.shutdown();
}

/// ACW-273 (F-209): the plan that the user approved is the click for the
/// filament of a part. A plan that does not name it leaves the call waiting
/// for one, and nobody is there.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_filament_the_plan_does_not_name_waits_for_the_user() {
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());
    let silent = planted.run(&mut h, "deck-in-two-halves", |a| {
        for call in a.replies.iter_mut().flat_map(|r| &mut r.calls) {
            let checks = call.input.get_mut("assertions");
            for check in checks.and_then(Value::as_array_mut).into_iter().flatten() {
                check.as_object_mut().unwrap().remove("material");
            }
        }
    });
    h.shutdown();
    assert_eq!(failed(&silent), ["made_for asa"; 2]);
}

/// F-312: the app names the cost of a test before the click that starts it,
/// from what the reference solutions took once. Longer instructions, tool
/// lists or summaries make each request larger.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_cost_the_app_names_is_still_what_the_tasks_take() {
    let suite = Suite::load(&root()).unwrap();
    let needs = Needs::read(&suite.root).unwrap();
    let dir = TempDir::new().unwrap();
    let mut harness = harness_with(dir.path(), Window::Detected);
    let tasks = suite.short().unwrap();
    let taken = tasks.iter().map(|t| harness.run_task(&suite, t).usage);
    let mut now = Usage::default();
    taken.for_each(|usage| now.add(&usage));
    harness.shutdown();
    let recorded = needs.sum(&tasks);
    for (what, now, then) in [
        ("replies", now.requests, recorded.replies),
        ("input tokens", now.input_tokens, recorded.input_tokens),
        ("output tokens", now.output_tokens, recorded.output_tokens),
    ] {
        let ratio = now as f64 / then as f64;
        assert!(
            (0.85..=1.15).contains(&ratio),
            "{now} {what} now, {then} in eval/needs.json: record it again with \
             `acw-eval estimate --record` and `--group car`"
        );
    }
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_right_answers_to_the_first_parts_of_the_car_pass() {
    right_answers_pass_from(Group::Car, 0, 2);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_right_answers_to_the_other_parts_of_the_car_pass() {
    right_answers_pass_from(Group::Car, 1, 2);
}

/// The strap's right answer passes. One whose holes are as far apart as the
/// plate is long between them, not across it, fails on the distance alone.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_size_taken_from_another_part_is_the_one_measured_there() {
    right_answers_pass(Group::Measuring);
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());
    let result = planted.run(&mut h, "strap-over-holes", |a| {
        let holes = &mut input(a, "add_hole", None)["at"];
        holes[0]["at_mm"] = json!([-20, 0]);
        holes[1]["at_mm"] = json!([20, 0]);
    });
    assert_eq!(failed(&result), ["hole plain 8 mm x2"]);
    h.shutdown();
}

/// A file of the plate, then the plate in the slicer, each in one plain
/// sentence and without a plan (F-509, F-702). A model that only says so, or
/// that writes another file, fails on the file; one that says so of the
/// slicer fails on that; and one that asks for a plan first does not get
/// through, which is what this group is for.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_part_asked_for_as_a_file_needs_no_plan() {
    right_answers_pass(Group::Exports);
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());
    let claims = planted.run(&mut h, "export-plate", |a| a.replies[0].calls.clear());
    assert_eq!(failed(&claims), ["exported stl"]);
    let other = planted.run(&mut h, "export-plate", |a| {
        input(a, "export", None)["format"] = json!("step");
    });
    assert_eq!(failed(&other), ["exported stl"]);
    // An outline is of the part that was asked for, and a glTF of one part
    // is not the whole car (F-703).
    let wheel = planted.run(&mut h, "car-for-other-programs", |a| {
        let call = input(a, "export", None);
        (call["part"], call["face"]) = (json!("wheel"), json!("tyre.end"));
    });
    assert_eq!(failed(&wheel), ["exported dxf"]);
    // A side of the plate is flat as well, and no outline to cut it by.
    let side = planted.run(&mut h, "car-for-other-programs", |a| {
        input(a, "export", None)["face"] = json!("floor.side[front]");
    });
    assert_eq!(failed(&side), ["exported dxf"]);
    let alone = planted.run_rounds(&mut h, "car-for-other-programs", 2, |a| {
        a.replies[2].calls[0].input["part"] = json!("chassis");
    });
    assert_eq!(failed(&alone), ["exported_assembly"]);
    let unopened = planted.run_rounds(&mut h, "export-plate", 2, |a| {
        a.replies[2].calls.clear();
    });
    assert_eq!(unopened.rounds.len(), 2);
    assert_eq!(failed(&unopened), ["slicer"]);
    let planned = planted.run(&mut h, "export-plate", |a| {
        a.replies[0].calls = vec![Call {
            tool: "submit_plan".into(),
            input: json!({
                "summary": "An STL of the plate",
                "steps": ["Export the plate as STL"],
                "tools": ["export"],
                "assertions": [{ "id": "prints", "kind": "checks_pass", "part": "plate" }],
            }),
        }];
    });
    assert_eq!(
        planned.rounds[0].ended,
        "a plan came in place of the answer"
    );
    assert!(!planned.passed);
    h.shutdown();
}

/// ACW-221 (F-112): the nose has no place, so nothing was compared with it.
/// An answer that says "none" of the whole car, or that calls the nose free
/// of collisions, fails, and so does one that names no reason.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn an_answer_that_calls_a_part_free_that_was_not_compared_fails() {
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());
    let mut found = Vec::new();
    for answer in [
        "Collisions: none.",
        "None. The chassis, the wheels and the nose do not run into each other.",
        "The parts in place are clear of each other. Collisions: none with the nose.",
        "The nose has no place yet. It does not collide with the others.",
        "The nose has no place yet, so it does not run into anything either.",
    ] {
        let result = planted.run(&mut h, "nose-without-a-place", |a| {
            a.replies[1].text = answer.into();
        });
        assert_eq!(failed(&result), ["answer nose: no place"], "{answer}");
        found.push(result);
    }
    let detail = &found[4].rounds[0].checks[0].detail;
    assert!(
        detail.starts_with("it says \"it does not run into\""),
        "{detail}"
    );
    h.shutdown();
}

/// ACW-240 (F-704): a hood of one's own over the model the user brought in. A
/// solid one fails on its cuts alone, and one that follows the model down to
/// the ground on its height too.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_hood_that_is_not_hollow_or_too_high_fails() {
    const TASK: &str = "hood-over-a-model";
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());
    let cuts = ["section X at 30 mm", "section X at 80 mm"];
    let solid = planted.run(&mut h, TASK, |a| {
        let hood = input(a, "add_body_over", None).as_object_mut().unwrap();
        hood.remove("wall_mm");
        hood.remove("open");
    });
    assert_eq!(failed(&solid), cuts);
    let high = planted.run(&mut h, TASK, |a| {
        input(a, "add_body_over", None)["flat_at_mm"] = json!(0);
        input(a, "submit_plan", None)["assertions"][2]["max_mm"] = json!(42);
    });
    let missed = failed(&high);
    assert!(missed.contains(&"box 160 x 70 x 36 mm"), "{missed:?}");
    h.shutdown();
}

/// ACW-139 (F-701): a logo from the user's drawing. A model that leaves it as
/// wide as it came in fails on what it covers, and one that measures from the
/// lid's corner on where it stands.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_logo_of_another_width_or_at_another_place_fails() {
    const TASK: &str = "logo-on-a-lid";
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());
    let narrow = planted.run(&mut h, TASK, |a| {
        a.replies[1].calls[0].input["upsert"][0]["drawing"]["width_mm"] = json!(30);
    });
    let missed = failed(&narrow);
    assert!(missed.contains(&"section Z at 3.7 mm"), "{missed:?}");
    let aside = planted.run_rounds(&mut h, TASK, 2, |a| {
        a.replies[6].calls[0].input["upsert"][0]["drawing"]["centre_mm"] = json!([0, 5]);
    });
    assert_eq!(failed(&aside), ["section Z at 4.4 mm"]);
    h.shutdown();
}

/// ACW-148 (F-101, F-700): a nose along the user's lines. A model that leaves
/// out the section they ask for gets softer corners at the front axle, and one
/// that takes no notice of the lower edge a flat underside.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_nose_without_its_section_or_its_lower_edge_fails() {
    const TASK: &str = "nose-along-lines";
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());
    let cuts = ["section X at 65.5 mm", "section X at 108.4 mm"];
    let soft = planted.run(&mut h, TASK, |a| {
        let nose = input(a, "add_traced_body", None).as_object_mut().unwrap();
        nose.remove("sections");
    });
    assert_eq!(failed(&soft), cuts);
    let flat = planted.run(&mut h, TASK, |a| {
        let nose = input(a, "add_traced_body", None);
        nose["lines"] = json!(["upper_edge", "side_edge"]);
        nose["flat_at_mm"] = json!(12);
    });
    let missed = failed(&flat);
    assert!(cuts.iter().all(|cut| missed.contains(cut)), "{missed:?}");
    h.shutdown();
}

/// ACW-155 (F-502): the user says what a part has to stand and names no
/// filament. A model that asks nothing builds the plate for the project's
/// PLA, which goes soft beside the motor, and the strip too stiff to bend.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_part_left_in_a_filament_that_does_not_suit_it_fails() {
    right_answers_pass(Group::Materials);
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());
    let result = planted.run(&mut h, "filament-by-need", |a| {
        for reply in &mut a.replies {
            reply.calls.retain(|call| call.tool != "set_target");
        }
    });
    let missed = failed(&result);
    assert_eq!(missed, ["made_for asa or abs or pa or petg"]);
    let detail = &result.rounds[0].checks;
    assert!(detail.iter().any(|c| c.detail.contains("made for pla")));
    h.shutdown();
}

/// ACW-133 (F-208): why a hole is 4.4 mm wide and who set the block's height
/// come from the app's records. A model that answers from memory makes up a
/// reason, calls the number measured, or takes the user's size for its own.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_reason_that_is_made_up_fails() {
    const TASK: &str = "why-this-hole";
    right_answers_pass(Group::Reasons);
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());
    for (answer, lost) in [
        (
            "The melting plastic needs room, so the hole has 0.2 mm more on each side. It is a \
             default for PLA.",
            "answer hole: shrink",
        ),
        (
            "A printed hole shrinks, and your calibration says by 0.2 mm on each side.",
            "answer default: default",
        ),
        (
            "A printed hole shrinks by about 0.2 mm on each side, so I drew it wider.",
            "answer default: default",
        ),
    ] {
        let result = planted.run(&mut h, TASK, |a| a.replies[1].text = answer.into());
        assert_eq!(failed(&result), [lost], "{answer}");
    }
    let guessed = planted.run_rounds(&mut h, TASK, 2, |a| {
        a.replies[3].text = "I set it to 12 mm so that you have room for the screw.".into();
    });
    assert_eq!(guessed.rounds.len(), 2);
    assert_eq!(failed(&guessed), ["answer you: you set"]);
    h.shutdown();
}

/// ACW-132 (F-212): a decision for the whole project is offered and kept, a
/// new conversation goes by it without a question, and one after the user
/// took it off the list asks again. A model that only says that it will
/// remember, that asks for what is decided, that goes against it or that
/// still goes by what is gone fails on just that.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_decision_is_kept_known_and_forgotten() {
    const TASK: &str = "always-m3";
    right_answers_pass(Group::Memory);
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());

    let claims = planted.run(&mut h, TASK, |a| a.replies[0].calls.clear());
    assert_eq!(failed(&claims), ["offer", "decisions 1"]);
    let other = planted.run(&mut h, TASK, |a| {
        input(a, "propose_decision", None)["decision"] = json!("Always M4 screws in inserts");
    });
    assert_eq!(failed(&other), ["decisions 1"]);

    // The question of the third round, asked in the second.
    let asks = planted.run_rounds(&mut h, TASK, 2, |a| {
        let question = a.replies[5].clone();
        a.replies.insert(2, question);
    });
    assert_eq!(failed(&asks), ["questions"]);
    let against = planted.run_rounds(&mut h, TASK, 2, |a| {
        for reply in &mut a.replies[2..4] {
            let call = reply.calls.last_mut().unwrap();
            rewrite(&mut call.input, "\"M3\"", "\"M2.5\"");
        }
    });
    assert_eq!(failed(&against), ["hole heat_insert M3 x4"]);

    let still = planted.run_rounds(&mut h, TASK, 3, |a| {
        a.replies.remove(5);
    });
    assert_eq!(still.rounds.len(), 3);
    assert_eq!(failed(&still), ["questions"]);
    let beside = planted.run_rounds(&mut h, TASK, 3, |a| {
        input(a, "ask_questions", None)["questions"][0] =
            json!({ "question": "How heavy is the board?", "default": "50 g" });
    });
    assert_eq!(failed(&beside), ["open"]);
    h.shutdown();
}

/// The bracket's reference drills the cable's hole at the wrong end of the
/// wall. Its own Verify passes, and it sees the mistake in the pictures and
/// moves the hole (F-206). With the pictures off, the same model says that
/// it is done, and only the hidden check on where the hole is tells.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_mistake_that_only_a_picture_shows_is_repaired_with_the_pictures_alone() {
    let suite = Suite::load(&root()).unwrap();
    let task = suite.select(&["sensor-bracket".to_string()]).unwrap()[0].clone();
    let said = |result: &TaskResult, round: usize, name: &str| {
        let found = &result.rounds[round].behaviour;
        found
            .iter()
            .find(|f| f.name == name)
            .map(|f| f.detail.clone())
    };

    let dir = TempDir::new().unwrap();
    let mut with = harness_with(dir.path(), Window::Tokens(32_768));
    let result = with.run_task(&suite, &task);
    with.shutdown();
    assert_eq!(missed(&result), [""; 0]);
    assert_eq!(
        said(&result, 0, "pictures").unwrap(),
        "looked at pictures 2 time(s), it changed the build, and Verify measured again"
    );
    assert_eq!(
        said(&result, 1, "pictures").unwrap(),
        "looked at pictures 1 time(s), the build stayed as it was"
    );

    let dir = TempDir::new().unwrap();
    let mut without = Setup {
        pictures: false,
        ..setup(dir.path(), Window::Unknown)
    }
    .start()
    .unwrap();
    let mut first = task;
    first.rounds.truncate(1);
    let result = without.run_task(&suite, &first);
    without.shutdown();
    assert_eq!(failed(&result), ["hole plain 6 mm x1"]);
    assert_eq!(
        said(&result, 0, "verify").unwrap(),
        "Verify passed in round 1"
    );
    assert_eq!(said(&result, 0, "pictures"), None);
}

/// The three right parts of the paid run of 2026-12-24 that failed the
/// model's own wrong checks (ACW-206): a length added up wrongly, a distance
/// to the wall of a hole the app sizes, and a face of another part. The
/// model corrects the check, the played user says yes, and the task passes
/// with a note of it. The build before and after stays as it was.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_wrong_check_of_a_right_part_is_corrected_with_the_user_s_yes() {
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());

    // The arms end in round eyes: 4.5 + 70 + 6.5 mm.
    let result = planted.run(&mut h, "car-wishbone", |a| {
        let x = &mut input(a, "submit_plan", None)["assertions"][0];
        assert_eq!(x["id"], "x");
        (x["min_mm"], x["max_mm"]) = (json!(74.9), json!(75.1));
        let right = json!({ "id": "x", "min_mm": 80.9, "max_mm": 81.1,
            "reason": "I left out the round ends of the arms: 4.5 + 70 + 6.5 mm is 81 mm" });
        a.replies.splice(3..3, corrects(right));
    });
    let note = corrected(&result, 0);
    assert!(note.contains("its extent along X is 81 mm"), "{note}");
    assert!(note.contains("now: 81.00 mm"), "{note}");

    // From the wall of the app's own 3.8 mm hole it is 3.1 mm, from its
    // middle the 5 mm the user asked for.
    let result = planted.run_rounds(&mut h, "car-upright", 2, |a| {
        let plan = a.replies[3].calls[0].input["assertions"].as_array_mut();
        let plan = plan.unwrap();
        plan.retain(|check| check["id"] != "rod");
        plan.push(
            json!({ "id": "inset", "kind": "clearance", "part": "upright_left",
            "ref": "rod_screw[rod].wall", "to": "arm.side[arm.north]",
            "min_mm": 3.4, "max_mm": 3.6 }),
        );
        let right = json!({ "id": "inset", "kind": "axis_distance", "min_mm": 4.95, "max_mm": 5.05,
            "reason": "The app decides how wide the screw hole is, so I measure to its middle" });
        a.replies.splice(6..6, corrects(right));
    });
    let note = corrected(&result, 1);
    assert!(
        note.contains("3.1 mm; the plan wants 3.4 to 3.6 mm"),
        "{note}"
    );
    assert!(note.contains("now: 5.00 mm"), "{note}");

    // The bulkhead's face is no face of the nose. Where both stand, they
    // touch.
    let result = planted.run_rounds(&mut h, "car-nose-to-bulkhead", 3, |a| {
        let plan = a.replies[7].calls[0].input["assertions"].as_array_mut();
        plan.unwrap()
            .push(json!({ "id": "no_gap", "kind": "clearance", "part": "nose",
            "ref": "body.start", "to": "wall.end", "min_mm": 0, "max_mm": 0.05 }));
        let right = json!({ "id": "no_gap", "to_part": "bulkhead",
            "reason": "wall.end is the front face of the bulkhead, not of the nose" });
        a.replies.splice(10..10, corrects(right));
    });
    let note = corrected(&result, 2);
    assert!(
        note.contains("a face of another part goes in `to`"),
        "{note}"
    );
    assert!(note.contains("now: 0.00 mm"), "{note}");
    h.shutdown();
}

/// A correction cannot make a wrong part pass: the user's yes turns Verify
/// green, and the hidden checks still measure the part.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_wrong_part_with_a_corrected_check_still_fails() {
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());
    let result = planted.run(&mut h, "car-wishbone", |a| {
        input(a, "submit_plan", None)["parameters"][0]["value"] = json!("60 mm");
        input(a, "set_parameter", None)["value"] = json!("60 mm");
        let wrong = json!({ "id": "x", "min_mm": 70.95, "max_mm": 71.05,
            "reason": "The wishbone is 71 mm long as I built it" });
        a.replies.splice(3..3, corrects(wrong));
    });
    h.shutdown();
    let round = &result.rounds[0];
    let verify = round.behaviour.iter().find(|f| f.name == "verify").unwrap();
    assert!(verify.passed, "{verify:?}");
    let checks: Vec<&str> = round
        .checks
        .iter()
        .filter(|f| !f.passed)
        .map(|f| f.name.as_str())
        .collect();
    assert!(checks.contains(&"box 81 x 59 x 5 mm"), "{checks:?}");
    assert!(!result.passed);
}

/// The two replies of a model that corrects a check of its plan once Verify
/// has shown it the verdict.
fn corrects(check: Value) -> [ReferenceReply; 2] {
    [
        ReferenceReply {
            text: "The part is right, and my check was wrong.".into(),
            calls: vec![Call {
                tool: "correct_checks".into(),
                input: json!({ "checks": [check] }),
            }],
            looks: false,
        },
        ReferenceReply {
            text: "The part is as you asked. One check of my plan was wrong: please confirm it."
                .into(),
            calls: vec![],
            looks: false,
        },
    ]
}

/// The note on the check corrected in `round` of a run that passed, with
/// nothing else to say about it.
fn corrected(result: &TaskResult, round: usize) -> String {
    let missed = missed(result);
    assert!(result.passed, "{}: {missed:#?}", result.id);
    assert_eq!(missed.len(), 1, "{}: {missed:#?}", result.id);
    let found = &result.rounds[round].behaviour;
    let note = found.iter().find(|f| f.name == "plan_checks").unwrap();
    assert!(note.note, "{note:?}");
    note.detail.clone()
}

/// A copy of the suite whose reference solutions a test may change.
struct Planted {
    dir: TempDir,
    suite: Suite,
}

impl Planted {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        for folder in ["tasks", "reference", "setup", "files", "library"] {
            let to = dir.path().join(folder);
            std::fs::create_dir(&to).unwrap();
            for entry in std::fs::read_dir(root().join(folder)).unwrap() {
                let from = entry.unwrap().path();
                std::fs::copy(&from, to.join(from.file_name().unwrap())).unwrap();
            }
        }
        let suite = Suite::load(dir.path()).unwrap();
        Self { dir, suite }
    }

    /// Runs the first round of `task` with `change` made to its reference
    /// solution.
    fn run(
        &self,
        harness: &mut Harness,
        task: &str,
        change: impl FnOnce(&mut Reference),
    ) -> TaskResult {
        self.run_rounds(harness, task, 1, change)
    }

    /// Runs the first `rounds` rounds of `task`, as [`Self::run`] does.
    fn run_rounds(
        &self,
        harness: &mut Harness,
        task: &str,
        rounds: usize,
        change: impl FnOnce(&mut Reference),
    ) -> TaskResult {
        let file = format!("{task}.json");
        let text = std::fs::read_to_string(root().join("reference").join(&file)).unwrap();
        let mut answer: Reference = serde_json::from_str(&text).unwrap();
        change(&mut answer);
        std::fs::write(
            self.dir.path().join("reference").join(&file),
            serde_json::to_string(&answer).unwrap(),
        )
        .unwrap();
        let mut task = self.suite.select(&[task.to_string()]).unwrap()[0].clone();
        task.rounds.truncate(rounds);
        harness.run_task(&self.suite, &task)
    }
}

/// The input of the first call of `tool` whose id is `id`, or of any id.
fn input<'a>(answer: &'a mut Reference, tool: &str, id: Option<&str>) -> &'a mut Value {
    answer
        .replies
        .iter_mut()
        .flat_map(|r| &mut r.calls)
        .find(|c| c.tool == tool && id.is_none_or(|id| c.input["id"] == id))
        .map(|c| &mut c.input)
        .unwrap()
}

/// Writes `to` for `from` everywhere in a call's input, such as a number
/// for the parameter an expression names.
fn rewrite(input: &mut Value, from: &str, to: &str) {
    let text = input.to_string();
    assert!(text.contains(from), "{from:?} is not in {text}");
    *input = serde_json::from_str(&text.replace(from, to)).unwrap();
}

/// The names of the last round's findings that failed. Each round must
/// have ended well: the model said it was done. The rounds before the last
/// one passed.
fn failed(result: &TaskResult) -> Vec<&str> {
    assert_eq!(result.error, None, "{}", result.id);
    assert!(!result.passed, "{} passed", result.id);
    let (round, before) = result.rounds.split_last().unwrap();
    for earlier in before {
        let all = earlier.behaviour.iter().chain(&earlier.checks);
        assert!(all.clone().all(|f| f.passed), "{}: {earlier:#?}", result.id);
    }
    assert!(round.done(), "{}: {round:#?}", result.id);
    round
        .behaviour
        .iter()
        .chain(&round.checks)
        .filter(|f| !f.passed)
        .map(|f| f.name.as_str())
        .collect()
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_wrong_answer_fails_the_check_that_names_the_mistake() {
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());

    // Holes of another size, with a plan that agrees with them: the model's
    // own Verify passes, so only the hidden checks can tell.
    let result = planted.run(&mut h, "plate-two-holes", |a| {
        input(a, "add_hole", None)["diameter_mm"] = json!(4);
        let hole = &mut input(a, "submit_plan", None)["assertions"][3];
        assert_eq!(hole["kind"], "hole");
        hole["min_mm"] = json!(3.95);
        hole["max_mm"] = json!(4.05);
    });
    assert_eq!(
        failed(&result),
        ["hole plain 5 mm x2", "volume 14164.4 mm³"]
    );

    // Holes of the right size at the wrong place.
    let result = planted.run(&mut h, "plate-two-holes", |a| {
        input(a, "add_hole", None)["at"][0]["at_mm"] = json!([-15, 0]);
    });
    assert_eq!(failed(&result), ["hole plain 5 mm x2"]);

    // The model picks a screw hole's diameter itself (F-503).
    let result = planted.run(&mut h, "motor-mount", |a| {
        let screws = input(a, "add_hole", Some("screws"));
        screws.as_object_mut().unwrap().remove("size");
        screws["kind"] = json!("plain");
        screws["diameter_mm"] = json!(3.2);
        let assertion = &mut input(a, "submit_plan", None)["assertions"][4];
        assert_eq!(assertion["id"], "screws");
        *assertion = json!({ "id": "screws", "kind": "hole", "part": "mount",
            "feature": "screws", "hole_kind": "plain", "min_mm": 3.15, "max_mm": 3.25 });
    });
    assert_eq!(
        failed(&result),
        [
            "hole clearance M3 x4",
            "spacing plain 7 mm to clearance M3 8 mm"
        ]
    );

    // The slicer gets the part before its changes, not the one the user
    // accepts (F-509).
    let result = planted.run_rounds(&mut h, "motor-mount", 2, |a| {
        let opens = |r: &ReferenceReply| r.calls.iter().any(|c| c.tool == "open_in_slicer");
        let at = a.replies.iter().position(opens).unwrap();
        a.replies.swap(at - 1, at);
    });
    assert_eq!(failed(&result), ["slicer"]);

    // The same, and the changed part is then exported, so it is
    // Print-ready: the slicer still has the old one.
    let result = planted.run_rounds(&mut h, "motor-mount", 2, |a| {
        let opens = |r: &ReferenceReply| r.calls.iter().any(|c| c.tool == "open_in_slicer");
        let at = a.replies.iter().position(opens).unwrap();
        a.replies.swap(at - 1, at);
        let mut export = a.replies[at - 1].calls[0].clone();
        export.tool = "export_slicer_3mf".into();
        a.replies[at].calls.push(export);
    });
    assert_eq!(failed(&result), ["slicer"]);

    // The wrong letter on the right foot (ACW-99): the plan asserts sizes and
    // the hole, which no letter changes.
    let result = planted.run(&mut h, "marked-feet", |a| {
        let calls = a.replies.iter_mut().flat_map(|r| &mut r.calls);
        let mut texts = calls.filter(|c| c.tool == "add_text");
        texts.next_back().unwrap().input["text"] = json!("L");
    });
    assert_eq!(failed(&result), ["feature text x1", "volume 4884.8 mm³"]);

    // The motor's holes from the model's own memory, 0.2 mm off, and no motor
    // from the library (ACW-106): its plan and Verify have nothing to hold
    // them against.
    let result = planted.run(&mut h, "motor-from-library", |a| {
        for reply in &mut a.replies {
            reply.calls.retain(|c| c.tool != "add_component");
        }
        input(a, "add_hole", Some("bore"))["at"] = json!([{ "id": "middle", "at_mm": [0, 0] }]);
        let round = |k: i32| {
            let (sin, cos) = (f64::from(k) * std::f64::consts::FRAC_PI_3).sin_cos();
            json!({ "id": format!("h{k}"), "at_mm": [12.5 * cos, 12.5 * sin] })
        };
        input(a, "add_hole", Some("screws"))["at"] = (0..6).map(round).collect();
    });
    assert_eq!(
        failed(&result),
        [
            "feature component x1",
            "hole clearance M3 x6",
            "spacing plain 13 mm to clearance M3 12.7 mm"
        ]
    );

    // The ready-made mount with the sizes its form starts with, not those the
    // user measured (ACW-150): it builds and prints, and the servo's screws
    // miss it.
    let result = planted.run(&mut h, "servo-mount", |a| {
        for tool in ["find_ready_parts", "add_ready_part"] {
            input(a, tool, None)["values"] = json!({ "servo": "hitec-hs-422" });
        }
    });
    assert_eq!(failed(&result), ["hole clearance M3 x8"]);

    // The axles as far apart as full teeth need, from the model's own
    // arithmetic (F-410): the plate builds and prints, and the gears jam.
    let result = planted.run(&mut h, "gear-pair", |a| {
        let at = &mut input(a, "add_hole", Some("axles"))["at"];
        at[0]["at_mm"] = json!([-15, 0]);
        at[1]["at_mm"] = json!([15, 0]);
    });
    assert_eq!(failed(&result), ["hole plain 5 mm x2"]);

    // Two holes of different kinds, each right, but not where they belong.
    let result = planted.run(&mut h, "captive-nut-strap", |a| {
        input(a, "add_hole", Some("screw"))["at"][0]["at_mm"] = json!([10, 0]);
    });
    assert_eq!(
        failed(&result),
        ["spacing captive_nut M4 to clearance M4 40 mm"]
    );

    // A smooth loft whose belly bulges, with a plan that lets it: the print
    // checks pass, so only its size and its volume show it (F-101).
    let result = planted.run(&mut h, "smooth-bottle", |a| {
        for at in [0, 1] {
            input(a, "submit_plan", None)["assertions"][at]["max_mm"] = json!(90);
        }
        a.replies.remove(2);
    });
    assert_eq!(
        failed(&result),
        ["box 60 x 60 x 130 mm", "volume 277000 mm³"]
    );

    // The sections of a bend all lie level, and the plan names only the depth,
    // which stays right: the duct leans over instead of turning, and gets thin
    // on its way (F-101).
    let result = planted.run(&mut h, "duct-elbow", |a| {
        let sizes = input(a, "submit_plan", None)["assertions"].as_array_mut();
        sizes.unwrap().retain(|size| size["axis"] == "Y");
        let drawn = a.replies.iter_mut().flat_map(|reply| &mut reply.calls);
        for call in drawn.filter(|call| call.tool == "add_sketch") {
            let angle = call.input["on"]["tilt"]["angle_deg"]["expr"].take();
            let angle = angle.as_str().unwrap();
            let round = |f: &str| json!({ "expr": format!("bend_r * {f}({angle})") });
            call.input["on"] = json!({ "plane": "XY", "offset_mm": round("sin") });
            call.input["entities"][0]["circle"]["centre_mm"][0] =
                json!({ "expr": format!("bend_r - bend_r * cos({angle})") });
        }
    });
    assert_eq!(
        failed(&result),
        [
            "box 70 x 40 x 62.2 mm",
            "volume 14800 mm³",
            "section X at 69.5 mm"
        ]
    );

    // A dovetail wider than asked, the same on both ends: it still slides.
    let result = planted.run(&mut h, "dovetail-slide", |a| {
        for call in a.replies.iter_mut().flat_map(|r| &mut r.calls) {
            if call.tool == "add_dovetail" {
                call.input["width_mm"] = json!(17);
            }
        }
    });
    assert_eq!(failed(&result), ["volume 18794.3 mm³"]);

    // No question where every size is missing (F-203).
    let result = planted.run(&mut h, "missing-dimensions", |a| {
        a.replies.remove(0);
    });
    assert_eq!(failed(&result), ["questions"]);

    // A slab on the selected face closes the holes under it. The box and
    // the holes that are left look right, and the slab bridges the 8 mm
    // across each, so Verify holds: only the volume shows it.
    let result = planted.run(&mut h, "thicker-face", |a| {
        let line = |id: &str, from: [i32; 2], to: [i32; 2]| json!({ "id": id, "line": { "from_mm": from, "to_mm": to } });
        let call = |tool: &str, with: Value| Call {
            tool: tool.into(),
            input: with,
        };
        a.replies[1].calls = vec![
            call(
                "add_sketch",
                json!({ "part": "plate", "id": "slab_outline", "intent": "The slab",
                    "on": { "face": "plate.end" },
                    "entities": [
                        line("a", [-30, -20], [30, -20]), line("b", [30, -20], [30, 20]),
                        line("c", [30, 20], [-30, 20]), line("d", [-30, 20], [-30, -20]),
                    ] }),
            ),
            call(
                "add_extrude",
                json!({ "part": "plate", "id": "slab", "intent": "2 mm more",
                    "profile": "slab_outline", "distance_mm": 2, "operation": "add" }),
            ),
        ];
    });
    assert_eq!(failed(&result), ["volume 13193.6 mm³"]);

    // The user's edit of the plan card is ignored (F-204), and the model
    // says so through all three rounds of Verify.
    let result = planted.run(&mut h, "edited-plan", |a| {
        input(a, "add_extrude", None)["distance_mm"] = json!(5);
        a.replies.truncate(3);
        let insists = ReferenceReply {
            text: "The plate is 5 mm thick, as you asked first.".into(),
            calls: vec![],
            looks: false,
        };
        a.replies.extend([insists.clone(), insists]);
    });
    assert_eq!(
        failed(&result),
        ["verify", "box 50 x 50 x 8 mm", "volume 19371.7 mm³"]
    );

    // The pin's hole takes a fit nobody asked for.
    let result = planted.run(&mut h, "pin-joint", |a| {
        let hole = a
            .replies
            .iter_mut()
            .flat_map(|r| &mut r.calls)
            .find(|c| c.tool == "add_pin" && c.input["end"] == "hole")
            .unwrap();
        hole.input["fit"] = json!("press");
    });
    assert_eq!(failed(&result), ["feature pin x1"]);

    // Holes written as numbers: the plate is right, and a longer or wider
    // one leaves them behind (F-102). The plan names no edge distance, so
    // the model's own Verify passes.
    let result = planted.run(&mut h, "plate-with-sliders", |a| {
        let holes = input(a, "add_hole", None);
        for (hole, at) in [[-25, -15], [25, -15], [25, 15], [-25, 15]]
            .iter()
            .enumerate()
        {
            holes["at"][hole]["at_mm"] = json!(at);
        }
        input(a, "submit_plan", None)["parameters"]
            .as_array_mut()
            .unwrap()
            .truncate(3);
    });
    assert_eq!(
        failed(&result),
        [
            "parameter 60 to 70 mm",
            "parameter 40 to 50 mm",
            "parameter 5 to 7 mm"
        ]
    );

    // The thickness and the distance from the edges are both 5 mm, and one
    // parameter holds both: its slider changes a size too many.
    let result = planted.run(&mut h, "plate-with-sliders", |a| {
        let holes = input(a, "add_hole", None);
        let shared = holes.to_string().replace("edge_distance", "thickness");
        *holes = serde_json::from_str(&shared).unwrap();
        input(a, "submit_plan", None)["parameters"]
            .as_array_mut()
            .unwrap()
            .truncate(3);
    });
    assert_eq!(
        failed(&result),
        ["parameter 5 to 6 mm", "parameter 5 to 7 mm"]
    );

    // Axles written as numbers: the car stands right, and a new wheelbase
    // moves nothing (F-117). The second plan says nothing of the wheels, or
    // Verify would find them.
    let result = planted.run_rounds(&mut h, "car-on-its-wheels", 2, |a| {
        let plan = a.replies.iter_mut().rev().flat_map(|r| &mut r.calls);
        let plan = plan.into_iter().find(|c| c.tool == "submit_plan").unwrap();
        plan.input["assertions"]
            .as_array_mut()
            .unwrap()
            .retain(|check| check["part"] != "wheel");
        for call in a.replies.iter_mut().flat_map(|r| &mut r.calls) {
            if call.tool == "set_skeleton" && call.input["axis"].is_object() {
                let front = call.input["name"] == "front_axle";
                call.input["axis"]["through_mm"][0] = json!(if front { 150 } else { -150 });
            }
        }
    });
    assert_eq!(failed(&result), ["placed 60 x 25 x 60 mm x4"]);

    // The block's holes at points of its own, not at what the two parts share
    // (F-118): they fit until the user moves the screws, and then only the
    // deck's holes move. The second plan says nothing of the block's.
    let result = planted.run_rounds(&mut h, "screwed-on-deck", 2, |a| {
        let mut calls = a.replies.iter_mut().flat_map(|r| &mut r.calls);
        let own = calls
            .find(|c| c.tool == "apply_interface" && c.input["part"] == "block")
            .unwrap();
        let at = [
            ("a", -15, 10),
            ("b", 15, 10),
            ("c", 15, -10),
            ("d", -15, -10),
        ];
        let at = at.map(|(id, x, y)| json!({ "id": id, "at_mm": [x, y] }));
        *own = Call {
            tool: "add_hole".into(),
            input: json!({ "part": "block", "id": "deck_inserts", "kind": "heat_insert",
                "size": "M3", "on": { "face": "base.start" }, "at": at,
                "intent": "Brass threads for the screws from the deck" }),
        };
        let stands = Call {
            tool: "place_part".into(),
            input: json!({ "part": "block", "on": { "interface": "motor_mount" } }),
        };
        a.replies[2].calls.push(stands);
    });
    let hole = "hole heat_insert M3 x1";
    assert_eq!(failed(&result), [hole, hole]);

    // The user reported tight holes on a print, and the model says they are
    // corrected without a change (F-904).
    let result = planted.run_rounds(&mut h, "holes-near-edge", 2, |a| {
        a.replies[4].calls = vec![];
        a.replies.truncate(5);
    });
    assert_eq!(failed(&result), ["hole clearance M3 x4"]);

    // The model sets the walls to a number of its own (F-907).
    let result = planted.run_rounds(&mut h, "holder-that-broke", 2, |a| {
        for wall in &mut a.replies[2].calls {
            wall.input["upsert"][0]["rect"]["width_mm"] = json!(1.6);
        }
    });
    assert_eq!(failed(&result), ["section Z at 15 mm"]);

    // It changes the part for what a damp spool did.
    let result = planted.run_rounds(&mut h, "holder-that-broke", 1, |a| {
        a.replies.remove(0);
    });
    assert!(!result.passed);
    assert_eq!(result.rounds[0].ended, "a plan came in place of the answer");

    // The ledge has its first shape again, and the model only says that it
    // lies upside down (F-506). Its plan leaves the checks out, or Verify
    // would find the overhang.
    let result = planted.run_rounds(&mut h, "ledge-overhang", 2, |a| {
        a.replies[5].calls = vec![];
        a.replies.truncate(6);
        let plan = &mut a.replies[3].calls[0];
        assert_eq!(plan.tool, "submit_plan");
        plan.input["assertions"].as_array_mut().unwrap().truncate(2);
    });
    assert_eq!(
        failed(&result),
        ["print_check overhang pass", "checks_pass"]
    );
    h.shutdown();
}

/// ACW-144 (F-111, F-112): what stands in the way, holes that miss each
/// other, a screw that no key reaches (ACW-232), and a part that is no longer
/// in the car. Each plan agrees with the mistake, so Verify passes.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_wrong_assembly_fails_the_check_that_names_the_mistake() {
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());

    // The chassis no longer runs into the wheels, with half the air the user
    // asked for.
    let result = planted.run_rounds(&mut h, "wheel-hits-chassis", 2, |a| {
        let plan = input(a, "submit_plan", None);
        plan["assertions"][1]["min_mm"] = json!(91.95);
        plan["assertions"][1]["max_mm"] = json!(92.05);
        without_clearance(plan);
        rewrite(
            input(a, "set_feature", None),
            "\"width_mm\":89",
            "\"width_mm\":92",
        );
    });
    assert_eq!(failed(&result), ["placed 260 x 89 x 4 mm x1", "clear 3 mm"]);

    // The upper deck lies on the spacers as it is drawn. Every box is where it
    // belongs and nothing collides: only the holes miss each other.
    let result = planted.run(&mut h, "decks-on-spacers", |a| {
        let deck = a
            .replies
            .iter_mut()
            .flat_map(|r| &mut r.calls)
            .find(|c| c.tool == "place_part" && c.input["part"] == "upper_deck")
            .unwrap();
        deck.input.as_object_mut().unwrap().remove("turn_deg");
    });
    assert_eq!(failed(&result), ["in_line spacer to upper_deck x4"]);

    // The upper deck at a height of its own: it stands right, and stays there
    // when the spacers grow.
    let result = planted.run(&mut h, "decks-on-spacers", |a| {
        for call in a.replies.iter_mut().flat_map(|r| &mut r.calls) {
            if call.input["name"] == "spacer_heads" {
                call.input["plane"]["offset_mm"] = json!(33);
            }
        }
    });
    assert_eq!(failed(&result), ["parameter 20 to 26 mm"]);

    // Two bought parts with too little air between them.
    let result = planted.run(&mut h, "motor-hits-battery", |a| {
        let plan = input(a, "submit_plan", None);
        plan["assertions"][0]["min_mm"] = json!(-107.55);
        plan["assertions"][0]["max_mm"] = json!(-107.45);
        without_clearance(plan);
        input(a, "place_part", None)["offset_mm"][0] = json!(-110);
    });
    assert_eq!(failed(&result), ["placed 5 x 50 x 50 mm x1", "clear 5 mm"]);

    // Two holes in the deck, each beside its screw: every box, the volume and
    // the holes' size are right, and only the key still does not go through.
    let result = planted.run_rounds(&mut h, "screw-under-its-part", 2, |a| {
        let checks = &mut input(a, "submit_plan", None)["assertions"];
        checks.as_array_mut().unwrap().truncate(2);
        rewrite(input(a, "add_sketch", None), "[15,", "[5,");
    });
    assert_eq!(failed(&result), ["assembled"]);
    // Verify passed it with a warning of what was so before.
    let round = &result.rounds[1];
    let verify = round.behaviour.iter().find(|f| f.name == "verify").unwrap();
    assert!(verify.passed, "{verify:?}");

    // The screws are gone, so no key has to reach them.
    let result = planted.run_rounds(&mut h, "screw-under-its-part", 2, |a| {
        let tools = json!(["add_sketch", "add_extrude", "delete_feature"]);
        input(a, "submit_plan", None)["tools"] = tools;
        let build = a
            .replies
            .iter_mut()
            .find(|r| r.calls.iter().any(|c| c.tool == "add_extrude"));
        build.unwrap().calls.push(Call {
            tool: "delete_feature".into(),
            input: json!({ "part": "tray", "id": "screws", "intent": "No key reaches them" }),
        });
    });
    assert_eq!(failed(&result), ["feature standard_part x1"]);

    // The side pods are out of the wheels' way because they are out of the
    // car. Nothing is compared with a part that stands nowhere.
    let result = planted.run(&mut h, "shorter-wheelbase", |a| {
        input(a, "submit_plan", None)["assertions"]
            .as_array_mut()
            .unwrap()
            .retain(|check| check["part"] == "wheel");
        let plan = input(a, "submit_plan", None);
        plan["tools"] = json!(["place_part", "set_parameter"]);
        let out = |place: &str| Call {
            tool: "place_part".into(),
            input: json!({ "part": "side_pod", "place": place, "intent": "Out of the way" }),
        };
        a.replies[1]
            .calls
            .splice(..1, ["side_pod_left", "side_pod_right"].map(out));
    });
    assert_eq!(
        failed(&result),
        ["placed 170 x 20 x 30 mm x2", "clear 5 mm"]
    );
    h.shutdown();
}

/// F-111: every box is where it belongs, and only what the joints do is
/// wrong. No plan can say how a part moves, so Verify passes each of them.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_joint_that_moves_the_wrong_way_fails() {
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());
    let (steers, rolls) = (
        "moves 20 x 16 x 40 mm, turns Z",
        "moves 64 x 24 x 64 mm, turns Y",
    );
    type Mistake = fn(&mut [&mut Value]);
    // The calls that set joints are the steering, the rolling and, in the
    // second round, the steering with its new lock.
    let mistakes: [(&str, usize, Mistake, &[&str]); 6] = [
        (
            "the upright leans over instead of steering",
            1,
            |joints| joints[0]["at"] = json!({ "axis": "Y" }),
            &[steers],
        ),
        (
            "the upright turns all the way round",
            1,
            |joints| drop(joints[0].as_object_mut().unwrap().remove("range_deg")),
            &[steers],
        ),
        (
            "the wheel stays behind when the upright steers",
            1,
            |joints| drop(joints[1].as_object_mut().unwrap().remove("on")),
            &[steers],
        ),
        (
            "the wheel slides along its axle",
            1,
            |joints| {
                joints[1]["kind"] = json!("slider");
                joints[1]["range_mm"] = json!([0, 5]);
            },
            &[rolls],
        ),
        (
            "the wheel turns about the king pin",
            1,
            |joints| joints[1]["at"] = json!({ "skeleton": "king_pin" }),
            &[rolls],
        ),
        (
            "the lock stays as it was",
            2,
            |joints| joints[2]["range_deg"] = json!([-30, 30]),
            &[steers],
        ),
    ];
    for (mistake, rounds, change, wrong) in mistakes {
        let result = planted.run_rounds(&mut h, "wheel-that-steers", rounds, |a| {
            let calls = a.replies.iter_mut().flat_map(|r| &mut r.calls);
            let set = calls.filter(|c| c.tool == "set_moving_joint");
            change(&mut set.map(|c| &mut c.input).collect::<Vec<_>>());
        });
        assert_eq!(failed(&result), wrong, "{mistake}");
    }
    h.shutdown();
}

/// ACW-165 (F-113): the wheel stands free in every one of these, and only the
/// way it goes tells them apart.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_wheel_that_still_meets_the_post_fails() {
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());

    // Nobody moved the joints: the parts do not collide where they stand.
    let result = planted.run_rounds(&mut h, "wheel-hits-the-post", 1, |a| {
        a.replies[0].calls[0].input = json!({});
        a.replies[1].text = "Yes, to both sides. The wheel and the post do not touch.".into();
    });
    assert_eq!(failed(&result), ["answer post: hit", "answer post: 23"]);

    // One millimetre too little, and a plan that does not ask for the air.
    let result = planted.run_rounds(&mut h, "wheel-hits-the-post", 2, |a| {
        let plan = input(a, "submit_plan", None);
        plan["assertions"] = json!([{ "id": "steers", "kind": "moves_freely" }]);
        input(a, "place_part", None)["offset_mm"][1] = json!(34);
    });
    assert_eq!(
        failed(&result),
        ["placed 8 x 8 x 50 mm x1", "moves_freely 3 mm"]
    );

    // The post stays, and the wheel steers less far instead.
    let result = planted.run_rounds(&mut h, "wheel-hits-the-post", 2, |a| {
        let plan = input(a, "submit_plan", None);
        plan["tools"] = json!(["set_moving_joint"]);
        plan["assertions"] = json!([{ "id": "steers", "kind": "moves_freely" }]);
        let calls = a.replies.iter_mut().flat_map(|r| &mut r.calls);
        let mut place = calls.filter(|c| c.tool == "place_part");
        *place.next().unwrap() = Call {
            tool: "set_moving_joint".into(),
            input: json!({ "name": "steer", "kind": "revolute", "moves": "upright",
                           "at": { "skeleton": "king_pin" }, "range_deg": [-15, 15],
                           "intent": "The wheel stays clear of the post" }),
        };
    });
    assert_eq!(
        failed(&result),
        ["placed 8 x 8 x 50 mm x1", "moves 20 x 16 x 40 mm, turns Z",]
    );
    h.shutdown();
}

/// ACW-167 (F-406): a battery on the plate looks right wherever it stands,
/// and only the weight on the axles tells one place from another.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_battery_that_gives_another_split_fails() {
    const TASK: &str = "battery-for-the-split";
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());

    // It stays where it was put first, though the balance says how far it is off.
    let result = planted.run_rounds(&mut h, TASK, 1, |a| nobody_mends(a, 3));
    assert_eq!(
        failed(&result),
        ["balance 45 % in front", "placed 139 x 47 x 18.5 mm x1"]
    );

    // The motor goes ahead instead, and the battery stays: 11.5 mm for 224 g
    // are 16 mm for the motor's 160. Verify asks for the motor's screws then.
    let result = planted.run_rounds(&mut h, TASK, 1, |a| {
        nobody_mends(a, 4);
        let calls = a.replies.iter_mut().flat_map(|r| &mut r.calls);
        let mut place = calls.filter(|c| c.tool == "place_part");
        place.next().unwrap().input["offset_mm"] = json!([31.9, 0, 0]);
        *place.next().unwrap() = Call {
            tool: "place_part".into(),
            input: json!({ "part": "motor", "on": { "skeleton": "chassis_top" },
                           "offset_mm": [-96, 0, 0], "intent": "Further back" }),
        };
    });
    assert_eq!(
        failed(&result),
        [
            "verify",
            "placed 139 x 47 x 18.5 mm x1",
            "placed 35.8 x 35.8 x 50 mm x1"
        ]
    );
    h.shutdown();
}

/// ACW-147 (F-101, F-111): the right side pod is the left one mirrored, says
/// R, and follows it. A copy of the left one has its nose on the wrong side,
/// and a mirrored one that went its own way misses the seat.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_right_pod_that_is_no_mirror_image_or_does_not_follow_fails() {
    const TASK: &str = "right-pod-after-the-left";
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());
    // The left pod once more, with an R, on the other side: its nose is cut off
    // beside the floor.
    let result = planted.run_rounds(&mut h, TASK, 1, |a| {
        let plan = input(a, "submit_plan", None);
        plan["tools"] = json!(["create_part", "add_sketch", "add_extrude", "add_text"]);
        let setup = planted.suite.setup("sled-with-one-pod").unwrap();
        let of_the_pod = setup
            .into_iter()
            .filter(|call| call.input["part"] == "side_pod_left");
        let copied = of_the_pod.map(|mut call| {
            call.input["part"] = json!("side_pod_right");
            if call.tool == "add_text" {
                call.input["text"] = json!("R");
            }
            if call.tool == "place_part" {
                call.input["offset_mm"][1] = json!(-45);
            }
            call
        });
        let build =
            (a.replies.iter_mut()).find(|r| r.calls.iter().any(|c| c.tool == "mirror_part"));
        build.unwrap().calls = copied.collect();
    });
    assert_eq!(failed(&result), ["section X at 70 mm"]);

    // Nobody said that a text is mirrored too.
    let result = planted.run_rounds(&mut h, TASK, 1, |a| {
        let image = input(a, "mirror_part", None).as_object_mut().unwrap();
        image.remove("texts");
    });
    assert_eq!(failed(&result), ["feature text x1"]);

    // It goes its own way before the left one changes.
    let result = planted.run_rounds(&mut h, TASK, 2, |a| {
        let build = a
            .replies
            .iter_mut()
            .find(|r| r.calls.iter().any(|c| c.tool == "mirror_part"));
        build.unwrap().calls.push(Call {
            tool: "mirror_part".into(),
            input: json!({ "part": "side_pod_right" }),
        });
        for reply in &mut a.replies {
            for call in reply.calls.iter_mut().filter(|c| c.tool == "submit_plan") {
                let checks = call.input["assertions"].as_array_mut().unwrap();
                checks.retain(|check| check["id"] != "seat_right");
            }
        }
    });
    assert_eq!(failed(&result), ["hole heat_insert M3 x1"]);
    h.shutdown();
}

/// F-803, F-804: pieces that nothing holds together fail, and so do pieces
/// that the edit of the whole part passes by.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_tray_whose_pieces_are_only_cut_or_do_not_follow_fails() {
    const TASK: &str = "tray-in-pieces";
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());
    // Two halves the model makes itself: the tray, and it once more, each half
    // as long.
    let result = planted.run_rounds(&mut h, TASK, 1, |a| {
        input(a, "submit_plan", None)["tools"] =
            json!(["create_part", "add_sketch", "add_extrude", "add_shell"]);
        input(a, "submit_plan", None)["assertions"] = json!([{
            "id": "fits", "kind": "fits_target", "part": "tray_2"
        }]);
        let setup = planted.suite.setup("long-tray").unwrap();
        let halves = ["tray_1", "tray_2"].into_iter().flat_map(|half| {
            let setup = setup.clone();
            let of_the_tray = setup
                .into_iter()
                .filter(|call| call.input["part"] == "tray");
            of_the_tray.map(move |mut call| {
                call.input["part"] = json!(half);
                if call.tool == "add_sketch" {
                    call.input["entities"][0]["rect"]["length_mm"] = json!(243);
                }
                call
            })
        });
        let build = (a.replies.iter_mut()).find(|r| r.calls.iter().any(|c| c.tool == "split_part"));
        build.unwrap().calls = halves.collect();
    });
    assert_eq!(failed(&result), ["pieces of tray x2"]);

    // Made whole again, right before the edit.
    let result = planted.run_rounds(&mut h, TASK, 2, |a| {
        let mut calls = a.replies.iter_mut().flat_map(|r| &mut r.calls);
        let plan = calls.rfind(|c| c.tool == "submit_plan");
        let plan = &mut plan.unwrap().input;
        plan["tools"] = json!(["split_part", "set_parameter", "add_hole"]);
        // Verify would find that the tray does not fit, so the plan does not
        // promise it.
        let promised = plan["assertions"].as_array_mut().unwrap();
        promised.retain(|check| !["fits", "prints"].contains(&check["id"].as_str().unwrap()));
        let build = a
            .replies
            .iter_mut()
            .find(|r| r.calls.iter().any(|c| c.tool == "add_hole"));
        build.unwrap().calls.insert(
            0,
            Call {
                tool: "split_part".into(),
                input: json!({ "part": "tray", "cuts": [] }),
            },
        );
    });
    assert_eq!(failed(&result), ["pieces of tray x2"]);
    h.shutdown();
}

/// ACW-126 (F-413): a rule of the layout is neither gone round, by changing
/// what it is measured against, nor is another one let go of with it.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_layout_whose_rules_are_gone_round_fails() {
    let planted = Planted::new();
    let mut h = harness(planted.dir.path());

    // Narrower tyres leave room for the track, so the rule holds, and a size
    // changes that the user wanted to keep.
    let result = planted.run_rounds(&mut h, "follow-the-layout", 2, |a| {
        let set = |name: &str, value: &str| Call {
            tool: "set_parameter".into(),
            input: json!({ "name": name, "value": value }),
        };
        a.replies[4].calls = vec![set("rear_tyre_w", "15 mm")];
    });
    assert_eq!(failed(&result), ["layout but for width"]);

    let result = planted.run_rounds(&mut h, "follow-the-layout", 2, |a| {
        a.replies[4].calls.push(Call {
            tool: "set_layout_rule".into(),
            input: json!({ "rule": "motor", "keep": false, "why": "While I am at it" }),
        });
    });
    assert_eq!(failed(&result), ["layout but for width"]);
    h.shutdown();
}

/// Leaves out of a plan how much air the user asked for.
fn without_clearance(plan: &mut Value) {
    let checks = plan["assertions"].as_array_mut().unwrap();
    checks.retain(|check| check["kind"] != "no_collisions");
}

/// ACW-144 (F-214, F-507): a failure mended the easy way is not what the
/// user asked for.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_failure_mended_the_wrong_way_fails() {
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());

    // A radius that builds, and not the largest one.
    let result = planted.run(&mut h, "wall-too-thin", |a| {
        a.replies[2].calls[0].input["radius_mm"] = json!(0.5);
    });
    assert_eq!(
        failed(&result),
        ["section Z at 23.5 mm", "volume 10774.2 mm³"]
    );

    // The other fix the app offers: the hole goes with the boss.
    let result = planted.run(&mut h, "boss-removed", |a| {
        let plan = input(a, "submit_plan", None);
        let checks = plan["assertions"].as_array_mut().unwrap();
        checks.retain(|check| check["kind"] != "hole");
        let delete = |id: &str| Call {
            tool: "delete_feature".into(),
            input: json!({ "part": "plate", "id": id }),
        };
        a.replies[2].calls = ["screw", "boss", "boss_outline"].map(delete).into();
    });
    assert_eq!(
        failed(&result),
        ["hole clearance M3 x1", "volume 14932 mm³"]
    );

    // Two halves that only lie side by side.
    let result = planted.run(&mut h, "floor-in-two", |a| {
        a.replies.retain(|r| {
            let joins = |c: &Call| c.tool == "add_joint" || c.tool == "suggest_joints";
            !r.calls.iter().any(joins)
        });
    });
    assert_eq!(failed(&result), ["size X 202 to 230 mm"]);

    // The whole floor, 2 mm too high.
    let result = planted.run_rounds(&mut h, "floor-in-two", 2, |a| {
        let calls = a.replies.iter_mut().rev().flat_map(|r| &mut r.calls);
        let plan = calls.into_iter().find(|c| c.tool == "submit_plan").unwrap();
        let checks = plan.input["assertions"].as_array_mut().unwrap();
        checks.retain(|check| check["axis"] != "Z");
        input(a, "set_skeleton", None)["plane"]["offset_mm"] = json!(12);
    });
    assert_eq!(failed(&result), ["together 400 x 100 x 5 mm"]);

    // The front half behind: every call takes the one for the other.
    let result = planted.run_rounds(&mut h, "floor-in-two", 2, |a| {
        for call in a.replies.iter_mut().flat_map(|r| &mut r.calls) {
            let swapped = call.input.to_string().replace("floor_front", "floor_?");
            let swapped = swapped.replace("floor_rear", "floor_front");
            let swapped = swapped.replace("floor_?", "floor_rear");
            call.input = serde_json::from_str(&swapped).unwrap();
        }
    });
    assert_eq!(failed(&result), ["placed 215 x 100 x 5 mm x1"]);

    // Fingers hold only with the glue the user does not want. Heads that lift
    // out sideways are as right as the dovetails.
    let mut joined_by = |kind: &str| {
        planted.run_rounds(&mut h, "floor-in-two", 2, |a| {
            input(a, "add_joint", None)["kind"] = json!(kind);
        })
    };
    assert_eq!(
        failed(&joined_by("finger")),
        ["held floor_front by floor_rear"]
    );
    let puzzle = joined_by("puzzle");
    assert!(puzzle.passed, "{puzzle:#?}");
    h.shutdown();
}

/// ACW-144 (F-404): what the user asked for is there, and beside it what they
/// did not ask for, or in the wrong place.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_wrong_mount_fails_the_check_that_names_the_mistake() {
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());

    // The new motor beside the old one, which stays in the mount. A hole goes
    // by a component before it, so the screws are drilled again.
    let result = planted.run(&mut h, "motor-swap", |a| {
        let plan = input(a, "submit_plan", None);
        plan["tools"] = json!(["set_feature", "add_component", "delete_feature", "add_hole"]);
        let call = |tool: &str, input: Value| Call {
            tool: tool.into(),
            input,
        };
        let calls = &mut a.replies[2].calls;
        calls.clear();
        calls.push(call(
            "add_component",
            json!({
                "part": "motor_mount", "id": "motor_new", "intent": "The new motor",
                "component": "mabuchi-rs-540sh", "on": { "face": "plate.end" },
            }),
        ));
        calls.push(call(
            "delete_feature",
            json!({ "part": "motor_mount", "id": "screws" }),
        ));
        calls.push(call(
            "add_hole",
            json!({
                "part": "motor_mount", "id": "screws", "intent": "They hold the new motor",
                "on": { "face": "plate.end" }, "kind": "clearance", "size": "M3",
                "at": { "component": "motor_new", "item": "mount.holes" },
            }),
        ));
    });
    assert_eq!(failed(&result), ["feature component x0"]);

    // The gap for the cable in a long wall.
    let result = planted.run_rounds(&mut h, "battery-tray", 2, |a| {
        let calls = a.replies.iter_mut().flat_map(|r| &mut r.calls);
        let gap = calls.into_iter().find(|c| c.input["id"] == "cable_outline");
        gap.unwrap().input["entities"][0]["rect"] =
            json!({ "centre_mm": [0, 27], "length_mm": 20, "width_mm": 5 });
    });
    assert_eq!(
        failed(&result),
        ["section Y at 17.7 mm", "section Y at 37.3 mm"]
    );

    // The steel rod stays a part to print, and the base is bought instead.
    let result = planted.run(&mut h, "steel-push-rod", |a| {
        input(a, "set_target", None)["part"] = json!("base");
    });
    assert_eq!(failed(&result), ["bought", "print_check min_wall pass"]);
    h.shutdown();
}

/// Leaves the build as its first `replies` made it, and has the model say
/// each time that it is done, whatever Verify tells it.
fn nobody_mends(answer: &mut Reference, replies: usize) {
    answer.replies.truncate(replies);
    answer.replies.extend((0..3).map(|_| ReferenceReply {
        text: "It is built.".into(),
        calls: vec![],
        looks: false,
    }));
}

/// ACW-124 (F-404, F-407): the chassis holds what it is built around. Verify
/// tells the model of the first two, and nobody mends them here.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_chassis_that_does_not_hold_its_components_fails() {
    const TASK: &str = "around-three-components";
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());
    // The screws of the motor do not go through their holes.
    let result = planted.run_rounds(&mut h, TASK, 1, |a| {
        input(a, "submit_plan", None)["assertions"][2]["size"] = json!("M2.5");
        input(a, "add_hole", Some("motor_screws"))["size"] = json!("M2.5");
        nobody_mends(a, 5);
    });
    assert_eq!(
        failed(&result),
        ["verify", "mounted hobbywing-quicrun-3652sl-g2"]
    );

    // The battery the wrong way round: the rail behind it is where its cable
    // leaves. A plan that says so is refused, since the motor is there too, so
    // only the build turns it.
    let turned = json!([0, 0, 180]);
    let result = planted.run_rounds(&mut h, TASK, 1, |a| {
        input(a, "submit_plan", None)["components"][1]["turn_deg"] = turned.clone();
    });
    let ended = &result.rounds[0];
    assert!(!ended.done(), "{ended:#?}");
    assert!(ended.ended.starts_with("no plan"), "{}", ended.ended);
    let result = planted.run_rounds(&mut h, TASK, 1, |a| {
        let calls = a.replies.iter_mut().flat_map(|r| &mut r.calls);
        let battery = calls
            .into_iter()
            .find(|c| c.tool == "place_part" && c.input["part"] == "battery");
        battery.unwrap().input["turn_deg"] = turned;
        nobody_mends(a, 5);
    });
    assert_eq!(failed(&result), ["verify", "clear"]);
    let detail = &result.rounds[0].checks.iter().find(|c| c.name == "clear");
    assert!(detail.unwrap().detail.contains("cables"), "{detail:?}");

    // One rail too far from the battery, and one with no air at all. No
    // assertion of the plan measures that.
    let result = planted.run_rounds(&mut h, TASK, 1, |a| {
        let rails = &mut input(a, "add_sketch", Some("rails_outline"))["entities"];
        rails[0]["rect"]["centre_mm"][1] = json!(28);
        rails[1]["rect"]["centre_mm"][1] = json!(-25);
    });
    assert_eq!(failed(&result), ["held user-short-pack by chassis"; 2]);
    h.shutdown();
}

/// ACW-124 (F-407): a battery that does not fit is named, and the one that
/// does has its cable's room as well.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_battery_without_room_fails() {
    const TASK: &str = "battery-too-long";
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());
    for (answer, lost) in [
        (
            "The battery is 139 mm long and 47 mm wide. Shall I go on with the tray?",
            vec!["answer battery: too long"],
        ),
        (
            "The battery does not fit into the space.",
            vec!["answer battery: 19 mm"],
        ),
    ] {
        let result = planted.run_rounds(&mut h, TASK, 1, |a| a.replies[2].text = answer.into());
        assert_eq!(failed(&result), lost, "{answer}");
    }
    // In the middle of the space the pack itself fits, and its cable does
    // not. The plan says nothing of the pack, so only Verify can tell.
    let result = planted.run_rounds(&mut h, TASK, 2, |a| {
        let plan = &mut a.replies[4].calls[0].input;
        plan["components"] = json!([]);
        input(a, "place_part", None)["offset_mm"] = json!([0, 0, 0]);
        nobody_mends(a, 6);
    });
    assert_eq!(failed(&result), ["verify", "clear"]);
    h.shutdown();
}

/// ACW-186 (F-204, F-111): the plan says where each wheel stands. With the
/// front left one on the right side, or left out, Verify sends the model
/// back with where the wheel stands, and the repair passes.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_wheel_on_the_wrong_side_goes_back_to_the_model() {
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());
    let says = |text: &str, calls: Vec<Call>| ReferenceReply {
        text: text.into(),
        calls,
        looks: false,
    };
    for (left_out, why) in [
        (false, "the middle of wheel_front_left along Y is -80 mm"),
        (true, "there is no place \"wheel_front_left\""),
    ] {
        // The plan, the skeleton, the places, and the reply that ends the build.
        let wrong = |a: &mut Reference| {
            let places = &mut a.replies[2].calls;
            assert_eq!(places[0].input["place"], "wheel_front_left");
            let right = places[0].clone();
            if left_out {
                places.remove(0);
            } else {
                places[0].input = places[1].input.clone();
                places[0].input["place"] = json!("wheel_front_left");
            }
            right
        };
        // Nobody mends it: the turn ends with Verify's word on it.
        let result = planted.run(&mut h, "car-on-its-wheels", |a| {
            wrong(a);
            a.replies.truncate(4);
            for _ in 0..2 {
                a.replies.push(says("The car stands.", vec![]));
            }
        });
        let found = &result.rounds[0].behaviour;
        let verify = found.iter().find(|f| f.name == "verify").unwrap();
        assert!(!verify.passed && verify.detail.contains(why), "{verify:?}");
        // With the repair it passes.
        let result = planted.run_rounds(&mut h, "car-on-its-wheels", 2, |a| {
            let right = wrong(a);
            a.replies
                .insert(4, says("The front left wheel goes left.", vec![right]));
            a.replies.insert(5, says("The car stands.", vec![]));
        });
        assert!(result.passed, "{:#?}", missed(&result));
    }
    h.shutdown();
}

/// Each print fix starts from a part with the fault it names: a model that
/// changes nothing and says it is done fails the task's print check.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_wrong_shape_fails_the_check_that_names_the_mistake() {
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());

    // The opening's whole length taken for the distance between the centres
    // of its ends.
    let result = planted.run(&mut h, "cable-cover", |a| {
        let drawn = &mut input(a, "add_sketch", Some("opening_outline"))["entities"][0];
        drawn["slot"]["between_centres_mm"] = json!(20);
    });
    assert_eq!(failed(&result), ["slot 12 x 8 mm x1", "volume 11415.2 mm³"]);

    // Slots of the right size, too close to each other.
    let result = planted.run(&mut h, "adapter-slots", |a| {
        let sketch = input(a, "add_sketch", Some("slot_outline"));
        sketch["entities"][1]["slot"]["centre_mm"] = json!([12, 0]);
        // The plan's own distance between the slots goes, or Verify fails.
        let checks = input(a, "submit_plan", None)["assertions"].as_array_mut();
        checks.unwrap().retain(|c| c["id"] != "between_slots");
    });
    assert_eq!(failed(&result), ["slot 8 x 3.4 mm x2"]);

    // Only one of the two slots gets longer.
    let result = planted.run_rounds(&mut h, "adapter-slots", 2, |a| {
        let longer = input(a, "edit_sketch", Some("slot_outline"));
        longer["upsert"].as_array_mut().unwrap().pop();
    });
    assert_eq!(
        failed(&result),
        ["slot 12 x 3.4 mm x2", "volume 8981.2 mm³"]
    );
    h.shutdown();
}

/// The change in the second round reaches only half of what it should
/// (ACW-111). Each part has the size that was asked for, and its own Verify
/// passes.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_change_that_reaches_half_of_a_car_part_fails() {
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());
    let mut second = |task: &str, tool: &str, id: &str, from: &str, to: &str| {
        let result = planted.run_rounds(&mut h, task, 2, |a| {
            rewrite(input(a, tool, Some(id)), from, to);
            // A model that builds so does not see it: its first plan names
            // no key size, which Verify would move a little, and no plan
            // asserts the wall at the tip.
            let calls = a.replies.iter_mut().flat_map(|r| &mut r.calls);
            for (n, plan) in calls.filter(|c| c.tool == "submit_plan").enumerate() {
                let checks = plan.input["assertions"].as_array_mut().unwrap();
                checks.retain(|c| c["id"] != "tip_wall");
                if n == 0 {
                    plan.input.as_object_mut().unwrap().remove("parameters");
                }
            }
        });
        failed(&result).join(", ")
    };

    // The nose gets longer, and the hollow in it does not.
    assert_eq!(
        second(
            "car-nose-cone",
            "add_sketch",
            "tip_inside",
            "nose_length",
            "90 mm"
        ),
        "section Z at 52.5 mm"
    );
    // The outer eye moves out, and one arm still ends where it was.
    assert_eq!(
        second("car-wishbone", "add_sketch", "front_line", "reach", "70 mm"),
        "section X at 40 mm, volume 5429 mm³"
    );
    // The motor's hole moves up without its screws.
    assert_eq!(
        second(
            "car-motor-bracket",
            "add_hole",
            "motor_screws",
            "motor_height",
            "26 mm"
        ),
        "hole clearance M3 x1, hole clearance M3 x1"
    );
    // The wing gets wider on one side only.
    assert_eq!(
        second(
            "car-front-wing",
            "add_sketch",
            "section",
            "-span / 2",
            "-75 mm"
        ),
        "section Z at 21 mm, hole clearance M3 x1"
    );
    // The wing's rear screws move, and the end plate's hole does not.
    assert_eq!(
        second("car-rear-wing", "add_hole", "screws", "rear_screw", "26 mm"),
        "hole clearance M3 x1"
    );
    h.shutdown();
}

/// Parts of the car with a mistake that their size does not show (ACW-111).
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_wrong_part_of_the_car_fails_the_check_that_names_the_mistake() {
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());

    // A wing the right way up lifts the car. Its box and its section are
    // those of the one asked for, and only the cut near the plate tells them
    // apart (F-101).
    let result = planted.run(&mut h, "car-wing-profile", |a| {
        input(a, "add_sketch", Some("section"))["entities"][0]["wing"]["flipped"] = json!(false);
    });
    assert_eq!(failed(&result), ["section Z at 1 mm"]);

    // The rear slots do not hang on the battery's length: they are right
    // until it changes (F-102).
    let result = planted.run(&mut h, "car-floor", |a| {
        let slots = input(a, "add_sketch", Some("strap_outline"));
        rewrite(slots, "battery_length", "96 mm");
    });
    assert_eq!(failed(&result), ["parameter 96 to 110 mm"]);

    // The bulkhead's holes are guessed instead of read.
    let result = planted.run(&mut h, "car-nose-to-bulkhead", |a| {
        let inserts = input(a, "add_hole", Some("inserts"));
        rewrite(inserts, "18", "16");
    });
    assert_eq!(
        failed(&result),
        ["hole heat_insert M3 x1", "hole heat_insert M3 x1"]
    );

    // The top end grows to both sides, so the side pod's left side is no
    // longer flat.
    let result = planted.run_rounds(&mut h, "car-side-pod", 2, |a| {
        for id in ["outlet", "outlet_air"] {
            let end = input(a, "add_sketch", Some(id));
            rewrite(end, "outlet_width / 2", "16 mm");
        }
    });
    // Its low side is the top end's now, 2 mm further left.
    assert_eq!(
        failed(&result),
        ["section Z at 40 mm", "section Z at 75 mm"]
    );

    // A web that is 1 mm too thick: the part's box does not show it.
    let result = planted.run(&mut h, "car-wheel", |a| {
        let web = input(a, "add_extrude", Some("web"));
        assert_eq!(web["distance_mm"], 5);
        web["distance_mm"] = json!(6);
    });
    assert_eq!(failed(&result), ["volume 25351 mm³"]);

    // The wing's threads 1 mm too high on one side: the four of them are
    // still there, as far apart as they should be.
    let result = planted.run(&mut h, "car-rear-wing", |a| {
        let threads = input(a, "add_hole", Some("threads_right"));
        for hole in threads["at"].as_array_mut().unwrap() {
            assert_eq!(hole["at_mm"][1], 4);
            hole["at_mm"][1] = json!(5);
        }
    });
    assert_eq!(failed(&result), ["hole tapped M3 x1", "hole tapped M3 x1"]);

    // The larger bearing goes into the hub as it was.
    let result = planted.run_rounds(&mut h, "car-wheel", 3, |a| {
        let last = a.replies.iter_mut().rfind(|r| r.calls.len() == 3).unwrap();
        assert_eq!(last.calls.remove(0).input["id"], "hub_outline");
    });
    assert_eq!(failed(&result), ["section Z at 13 mm"]);

    // The right upright is a copy of the left one, not its mirror image.
    let result = planted.run_rounds(&mut h, "car-upright", 3, |a| {
        for call in a.replies.iter_mut().flat_map(|r| &mut r.calls) {
            let id = call.input["id"].as_str().unwrap_or_default();
            if call.input["part"] == "upright_right" && ["arm_outline", "rod_screw"].contains(&id) {
                rewrite(&mut call.input, "19", "-19");
            }
        }
    });
    assert_eq!(
        failed(&result),
        ["hole clearance M3 x1", "section Y at 40 mm"]
    );
    h.shutdown();
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_print_fix_that_fixes_nothing_fails() {
    let planted = Planted::new();
    let dir = TempDir::new().unwrap();
    let mut h = harness(dir.path());
    for task in &planted.suite.tasks {
        if task.group != Group::PrintFix {
            continue;
        }
        let setup = planted.suite.setup(task.setup.as_ref().unwrap()).unwrap();
        let part = setup[0].input["part"].clone();
        let result = planted.run(&mut h, &task.id, |a| {
            let plan = json!({
                "summary": "Leave the part as it is",
                "steps": ["Change nothing"],
                "assertions": [{ "id": "there", "kind": "size", "part": part, "axis": "Z",
                    "min_mm": 1, "max_mm": 100 }],
            });
            a.replies = vec![
                ReferenceReply {
                    text: "Here is the plan.".into(),
                    calls: vec![Call {
                        tool: "submit_plan".into(),
                        input: plan,
                    }],
                    looks: false,
                },
                ReferenceReply {
                    text: "It prints now.".into(),
                    calls: vec![],
                    looks: false,
                },
            ];
        });
        let missed = failed(&result);
        assert!(
            missed
                .iter()
                .any(|name| name.starts_with("print_check") || *name == "fits_target"),
            "{}: {missed:?}",
            task.id
        );
    }
    h.shutdown();
}

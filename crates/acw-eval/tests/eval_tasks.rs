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

use acw_eval::harness::{Harness, Setup, Window};
use acw_eval::models::ModelSpec;
use acw_eval::report::TaskResult;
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
    Harness::start(&setup(out, window)).unwrap()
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
    if result.usage.failed_calls > 0 {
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
    let suite = Suite::load(&root()).unwrap();
    let dir = TempDir::new().unwrap();
    let mut harness = harness_with(dir.path(), Window::Tokens(32_768));
    assert_eq!(harness.window_tokens(), Some(32_768));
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
    let mut without = Harness::start(&Setup {
        pictures: false,
        ..setup(dir.path(), Window::Unknown)
    })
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

/// A copy of the suite whose reference solutions a test may change.
struct Planted {
    dir: TempDir,
    suite: Suite,
}

impl Planted {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        for folder in ["tasks", "reference", "setup"] {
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
    assert_eq!(round.ended, "accepted", "{}: {round:#?}", result.id);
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
    // moves nothing (F-117).
    let result = planted.run_rounds(&mut h, "car-on-its-wheels", 2, |a| {
        for call in a.replies.iter_mut().flat_map(|r| &mut r.calls) {
            if call.tool == "set_skeleton" && call.input["axis"].is_object() {
                let front = call.input["name"] == "front_axle";
                call.input["axis"]["through_mm"][0] = json!(if front { 150 } else { -150 });
            }
        }
    });
    assert_eq!(failed(&result), ["placed 60 x 25 x 60 mm x4"]);

    // The user reported tight holes on a print, and the model says they are
    // corrected without a change (F-904).
    let result = planted.run_rounds(&mut h, "holes-near-edge", 2, |a| {
        a.replies[4].calls = vec![];
        a.replies.truncate(5);
    });
    assert_eq!(failed(&result), ["hole clearance M3 x4"]);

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

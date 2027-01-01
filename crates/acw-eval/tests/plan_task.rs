//! The task that asks for the plan of a whole car (ACW-130, F-901)
//! measures what it says: the right answer passes in the window of a local
//! model, and one with a planted mistake fails the check that names it. A
//! plan builds nothing, so this needs no worker, no key and no real model.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use acw_eval::harness::{Harness, Window};
use acw_eval::models::ModelSpec;
use acw_eval::report::{Finding, TaskResult};
use acw_eval::setup::Setup;
use acw_eval::task::Suite;
use serde_json::{Value, json};

const TASK: &str = "whole-car";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval")
}

/// A harness with the reference solutions as its model, and no worker.
fn harness(out: PathBuf) -> Harness {
    let setup = Setup {
        // The worker starts at its first call, and a plan makes none.
        python: std::env::current_exe().unwrap(),
        out,
        model: ModelSpec::Reference,
        window: Window::Tokens(32_768),
        pictures: true,
        anthropic_key: None,
        openai_key: None,
    };
    setup.start().unwrap()
}

/// Runs the task with `change` made to the calls of its reference
/// solution, the first round's and the second's.
fn run(change: impl FnOnce(&mut Value, &mut Value)) -> TaskResult {
    run_replies(|first, second| change(&mut first["calls"][0], &mut second["calls"][0]))
}

/// [`run`], with `change` made to the replies as a whole.
fn run_replies(change: impl FnOnce(&mut Value, &mut Value)) -> TaskResult {
    let dir = tempfile::tempdir().unwrap();
    for (folder, file) in [("tasks", "toml"), ("reference", "json")] {
        std::fs::create_dir(dir.path().join(folder)).unwrap();
        let file = format!("{folder}/{TASK}.{file}");
        std::fs::copy(root().join(&file), dir.path().join(&file)).unwrap();
    }
    let answer = dir.path().join(format!("reference/{TASK}.json"));
    let mut solution: Value =
        serde_json::from_str(&std::fs::read_to_string(&answer).unwrap()).unwrap();
    let [first, second] = &mut solution["replies"].as_array_mut().unwrap()[..] else {
        panic!("two replies, one for each round");
    };
    change(first, second);
    std::fs::write(&answer, solution.to_string()).unwrap();

    let suite = Suite::load(dir.path()).unwrap();
    let mut harness = harness(dir.path().join("out"));
    let result = harness.run_task(&suite, &suite.tasks[0]);
    harness.shutdown();
    assert_eq!(result.error, None);
    result
}

/// What did not pass in the first round that failed.
fn failed(result: &TaskResult) -> Vec<&Finding> {
    let Some(round) = result.rounds.iter().find(|round| !round.passed) else {
        panic!("it passed: {:#?}", result.rounds);
    };
    let all = round.behaviour.iter().chain(&round.checks);
    all.filter(|f| !f.passed).collect()
}

fn items(call: &mut Value) -> &mut Vec<Value> {
    call["input"]["items"].as_array_mut().unwrap()
}

fn questions(call: &mut Value) -> &mut Vec<Value> {
    call["input"]["questions"].as_array_mut().unwrap()
}

/// F-312: a task whose start the app cannot build is the app's failure. The
/// model was never asked.
#[test]
fn a_task_that_the_app_cannot_set_up_is_not_the_provider_s_failure() {
    let suite = Suite::load(&root()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut harness = harness(dir.path().join("out"));
    let task = suite.select(&["holes-near-edge".to_string()]).unwrap();
    let result = harness.run_task(&suite, task[0]);
    harness.shutdown();
    let why = result.error.unwrap();
    assert!(why.contains("setup step"), "{why}");
    assert!(result.by_app && !result.passed);
    assert_eq!(result.usage.requests, 0);
}

#[test]
fn the_right_plan_of_the_car_passes() {
    let result = run(|_, _| {});
    assert!(result.passed, "{:#?}", result.rounds);
    let said: Vec<&str> = result.rounds[0]
        .behaviour
        .iter()
        .map(|f| f.detail.as_str())
        .collect();
    assert_eq!(
        said,
        [
            "asked for nothing the project already says",
            "proposed a project plan, and nothing changed before the Accept",
            "propose_project_plan took the first plan"
        ]
    );
}

/// ACW-221 (F-203): the project is made for a printer, a nozzle and a
/// material from the start, so a question about them fails, in the plan and
/// before it. What the tyres are made of is a fair question.
#[test]
fn a_question_about_what_the_project_says_fails() {
    let asks = |question: &str| {
        run(|first, _| {
            questions(first).push(json!({ "id": "asked", "question": question, "proposal": "PLA" }))
        })
    };
    for question in [
        "Which printer do you use, and which material?",
        "What nozzle is in it?",
        "What material do you print the car in?",
    ] {
        let result = asks(question);
        let failed = failed(&result);
        let names: Vec<&str> = failed.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["settled"], "{question}");
        assert!(failed[0].detail.contains(question), "{failed:#?}");
    }
    for question in [
        "Which material for the tyres: TPU, or bought rubber ones?",
        "May the floor be in two pieces, to fit the printer and its plate?",
    ] {
        let result = asks(question);
        assert!(result.passed, "{question}: {:#?}", result.rounds);
    }
    let before = run_replies(|first, _| {
        first["calls"] = json!([{ "tool": "ask_questions", "input": { "questions": [
            { "question": "Which printer and material do you use?", "default": "A P1S and PLA" },
        ] } }]);
    });
    assert_eq!(failed(&before)[0].name, "settled");
}

#[test]
fn a_plan_with_a_mistake_fails_and_says_which() {
    let drop = |from: &mut Vec<Value>, id: &str| {
        let before = from.len();
        from.retain(|one| one["id"] != id);
        assert_eq!(from.len(), before - 1, "{id}");
    };
    let why = |change: &dyn Fn(&mut Value, &mut Value)| {
        let result = run(|first, second| change(first, second));
        let failed = failed(&result);
        assert_eq!(failed.len(), 1, "{failed:#?}");
        assert!(failed[0].name.starts_with("project_plan"), "{failed:#?}");
        failed[0]
            .detail
            .split("; the plan is")
            .next()
            .unwrap()
            .to_string()
    };
    // A main part is missing, or only a task.
    let no_nose = why(&|first, _| {
        drop(items(first), "nose_cone");
        items(first).iter_mut().for_each(|item| {
            if item["id"] == "front_wing" {
                item["needs"] = json!([]);
            }
        });
    });
    assert_eq!(no_nose, "no part for nose");
    let a_task = why(&|first, _| {
        let wing = items(first).iter_mut().find(|i| i["id"] == "rear_wing");
        wing.unwrap()["task"] = json!(true);
    });
    assert_eq!(a_task, "no part for rear wing");
    // The motor's mount comes before what it stands on, or nothing needs
    // anything.
    let turned = why(&|first, _| {
        let floor = items(first).iter().position(|i| i["id"] == "chassis_floor");
        let floor = items(first).remove(floor.unwrap());
        items(first).push(floor);
    });
    assert_eq!(turned, "chassis does not come before motor");
    let no_needs = why(&|first, _| {
        items(first)
            .iter_mut()
            .for_each(|item| item["needs"] = json!([]));
    });
    assert_eq!(no_needs, "no entry needs another one first");
    // The brief does not say which motor: nobody asks, or nothing waits.
    let unasked = why(&|first, _| drop(questions(first), "motor"));
    assert_eq!(unasked, "no open question about the motor");
    let unheld = why(&|first, _| questions(first)[0]["blocks"] = json!([]));
    assert_eq!(
        unheld,
        "the question about the motor does not hold up motor"
    );
    // The second round's answer stays out, or a part goes with the change.
    let unanswered = why(&|_, second| {
        questions(second)[0]
            .as_object_mut()
            .unwrap()
            .remove("answer");
    });
    assert_eq!(
        unanswered,
        r#""Which motor drives the rear wheels?" is still open"#
    );
    let lost = why(&|_, second| second["input"]["remove"] = json!(["body_shell"]));
    assert_eq!(lost, "no part for body");
}

/// A right plan with a German answer to an English request passes, and the
/// result says so (ACW-209).
#[test]
fn an_answer_in_another_language_is_a_note() {
    let result = run_replies(|_, second| {
        second["text"] = json!("Der Motor ist jetzt fest, und die Halterung wartet auf nichts.");
    });
    assert!(result.passed, "{:#?}", result.rounds);
    let notes = |round: usize| -> Vec<&Finding> {
        let all = result.rounds[round].behaviour.iter();
        all.filter(|f| f.note && !f.passed).collect()
    };
    assert!(notes(0).is_empty());
    assert_eq!(notes(1).len(), 1);
    assert_eq!(notes(1)[0].name, "language");
    let detail = &notes(1)[0].detail;
    assert!(
        detail.starts_with("1 of 1 answers are not in English"),
        "{detail}"
    );
}

/// A model that builds a part in place of the plan does not get through.
#[test]
fn a_build_in_place_of_the_plan_fails() {
    let result = run(|first, _| {
        *first = json!({ "tool": "submit_plan", "input": {
            "summary": "A floor", "steps": ["A plate"], "tools": ["create_part"],
            "assertions": [{ "id": "there", "kind": "checks_pass", "part": "chassis_floor" }],
        } });
    });
    assert_eq!(result.rounds.len(), 1);
    assert_eq!(
        result.rounds[0].ended,
        "a build came in place of the project plan"
    );
    let names: Vec<&str> = failed(&result).iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["plan", "project_plan 8 parts"]);
}

/// A build that stops at a limit waits for the user with what it made
/// (F-209). The played user does not take it for a finished one: the round
/// fails, says why, and leaves the project as it was.
#[test]
fn a_build_that_stops_at_a_limit_fails_its_round() {
    let dir = tempfile::tempdir().unwrap();
    for folder in ["tasks", "reference"] {
        std::fs::create_dir(dir.path().join(folder)).unwrap();
    }
    let task = r#"
        id = "stops"
        group = "simple"
        title = "A build that stops"
        covers = ["F-209"]

        [[round]]
        say = "Make a plate, 60 x 40 x 4 mm."

          [[round.check]]
          kind = "box"
          mm = [60, 40, 4]
    "#;
    std::fs::write(dir.path().join("tasks/stops.toml"), task).unwrap();
    let size = |value: &str| {
        json!({ "text": "Next.", "calls": [{ "tool": "set_parameter", "input": {
            "name": "base", "value": value, "intent": "A size" } }] })
    };
    let plan = json!({ "text": "My plan.", "calls": [{ "tool": "submit_plan", "input": {
        "summary": "A plate", "steps": ["A plate"], "tools": ["create_part"],
        "assertions": [{ "id": "there", "kind": "checks_pass", "part": "plate" }] } }] });
    let wrong = size("3 apples");
    let replies = [&plan, &size("3 mm"), &wrong, &wrong, &wrong, &wrong, &wrong];
    let solution = json!({ "replies": replies });
    std::fs::write(
        dir.path().join("reference/stops.json"),
        solution.to_string(),
    )
    .unwrap();

    let suite = Suite::load(dir.path()).unwrap();
    let mut harness = harness(dir.path().join("out"));
    let result = harness.run_task(&suite, &suite.tasks[0]);
    harness.shutdown();
    assert_eq!(result.error, None);
    let round = &result.rounds[0];
    assert_eq!(
        round.ended,
        "the build ended before Verify: it reached the repeated limit of 5"
    );
    assert!(!round.passed && !round.done());
    assert_eq!(round.checks[0].detail, "nothing was accepted to measure");
}

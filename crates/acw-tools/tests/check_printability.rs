//! ACW-57 (F-504, D-10): `check_printability@1` on the command path. The
//! worker measures; the limits come from the part's target and the rules
//! (AD-04), and a part checked once is not checked again (NF-09).

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex, RwLock};

use acw_checks::{Check, Status};
use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_print::Catalog;
use acw_tools::geometry::Method;
use acw_tools::{
    CommandPath, Confirmation, Context, Envelope, ErrorCode, Geometry, LibraryExecutor, MemoryLog,
    Registry, Request, SharedCatalog, Sinks, ToolError,
};
use serde_json::{Map, Value, json};

const AT: &str = "2026-12-22T10:00:00Z";
const PLA: &str = "bambu_lab_p1s_0_4_stainless_steel_textured_pei_pla";

/// A stand-in for the worker: it notes each check it is asked for, and
/// answers with `answer`. A plate 99 mm thick does not rebuild; one 98 mm
/// thick meets a kernel that did not load; one 97 mm thick has no body;
/// one 96 mm thick has a body without its box.
#[derive(Clone)]
struct Worker {
    asked: Arc<Mutex<Vec<Value>>>,
    answer: Arc<Mutex<Result<Value, ToolError>>>,
}

impl Worker {
    fn new() -> Self {
        Self {
            asked: Arc::default(),
            answer: Arc::new(Mutex::new(Ok(ledge(90.0)))),
        }
    }

    fn answers(&self, answer: Result<Value, ToolError>) {
        *self.answer.lock().unwrap() = answer;
    }

    fn asked(&self) -> Vec<Value> {
        self.asked.lock().unwrap().clone()
    }
}

/// The worker's answer for a part whose steepest overhang is `angle`, on
/// the face `ledge.start`, and whose thinnest wall is 4 mm.
fn ledge(angle: f64) -> Value {
    let faces = if angle > 45.0 {
        json!(["ledge.start"])
    } else {
        json!([])
    };
    json!({
        "part": "plate",
        "overhang": { "angle_deg": angle, "faces": faces, "unnamed": 0 },
        "horizontal_hole": { "widest_mm": null, "faces": [], "unnamed": 0 },
        "bridge": { "longest_mm": null, "faces": [], "unnamed": 0 },
        "island": { "count": 0, "faces": [], "unnamed": 0 },
        "trapped_volume": { "count": 0, "faces": [], "unnamed": 0 },
        "min_wall": { "thinnest_mm": 4.0, "faces": [], "unnamed": 0 },
        "smallest_feature": { "thinnest_mm": 4.0, "faces": [], "unnamed": 0 }
    })
}

/// What the worker measures of a part whose main load nobody named.
const OF_THE_WORKER: [Check; 7] = [
    Check::Overhang,
    Check::HorizontalHole,
    Check::Bridge,
    Check::Island,
    Check::TrappedVolume,
    Check::MinWall,
    Check::SmallestFeature,
];

/// Those and the core's own.
fn every() -> Vec<Check> {
    [&OF_THE_WORKER[..], &[Check::BuildVolume]].concat()
}

/// The result of `check` in `measure`.
fn result_of(measure: &Map<String, Value>, check: Check) -> Value {
    let results = measure["results"].as_array().unwrap();
    let found = results.iter().find(|r| r["check"] == check.name());
    found.unwrap().clone()
}

impl Geometry for Worker {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        // The resolved extrude carries the thickness as a number.
        let extrude = request.pointer("/features/1").and_then(Value::as_object);
        if extrude.is_some_and(|f| f.values().any(|v| v == &json!(99.0))) {
            return Err(
                ToolError::new(ErrorCode::KernelFailed, "the extrude fails").at_feature("body")
            );
        }
        if extrude.is_some_and(|f| f.values().any(|v| v == &json!(98.0))) {
            return Err(ToolError::new(
                ErrorCode::KernelFailed,
                "the kernel did not load: ImportError",
            ));
        }
        // The round plate: as wide as its circle, as thick as the extrude.
        // A plate 97 mm thick has no body, as a part of standard parts only.
        let d = request
            .pointer("/features/0/entities/0/circle/d_mm")
            .and_then(Value::as_f64)
            .unwrap();
        let t = extrude.unwrap()["distance_mm"].as_f64().unwrap();
        let bodies = if t == 97.0 {
            json!({})
        } else if t == 96.0 {
            json!({ "main": { "volume_mm3": 1.0 } })
        } else {
            let r = d / 2.0;
            json!({ "main": { "volume_mm3": std::f64::consts::PI * r * r * t,
                "bbox_mm": { "min": [-r, -r, 0.0], "max": [r, r, t] } } })
        };
        Ok(json!({ "bodies": bodies, "features": [] }))
    }

    fn check(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.asked.lock().unwrap().push(request.clone());
        self.answer.lock().unwrap().clone()
    }
}

fn builtin() -> SharedCatalog {
    Arc::new(RwLock::new(Catalog::builtin().unwrap()))
}

/// A round plate `d` across, 20 mm, of thickness `t`, 4 mm, made for no
/// printer yet.
fn project(worker: &Worker) -> CommandPath {
    let graph = json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"], "aliases": {},
        "features": [
            { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "d" } }] },
            { "type": "extrude", "id": "body", "intent": "i-1", "profile": "outline",
              "distance": "t", "operation": "new" },
        ]
    });
    let record = Intent {
        part: Some("plate".into()),
        feature: None,
        text: "Why".into(),
        author: Author::User,
        at: AT.into(),
    };
    let mut state = ProjectState::new();
    state
        .apply(
            &ChangeSet::default()
                .set_parameter("t", "4 mm")
                .set_parameter("d", "20 mm")
                .set_part("plate", graph)
                .add_intent("i-1", record),
        )
        .unwrap();
    CommandPath::new(
        Registry::new(),
        Box::new(LibraryExecutor::new(builtin())),
        Box::new(worker.clone()),
        Transactions::new(state, 1),
    )
}

/// The plate, made for PLA on a P1S.
fn made_for_pla(worker: &Worker) -> CommandPath {
    let mut path = project(worker);
    let set = hand(
        &mut path,
        "set_target",
        &json!({ "printer": "bambu-lab-p1s", "material": "pla" }),
    );
    assert!(set.ok, "{set:?}");
    path
}

/// The user's own change, with their click on the confirmation.
fn hand(path: &mut CommandPath, tool: &str, input: &Value) -> Envelope {
    let confirmation = path
        .registry()
        .check(&Context::user(), tool, input)
        .ok()
        .map(|checked| Confirmation::user_clicked(&checked));
    let revision = path.transactions().revision();
    path.hand(
        Request {
            tool,
            input,
            confirmation: confirmation.as_ref(),
            at: AT,
        },
        "edit",
        revision,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    )
}

fn check(path: &mut CommandPath, input: &Value) -> Envelope {
    let envelope = path.read(
        Request {
            tool: "check_printability",
            input,
            confirmation: None,
            at: AT,
        },
        &mut MemoryLog::default(),
    );
    path.registry()
        .conforms("check_printability", &envelope)
        .unwrap();
    envelope
}

fn plate() -> Value {
    json!({ "part": "plate" })
}

fn error_of(envelope: &Envelope) -> (ErrorCode, Option<String>) {
    let err = envelope.error.as_ref().unwrap();
    (err.code, err.field.clone())
}

#[test]
fn an_overhang_past_the_limit_warns_and_names_its_face() {
    let worker = Worker::new();
    let mut path = made_for_pla(&worker);
    let envelope = check(&mut path, &plate());
    assert!(envelope.ok, "{envelope:?}");
    assert_eq!(envelope.measure["target"], PLA);
    assert_eq!(envelope.measure["version"].as_str().unwrap().len(), 64);
    let results = envelope.measure["results"].as_array().unwrap();
    assert_eq!(
        results[0],
        json!({
            "check": "overhang",
            "status": "warn",
            "angle_deg": 90.0,
            "limit_deg": 45.0,
            "faces": ["ledge.start"]
        })
    );
    // The walls pass: 4 mm against PLA's two lines, and against the nozzle.
    let wall = result_of(&envelope.measure, Check::MinWall);
    assert_eq!(
        (&wall["status"], &wall["value_mm"]),
        (&json!("pass"), &json!(4.0))
    );
    let detail = result_of(&envelope.measure, Check::SmallestFeature);
    assert_eq!(detail["limit_mm"], 0.4);
    // No hole on its side and no bridge: nothing to measure, and it passes.
    assert_eq!(
        result_of(&envelope.measure, Check::Bridge),
        json!({ "check": "bridge", "status": "pass", "limit_mm": 10.0, "faces": [] })
    );
    // The fit in the usable volume reads the kept rebuild's box (F-802).
    assert_eq!(
        result_of(&envelope.measure, Check::BuildVolume),
        json!({
            "check": "build_volume",
            "status": "pass",
            "size_mm": [20.0, 20.0, 4.0],
            "usable_mm": [256.0, 256.0, 250.0]
        })
    );
    // In the order of the check list. Nobody named the plate's main load, so
    // its corners are not among them.
    let checks: Vec<&str> = results
        .iter()
        .map(|r| r["check"].as_str().unwrap())
        .collect();
    assert_eq!(checks, every().iter().map(|c| c.name()).collect::<Vec<_>>());
    assert!(envelope.measure.get("not_checked").is_none());
    assert_eq!(envelope.affected, ["plate"]);

    // The worker got the part's request and finished limits (AD-04), all
    // checks in one call.
    let asked = worker.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["part"], "plate");
    let checks = asked[0]["checks"].as_object().unwrap();
    assert_eq!(
        checks["overhang"],
        json!({ "max_deg": 45.0, "max_ledge_mm": 0.8, "max_rim_mm": 0.4, "min_gap_mm": 0.08 })
    );
    assert_eq!(checks["horizontal_hole"]["max_d_mm"], 6.35);
    assert_eq!(checks["bridge"]["max_span_mm"], 10.0);
    assert!(checks.get("sharp_corner").is_none());
    assert_eq!(
        checks["smallest_feature"],
        json!({ "min_mm": 0.4, "max_lean_deg": 45.0 })
    );
    let min_wall = checks["min_wall"]["min_mm"].as_f64().unwrap();
    assert!((min_wall - 0.84).abs() < 1e-9, "{min_wall}");
    assert!(asked[0]["features"].is_array());
}

#[test]
fn an_overhang_within_the_limit_passes() {
    let worker = Worker::new();
    worker.answers(Ok(ledge(45.0)));
    let mut path = made_for_pla(&worker);
    let envelope = check(
        &mut path,
        &json!({ "part": "plate", "checks": ["overhang"] }),
    );
    assert!(envelope.ok, "{envelope:?}");
    assert_eq!(envelope.measure["results"][0]["status"], "pass");
    assert_eq!(envelope.measure["results"][0]["faces"], json!([]));
}

#[test]
fn an_unchanged_part_is_checked_once_and_an_edit_checks_again() {
    let worker = Worker::new();
    let mut path = made_for_pla(&worker);
    let first = check(&mut path, &plate());
    let second = check(&mut path, &plate());
    assert_eq!(first.measure, second.measure);
    assert_eq!(worker.asked().len(), 1);

    let edit = hand(
        &mut path,
        "set_parameter",
        &json!({ "name": "t", "value": "5 mm" }),
    );
    assert!(edit.ok, "{edit:?}");
    let third = check(&mut path, &plate());
    assert_ne!(third.measure["version"], first.measure["version"]);
    assert_eq!(worker.asked().len(), 2);
}

#[test]
fn a_part_made_for_no_printer_cannot_be_checked() {
    let worker = Worker::new();
    let mut path = project(&worker);
    let envelope = check(&mut path, &plate());
    assert_eq!(
        error_of(&envelope),
        (ErrorCode::InvalidInput, Some("part".into()))
    );
    assert!(worker.asked().is_empty());
}

/// F-404: nobody prints a part that is bought, so nothing of it is checked.
#[test]
fn a_bought_part_is_not_checked() {
    let worker = Worker::new();
    let mut path = made_for_pla(&worker);
    let bought = json!({ "part": "plate", "bought": true });
    assert!(hand(&mut path, "set_target", &bought).ok);
    for tool in ["check_printability", "score_orientations"] {
        let envelope = path.read(
            Request {
                tool,
                input: &plate(),
                confirmation: None,
                at: AT,
            },
            &mut MemoryLog::default(),
        );
        let err = envelope.error.unwrap();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{tool}");
        assert!(err.message.contains("nobody prints it"), "{}", err.message);
    }
    assert!(path.checks_question("plate", &Check::ALL).is_none());
    assert!(path.ways_question("plate").is_none());
    assert!(worker.asked().is_empty());
}

#[test]
fn a_missing_part_is_invalid_input() {
    let worker = Worker::new();
    let mut path = made_for_pla(&worker);
    let envelope = check(&mut path, &json!({ "part": "lid" }));
    assert_eq!(
        error_of(&envelope),
        (ErrorCode::InvalidInput, Some("part".into()))
    );
}

/// The ways to lie themselves are in `tests/orientation.rs` (F-506).
#[test]
fn a_worker_that_cannot_measure_the_ways_gives_no_best() {
    let worker = Worker::new();
    let mut path = made_for_pla(&worker);
    let envelope = check(
        &mut path,
        &json!({ "part": "plate", "orientation": "best" }),
    );
    assert_eq!(error_of(&envelope), (ErrorCode::WorkerCrashed, None));
    let modeled = check(
        &mut path,
        &json!({ "part": "plate", "orientation": "as_modeled" }),
    );
    assert!(modeled.ok, "{modeled:?}");
}

#[test]
fn the_checks_named_run_in_the_order_of_the_check_list() {
    let worker = Worker::new();
    worker.answers(Ok(ledge(0.0)));
    let mut path = made_for_pla(&worker);
    let envelope = check(
        &mut path,
        &json!({ "part": "plate", "checks": ["build_volume", "min_wall"] }),
    );
    assert!(envelope.ok, "{envelope:?}");
    let checks: Vec<&str> = envelope.measure["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["check"].as_str().unwrap())
        .collect();
    assert_eq!(checks, ["min_wall", "build_volume"]);
    // The worker is asked only for the worker check named.
    let asked = worker.asked();
    let sent: Vec<&String> = asked[0]["checks"].as_object().unwrap().keys().collect();
    assert_eq!(sent, ["min_wall"]);
}

/// `path` with the plate's target pinned without print settings, as an
/// imported printer is.
fn without_print_settings(path: &CommandPath, worker: &Worker) -> CommandPath {
    let state = path.transactions().state();
    let name = state.target_of("plate").unwrap().to_string();
    let mut target = state.target(&name).unwrap().clone();
    let printer = target["printer"].as_object_mut().unwrap();
    let removed = printer.remove("print_defaults").unwrap();
    // The sources only the print settings cited go with them.
    let rest = serde_json::to_string(&*printer).unwrap();
    let sources = printer["sources"].as_object_mut().unwrap();
    for key in removed
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|d| d["cite"].as_array().unwrap())
        .filter_map(Value::as_str)
    {
        if rest.matches(&format!("\"{key}\"")).count() <= 1 {
            sources.remove(key);
        }
    }
    let mut state = state.clone();
    state
        .apply(&ChangeSet::default().set_target(&name, target))
        .unwrap();
    CommandPath::new(
        Registry::new(),
        Box::new(LibraryExecutor::new(builtin())),
        Box::new(worker.clone()),
        Transactions::new(state, 1),
    )
}

#[test]
fn a_minimum_wall_the_target_cannot_measure_is_named_with_why() {
    let worker = Worker::new();
    let mut path = without_print_settings(&made_for_pla(&worker), &worker);
    let envelope = check(&mut path, &plate());
    assert!(envelope.ok, "{envelope:?}");
    let checks: Vec<&str> = envelope.measure["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["check"].as_str().unwrap())
        .collect();
    let but_the_wall = every().into_iter().filter(|c| *c != Check::MinWall);
    assert_eq!(checks, but_the_wall.map(Check::name).collect::<Vec<_>>());
    let not_checked = &envelope.measure["not_checked"];
    assert_eq!(not_checked[0]["check"], "min_wall");
    let reason = not_checked[0]["reason"].as_str().unwrap();
    assert!(reason.contains("line width"), "{reason}");
    // The worker was not asked to measure against a guess.
    assert!(worker.asked()[0]["checks"].get("min_wall").is_none());

    // Asked for by name, it is not run either, and says so.
    let named = check(
        &mut path,
        &json!({ "part": "plate", "checks": ["min_wall"] }),
    );
    assert!(named.ok, "{named:?}");
    assert_eq!(named.measure["results"], json!([]));
    assert_eq!(named.measure["not_checked"][0]["check"], "min_wall");
}

#[test]
fn a_crash_is_tried_again_and_a_check_failure_is_not() {
    let worker = Worker::new();
    let mut path = made_for_pla(&worker);
    worker.answers(Err(ToolError::new(ErrorCode::WorkerCrashed, "gone")));
    let crashed = check(&mut path, &plate());
    assert_eq!(error_of(&crashed).0, ErrorCode::WorkerCrashed);
    let again = check(&mut path, &plate());
    assert_eq!(error_of(&again).0, ErrorCode::WorkerCrashed);
    assert_eq!(worker.asked().len(), 2);

    // A kernel failure at no feature is the check's own, and lasts.
    worker.answers(Err(ToolError::new(ErrorCode::KernelFailed, "no mesh")));
    let failed = check(&mut path, &plate());
    assert_eq!(error_of(&failed).0, ErrorCode::CheckFailed);
    let kept = check(&mut path, &plate());
    assert_eq!(error_of(&kept).0, ErrorCode::CheckFailed);
    assert_eq!(worker.asked().len(), 3);
}

#[test]
fn an_answer_that_says_too_little_is_a_check_failure() {
    let worker = Worker::new();
    worker.answers(Ok(json!({ "part": "plate" })));
    let mut path = made_for_pla(&worker);
    let envelope = check(&mut path, &plate());
    assert_eq!(error_of(&envelope).0, ErrorCode::CheckFailed);
}

#[test]
fn a_part_that_does_not_rebuild_cannot_be_checked() {
    let worker = Worker::new();
    let mut broken = plate_of(&worker, "99 mm");
    let envelope = check(&mut broken, &plate());
    let err = envelope.error.as_ref().unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert!(err.message.contains("does not rebuild"), "{}", err.message);
    assert!(worker.asked().is_empty());
}

/// `worker`'s plate, `t` thick, built in the committed model by hand, as
/// the gate would refuse the edit.
fn plate_of(worker: &Worker, t: &str) -> CommandPath {
    let path = made_for_pla(worker);
    let mut state = path.transactions().state().clone();
    state
        .apply(&ChangeSet::default().set_parameter("t", t))
        .unwrap();
    CommandPath::new(
        Registry::new(),
        Box::new(LibraryExecutor::new(builtin())),
        Box::new(worker.clone()),
        Transactions::new(state, 1),
    )
}

#[test]
fn a_rebuild_the_worker_failed_is_reported_until_a_call_runs_it_again() {
    let worker = Worker::new();
    let mut path = plate_of(&worker, "98 mm");
    let waiting = path.part_checks("plate", &Check::ALL, false).unwrap();
    assert_eq!(waiting.waiting, every());

    // A kernel that did not load is the worker's failure, not the part's.
    let err = path.part_checks("plate", &Check::ALL, true).unwrap_err();
    assert_eq!(err.code, ErrorCode::WorkerCrashed);
    assert!(err.message.contains("did not load"), "{}", err.message);

    // Without a run it stands, and nothing waits, so a caller that runs
    // what waits does not rebuild for ever.
    let after = path.part_checks("plate", &Check::ALL, false).unwrap();
    assert!(after.waiting.is_empty());
    assert_eq!(after.failed.unwrap().code, ErrorCode::WorkerCrashed);
    assert!(worker.asked().is_empty());

    let envelope = check(&mut path, &plate());
    assert_eq!(error_of(&envelope).0, ErrorCode::WorkerCrashed);
}

#[test]
fn checks_that_are_not_kept_wait_unless_they_are_run() {
    let worker = Worker::new();
    let mut path = made_for_pla(&worker);
    let waiting = path.part_checks("plate", &Check::ALL, false).unwrap();
    assert_eq!(waiting.checks.target, PLA);
    assert!(waiting.checks.results.is_empty());
    assert_eq!(waiting.waiting, every());
    assert!(worker.asked().is_empty());

    let run = path.part_checks("plate", &Check::ALL, true).unwrap();
    assert!(run.waiting.is_empty());
    let ran: Vec<Check> = run.checks.results.iter().map(|r| r.check).collect();
    assert_eq!(ran, every());
    assert_eq!(run.checks.results[0].status, Status::Warn);
    assert_eq!(run.checks.version, waiting.checks.version);

    let kept = path.part_checks("plate", &Check::ALL, false).unwrap();
    assert_eq!(kept, run);
    assert_eq!(worker.asked().len(), 1);
}

#[test]
fn a_crash_is_reported_until_a_call_runs_the_check_again() {
    let worker = Worker::new();
    let mut path = made_for_pla(&worker);
    worker.answers(Err(ToolError::new(ErrorCode::WorkerCrashed, "gone")));
    let run = path.part_checks("plate", &Check::ALL, true).unwrap();
    assert_eq!(run.failed.unwrap().code, ErrorCode::WorkerCrashed);

    // Without a run, the crash stands and nothing waits: a caller that runs
    // what waits does not run it for ever.
    let after = path.part_checks("plate", &Check::ALL, false).unwrap();
    assert!(after.waiting.is_empty());
    assert_eq!(after.failed.unwrap().code, ErrorCode::WorkerCrashed);
    assert_eq!(worker.asked().len(), 1);

    // A call that runs the checks tries again.
    worker.answers(Ok(ledge(30.0)));
    let again = path.part_checks("plate", &Check::ALL, true).unwrap();
    assert_eq!(again.failed, None);
    assert_eq!(again.checks.results[0].status, Status::Pass);
    assert_eq!(worker.asked().len(), 2);
}

/// The model may be let go of while the worker checks (ACW-191, NF-05): the
/// question and its answer give what a call gives that waits for the worker.
#[test]
fn a_question_asked_beside_the_model_gives_what_a_call_gives() {
    let worker = Worker::new();
    let mut path = made_for_pla(&worker);
    let question = path.checks_question("plate", &Check::ALL).unwrap();
    assert_eq!(question.part(), "plate");
    assert_eq!(question.method(), Method::Check);
    assert_eq!(worker.asked().len(), 0, "the gate asks nobody by itself");
    assert!(path.still_asked(&question));
    let waiting = path.part_checks("plate", &Check::ALL, false).unwrap();
    assert_eq!(waiting.waiting, OF_THE_WORKER);

    path.answered(&question, Ok(ledge(90.0))).unwrap();
    assert!(!path.still_asked(&question), "it has its answer");
    assert_eq!(path.checks_question("plate", &Check::ALL), None);
    let beside = path.part_checks("plate", &Check::ALL, false).unwrap();
    assert!(beside.waiting.is_empty());

    let mut path = made_for_pla(&worker);
    let called = path.part_checks("plate", &Check::ALL, true).unwrap();
    assert_eq!(called, beside);
    assert_eq!(worker.asked(), [question.call().clone()]);
}

/// ACW-191: an answer shows only for the part it is about, as it was then.
#[test]
fn an_answer_for_an_older_version_never_shows_for_the_newer() {
    let worker = Worker::new();
    let mut path = made_for_pla(&worker);
    let set = |path: &mut CommandPath, t: &str| {
        let set = hand(path, "set_parameter", &json!({ "name": "t", "value": t }));
        assert!(set.ok, "{set:?}");
    };
    let results = |path: &mut CommandPath| {
        let checks = path.part_checks("plate", &Check::ALL, false).unwrap();
        (checks.waiting.len(), checks.checks.results.len())
    };
    let old = path.checks_question("plate", &Check::ALL).unwrap();
    set(&mut path, "5 mm");
    assert!(!path.still_asked(&old));
    path.answered(&old, Ok(ledge(90.0))).unwrap();
    assert_eq!(results(&mut path), (7, 1), "only the core's own check");
    let new = path.checks_question("plate", &Check::ALL).unwrap();
    assert!(path.still_asked(&new));

    // The part as it was brings its answer back.
    set(&mut path, "4 mm");
    assert_eq!(results(&mut path), (0, 8));
    assert!(!path.still_asked(&new));

    // Nor does an answer for another target, whose walls are thicker.
    set(&mut path, "5 mm");
    let petg = json!({ "printer": "bambu-lab-p1s", "material": "petg", "nozzle_mm": 0.6 });
    let target = hand(&mut path, "set_target", &petg);
    assert!(target.ok, "{target:?}");
    assert!(!path.still_asked(&new));
}

/// A check the assistant calls meanwhile may end first. What stops the one
/// beside the model then says nothing about the part.
#[test]
fn a_failure_never_takes_the_place_of_a_result() {
    let worker = Worker::new();
    let mut path = made_for_pla(&worker);
    let question = path.checks_question("plate", &Check::ALL).unwrap();
    let called = path.part_checks("plate", &Check::ALL, true).unwrap();
    assert!(!path.still_asked(&question));
    let late = ToolError::new(ErrorCode::LimitExceeded, "it took too long");
    let told = path.answered(&question, Err(late.clone())).unwrap_err();
    assert_eq!(told.code, ErrorCode::LimitExceeded);
    let kept = path.part_checks("plate", &Check::ALL, false).unwrap();
    assert_eq!(kept, called);

    // Without a result it is reported, and nothing waits for ever.
    let mut path = made_for_pla(&worker);
    let question = path.checks_question("plate", &Check::ALL).unwrap();
    path.answered(&question, Err(late)).unwrap_err();
    let failed = path.part_checks("plate", &Check::ALL, false).unwrap();
    assert!(failed.waiting.is_empty());
    assert_eq!(failed.failed.unwrap().code, ErrorCode::LimitExceeded);
    assert_eq!(path.checks_question("plate", &Check::ALL), None);
}

/// A part that cannot be checked has no question for the worker, and
/// [`CommandPath::part_checks`] says why.
#[test]
fn a_part_that_cannot_be_checked_asks_nothing() {
    let worker = Worker::new();
    let mut path = project(&worker);
    assert_eq!(path.checks_question("plate", &Check::ALL), None);
    assert_eq!(path.ways_question("plate"), None);
    assert_eq!(path.checks_question("lid", &Check::ALL), None);
    assert_eq!(worker.asked().len(), 0);
}

/// The plate's build_volume result as `check_printability@1` gives it.
/// F-805: a new target asks for a new look, so a check that crashed waits
/// again, while a check that failed for the part itself stands.
#[test]
fn a_retry_lets_only_what_the_worker_stopped_run_again() {
    let worker = Worker::new();
    let mut path = made_for_pla(&worker);
    let waiting = |path: &mut CommandPath| {
        let checks = path.part_checks("plate", &Check::ALL, false).unwrap();
        checks.waiting
    };
    worker.answers(Err(ToolError::new(ErrorCode::WorkerCrashed, "gone")));
    path.part_checks("plate", &Check::ALL, true).unwrap();
    assert!(waiting(&mut path).is_empty());
    path.retry_checks("plate");
    assert_eq!(waiting(&mut path), OF_THE_WORKER);

    // The kernel cannot check this part: asking again gives the same.
    worker.answers(Err(ToolError::new(ErrorCode::KernelFailed, "no walls")));
    path.part_checks("plate", &Check::ALL, true).unwrap();
    path.retry_checks("plate");
    assert!(waiting(&mut path).is_empty());

    // Nothing to let go of, and no such part: neither is an error.
    path.retry_checks("plate");
    path.retry_checks("lid");
}

fn volume_of(path: &mut CommandPath) -> Value {
    let envelope = check(
        path,
        &json!({ "part": "plate", "checks": ["build_volume"] }),
    );
    assert!(envelope.ok, "{envelope:?}");
    let [result] = envelope.measure["results"]
        .as_array()
        .unwrap()
        .clone()
        .try_into()
        .unwrap();
    result
}

#[test]
fn a_part_that_grows_past_the_plate_is_flagged_at_once_with_the_excess_per_axis() {
    // AC-14 (F-802): the fit is a core check. It reads the box of the
    // rebuild the commit kept, so it shows right after the change, without
    // the worker, as the issues panel reads it.
    let worker = Worker::new();
    let mut path = made_for_pla(&worker);
    assert_eq!(volume_of(&mut path)["status"], "pass");

    let grown = hand(
        &mut path,
        "set_parameter",
        &json!({ "name": "d", "value": "268 mm" }),
    );
    assert!(
        grown.ok,
        "a check finding never blocks a change (AD-17): {grown:?}"
    );
    let live = path.part_checks("plate", &Check::ALL, false).unwrap();
    let [result] = live.checks.results.try_into().unwrap();
    assert_eq!(result.check, Check::BuildVolume);
    assert_eq!(result.status, Status::Fail);
    assert_eq!(result.excess_mm, Some(vec![12.0, 12.0, 0.0]));
    assert_eq!(live.waiting, OF_THE_WORKER);
    assert!(worker.asked().is_empty(), "the worker measures no box");

    assert_eq!(
        volume_of(&mut path),
        json!({ "check": "build_volume", "status": "fail", "excess_mm": [12.0, 12.0, 0.0],
                "size_mm": [268.0, 268.0, 4.0], "usable_mm": [256.0, 256.0, 250.0] })
    );
    assert!(worker.asked().is_empty());

    // Too tall: the excess is along Z alone.
    let tall = hand(
        &mut path,
        "set_parameter",
        &json!({ "name": "d", "value": "20 mm" }),
    );
    assert!(tall.ok, "{tall:?}");
    let tall = hand(
        &mut path,
        "set_parameter",
        &json!({ "name": "t", "value": "255.5 mm" }),
    );
    assert!(tall.ok, "{tall:?}");
    assert_eq!(volume_of(&mut path)["excess_mm"], json!([0.0, 0.0, 5.5]));
}

#[test]
fn a_box_with_no_place_clear_of_the_cutter_corner_warns_with_the_zone() {
    let worker = Worker::new();
    let mut path = made_for_pla(&worker);
    let wide = hand(
        &mut path,
        "set_parameter",
        &json!({ "name": "d", "value": "250 mm" }),
    );
    assert!(wide.ok, "{wide:?}");
    let result = volume_of(&mut path);
    assert_eq!(result["status"], "warn");
    assert_eq!(result["zones"], json!(["Filament cutter stopper"]));
    assert!(result.get("excess_mm").is_none(), "{result}");
}

#[test]
fn a_part_with_no_body_cannot_be_checked() {
    let worker = Worker::new();
    let mut path = plate_of(&worker, "97 mm");
    let envelope = check(&mut path, &plate());
    let err = envelope.error.as_ref().unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.message, "the part has no body to check");
    assert_eq!(err.part.as_deref(), Some("plate"));
    // The worker would find no more, so it is not asked.
    assert!(worker.asked().is_empty());

    let checked = path.part_checks("plate", &Check::ALL, false).unwrap();
    assert!(checked.checks.results.is_empty() && checked.waiting.is_empty());
    assert_eq!(checked.failed.unwrap().code, ErrorCode::InvalidInput);
}

#[test]
fn a_rebuild_without_a_box_keeps_only_the_core_check_from_running() {
    let worker = Worker::new();
    let mut path = plate_of(&worker, "96 mm");
    let checked = path.part_checks("plate", &Check::ALL, true).unwrap();
    let err = checked.failed.unwrap();
    assert_eq!(err.code, ErrorCode::CheckFailed);
    assert!(err.message.contains("no bbox_mm"), "{}", err.message);
    // The worker's checks still run.
    let checks: Vec<Check> = checked.checks.results.iter().map(|r| r.check).collect();
    assert_eq!(checks, OF_THE_WORKER);
    assert_eq!(worker.asked().len(), 1);
    let envelope = check(&mut path, &plate());
    assert_eq!(error_of(&envelope).0, ErrorCode::CheckFailed);
}

/// The worker's answer with the finding `measured` of `check`.
fn finding(check: Check, measured: Value) -> Value {
    let mut answer = ledge(0.0);
    answer[check.name()] = measured;
    answer
}

/// F-504: each new finding with its status, its measure and its faces.
#[test]
fn holes_bridges_islands_and_hollows_say_what_they_found() {
    for (check, measured, wanted) in [
        (
            Check::HorizontalHole,
            json!({ "widest_mm": 13.0, "faces": ["bore.side[h]"], "unnamed": 0 }),
            json!({ "status": "warn", "value_mm": 13.0, "limit_mm": 6.35 }),
        ),
        (
            Check::Bridge,
            json!({ "longest_mm": 24.0, "faces": ["slot.side[top]"], "unnamed": 0 }),
            json!({ "status": "warn", "value_mm": 24.0, "limit_mm": 10.0 }),
        ),
        (
            Check::Island,
            json!({ "count": 1, "faces": ["boss.start"], "unnamed": 0 }),
            json!({ "status": "fail", "count": 1 }),
        ),
        (
            Check::TrappedVolume,
            json!({ "count": 2, "faces": ["void.end"], "unnamed": 0 }),
            json!({ "status": "warn", "count": 2 }),
        ),
    ] {
        let worker = Worker::new();
        worker.answers(Ok(finding(check, measured.clone())));
        let mut path = made_for_pla(&worker);
        let envelope = check_all(&mut path);
        let mut wanted = wanted;
        wanted["check"] = json!(check.name());
        wanted["faces"] = measured["faces"].clone();
        assert_eq!(result_of(&envelope, check), wanted);
        // It is the only finding.
        let results = envelope["results"].as_array().unwrap();
        assert_eq!(results.iter().filter(|r| r["status"] != "pass").count(), 1);
    }
}

fn check_all(path: &mut CommandPath) -> Map<String, Value> {
    let envelope = check(path, &plate());
    assert!(envelope.ok, "{envelope:?}");
    envelope.measure
}

/// F-504, F-506: sharp corners are looked for once the user names the main
/// load, along the axis it runs, and a finding is only a note.
#[test]
fn a_named_load_has_the_corners_across_it_checked() {
    let worker = Worker::new();
    let mut path = made_for_pla(&worker);
    // Asked for by name without a load, the check says what it lacks.
    let named = json!({ "part": "plate", "checks": ["sharp_corner"] });
    let envelope = check(&mut path, &named);
    assert!(envelope.ok, "{envelope:?}");
    assert_eq!(envelope.measure["results"], json!([]));
    let lacks = &envelope.measure["not_checked"][0];
    assert_eq!(lacks["check"], "sharp_corner");
    assert!(
        lacks["reason"]
            .as_str()
            .unwrap()
            .contains("set_orientation load")
    );
    assert!(worker.asked().is_empty());

    let corners = json!({ "count": 2, "faces": ["base.end", "post.side[a]"], "unnamed": 0 });
    worker.answers(Ok(finding(Check::SharpCorner, corners)));
    let load = |path: &mut CommandPath, axis: &str| {
        let laid = hand(
            path,
            "set_orientation",
            &json!({ "part": "plate", "load": axis }),
        );
        assert!(laid.ok, "{laid:?}");
    };
    load(&mut path, "Z");
    let measure = check_all(&mut path);
    assert_eq!(
        result_of(&measure, Check::SharpCorner),
        json!({ "check": "sharp_corner", "status": "note", "count": 2,
                "faces": ["base.end", "post.side[a]"] })
    );
    let asked = worker.asked();
    assert_eq!(
        asked[0]["checks"]["sharp_corner"],
        json!({ "load": "Z", "max_turn_deg": 45.0 })
    );

    // Another load asks for the corners again, and for nothing else.
    load(&mut path, "X");
    check_all(&mut path);
    let asked = worker.asked();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[1]["checks"].as_object().unwrap().len(), 1);
    assert_eq!(asked[1]["checks"]["sharp_corner"]["load"], "X");
}

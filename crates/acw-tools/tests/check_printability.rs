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
use acw_tools::{
    CommandPath, Confirmation, Context, Envelope, ErrorCode, Geometry, LibraryExecutor, MemoryLog,
    Registry, Request, SharedCatalog, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-22T10:00:00Z";
const PLA: &str = "bambu_lab_p1s_0_4_stainless_steel_textured_pei_pla";

/// A stand-in for the worker: it notes each check it is asked for, and
/// answers with `answer`. A plate 99 mm thick does not rebuild; one 98 mm
/// thick meets a kernel that did not load.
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
/// the face `ledge.start`.
fn ledge(angle: f64) -> Value {
    let faces = if angle > 45.0 {
        json!(["ledge.start"])
    } else {
        json!([])
    };
    json!({
        "part": "plate",
        "overhang": { "angle_deg": angle, "faces": faces, "unnamed": 0 }
    })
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
        Ok(json!({ "bodies": {}, "features": [] }))
    }

    fn check(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.asked.lock().unwrap().push(request.clone());
        self.answer.lock().unwrap().clone()
    }
}

fn builtin() -> SharedCatalog {
    Arc::new(RwLock::new(Catalog::builtin().unwrap()))
}

/// A round plate of thickness `t`, 4 mm, made for no printer yet.
fn project(worker: &Worker) -> CommandPath {
    let graph = json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"], "aliases": {},
        "features": [
            { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "20 mm" } }] },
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
    assert_eq!(
        envelope.measure["results"],
        json!([{
            "check": "overhang",
            "status": "warn",
            "angle_deg": 90.0,
            "limit_deg": 45.0,
            "faces": ["ledge.start"]
        }])
    );
    assert_eq!(envelope.affected, ["plate"]);

    // The worker got the part's request and finished limits (AD-04).
    let asked = worker.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["part"], "plate");
    assert_eq!(
        asked[0]["checks"],
        json!({ "overhang": { "max_deg": 45.0 } })
    );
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

#[test]
fn orientations_are_not_scored_yet() {
    let worker = Worker::new();
    let mut path = made_for_pla(&worker);
    let envelope = check(
        &mut path,
        &json!({ "part": "plate", "orientation": "best" }),
    );
    assert_eq!(
        error_of(&envelope),
        (ErrorCode::InvalidInput, Some("orientation".into()))
    );
    let modeled = check(
        &mut path,
        &json!({ "part": "plate", "orientation": "as_modeled" }),
    );
    assert!(modeled.ok, "{modeled:?}");
}

#[test]
fn a_check_this_version_does_not_run_is_named() {
    let worker = Worker::new();
    let mut path = made_for_pla(&worker);
    let envelope = check(
        &mut path,
        &json!({ "part": "plate", "checks": ["overhang", "min_wall"] }),
    );
    assert_eq!(
        error_of(&envelope),
        (ErrorCode::InvalidInput, Some("checks[1]".into()))
    );
    assert!(worker.asked().is_empty());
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
    assert_eq!(waiting.waiting, [Check::Overhang]);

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
    assert_eq!(waiting.waiting, [Check::Overhang]);
    assert!(worker.asked().is_empty());

    let run = path.part_checks("plate", &Check::ALL, true).unwrap();
    assert!(run.waiting.is_empty());
    assert_eq!(run.checks.results.len(), 1);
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

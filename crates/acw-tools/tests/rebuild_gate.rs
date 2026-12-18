//! The rebuild gate: a change that breaks a part never reaches the model,
//! and the error names the feature where the rebuild stopped (F-104,
//! AD-17, F-214).

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, ProjectState, Transactions};
use acw_tools::{
    Actor, CommandPath, Context, CoreExecutor, Envelope, ErrorCode, Geometry, MemoryLog, NoWorker,
    Phase, Registry, Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-18T10:00:00Z";

/// A stand-in for the worker. Its kernel fails an extrude longer than
/// 10 mm, as a fillet too large for its edge would fail. When asked for, a
/// crash or a kernel that did not load comes first. It counts the rebuilds
/// it is asked for.
#[derive(Clone, Default)]
struct Kernel {
    rebuilds: Arc<Mutex<Vec<f64>>>,
    crashes: Arc<Mutex<u32>>,
    unloaded: Arc<Mutex<u32>>,
}

impl Kernel {
    fn rebuilt(&self) -> Vec<f64> {
        self.rebuilds.lock().unwrap().clone()
    }
}

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let extrude = &request["features"][1];
        let distance = extrude["distance_mm"].as_f64().unwrap();
        self.rebuilds.lock().unwrap().push(distance);
        let mut crashes = self.crashes.lock().unwrap();
        if *crashes > 0 {
            *crashes -= 1;
            return Err(ToolError::new(ErrorCode::WorkerCrashed, "the worker died"));
        }
        let mut unloaded = self.unloaded.lock().unwrap();
        if *unloaded > 0 {
            *unloaded -= 1;
            return Err(ToolError::new(
                ErrorCode::KernelFailed,
                "the kernel did not load",
            ));
        }
        if distance > 10.0 {
            return Err(
                ToolError::new(ErrorCode::KernelFailed, "the extrude failed")
                    .at_feature(extrude["id"].as_str().unwrap()),
            );
        }
        Ok(json!({ "part": request["part"], "bodies": {}, "references": [report(distance)] }))
    }
}

/// What the fake kernel's one reference resolves to. A plate up to 7 mm
/// keeps one flat top facing up; above that the top splits in two, turns
/// by 1 degree, or becomes a cylinder, as an upstream edit might make it.
fn report(distance: f64) -> Value {
    let one_degree = 1f64.to_radians();
    let (faces, kind, facing) = match distance {
        d if d <= 7.0 => (1, "plane", Some(json!([0.0, 0.0, 1.0]))),
        d if d <= 8.0 => (2, "plane", Some(json!([0.0, 0.0, 1.0]))),
        d if d <= 9.0 => (
            1,
            "plane",
            Some(json!([0.0, one_degree.sin(), one_degree.cos()])),
        ),
        _ => (1, "cylinder", None),
    };
    let mut entry =
        json!({ "feature": "lid", "reference": "body.end", "faces": faces, "kind": kind });
    if let Some(facing) = facing {
        entry["facing"] = facing;
    }
    entry
}

fn plate(distance: &str) -> Value {
    json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"], "aliases": {},
        "features": [
            { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "20 mm" } }] },
            { "type": "extrude", "id": "body", "intent": "i-1", "profile": "outline",
              "distance": distance, "operation": "new" },
        ]
    })
}

/// A project with one part whose thickness is `t`, at revision 1.
fn project(t: &str, geometry: Box<dyn Geometry + Send>) -> CommandPath {
    let mut state = ProjectState::new();
    state
        .apply(
            &ChangeSet::default()
                .set_parameter("t", t)
                .set_parameter("spare", "1 mm")
                .set_part("plate", plate("t")),
        )
        .unwrap();
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        geometry,
        Transactions::new(state, 1),
    )
}

fn set(name: &str, value: &str) -> Value {
    json!({ "name": name, "value": value })
}

fn hand(path: &mut CommandPath, input: &Value) -> Envelope {
    let based_on = path.transactions().revision();
    path.hand(
        Request {
            tool: "set_parameter",
            input,
            confirmation: None,
            at: AT,
        },
        "edit",
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    )
}

fn error(envelope: &Envelope) -> &ToolError {
    envelope.error.as_ref().expect("the call failed")
}

fn t(path: &CommandPath) -> Option<String> {
    path.transactions()
        .state()
        .params()
        .source("t")
        .map(str::to_string)
}

#[test]
fn an_edit_that_breaks_a_part_is_refused_at_its_feature() {
    let kernel = Kernel::default();
    let mut path = project("4 mm", Box::new(kernel.clone()));
    let refused = hand(&mut path, &set("t", "12 mm"));
    assert!(!refused.ok);
    let err = error(&refused);
    assert_eq!(err.code, ErrorCode::KernelFailed);
    assert_eq!(err.part.as_deref(), Some("plate"));
    assert_eq!(err.feature.as_deref(), Some("body"));
    assert_eq!(err.tool.as_deref(), Some("set_parameter@1"));
    // Nothing changed: the last good state is the one shown.
    assert_eq!(path.transactions().revision(), 1);
    assert_eq!(t(&path).as_deref(), Some("4 mm"));
    // It rebuilt the part as the edit would make it, then as it was, to
    // see that the edit broke it.
    assert_eq!(kernel.rebuilt(), [12.0, 4.0]);
}

#[test]
fn an_edit_that_keeps_every_part_whole_is_committed() {
    let kernel = Kernel::default();
    let mut path = project("4 mm", Box::new(kernel.clone()));
    assert!(hand(&mut path, &set("t", "6 mm")).ok);
    assert_eq!(path.transactions().revision(), 2);
    assert_eq!(t(&path).as_deref(), Some("6 mm"));
    // The edit rebuilt the new request, then the last good one, to compare
    // their references (F-106). A parameter no part uses rebuilds nothing.
    assert!(hand(&mut path, &set("spare", "2 mm")).ok);
    assert_eq!(kernel.rebuilt(), [6.0, 4.0]);
    // A rebuild repeats itself (NF-09), so a result is kept: going back
    // and forth rebuilds each request once.
    assert!(hand(&mut path, &set("t", "4 mm")).ok);
    assert!(hand(&mut path, &set("t", "6 mm")).ok);
    assert!(hand(&mut path, &set("t", "4 mm")).ok);
    assert_eq!(kernel.rebuilt(), [6.0, 4.0]);
    assert_eq!(path.transactions().revision(), 6);
}

#[test]
fn a_part_that_already_failed_does_not_block_an_edit() {
    let kernel = Kernel::default();
    let mut path = project("20 mm", Box::new(kernel.clone()));
    // Still broken: allowed, so the user can fix it step by step.
    assert!(hand(&mut path, &set("t", "15 mm")).ok);
    // Whole again.
    assert!(hand(&mut path, &set("t", "5 mm")).ok);
    // Whole parts are guarded again from here.
    assert!(!hand(&mut path, &set("t", "11 mm")).ok);
    assert_eq!(t(&path).as_deref(), Some("5 mm"));
}

#[test]
fn a_request_the_core_cannot_make_is_refused_without_a_rebuild() {
    let kernel = Kernel::default();
    let mut path = project("4 mm", Box::new(kernel.clone()));
    let refused = hand(&mut path, &set("t", "-1 mm"));
    let err = error(&refused);
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.part.as_deref(), Some("plate"));
    assert_eq!(err.feature.as_deref(), Some("body"));
    assert_eq!(err.field.as_deref(), Some("distance"));
    assert!(err.message.contains("above zero"), "{}", err.message);
    // Only the state before the edit was rebuilt, to see that it worked.
    assert_eq!(kernel.rebuilt(), [4.0]);
}

#[test]
fn a_crash_is_not_kept_as_the_part_s_verdict() {
    let kernel = Kernel::default();
    *kernel.crashes.lock().unwrap() = 1;
    let mut path = project("4 mm", Box::new(kernel.clone()));
    // The worker crashes on the new request; the old one rebuilds.
    let refused = hand(&mut path, &set("t", "6 mm"));
    assert_eq!(error(&refused).code, ErrorCode::WorkerCrashed);
    assert_eq!(error(&refused).part.as_deref(), Some("plate"));
    // The same edit again asks the worker again, and goes through.
    assert!(hand(&mut path, &set("t", "6 mm")).ok);
    assert_eq!(kernel.rebuilt(), [6.0, 4.0, 6.0]);
}

#[test]
fn a_failure_at_no_feature_is_the_worker_s_and_never_lets_a_change_through() {
    let kernel = Kernel::default();
    *kernel.unloaded.lock().unwrap() = 2;
    let mut path = project("4 mm", Box::new(kernel.clone()));
    // Both rebuilds fail before any feature. That says nothing about the
    // part, so the change is refused, and the failure is not kept.
    let refused = hand(&mut path, &set("t", "12 mm"));
    assert_eq!(error(&refused).code, ErrorCode::KernelFailed);
    assert_eq!(error(&refused).feature, None);
    assert_eq!(error(&refused).part.as_deref(), Some("plate"));
    // Once the kernel loads, both are asked again: the edit breaks the part.
    let refused = hand(&mut path, &set("t", "12 mm"));
    assert_eq!(error(&refused).feature.as_deref(), Some("body"));
    assert!(hand(&mut path, &set("t", "6 mm")).ok);
    assert_eq!(kernel.rebuilt(), [12.0, 4.0, 12.0, 4.0, 6.0]);
    assert_eq!(t(&path).as_deref(), Some("6 mm"));
}

#[test]
fn a_call_of_a_turn_that_breaks_a_part_is_not_staged() {
    let kernel = Kernel::default();
    let mut path = project("4 mm", Box::new(kernel));
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Act);
    path.begin(&agent, 1, AT, &mut log).unwrap();
    let call = |path: &mut CommandPath, input: &Value, log: &mut MemoryLog| {
        path.call(
            &agent,
            Request {
                tool: "set_parameter",
                input,
                confirmation: None,
                at: AT,
            },
            log,
        )
    };
    assert!(call(&mut path, &set("t", "8 mm"), &mut log).ok);
    // Checked against the turn's own state: 8 mm worked.
    let refused = call(&mut path, &set("t", "14 mm"), &mut log);
    assert_eq!(error(&refused).code, ErrorCode::KernelFailed);
    assert_eq!(error(&refused).feature.as_deref(), Some("body"));
    let staged = path.transactions().view().params().source("t");
    assert_eq!(staged, Some("8 mm"));
    // The turn goes on, and accept commits what was staged.
    let revision = path
        .accept(
            &Context::user(),
            "Thicker",
            AT,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut log,
            },
        )
        .unwrap();
    assert_eq!(revision, Some(2));
    assert_eq!(t(&path).as_deref(), Some("8 mm"));
}

#[test]
fn without_a_worker_only_parts_are_out_of_reach() {
    let mut path = project("4 mm", Box::new(NoWorker));
    assert!(hand(&mut path, &set("spare", "3 mm")).ok);
    let refused = hand(&mut path, &set("t", "5 mm"));
    assert_eq!(error(&refused).code, ErrorCode::WorkerCrashed);
    assert!(error(&refused).message.contains("no geometry worker"));
}

#[test]
fn undo_goes_back_without_a_rebuild() {
    let kernel = Kernel::default();
    let mut path = project("4 mm", Box::new(kernel.clone()));
    assert!(hand(&mut path, &set("t", "6 mm")).ok);
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    // The edit rebuilt both states, to compare their references.
    assert_eq!(kernel.rebuilt(), [6.0, 4.0]);
    path.undo(Actor::User, 2, AT, &mut sinks).unwrap();
    path.redo(Actor::User, 3, AT, &mut sinks).unwrap();
    assert_eq!(t(&path).as_deref(), Some("6 mm"));
    assert_eq!(kernel.rebuilt(), [6.0, 4.0]);
}

fn moved(envelope: &Envelope) -> Vec<(String, String, String, String)> {
    envelope
        .warnings
        .iter()
        .map(|w| {
            assert_eq!(w.code, "REF_MOVED");
            (
                w.part.clone().unwrap(),
                w.feature.clone().unwrap(),
                w.reference.clone().unwrap(),
                w.message.clone().unwrap(),
            )
        })
        .collect()
}

fn one_warning(envelope: &Envelope) -> String {
    let mut warnings = moved(envelope);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    let (part, feature, reference, message) = warnings.remove(0);
    assert_eq!(
        (part.as_str(), feature.as_str(), reference.as_str()),
        ("plate", "lid", "body.end")
    );
    message
}

#[test]
fn a_face_that_only_moves_is_no_warning() {
    let mut path = project("4 mm", Box::new(Kernel::default()));
    let edited = hand(&mut path, &set("t", "6 mm"));
    assert!(edited.ok);
    assert!(edited.warnings.is_empty(), "{:?}", edited.warnings);
}

#[test]
fn a_reference_that_splits_is_reported_and_the_change_goes_through() {
    let mut path = project("4 mm", Box::new(Kernel::default()));
    let edited = hand(&mut path, &set("t", "7.5 mm"));
    assert!(edited.ok);
    assert_eq!(
        one_warning(&edited),
        "it resolved to 1 face before this change and to 2 faces now"
    );
    assert_eq!(t(&path).as_deref(), Some("7.5 mm"));
    // Compared with the last good state, which already has two pieces.
    let edited = hand(&mut path, &set("t", "7.8 mm"));
    assert!(edited.ok);
    assert!(edited.warnings.is_empty(), "{:?}", edited.warnings);
}

#[test]
fn a_reference_that_turns_or_changes_kind_is_reported() {
    let mut path = project("4 mm", Box::new(Kernel::default()));
    let turned = hand(&mut path, &set("t", "9 mm"));
    assert_eq!(
        one_warning(&turned),
        "it faced (0, 0, 1) and faces (0, 0.0175, 0.9998) now, turned by 1 deg"
    );
    let curved = hand(&mut path, &set("t", "9.5 mm"));
    assert_eq!(
        one_warning(&curved),
        "its kind changed from plane to cylinder"
    );
    let flat = hand(&mut path, &set("t", "7.5 mm"));
    assert_eq!(
        one_warning(&flat),
        "it resolved to 1 face before this change and to 2 faces now; \
         its kind changed from cylinder to plane"
    );
}

#[test]
fn a_call_of_a_turn_carries_the_warning_too() {
    let mut path = project("4 mm", Box::new(Kernel::default()));
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Act);
    path.begin(&agent, 1, AT, &mut log).unwrap();
    let staged = path.call(
        &agent,
        Request {
            tool: "set_parameter",
            input: &set("t", "7.5 mm"),
            confirmation: None,
            at: AT,
        },
        &mut log,
    );
    assert!(staged.ok);
    assert_eq!(
        one_warning(&staged),
        "it resolved to 1 face before this change and to 2 faces now"
    );
}

#[test]
fn a_part_that_failed_before_has_nothing_to_compare() {
    let mut path = project("12 mm", Box::new(Kernel::default()));
    let mended = hand(&mut path, &set("t", "7.5 mm"));
    assert!(mended.ok);
    assert!(mended.warnings.is_empty(), "{:?}", mended.warnings);
}

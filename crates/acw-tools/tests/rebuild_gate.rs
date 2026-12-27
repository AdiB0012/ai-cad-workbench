//! The rebuild gate: a change that breaks a part never reaches the model,
//! and the error names the feature where the rebuild stopped (F-104,
//! AD-17, F-214).

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_tools::geometry::GoOn;
use acw_tools::{
    Actor, CommandPath, Context, CoreExecutor, Envelope, ErrorCode, Event, Geometry, MemoryLog,
    NoWorker, Phase, Registry, ReplayPolicy, Request, Shown, Sinks, ToolError, Unchecked,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-18T10:00:00Z";

/// A stand-in for the worker. Its kernel fails an extrude longer than
/// 10 mm, as a fillet too large for its edge would fail. When asked for, it
/// crashes once on a given distance, or a kernel that did not load comes
/// first. It counts the rebuilds it is asked for.
#[derive(Clone, Default)]
struct Kernel {
    rebuilds: Arc<Mutex<Vec<f64>>>,
    crash_at: Arc<Mutex<Vec<f64>>>,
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
        // The search for fixes tries the part without its extrude (F-214).
        let Some(distance) = extrude["distance_mm"].as_f64() else {
            return Ok(json!({ "part": request["part"], "bodies": {}, "references": [] }));
        };
        self.rebuilds.lock().unwrap().push(distance);
        let mut crash_at = self.crash_at.lock().unwrap();
        if let Some(at) = crash_at.iter().position(|d| *d == distance) {
            crash_at.remove(at);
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

    /// Measures the plate's thickness as the distance between any two
    /// faces, after rebuilding it as `rebuild_part` would.
    fn query(&mut self, request: &Value) -> Result<Value, ToolError> {
        let mut part = request.clone();
        let measure = part.as_object_mut().unwrap().remove("measure").unwrap();
        self.rebuild_part(&part)?;
        let refs = measure["refs"].as_array().cloned().unwrap_or_default();
        if refs.iter().any(|r| r["face"] == "plate.far") {
            // The worker's own measuring failed: no feature is to blame.
            return Err(ToolError::new(
                ErrorCode::KernelFailed,
                "the distance between plate.far and plate.end could not be found",
            ));
        }
        if refs.iter().any(|r| r["face"] == "plate.nowhere") {
            return Err(ToolError::new(
                ErrorCode::RefNotFound,
                "no feature made a face with this name",
            )
            .at_reference("plate.nowhere"));
        }
        let distance = part["features"][1]["distance_mm"].clone();
        Ok(json!({ "distance_mm": distance }))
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

/// `change` with a record for each intent id in `ids`: every feature keeps
/// the record of why it exists (F-207; Appendix B, section 6, rule 6).
fn with_records(mut change: ChangeSet, ids: &[&str]) -> ChangeSet {
    for id in ids {
        change = change.add_intent(
            id,
            Intent {
                part: Some("plate".into()),
                feature: None,
                text: format!("Why {id}"),
                author: Author::User,
                at: "2026-12-19T00:00:00Z".into(),
            },
        );
    }
    change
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
    parts(t, 1, geometry)
}

/// A project with `count` parts whose thickness is `t`, at revision 1. The
/// first is `plate`, the others `plate_<n>`.
fn parts(t: &str, count: usize, geometry: Box<dyn Geometry + Send>) -> CommandPath {
    let mut change = with_records(
        ChangeSet::default()
            .set_parameter("t", t)
            .set_parameter("spare", "1 mm")
            .set_part("plate", plate("t")),
        &["i-1"],
    );
    for n in 1..count {
        let id = format!("plate_{n}");
        let mut graph = plate("t");
        graph["part"] = json!(id);
        change = change.set_part(&id, graph);
    }
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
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
    // It rebuilt the part as it was, then as the edit would make it, to
    // see that the edit broke it.
    assert_eq!(kernel.rebuilt(), [4.0, 12.0]);
}

#[test]
fn an_edit_that_keeps_every_part_whole_is_committed() {
    let kernel = Kernel::default();
    let mut path = project("4 mm", Box::new(kernel.clone()));
    assert!(hand(&mut path, &set("t", "6 mm")).ok);
    assert_eq!(path.transactions().revision(), 2);
    assert_eq!(t(&path).as_deref(), Some("6 mm"));
    // The edit rebuilt the last good request, then the new one, to compare
    // their references (F-106). A parameter no part uses rebuilds nothing.
    assert!(hand(&mut path, &set("spare", "2 mm")).ok);
    assert_eq!(kernel.rebuilt(), [4.0, 6.0]);
    // A rebuild repeats itself (NF-09), so a result is kept: going back
    // and forth rebuilds each request once.
    assert!(hand(&mut path, &set("t", "4 mm")).ok);
    assert!(hand(&mut path, &set("t", "6 mm")).ok);
    assert!(hand(&mut path, &set("t", "4 mm")).ok);
    assert_eq!(kernel.rebuilt(), [4.0, 6.0]);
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
    kernel.crash_at.lock().unwrap().push(6.0);
    let mut path = project("4 mm", Box::new(kernel.clone()));
    // The old request rebuilds; the worker crashes on the new one.
    let refused = hand(&mut path, &set("t", "6 mm"));
    assert_eq!(error(&refused).code, ErrorCode::WorkerCrashed);
    assert_eq!(error(&refused).part.as_deref(), Some("plate"));
    // The same edit again asks the worker again, and goes through.
    assert!(hand(&mut path, &set("t", "6 mm")).ok);
    assert_eq!(kernel.rebuilt(), [4.0, 6.0, 6.0]);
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
    assert_eq!(kernel.rebuilt(), [4.0, 12.0, 4.0, 12.0, 6.0]);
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
    assert_eq!(kernel.rebuilt(), [4.0, 6.0]);
    path.undo(Actor::User, 2, AT, &mut sinks).unwrap();
    path.redo(Actor::User, 3, AT, &mut sinks).unwrap();
    assert_eq!(t(&path).as_deref(), Some("6 mm"));
    assert_eq!(kernel.rebuilt(), [4.0, 6.0]);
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

#[test]
fn a_crash_while_rebuilding_the_part_as_it_was_is_said() {
    let kernel = Kernel::default();
    kernel.crash_at.lock().unwrap().push(4.0);
    let mut path = project("4 mm", Box::new(kernel.clone()));
    // The new state rebuilds, so the change goes through; the old one
    // could not be rebuilt, so nothing was compared, and the change says so.
    let edited = hand(&mut path, &set("t", "7.5 mm"));
    assert!(edited.ok);
    assert_eq!(edited.warnings.len(), 1, "{:?}", edited.warnings);
    let w = &edited.warnings[0];
    assert_eq!(
        (w.code.as_str(), w.part.as_deref()),
        ("REF_CHECK_SKIPPED", Some("plate"))
    );
    assert!(
        w.message.as_deref().unwrap().ends_with("the worker died"),
        "{w:?}"
    );
    // The next edit compares with the kept result again.
    let edited = hand(&mut path, &set("t", "9 mm"));
    assert_eq!(
        one_warning(&edited),
        "it resolved to 2 faces before this change and to 1 face now; \
         it faced (0, 0, 1) and faces (0, 0.0175, 0.9998) now, turned by 1 deg"
    );
    assert_eq!(kernel.rebuilt(), [4.0, 7.5, 9.0]);
}

#[test]
fn an_edit_of_every_part_finds_each_part_s_last_result_kept() {
    // More parts than the gate keeps results by default: each part needs
    // two, the state it compares with and the new one.
    let count = acw_tools::geometry::KEPT;
    let kernel = Kernel::default();
    let mut path = parts("4 mm", count, Box::new(kernel.clone()));
    assert!(hand(&mut path, &set("t", "6 mm")).ok);
    assert_eq!(kernel.rebuilt().len(), 2 * count);
    // Each part's last result is kept, so only the new state is rebuilt...
    assert!(hand(&mut path, &set("t", "5 mm")).ok);
    assert_eq!(kernel.rebuilt().len(), 3 * count);
    // ...and going back rebuilds nothing.
    assert!(hand(&mut path, &set("t", "6 mm")).ok);
    assert_eq!(kernel.rebuilt().len(), 3 * count);
}

/// The log of a project where `t` goes from 4 mm to 7.5 mm, which splits
/// the fake kernel's reference.
fn split_log() -> Vec<Event> {
    let mut path = project("4 mm", Box::new(Kernel::default()));
    let mut log = MemoryLog::default();
    let edited = path.hand(
        Request {
            tool: "set_parameter",
            input: &set("t", "7.5 mm"),
            confirmation: None,
            at: AT,
        },
        "edit",
        1,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut log,
        },
    );
    assert_eq!(moved(&edited).len(), 1);
    log.events
}

#[test]
fn a_replay_repeats_the_warnings_of_the_same_worker() {
    // A replay compares each call's result, rebuild errors and REF_MOVED
    // warnings included (F-213). The same worker build repeats them...
    let events = split_log();
    let mut again = project("4 mm", Box::new(Kernel::default()));
    let replayed = again.replay(
        &events,
        ReplayPolicy::default(),
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    );
    assert_eq!(replayed, Ok(()));
    assert_eq!(t(&again).as_deref(), Some("7.5 mm"));
    // ...and geometry that resolves the reference otherwise says where the
    // replay parts from the log.
    let mut elsewhere = project("4 mm", Box::new(Unchecked));
    let diverged = elsewhere
        .replay(
            &events,
            ReplayPolicy::default(),
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        )
        .unwrap_err();
    assert_eq!(diverged.index, 0);
    assert_eq!(diverged.message, "the call's warnings differ from the log");
}

fn preview(path: &mut CommandPath, input: &Value, based_on: u64) -> Envelope {
    path.preview(
        Request {
            tool: "set_parameter",
            input,
            confirmation: None,
            at: AT,
        },
        based_on,
    )
}

#[test]
fn a_preview_shows_what_an_edit_would_do_and_commits_nothing() {
    let kernel = Kernel::default();
    let mut path = project("4 mm", Box::new(kernel.clone()));
    // A slider drag: each value is rebuilt and answered, nothing commits
    // (architecture, "Live edits").
    for value in ["5 mm", "6 mm"] {
        let shown = preview(&mut path, &set("t", value), 1);
        assert!(shown.ok, "{:?}", shown.error);
    }
    assert_eq!(path.transactions().revision(), 1);
    assert_eq!(t(&path).as_deref(), Some("4 mm"));
    assert_eq!(path.transactions().undo_labels().count(), 0);
    // A value that breaks the part says so at its feature, as the commit
    // would.
    let broken = preview(&mut path, &set("t", "12 mm"), 1);
    let err = error(&broken);
    assert_eq!(err.code, ErrorCode::KernelFailed);
    assert_eq!(
        (err.part.as_deref(), err.feature.as_deref()),
        (Some("plate"), Some("body"))
    );
    assert_eq!(kernel.rebuilt(), [4.0, 5.0, 6.0, 12.0]);
    // On release the last value commits, from the rebuild the preview
    // kept.
    let committed = hand(&mut path, &set("t", "6 mm"));
    assert!(committed.ok, "{:?}", committed.error);
    assert_eq!(path.transactions().revision(), 2);
    assert_eq!(kernel.rebuilt(), [4.0, 5.0, 6.0, 12.0]);
}

#[test]
fn a_preview_is_refused_when_its_commit_would_be() {
    let mut path = project("4 mm", Box::new(Kernel::default()));
    assert!(hand(&mut path, &set("t", "5 mm")).ok);
    // Based on a revision the model has left.
    let stale = preview(&mut path, &set("t", "6 mm"), 1);
    assert_eq!(error(&stale).code, ErrorCode::Denied);
    assert_eq!(error(&stale).tool.as_deref(), Some("set_parameter@1"));
    // While an AI turn is open, hand edits wait, and so do their previews.
    let agent = Context::agent(Phase::Act);
    path.begin(&agent, 2, AT, &mut MemoryLog::default())
        .unwrap();
    let busy = preview(&mut path, &set("t", "6 mm"), 2);
    assert_eq!(error(&busy).code, ErrorCode::Denied);
    assert_eq!(t(&path).as_deref(), Some("5 mm"));
}

#[test]
fn the_view_reads_kept_rebuilds_and_builds_only_the_part_it_names() {
    let kernel = Kernel::default();
    let mut path = parts("4 mm", 2, Box::new(kernel.clone()));
    // Nothing was rebuilt yet: the view has requests and no results.
    let shown = path.shown(&[]);
    assert_eq!(
        shown.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
        ["plate", "plate_1"]
    );
    assert!(
        shown
            .iter()
            .all(|(_, s)| matches!(s, Shown::Request { outcome: None, .. }))
    );
    assert!(kernel.rebuilt().is_empty());
    // Asked to, it rebuilds one part, and keeps the result.
    let shown = path.shown(&["plate"]);
    assert!(matches!(
        &shown[0].1,
        Shown::Request {
            outcome: Some(Ok(_)),
            ..
        }
    ));
    assert!(matches!(&shown[1].1, Shown::Request { outcome: None, .. }));
    assert_eq!(kernel.rebuilt(), [4.0]);
    assert!(matches!(
        &path.shown(&[])[0].1,
        Shown::Request {
            outcome: Some(Ok(_)),
            ..
        }
    ));
    assert_eq!(kernel.rebuilt(), [4.0]);
    // An edit's gate rebuilds are what the view reads next: no rebuild more.
    assert!(hand(&mut path, &set("t", "5 mm")).ok);
    let rebuilds = kernel.rebuilt().len();
    assert!(path.shown(&[]).iter().all(|(_, s)| matches!(
        s,
        Shown::Request {
            outcome: Some(Ok(_)),
            ..
        }
    )));
    assert_eq!(kernel.rebuilt().len(), rebuilds);
}

/// A geometry that rebuilds the parts it gets together in another order, as
/// several workers may, and each of them whatever the others come to.
struct SideBySide(Kernel);

impl Geometry for SideBySide {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.0.rebuild_part(request)
    }

    fn rebuild_parts(
        &mut self,
        requests: &[&Value],
        go_on: GoOn<'_>,
    ) -> Vec<Option<Result<Value, ToolError>>> {
        let mut answers: Vec<_> = requests.iter().map(|_| None).collect();
        for (at, request) in requests.iter().enumerate().rev() {
            let answer = self.0.rebuild_part(request);
            go_on(at, answer.as_ref().err());
            answers[at] = Some(answer);
        }
        answers
    }
}

/// AD-12, NF-09: the answer to a change does not say how many workers
/// rebuilt its parts, or which was done first.
#[test]
fn a_change_comes_to_the_same_when_its_parts_are_rebuilt_side_by_side() {
    let one = |t: &str, to: &str, crash_at: &[f64], side_by_side: bool| {
        let kernel = Kernel::default();
        let geometry: Box<dyn Geometry + Send> = match side_by_side {
            true => Box::new(SideBySide(kernel.clone())),
            false => Box::new(kernel.clone()),
        };
        let mut path = parts(t, 5, geometry);
        *kernel.crash_at.lock().unwrap() = crash_at.to_vec();
        let answer = hand(&mut path, &set("t", to));
        // Every rebuild counts once, whatever it came to.
        let rebuilds = kernel.rebuilt();
        assert!(rebuilds.len() <= 10, "{rebuilds:?}");
        (answer, path.transactions().revision())
    };
    for (t, to, crash_at, ok) in [
        ("4 mm", "5 mm", &[][..], true),
        ("4 mm", "12 mm", &[], false),
        // The parts failed before the change too.
        ("12 mm", "11 mm", &[], true),
        ("12 mm", "5 mm", &[], true),
    ] {
        let alone = one(t, to, crash_at, false);
        assert_eq!(alone.0.ok, ok, "{t} to {to}: {:?}", alone.0.error);
        assert_eq!(alone, one(t, to, crash_at, true), "{t} to {to}");
    }
    // The first part in the model's order is the one that is named, though
    // another one was done first.
    let (refused, _) = one("4 mm", "12 mm", &[], true);
    assert_eq!(error(&refused).part.as_deref(), Some("plate"));
    // The one crash is the last part's here, and it refuses the change.
    let (refused, _) = one("4 mm", "5 mm", &[5.0], true);
    assert_eq!(error(&refused).code, ErrorCode::WorkerCrashed);
    assert_eq!(error(&refused).part.as_deref(), Some("plate_4"));
}

/// F-104: a change that is refused rebuilds no part after the one that
/// refuses it, and a change that the core refuses for a part rebuilds none
/// behind that part.
#[test]
fn a_refused_change_stops_at_its_first_part() {
    let kernel = Kernel::default();
    let mut path = parts("4 mm", 3, Box::new(kernel.clone()));
    let before = [4.0; 3];
    assert!(!hand(&mut path, &set("t", "12 mm")).ok);
    assert_eq!(kernel.rebuilt(), [&before[..], &[12.0]].concat());
    // The failure is kept, so asking again rebuilds nothing.
    assert!(!hand(&mut path, &set("t", "12 mm")).ok);
    assert_eq!(kernel.rebuilt().len(), 4);
}

/// A part takes a third of a second here, so two are begun within half a
/// second. The commands behind the view wait for no more (NF-05).
#[test]
fn a_look_at_the_model_begins_with_no_other_part_after_half_a_second() {
    struct Slow(Kernel);
    impl Geometry for Slow {
        fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
            std::thread::sleep(std::time::Duration::from_millis(330));
            self.0.rebuild_part(request)
        }
    }
    let kernel = Kernel::default();
    let mut path = parts("4 mm", 3, Box::new(Slow(kernel.clone())));
    let all = ["plate", "plate_1", "plate_2"];
    let built = |path: &mut CommandPath| -> Vec<bool> {
        let made =
            |shown: &Shown| matches!(shown, Shown::Request { outcome, .. } if outcome.is_some());
        path.shown(&all).iter().map(|(_, s)| made(s)).collect()
    };
    assert_eq!(built(&mut path), [true, true, false]);
    assert_eq!(built(&mut path), [true, true, true]);
    assert_eq!(kernel.rebuilt().len(), 3);
}

/// A project that opens with more parts than the gate keeps results for at
/// least: each part stays built. Without room for them all, the checks of
/// one part would let go of another's rebuild for ever (ACW-191).
#[test]
fn a_large_project_keeps_the_rebuild_of_every_part_it_opens_with() {
    let kernel = Kernel::default();
    let count = acw_tools::geometry::KEPT + 6;
    let mut path = parts("4 mm", count, Box::new(kernel.clone()));
    let ids: Vec<String> = path.shown(&[]).into_iter().map(|(id, _)| id).collect();
    for id in &ids {
        path.shown(&[id]);
    }
    assert_eq!(kernel.rebuilt().len(), count);
    let kept = path.shown(&[]);
    let built = |shown: &Shown| {
        matches!(
            shown,
            Shown::Request {
                outcome: Some(Ok(_)),
                ..
            }
        )
    };
    assert_eq!(kept.iter().filter(|(_, shown)| built(shown)).count(), count);
}

#[test]
fn a_rebuild_the_view_lets_go_of_is_made_again() {
    let kernel = Kernel::default();
    let mut path = parts("4 mm", 1, Box::new(kernel.clone()));
    let Shown::Request { key, .. } = path.shown(&["plate"])[0].1.clone() else {
        panic!("the plate has a request");
    };
    assert_eq!(kernel.rebuilt(), [4.0]);
    path.forget_rebuild(&key);
    assert!(matches!(
        &path.shown(&[])[0].1,
        Shown::Request { outcome: None, .. }
    ));
    path.shown(&["plate"]);
    assert_eq!(kernel.rebuilt(), [4.0, 4.0]);
    // A key the gate does not hold changes nothing.
    path.forget_rebuild("no such key");
    assert!(matches!(
        &path.shown(&[])[0].1,
        Shown::Request {
            outcome: Some(Ok(_)),
            ..
        }
    ));
}

#[test]
fn the_view_shows_a_part_the_core_cannot_request_as_refused() {
    let path = project("4 mm", Box::new(Kernel::default()));
    // The parameter no longer reads as a length, so the part's request
    // cannot be made.
    let mut state = path.transactions().state().clone();
    state
        .apply(&ChangeSet::default().set_parameter("t", "nope"))
        .unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Kernel::default()),
        Transactions::new(state, 1),
    );
    match &path.shown(&["plate"])[0].1 {
        Shown::Refused(err) => assert_eq!(err.code, ErrorCode::InvalidInput, "{err}"),
        other => panic!("{other:?}"),
    }
}

fn read(path: &mut CommandPath, tool: &str, input: &Value) -> Envelope {
    path.read(
        Request {
            tool,
            input,
            confirmation: None,
            at: AT,
        },
        &mut MemoryLog::default(),
    )
}

#[test]
fn measure_runs_on_the_worker_with_the_committed_part() {
    let kernel = Kernel::default();
    let mut path = project("4 mm", Box::new(kernel.clone()));
    let faces = json!({ "part": "plate", "what": "distance",
        "refs": [{ "face": "plate.start" }, { "face": "plate.end" }] });
    let measured = read(&mut path, "measure", &faces);
    assert!(measured.ok, "{measured:?}");
    assert_eq!(measured.measure["distance_mm"], 4.0);
    assert_eq!(measured.affected, ["plate"]);
    assert!(measured.change.is_none());
    // It reads the committed model: an edit moves what it measures.
    assert!(hand(&mut path, &set("t", "6 mm")).ok);
    assert_eq!(
        read(&mut path, "measure", &faces).measure["distance_mm"],
        6.0
    );
    // It changed nothing.
    let revision = path.transactions().revision();
    read(&mut path, "measure", &faces);
    assert_eq!(path.transactions().revision(), revision);
}

#[test]
fn measure_says_why_it_cannot_measure() {
    let mut path = project("4 mm", Box::new(Kernel::default()));
    let missing = read(
        &mut path,
        "measure",
        &json!({ "part": "plate", "what": "area", "refs": [{ "face": "plate.nowhere" }] }),
    );
    let err = missing.error.unwrap();
    assert_eq!(
        (err.code, err.reference.as_deref()),
        (ErrorCode::RefNotFound, Some("plate.nowhere"))
    );
    assert_eq!(err.tool.as_deref(), Some("measure@1"));
    let absent = read(
        &mut path,
        "measure",
        &json!({ "part": "gear", "what": "area" }),
    );
    assert_eq!(absent.error.unwrap().code, ErrorCode::InvalidInput);
    // The tool's own checks run first: a distance needs two references.
    let one = read(
        &mut path,
        "measure",
        &json!({ "part": "plate", "what": "distance", "refs": [{ "face": "plate.end" }] }),
    );
    assert_eq!(one.error.unwrap().code, ErrorCode::InvalidInput);
    // Only reads go this way.
    let edit = read(&mut path, "set_parameter", &set("t", "5 mm"));
    assert_eq!(edit.error.unwrap().code, ErrorCode::Denied);
    // A session without a worker cannot measure.
    let mut none = project("4 mm", Box::new(NoWorker));
    let refused = read(
        &mut none,
        "measure",
        &json!({ "part": "plate", "what": "area" }),
    );
    assert_eq!(refused.error.unwrap().code, ErrorCode::WorkerCrashed);
}

#[test]
fn a_part_that_does_not_rebuild_cannot_be_measured() {
    // The fake kernel fails an extrude longer than 10 mm, at the feature.
    let mut path = project("12 mm", Box::new(Kernel::default()));
    let failed = read(
        &mut path,
        "measure",
        &json!({ "part": "plate", "what": "area" }),
    );
    // `measure@1` lists no kernel failure: the error keeps to its list.
    assert_eq!(Registry::new().conforms("measure", &failed), Ok(()));
    let err = failed.error.unwrap();
    assert_eq!(
        (err.code, err.part.as_deref()),
        (ErrorCode::InvalidInput, Some("plate"))
    );
    assert!(err.message.contains("does not rebuild"), "{}", err.message);
    assert!(err.feature.is_some());
}

#[test]
fn a_measurement_the_kernel_cannot_make_does_not_blame_the_part() {
    let kernel = Kernel::default();
    let mut path = project("4 mm", Box::new(kernel.clone()));
    let far = read(
        &mut path,
        "measure",
        &json!({ "part": "plate", "what": "distance",
        "refs": [{ "face": "plate.far" }, { "face": "plate.end" }] }),
    );
    assert_eq!(Registry::new().conforms("measure", &far), Ok(()));
    let err = far.error.unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert!(
        err.message.starts_with("the kernel could not measure it:"),
        "{}",
        err.message
    );
    assert_eq!(err.feature, None);
    // A kernel that did not load is no fault of the part either.
    *kernel.unloaded.lock().unwrap() = 1;
    let unloaded = read(
        &mut path,
        "measure",
        &json!({ "part": "plate", "what": "area" }),
    );
    let err = unloaded.error.unwrap();
    assert!(
        err.message.contains("the kernel did not load"),
        "{}",
        err.message
    );
    assert!(!err.message.contains("does not rebuild"), "{}", err.message);
}

#[test]
fn a_read_with_a_secret_is_logged_redacted_and_not_replayed() {
    let mut path = project("4 mm", Box::new(Kernel::default()));
    let input = json!({ "part": "plate", "what": "area", "api_key": "sk-secret" });
    let mut log = MemoryLog::default();
    path.read(
        Request {
            tool: "measure",
            input: &input,
            confirmation: None,
            at: AT,
        },
        &mut log,
    );
    // A read's input and answer are redacted as a call's are (NF-13).
    let redacted = acw_tools::log::redacted(&log.events[0]);
    let written = serde_json::to_string(&redacted).unwrap();
    assert!(!written.contains("sk-secret"), "{written}");
    let diverged = project("4 mm", Box::new(Kernel::default()))
        .replay(
            &[redacted],
            ReplayPolicy::default(),
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        )
        .unwrap_err();
    assert!(diverged.message.contains("secret"), "{}", diverged.message);
}

#[test]
fn a_measurement_is_logged_with_its_answer_and_replays() {
    let mut path = project("4 mm", Box::new(Kernel::default()));
    let input = json!({ "part": "plate", "what": "distance",
        "refs": [{ "face": "plate.start" }, { "face": "plate.end" }] });
    let mut log = MemoryLog::default();
    let request = Request {
        tool: "measure",
        input: &input,
        confirmation: None,
        at: AT,
    };
    assert!(path.read(request, &mut log).ok);
    // F-213: every tool call is stored with its inputs and outputs.
    let [Event::Read { tool, result, .. }] = log.events.as_slice() else {
        panic!("one read is logged: {:?}", log.events);
    };
    assert_eq!(tool, "measure@1");
    assert_eq!(result["measure"]["distance_mm"], 4.0);
    // A replay on the same model gives the same answer.
    let mut again = project("4 mm", Box::new(Kernel::default()));
    let mut replayed = MemoryLog::default();
    again
        .replay(
            &log.events,
            ReplayPolicy::default(),
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut replayed,
            },
        )
        .unwrap();
    assert_eq!(replayed.events, log.events);
    // On another model it diverges at the read.
    let mut other = project("6 mm", Box::new(Kernel::default()));
    let diverged = other
        .replay(
            &log.events,
            ReplayPolicy::default(),
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        )
        .unwrap_err();
    assert_eq!(diverged.index, 0);
}

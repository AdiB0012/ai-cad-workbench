//! ACW-134 (F-114, F-209, AD-17): going back to a kept version and the
//! variants of a project, on the command path.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_tools::{
    Actor, CommandPath, Context, CoreExecutor, Envelope, ErrorCode, Geometry, MemoryLog, Phase,
    Registry, Request, Sinks, ToolError, Versions,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-27T18:00:00Z";
const V1: &str = "2026-12-27T17-00-00Z";
const V2: &str = "2026-12-27T17-10-00Z";
const GONE: &str = "2026-12-27T09-00-00Z";

/// The kept versions of the test's project, in memory.
#[derive(Clone, Default)]
struct Kept(Arc<Mutex<BTreeMap<String, ChangeSet>>>);

impl Kept {
    fn keep(&self, id: &str, model: &ProjectState) {
        self.0.lock().unwrap().insert(id.into(), model.design());
    }
}

impl Versions for Kept {
    fn design(&self, id: &str) -> Result<ChangeSet, String> {
        let kept = self.0.lock().unwrap();
        kept.get(id).cloned().ok_or("the version is gone".into())
    }

    fn holding(&self, model: &ProjectState) -> Option<String> {
        let kept = self.0.lock().unwrap();
        let mut newest = kept.iter().rev();
        newest
            .find(|(_, design)| **design == model.design())
            .map(|(id, _)| id.clone())
    }
}

/// A worker for which a nose over 150 mm fails at its feature, and that
/// crashes while `crashed` is set.
#[derive(Clone, Default)]
struct Worker {
    crashed: Arc<Mutex<bool>>,
}

impl Geometry for Worker {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        if *self.crashed.lock().unwrap() {
            return Err(ToolError::new(ErrorCode::WorkerCrashed, "it crashed"));
        }
        let long = request["features"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|f| f["distance_mm"].as_f64().is_some_and(|mm| mm > 150.0));
        if long {
            return Err(ToolError::new(ErrorCode::KernelFailed, "it failed")
                .in_part("nose")
                .at_feature("body"));
        }
        Ok(json!({ "bodies": { "main": {
            "volume_mm3": 1000.0,
            "bbox_mm": { "min": [0.0, 0.0, 0.0], "max": [20.0, 20.0, 4.0] },
        } } }))
    }
}

/// A nose of `length`, and with it `parts` more.
fn project(length: &str, parts: &[&str]) -> ProjectState {
    let graph = |part: &str| {
        json!({
            "schema_version": 1, "part": part, "bodies": ["main"], "aliases": {},
            "features": [
                { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
                  "entities": [{ "id": "c",
                      "circle": { "centre": ["0 mm", "0 mm"], "d": "20 mm" } }] },
                { "type": "extrude", "id": "body", "intent": "i-1", "profile": "outline",
                  "distance": "nose_l", "operation": "new" },
            ]
        })
    };
    let why = Intent {
        part: Some("nose".into()),
        feature: None,
        text: "Why".into(),
        author: Author::User,
        at: AT.into(),
    };
    let mut change = ChangeSet::default()
        .set_parameter("nose_l", length)
        .add_intent("i-1", why);
    for part in ["nose"].iter().chain(parts) {
        change = change.set_part(part, graph(part));
    }
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    state
}

struct Bench {
    path: CommandPath,
    kept: Kept,
    worker: Worker,
    log: MemoryLog,
}

impl Bench {
    fn new(state: ProjectState) -> Self {
        let (kept, worker) = (Kept::default(), Worker::default());
        let path = CommandPath::new(
            Registry::new(),
            Box::new(CoreExecutor),
            Box::new(worker.clone()),
            Transactions::new(state, 1),
        )
        .with_versions(Box::new(kept.clone()));
        Self {
            path,
            kept,
            worker,
            log: MemoryLog::default(),
        }
    }

    fn state(&self) -> &ProjectState {
        self.path.transactions().state()
    }

    fn keep(&self, id: &str) {
        self.kept.keep(id, self.state());
    }

    fn call(&mut self, tool: &str, input: &Value) -> Envelope {
        let request = Request {
            tool,
            input,
            confirmation: None,
            at: AT,
        };
        let revision = self.path.transactions().revision();
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut self.log,
        };
        self.path.hand(request, tool, revision, &mut sinks)
    }

    fn done(&mut self, tool: &str, input: &Value) -> Envelope {
        let envelope = self.call(tool, input);
        assert!(envelope.ok, "{tool}: {:?}", envelope.error);
        envelope
    }

    fn refused(&mut self, tool: &str, input: &Value) -> ToolError {
        let before = self.path.transactions().revision();
        let error = self.call(tool, input).error.unwrap();
        assert_eq!(self.path.transactions().revision(), before);
        error
    }

    fn set(&mut self, length: &str) {
        self.done(
            "set_parameter",
            &json!({ "name": "nose_l", "value": length }),
        );
    }

    fn undo(&mut self) {
        let revision = self.path.transactions().revision();
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut self.log,
        };
        self.path
            .undo(Actor::User, revision, AT, &mut sinks)
            .unwrap();
    }

    fn length(&self) -> &str {
        self.state().params().source("nose_l").unwrap()
    }
}

#[test]
fn going_back_is_one_step_that_undo_takes_back() {
    let mut bench = Bench::new(project("80 mm", &["wing"]));
    bench.keep(V1);
    bench.set("90 mm");
    let later = bench.state().clone();
    let envelope = bench.done("open_version", &json!({ "version": V1 }));
    assert_eq!(bench.length(), "80 mm");
    assert_eq!(envelope.measure["version"], V1);
    assert_eq!(envelope.affected, ["nose", "wing"]);
    assert!(envelope.warnings.is_empty(), "{:?}", envelope.warnings);
    bench.undo();
    assert_eq!(bench.state(), &later);
    // The one that is open already changes nothing and makes no step.
    let labels = bench.path.transactions().undo_labels().count();
    bench.keep(V2);
    bench.done("open_version", &json!({ "version": V2 }));
    assert_eq!(bench.path.transactions().undo_labels().count(), labels);
}

#[test]
fn a_version_that_is_not_there_is_refused() {
    let mut bench = Bench::new(project("80 mm", &[]));
    let error = bench.refused("open_version", &json!({ "version": GONE }));
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(error.field.as_deref(), Some("version"));
    assert!(error.message.contains("the version is gone"));
    let error = bench.refused("open_version", &json!({ "version": "../../car" }));
    assert_eq!(error.field.as_deref(), Some("version"));
}

/// The whole way of a variant: started, changed, left and opened again, with
/// the original beside it.
#[test]
fn variants_are_changed_over_and_none_loses_anything() {
    let mut bench = Bench::new(project("80 mm", &[]));
    bench.keep(V1);
    let started = bench.done("start_variant", &json!({ "name": "Long nose" }));
    assert_eq!(
        Value::Object(started.measure),
        json!({ "variant": "long_nose", "from": V1, "kept": V1 })
    );
    // It starts as the project was, so no part changes.
    assert!(started.warnings.is_empty(), "{:?}", started.warnings);
    assert!(started.affected.is_empty() && started.rebuilt.is_empty());
    assert_eq!(bench.state().variants().open.as_deref(), Some("long_nose"));
    bench.set("120 mm");
    // What no version holds cannot be left.
    let error = bench.refused("open_variant", &json!({}));
    assert_eq!(error.code, ErrorCode::Denied);
    bench.keep(V2);
    let back = bench.done("open_variant", &json!({}));
    assert_eq!(
        Value::Object(back.measure),
        json!({ "version": V1, "kept": V2 })
    );
    assert_eq!((bench.length(), back.rebuilt.len()), ("80 mm", 1));
    let there = bench.done("open_variant", &json!({ "variant": "long_nose" }));
    assert_eq!(there.measure["version"], V2);
    assert_eq!(bench.length(), "120 mm");
    for input in [json!({ "variant": "long_nose" }), json!({ "variant": "x" })] {
        let error = bench.refused("open_variant", &input);
        assert_eq!(error.field.as_deref(), Some("variant"));
    }
    // One is kept: the original takes over what the variant holds.
    bench.done("open_variant", &json!({}));
    bench.done("open_version", &json!({ "version": V2 }));
    assert_eq!(bench.length(), "120 mm");
    assert_eq!(bench.state().variants().open, None);
    let gone = json!({ "variant": "long_nose", "remove": true });
    bench.done("change_variant", &gone);
    assert!(bench.state().variants().is_empty());
}

#[test]
fn a_variant_starts_from_any_version() {
    let mut bench = Bench::new(project("80 mm", &[]));
    bench.keep(V1);
    bench.set("90 mm");
    bench.keep(V2);
    let input = json!({ "name": "Kürzere Nase", "from": V1 });
    let started = bench.done("start_variant", &input);
    assert_eq!(started.measure["variant"], "kuerzere_nase");
    assert_eq!(started.measure["kept"], V2);
    assert_eq!(bench.length(), "80 mm");
    assert_eq!(bench.state().variants().held(None), Some(V2));
    let input = json!({ "name": "2nd", "from": GONE });
    let error = bench.refused("start_variant", &input);
    assert_eq!(error.field.as_deref(), Some("from"));
}

#[test]
fn a_variant_has_a_name_of_its_own() {
    let mut bench = Bench::new(project("80 mm", &[]));
    bench.keep(V1);
    bench.done("start_variant", &json!({ "name": "Short" }));
    for name in ["short", "Original", " "] {
        let error = bench.refused("start_variant", &json!({ "name": name }));
        assert_eq!(error.field.as_deref(), Some("name"), "{name}");
    }
    bench.done("start_variant", &json!({ "name": "2 mm" }));
    assert_eq!(
        bench.state().variants().open.as_deref(),
        Some("variant_2_mm")
    );
    let rename = |variant: &str, name: &str| json!({ "variant": variant, "name": name });
    let error = bench.refused("change_variant", &rename("short", "2 MM"));
    assert_eq!(error.field.as_deref(), Some("name"));
    let renamed = bench.done("change_variant", &rename("short", "Shorter"));
    assert_eq!(
        Value::Object(renamed.measure),
        json!({ "name": "Shorter", "was": "Short" })
    );
    // The name is free again, and the id still belongs to the first one.
    bench.done("start_variant", &json!({ "name": "Short" }));
    assert_eq!(bench.state().variants().open.as_deref(), Some("short_2"));
    for (input, field) in [
        (json!({ "variant": "short_2", "remove": true }), "variant"),
        (json!({ "variant": "wide", "remove": true }), "variant"),
        (json!({ "variant": "short" }), "name"),
        (
            json!({ "variant": "short", "name": "x", "remove": true }),
            "name",
        ),
    ] {
        let error = bench.refused("change_variant", &input);
        assert_eq!(error.field.as_deref(), Some(field), "{input}");
    }
}

/// A project can hold a part that does not rebuild, as after a new kernel.
/// Going back to it says so; a worker in trouble stops the change instead,
/// since nobody knows then what is broken (AD-17).
#[test]
fn a_broken_part_comes_back_as_it_was_kept() {
    let mut bench = Bench::new(project("200 mm", &["wing"]));
    bench.keep(V1);
    let input = json!({ "name": "nose_l", "value": "80 mm" });
    bench.done("set_parameter", &input);
    *bench.worker.crashed.lock().unwrap() = true;
    let mut fresh = Bench::new(bench.state().clone());
    fresh.kept = bench.kept.clone();
    fresh.path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(bench.worker.clone()),
        Transactions::new(bench.state().clone(), 1),
    )
    .with_versions(Box::new(bench.kept.clone()));
    let error = fresh.refused("open_version", &json!({ "version": V1 }));
    assert_eq!(error.code, ErrorCode::WorkerCrashed);
    assert_eq!(error.part.as_deref(), Some("nose"));
    *bench.worker.crashed.lock().unwrap() = false;
    let envelope = fresh.done("open_version", &json!({ "version": V1 }));
    let codes: Vec<_> = envelope
        .warnings
        .iter()
        .map(|w| (w.code.as_str(), w.part.as_deref(), w.feature.as_deref()))
        .collect();
    assert_eq!(
        codes,
        [
            ("KEPT_BROKEN", Some("nose"), Some("body")),
            ("KEPT_BROKEN", Some("wing"), Some("body")),
        ]
    );
    assert_eq!(fresh.length(), "200 mm");
}

/// Comparing: the version is staged beside the project, and closing it
/// leaves everything as it was.
#[test]
fn a_comparison_changes_nothing_until_it_is_accepted() {
    let mut bench = Bench::new(project("80 mm", &[]));
    bench.keep(V1);
    bench.set("90 mm");
    let user = Context::user();
    let input = json!({ "version": V1 });
    let request = Request {
        tool: "open_version",
        input: &input,
        confirmation: None,
        at: AT,
    };
    let before = bench.state().clone();
    let revision = bench.path.transactions().revision();
    let begin = |bench: &mut Bench| {
        bench
            .path
            .begin_comparison(revision, AT, &mut bench.log)
            .unwrap();
        assert!(bench.path.call(&user, request, &mut bench.log).ok);
    };
    begin(&mut bench);
    let staged = bench.path.transactions().view().params().source("nose_l");
    assert_eq!(staged, Some("80 mm"));
    assert_eq!(bench.length(), "90 mm");
    bench.path.reject(&user, AT, &mut bench.log).unwrap();
    assert_eq!(bench.state(), &before);
    begin(&mut bench);
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut bench.log,
    };
    bench.path.accept(&user, "Back", AT, &mut sinks).unwrap();
    assert_eq!(bench.length(), "80 mm");
    bench.undo();
    assert_eq!(bench.state(), &before);
}

/// Which design counts is the user's choice (F-114).
#[test]
fn no_model_sees_the_tools() {
    let registry = Registry::new();
    for phase in [Phase::Clarify, Phase::Plan, Phase::Act] {
        for spec in registry.offered(&Context::agent(phase)) {
            assert!(!spec.name.contains("variant") && spec.name != "open_version");
        }
    }
}

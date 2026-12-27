//! ACW-52 (F-702): `export@1` on the command path. The geometry writes the
//! file; the core names the version (AD-14) and keeps the tool's contract.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Resolution, Transactions};
use acw_tools::geometry::FileLabel;
use acw_tools::tools::export::{Exported, Format, VERSION_DIGITS};
use acw_tools::{
    Actor, CommandPath, Context, CoreExecutor, Envelope, ErrorCode, Geometry, MemoryLog, Phase,
    Registry, Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-22T10:00:00Z";

/// A stand-in for the worker: it notes each export, and fails with the
/// error it was given, if any.
#[derive(Clone, Default)]
struct Files {
    asked: Arc<Mutex<Vec<(Value, Format, String)>>>,
    /// How fine each export was asked for.
    fine: Arc<Mutex<Vec<Resolution>>>,
    fails: Option<ToolError>,
}

impl Geometry for Files {
    fn rebuild_part(&mut self, _request: &Value) -> Result<Value, ToolError> {
        Ok(Value::Null)
    }

    fn export(
        &mut self,
        request: &Value,
        format: Format,
        label: &FileLabel,
    ) -> Result<Exported, ToolError> {
        self.asked
            .lock()
            .unwrap()
            .push((request.clone(), format, label.version.clone()));
        self.fine.lock().unwrap().push(label.resolution);
        if let Some(err) = &self.fails {
            return Err(err.clone());
        }
        Ok(Exported {
            file: format!(
                "exports/{}-{}.{}",
                label.name,
                label.version,
                format.extension()
            ),
            version: label.version.clone(),
            bytes: 10,
            triangles: (format != Format::Step).then_some(12),
            volume_mm3: Some(1000.0),
        })
    }
}

/// A round plate of thickness `t`, 4 mm, at revision 1.
fn project(files: &Files) -> CommandPath {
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
        Box::new(CoreExecutor),
        Box::new(files.clone()),
        Transactions::new(state, 1),
    )
}

fn hand(path: &mut CommandPath, tool: &str, input: &Value) -> Envelope {
    let based_on = path.transactions().revision();
    let envelope = path.hand(
        Request {
            tool,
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
    );
    path.registry().conforms(tool, &envelope).unwrap();
    envelope
}

fn step() -> Value {
    json!({ "part": "plate", "format": "step" })
}

#[test]
fn an_export_names_the_part_s_version_and_makes_no_undo_step() {
    let files = Files::default();
    let mut path = project(&files);
    let mut versions = Vec::new();
    for t in ["4 mm", "5 mm", "4 mm"] {
        let set = hand(
            &mut path,
            "set_parameter",
            &json!({ "name": "t", "value": t }),
        );
        assert!(set.ok, "{set:?}");
        let revision = path.transactions().revision();
        let undo = path.transactions().undo_labels().count();
        let done = hand(&mut path, "export", &step());
        assert!(done.ok && done.change.is_none(), "{done:?}");
        let version = done.measure["version"].as_str().unwrap().to_owned();
        assert_eq!(version.len(), VERSION_DIGITS);
        assert_eq!(
            done.measure["file"],
            format!("exports/Plate-{version}.step")
        );
        assert_eq!(done.affected, ["plate"]);
        assert_eq!(path.transactions().revision(), revision);
        assert_eq!(path.transactions().undo_labels().count(), undo);
        versions.push(version);
    }
    // Back at the first thickness, the part is its first version again.
    assert_eq!(versions[0], versions[2]);
    assert_ne!(versions[0], versions[1]);
    assert_eq!(
        files.asked.lock().unwrap()[1].0["features"][1]["distance_mm"],
        5.0
    );
}

/// F-702, AD-14: the project's export resolution is one undo step, reaches
/// every export from then on, and is no part of a part's version. The
/// assistant exports at it too and cannot set it.
#[test]
fn the_project_s_resolution_goes_with_every_export_and_changes_no_version() {
    let files = Files::default();
    let mut path = project(&files);
    let stl = json!({ "part": "plate", "format": "stl" });
    let fine = hand(&mut path, "export", &stl);
    let coarse = json!({ "resolution": "coarse" });
    let set = hand(&mut path, "set_export_resolution", &coarse);
    assert!(set.ok && set.warnings.is_empty(), "{set:?}");
    assert_eq!(set.measure["max_error_mm"], 0.1);
    assert!(set.affected.is_empty(), "no part is another: {set:?}");
    assert_eq!(path.transactions().undo_labels().count(), 1);
    let done = hand(&mut path, "export", &stl);
    assert_eq!(done.measure["version"], fine.measure["version"]);

    let agent = Context::agent(Phase::Act);
    let mut log = MemoryLog::default();
    path.begin(&agent, 2, AT, &mut log).unwrap();
    let mut call = |tool: &str, input: &Value| {
        let request = Request {
            tool,
            input,
            confirmation: None,
            at: AT,
        };
        path.call(&agent, request, &mut log)
    };
    assert!(call("export", &stl).ok);
    let refused = call("set_export_resolution", &json!({ "resolution": "fine" }));
    assert_eq!(refused.error.unwrap().code, ErrorCode::Denied);
    path.reject(&agent, AT, &mut log).unwrap();

    let revision = path.transactions().revision();
    let sinks = &mut Sinks {
        journal: &mut NoJournal,
        log: &mut log,
    };
    path.undo(Actor::User, revision, AT, sinks).unwrap();
    assert!(hand(&mut path, "export", &stl).ok);
    let asked = files.fine.lock().unwrap().clone();
    let (fine, coarse) = (Resolution::Fine, Resolution::Coarse);
    assert_eq!(asked, [fine, coarse, coarse, fine]);

    // Picking what is set already is no step.
    let again = hand(
        &mut path,
        "set_export_resolution",
        &json!({ "resolution": "fine" }),
    );
    assert!(again.ok, "{again:?}");
    assert_eq!(path.transactions().undo_labels().count(), 0);
    let unknown = json!({ "resolution": "finest" });
    let refused = hand(&mut path, "set_export_resolution", &unknown);
    assert_eq!(refused.error.unwrap().code, ErrorCode::InvalidInput);
}

#[test]
fn a_turn_exports_what_it_built_and_the_window_what_is_saved() {
    let files = Files::default();
    let mut path = project(&files);
    let agent = Context::agent(Phase::Act);
    let mut log = MemoryLog::default();
    path.begin(&agent, 1, AT, &mut log).unwrap();
    assert_eq!(agent.actor, Actor::Agent);
    let mut call = |path: &mut CommandPath, tool: &str, input: &Value| {
        let request = Request {
            tool,
            input,
            confirmation: None,
            at: AT,
        };
        path.call(&agent, request, &mut log)
    };
    let set = json!({ "name": "t", "value": "7 mm", "intent": "Stiffer" });
    assert!(call(&mut path, "set_parameter", &set).ok);
    let staged = call(&mut path, "export", &step());
    assert!(staged.ok, "{staged:?}");
    let saved = hand(&mut path, "export", &step());
    assert_ne!(staged.measure["version"], saved.measure["version"]);
    let asked = files.asked.lock().unwrap();
    let thickness: Vec<_> = asked
        .iter()
        .map(|(request, ..)| request["features"][1]["distance_mm"].clone())
        .collect();
    assert_eq!(thickness, [json!(7.0), json!(4.0)]);
}

#[test]
fn inputs_the_app_cannot_export_are_refused_before_the_worker() {
    let files = Files::default();
    let mut path = project(&files);
    for input in [
        json!({ "part": "wing", "format": "stl" }),
        // The best way to print a part is the one for its target (F-506),
        // and the plate has none.
        json!({ "part": "plate", "format": "3mf", "orientation": "best" }),
    ] {
        let err = hand(&mut path, "export", &input).error.unwrap();
        assert_eq!(err.code, ErrorCode::InvalidInput);
        assert_eq!(err.field.as_deref(), Some("part"));
    }
    assert!(files.asked.lock().unwrap().is_empty());
    let modeled = json!({ "part": "plate", "format": "3mf", "orientation": "as_modeled" });
    assert!(hand(&mut path, "export", &modeled).ok);
}

/// `hand` checks each error against the tool's own list (Appendix A).
#[test]
fn failures_keep_to_the_tool_s_error_codes() {
    use ErrorCode::*;
    let feature = |code| ToolError::new(code, "why").at_feature("body");
    for (fails, code, at) in [
        (feature(KernelFailed), InvalidInput, Some("body")),
        (feature(RefNotFound), InvalidInput, Some("body")),
        (feature(RefAmbiguous), InvalidInput, Some("body")),
        // The part rebuilt; its file did not come out (AC-04).
        (ToolError::new(KernelFailed, "why"), CheckFailed, None),
        (ToolError::new(InvalidInput, "why"), InvalidInput, None),
        (ToolError::new(LimitExceeded, "why"), LimitExceeded, None),
        (ToolError::new(WorkerCrashed, "why"), WorkerCrashed, None),
    ] {
        let mut path = project(&Files {
            fails: Some(fails),
            ..Files::default()
        });
        let err = hand(&mut path, "export", &step()).error.unwrap();
        assert_eq!((err.code, err.feature.as_deref()), (code, at));
        assert_eq!(err.part.as_deref(), Some("plate"));
        assert!(err.message.ends_with("why"), "{}", err.message);
    }
}

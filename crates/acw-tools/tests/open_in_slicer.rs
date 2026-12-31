//! ACW-92 (F-509, F-209, NF-12): `open_in_slicer@1` on the command path.
//! It writes the file `export_slicer_3mf` writes and hands it to the
//! slicer the app gave the path. A model's call waits for the user's click.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_print::Catalog;
use acw_tools::geometry::FileLabel;
use acw_tools::policy::Confirm;
use acw_tools::tools::export::Exported;
use acw_tools::{
    CommandPath, Confirmation, Context, CoreExecutor, Envelope, ErrorCode, Event, Geometry,
    MemoryLog, Phase, Registry, ReplayPolicy, Request, Sinks, SlicerOpener, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-23T11:00:00Z";
const TOOL: &str = "open_in_slicer";

/// A stand-in for the worker, which writes no file. The part `broken` does
/// not rebuild, because of its feature `body`. A `wide` one is clear of the
/// cutter's corner only beside the middle of the plate.
#[derive(Clone, Default)]
struct Files {
    broken: bool,
    wide: bool,
}

impl Geometry for Files {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let has_body = request["features"]
            .as_array()
            .is_some_and(|features| features.iter().any(|f| f["id"] == "body"));
        if self.broken && has_body {
            return Err(ToolError::new(ErrorCode::KernelFailed, "it failed")
                .in_part("plate")
                .at_feature("body"));
        }
        let far = if self.wide {
            [240.0, 220.0, 4.0]
        } else {
            [20.0, 20.0, 4.0]
        };
        Ok(json!({ "bodies": { "main": {
            "volume_mm3": 1000.0,
            "bbox_mm": { "min": [0.0, 0.0, 0.0], "max": far },
        } } }))
    }

    fn export_for_slicer(
        &mut self,
        _: &Value,
        _: &Value,
        label: &FileLabel,
    ) -> Result<Exported, ToolError> {
        Ok(Exported {
            file: format!("exports/{}-{}-print.3mf", label.name, label.version),
            version: label.version.clone(),
            bytes: 10,
            triangles: Some(12),
            volume_mm3: Some(1000.0),
            outline: None,
        })
    }
}

/// A slicer that notes each file it gets, or says why it opens none.
#[derive(Clone, Default)]
struct Studio {
    opened: Arc<Mutex<Vec<String>>>,
    why_not: Option<&'static str>,
}

impl SlicerOpener for Studio {
    fn open(&self, file: &str) -> Result<String, String> {
        if let Some(why) = self.why_not {
            return Err(why.to_owned());
        }
        self.opened.lock().unwrap().push(file.to_owned());
        Ok("Bambu Studio".to_owned())
    }
}

/// A round plate, 4 mm thick, made for the P1S.
fn state(with_target: bool) -> ProjectState {
    let record = Intent {
        part: Some("plate".into()),
        feature: None,
        text: "Why".into(),
        author: Author::User,
        at: AT.into(),
    };
    let graph = json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"], "aliases": {},
        "features": [
            { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "20 mm" } }] },
            { "type": "extrude", "id": "body", "intent": "i-1", "profile": "outline",
              "distance": "4 mm", "operation": "new" },
        ]
    });
    let mut change = ChangeSet::default()
        .set_part("plate", graph)
        .add_intent("i-1", record);
    if with_target {
        let catalog = Catalog::builtin().unwrap();
        let selection = catalog.default_selection("bambu-lab-p1s").unwrap();
        let target = catalog.resolve(&selection).unwrap();
        change = change
            .set_target(&target.name(), serde_json::to_value(&target).unwrap())
            .set_default_target(Some(&target.name()));
    }
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    state
}

fn project(files: Files, studio: &Studio) -> CommandPath {
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(files),
        Transactions::new(state(true), 1),
    )
    .with_slicer(Box::new(studio.clone()))
}

fn plate() -> Value {
    json!({ "part": "plate" })
}

/// The user's call, with or without their click.
fn hand(path: &mut CommandPath, clicked: bool, log: &mut MemoryLog) -> Envelope {
    let input = plate();
    let click = clicked
        .then(|| path.user_clicked(&Context::user(), TOOL, &input))
        .flatten();
    let based_on = path.transactions().revision();
    let envelope = path.hand(
        Request {
            tool: TOOL,
            input: &input,
            confirmation: click.as_ref(),
            at: AT,
        },
        "Open in Bambu Studio",
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log,
        },
    );
    path.registry().conforms(TOOL, &envelope).unwrap();
    envelope
}

/// A model's call in an open turn.
fn call(path: &mut CommandPath, ctx: &Context, click: Option<&Confirmation>) -> Envelope {
    path.call(
        ctx,
        Request {
            tool: TOOL,
            input: &plate(),
            confirmation: click,
            at: AT,
        },
        &mut MemoryLog::default(),
    )
}

fn begin(path: &mut CommandPath, read_outside_text: bool) -> Context {
    let agent = Context {
        read_outside_text,
        ..Context::agent(Phase::Act)
    };
    let revision = path.transactions().revision();
    path.begin(&agent, revision, AT, &mut MemoryLog::default())
        .unwrap();
    agent
}

#[test]
fn the_slicer_gets_the_file_the_export_writes_and_the_answer_names_both() {
    let studio = Studio::default();
    let mut path = project(Files::default(), &studio);
    let before = path.transactions().revision();
    let done = hand(&mut path, true, &mut MemoryLog::default());
    assert!(done.ok && done.warnings.is_empty(), "{done:?}");
    let file = done.measure["file"].as_str().unwrap();
    assert_eq!(*studio.opened.lock().unwrap(), [file]);
    assert_eq!(done.measure["slicer"], "Bambu Studio");
    // What the user picks in the slicer, as the export says it.
    assert_eq!(
        done.measure["made_for"],
        "Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate"
    );
    assert_eq!(done.measure["settings"]["layer_height_mm"], 0.2);
    assert_eq!(done.affected, ["plate"]);
    // Nothing in the model changed, so there is nothing to undo.
    assert_eq!(done.change, None);
    assert_eq!(path.transactions().revision(), before);
}

/// ACW-265: the slicer moves what it opens to the middle of the plate.
#[test]
fn the_answer_says_where_the_slicer_moves_the_part() {
    let files = Files {
        wide: true,
        ..Files::default()
    };
    let mut path = project(files, &Studio::default());
    let done = hand(&mut path, true, &mut MemoryLog::default());
    assert_eq!(done.measure["slicer"], "Bambu Studio");
    assert_eq!(done.measure["slicer_move_mm"], json!([0.0, -11.0]));
    let codes: Vec<&str> = done.warnings.iter().map(|w| w.code.as_str()).collect();
    assert_eq!(codes, ["MOVED_INTO_THE_WAY"]);
}

#[test]
fn a_slicer_that_does_not_open_leaves_the_file_and_says_why() {
    let studio = Studio {
        why_not: Some("no slicer was found on this computer"),
        ..Studio::default()
    };
    let mut path = project(Files::default(), &studio);
    let done = hand(&mut path, true, &mut MemoryLog::default());
    // The file is there, and counts for the part's status: not a failure.
    assert!(done.ok, "{done:?}");
    assert!(done.measure["file"].is_string());
    assert!(done.measure.get("slicer").is_none());
    let [warning] = done.warnings.as_slice() else {
        panic!("one warning: {:?}", done.warnings);
    };
    assert_eq!(warning.code, "SLICER_NOT_OPENED");
    assert_eq!(
        warning.message.as_deref(),
        Some("the file is written, but no slicer opened it: no slicer was found on this computer")
    );
}

#[test]
fn a_part_without_a_file_opens_no_slicer() {
    let studio = Studio::default();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Files::default()),
        Transactions::new(state(false), 1),
    )
    .with_slicer(Box::new(studio.clone()));
    // Made for no printer: the file would have no plate to go on.
    let done = hand(&mut path, true, &mut MemoryLog::default());
    assert_eq!(done.error.unwrap().code, ErrorCode::InvalidInput);

    // A part that does not rebuild: the answer names the feature to mend.
    let mut path = project(
        Files {
            broken: true,
            ..Files::default()
        },
        &studio,
    );
    let done = hand(&mut path, true, &mut MemoryLog::default());
    let err = done.error.unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.feature.as_deref(), Some("body"));
    assert!(studio.opened.lock().unwrap().is_empty());
}

#[test]
fn a_model_s_call_waits_for_the_user_s_click() {
    // Before a plan as in a build (F-204), and once outside text was read
    // it still waits (NF-12).
    let turns = [Phase::Clarify, Phase::Plan, Phase::Act]
        .into_iter()
        .flat_map(|phase| [false, true].map(|outside| (phase, outside)));
    for (phase, outside) in turns {
        let studio = Studio::default();
        let mut path = project(Files::default(), &studio);
        let agent = Context {
            phase: Some(phase),
            ..begin(&mut path, outside)
        };
        assert_eq!(
            path.confirm_needed(&agent, TOOL, &plate()),
            Some(Confirm::Risky)
        );
        let refused = call(&mut path, &agent, None);
        assert_eq!(refused.error.unwrap().code, ErrorCode::Denied);
        assert!(studio.opened.lock().unwrap().is_empty());

        let click = path.user_clicked(&agent, TOOL, &plate()).unwrap();
        let done = call(&mut path, &agent, Some(&click));
        assert!(done.ok, "{done:?}");
        assert_eq!(studio.opened.lock().unwrap().len(), 1);
        assert!(done.change.is_none(), "{done:?}");
    }
    // The window's own call needs the click on its button too.
    let studio = Studio::default();
    let mut path = project(Files::default(), &studio);
    let refused = hand(&mut path, false, &mut MemoryLog::default());
    assert_eq!(refused.error.unwrap().code, ErrorCode::Denied);
    assert!(studio.opened.lock().unwrap().is_empty());
}

#[test]
fn neither_a_trial_of_a_fix_nor_a_replay_starts_the_slicer() {
    // The model asks for a part that does not rebuild. The search for its
    // fixes tries the call again on a copy that does (F-214).
    let studio = Studio::default();
    let mut path = project(
        Files {
            broken: true,
            ..Files::default()
        },
        &studio,
    );
    let agent = begin(&mut path, false);
    let click = path.user_clicked(&agent, TOOL, &plate()).unwrap();
    let refused = call(&mut path, &agent, Some(&click));
    assert!(!refused.ok, "{refused:?}");
    assert!(studio.opened.lock().unwrap().is_empty());

    let mut log = MemoryLog::default();
    let mut path = project(Files::default(), &studio);
    assert!(hand(&mut path, true, &mut log).ok);
    assert_eq!(studio.opened.lock().unwrap().len(), 1);
    let events: Vec<Event> = log.events.clone();
    let mut again = project(Files::default(), &studio);
    again
        .replay(
            &events,
            ReplayPolicy {
                trust_confirmations: true,
                ..ReplayPolicy::default()
            },
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        )
        .unwrap();
    assert_eq!(studio.opened.lock().unwrap().len(), 1);
}

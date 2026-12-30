//! ACW-138 (F-810, F-807, AC-15): `start_print@1` on the command path. Only
//! the user starts a print, and only of the job the print dialog shows.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_print::Catalog;
use acw_tools::print_sender::{NotSent, PrintOf, PrintSender, Sent};
use acw_tools::{
    Actor, CommandPath, Context, CoreExecutor, Envelope, ErrorCode, Geometry, MemoryLog, Phase,
    Registry, ReplayPolicy, Request, Sinks, ToolError, catalogue,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-30T11:00:00Z";
const TOOL: &str = "start_print";
const JOB: &str = "7c1e2f903f9a2c1e";

/// A stand-in for the worker. Nothing here needs a part's shape.
struct NoShapes;

impl Geometry for NoShapes {
    fn rebuild_part(&mut self, _: &Value) -> Result<Value, ToolError> {
        Ok(json!({ "bodies": { "main": {
            "volume_mm3": 1000.0,
            "bbox_mm": { "min": [0.0, 0.0, 0.0], "max": [20.0, 20.0, 4.0] },
        } } }))
    }
}

/// The print dialog with one job, which notes each file it hands over.
#[derive(Clone, Default)]
struct Dialog {
    sent: Arc<Mutex<Vec<(String, String)>>>,
    why_not: Option<&'static str>,
}

impl PrintSender for Dialog {
    fn send(&self, of: &PrintOf, job: &str, stem: &str, name: &str) -> Result<Sent, NotSent> {
        if *of != PrintOf::Part("plate".into()) || job != JOB {
            return Err(NotSent::NotShown);
        }
        let mut sent = self.sent.lock().unwrap();
        sent.push((stem.to_owned(), name.to_owned()));
        Ok(Sent {
            file: format!("exports/{stem}.gcode.3mf"),
            bytes: 10,
            to: match self.why_not {
                Some(why) => Err(why.to_owned()),
                None => Ok("Bambu Connect".to_owned()),
            },
            printer: "Bambu Lab P1S 0.4 nozzle".into(),
            filament: "Bambu PLA Basic @BBL P1S 0.4 nozzle".into(),
            time_s: 5640,
            grams: 21.4,
        })
    }
}

/// A round plate, 4 mm thick, made for the P1S.
fn state() -> ProjectState {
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
    let catalog = Catalog::builtin().unwrap();
    let selection = catalog.default_selection("bambu-lab-p1s").unwrap();
    let target = catalog.resolve(&selection).unwrap();
    let change = ChangeSet::default()
        .set_part("plate", graph)
        .add_intent("i-1", record)
        .set_target(&target.name(), serde_json::to_value(&target).unwrap())
        .set_default_target(Some(&target.name()));
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    state
}

fn project() -> CommandPath {
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(NoShapes),
        Transactions::new(state(), 1),
    )
}

/// The user's call.
fn hand(path: &mut CommandPath, input: &Value, log: &mut MemoryLog) -> Envelope {
    let based_on = path.transactions().revision();
    let envelope = path.hand(
        Request {
            tool: TOOL,
            input,
            confirmation: None,
            at: AT,
        },
        "Send to Bambu Connect",
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log,
        },
    );
    path.registry().conforms(TOOL, &envelope).unwrap();
    envelope
}

fn job(id: &str) -> Value {
    json!({ "part": "plate", "job": id })
}

/// F-810: no list of tools that a model or a program outside gets has it, in
/// any phase, and a call it makes all the same is refused before anything
/// runs.
#[test]
fn no_model_and_no_mcp_client_sees_or_calls_it() {
    let registry = Registry::new();
    let phases = [
        None,
        Some(Phase::Clarify),
        Some(Phase::Plan),
        Some(Phase::Act),
    ];
    let models: Vec<Context> = [Actor::Agent, Actor::McpClient]
        .into_iter()
        .flat_map(|actor| {
            phases.into_iter().flat_map(move |phase| {
                [false, true].map(|read_outside_text| Context {
                    actor,
                    phase,
                    read_outside_text,
                })
            })
        })
        .collect();
    for ctx in models {
        assert!(
            registry.offered(&ctx).iter().all(|spec| spec.name != TOOL),
            "{ctx:?}"
        );
        let refused = registry.check(&ctx, TOOL, &job(JOB)).err().unwrap();
        assert_eq!(refused.code, ErrorCode::Denied, "{ctx:?}");
    }
    // The list a model picks from when it gets no tools up front.
    let menu = catalogue::menu_tools(&registry);
    assert!(menu.len() > 40, "{}", menu.len());
    assert!(menu.iter().all(|tool| !tool.to_string().contains(TOOL)));
}

/// The same through the command path, with a turn of the assistant's open.
#[test]
fn a_model_that_calls_it_starts_nothing() {
    let dialog = Dialog::default();
    let mut path = project().with_sender(Box::new(dialog.clone()));
    let agent = Context::agent(Phase::Act);
    let revision = path.transactions().revision();
    path.begin(&agent, revision, AT, &mut MemoryLog::default())
        .unwrap();
    let input = job(JOB);
    let answer = path.call(
        &agent,
        Request {
            tool: TOOL,
            input: &input,
            confirmation: None,
            at: AT,
        },
        &mut MemoryLog::default(),
    );
    assert_eq!(answer.error.unwrap().code, ErrorCode::Denied);
    assert!(dialog.sent.lock().unwrap().is_empty());
}

#[test]
fn the_job_the_dialog_shows_goes_on_under_the_parts_name() {
    let dialog = Dialog::default();
    let mut path = project().with_sender(Box::new(dialog.clone()));
    let before = path.transactions().revision();
    let done = hand(&mut path, &job(JOB), &mut MemoryLog::default());
    assert!(done.ok && done.warnings.is_empty(), "{done:?}");
    assert_eq!(done.measure["sent_to"], "Bambu Connect");
    assert_eq!(done.measure["time_s"], 5640);
    assert_eq!(done.affected, ["plate"]);
    let sent = dialog.sent.lock().unwrap().clone();
    let [(stem, name)] = &sent[..] else {
        panic!("one file: {sent:?}");
    };
    assert_eq!(name, "Plate");
    // Named as an export for a slicer is: the part and its version.
    let digits = stem
        .strip_prefix("Plate-")
        .and_then(|rest| rest.strip_suffix("-print"))
        .unwrap();
    assert!(
        digits.len() == 8 && digits.bytes().all(|b| b.is_ascii_hexdigit()),
        "{stem}"
    );
    // Nothing in the model changed, so there is nothing to undo.
    assert_eq!(
        (done.change, path.transactions().revision()),
        (None, before)
    );
}

#[test]
fn any_other_job_is_refused() {
    let dialog = Dialog::default();
    let mut path = project().with_sender(Box::new(dialog.clone()));
    for (input, field) in [
        (job("0000000000000000"), "job"),
        (json!({ "plate": 1, "job": JOB }), "plate"),
        (json!({ "part": "gone", "job": JOB }), "part"),
        (json!({ "part": "plate", "plate": 1, "job": JOB }), "plate"),
        (json!({ "job": JOB }), "plate"),
        (job("../../etc/passwd"), "job"),
        (job("7C1E2F903F9A2C1E"), "job"),
    ] {
        let err = hand(&mut path, &input, &mut MemoryLog::default())
            .error
            .unwrap();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{input}");
        assert_eq!(err.field.as_deref(), Some(field), "{input}: {err:?}");
    }
    assert!(dialog.sent.lock().unwrap().is_empty());
    // An app without a print dialog, as a test or a replay, sends nothing.
    let done = hand(&mut project(), &job(JOB), &mut MemoryLog::default());
    assert_eq!(done.error.unwrap().code, ErrorCode::InvalidInput);
}

#[test]
fn a_job_that_no_program_opened_keeps_its_file_and_says_why() {
    let dialog = Dialog {
        why_not: Some("Bambu Connect did not start: permission denied"),
        ..Dialog::default()
    };
    let mut path = project().with_sender(Box::new(dialog));
    let done = hand(&mut path, &job(JOB), &mut MemoryLog::default());
    assert!(done.ok, "{done:?}");
    assert!(done.measure["file"].is_string());
    assert!(done.measure.get("sent_to").is_none());
    let [warning] = done.warnings.as_slice() else {
        panic!("one warning: {:?}", done.warnings);
    };
    assert_eq!(warning.code, "PRINT_NOT_SENT");
    assert!(warning.message.as_ref().unwrap().contains("did not start"));
}

/// A project that is opened again repeats what the user did, but never a
/// print.
#[test]
fn a_replay_starts_no_print() {
    let dialog = Dialog::default();
    let mut log = MemoryLog::default();
    let mut path = project().with_sender(Box::new(dialog.clone()));
    assert!(hand(&mut path, &job(JOB), &mut log).ok);
    assert_eq!(dialog.sent.lock().unwrap().len(), 1);
    let policy = ReplayPolicy {
        trust_confirmations: true,
        run_io: false,
    };
    let mut again = project().with_sender(Box::new(dialog.clone()));
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    again.replay(&log.events, policy, &mut sinks).unwrap();
    assert_eq!(dialog.sent.lock().unwrap().len(), 1);
}

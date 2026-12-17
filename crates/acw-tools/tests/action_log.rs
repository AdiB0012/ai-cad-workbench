//! ACW-41 (F-213, NF-13, AC-05): every call and every step is in the
//! session's log, secrets never are, and replaying the log on the starting
//! state reproduces the model.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, ProjectState, Transactions};
use acw_tools::log::{REDACTED, export, from_lines, to_line};
use acw_tools::{
    ActionLog, Actor, CommandPath, Context, CoreExecutor, Event, FileActionLog, MemoryLog, Phase,
    Registry, Request, Sinks,
};
use serde_json::{Value, json};

/// Writes every event to both logs, as the app writes to its file.
struct Both<'a> {
    file: &'a mut FileActionLog,
    memory: &'a mut MemoryLog,
}

impl ActionLog for Both<'_> {
    fn record(&mut self, event: &Event) {
        self.file.record(event);
        self.memory.record(event);
    }
}

fn start() -> CommandPath {
    let mut state = ProjectState::new();
    state
        .apply(
            &ChangeSet::default()
                .set_parameter("base_t", "4 mm")
                .set_parameter("plate_h", "50 mm")
                .set_part(
                    "motor_mount",
                    json!({"features": [{"id": "base", "type": "extrude", "distance": "base_t"}]}),
                ),
        )
        .unwrap();
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Transactions::new(state, 128),
    )
}

fn at(n: u32) -> String {
    format!("2026-12-17T10:00:{n:02}Z")
}

fn param(name: &str, value: &str) -> Value {
    json!({ "name": name, "value": value })
}

/// A session with every kind of step: hand edits, a refused edit, an AI
/// turn with a step back, a rejected turn, undo and redo.
fn session(path: &mut CommandPath, log: &mut dyn ActionLog) {
    let mut journal = NoJournal;
    let mut sinks = Sinks {
        journal: &mut journal,
        log,
    };
    let hand =
        |path: &mut CommandPath, sinks: &mut Sinks<'_>, input: &Value, based_on: u64, n: u32| {
            let t = at(n);
            path.hand(
                Request {
                    tool: "set_parameter",
                    input,
                    confirmation: None,
                    at: &t,
                },
                "Hand edit",
                based_on,
                sinks,
            )
        };
    assert!(hand(path, &mut sinks, &param("base_t", "5 mm"), 128, 1).ok);
    // Based on an old revision: refused, and logged as refused.
    assert!(!hand(path, &mut sinks, &param("base_t", "6 mm"), 128, 2).ok);

    let agent = Context::agent(Phase::Act);
    path.begin(&agent, 129, &at(3), sinks.log).unwrap();
    for (n, input) in [
        (4, param("base_t", "7 mm")),
        (5, json!({})),
        (6, param("plate_h", "60 mm")),
    ] {
        let tool = if input == json!({}) {
            "get_model_summary"
        } else {
            "set_parameter"
        };
        let t = at(n);
        path.call(
            &agent,
            Request {
                tool,
                input: &input,
                confirmation: None,
                at: &t,
            },
            sinks.log,
        );
    }
    path.step_back(&agent, &at(7), sinks.log).unwrap();
    path.accept(&Context::user(), "Thicker base", &at(8), &mut sinks)
        .unwrap();

    let mcp = Context::mcp_client();
    path.begin(&mcp, 130, &at(9), sinks.log).unwrap();
    let input = param("base_t", "9 mm");
    let t = at(10);
    path.call(
        &mcp,
        Request {
            tool: "set_parameter",
            input: &input,
            confirmation: None,
            at: &t,
        },
        sinks.log,
    );
    path.reject(&mcp, &at(11), sinks.log).unwrap();

    path.undo(Actor::User, 130, &at(12), &mut sinks).unwrap();
    path.redo(Actor::User, 131, &at(13), &mut sinks).unwrap();
}

/// F-213: replaying a session's log on the starting state reproduces the
/// same model, read back from the file the app wrote.
#[test]
fn replaying_the_log_reproduces_the_model() {
    let dir = tempfile::tempdir().unwrap();
    let mut file = FileActionLog::new(dir.path(), "2026-12-17T10:00:00Z");
    let mut memory = MemoryLog::default();
    let mut path = start();
    session(
        &mut path,
        &mut Both {
            file: &mut file,
            memory: &mut memory,
        },
    );
    assert!(file.last_error.is_none());
    let finished = path.transactions().state().clone();
    assert_eq!(finished.params().source("base_t"), Some("7 mm"));
    assert_eq!(finished.params().source("plate_h"), Some("50 mm"));

    let events = file.read().unwrap();
    assert_eq!(events, memory.events);
    assert_eq!(events.len(), 13);

    let mut replayed = start();
    let mut again = MemoryLog::default();
    replayed
        .replay(
            &events,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut again,
            },
        )
        .unwrap();
    assert_eq!(replayed.transactions().state(), &finished);
    assert_eq!(
        replayed.transactions().revision(),
        path.transactions().revision()
    );
    // The replay tells the same story.
    assert_eq!(again.events, events);
}

#[test]
fn a_log_that_no_longer_matches_is_caught_where_it_diverges() {
    let mut memory = MemoryLog::default();
    let mut path = start();
    session(&mut path, &mut memory);
    let mut events = memory.events.clone();
    // The second edit was refused; claim it worked.
    if let Event::Edit { result, .. } = &mut events[1] {
        result["ok"] = json!(true);
        result["error"] = Value::Null;
    }
    let err = start()
        .replay(
            &events,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        )
        .unwrap_err();
    assert_eq!(err.index, 1);
    assert!(err.message.contains("fails now"), "{}", err.message);
}

/// The log names the tool's version, so it replays only on the version
/// that wrote it.
#[test]
fn the_log_names_each_tool_with_its_version() {
    let mut memory = MemoryLog::default();
    session(&mut start(), &mut memory);
    let Event::Edit { tool, .. } = &memory.events[0] else {
        panic!("{:?}", memory.events[0]);
    };
    assert_eq!(tool, "set_parameter@1");
}

/// NF-13: no secret reaches the log file or an export.
#[test]
fn secrets_never_reach_the_log() {
    let event = Event::Call {
        at: at(1),
        actor: Actor::McpClient,
        phase: None,
        read_outside_text: true,
        tool: "set_parameter@1".into(),
        input: json!({
            "name": "a", "value": "1 mm",
            "api_key": "abc123", "nested": {"Access_Code": "12345678"},
            "note": "Bearer eyJhbGciOi", "list": ["sk-ant-xyz", "fine"]
        }),
        confirmed: false,
        result: json!({ "ok": false, "headers": { "Authorization": "Bearer t" } }),
    };
    let line = to_line(&event);
    for secret in ["abc123", "12345678", "eyJhbGciOi", "sk-ant-xyz", "Bearer t"] {
        assert!(!line.contains(secret), "{secret} in {line}");
    }
    assert!(line.contains(REDACTED));
    assert!(line.contains("\"fine\""));
    let exported = export(&[event]);
    assert!(!exported.contains("abc123"));
    assert!(exported.contains("\"schema_version\": 1"));
}

#[test]
fn a_torn_line_is_left_out_and_a_broken_one_named() {
    let event = Event::Reject {
        at: at(1),
        by: Actor::User,
    };
    let text = format!("{}{}", to_line(&event), "{\"schema_version\":1,\"ev");
    assert_eq!(from_lines(&text).unwrap(), std::slice::from_ref(&event));
    let broken = format!("{}not json\n", to_line(&event));
    assert!(from_lines(&broken).unwrap_err().starts_with("line 2"));
    let newer = to_line(&event).replace("\"schema_version\":1", "\"schema_version\":2");
    assert!(from_lines(&newer).unwrap_err().contains("log format 2"));
}

#[test]
fn the_session_name_is_always_a_plain_file_name() {
    let dir = tempfile::tempdir().unwrap();
    let log = FileActionLog::new(dir.path(), "../../etc/passwd");
    assert_eq!(log.path().parent().unwrap(), dir.path().join("logs/agent"));
    assert_eq!(log.path().file_name().unwrap(), "------etc-passwd.jsonl");
    let log = FileActionLog::new(dir.path(), "2026-12-17T10:00:00Z");
    assert_eq!(
        log.path().file_name().unwrap(),
        "2026-12-17T10-00-00Z.jsonl"
    );
}

/// A turn that began after reading outside text replays with the same
/// NF-12 hold on its io calls.
#[test]
fn a_turn_that_read_outside_text_replays_the_same() {
    let mut log = MemoryLog::default();
    let mut path = start();
    let tainted = Context {
        read_outside_text: true,
        ..Context::agent(Phase::Act)
    };
    path.begin(&tainted, 128, &at(1), &mut log).unwrap();
    let export = json!({ "part": "motor_mount", "format": "stl" });
    let t = at(2);
    let envelope = path.call(
        &Context::agent(Phase::Act),
        Request {
            tool: "export",
            input: &export,
            confirmation: None,
            at: &t,
        },
        &mut log,
    );
    assert!(
        envelope
            .error
            .unwrap()
            .message
            .contains("waits for the user's confirmation")
    );
    path.reject(&Context::user(), &at(3), &mut log).unwrap();

    let mut again = MemoryLog::default();
    start()
        .replay(
            &log.events,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut again,
            },
        )
        .unwrap();
    assert_eq!(again.events, log.events);
}

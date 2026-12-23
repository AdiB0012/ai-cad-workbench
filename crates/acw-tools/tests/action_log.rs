//! ACW-41 (F-213, NF-13, AC-05): every call and every step is in the
//! session's log, secrets never are, and replaying the log on the starting
//! state reproduces the model.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, ProjectState, Transactions};
use acw_tools::log::{REDACTED, export, from_lines, redact_text, to_line};
use acw_tools::{
    ActionLog, Actor, CommandPath, Context, CoreExecutor, Event, FileActionLog, MemoryLog, Phase,
    Registry, ReplayPolicy, Request, Sinks, Unchecked,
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
        Box::new(Unchecked),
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
/// turn with a step back, a rejected turn, undo and redo, and two hand
/// edits of two calls each, one of them refused.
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

    for (n, second) in [
        (14, param("plate_h", "70 mm")),
        (15, param("no name", "1 mm")),
    ] {
        let first = param("base_t", &format!("{} mm", n - 6));
        let t = at(n);
        let request = |input| Request {
            tool: "set_parameter",
            input,
            confirmation: None,
            at: &t,
        };
        let based_on = path.transactions().revision();
        let requests = [request(&first), request(&second)];
        let answers = path.hand_all(&requests, "Both", based_on, &t, &mut sinks);
        assert_eq!(answers.iter().all(|answer| answer.ok), n == 14);
    }
}

/// F-213: replaying a session's log on the starting state reproduces the
/// same model, read back from the file the app wrote.
#[test]
fn replaying_the_log_reproduces_the_model() {
    let dir = tempfile::tempdir().unwrap();
    let mut file = FileActionLog::create(dir.path(), "2026-12-17T10:00:00Z");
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
    assert_eq!(finished.params().source("base_t"), Some("8 mm"));
    assert_eq!(finished.params().source("plate_h"), Some("70 mm"));

    let events = file.read().unwrap();
    assert_eq!(events, memory.events);
    assert_eq!(events.len(), 21);

    let mut replayed = start();
    let mut again = MemoryLog::default();
    replayed
        .replay(
            &events,
            ReplayPolicy::default(),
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
            ReplayPolicy::default(),
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        )
        .unwrap_err();
    assert_eq!(err.index, 1);
    assert!(err.message.contains("ok, error differ"), "{}", err.message);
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
            "note": "Bearer eyJhbGciOiJIUzI1NiJ9xyz",
            "list": ["sk-ant-api03-ZZZZZZZZZZZZZZZZZZZZ", "fine"]
        }),
        confirmed: false,
        result: json!({ "ok": false, "headers": { "Authorization": "Bearer t" } }),
    };
    let line = to_line(&event);
    // Real keys are long; the patterns need that length, so a short name
    // such as sk_plate is never taken for one (see redaction_keeps_what_replay_needs).
    for secret in [
        "abc123",
        "12345678",
        "eyJhbGciOiJIUzI1NiJ9xyz",
        "sk-ant-api03",
        "Bearer t",
    ] {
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
fn every_session_gets_a_file_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let agent = dir.path().join("logs/agent");
    let name = |session: &str| {
        let log = FileActionLog::create(dir.path(), session);
        assert_eq!(log.path().parent().unwrap(), agent);
        log.path()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned()
    };
    // No traversal, and no two names in one file.
    assert!(!name("../../etc/passwd").contains('/'));
    assert_ne!(name("a/b"), name("a-b"));
    assert_ne!(name("Sitzung ä"), name("Sitzung ö"));
    // A long name is cut and tagged with a hash, and still writable.
    let long = "x".repeat(400);
    let mut log = FileActionLog::create(dir.path(), &long);
    assert!(log.path().file_name().unwrap().len() < 120);
    log.record(&Event::Reject {
        at: at(1),
        by: Actor::User,
    });
    assert!(log.last_error.is_none(), "{:?}", log.last_error);
    // A name already taken gets a file of its own.
    let first = FileActionLog::create(dir.path(), &long);
    assert_ne!(first.path(), log.path());
}

/// After a crash in the middle of a line, the next write cuts the torn
/// tail first, so the log stays readable.
#[test]
fn a_torn_tail_is_cut_before_the_next_write() {
    let dir = tempfile::tempdir().unwrap();
    let mut log = FileActionLog::create(dir.path(), "s");
    log.record(&Event::Reject {
        at: at(1),
        by: Actor::User,
    });
    let path = log.path().to_path_buf();
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str("{\"schema_version\":1,\"event\":\"rej");
    std::fs::write(&path, text).unwrap();

    let mut again = FileActionLog::open(&path);
    again.record(&Event::Reject {
        at: at(2),
        by: Actor::User,
    });
    let events = again.read().unwrap();
    assert_eq!(
        events,
        [
            Event::Reject {
                at: at(1),
                by: Actor::User
            },
            Event::Reject {
                at: at(2),
                by: Actor::User
            },
        ]
    );
}

/// Redaction never touches what a replay needs: a parameter whose name
/// starts like a key prefix replays from the file.
#[test]
fn redaction_keeps_what_replay_needs() {
    let dir = tempfile::tempdir().unwrap();
    let mut file = FileActionLog::create(dir.path(), "s");
    let mut path = start();
    let input = param("sk_plate", "3 mm");
    let t = at(1);
    let envelope = path.hand(
        Request {
            tool: "set_parameter",
            input: &input,
            confirmation: None,
            at: &t,
        },
        "Skid plate",
        128,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut file,
        },
    );
    assert!(envelope.ok);
    let events = file.read().unwrap();
    let mut replayed = start();
    replayed
        .replay(
            &events,
            ReplayPolicy::default(),
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        )
        .unwrap();
    assert_eq!(replayed.transactions().state(), path.transactions().state());
}

/// NF-13: secrets in other key spellings, inside longer strings, in error
/// messages that quote an input, and in labels never reach the file.
#[test]
fn secrets_are_found_wherever_they_hide() {
    let token = "ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut path = start();
    let mut log = MemoryLog::default();
    // A model pastes a key as a parameter name: refused, and the error
    // message quotes it.
    let input = json!({ "name": token, "value": "3 mm" });
    let t = at(1);
    let label = format!("set with {token}");
    path.hand(
        Request {
            tool: "set_parameter",
            input: &input,
            confirmation: None,
            at: &t,
        },
        &label,
        128,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut log,
        },
    );
    let line = to_line(&log.events[0]);
    assert!(!line.contains(token), "{line}");
    assert!(
        line.contains("is not an id") || line.contains(REDACTED),
        "{line}"
    );

    let event = Event::Call {
        at: at(2),
        actor: Actor::McpClient,
        phase: None,
        read_outside_text: false,
        tool: "set_parameter@1".into(),
        input: json!({
            "x-api-key": "k1", "access-code": "k2", "accesscode": "k3", "pw": "k4",
            "note": "use bearer eyJhbGciOiJIUzI1NiJ9.payload now",
            "text": "the key sk-ant-api03-AAAAAAAAAAAAAAAAAAAA was pasted",
            "plain": "load bearer plate", "id": "sk_plate"
        }),
        confirmed: false,
        result: json!({ "ok": false }),
    };
    let line = to_line(&event);
    for secret in [
        "\"k1\"",
        "\"k2\"",
        "\"k3\"",
        "\"k4\"",
        "eyJhbGciOiJIUzI1NiJ9",
        "sk-ant-api03",
    ] {
        assert!(!line.contains(secret), "{secret} in {line}");
    }
    assert!(line.contains("load bearer plate"), "{line}");
    assert!(line.contains("\"sk_plate\""), "{line}");
    assert!(line.contains("the key [redacted] was pasted"), "{line}");
}

/// NF-13: a key at the end of a sentence, or joined to a word by a period,
/// is still a key. The period that ends the sentence stays.
#[test]
fn a_period_beside_a_secret_does_not_hide_it() {
    let key = "sk-ant-api03-AAAAAAAAAAAAAAAAAAAA";
    assert_eq!(redact_text(&format!("It is {key}.")), "It is [redacted].");
    assert_eq!(redact_text(&format!("key.{key}...")), "[redacted]...");
    assert_eq!(
        redact_text("Bearer eyJhbGciOiJIUzI1NiJ9.payload."),
        "Bearer [redacted]."
    );
    for plain in ["4.4 mm. Done.", "load bearer plate.", "see plate.sk_top."] {
        assert_eq!(redact_text(plain), plain);
    }
}

/// A call whose input held a secret cannot be replayed exactly: replay
/// says so instead of running it with the placeholder.
#[test]
fn a_redacted_input_stops_the_replay() {
    let dir = tempfile::tempdir().unwrap();
    let mut file = FileActionLog::create(dir.path(), "s");
    let mut path = start();
    let input = json!({ "name": "note", "value": "3 mm", "intent": "key sk-ant-api03-AAAAAAAAAAAAAAAAAAAA" });
    let t = at(1);
    path.hand(
        Request {
            tool: "set_parameter",
            input: &input,
            confirmation: None,
            at: &t,
        },
        "Note",
        128,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut file,
        },
    );
    let err = start()
        .replay(
            &file.read().unwrap(),
            ReplayPolicy::default(),
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        )
        .unwrap_err();
    assert_eq!(err.index, 0);
    assert!(err.message.contains("held a secret"), "{}", err.message);
}

/// A replay compares the whole result, measurements included.
#[test]
fn a_changed_measurement_is_a_divergence() {
    let mut memory = MemoryLog::default();
    session(&mut start(), &mut memory);
    let mut events = memory.events.clone();
    if let Event::Edit { result, .. } = &mut events[0] {
        result["measure"]["value_resolved"] = json!(6.0);
    }
    let err = start()
        .replay(
            &events,
            ReplayPolicy::default(),
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        )
        .unwrap_err();
    assert_eq!(err.index, 0);
    assert!(err.message.contains("measure"), "{}", err.message);
}

/// A logged confirmation is not the user's click: replay repeats it only
/// when told to. Outside actions are not repeated unless asked.
#[test]
fn replay_repeats_clicks_and_exports_only_when_asked() {
    let mut log = MemoryLog::default();
    let mut path = start();
    let tainted = Context {
        read_outside_text: true,
        ..Context::agent(Phase::Act)
    };
    path.begin(&tainted, 128, &at(1), &mut log).unwrap();
    let export = json!({ "part": "motor_mount", "format": "stl" });
    let checked = path.registry().check(&tainted, "export", &export).unwrap();
    let click = acw_tools::Confirmation::user_clicked(&checked);
    let t = at(2);
    path.call(
        &tainted,
        Request {
            tool: "export",
            input: &export,
            confirmation: Some(&click),
            at: &t,
        },
        &mut log,
    );
    path.reject(&Context::user(), &at(3), &mut log).unwrap();

    let replay = |policy: ReplayPolicy| {
        let mut again = MemoryLog::default();
        let result = start().replay(
            &log.events,
            policy,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut again,
            },
        );
        (result, again.events)
    };
    let (refused, _) = replay(ReplayPolicy::default());
    let err = refused.unwrap_err();
    assert_eq!(err.index, 1);
    assert!(
        err.message.contains("the user confirmed this call"),
        "{}",
        err.message
    );

    let trust = ReplayPolicy {
        trust_confirmations: true,
        run_io: false,
    };
    let (skipped, events) = replay(trust);
    skipped.unwrap();
    assert_eq!(events, log.events);

    let (rerun, events) = replay(ReplayPolicy {
        trust_confirmations: true,
        run_io: true,
    });
    rerun.unwrap();
    assert_eq!(events, log.events);
}

/// F-305: what a reply cost is in the log. It names no secret, a replay
/// spends nothing, and the replayed session's log keeps it.
#[test]
fn a_replys_cost_is_kept_and_changes_no_model() {
    let mut log = MemoryLog::default();
    let mut path = start();
    session(&mut path, &mut log);
    let used = Event::Usage {
        at: at(59),
        provider: "anthropic".into(),
        model: "claude-sonnet-5-5".into(),
        input_tokens: 1200,
        cache_read_tokens: 1000,
        cache_write_tokens: 0,
        output_tokens: 300,
        cost_usd: Some(0.0035),
    };
    log.record(&used);
    let line = to_line(&used);
    assert_eq!(from_lines(&line).unwrap(), std::slice::from_ref(&used));
    // A log from before the cache was counted reads as one that used none.
    assert!(!line.contains("cache_write_tokens"), "{line}");
    let before = line.replace("\"cache_read_tokens\":1000,", "");
    assert!(matches!(
        from_lines(&before).unwrap()[..],
        [Event::Usage {
            input_tokens: 1200,
            cache_read_tokens: 0,
            ..
        }]
    ));

    let mut replayed = start();
    let mut again = MemoryLog::default();
    replayed
        .replay(
            &log.events,
            ReplayPolicy::default(),
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut again,
            },
        )
        .unwrap();
    assert_eq!(replayed.transactions().state(), path.transactions().state());
    assert_eq!(again.events.last(), Some(&used));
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
            ReplayPolicy::default(),
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut again,
            },
        )
        .unwrap();
    assert_eq!(again.events, log.events);
}

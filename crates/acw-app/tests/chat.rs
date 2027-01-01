//! The assistant panel's conversation through Tauri IPC, on Tauri's mock
//! runtime, with a scripted model (F-200, F-309).

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use acw_app::startup::StartClock;
use acw_app::{Options, Shell};
use acw_gateway::GatewayError;
use acw_gateway::testing::{Script, Scripted};
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Listener, WebviewWindow, WebviewWindowBuilder};

struct Session {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    patches: mpsc::Receiver<Value>,
    pieces: mpsc::Receiver<Value>,
    _dir: tempfile::TempDir,
}

/// The app with `model`, and a new project open.
fn session(model: Option<Arc<Scripted>>) -> Session {
    let mut shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
    shell.provider = model.map(|m| m as Arc<dyn acw_gateway::Provider>);
    let app = acw_app::builder(mock_builder(), shell)
        .build(mock_context(noop_assets()))
        .unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let patches = listen(&app, "state:patch");
    let pieces = listen(&app, "agent:stream");
    let dir = tempfile::TempDir::new().unwrap();
    let folder = dir.path().join("gearbox");
    let session = Session {
        app,
        window,
        patches,
        pieces,
        _dir: dir,
    };
    session
        .invoke(
            "project_create",
            json!({ "folder": folder.to_str().unwrap() }),
        )
        .unwrap();
    session.next_patch();
    session
}

fn listen(app: &App<MockRuntime>, event: &str) -> mpsc::Receiver<Value> {
    let (tx, rx) = mpsc::channel();
    app.listen(event, move |event| {
        let _ = tx.send(serde_json::from_str(event.payload()).unwrap());
    });
    rx
}

impl Session {
    /// Calls `cmd` with `args` as the UI sends them (ui/src/lib/core/types.ts).
    fn invoke(&self, cmd: &str, args: Value) -> Result<Value, Value> {
        let request = InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: if cfg!(windows) {
                "http://tauri.localhost"
            } else {
                "tauri://localhost"
            }
            .parse()
            .unwrap(),
            body: InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };
        get_ipc_response(&self.window, request).map(|body| body.deserialize().unwrap())
    }

    fn next_patch(&self) -> Value {
        self.patches.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    /// The next patch that carries the chat slice.
    fn next_chat(&self) -> Value {
        loop {
            let patch = self.next_patch();
            if !patch["set"]["chat"].is_null() {
                return patch["set"]["chat"].clone();
            }
        }
    }

    fn next_piece(&self) -> Value {
        self.pieces.recv_timeout(Duration::from_secs(5)).unwrap()
    }
}

#[test]
fn a_reply_streams_in_pieces_and_ends_in_the_conversation() {
    let model = Arc::new(Scripted::new(
        "scripted model",
        [
            Script::reply(&["The plate ", "is 4 mm ", "thick."]),
            Script::reply(&["Because."]),
        ],
    ));
    let s = session(Some(Arc::clone(&model)));
    let opened = s.invoke("project_snapshot", json!({})).unwrap();
    assert_eq!(opened["slices"]["chat"]["model"], "scripted model");
    assert_eq!(opened["slices"]["chat"]["messages"], json!([]));

    s.invoke("chat_send", json!({ "text": "How thick is the plate?" }))
        .unwrap();
    let started = s.next_chat();
    let turn = started["turn"].as_u64().unwrap();
    assert_eq!(started["messages"][0]["role"], "user");
    assert_eq!(started["messages"][0]["text"], "How thick is the plate?");
    assert_eq!(started["messages"][1]["id"], turn);
    assert_eq!(started["messages"][1]["state"], "streaming");

    let mut pieces: Vec<Value> = (0..3).map(|_| s.next_piece()).collect();
    // Tauri's listeners can hand on an event that came in while another
    // thread emitted after the one that follows it; `seq` gives the order.
    pieces.sort_by_key(|p| p["seq"].as_u64());
    assert_eq!(
        pieces,
        [
            json!({ "turn": turn, "seq": 0, "text": "The plate ", "thinking": false }),
            json!({ "turn": turn, "seq": 1, "text": "is 4 mm ", "thinking": false }),
            json!({ "turn": turn, "seq": 2, "text": "thick.", "thinking": false }),
        ]
    );
    let ended = s.next_chat();
    assert!(ended["turn"].is_null());
    assert_eq!(ended["messages"][1]["state"], "done");
    assert_eq!(ended["messages"][1]["text"], "The plate is 4 mm thick.");

    // The second message carries the conversation so far.
    s.invoke("chat_send", json!({ "text": "Why?" })).unwrap();
    s.next_chat();
    let ended = s.next_chat();
    assert_eq!(ended["messages"][3]["text"], "Because.");
    let asked = model.requests();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[1].messages.len(), 3);
}

/// NF-05: the window hears of a step before the step is written to the
/// conversation's file, so a slow disk holds up nothing the user sees. The
/// list of conversations follows in a patch of its own.
#[test]
fn the_window_does_not_wait_until_the_conversation_is_written() {
    let model = Arc::new(Scripted::new("scripted model", [Script::reply(&["Yes."])]));
    let s = session(Some(model));
    s.invoke("chat_send", json!({ "text": "Is it there?" }))
        .unwrap();
    let mut patches = Vec::new();
    while patches.len() < 3 {
        patches.push(s.next_patch());
    }
    // Tauri's listeners can hand on an event late; the revision has the order.
    patches.sort_by_key(|p| p["revision"].as_u64());
    let [asked, kept, ended] = &patches[..] else {
        unreachable!("three patches")
    };
    assert_eq!(asked["set"]["chat"]["messages"][0]["text"], "Is it there?");
    assert!(asked["set"]["chats"].is_null(), "{asked}");
    assert_eq!(kept["set"]["chats"]["items"][0]["first"], "Is it there?");
    assert!(kept["set"]["chat"].is_null(), "{kept}");
    assert_eq!(ended["set"]["chat"]["messages"][1]["text"], "Yes.");
}

/// The conversation is there when the project opens again, the model gets
/// it, and a new one sends the model none of it; the user goes back to the
/// first (D-11).
#[test]
fn a_conversation_outlives_its_project_and_a_new_one_starts_empty() {
    let model = Arc::new(Scripted::new(
        "scripted model",
        [
            Script::reply(&["It is 4.4 mm wide."]),
            Script::reply(&["For the heat insert."]),
            Script::reply(&["A 608."]),
        ],
    ));
    let s = session(Some(Arc::clone(&model)));
    let folder = s._dir.path().join("gearbox");
    let slices = || s.invoke("project_snapshot", json!({})).unwrap()["slices"].clone();
    let ask = |text: &str| {
        s.invoke("chat_send", json!({ "text": text })).unwrap();
        while !s.next_chat()["turn"].is_null() {}
    };
    let empty = json!({ "items": [], "current": null, "save_error": null, "foreign": false });
    assert_eq!(slices()["chats"], empty);

    ask("How wide is that hole?");
    let first = slices()["chats"]["current"].clone();
    assert_eq!(slices()["chats"]["items"][0]["id"], first);
    assert_eq!(
        slices()["chats"]["items"][0]["first"],
        "How wide is that hole?"
    );

    s.invoke("project_close", json!({})).unwrap();
    assert_eq!(slices()["chat"]["messages"], json!([]));
    assert_eq!(slices()["chats"], empty);
    s.invoke(
        "project_open",
        json!({ "folder": folder.to_str().unwrap() }),
    )
    .unwrap();
    let opened = slices();
    assert_eq!(opened["chats"]["current"], first);
    assert_eq!(opened["chat"]["messages"][1]["text"], "It is 4.4 mm wide.");
    // The answer that follows knows it.
    while s.patches.try_recv().is_ok() {}
    ask("Why?");
    assert_eq!(model.requests()[1].messages.len(), 3);

    s.invoke("chat_new", json!({ "drop_unsaved": false }))
        .unwrap();
    assert_eq!(slices()["chat"]["messages"], json!([]));
    assert_eq!(slices()["chats"]["current"], Value::Null);
    while s.patches.try_recv().is_ok() {}
    ask("Which bearing fits an 8 mm shaft?");
    assert_eq!(model.requests()[2].messages.len(), 1);
    assert_eq!(slices()["chats"]["items"].as_array().unwrap().len(), 2);

    s.invoke("chat_open", json!({ "id": first, "drop_unsaved": false }))
        .unwrap();
    assert_eq!(
        slices()["chat"]["messages"][3]["text"],
        "For the heat insert."
    );
    let unknown = s.invoke(
        "chat_open",
        json!({ "id": "../../project", "drop_unsaved": false }),
    );
    assert_eq!(unknown.unwrap_err()["code"], "no_chat");
    assert_eq!(slices()["chats"]["current"], first);
}

/// A thinking model says so before its text, and the reply says it
/// thought: a reply its reasoning cut off with no text can say why
/// (F-302, F-309).
#[test]
fn a_thinking_reply_says_so_first_and_a_cut_off_one_says_it_thought() {
    let model = Arc::new(Scripted::new(
        "thinking model",
        [
            Script::reply(&["Four."]).thinking(),
            Script::reply(&[]).thinking().cut_off(),
        ],
    ));
    let s = session(Some(Arc::clone(&model)));
    let opened = s.invoke("project_snapshot", json!({})).unwrap();
    assert_eq!(
        opened["slices"]["chat"]["abilities"],
        json!({ "images": true, "tools": true, "thinking": false })
    );
    s.invoke("chat_send", json!({ "text": "How thick?" }))
        .unwrap();
    let turn = s.next_chat()["turn"].as_u64().unwrap();
    let mut pieces: Vec<Value> = (0..2).map(|_| s.next_piece()).collect();
    pieces.sort_by_key(|p| p["seq"].as_u64());
    assert_eq!(
        pieces,
        [
            json!({ "turn": turn, "seq": 0, "text": "", "thinking": true }),
            json!({ "turn": turn, "seq": 1, "text": "Four.", "thinking": false }),
        ]
    );
    let ended = s.next_chat();
    assert_eq!(ended["messages"][1]["text"], "Four.");
    assert_eq!(ended["messages"][1]["thought"], true);

    s.invoke("chat_send", json!({ "text": "Why?" })).unwrap();
    s.next_chat();
    let ended = s.next_chat();
    assert_eq!(ended["messages"][3]["state"], "cut_off");
    assert_eq!(ended["messages"][3]["text"], "");
    assert_eq!(ended["messages"][3]["thought"], true);
}

/// The model reads the project through the tools of its phase, the calls
/// land in the action log, and the reply that follows gets their results
/// (F-202, F-203, F-213).
#[test]
fn a_reply_calls_a_tool_and_the_turn_goes_on_with_its_result() {
    let model = Arc::new(Scripted::new(
        "scripted model",
        [
            Script::reply(&["Let me look."])
                .calling("get_model_summary", json!({ "detail": "outline" }))
                .calling("set_parameter", json!({ "name": "x", "value": "1 mm" })),
            Script::reply(&["The project has no parts yet."]),
        ],
    ));
    let s = session(Some(Arc::clone(&model)));
    s.invoke("chat_send", json!({ "text": "What is in the project?" }))
        .unwrap();
    let started = s.next_chat();
    let first = started["turn"].as_u64().unwrap();
    // The first reply ends, its calls run, and the next one streams. The
    // window hears which tools run, since that can take a minute.
    let mut pieces: Vec<Value> = (0..2).map(|_| s.next_piece()).collect();
    pieces.sort_by_key(|p| p["seq"].as_u64());
    assert_eq!(pieces[0]["text"], "Let me look.");
    assert_eq!(
        pieces[1],
        json!({ "turn": first, "seq": 1, "text": "", "thinking": false,
                "tools": ["get_model_summary", "set_parameter"] })
    );
    let next = s.next_chat();
    let second = next["turn"].as_u64().unwrap();
    assert!(second > first);
    assert_eq!(next["messages"][1]["state"], "done");
    let calls = &next["messages"][1]["calls"];
    assert_eq!(calls[0]["tool"], "get_model_summary");
    assert_eq!(calls[0]["state"], "ok");
    // Clarify offers no tool that changes the model: the gate refuses it.
    assert_eq!(calls[1]["tool"], "set_parameter");
    assert_eq!(calls[1]["state"], "failed");
    assert_eq!(calls[1]["code"], "DENIED");
    assert_eq!(next["messages"][2]["state"], "streaming");
    let ended = s.next_chat();
    assert!(ended["turn"].is_null());
    assert_eq!(
        ended["messages"][2]["text"],
        "The project has no parts yet."
    );

    let asked = model.requests();
    assert_eq!(asked.len(), 2);
    let offered: Vec<&str> = asked[0].tools.iter().map(|t| t.name.as_str()).collect();
    assert!(offered.contains(&"get_model_summary"), "{offered:?}");
    assert!(!offered.contains(&"set_parameter"), "{offered:?}");
    let last = asked[1].messages.last().unwrap();
    let results: Vec<(&str, bool)> = last
        .parts
        .iter()
        .filter_map(|p| match p {
            acw_gateway::Part::ToolResult(r) => Some((r.call_id.as_str(), r.is_error)),
            _ => None,
        })
        .collect();
    assert_eq!(results, [("call-1", false), ("call-2", true)]);

    // Both calls are in the session's action log, with the agent's phase.
    let logs = s._dir.path().join("gearbox/logs/agent");
    let log: String = std::fs::read_dir(&logs)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|path| path.is_file())
        .map(|path| std::fs::read_to_string(path).unwrap())
        .collect();
    assert!(log.contains("\"get_model_summary@1\""), "{log}");
    assert!(log.contains("\"set_parameter@1\""), "{log}");
    assert!(log.contains("\"clarify\""), "{log}");
    // The turn opened the staged workspace and, staging nothing, closed it.
    let kinds: Vec<String> = log
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter_map(|event| event["event"].as_str().map(str::to_string))
        .collect();
    // F-305: each reply's tokens and cost are in it too.
    assert_eq!(
        kinds,
        ["begin", "usage", "call", "call", "usage", "reject"],
        "{log}"
    );
}

/// A plan as the model submits it with `submit_plan`. Its one assertion
/// cannot be checked in this session, which has no geometry worker to run
/// the print checks (F-504), so the build waits for the user whatever it
/// builds. [`with_mount`] gives the project the part it names.
fn plan() -> Value {
    json!({
        "summary": "A motor mount",
        "steps": ["Base plate", "Motor face with screw holes"],
        "assertions": [{ "id": "checks", "kind": "checks_pass", "part": "mount" }]
    })
}

/// The tools a request offered.
fn tools(request: &acw_gateway::ChatRequest) -> Vec<&str> {
    request.tools.iter().map(|t| t.name.as_str()).collect()
}

/// ACW-36, first "Done when": a request with missing dimensions asks; the
/// second: accepting every default leads to a plan with no more questions
/// (F-203).
#[test]
fn missing_dimensions_bring_questions_and_the_defaults_a_plan() {
    let questions = json!({ "questions": [
        { "question": "Which motor does the mount hold?", "default": "540 can", "options": ["540 can", "380 can"] },
        { "question": "How thick is the base plate?", "default": "3 mm" }
    ]});
    let again = json!({ "questions": [
        { "question": "Which screws hold the motor?", "default": "M3" }
    ]});
    let model = Arc::new(Scripted::new(
        "scripted model",
        [
            Script::reply(&["Let me look."]).calling("get_model_summary", json!({})),
            Script::reply(&["Two questions first."]).calling("ask_questions", questions),
            // The plan phase asks no more: the gate refuses a second round.
            Script::reply(&[]).calling("ask_questions", again),
            Script::reply(&["Here is the plan."]).calling("submit_plan", plan()),
        ],
    ));
    let s = session(Some(Arc::clone(&model)));
    s.invoke("chat_send", json!({ "text": "Make a motor mount." }))
        .unwrap();
    s.next_chat();
    s.next_chat();
    let asked = s.next_chat();
    assert!(asked["turn"].is_null());
    assert_eq!(asked["messages"][2]["calls"][0]["state"], "ok");
    let card = &asked["questions"];
    assert_eq!(card["reply"], asked["messages"][2]["id"]);
    assert_eq!(
        card["items"][0]["question"],
        "Which motor does the mount hold?"
    );
    assert_eq!(card["items"][0]["options"], json!(["540 can", "380 can"]));
    assert_eq!(card["items"][1]["default"], "3 mm");
    assert_eq!(card["items"][1]["options"], json!([]));

    // Answers must match the questions one to one.
    let err = s
        .invoke("chat_answer", json!({ "answers": [null] }))
        .unwrap_err();
    assert_eq!(err["code"], "answers_mismatch");

    // The user takes every default.
    s.invoke("chat_answer", json!({ "answers": [null, null] }))
        .unwrap();
    let started = s.next_chat();
    assert!(started["questions"].is_null());
    let answers = &started["messages"][3]["answers"];
    assert_eq!(answers[0]["answer"], "540 can");
    assert_eq!(answers[1]["answer"], "3 mm");
    assert_eq!(answers[1]["default"], true);
    s.next_chat();
    let planned = s.next_chat();
    assert!(planned["turn"].is_null());
    assert!(planned["questions"].is_null());
    let refused = &planned["messages"][4]["calls"][0];
    assert_eq!(refused["tool"], "ask_questions");
    assert_eq!(refused["code"], "DENIED");
    let submitted = &planned["messages"][5]["calls"][0];
    assert_eq!(submitted["tool"], "submit_plan");
    assert_eq!(submitted["state"], "ok");

    let requests = model.requests();
    assert_eq!(requests.len(), 4);
    assert!(tools(&requests[1]).contains(&"ask_questions"));
    for plan_request in &requests[2..] {
        assert!(!tools(plan_request).contains(&"ask_questions"));
        assert!(tools(plan_request).contains(&"submit_plan"));
    }
    // The answers follow the questions' result, defaults marked. They
    // start a turn, so the core's summary of the model comes first (F-307).
    let parts = &requests[2].messages.last().unwrap().parts;
    assert!(matches!(&parts[0], acw_gateway::Part::ToolResult(r) if !r.is_error));
    assert!(
        matches!(&parts[1], acw_gateway::Part::Text(t) if t.contains("\nThe model as it stood")),
        "{parts:?}"
    );
    let acw_gateway::Part::Text(text) = &parts[2] else {
        panic!("the answers go as text: {parts:?}");
    };
    assert!(text.contains("540 can (your default)"), "{text}");
    assert!(text.contains("3 mm (your default)"), "{text}");

    // No questions are left to answer.
    let err = s
        .invoke("chat_answer", json!({ "answers": [null, null] }))
        .unwrap_err();
    assert_eq!(err["code"], "no_questions");
}

/// ACW-36, first "Done when": a complete request goes straight to the plan
/// (F-203).
#[test]
fn a_complete_request_goes_straight_to_the_plan() {
    let model = Arc::new(Scripted::new(
        "scripted model",
        [Script::reply(&["Here is the plan."]).calling("submit_plan", plan())],
    ));
    let s = session(Some(Arc::clone(&model)));
    s.invoke(
        "chat_send",
        json!({ "text": "Make a 60 x 40 x 3 mm plate with four M3 holes, 5 mm from each corner." }),
    )
    .unwrap();
    s.next_chat();
    let planned = s.next_chat();
    assert!(planned["turn"].is_null());
    assert!(planned["questions"].is_null());
    assert_eq!(planned["messages"][1]["calls"][0]["tool"], "submit_plan");
    assert_eq!(planned["messages"][1]["calls"][0]["state"], "ok");
    assert_eq!(model.requests().len(), 1);
}

/// A stop during a later reply of the turn ends the turn (F-309).
#[test]
fn a_stop_ends_the_turn_while_it_goes_on_after_its_calls() {
    let model = Arc::new(Scripted::new(
        "scripted model",
        [
            Script::reply(&["Looking."]).calling("get_model_summary", json!({})),
            Script::hang(&["Still"]),
        ],
    ));
    let s = session(Some(Arc::clone(&model)));
    s.invoke("chat_send", json!({ "text": "Look." })).unwrap();
    s.next_chat();
    let next = s.next_chat();
    let second = next["turn"].as_u64().unwrap();
    // The second reply's piece comes once its task streams.
    loop {
        if s.next_piece()["turn"] == second {
            break;
        }
    }
    // The turn holds the staged workspace, so a hand edit waits (AD-16).
    let input = json!({ "name": "base_t", "value": "4 mm", "intent": "A base" });
    let snapshot = s.invoke("project_snapshot", json!({})).unwrap();
    let based_on = snapshot["slices"]["project"]["revision"].clone();
    let edit =
        json!({ "tool": "set_parameter", "input": input, "label": "Base", "based_on": based_on });
    let waited = s.invoke("edit_call", edit.clone()).unwrap();
    assert_eq!(waited["result"]["ok"], false, "{waited}");

    s.invoke("chat_stop", json!({})).unwrap();
    let stopped = s.next_chat();
    assert!(stopped["turn"].is_null());
    assert_eq!(stopped["messages"][2]["state"], "stopped");
    assert_eq!(stopped["messages"][2]["text"], "Still");
    assert_eq!(model.live(), 0, "the second reply's call was dropped");
    // Once the turn has ended, its workspace is closed and the edit goes.
    let done = s.invoke("edit_call", edit).unwrap();
    assert_eq!(done["result"]["ok"], true, "{done}");
    // The next message goes out with the whole turn behind it.
    model.push(Script::reply(&["Ok."]));
    s.invoke("chat_send", json!({ "text": "Go on." })).unwrap();
    s.next_chat();
    assert_eq!(s.next_chat()["messages"][4]["text"], "Ok.");
}

#[test]
fn a_stopped_reply_keeps_what_it_said_and_its_call_is_dropped() {
    let model = Arc::new(Scripted::new(
        "scripted model",
        [Script::hang(&["Let me think"])],
    ));
    let s = session(Some(Arc::clone(&model)));
    s.invoke("chat_send", json!({ "text": "Design a gearbox." }))
        .unwrap();
    s.next_chat();
    assert_eq!(s.next_piece()["text"], "Let me think");
    // A second message waits for the reply.
    let err = s
        .invoke("chat_send", json!({ "text": "Hello?" }))
        .unwrap_err();
    assert_eq!(err["code"], "turn_running");

    s.invoke("chat_stop", json!({})).unwrap();
    let stopped = s.next_chat();
    assert!(stopped["turn"].is_null());
    assert_eq!(stopped["messages"][1]["state"], "stopped");
    assert_eq!(stopped["messages"][1]["text"], "Let me think");
    assert_eq!(model.live(), 0, "the provider's call was dropped (F-309)");

    // The first stop is also written to the conversation's file, and the list
    // of conversations gets a patch of its own when the clock's second has
    // turned since the message (D-11).
    while s.patches.try_recv().is_ok() {}

    // Stopping again changes nothing.
    s.invoke("chat_stop", json!({})).unwrap();
    assert!(s.patches.try_recv().is_err());
}

#[test]
fn a_stop_or_a_close_right_after_the_message_ends_its_reply() {
    let model = Arc::new(Scripted::new(
        "scripted model",
        [Script::hang(&[]), Script::hang(&[])],
    ));
    let s = session(Some(Arc::clone(&model)));
    // No piece is waited for: the stop comes as soon as the message is in.
    s.invoke("chat_send", json!({ "text": "One" })).unwrap();
    s.invoke("chat_stop", json!({})).unwrap();
    assert_eq!(s.next_chat()["messages"][1]["state"], "streaming");
    let stopped = s.next_chat();
    assert!(stopped["turn"].is_null());
    assert_eq!(stopped["messages"][1]["state"], "stopped");
    assert_eq!(model.live(), 0, "the reply's call is gone or never started");

    s.invoke("chat_send", json!({ "text": "Two" })).unwrap();
    s.invoke("project_close", json!({})).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while model.live() > 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        model.live(),
        0,
        "the closed conversation's reply was dropped"
    );
    assert!(s.pieces.try_recv().is_err());
}

#[test]
fn closing_the_project_stops_the_reply_and_starts_a_new_conversation() {
    let model = Arc::new(Scripted::new("scripted model", [Script::hang(&["Hm"])]));
    let s = session(Some(Arc::clone(&model)));
    s.invoke("chat_send", json!({ "text": "Think long." }))
        .unwrap();
    s.next_chat();
    s.next_piece();
    s.invoke("project_close", json!({})).unwrap();
    let closed = s.next_chat();
    assert_eq!(closed["messages"], json!([]));
    assert!(closed["turn"].is_null());
    let deadline = Instant::now() + Duration::from_secs(5);
    while model.live() > 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(model.live(), 0, "the reply's call was dropped");
    let err = s.invoke("chat_send", json!({ "text": "Hi" })).unwrap_err();
    assert_eq!(err["code"], "no_project");
    drop(s.app);
}

#[test]
fn a_failed_reply_says_why_and_the_conversation_goes_on() {
    let model = Arc::new(Scripted::new(
        "scripted model",
        [
            Script::fail(
                &[],
                // One that waiting does not cure, unlike a busy provider.
                GatewayError::Provider {
                    status: 402,
                    message: "the credit is used up".into(),
                },
            ),
            Script::reply(&["Now it works."]),
        ],
    ));
    let s = session(Some(Arc::clone(&model)));
    s.invoke("chat_send", json!({ "text": "One" })).unwrap();
    s.next_chat();
    let failed = s.next_chat();
    assert_eq!(failed["messages"][1]["state"], "failed");
    assert_eq!(
        failed["messages"][1]["error"],
        json!({
            "code": "model_refused",
            "detail": "the model refused the request (402): the credit is used up"
        })
    );
    s.invoke("chat_send", json!({ "text": "Two" })).unwrap();
    s.next_chat();
    assert_eq!(s.next_chat()["messages"][3]["text"], "Now it works.");
    // The failed reply said nothing, so both messages went as one.
    let asked = model.requests();
    assert_eq!(asked[1].messages.len(), 1);
}

#[test]
fn without_a_model_or_a_message_nothing_is_sent() {
    let s = session(None);
    let snapshot = s.invoke("project_snapshot", json!({})).unwrap();
    assert!(snapshot["slices"]["chat"]["model"].is_null());
    let err = s.invoke("chat_send", json!({ "text": "Hi" })).unwrap_err();
    assert_eq!(err["code"], "no_model");

    let model = Arc::new(Scripted::new("scripted model", []));
    let s = session(Some(model));
    let err = s.invoke("chat_send", json!({ "text": "  " })).unwrap_err();
    assert_eq!(err["code"], "empty_message");
    let err = s
        .invoke("chat_detach_image", json!({ "id": 99 }))
        .unwrap_err();
    assert_eq!(err["code"], "no_image");
}

/// A step of the build that needs no geometry worker.
fn base() -> Value {
    json!({ "name": "base_t", "value": "3 mm", "intent": "The base plate" })
}

/// Gives the project an empty part `mount`, written as its file and opened
/// again: without a geometry worker no tool can make one.
fn with_mount(s: &Session) {
    let folder = s._dir.path().join("gearbox");
    let part = json!({ "aliases": {}, "bodies": ["main"], "features": [],
                       "part": "mount", "schema_version": 1 });
    std::fs::write(
        folder.join(acw_store::layout::part_file("mount")),
        serde_json::to_string_pretty(&part).unwrap(),
    )
    .unwrap();
    s.invoke("project_close", json!({})).unwrap();
    s.invoke(
        "project_open",
        json!({ "folder": folder.to_str().unwrap() }),
    )
    .unwrap();
    // What the window was sent so far is about opening, not the chat.
    while s.patches.recv_timeout(Duration::from_millis(200)).is_ok() {}
}

/// Sends a request whose reply submits the model's plan; answers the chat
/// slice with the plan card waiting.
fn planned(s: &Session) -> Value {
    with_mount(s);
    s.invoke("chat_send", json!({ "text": "Make a motor mount." }))
        .unwrap();
    s.next_chat();
    let planned = s.next_chat();
    assert_eq!(planned["waiting"], "approval");
    planned
}

/// F-204, F-407: the user moves a component on the plan card. The core tries
/// each edit with the component at its real size and says what does not fit,
/// by how much, and builds no edit that does not go together.
#[test]
fn an_edited_place_is_tried_before_the_plan_is_approved() {
    let bay =
        |length: u32| json!([{ "name": "bay", "from_mm": [0, -30, 0], "to_mm": [length, 30, 40] }]);
    let mut proposed = plan();
    proposed["components"] =
        json!([{ "part": "battery", "component": "gens-ace-redline-2s-5000", "space": "bay" }]);
    proposed["spaces"] = bay(200);
    let model = Arc::new(Scripted::new(
        "scripted model",
        [
            Script::reply(&["Here is the plan."]).calling("submit_plan", proposed.clone()),
            Script::reply(&["Building."]),
        ],
    ));
    let s = session(Some(model));
    let planned = planned(&s);
    let reply = planned["messages"][1]["id"].clone();

    let tried = |edited: &Value| s.invoke("plan_try", json!({ "edited": edited }));
    let fits = tried(&proposed).unwrap();
    assert_eq!([&fits["collisions"], &fits["no_room"]], [&json!([]); 2]);
    // This session has no worker to compare the battery with, and says so.
    assert_eq!(fits["not_compared"][0]["places"], json!(["battery"]));
    let mut short = proposed.clone();
    short["spaces"] = bay(120);
    let found = tried(&short).unwrap();
    assert_eq!(found["no_room"][0]["place"], "battery");
    assert_eq!(found["no_room"][0]["too_long"][0]["needs_mm"], 139.0);
    assert_eq!(found["no_room"][0]["too_long"][0]["has_mm"], 120.0);
    // Half a value, a room that is not there, and a component nobody has.
    for (at, value) in [
        ("at_mm", json!([{ "expr": "nope / 2" }, 0, 0])),
        ("space", json!("cellar")),
        ("component", json!("user-none")),
    ] {
        let mut wrong = proposed.clone();
        wrong["components"][0][at] = value;
        let err = tried(&wrong).unwrap_err();
        assert_eq!(err["code"], "plan_invalid", "{at}: {err}");
    }

    let approve =
        |edited: &Value| s.invoke("chat_approve", json!({ "plan": reply, "edited": edited }));
    let err = approve(&short).unwrap_err();
    assert_eq!(err["code"], "plan_invalid");
    let why = err["detail"].as_str().unwrap();
    assert!(why.contains("19 mm too long"), "{why}");
    let mut moved = proposed.clone();
    moved["components"][0]["at_mm"] = json!([10, 0, 0]);
    approve(&moved).unwrap();
    let started = s.next_chat();
    assert_eq!(started["plans"][0]["approved"], moved);
}

/// ACW-37, "Done when": the plan is a card the user approves or edits;
/// the build is measured by the core, and its change waits for the user's
/// Accept, which commits it as one undo step (F-204, F-205, AD-18).
#[test]
fn an_approved_plan_is_built_measured_and_accepted_as_one_step() {
    let model = Arc::new(Scripted::new(
        "scripted model",
        [
            Script::reply(&["Here is the plan."]).calling("submit_plan", plan()),
            Script::reply(&["Building."]).calling("set_parameter", base()),
            Script::reply(&["Built."]),
        ],
    ));
    let s = session(Some(Arc::clone(&model)));
    let planned = planned(&s);
    let card = &planned["plans"][0];
    let reply = planned["messages"][1]["id"].clone();
    assert_eq!(card["reply"], reply);
    assert_eq!(card["state"], "proposed");
    assert_eq!(card["proposed"]["summary"], "A motor mount");
    assert!(card["approved"].is_null());

    // An edit must pass submit_plan's rules, or nothing starts.
    let mut edited = plan();
    edited["assertions"] = json!([]);
    let err = s
        .invoke("chat_approve", json!({ "plan": reply, "edited": edited }))
        .unwrap_err();
    assert_eq!(err["code"], "plan_invalid");
    let err = s
        .invoke("chat_approve", json!({ "plan": 999, "edited": null }))
        .unwrap_err();
    assert_eq!(err["code"], "no_plan");

    let mut edited = plan();
    edited["summary"] = json!("A motor mount, 3 mm base");
    s.invoke("chat_approve", json!({ "plan": reply, "edited": edited }))
        .unwrap();
    let started = s.next_chat();
    assert_eq!(started["plans"][0]["state"], "building");
    assert_eq!(
        started["plans"][0]["approved"]["summary"],
        "A motor mount, 3 mm base"
    );
    assert_eq!(started["messages"][2]["approval"]["edited"], true);
    s.next_chat();
    let built = s.next_chat();
    assert!(built["turn"].is_null());
    assert_eq!(built["waiting"], "review");
    let card = &built["plans"][0];
    assert_eq!(card["state"], "review");
    assert_eq!(card["rounds"], 1);
    assert_eq!(card["ended"], built["messages"][4]["id"]);
    assert_eq!(card["verdict"]["checks"][0]["id"], "checks");
    assert_eq!(card["verdict"]["checks"][0]["status"], "unchecked");
    assert_eq!(built["messages"][4]["verdict"], card["verdict"]);

    // Act offers the propose tools, and neither asks nor plans again.
    let requests = model.requests();
    for act in &requests[1..] {
        assert!(tools(act).contains(&"set_parameter"));
        assert!(!tools(act).contains(&"submit_plan"));
        assert!(!tools(act).contains(&"ask_questions"));
    }

    // The change holds the workspace: no message and no hand edit until
    // the user decides, and the viewport still shows the saved model.
    let err = s
        .invoke("chat_send", json!({ "text": "And now?" }))
        .unwrap_err();
    assert_eq!(err["code"], "review_waiting");
    let snapshot = s.invoke("project_snapshot", json!({})).unwrap();
    assert_eq!(snapshot["slices"]["parameters"], json!([]));
    let based_on = snapshot["slices"]["project"]["revision"].clone();
    let edit =
        json!({ "tool": "set_parameter", "input": base(), "label": "Base", "based_on": based_on });
    let waited = s.invoke("edit_call", edit).unwrap();
    assert_eq!(waited["result"]["ok"], false, "{waited}");

    s.invoke(
        "chat_accept",
        json!({ "label": "Assistant: A motor mount" }),
    )
    .unwrap();
    let accepted = s.next_chat();
    assert_eq!(accepted["plans"][0]["state"], "accepted");
    assert!(accepted["waiting"].is_null());
    let snapshot = s.invoke("project_snapshot", json!({})).unwrap();
    assert_eq!(snapshot["slices"]["parameters"][0]["name"], "base_t");
    assert_eq!(
        snapshot["slices"]["history"]["undo"],
        json!(["Assistant: A motor mount"])
    );
    let err = s.invoke("chat_reject", json!({})).unwrap_err();
    assert_eq!(err["code"], "no_review");
}

/// ACW-130, "Done when" (F-901, UC-10): a brief brings a project plan on a
/// card, and nothing changes until the user accepts it, here with an edit of
/// their own. A second one is declined.
#[test]
fn a_proposed_project_plan_waits_for_the_user_and_is_their_edit() {
    let car = json!({
        "items": [{ "id": "floor" }, { "id": "motor_mount", "needs": ["floor"] }],
        "questions": [{ "id": "motor", "question": "Which motor?", "proposal": "A 3650",
                        "blocks": ["motor_mount"] }]
    });
    let wing = json!({ "items": [{ "id": "rear_wing", "needs": ["floor"] }] });
    let model = Arc::new(Scripted::new(
        "scripted model",
        [
            Script::reply(&["Here is a plan."]).calling("propose_project_plan", car),
            Script::reply(&["With a wing."]).calling("propose_project_plan", wing),
        ],
    ));
    let s = session(Some(Arc::clone(&model)));
    s.invoke("chat_send", json!({ "text": "Plan a 1:7 F1 car with me." }))
        .unwrap();
    s.next_chat();
    let proposed = s.next_chat();
    assert!(proposed["turn"].is_null());
    assert_eq!(proposed["waiting"], "project_plan");
    let card = &proposed["proposals"][0];
    assert_eq!(card["state"], "proposed");
    let before = s.invoke("project_snapshot", json!({})).unwrap();
    assert_eq!(before["slices"]["plan"]["items"], json!([]));

    let mut plan = card["plan"].clone();
    plan["questions"][0]["answer"] = json!("A 2845");
    let accept = |plan: &Value| {
        let args = json!({ "reply": card["reply"], "plan": plan, "label": "Project plan",
                           "based_on": before["slices"]["project"]["revision"] });
        s.invoke("chat_proposal_accept", args).unwrap()
    };
    // A plan that cannot be kept is an answer, and the card still waits.
    let mut circle = plan.clone();
    circle["items"][0]["needs"] = json!(["motor_mount"]);
    let refused = accept(&circle);
    assert_eq!(refused["result"]["ok"], false);
    assert_eq!(refused["result"]["error"]["code"], "INVALID_INPUT");
    assert_eq!(accept(&plan)["result"]["ok"], true);
    let kept = s.invoke("project_snapshot", json!({})).unwrap()["slices"].clone();
    assert_eq!(kept["chat"]["proposals"][0]["state"], "accepted");
    assert_eq!(kept["chat"]["proposals"][0]["edited"], true);
    assert_eq!(kept["plan"]["next"], json!(["floor"]));
    assert_eq!(kept["plan"]["questions"][0]["answer"], "A 2845");
    assert_eq!(kept["history"]["undo"], json!(["Project plan"]));

    while s.patches.recv_timeout(Duration::from_millis(200)).is_ok() {}
    s.invoke("chat_send", json!({ "text": "Add a rear wing." }))
        .unwrap();
    s.next_chat();
    let change = s.next_chat();
    let card = &change["proposals"][1];
    assert_eq!(card["plan"]["items"].as_array().unwrap().len(), 3);
    s.invoke("chat_proposal_decline", json!({ "reply": card["reply"] }))
        .unwrap();
    let after = s.invoke("project_snapshot", json!({})).unwrap()["slices"].clone();
    assert_eq!(after["chat"]["proposals"][1]["state"], "declined");
    assert_eq!(after["chat"]["waiting"], Value::Null);
    assert_eq!(after["plan"], kept["plan"]);
}

/// ACW-132 (F-212): the assistant offers to remember what the user decided.
/// Nothing is kept until the click, which is the user's own undo step, and a
/// new conversation starts with it. A second offer is declined.
#[test]
fn an_offered_decision_is_kept_with_a_click_and_known_in_a_new_conversation() {
    const M3: &str = "Always M3 screws in heat inserts";
    let offer = |decision: &str| json!({ "decision": decision, "why": "One key" });
    let model = Arc::new(Scripted::new(
        "scripted model",
        [
            Script::reply(&["Noted."]).calling("propose_decision", offer(M3)),
            Script::reply(&["From now on."]),
            Script::reply(&["Noted."]).calling("propose_decision", offer("Print all of it in PLA")),
            Script::reply(&["Fine."]),
            Script::reply(&["With M3, then."]),
        ],
    ));
    let s = session(Some(Arc::clone(&model)));
    let settled = |text: &str| {
        s.invoke("chat_send", json!({ "text": text })).unwrap();
        loop {
            let chat = s.next_chat();
            if chat["turn"].is_null() {
                while s.patches.recv_timeout(Duration::from_millis(200)).is_ok() {}
                return chat;
            }
        }
    };
    let slices = || s.invoke("project_snapshot", json!({})).unwrap()["slices"].clone();

    let offered = settled("Always M3 screws in heat inserts, please.");
    assert_eq!(offered["offers"][0]["state"], "offered");
    assert_eq!(offered["offers"][0]["decision"], M3);
    assert_eq!(offered["waiting"], Value::Null, "it holds nothing up");
    let before = slices();
    assert_eq!(before["decisions"], json!([]));

    let keep = |offer: u64| {
        s.invoke(
            "chat_offer_keep",
            json!({ "offer": offer, "label": "Decision",
                    "based_on": slices()["project"]["revision"] }),
        )
    };
    assert_eq!(keep(0).unwrap()["result"]["ok"], true);
    let kept = slices();
    assert_eq!(kept["chat"]["offers"][0]["state"], "kept");
    assert_eq!(kept["decisions"][0]["decision"], M3);
    assert_eq!(kept["decisions"][0]["own"], true);
    assert_eq!(kept["history"]["undo"], json!(["Decision"]));
    // A click that comes twice keeps it once.
    assert_eq!(keep(0).unwrap_err()["code"], "no_offer");

    settled("And everything in PLA.");
    s.invoke("chat_offer_decline", json!({ "offer": 1 }))
        .unwrap();
    let after = slices();
    assert_eq!(after["chat"]["offers"][1]["state"], "declined");
    assert_eq!(after["decisions"], kept["decisions"]);

    s.invoke("chat_new", json!({ "drop_unsaved": false }))
        .unwrap();
    while s.patches.recv_timeout(Duration::from_millis(200)).is_ok() {}
    settled("A mount with four screws.");
    let asked = model.requests();
    let first = &asked.last().unwrap().messages[0];
    let text = first.parts.iter().find_map(|part| match part {
        acw_gateway::Part::Text(text) => Some(text.as_str()),
        _ => None,
    });
    let text = text.unwrap();
    assert!(text.contains(&format!("1. {M3} (why: One key)")), "{text}");
    assert!(!text.contains("Print all of it"), "{text}");

    // Only a decision the project has can be confirmed (NF-12).
    let confirm = |decision: &str| s.invoke("decision_confirm", json!({ "decision": decision }));
    confirm(M3).unwrap();
    assert_eq!(confirm("Never M3").unwrap_err()["code"], "no_decision");
}

/// ACW-37: a rejected build keeps nothing, and the next message starts
/// afresh in Clarify (F-204, F-205).
#[test]
fn a_rejected_build_keeps_nothing() {
    let model = Arc::new(Scripted::new(
        "scripted model",
        [
            Script::reply(&["Here is the plan."]).calling("submit_plan", plan()),
            Script::reply(&[]).calling("set_parameter", base()),
            Script::reply(&["Built."]),
            Script::reply(&["Fine."]),
        ],
    ));
    let s = session(Some(Arc::clone(&model)));
    let planned = planned(&s);
    let reply = planned["messages"][1]["id"].clone();
    s.invoke("chat_approve", json!({ "plan": reply })).unwrap();
    s.next_chat();
    s.next_chat();
    assert_eq!(s.next_chat()["waiting"], "review");

    s.invoke("chat_reject", json!({})).unwrap();
    let rejected = s.next_chat();
    assert_eq!(rejected["plans"][0]["state"], "rejected");
    let snapshot = s.invoke("project_snapshot", json!({})).unwrap();
    assert_eq!(snapshot["slices"]["parameters"], json!([]));
    assert_eq!(snapshot["slices"]["history"]["undo"], json!([]));

    s.invoke("chat_send", json!({ "text": "Why?" })).unwrap();
    s.next_chat();
    assert_eq!(s.next_chat()["messages"][6]["text"], "Fine.");
    let asked = model.requests();
    let last = asked.last().unwrap();
    assert!(
        tools(last).contains(&"submit_plan"),
        "a new message plans anew"
    );
    let said: Vec<String> = last
        .messages
        .iter()
        .flat_map(|m| &m.parts)
        .filter_map(|p| match p {
            acw_gateway::Part::Text(text) => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert!(
        said.iter()
            .any(|t| t.contains("The user rejected the change")),
        "{said:?}"
    );
}

/// A plan whose build sets the base's size and then makes one mistake five
/// times, so its turn stops (F-209).
fn stuck() -> Vec<Script> {
    let wrong = json!({ "name": "rib_t", "value": "3 apples", "intent": "The rib" });
    let mut scripts = vec![
        Script::reply(&["Here is the plan."]).calling("submit_plan", plan()),
        Script::reply(&["Building."]).calling("set_parameter", base()),
    ];
    for _ in 0..5 {
        scripts.push(Script::reply(&["The rib."]).calling("set_parameter", wrong.clone()));
    }
    scripts
}

/// ACW-277, "Done when": a build that reached a limit waits with what it
/// made. The card says which limit it was and how the plan's checks stand.
/// Go on lets it come to its end, and the whole of it is one undo step
/// (F-209, F-205).
#[test]
fn a_build_at_its_limit_keeps_what_it_made_and_goes_on() {
    let model = Arc::new(Scripted::new("scripted model", stuck()));
    let s = session(Some(Arc::clone(&model)));
    let ended = |s: &Session| loop {
        let chat = s.next_chat();
        if chat["turn"].is_null() {
            break chat;
        }
    };
    let err = s.invoke("chat_go_on", json!({})).unwrap_err();
    assert_eq!(err["code"], "no_run", "nothing waits");
    let reply = planned(&s)["messages"][1]["id"].clone();
    s.invoke("chat_approve", json!({ "plan": reply })).unwrap();
    let stopped = ended(&s);
    assert_eq!(stopped["waiting"], "review");
    let card = &stopped["plans"][0];
    assert_eq!(
        [&card["state"], &card["pause"]],
        [&json!("review"), &json!("limit")]
    );
    let limit = json!({ "limit": "repeated", "allowed": 5.0, "used": 5.0 });
    assert_eq!(card["limit"], limit);
    assert_eq!(card["verdict"]["checks"][0]["id"], "checks");
    // The app asks the model nothing more before the user has decided.
    assert_eq!(model.requests().len(), 7);
    let err = s
        .invoke("chat_send", json!({ "text": "And now?" }))
        .unwrap_err();
    assert_eq!(err["code"], "review_waiting");

    let rib = json!({ "name": "rib_t", "value": "3 mm", "intent": "The rib" });
    model.push(Script::reply(&["I set it in mm."]).calling("set_parameter", rib));
    model.push(Script::reply(&["Built."]));
    s.invoke("chat_go_on", json!({})).unwrap();
    let started = s.next_chat();
    assert_eq!(started["plans"][0]["state"], "building");
    let message = started["messages"].as_array().unwrap().iter().rev();
    let message = message.into_iter().find(|m| m["role"] == "user").unwrap();
    assert_eq!(message["goes_on"], reply);
    let built = ended(&s);
    let card = &built["plans"][0];
    assert_eq!(
        [&card["state"], &card["pause"], &card["limit"]],
        [&json!("review"), &Value::Null, &Value::Null]
    );
    s.invoke("chat_accept", json!({ "label": "The mount" }))
        .unwrap();
    let slices = || s.invoke("project_snapshot", json!({})).unwrap()["slices"].clone();
    let accepted = slices();
    assert_eq!(accepted["parameters"].as_array().unwrap().len(), 2);
    assert_eq!(accepted["history"]["undo"], json!(["The mount"]));
    let revision = accepted["project"]["revision"].clone();
    s.invoke("edit_undo", json!({ "based_on": revision, "to": null }))
        .unwrap();
    assert_eq!(slices()["parameters"], json!([]));
}

/// The part built so far is kept as it is, as one undo step, and its card
/// still says that the build did not come to its end. Or nothing is kept.
#[test]
fn what_a_build_made_before_its_limit_is_kept_or_rejected() {
    for keep in [true, false] {
        let model = Arc::new(Scripted::new("scripted model", stuck()));
        let s = session(Some(model));
        let reply = planned(&s)["messages"][1]["id"].clone();
        s.invoke("chat_approve", json!({ "plan": reply })).unwrap();
        while s.next_chat()["waiting"] != "review" {}
        let slices = || s.invoke("project_snapshot", json!({})).unwrap()["slices"].clone();
        if !keep {
            s.invoke("chat_reject", json!({})).unwrap();
            let after = slices();
            assert_eq!(after["chat"]["plans"][0]["state"], "rejected");
            assert_eq!(after["parameters"], json!([]));
            assert_eq!(after["history"]["undo"], json!([]));
            continue;
        }
        s.invoke("chat_accept", json!({ "label": "The mount" }))
            .unwrap();
        let after = slices();
        let card = &after["chat"]["plans"][0];
        assert_eq!(
            [&card["state"], &card["pause"]],
            [&json!("accepted"), &json!("limit")]
        );
        assert_eq!(after["parameters"][0]["name"], "base_t");
        assert_eq!(after["history"]["undo"], json!(["The mount"]));
        let revision = after["project"]["revision"].clone();
        s.invoke("edit_undo", json!({ "based_on": revision, "to": null }))
            .unwrap();
        assert_eq!(slices()["parameters"], json!([]));
    }
}

/// ACW-40, "Done when": a turn past one of its limits stops cleanly with
/// a message; the calls beyond it do not run (F-209).
#[test]
fn a_turn_past_its_tool_call_limit_stops_with_a_message() {
    let model = Arc::new(Scripted::new(
        "scripted model",
        [Script::reply(&["Looking twice."])
            .calling("get_model_summary", json!({}))
            .calling("get_model_summary", json!({}))],
    ));
    let s = session(Some(Arc::clone(&model)));
    let limits = json!({ "tool_calls": 1, "minutes": 15, "tokens": 1_000_000, "cost_usd": 2.0 });
    // The app in these tests may have no settings folder: the limits hold
    // all the same.
    let _ = s.invoke("limits_set", json!({ "limits": limits }));
    assert_eq!(s.next_chat()["limits"], limits);

    s.invoke("chat_send", json!({ "text": "Look." })).unwrap();
    s.next_chat();
    let ended = s.next_chat();
    assert!(ended["turn"].is_null(), "{ended}");
    let reply = &ended["messages"][1];
    assert_eq!(reply["state"], "limit");
    assert_eq!(
        reply["limit"],
        json!({ "limit": "tool_calls", "allowed": 1.0, "used": 1.0 })
    );
    assert_eq!(model.requests().len(), 1, "no reply after the limit");
    // The next message starts a turn of its own.
    model.push(Script::reply(&["Ok."]));
    s.invoke("chat_send", json!({ "text": "Go on." })).unwrap();
    s.next_chat();
    assert_eq!(s.next_chat()["messages"][3]["text"], "Ok.");
}

/// ACW-193, "Done when": the card says before the approval that the plan
/// needs more than the limits per request; approved, a build of 80 tool
/// calls runs to Verify on the default settings (F-209).
#[test]
fn a_plan_beyond_the_limits_says_so_and_builds_once_approved() {
    let mut large = plan();
    large["call_count"] = json!(80);
    let build = (1..=80).map(|n| {
        let size = json!({ "name": format!("size_{n}"), "value": "3 mm", "intent": "A size" });
        Script::reply(&["Next."]).calling("set_parameter", size)
    });
    let replies = std::iter::once(Script::reply(&["The plan."]).calling("submit_plan", large))
        .chain(build)
        .chain([Script::reply(&["Built."])]);
    let model = Arc::new(Scripted::new("scripted model", replies));
    let s = session(Some(Arc::clone(&model)));
    let planned = planned(&s);
    assert_eq!(planned["limits"]["tool_calls"], 50);
    let raises = json!({ "calls": 80, "tool_calls": 120, "tokens": 5_200_000 });
    assert_eq!(planned["plans"][0]["raises"], raises);
    // A user who allows more calls is told of the tokens alone.
    let limits = json!({ "tool_calls": 200, "minutes": 15, "tokens": 1_000_000, "cost_usd": 2.0 });
    let _ = s.invoke("limits_set", json!({ "limits": limits }));
    let raises = json!({ "calls": 80, "tool_calls": null, "tokens": 5_200_000 });
    assert_eq!(s.next_chat()["plans"][0]["raises"], raises);
    let limits = json!({ "tool_calls": 50, "minutes": 15, "tokens": 1_000_000, "cost_usd": 2.0 });
    let _ = s.invoke("limits_set", json!({ "limits": limits }));
    s.next_chat();

    let reply = planned["messages"][1]["id"].clone();
    s.invoke("chat_approve", json!({ "plan": reply, "edited": null }))
        .unwrap();
    let started = s.next_chat();
    assert_eq!(started["plans"][0]["state"], "building");
    assert!(started["plans"][0]["raises"].is_null());
    let ended = loop {
        let chat = s.next_chat();
        if chat["turn"].is_null() {
            break chat;
        }
    };
    assert_eq!(ended["plans"][0]["state"], "review", "{ended}");
    assert_eq!(ended["waiting"], "review");
    assert_eq!(model.requests().len(), 82);
    // The user's own limits stay as they were.
    assert_eq!(ended["limits"], limits);
}

/// A limit outside its range is refused, and the limits stay as they were.
#[test]
fn a_limit_outside_its_range_is_refused() {
    let s = session(None);
    let wrong = json!({ "tool_calls": 50, "minutes": 0, "tokens": 1_000_000, "cost_usd": 2.0 });
    let err = s
        .invoke("limits_set", json!({ "limits": wrong }))
        .unwrap_err();
    assert_eq!(err["code"], "limits_invalid");
    let snapshot = s.invoke("project_snapshot", json!({})).unwrap();
    assert_eq!(snapshot["slices"]["chat"]["limits"]["minutes"], 15);
}

/// F-305: the window sets a price and a budget through the core, which
/// checks them. The costs slice shows both.
#[test]
fn the_window_sets_a_price_and_a_budget() {
    let s = session(None);
    let costs = |s: &Session| {
        let snapshot = s.invoke("project_snapshot", json!({})).unwrap();
        snapshot["slices"]["costs"]["providers"][1].clone()
    };
    let before = costs(&s);
    assert_eq!(before["provider"], "anthropic");
    assert_eq!(before["price"]["state"], "built_in");
    assert!(before["budget"].is_null());

    let model = before["price"]["model"].clone();
    let price = json!({ "input_usd_per_mtok": 1.5, "output_usd_per_mtok": 6.0 });
    let set = json!({ "provider": "anthropic", "model": model, "price": price });
    // As for the limits: without a settings folder they hold all the same.
    let _ = s.invoke("price_set", set);
    let _ = s.invoke(
        "budget_set",
        json!({ "provider": "anthropic", "usd": 20.0 }),
    );
    let set = costs(&s);
    assert_eq!(set["price"]["state"], "set");
    assert_eq!(set["price"]["output_usd_per_mtok"], 6.0);
    assert_eq!(
        set["budget"],
        json!({ "allowed_usd": 20.0, "used_usd": 0.0, "state": "ok" })
    );

    let wrong = json!({ "provider": "anthropic", "usd": 0.0 });
    let err = s.invoke("budget_set", wrong).unwrap_err();
    assert_eq!(err["code"], "budget_invalid");
    let free = json!({ "provider": "claude_code", "model": "claude-sonnet-5-5", "price": price });
    let err = s.invoke("price_set", free).unwrap_err();
    assert_eq!(err["code"], "price_invalid");
    assert_eq!(costs(&s), set);

    let back = json!({ "provider": "anthropic", "model": model, "price": null });
    let _ = s.invoke("price_set", back);
    let _ = s.invoke(
        "budget_set",
        json!({ "provider": "anthropic", "usd": null }),
    );
    assert_eq!(costs(&s), before);
}

/// Nothing waits for a click, so there is nothing to allow.
#[test]
fn a_click_with_nothing_waiting_is_refused() {
    let s = session(None);
    let err = s
        .invoke("chat_confirm", json!({ "allow": true }))
        .unwrap_err();
    assert_eq!(err["code"], "no_confirmation");
}

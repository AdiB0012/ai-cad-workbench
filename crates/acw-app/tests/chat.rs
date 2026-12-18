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
            json!({ "turn": turn, "seq": 0, "text": "The plate " }),
            json!({ "turn": turn, "seq": 1, "text": "is 4 mm " }),
            json!({ "turn": turn, "seq": 2, "text": "thick." }),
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
                GatewayError::Provider {
                    status: 429,
                    message: "rate limited".into(),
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
            "detail": "the model refused the request (429): rate limited"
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

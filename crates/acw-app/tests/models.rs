//! Picking the model, and going on with one conversation on another model,
//! through Tauri IPC on Tauri's mock runtime (F-300, UC-08). A server on
//! this computer stands in for an OpenAI-compatible one such as Ollama;
//! the cloud model is reached only as far as the egress guard.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use acw_app::commands::Bench;
use acw_app::startup::StartClock;
use acw_app::{Options, Shell};
use acw_net::Keychain;
use acw_net::keychain::testing::MemoryStore;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Listener, Manager, WebviewWindow, WebviewWindowBuilder};

const KEY: &str = "sk-ant-api03-Zq8xT4mK2pL9vR7nW3yB6cD1fG5hJ0sA";

struct Run {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    /// Every patch the window was sent, as text.
    patches: Arc<Mutex<Vec<String>>>,
    chats: mpsc::Receiver<Value>,
}

/// The app with its settings in `settings` and its keys in memory. The
/// mock runtime runs no setup, so the test starts the guard, the model and
/// the keychain as the app's setup does.
fn start(settings: &Path) -> Run {
    let shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
    let app = acw_app::builder(mock_builder(), shell)
        .build(mock_context(noop_assets()))
        .unwrap();
    let patches = Arc::new(Mutex::new(Vec::new()));
    let sink = patches.clone();
    let (tx, chats) = mpsc::channel();
    app.listen("state:patch", move |event| {
        sink.lock().unwrap().push(event.payload().to_string());
        let patch: Value = serde_json::from_str(event.payload()).unwrap();
        if !patch["set"]["chat"].is_null() {
            let _ = tx.send(patch["set"]["chat"].clone());
        }
    });
    let bench = app.state::<Bench>();
    bench.start_net(app.handle(), Some(settings.to_path_buf()));
    let keychain = Keychain::with_store(Arc::new(MemoryStore::default()));
    bench.start_models(keychain.clone());
    bench.start_keys(app.handle(), keychain);
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    Run {
        _app: app,
        window,
        patches,
        chats,
    }
}

impl Run {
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

    fn slices(&self) -> Value {
        self.invoke("project_snapshot", json!({})).unwrap()["slices"].clone()
    }

    /// Sends `text` and waits until its reply ended: the reply's message.
    fn ask(&self, text: &str) -> Value {
        while self.chats.try_recv().is_ok() {}
        self.invoke("chat_send", json!({ "text": text })).unwrap();
        loop {
            let chat = self.chats.recv_timeout(Duration::from_secs(10)).unwrap();
            let messages = chat["messages"].as_array().unwrap();
            let [.., asked, last] = messages.as_slice() else {
                continue;
            };
            if chat["turn"].is_null()
                && asked["role"] == "user"
                && asked["text"].as_str().is_some_and(|t| t.ends_with(text))
                && last["role"] == "assistant"
                && last["state"] != "streaming"
            {
                return last.clone();
            }
        }
    }

    /// Waits until the keychain answered at start.
    fn keys_known(&self) {
        let started = Instant::now();
        while self.slices()["keys"]["providers"][0]["saved"].is_null() {
            assert!(started.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// A server on this computer that answers one request with an
/// OpenAI-compatible stream that says `words`, and gives back the request's
/// body.
fn local_server(words: &'static str) -> (String, mpsc::Receiver<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://127.0.0.1:{}/v1",
        listener.local_addr().unwrap().port()
    );
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut got = Vec::new();
        let mut buf = [0u8; 8192];
        let body = loop {
            let n = socket.read(&mut buf).unwrap();
            got.extend_from_slice(&buf[..n]);
            let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") else {
                continue;
            };
            let head = String::from_utf8_lossy(&got[..end]).to_lowercase();
            let length: usize = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length:"))
                .unwrap()
                .trim()
                .parse()
                .unwrap();
            if got.len() >= end + 4 + length {
                break got[end + 4..end + 4 + length].to_vec();
            }
        };
        tx.send(serde_json::from_slice(&body).unwrap()).unwrap();
        let chunk = json!({ "choices": [{ "index": 0, "delta": { "content": words }, "finish_reason": "stop" }] });
        let stream = format!("data: {chunk}\n\ndata: [DONE]\n\n");
        let answer = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{stream}",
            stream.len()
        );
        socket.write_all(answer.as_bytes()).unwrap();
    });
    (url, rx)
}

#[test]
fn one_conversation_goes_on_with_another_model() {
    let dir = tempfile::TempDir::new().unwrap();
    let settings = dir.path().join("config");
    let run = start(&settings);
    let first = run.slices();
    assert_eq!(first["chat"]["model"], Value::Null);
    assert_eq!(
        first["models"],
        json!({
            "provider": null,
            "anthropic": { "model": "claude-opus-5-5" },
            "openai_compatible": { "base_url": "http://localhost:11434/v1", "model": "" },
            "error": null,
        })
    );
    run.keys_known();
    run.invoke(
        "project_create",
        json!({ "folder": dir.path().join("gearbox").to_str().unwrap() }),
    )
    .unwrap();

    // A local model answers the first question.
    let (local, asked) = local_server("Orange.");
    run.invoke(
        "model_set",
        json!({ "provider": "openai_compatible", "model": "qwen3:8b", "base_url": local }),
    )
    .unwrap();
    assert_eq!(run.slices()["chat"]["model"], "qwen3:8b");
    let reply = run.ask("What colour is the plate?");
    assert_eq!(
        (reply["state"].as_str(), reply["text"].as_str()),
        (Some("done"), Some("Orange."))
    );
    assert_eq!(
        asked.recv_timeout(Duration::from_secs(5)).unwrap()["model"],
        "qwen3:8b"
    );

    // The cloud model, offline: the guard keeps the request on this
    // computer, and the reply says why it failed.
    run.invoke("keys_save", json!({ "provider": "anthropic", "key": KEY }))
        .unwrap();
    run.invoke("privacy_set_local_only", json!({ "on": true }))
        .unwrap();
    run.invoke(
        "model_set",
        json!({ "provider": "anthropic", "model": "claude-sonnet-5-5", "base_url": null }),
    )
    .unwrap();
    assert_eq!(run.slices()["chat"]["model"], "claude-sonnet-5-5");
    let failed = run.ask("And the bracket?");
    assert_eq!(failed["state"], "failed");
    assert_eq!(failed["error"]["code"], "model_unreachable");
    assert!(
        failed["error"]["detail"]
            .as_str()
            .unwrap()
            .contains("api.anthropic.com is not this computer"),
        "{failed}"
    );

    // Back to the local model: it gets the whole conversation so far.
    let (local, asked) = local_server("Grey.");
    run.invoke(
        "model_set",
        json!({ "provider": "openai_compatible", "model": "qwen3:8b", "base_url": local }),
    )
    .unwrap();
    assert_eq!(run.ask("Please answer.")["text"], "Grey.");
    let request = asked.recv_timeout(Duration::from_secs(5)).unwrap();
    let said: Vec<(String, String)> = request["messages"]
        .as_array()
        .unwrap()
        .iter()
        .skip(1)
        .map(|m| {
            (
                m["role"].as_str().unwrap().to_string(),
                m["content"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        said,
        [
            ("user".to_string(), "What colour is the plate?".to_string()),
            ("assistant".to_string(), "Orange.".to_string()),
            // The failed reply said nothing, so the two questions go as one.
            (
                "user".to_string(),
                "And the bracket?\n\nPlease answer.".to_string()
            ),
        ]
    );

    let slices = run.slices();
    assert_eq!(slices["models"]["provider"], "openai_compatible");
    assert_eq!(slices["models"]["anthropic"]["model"], "claude-sonnet-5-5");
    let log: Vec<(String, String, bool)> = slices["privacy"]["connections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["purpose"].as_str().unwrap().to_string(),
                c["host"].as_str().unwrap().to_string(),
                c["allowed"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        log,
        [
            ("openai_compatible".into(), "127.0.0.1".into(), true),
            ("anthropic".into(), "api.anthropic.com".into(), false),
            ("openai_compatible".into(), "127.0.0.1".into(), true),
        ]
    );

    // NF-13: the key reached neither the window nor the settings file.
    let file = std::fs::read_to_string(settings.join("settings.json")).unwrap();
    assert!(
        file.contains("\"provider\": \"openai_compatible\""),
        "{file}"
    );
    assert!(!file.contains(KEY));
    assert!(!run.patches.lock().unwrap().iter().any(|p| p.contains(KEY)));
}

#[test]
fn the_picked_model_is_connected_again_at_the_next_start() {
    let dir = tempfile::TempDir::new().unwrap();
    let settings = dir.path().join("config");
    {
        let run = start(&settings);
        run.invoke(
            "model_set",
            json!({ "provider": "anthropic", "model": "claude-haiku-5-5", "base_url": null }),
        )
        .unwrap();
    }
    let run = start(&settings);
    let slices = run.slices();
    assert_eq!(slices["chat"]["model"], "claude-haiku-5-5");
    assert_eq!(slices["models"]["provider"], "anthropic");
}

#[test]
fn a_pick_that_cannot_work_is_refused_and_changes_nothing() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = start(&dir.path().join("config"));
    let before = run.slices();
    for args in [
        json!({ "provider": "ollama", "model": "qwen3:8b", "base_url": null }),
        json!({ "provider": "openai_compatible", "model": "qwen3:8b", "base_url": "localhost:11434" }),
        json!({ "provider": "openai_compatible", "model": "", "base_url": "http://localhost:11434/v1" }),
    ] {
        let refused = run.invoke("model_set", args.clone()).unwrap_err();
        assert_eq!(refused["code"], "model_invalid", "{args}");
    }
    assert_eq!(run.slices()["models"], before["models"]);
    assert_eq!(run.slices()["chat"]["model"], Value::Null);
}

//! Local-only mode through Tauri IPC, on Tauri's mock runtime (F-304,
//! NF-17).

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use acw_app::commands::Bench;
use acw_app::startup::StartClock;
use acw_app::{Options, Shell};
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Listener, Manager, WebviewWindow, WebviewWindowBuilder};

/// The app with its settings in `settings`. The mock runtime runs no
/// setup, so the test starts the guard as the app's setup does, from the
/// given folder in place of the app's config folder.
fn app(settings: &Path) -> (App<MockRuntime>, WebviewWindow<MockRuntime>) {
    app_in(Some(settings))
}

/// The app with its settings in `settings`, or with no settings folder.
fn app_in(settings: Option<&Path>) -> (App<MockRuntime>, WebviewWindow<MockRuntime>) {
    let shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
    let app = acw_app::builder(mock_builder(), shell)
        .build(mock_context(noop_assets()))
        .unwrap();
    app.state::<Bench>()
        .start_net(app.handle(), settings.map(Path::to_path_buf));
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    (app, window)
}

fn invoke(window: &WebviewWindow<MockRuntime>, cmd: &str, args: Value) -> Result<Value, Value> {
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
    get_ipc_response(window, request).map(|body| body.deserialize().unwrap())
}

fn privacy(window: &WebviewWindow<MockRuntime>) -> Value {
    invoke(window, "project_snapshot", json!({})).unwrap()["slices"]["privacy"].clone()
}

#[test]
fn local_only_mode_is_switched_kept_and_back_at_the_next_start() {
    let dir = tempfile::TempDir::new().unwrap();
    let settings = dir.path().join("config");
    {
        let (app, window) = app(&settings);
        assert_eq!(
            privacy(&window),
            json!({ "local_only": false, "connections": [], "dropped": 0, "settings_error": null })
        );
        let (tx, rx) = mpsc::channel();
        app.listen("state:patch", move |event| {
            let _ = tx.send(serde_json::from_str::<Value>(event.payload()).unwrap());
        });
        invoke(&window, "privacy_set_local_only", json!({ "on": true })).unwrap();
        let patch = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(patch["set"]["privacy"]["local_only"], true);
        let file = std::fs::read_to_string(settings.join("settings.json")).unwrap();
        assert!(file.contains("\"local_only\": true"), "{file}");
    }
    // The next start reads the file: the mode is on before any request.
    let (_app, window) = app(&settings);
    assert_eq!(privacy(&window)["local_only"], true);
    invoke(&window, "privacy_set_local_only", json!({ "on": false })).unwrap();
    assert_eq!(privacy(&window)["local_only"], false);
}

#[test]
fn a_damaged_settings_file_starts_the_app_in_local_only_mode() {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(dir.path().join("settings.json"), "{ damaged").unwrap();
    let (_app, window) = app(dir.path());
    let shown = privacy(&window);
    assert_eq!(shown["local_only"], true);
    assert!(
        shown["settings_error"]
            .as_str()
            .is_some_and(|e| e.contains("settings.json")),
        "{shown}"
    );
    // Turning the mode off writes a good file again.
    invoke(&window, "privacy_set_local_only", json!({ "on": false })).unwrap();
    let shown = privacy(&window);
    assert_eq!(shown["local_only"], false);
    assert!(shown["settings_error"].is_null());
}

#[test]
fn local_only_mode_stays_on_when_its_file_cannot_be_written() {
    let dir = tempfile::TempDir::new().unwrap();
    // A file where the settings folder should be: nothing can be saved.
    let blocked = dir.path().join("config");
    std::fs::write(&blocked, "not a folder").unwrap();
    let (_app, window) = app(&blocked);
    // A folder that cannot be read starts the app in local-only mode.
    assert_eq!(privacy(&window)["local_only"], true);
    // On holds even unsaved; off waits for the file.
    let err = invoke(&window, "privacy_set_local_only", json!({ "on": true })).unwrap_err();
    assert_eq!(err["code"], "io");
    assert_eq!(privacy(&window)["local_only"], true);
    let err = invoke(&window, "privacy_set_local_only", json!({ "on": false })).unwrap_err();
    assert_eq!(err["code"], "io");
    let shown = privacy(&window);
    assert_eq!(shown["local_only"], true);
    assert!(shown["settings_error"].is_string());
}

#[test]
fn without_a_settings_folder_the_app_starts_in_local_only_mode() {
    let (_app, window) = app_in(None);
    let shown = privacy(&window);
    assert_eq!(shown["local_only"], true);
    assert!(shown["settings_error"].is_string(), "{shown}");
}

#[test]
fn switching_the_mode_keeps_the_rest_of_the_settings_file() {
    let dir = tempfile::TempDir::new().unwrap();
    let saved = json!({
        "schema_version": 15,
        "local_only": true,
        "models": {
            "provider": "openai_compatible",
            "anthropic": {
                "model": "claude-haiku-5-5",
                "prices": {
                    "claude-haiku-5-5": { "input_usd_per_mtok": 0.2, "output_usd_per_mtok": 0.75 },
                },
                "monthly_budget_usd": 20.0,
            },
            "claude_code": { "model": "claude-sonnet-5-5" },
            "openai_compatible": {
                "base_url": "http://localhost:8000/v1",
                "model": "qwen3:8b",
                "capabilities": { "qwen3:8b": { "images": false } },
            },
        },
        "limits": { "tool_calls": 20, "minutes": 5, "tokens": 200000, "cost_usd": 0.5 },
        "looks_at_pictures": false,
        "mode": "agent",
        "printer": "bambu-lab-p1p",
        "slicer": { "app": "orcaslicer" },
    });
    std::fs::write(dir.path().join("settings.json"), saved.to_string()).unwrap();
    let (_app, window) = app(dir.path());
    invoke(&window, "privacy_set_local_only", json!({ "on": false })).unwrap();
    invoke(&window, "privacy_set_local_only", json!({ "on": true })).unwrap();
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("settings.json")).unwrap())
            .unwrap();
    assert_eq!(file, saved);
}

#[test]
fn every_connection_reaches_the_window_in_the_log() {
    let dir = tempfile::TempDir::new().unwrap();
    let (app, window) = app(dir.path());
    invoke(&window, "privacy_set_local_only", json!({ "on": true })).unwrap();
    let (tx, rx) = mpsc::channel();
    app.listen("state:patch", move |event| {
        let _ = tx.send(serde_json::from_str::<Value>(event.payload()).unwrap());
    });
    let net = app.state::<Bench>().net().unwrap();
    let refused = tauri::async_runtime::block_on(async {
        let request = net
            .request(acw_net::Method::POST, "https://api.example.com/v1/messages")
            .unwrap();
        net.send("model: test", request).await
    });
    assert_eq!(refused.unwrap_err().code(), "local_only");
    let patch = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(
        patch["set"]["privacy"]["connections"],
        json!([{
            "at": patch["set"]["privacy"]["connections"][0]["at"],
            "purpose": "model: test",
            "host": "api.example.com",
            "port": 443,
            "allowed": false,
            "local_only": true,
            "open": false
        }])
    );
}

/// The status bar counts the connections under way (F-304), so the window
/// hears of each one when it begins and again when its reply ends.
#[test]
fn a_connection_shows_as_open_until_its_reply_is_read() {
    let dir = tempfile::TempDir::new().unwrap();
    let (app, window) = app(dir.path());
    invoke(&window, "privacy_set_local_only", json!({ "on": true })).unwrap();
    let (tx, rx) = mpsc::channel();
    app.listen("state:patch", move |event| {
        let _ = tx.send(serde_json::from_str::<Value>(event.payload()).unwrap());
    });
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let answering = std::thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        let _ = stream.read(&mut [0; 1024]).unwrap();
        stream
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok")
            .unwrap();
    });
    let shows = |open: bool| {
        let patch = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let log = &patch["set"]["privacy"]["connections"];
        assert_eq!(log.as_array().unwrap().len(), 1);
        assert_eq!(log[0]["port"], port);
        assert_eq!(log[0]["open"], open);
    };
    let net = app.state::<Bench>().net().unwrap();
    let mut reply = tauri::async_runtime::block_on(async {
        let request = net
            .request(acw_net::Method::GET, &format!("http://127.0.0.1:{port}/"))
            .unwrap();
        net.send("model: test", request).await.unwrap()
    });
    shows(true);
    let read = tauri::async_runtime::block_on(async {
        let text = reply.chunk().await.unwrap();
        assert_eq!(reply.chunk().await, Ok(None));
        text
    });
    assert_eq!(read.as_deref(), Some(&b"ok"[..]));
    shows(false);
    answering.join().unwrap();
}

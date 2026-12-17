//! The UI's commands answer through Tauri IPC, on Tauri's mock runtime.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use acw_app::startup::StartClock;
use acw_app::{Options, Shell};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, WebviewWindow, WebviewWindowBuilder};

fn app(started: Instant) -> (App<MockRuntime>, WebviewWindow<MockRuntime>) {
    let shell = Shell {
        options: Options::default(),
        clock: StartClock::started_at(started),
    };
    let app = acw_app::builder(mock_builder(), shell)
        .build(mock_context(noop_assets()))
        .unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    (app, window)
}

fn invoke(
    window: &WebviewWindow<MockRuntime>,
    cmd: &str,
) -> Result<serde_json::Value, serde_json::Value> {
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
        body: InvokeBody::default(),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.to_string(),
    };
    get_ipc_response(window, request).map(|body| body.deserialize().unwrap())
}

#[test]
fn app_info_answers_before_and_after_ready() {
    let (_app, window) = app(Instant::now() - Duration::from_millis(250));

    let before = invoke(&window, "app_info").unwrap();
    assert_eq!(before["name"], "AI CAD Workbench");
    assert_eq!(before["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(before["os"], std::env::consts::OS);
    assert!(before["start_ms"].is_null());

    let ready = invoke(&window, "ui_ready").unwrap();
    let start_ms = ready.as_u64().unwrap();
    assert!(start_ms >= 250, "{start_ms}");

    let after = invoke(&window, "app_info").unwrap();
    assert_eq!(after["start_ms"].as_u64(), Some(start_ms));

    // A reloaded UI reports ready again; the start time stays the first one.
    std::thread::sleep(Duration::from_millis(5));
    assert_eq!(
        invoke(&window, "ui_ready").unwrap().as_u64(),
        Some(start_ms)
    );
}

#[test]
fn unknown_command_is_refused() {
    let (_app, window) = app(Instant::now());
    let err = invoke(&window, "delete_everything").unwrap_err();
    assert!(err.to_string().contains("not found"), "{err}");
}

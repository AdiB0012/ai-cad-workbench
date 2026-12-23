//! The first-run guide through Tauri IPC, on Tauri's mock runtime (spec
//! section 7, "First run"; NF-18). The guided flow itself, up to a part
//! that can be printed, is in the workflow layer (tests/workflow.rs).

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::time::Instant;

use acw_app::commands::Bench;
use acw_app::startup::StartClock;
use acw_app::{Options, Shell};
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};

/// The app with its settings in `settings`, started as its setup does.
/// The mock runtime runs no setup.
fn app(settings: &Path) -> (App<MockRuntime>, WebviewWindow<MockRuntime>) {
    let shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
    let app = acw_app::builder(mock_builder(), shell)
        .build(mock_context(noop_assets()))
        .unwrap();
    let bench = app.state::<Bench>();
    if bench.start_net(app.handle(), Some(settings.to_path_buf())) {
        bench.start_first_run();
    }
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

fn first_run(window: &WebviewWindow<MockRuntime>) -> Value {
    invoke(window, "project_snapshot", json!({})).unwrap()["slices"]["first_run"].clone()
}

fn guide(open: bool, printer_picked: bool) -> Value {
    json!({ "open": open, "printer_picked": printer_picked, "printable_s": null })
}

#[test]
fn the_first_start_opens_the_guide_and_the_user_s_close_lasts() {
    let dir = tempfile::TempDir::new().unwrap();
    let settings = dir.path().join("config");
    {
        let (_app, window) = app(&settings);
        assert_eq!(first_run(&window), guide(true, false));
        invoke(
            &window,
            "printers_set_default",
            json!({ "id": "bambu-lab-p1p" }),
        )
        .unwrap();
        assert_eq!(first_run(&window), guide(true, true));
    }
    {
        // Not finished: the guide is there again at the next start.
        let (_app, window) = app(&settings);
        assert_eq!(first_run(&window), guide(true, true));
        invoke(&window, "first_run_set", json!({ "open": false })).unwrap();
        assert_eq!(first_run(&window), guide(false, true));
    }
    let (_app, window) = app(&settings);
    assert_eq!(first_run(&window), guide(false, true));
}

#[test]
fn an_app_in_use_before_the_guide_opens_it_only_when_asked() {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(
        dir.path().join("settings.json"),
        r#"{"schema_version": 7, "local_only": false}"#,
    )
    .unwrap();
    let (_app, window) = app(dir.path());
    assert_eq!(first_run(&window), guide(false, false));
    invoke(&window, "first_run_set", json!({ "open": true })).unwrap();
    assert_eq!(first_run(&window), guide(true, false));
}

#[test]
fn a_settings_file_that_cannot_be_read_is_no_first_start() {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(dir.path().join("settings.json"), "not json").unwrap();
    let (_app, window) = app(dir.path());
    assert_eq!(first_run(&window), guide(false, false));
    // What the app could not read is still there.
    assert_eq!(
        std::fs::read_to_string(dir.path().join("settings.json")).unwrap(),
        "not json"
    );
}

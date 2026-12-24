//! The UI's commands answer through Tauri IPC, on Tauri's mock runtime.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use std::sync::mpsc;
use std::time::{Duration, Instant};

use acw_app::startup::StartClock;
use acw_app::{Options, Shell};
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Listener, WebviewWindow, WebviewWindowBuilder};

fn app(started: Instant) -> (App<MockRuntime>, WebviewWindow<MockRuntime>) {
    let shell = Shell::new(Options::default(), StartClock::started_at(started));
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
    invoke_with(window, cmd, json!({}))
}

/// Calls `cmd` with `args` as the UI sends them (ui/src/lib/core/types.ts).
fn invoke_with(
    window: &WebviewWindow<MockRuntime>,
    cmd: &str,
    args: Value,
) -> Result<Value, Value> {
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

/// Collects every `state:patch` the app sends.
fn patches(app: &App<MockRuntime>) -> mpsc::Receiver<Value> {
    let (tx, rx) = mpsc::channel();
    app.listen("state:patch", move |event| {
        tx.send(serde_json::from_str(event.payload()).unwrap())
            .unwrap();
    });
    rx
}

fn next(rx: &mpsc::Receiver<Value>) -> Value {
    rx.recv_timeout(Duration::from_secs(5)).unwrap()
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

/// F-120: the window asks for the right-click menu's tools once at start,
/// before any project is open.
#[test]
fn the_menu_s_tools_come_with_their_schemas_without_a_project() {
    let (_app, window) = app(Instant::now());
    let tools = invoke(&window, "tools_list").unwrap();
    let tools = tools.as_array().unwrap();
    let named = |id: &str| tools.iter().find(|t| t["id"] == id);
    let fillet = named("add_fillet@1").unwrap();
    assert_eq!(fillet["effect"], "propose");
    assert_eq!(fillet["risk"], "safe");
    let edge = &fillet["input"]["properties"]["edges"]["items"];
    assert!(edge["properties"]["edge"].is_object(), "{edge}");
    assert_eq!(named("delete_part@1").unwrap()["risk"], "confirm");
    assert_eq!(named("measure@1").unwrap()["effect"], "read");
    // Writing a file is no menu entry.
    assert!(named("export@1").is_none());
}

#[test]
fn unknown_command_is_refused() {
    let (_app, window) = app(Instant::now());
    let err = invoke(&window, "delete_everything").unwrap_err();
    assert!(err.to_string().contains("not found"), "{err}");
}

#[test]
fn a_project_opens_and_its_patches_follow_the_snapshot() {
    let (app, window) = app(Instant::now());
    let rx = patches(&app);
    let dir = tempfile::TempDir::new().unwrap();
    let folder = dir.path().join("gearbox");

    let empty = invoke(&window, "project_snapshot").unwrap();
    assert_eq!(empty["revision"], 0);
    assert!(empty["slices"]["project"].is_null());

    let folder_text = folder.to_str().unwrap();
    // A command answers with the view revision its patch reaches.
    assert_eq!(
        invoke_with(&window, "project_create", json!({ "folder": folder_text })),
        Ok(json!({ "revision": 1 }))
    );
    let opened = next(&rx);
    assert_eq!(
        (opened["base"].as_u64(), opened["revision"].as_u64()),
        (Some(0), Some(1))
    );
    assert_eq!(opened["set"]["project"]["name"], "gearbox");

    let snapshot = invoke(&window, "project_snapshot").unwrap();
    assert_eq!(snapshot["revision"], 1);
    assert_eq!(snapshot["slices"]["project"], opened["set"]["project"]);

    // Arguments are snake_case, as the UI sends them.
    let model = snapshot["slices"]["project"]["revision"].clone();
    let err = invoke_with(&window, "edit_undo", json!({ "based_on": model })).unwrap_err();
    assert_eq!(err["code"], "nothing_to_undo");
    let err = invoke_with(&window, "edit_redo", json!({ "based_on": model })).unwrap_err();
    assert_eq!(err["code"], "nothing_to_redo");

    assert_eq!(
        invoke(&window, "project_close"),
        Ok(json!({ "revision": 2 }))
    );
    let closed = next(&rx);
    assert_eq!(closed["base"], 1);
    assert!(closed["set"]["project"].is_null());
    assert!(rx.try_recv().is_err());
}

#[test]
fn a_failed_command_answers_with_a_code_the_ui_can_name() {
    let (app, window) = app(Instant::now());
    let rx = patches(&app);
    let dir = tempfile::TempDir::new().unwrap();

    let err = invoke_with(
        &window,
        "project_open",
        json!({ "folder": dir.path().to_str().unwrap() }),
    )
    .unwrap_err();
    assert_eq!(err["code"], "not_a_project");
    assert!(
        err["detail"].as_str().is_some_and(|d| !d.is_empty()),
        "{err}"
    );

    let err = invoke_with(&window, "project_recover", json!({ "restore": true })).unwrap_err();
    assert_eq!(err["code"], "no_recovery");
    // Nothing changed, so nothing was sent.
    assert!(rx.try_recv().is_err());
}

/// Guided recovery's commands (F-214): each takes the arguments the window
/// sends. `tests/recovery.rs` and the workbench's tests run them on fixes.
#[test]
fn the_fix_commands_answer_without_a_failure() {
    let (app, window) = app(Instant::now());
    let rx = patches(&app);
    let refused = [
        ("fix_search", json!({ "part": "box" }), "no_project"),
        (
            "fix_finding",
            json!({ "part": "box", "check": "overhang" }),
            "no_project",
        ),
        ("fix_preview", json!({ "index": 0 }), "no_fix"),
        ("fix_accept", json!({ "label": "Remove rounds" }), "no_fix"),
    ];
    for (command, args, code) in refused {
        let err = invoke_with(&window, command, args).unwrap_err();
        assert_eq!(err["code"], code, "{command}: {err}");
    }
    // There is always a way back, also with nothing to leave.
    for command in ["fix_back", "fix_dismiss", "target_change_dismiss"] {
        assert!(invoke(&window, command).is_ok(), "{command}");
    }
    assert!(rx.try_recv().is_err());
}

#[test]
fn a_part_s_meshes_are_built_after_the_open_in_a_patch_of_their_own() {
    let (app, window) = app(Instant::now());
    let rx = patches(&app);
    let dir = tempfile::TempDir::new().unwrap();
    let folder = dir.path().join("plate");
    let folder_text = folder.to_str().unwrap();
    invoke_with(&window, "project_create", json!({ "folder": folder_text })).unwrap();
    invoke(&window, "project_close").unwrap();
    let part = json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"], "aliases": {},
        "features": [
            { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "20 mm" } }] },
            { "type": "extrude", "id": "body", "intent": "i-1", "profile": "outline",
              "distance": "4 mm", "operation": "new" }
        ]
    });
    std::fs::write(folder.join("parts/plate.feat.json"), part.to_string()).unwrap();
    // Every feature keeps the record of why it exists (F-207).
    std::fs::write(
        folder.join("intent.jsonl"),
        r#"{"schema_version":1,"id":"i-1","part":"plate","text":"A plate to test with","author":"user","at":"2026-12-19T00:00:00Z"}
"#,
    )
    .unwrap();
    while rx.try_recv().is_ok() {}

    invoke_with(&window, "project_open", json!({ "folder": folder_text })).unwrap();
    // The open answers at once; the part waits for its rebuild.
    let opened = next(&rx);
    assert_eq!(opened["set"]["meshes"][0]["state"], "building");
    // The rebuild follows as a command of its own. This mock app has no
    // geometry worker, so the part says why it shows nothing.
    let built = next(&rx);
    assert_eq!(built["base"], opened["revision"]);
    let mesh = &built["set"]["meshes"][0];
    assert_eq!(mesh["part"], "plate");
    assert_eq!(mesh["state"], "failed");
    assert!(
        mesh["error"]
            .as_str()
            .unwrap()
            .contains("no geometry worker"),
        "{mesh}"
    );
    // It is not tried again.
    assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
}

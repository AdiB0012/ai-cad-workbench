//! The slicer that opens the user's parts, through Tauri IPC on Tauri's
//! mock runtime (F-509, spec section 4.8). Opening a part needs the
//! geometry worker, so that is in the workflow layer (tests/workflow.rs);
//! the system's file picker needs a user.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use acw_app::commands::Bench;
use acw_app::startup::StartClock;
use acw_app::workbench::Workbench;
use acw_app::{Options, Shell};
use acw_print::open::Roots;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};

const BAMBU: &str = "Bambu Studio/bambu-studio.exe";
const ORCA: &str = "OrcaSlicer/orca-slicer.exe";

/// The commands the app would have started.
type Started = Arc<Mutex<Vec<Vec<String>>>>;

/// The app with its settings in `dir/config`, on a computer whose programs
/// are in `dir/programs`. It notes each program instead of starting it.
fn app(dir: &Path) -> (App<MockRuntime>, WebviewWindow<MockRuntime>, Started) {
    let shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
    let app = acw_app::builder(mock_builder(), shell)
        .build(mock_context(noop_assets()))
        .unwrap();
    let bench = app.state::<Bench>();
    bench.start_net(app.handle(), Some(dir.join("config")));
    let started = Started::default();
    let noted = Arc::clone(&started);
    bench.read(Workbench::programs).stand_in(
        Roots {
            programs: vec![dir.join("programs")],
            ..Roots::default()
        },
        Arc::new(move |command| {
            let mut line = vec![command.get_program().to_string_lossy().into_owned()];
            line.extend(command.get_args().map(|a| a.to_string_lossy().into_owned()));
            noted.lock().unwrap().push(line);
            Ok(())
        }),
    );
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    (app, window, started)
}

fn install(dir: &Path, slicer: &str) {
    let program = dir.join("programs").join(slicer);
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::write(program, "").unwrap();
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

fn slicer(window: &WebviewWindow<MockRuntime>) -> Value {
    invoke(window, "project_snapshot", json!({})).unwrap()["slices"]["slicer"].clone()
}

#[test]
fn the_window_shows_the_slicers_found_and_the_pick_lasts() {
    let dir = tempfile::TempDir::new().unwrap();
    install(dir.path(), BAMBU);
    let bambu = json!({ "app": "bambustudio", "name": "Bambu Studio" });
    let orca = json!({ "app": "orcaslicer", "name": "OrcaSlicer" });
    {
        let (_app, window, _) = app(dir.path());
        // The app's setup looks once at its start, which the mock runtime
        // does not run.
        assert_eq!(
            slicer(&window),
            json!({ "looked": false, "found": [], "chosen": null, "in_use": null, "connect": false, "support_angle_deg": null })
        );
        invoke(&window, "slicer_look", json!({})).unwrap();
        assert_eq!(
            slicer(&window),
            json!({ "looked": true, "found": [bambu], "chosen": null, "in_use": "Bambu Studio", "connect": false, "support_angle_deg": 44 })
        );
        // One that was not found cannot be picked.
        let refused = invoke(&window, "slicer_use", json!({ "slicer": "orcaslicer" })).unwrap_err();
        assert_eq!(refused["code"], "not_a_slicer", "{refused}");
        assert_eq!(slicer(&window)["chosen"], Value::Null);
        // Nor can the window name a program of its own.
        invoke(&window, "slicer_use", json!({ "slicer": "/bin/sh" })).unwrap_err();
        // Installed meanwhile, the next look finds it.
        install(dir.path(), ORCA);
        invoke(&window, "slicer_look", json!({})).unwrap();
        invoke(&window, "slicer_use", json!({ "slicer": "orcaslicer" })).unwrap();
        assert_eq!(
            slicer(&window),
            json!({
                "looked": true,
                "found": [bambu, orca],
                "chosen": { "app": "orcaslicer", "name": "OrcaSlicer", "program": null, "problem": null },
                "in_use": "OrcaSlicer",
                "connect": false,
                "support_angle_deg": 44,
            })
        );
    }
    // The pick is there at the next start. Uninstalled, the app says so and
    // the other one stands in.
    std::fs::remove_file(dir.path().join("programs").join(ORCA)).unwrap();
    let (_app, window, _) = app(dir.path());
    invoke(&window, "slicer_look", json!({})).unwrap();
    let shown = slicer(&window);
    assert_eq!(shown["chosen"]["app"], "orcaslicer", "{shown}");
    assert_eq!(shown["chosen"]["problem"], "missing", "{shown}");
    assert_eq!(shown["in_use"], "Bambu Studio", "{shown}");
}

/// The button is the click a `confirm` tool waits for (F-209), and only a
/// file of the open project's `exports/` is shown in its folder.
#[test]
fn opening_needs_the_user_s_click_and_the_folder_only_shows_exports() {
    let dir = tempfile::TempDir::new().unwrap();
    install(dir.path(), BAMBU);
    let (_app, window, started) = app(dir.path());
    let file = "exports/hub-1a2b3c4d-print.3mf";
    let refused = invoke(&window, "export_show", json!({ "file": file })).unwrap_err();
    assert_eq!(refused["code"], "no_project", "{refused}");

    let project = dir.path().join("Räder & Flügel");
    invoke(
        &window,
        "project_create",
        json!({ "folder": project.to_str().unwrap() }),
    )
    .unwrap();
    let call = json!({ "tool": "open_in_slicer", "input": { "part": "hub" }, "label": "Open hub" });
    let denied = invoke(&window, "export_call", call).unwrap();
    assert_eq!(denied["error"]["code"], "DENIED", "{denied}");

    let refused = invoke(&window, "export_show", json!({ "file": file })).unwrap_err();
    assert_eq!(refused["code"], "not_an_exported_file", "{refused}");
    let refused = invoke(&window, "export_show", json!({ "file": "project.toml" })).unwrap_err();
    assert_eq!(refused["code"], "not_an_exported_file", "{refused}");
    assert!(started.lock().unwrap().is_empty(), "nothing was started");

    std::fs::create_dir_all(project.join("exports")).unwrap();
    std::fs::write(project.join(file), "").unwrap();
    invoke(&window, "export_show", json!({ "file": file })).unwrap();
    let started = started.lock().unwrap();
    assert_eq!(started.len(), 1, "{started:?}");
    assert!(
        started[0].iter().any(|arg| arg.contains("Räder & Flügel")),
        "{started:?}"
    );
}

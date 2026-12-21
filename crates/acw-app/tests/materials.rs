//! Materials through Tauri IPC, on Tauri's mock runtime (F-502): the
//! window edits and adds materials, the library database in the app-data
//! folder keeps them, and the core decides which values cite a source.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use std::path::Path;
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
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};

struct Run {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
}

/// The app with its library in `data`, or with no app-data folder. The
/// mock runtime runs no setup, so the test opens the library as the
/// app's setup does, and waits until it answers.
fn app(data: Option<&Path>) -> Run {
    let shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
    let app = acw_app::builder(mock_builder(), shell)
        .build(mock_context(noop_assets()))
        .unwrap();
    let bench = app.state::<Bench>();
    bench.start_library(app.handle(), data.map(Path::to_path_buf));
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let run = Run { app, window };
    let asked = Instant::now();
    loop {
        let materials = run.materials();
        if materials["editable"] == true || !materials["error"].is_null() {
            break;
        }
        assert!(asked.elapsed() < Duration::from_secs(5), "{materials}");
        std::thread::sleep(Duration::from_millis(5));
    }
    run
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

    fn materials(&self) -> Value {
        self.invoke("project_snapshot", json!({})).unwrap()["slices"]["materials"].clone()
    }

    fn material(&self, id: &str) -> Value {
        self.materials()["materials"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == id)
            .cloned()
            .unwrap_or(Value::Null)
    }
}

#[test]
fn edits_and_added_materials_are_kept_in_the_library() {
    let dir = tempfile::TempDir::new().unwrap();
    let data = dir.path().join("data");
    let run = app(Some(&data));
    let materials = run.materials();
    assert_eq!(materials["editable"], true);
    assert_eq!(materials["error"], Value::Null);
    let ids: Vec<&str> = materials["materials"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["pla", "petg", "asa", "abs", "pa", "pa-cf", "tpu"]);
    let pla = run.material("pla");
    assert_eq!(pla["origin"], "built_in");
    assert_eq!(pla["values"]["density_g_per_cm3"], 1.24);
    assert_eq!(pla["values"]["shrinkage"], Value::Null);
    assert!(
        pla["sources"]["density"][0]["url"]
            .as_str()
            .unwrap()
            .starts_with("https://")
    );

    // An edit: the changed group is the user's, the others keep theirs.
    let mut values = pla["values"].clone();
    values["density_g_per_cm3"] = json!(1.25);
    values["shrinkage"] = json!({ "min_pct": 0.3, "max_pct": 0.5 });
    let answer = run
        .invoke("materials_save", json!({ "id": "pla", "values": values }))
        .unwrap();
    assert!(answer["revision"].is_u64());
    let pla = run.material("pla");
    assert_eq!(pla["origin"], "edited");
    assert_eq!(pla["sources"]["density"], json!([]));
    assert_eq!(pla["sources"]["shrinkage"], json!([]));
    assert_ne!(pla["sources"]["strength"], json!([]));

    // An added material is a copy under its own id.
    let added = run
        .invoke(
            "materials_add",
            json!({ "from": "petg", "name": "PETG (spool 2)" }),
        )
        .unwrap();
    assert_eq!(added["id"], "user-petg-spool-2");
    assert!(added["revision"].is_u64());
    let copy = run.material("user-petg-spool-2");
    assert_eq!(copy["origin"], "added");
    assert_eq!(copy["values"]["name"], "PETG (spool 2)");
    assert_eq!(copy["fit_material"], "petg");
    assert_eq!(pla["fit_material"], Value::Null);
    drop(run.app);

    // The library keeps both across a restart.
    let run = app(Some(&data));
    assert_eq!(run.material("pla")["values"]["density_g_per_cm3"], 1.25);
    assert_eq!(run.material("user-petg-spool-2")["origin"], "added");
    assert_eq!(run.material("user-petg-spool-2")["fit_material"], "petg");
    assert!(data.join("library.sqlite3").is_file());

    // Removing restores the built-in values, or drops the added material.
    run.invoke("materials_remove", json!({ "id": "pla" }))
        .unwrap();
    assert_eq!(run.material("pla")["origin"], "built_in");
    assert_eq!(run.material("pla")["values"]["density_g_per_cm3"], 1.24);
    run.invoke("materials_remove", json!({ "id": "user-petg-spool-2" }))
        .unwrap();
    assert_eq!(run.material("user-petg-spool-2"), Value::Null);
}

#[test]
fn values_the_rules_refuse_and_unknown_fields_are_refused() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = app(Some(dir.path()));
    let mut values = run.material("abs")["values"].clone();
    values["min_wall_perimeters"] = json!(0);
    let err = run
        .invoke("materials_save", json!({ "id": "abs", "values": values }))
        .unwrap_err();
    assert_eq!(err["code"], "material_invalid");
    assert!(
        err["detail"].as_str().unwrap().contains("min_wall"),
        "{err}"
    );

    // The window cannot name sources: values carry none.
    let mut values = run.material("abs")["values"].clone();
    values["cite"] = json!(["prusa-abs"]);
    let err = run
        .invoke("materials_save", json!({ "id": "abs", "values": values }))
        .unwrap_err();
    assert!(err.to_string().contains("unknown field"), "{err}");
    assert_eq!(run.material("abs")["origin"], "built_in");

    let err = run
        .invoke("materials_remove", json!({ "id": "abs" }))
        .unwrap_err();
    assert_eq!(err["code"], "material_builtin");
}

#[test]
fn without_a_library_the_built_in_materials_show_and_edits_say_why() {
    let run = app(None);
    let materials = run.materials();
    assert_eq!(materials["editable"], false);
    assert_eq!(materials["error"]["code"], "io");
    assert_eq!(materials["materials"].as_array().unwrap().len(), 7);
    let err = run
        .invoke("materials_add", json!({ "from": "pla", "name": "Mine" }))
        .unwrap_err();
    assert_eq!(err["code"], "library_unavailable");
    assert!(
        err["detail"]
            .as_str()
            .unwrap()
            .contains("no app-data folder"),
        "{err}"
    );
}

#[test]
fn a_library_from_a_newer_app_is_left_alone() {
    let dir = tempfile::TempDir::new().unwrap();
    let file = dir.path().join("library.sqlite3");
    drop(acw_store::Library::open(&file).unwrap());
    // A newer app's file: SQLite keeps user_version as a big-endian u32
    // at byte 60 of the header.
    let mut bytes = std::fs::read(&file).unwrap();
    bytes[60..64].copy_from_slice(&99_u32.to_be_bytes());
    std::fs::write(&file, &bytes).unwrap();

    let run = app(Some(dir.path()));
    let materials = run.materials();
    assert_eq!(materials["editable"], false);
    assert_eq!(materials["error"]["code"], "unsupported_version");
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
}

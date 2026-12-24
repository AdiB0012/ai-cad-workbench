//! The component library through Tauri IPC, on Tauri's mock runtime (F-400,
//! F-402): the window edits and adds components, the library database in
//! the app-data folder keeps them, and the core decides which values cite
//! a source.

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
    _app: App<MockRuntime>,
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
    let run = Run { _app: app, window };
    let asked = Instant::now();
    loop {
        let components = run.components();
        if components["editable"] == true || !components["error"].is_null() {
            break;
        }
        assert!(asked.elapsed() < Duration::from_secs(5), "{components}");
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

    fn components(&self) -> Value {
        self.invoke("project_snapshot", json!({})).unwrap()["slices"]["components"].clone()
    }

    fn component(&self, id: &str) -> Value {
        self.components()["components"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == id)
            .cloned()
            .unwrap_or(Value::Null)
    }
}

const MOTOR: &str = "hobbywing-quicrun-3652sl-g2";

/// A spec as the window sends it: without the id and the sources.
fn draft(component: &Value) -> Value {
    let mut draft = component["spec"].clone();
    for key in ["schema_version", "id", "sources"] {
        draft.as_object_mut().unwrap().remove(key);
    }
    draft
}

#[test]
fn measured_and_added_components_are_kept_in_the_library() {
    let dir = tempfile::TempDir::new().unwrap();
    let data = dir.path().join("data");
    let run = app(Some(&data));
    let motor = run.component(MOTOR);
    assert_eq!(motor["origin"], "built_in");
    assert_eq!(motor["spec"]["mount"]["holes"][0]["thread"], "M3");
    assert_eq!(
        motor["unmeasured"],
        json!([
            { "size": "envelope", "basis": "published" },
            { "size": "boss", "basis": "unknown" },
            { "size": "shaft", "basis": "published" },
            { "size": "mount", "basis": "published" },
        ])
    );

    // The user holds the motor: the boss gets its size, the holes are
    // confirmed, and the body is a little longer than published.
    let mut spec = draft(&motor);
    spec["unknown"] = json!([]);
    spec["boss"] = json!({ "diameter_mm": 11.0, "height_mm": 2.0, "measured": true });
    spec["mount"]["measured"] = json!(true);
    spec["envelope"]["length_mm"] = json!(53.0);
    let answer = run
        .invoke("components_save", json!({ "id": MOTOR, "draft": spec }))
        .unwrap();
    assert_eq!(answer["id"], MOTOR);
    assert!(answer["revision"].is_u64());
    let motor = run.component(MOTOR);
    assert_eq!(motor["origin"], "edited");
    assert_eq!(motor["spec"]["mount"]["cite"], json!(["manual"]));
    assert_eq!(
        motor["unmeasured"],
        json!([
            { "size": "envelope", "basis": "typed" },
            { "size": "shaft", "basis": "published" },
        ])
    );

    // A component of the user's own.
    let own = json!({
        "maker": "",
        "model": "Wheel 60",
        "category": "wheel",
        "envelope": { "shape": "cylinder", "diameter_mm": 60, "length_mm": 26, "measured": true },
        "bore": { "diameter_mm": 12, "measured": true },
        "price": { "amount": 9.9, "currency": "EUR" },
    });
    let added = run
        .invoke("components_save", json!({ "id": null, "draft": own }))
        .unwrap();
    assert_eq!(added["id"], "user-wheel-60");
    drop(run);

    // The next start reads both again.
    let run = app(Some(&data));
    assert_eq!(
        run.component(MOTOR)["spec"]["boss"]["diameter_mm"],
        json!(11.0)
    );
    let wheel = run.component("user-wheel-60");
    assert_eq!(wheel["origin"], "added");
    assert_eq!(wheel["unmeasured"], json!([]));

    // Removing takes the wheel away and restores the motor.
    for id in ["user-wheel-60", MOTOR] {
        run.invoke("components_remove", json!({ "id": id }))
            .unwrap();
    }
    assert_eq!(run.component("user-wheel-60"), Value::Null);
    let motor = run.component(MOTOR);
    assert_eq!(motor["origin"], "built_in");
    assert_eq!(motor["spec"]["envelope"]["length_mm"], 52.0);
}

#[test]
fn a_wrong_component_is_refused_and_nothing_is_kept() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = app(Some(&dir.path().join("data")));
    let before = run.components();
    let mut spec = draft(&run.component("hitec-hs-422"));
    spec["mount"] = json!({ "holes": [{ "thread": "M99", "spacing_x_mm": 10, "depth_mm": 3 }] });
    spec["unknown"] = json!([]);
    let refused = run
        .invoke("components_save", json!({ "id": null, "draft": spec }))
        .unwrap_err();
    assert_eq!(refused["code"], "component_invalid");
    assert!(refused["detail"].as_str().unwrap().contains("M99"));
    let unknown = run
        .invoke("components_remove", json!({ "id": "user-nothing" }))
        .unwrap_err();
    assert_eq!(unknown["code"], "component_unknown");
    assert_eq!(run.components(), before);
}

#[test]
fn without_a_library_the_built_in_components_show_and_nothing_is_saved() {
    let run = app(None);
    let components = run.components();
    assert_eq!(components["editable"], false);
    assert!(!components["error"].is_null());
    assert_eq!(run.component(MOTOR)["origin"], "built_in");
    let spec = draft(&run.component("hitec-hs-422"));
    let refused = run
        .invoke("components_save", json!({ "id": null, "draft": spec }))
        .unwrap_err();
    assert_eq!(refused["code"], "library_unavailable");
}

/// The UI's mocked core shows the built-in components from a checked-in
/// file; run with `ACW_UPDATE_GOLDEN=1` to write it, then check the diff.
#[test]
fn the_ui_mock_shows_the_core_s_built_in_components() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/lib/core/mock-components.json");
    let view = acw_app::components::Components::new().view();
    let mut text = serde_json::to_string_pretty(&view).unwrap();
    text.push('\n');
    if std::env::var("ACW_UPDATE_GOLDEN").is_ok_and(|v| v == "1") {
        std::fs::write(&path, &text).unwrap();
        return;
    }
    let stored = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        stored == text,
        "{} is out of date: run with ACW_UPDATE_GOLDEN=1 and check the diff",
        path.display()
    );
}

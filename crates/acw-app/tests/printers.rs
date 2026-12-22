//! Printers through Tauri IPC, on Tauri's mock runtime (F-500): the window
//! lists the printer presets of the installed slicers and imports one, the
//! library database in the app-data folder keeps it, and the settings keep
//! which printer new projects start with.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::time::{Duration, Instant};

use acw_app::commands::Bench;
use acw_app::printers::Slicers;
use acw_app::startup::StartClock;
use acw_app::{Options, Shell};
use acw_print::slicer::Places;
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

/// The app with its library, its settings and the slicers' folders in
/// `dir`. The mock runtime runs no setup, so the test starts them as the
/// app's setup does, and waits until the library answers.
fn app(dir: &Path) -> Run {
    app_with(dir, Some(&dir.join("data")))
}

fn app_with(dir: &Path, data: Option<&Path>) -> Run {
    let shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
    let app = acw_app::builder(mock_builder(), shell)
        .build(mock_context(noop_assets()))
        .unwrap();
    app.state::<Slicers>().set(Places {
        config: Some(dir.join("slicers")),
        home: None,
    });
    let bench = app.state::<Bench>();
    bench.start_net(app.handle(), Some(dir.join("config")));
    bench.start_library(app.handle(), data.map(Path::to_path_buf));
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let run = Run { _app: app, window };
    let asked = Instant::now();
    loop {
        let printers = run.printers();
        if printers["editable"] == true || !printers["error"].is_null() {
            break;
        }
        assert!(asked.elapsed() < Duration::from_secs(5), "{printers}");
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

    fn slices(&self) -> Value {
        self.invoke("project_snapshot", json!({})).unwrap()["slices"].clone()
    }

    fn printers(&self) -> Value {
        self.slices()["printers"].clone()
    }

    fn ids(&self) -> Vec<String> {
        let printers = self.printers()["printers"].clone();
        let printers = printers.as_array().unwrap().iter();
        printers
            .map(|p| p["id"].as_str().unwrap().to_string())
            .collect()
    }

    fn printer(&self, id: &str) -> Value {
        self.printers()["printers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == id)
            .cloned()
            .unwrap_or(Value::Null)
    }

    fn import(&self, slicer: &str, preset: &str) -> Result<Value, Value> {
        self.invoke(
            "printers_import",
            json!({ "slicer": slicer, "preset": preset }),
        )
    }
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A preset the user saved in OrcaSlicer, `height` mm tall.
fn workshop(dir: &Path, height: &str) {
    let folder = dir.join("slicers/OrcaSlicer");
    write(&folder.join("OrcaSlicer.conf"), "{}\n# MD5 checksum 00\n");
    let preset = json!({
        "printable_area": ["0x0", "220x0", "220x200", "0x200"],
        "printable_height": height,
        "nozzle_diameter": ["0.4"],
        "nozzle_type": ["brass"],
        "min_layer_height": ["0.08"],
        "max_layer_height": ["0.32"],
    });
    write(
        &folder.join("user/default/machine/Workshop 0.4.json"),
        &preset.to_string(),
    );
    write(
        &folder.join("user/default/machine/Delta.json"),
        r#"{ "printable_area": ["0x0", "100x0", "50x90"], "printable_height": "300",
             "nozzle_diameter": ["0.4"] }"#,
    );
}

const BUILT_IN: [&str; 2] = ["bambu-lab-p1p", "bambu-lab-p1s"];

/// The UI's mocked core shows the printers of a first start from a
/// checked-in file; run with `ACW_UPDATE_GOLDEN=1` to write it, then check
/// the diff.
#[test]
fn the_ui_mock_shows_the_core_s_built_in_printers() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/lib/core/mock-printers.json");
    let mut text =
        serde_json::to_string_pretty(&acw_app::printers::PrintersView::default()).unwrap();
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

#[test]
fn without_a_slicer_there_is_nothing_to_import() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = app(dir.path());
    assert_eq!(run.ids(), BUILT_IN);
    let printers = run.printers();
    assert_eq!(printers["default"], "bambu-lab-p1s");
    let p1s = run.printer("bambu-lab-p1s");
    assert_eq!(p1s["origin"], "built_in");
    assert_eq!(p1s["profile"]["build_volume"]["x_mm"], 256.0);
    assert_eq!(p1s["profile"]["nozzles"][0]["max_layer_mm"], 0.28);

    assert_eq!(run.invoke("printers_scan", json!({})), Ok(json!([])));
    let err = run.import("prusaslicer", "Mine").unwrap_err();
    assert_eq!(err["code"], "slicer_missing");
    assert!(run.import("cura", "Mine").is_err());
    assert_eq!(run.ids(), BUILT_IN);
}

#[test]
fn an_imported_printer_is_kept_and_brought_up_to_date() {
    let dir = tempfile::TempDir::new().unwrap();
    workshop(dir.path(), "250");
    let run = app(dir.path());

    let scan = run.invoke("printers_scan", json!({})).unwrap();
    let [orca] = scan.as_array().unwrap().as_slice() else {
        panic!("{scan}");
    };
    assert_eq!(orca["slicer"], "orcaslicer");
    assert_eq!(orca["name"], "OrcaSlicer");
    assert_eq!(orca["problems"], json!([]));
    let [delta, mine] = orca["presets"].as_array().unwrap().as_slice() else {
        panic!("{orca}");
    };
    assert_eq!(delta["preset"], "Delta");
    assert_eq!(delta["profile"], Value::Null);
    assert_eq!(delta["refusal"], json!({ "kind": "bed_shape" }));
    assert_eq!(mine["preset"], "Workshop 0.4");
    assert_eq!(mine["own"], true);
    assert_eq!(mine["refusal"], Value::Null);
    assert_eq!(mine["profile"]["build_volume"]["z_mm"], 250.0);
    // Looking changes nothing.
    assert_eq!(run.ids(), BUILT_IN);

    let before = run.invoke("project_snapshot", json!({})).unwrap()["revision"].clone();
    let imported = run.import("orcaslicer", "Workshop 0.4").unwrap();
    assert_eq!(imported["id"], "user-workshop-0-4");
    assert_eq!(
        imported["revision"].as_u64().unwrap(),
        before.as_u64().unwrap() + 1
    );
    let shown = run.printer("user-workshop-0-4");
    assert_eq!(shown["origin"], "imported");
    assert_eq!(shown["error"], Value::Null);
    let profile = &shown["profile"];
    assert_eq!(profile["vendor"], "Custom");
    assert_eq!(profile["fit_printer"], "bambu-lab-p1s");
    assert_eq!(
        profile["imported"],
        json!({ "slicer": "orcaslicer", "preset": "Workshop 0.4" })
    );
    assert_eq!(profile["nozzles"][0]["material"], "brass");
    assert_eq!(profile.get("enclosure"), None, "the slicer does not say");
    // The window compares the two to say whether the slicer's values are
    // newer, so only the id may differ.
    let mut scanned = mine["profile"].clone();
    scanned["id"] = json!("user-workshop-0-4");
    assert_eq!(profile, &scanned);

    // The preset changes in the slicer, and importing it again takes the
    // change without a second printer.
    workshop(dir.path(), "300");
    let again = run.import("orcaslicer", "Workshop 0.4").unwrap();
    assert_eq!(again["id"], "user-workshop-0-4");
    assert_eq!(run.ids().len(), 3);
    drop(run);

    // A second start reads it from the library; the slicer may be gone.
    std::fs::remove_dir_all(dir.path().join("slicers")).unwrap();
    let run = app(dir.path());
    let shown = run.printer("user-workshop-0-4");
    assert_eq!(shown["profile"]["build_volume"]["z_mm"], 300.0);
}

#[test]
fn a_preset_that_makes_no_printer_is_refused_with_why() {
    let dir = tempfile::TempDir::new().unwrap();
    workshop(dir.path(), "250");
    let run = app(dir.path());
    let err = run.import("orcaslicer", "Delta").unwrap_err();
    assert_eq!(err["code"], "preset_refused");
    assert!(err["detail"].as_str().unwrap().contains("rectangle"));
    let err = run.import("orcaslicer", "Gone").unwrap_err();
    assert_eq!(err["code"], "preset_missing");
    assert_eq!(run.ids(), BUILT_IN);
}

#[test]
fn the_default_printer_is_kept_until_it_is_removed() {
    let dir = tempfile::TempDir::new().unwrap();
    workshop(dir.path(), "250");
    let run = app(dir.path());
    let id = "user-workshop-0-4";
    let err = run
        .invoke("printers_set_default", json!({ "id": id }))
        .unwrap_err();
    assert_eq!(err["code"], "printer_unknown");

    run.import("orcaslicer", "Workshop 0.4").unwrap();
    assert_eq!(run.printers()["default"], "bambu-lab-p1s");
    run.invoke("printers_set_default", json!({ "id": id }))
        .unwrap();
    assert_eq!(run.printers()["default"], id);
    drop(run);

    let run = app(dir.path());
    assert_eq!(run.printers()["default"], id);
    // While the library cannot be read, a built-in printer stands in, and
    // the choice stays.
    let closed = app_with(dir.path(), None);
    assert_eq!(closed.printers()["default"], "bambu-lab-p1s");
    drop(closed);

    run.invoke("printers_remove", json!({ "id": id })).unwrap();
    assert_eq!(run.ids(), BUILT_IN);
    assert_eq!(run.printers()["default"], "bambu-lab-p1s");
    drop(run);

    // The choice went with the printer: the same preset imported again is
    // not the default by itself.
    let run = app(dir.path());
    assert_eq!(run.ids(), BUILT_IN);
    run.import("orcaslicer", "Workshop 0.4").unwrap();
    assert_eq!(run.printers()["default"], "bambu-lab-p1s");
}

#[test]
fn a_built_in_printer_can_be_the_default_but_not_removed() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = app(dir.path());
    run.invoke("printers_set_default", json!({ "id": "bambu-lab-p1p" }))
        .unwrap();
    assert_eq!(run.printers()["default"], "bambu-lab-p1p");
    let err = run
        .invoke("printers_remove", json!({ "id": "bambu-lab-p1s" }))
        .unwrap_err();
    assert_eq!(err["code"], "printer_builtin");
    let err = run
        .invoke("printers_remove", json!({ "id": "user-none" }))
        .unwrap_err();
    assert_eq!(err["code"], "printer_unknown");
    assert_eq!(run.ids(), BUILT_IN);
    assert_eq!(run.printers()["default"], "bambu-lab-p1p");
}

#[test]
fn without_the_library_an_import_is_refused_and_the_built_in_printers_show() {
    let dir = tempfile::TempDir::new().unwrap();
    workshop(dir.path(), "250");
    let run = app_with(dir.path(), None);
    let printers = run.printers();
    assert_eq!(printers["editable"], false);
    assert_eq!(printers["error"]["code"], "library");
    assert_eq!(run.ids(), BUILT_IN);
    let err = run.import("orcaslicer", "Workshop 0.4").unwrap_err();
    assert_eq!(err["code"], "library_unavailable");
}

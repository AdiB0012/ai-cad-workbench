//! Calibration through Tauri IPC, on Tauri's mock runtime (F-501): the
//! window sends a coupon report, the core's rules engine gives the table,
//! and the library database in the app-data folder keeps it. The UI's
//! mocked core reads the same default fits slice from a checked-in file;
//! run with `ACW_UPDATE_GOLDEN=1` to write it, then check the diff.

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
        let materials = run.slices()["materials"].clone();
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

    fn slices(&self) -> Value {
        self.invoke("project_snapshot", json!({})).unwrap()["slices"].clone()
    }

    fn fits(&self) -> Value {
        self.slices()["fits"].clone()
    }

    fn table(&self, printer: &str, material: &str) -> Value {
        self.fits()["tables"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["printer"] == printer && t["material"] == material)
            .cloned()
            .unwrap_or(Value::Null)
    }
}

/// A report of the coupon: the peg presses at 0.05 mm, slides at 0.15 mm
/// and is loose at 0.25 mm; the steel pin slides at 0.10 mm.
fn report() -> Value {
    json!({
        "peg": ["no_fit", "press", "press", "sliding", "sliding", "loose", "loose", "loose"],
        "steel": ["no_fit", "no_fit", "sliding", "sliding", "loose", "loose", "loose", "loose"],
    })
}

fn values(table: &Value) -> [f64; 4] {
    ["press_mm", "sliding_mm", "loose_mm", "hole_shrink_mm"].map(|k| table[k].as_f64().unwrap())
}

#[test]
fn the_ui_mock_shows_the_core_s_default_fits() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/lib/core/mock-fits.json");
    let mut text =
        serde_json::to_string_pretty(&acw_app::calibration::FitsView::default()).unwrap();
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
fn a_calibration_is_kept_in_the_library_and_replaces_the_default() {
    let dir = tempfile::TempDir::new().unwrap();
    let data = dir.path().join("data");
    let run = app(Some(&data));
    let fits = run.fits();
    assert_eq!(fits["error"], Value::Null);
    assert_eq!(fits["library_error"], Value::Null);
    assert_eq!(fits["coupon"]["peg_mm"], 6.0);
    let default = run.table("bambu-lab-p1s", "petg");
    assert_eq!(default["calibrated"], false);
    assert_eq!(default["unreadable"], Value::Null);
    assert!(!default["sources"].as_array().unwrap().is_empty());

    // The preview changes nothing.
    let args = json!({ "printer": "bambu-lab-p1s", "material": "petg", "report": report() });
    let preview = run.invoke("calibration_preview", args.clone()).unwrap();
    assert_eq!(values(&preview), [0.05, 0.15, 0.25, 0.10]);
    assert_eq!(preview["calibrated"], true);
    assert_eq!(run.table("bambu-lab-p1s", "petg"), default);

    let answer = run.invoke("calibration_save", args).unwrap();
    assert!(answer["revision"].is_u64());
    let calibrated = run.table("bambu-lab-p1s", "petg");
    assert_eq!(calibrated, preview);
    assert_eq!(calibrated["sources"], json!([]));
    // The other printer's PETG keeps its default.
    assert_eq!(run.table("bambu-lab-p1p", "petg")["calibrated"], false);
    drop(run.app);

    // The library keeps it across a restart.
    let run = app(Some(&data));
    assert_eq!(run.table("bambu-lab-p1s", "petg"), calibrated);
    assert!(data.join("library.sqlite3").is_file());
}

#[test]
fn a_report_the_rules_refuse_keeps_nothing() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = app(Some(dir.path()));
    let mut tighter = report();
    tighter["peg"][4] = json!("press");
    let args = json!({ "printer": "bambu-lab-p1p", "material": "pla", "report": tighter });
    for command in ["calibration_preview", "calibration_save"] {
        let err = run.invoke(command, args.clone()).unwrap_err();
        assert_eq!(err["code"], "calibration_order", "{command}");
        assert!(err["detail"].as_str().unwrap().contains("tighter"), "{err}");
    }
    let args = json!({ "printer": "bambu-lab-p1p", "material": "wood", "report": report() });
    let err = run.invoke("calibration_save", args).unwrap_err();
    assert_eq!(err["code"], "calibration_invalid");
    assert_eq!(run.table("bambu-lab-p1p", "pla")["calibrated"], false);
}

/// ACW-230: the coupon of 2026-12-26. The peg does not enter hole 00, fits
/// hole 05 and wobbles from hole 10 on, and the steel pin's row comes later.
#[test]
fn the_peg_s_row_alone_calibrates_and_the_steel_pin_follows() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = app(Some(dir.path()));
    let mut save = |report: Value| {
        let args = json!({ "printer": "bambu-lab-p1s", "material": "pla", "report": report });
        run.invoke("calibration_save", args).unwrap();
        run.table("bambu-lab-p1s", "pla")
    };
    let peg = [
        "no_fit", "sliding", "loose", "loose", "loose", "loose", "loose", "loose",
    ];
    let table = save(json!({ "peg": peg }));
    assert_eq!(table["calibrated"], true);
    assert_eq!(values(&table), [0.025, 0.05, 0.10, 0.05]);
    let open = json!({ "press": "between_holes", "hole_shrink": "peg_room" });
    assert_eq!(table["not_measured"], open);

    let table = save(json!({ "steel": report()["steel"] }));
    assert_eq!(values(&table), [0.025, 0.05, 0.10, 0.10]);
    assert_eq!(table["not_measured"], json!({ "press": "between_holes" }));
}

#[test]
fn without_a_library_the_defaults_show_and_a_calibration_says_why() {
    let run = app(None);
    let fits = run.fits();
    assert_eq!(fits["library_error"]["code"], "library");
    assert!(
        fits["library_error"]["detail"]
            .as_str()
            .unwrap()
            .starts_with("the saved fit calibrations cannot be read: "),
        "{fits}"
    );
    assert_eq!(run.table("bambu-lab-p1s", "pla")["calibrated"], false);
    let args = json!({ "printer": "bambu-lab-p1s", "material": "pla", "report": report() });
    let err = run.invoke("calibration_save", args).unwrap_err();
    assert_eq!(err["code"], "library_unavailable");
    assert!(
        err["detail"]
            .as_str()
            .unwrap()
            .contains("cannot keep fit calibrations"),
        "{err}"
    );
    assert_eq!(run.table("bambu-lab-p1s", "pla")["calibrated"], false);
}

#[test]
fn a_row_the_rules_refuse_shows_the_default_and_why() {
    let dir = tempfile::TempDir::new().unwrap();
    let file = dir.path().join("library.sqlite3");
    drop(acw_store::Library::open(&file).unwrap());
    {
        // A row edited outside the app: its values do not grow.
        let conn = rusqlite::Connection::open(&file).unwrap();
        conn.execute(
            "INSERT INTO fit_calibrations (printer, material, toml) VALUES (?1, ?2, ?3)",
            [
                "bambu-lab-p1s",
                "asa",
                "printer = \"bambu-lab-p1s\"\nmaterial = \"asa\"\ncalibration = \"calibrated\"\n\
                 press_mm = 0.3\nsliding_mm = 0.2\nloose_mm = 0.4\nhole_shrink_mm = 0.1\n",
            ],
        )
        .unwrap();
    }
    let run = app(Some(dir.path()));
    let asa = run.table("bambu-lab-p1s", "asa");
    assert_eq!(asa["calibrated"], false);
    assert!(
        asa["unreadable"]
            .as_str()
            .unwrap()
            .contains("must grow from press to sliding to loose"),
        "{asa}"
    );
    assert!(!asa["sources"].as_array().unwrap().is_empty());

    // Calibrating again replaces the row.
    let args = json!({ "printer": "bambu-lab-p1s", "material": "asa", "report": report() });
    run.invoke("calibration_save", args).unwrap();
    let asa = run.table("bambu-lab-p1s", "asa");
    assert_eq!(asa["calibrated"], true);
    assert_eq!(asa["unreadable"], Value::Null);
}

//! What a part takes to print, in the app with the real geometry worker and
//! a real slicer (F-510): time, filament and support of a plate and of a
//! table that needs support, what a thicker plate adds in the preview, and
//! what an undo brings back.
//!
//! The tests need the worker's Python in `ACW_PYTHON`, as those of
//! `workflow.rs` do, and the program of Bambu Studio or OrcaSlicer in
//! `ACW_SLICER`, by the name its installer gives it: `tools/run_tests.py`
//! gets one on Linux. The slicer never ran here, so the presets it ships
//! beside its program stand in for those it unpacks at its first start.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]
// The test prints what it measured to its own output; the app's lines
// pass the redaction filter (NF-13, crates/acw-app/clippy.toml).
#![allow(clippy::disallowed_macros)]

mod window;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use acw_app::commands::Bench;
use acw_app::slicing::{self, Workshop};
use acw_app::workbench::Workbench;
use acw_gateway::Provider;
use acw_gateway::testing::{Script, Scripted};
use acw_print::open::Roots;
use acw_print::slicer::Places;
use serde_json::{Value, json};
use tauri::Manager;
use window::Run;

/// How long the test waits for the kernel's first load, the checks and the
/// slicer.
const PATIENCE: Duration = Duration::from_secs(180);

fn copy(from: &Path, to: &Path) {
    if from.is_dir() {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            copy(&entry.path(), &to.join(entry.file_name()));
        }
    } else if from.is_file() {
        std::fs::copy(from, to).unwrap();
    }
}

/// The settings folder of the slicer whose program is `program`, as it is
/// after its first start: Bambu Lab's presets, out of those it ships.
fn settings_of(program: &Path, dir: &Path) -> Places {
    let config = dir.join("system-config");
    let shipped = program.with_file_name("resources").join("profiles");
    assert!(shipped.is_dir(), "no presets beside {}", program.display());
    for name in ["BambuStudio", "OrcaSlicer"] {
        let folder = config.join(name);
        for file in ["BBL", "BBL.json", "BBL.opc"] {
            copy(&shipped.join(file), &folder.join("system").join(file));
        }
        std::fs::write(folder.join(format!("{name}.conf")), "{}").unwrap();
    }
    Places {
        config: Some(config),
        home: None,
    }
}

/// The app with a new project, on a computer with one slicer.
fn start(dir: &Path, model: Option<Arc<dyn Provider>>) -> Run {
    let program = std::env::var_os("ACW_SLICER").expect("set ACW_SLICER to a slicer's program");
    let program = PathBuf::from(program);
    let run = window::start(dir, model);
    let bench = run.app.state::<Bench>();
    let folder = program.parent().unwrap();
    bench.read(Workbench::programs).stand_in(
        Roots {
            // `C:\Program Files`, where each slicer has a folder of its own.
            programs: folder.parent().map(Path::to_path_buf).into_iter().collect(),
            path: vec![folder.to_path_buf()],
            ..Roots::default()
        },
        Arc::new(|_| panic!("nothing here opens a slicer's window")),
    );
    bench.slice_at(Workshop {
        places: settings_of(&program, dir),
        cache: dir.join("slicing"),
        run: Arc::new(slicing::run),
        limit: slicing::LIMIT,
        quiet: Duration::from_millis(100),
    });
    run.invoke("slicer_look", json!({})).unwrap();
    let slicer = run.slices()["slicer"].clone();
    assert_eq!(slicer["found"].as_array().unwrap().len(), 1, "{slicer}");
    run
}

/// Waits until `rows` gives a part its numbers, and fails when the slicer
/// gave none.
fn sliced(what: &str, rows: impl Fn() -> Value) -> Value {
    let began = Instant::now();
    loop {
        let row = rows();
        if !row["sliced"].is_null() {
            return row;
        }
        assert!(row["not_sliced"].is_null(), "{what}: {row}");
        assert!(began.elapsed() < PATIENCE, "{what} waits: {row}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// What `part` takes as it is.
fn of(run: &Run, part: &str) -> Value {
    sliced(part, || row(&run.slices()["slicing"]["parts"], part))
}

fn row(rows: &Value, part: &str) -> Value {
    let rows = rows.as_array().into_iter().flatten();
    rows.into_iter()
        .find(|row| row["part"] == part)
        .cloned()
        .unwrap_or(Value::Null)
}

fn number(row: &Value, key: &str) -> f64 {
    row["sliced"][key]
        .as_f64()
        .unwrap_or_else(|| panic!("no {key}: {row}"))
}

/// Undo or redo, as the window's buttons send it.
fn step(run: &Run, cmd: &str) {
    let based_on = run.slices()["project"]["revision"].clone();
    run.invoke(cmd, json!({ "based_on": based_on, "to": null }))
        .unwrap();
}

/// The app's own estimate of the mass of `part`, in grams.
fn estimate(run: &Run, part: &str) -> f64 {
    let parts = run.slices()["parts"].clone();
    let part = parts
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == part)
        .unwrap();
    part["weight"]["mass_g"].as_f64().unwrap()
}

/// A new part `part`: each of `boxes` centred, by its length, its width,
/// the height it starts at and its own height, which may be a parameter.
fn part(run: &Run, part: &str, boxes: &[(f64, f64, f64, Value)]) {
    run.edit("create_part", json!({ "part": part }));
    for (n, (length, width, from, height)) in boxes.iter().enumerate() {
        run.edit(
            "add_sketch",
            json!({ "part": part, "id": format!("outline_{n}"), "intent": "An outline",
                    "on": { "plane": "XY", "offset_mm": from },
                    "entities": [{ "id": "r", "rect": { "centre_mm": [0, 0], "length_mm": length, "width_mm": width } }] }),
        );
        run.edit(
            "add_extrude",
            json!({ "part": part, "id": format!("body_{n}"), "intent": "A block",
                    "profile": format!("outline_{n}"), "distance_mm": height,
                    "operation": if n == 0 { "new" } else { "add" } }),
        );
    }
}

/// F-510: a plate takes about what the app estimates and no support, a table
/// needs some, and the price of its material gives the cost. An edit slices
/// the part again, and an undo brings its numbers back without the slicer.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON and a slicer in ACW_SLICER"]
fn a_real_slicer_gives_time_filament_support_and_cost() {
    let dir = tempfile::tempdir().unwrap();
    let run = start(dir.path(), None);
    part(&run, "plate", &[(50.0, 30.0, 0.0, json!(4.0))]);
    let plate = of(&run, "plate");
    println!("F-510 plate: {}", plate["sliced"]);
    let profile = &plate["sliced"]["profile"];
    assert_eq!(profile["printer"], "Bambu Lab P1S 0.4 nozzle", "{plate}");
    assert_eq!(profile["layer_height_mm"], 0.2, "{plate}");
    assert_eq!(plate["supports"], false);
    assert_eq!(number(&plate, "support_grams"), 0.0);
    // The slicer adds the lines it primes the nozzle with, and its infill
    // is not quite the estimate's (F-600).
    let grams = number(&plate, "grams");
    let own = estimate(&run, "plate");
    assert!((grams / own - 1.0).abs() < 0.35, "{grams} g for {own} g");
    // Heating and levelling alone take some minutes.
    let time = number(&plate, "time_s");
    assert!((300.0..3600.0).contains(&time), "{time} s");

    // Nobody said what PLA costs.
    assert_eq!(plate["sliced"]["cost"], Value::Null);
    run.invoke(
        "filament_price_set",
        json!({ "material": "pla", "per_kg": 20.0, "currency": "EUR" }),
    )
    .unwrap();
    let cost = of(&run, "plate")["sliced"]["cost"].clone();
    assert_eq!(cost["currency"], "EUR");
    assert!((cost["amount"].as_f64().unwrap() - grams * 0.02).abs() < 1e-9);

    // A post with a plate on top hangs over all round, so it takes support.
    part(
        &run,
        "table",
        &[
            (10.0, 10.0, 0.0, json!(15.0)),
            (40.0, 40.0, 15.0, json!(3.0)),
        ],
    );
    let table = of(&run, "table");
    println!("F-510 table: {}", table["sliced"]);
    assert_eq!(table["supports"], true, "{table}");
    let support = number(&table, "support_grams");
    let grams = number(&table, "grams");
    assert!(support > 0.5 && support < grams, "{support} of {grams} g");
    let density = support / number(&table, "support_cm3");
    assert!((1.2..1.3).contains(&density), "PLA of {density} g/cm3");

    // The shopping list adds both up (F-706), and its file has them.
    let list = run.slices()["shopping"].clone();
    let time = number(&plate, "time_s") + number(&table, "time_s");
    assert_eq!(list["time_s"].as_f64(), Some(time), "{list}");
    assert_eq!(list["untimed"], 0);
    let sheet = json!({ "format": "csv", "language": "en" });
    let exported = run
        .invoke(
            "export_call",
            json!({ "tool": "export_shopping_list", "label": "Export", "input": sheet }),
        )
        .unwrap();
    let file = run
        .project
        .join(exported["measure"]["file"].as_str().unwrap());
    let sheet = std::fs::read_to_string(file).unwrap();
    let minutes = (number(&plate, "time_s") / 60.0).round();
    let clock = format!(",{}:{:02},", (minutes / 60.0).floor(), minutes % 60.0);
    let line = sheet
        .lines()
        .find(|line| line.contains("\"Plate\""))
        .unwrap();
    assert!(line.contains(&clock), "{clock} in {line}");
    assert!(!sheet.contains("print time is missing"), "{sheet}");

    // Undoing the table's last step and making it again: its numbers are
    // there at once, since its version is the one that was sliced.
    step(&run, "edit_undo");
    assert_ne!(row(&run.slices()["slicing"]["parts"], "table"), table);
    let back = Instant::now();
    step(&run, "edit_redo");
    assert_eq!(of(&run, "table"), table);
    println!("F-510 back after redo: {:?}", back.elapsed());
}

/// F-510, "Done when": a thicker plate shows the minutes and the grams it
/// adds before the user accepts it.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON and a slicer in ACW_SLICER"]
fn the_preview_has_the_print_of_a_thicker_plate() {
    let dir = tempfile::tempdir().unwrap();
    let plan = json!({ "summary": "A thicker plate", "steps": ["Set its thickness"], "assertions": [
        { "id": "thick", "kind": "size", "part": "plate", "axis": "Z", "min_mm": 7.9, "max_mm": 8.1 }] });
    let model = Arc::new(Scripted::new(
        "scripted model",
        [
            Script::reply(&["Here is the plan."]).calling("submit_plan", plan),
            Script::reply(&["Making it thicker."])
                .calling("set_parameter", json!({ "name": "thick", "value": "8 mm" })),
            Script::reply(&["It is 8 mm thick."]),
            Script::reply(&["A plain plate."]),
        ],
    ));
    let run = start(dir.path(), Some(model));
    run.edit("set_parameter", json!({ "name": "thick", "value": "4 mm" }));
    part(
        &run,
        "plate",
        &[(50.0, 30.0, 0.0, json!({ "expr": "thick" }))],
    );
    let before = of(&run, "plate");

    let waits_for = |what: &str| {
        let began = Instant::now();
        loop {
            let chat = run.slices()["chat"].clone();
            if chat["waiting"] == what {
                return chat;
            }
            assert!(began.elapsed() < PATIENCE, "no {what}: {chat}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    run.invoke("chat_send", json!({ "text": "Make it 8 mm thick." }))
        .unwrap();
    let reply = waits_for("approval")["plans"][0]["reply"].clone();
    run.invoke("chat_approve", json!({ "plan": reply, "edited": null }))
        .unwrap();
    waits_for("review");
    let after = sliced("the preview", || {
        row(&run.slices()["preview"]["slicing"], "plate")
    });
    println!(
        "F-510 thicker plate: {:+.0} s, {:+.2} g",
        number(&after, "time_s") - number(&before, "time_s"),
        number(&after, "grams") - number(&before, "grams"),
    );
    assert!(number(&after, "time_s") > number(&before, "time_s") + 60.0);
    assert!(number(&after, "grams") > number(&before, "grams") + 1.0);
    // The plate as it is keeps its own numbers, and takes these on Accept.
    assert_eq!(of(&run, "plate"), before);
    run.invoke("chat_accept", json!({ "label": "Assistant: thicker" }))
        .unwrap();
    assert_eq!(of(&run, "plate")["sliced"], after["sliced"]);
}

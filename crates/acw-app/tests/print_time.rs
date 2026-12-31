//! What a part takes to print, in the app with the real geometry worker and
//! a real slicer (F-510): time, filament and support of a plate and of a
//! table that needs support, what a thicker plate adds in the preview, and
//! what an undo brings back. A plate with several parts (F-511), whose
//! pieces the slicer prints where the app put them, with support under the
//! one part alone that needs it. The test piece of a bearing's seat (F-513),
//! which prints in minutes. And a print as the dialog shows it, on its way to
//! Bambu Connect (F-807).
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

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use acw_app::commands::Bench;
use acw_app::slicing::{self, Workshop};
use acw_app::workbench::Workbench;
use acw_gateway::Provider;
use acw_gateway::testing::{Script, Scripted};
use acw_print::open::Roots;
use acw_print::slicer::Places;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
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

/// The slicer's program.
fn program() -> PathBuf {
    let program = std::env::var_os("ACW_SLICER").expect("set ACW_SLICER to a slicer's program");
    PathBuf::from(program)
}

/// A computer with that slicer alone.
fn roots() -> Roots {
    let program = program();
    let folder = program.parent().unwrap();
    Roots {
        // `C:\Program Files`, where each slicer has a folder of its own.
        programs: folder.parent().map(Path::to_path_buf).into_iter().collect(),
        path: vec![folder.to_path_buf()],
        ..Roots::default()
    }
}

/// The app with a new project, on a computer with one slicer. The G-code of
/// its last slicing stays in `dir/last.gcode`.
fn start(dir: &Path, model: Option<Arc<dyn Provider>>) -> Run {
    let program = program();
    let run = window::start(dir, model);
    let bench = run.app.state::<Bench>();
    let nothing = |_| panic!("nothing here opens a slicer's window");
    bench
        .read(Workbench::programs)
        .stand_in(roots(), Arc::new(nothing));
    bench.slice_at(Workshop {
        places: settings_of(&program, dir),
        cache: dir.join("slicing"),
        run: {
            let last = dir.join("last.gcode");
            Arc::new(move |command, limit, needed| {
                let job = command.get_current_dir().unwrap().to_path_buf();
                let ended = slicing::run(command, limit, needed);
                let _ = std::fs::copy(job.join("out/plate_1.gcode"), &last);
                ended
            })
        },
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

/// Where each object of the G-code in `file` is printed: the middle of its
/// lines, along X and Y. Bambu Studio and OrcaSlicer say where an object
/// begins and ends, so the lines that prime the nozzle do not count. The
/// nozzle of a P1S sits 2 mm from where its carriage says it is, and the
/// slicer takes that `extruder_offset` off every place it sends.
fn printed_at(file: &Path) -> Vec<[f64; 2]> {
    const BEGINS: &str = "; start printing object, unique label id: ";
    let text = std::fs::read_to_string(file).unwrap();
    let mut objects: BTreeMap<&str, [[f64; 2]; 2]> = BTreeMap::new();
    let mut now = None;
    for line in text.lines() {
        if let Some(id) = line.strip_prefix(BEGINS) {
            now = Some(id.trim());
        } else if line.starts_with("; stop printing object") {
            now = None;
        }
        let (Some(id), true) = (now, line.starts_with("G1 ")) else {
            continue;
        };
        let word = |letter: char| {
            let mut words = line.split(' ');
            words.find_map(|w| w.strip_prefix(letter)?.parse::<f64>().ok())
        };
        if word('E').is_none_or(|e| e <= 0.0) {
            continue;
        }
        let ends = objects.entry(id).or_insert([[f64::MAX, f64::MIN]; 2]);
        for (i, at) in [word('X'), word('Y')].into_iter().enumerate() {
            if let Some(at) = at {
                ends[i] = [ends[i][0].min(at), ends[i][1].max(at)];
            }
        }
    }
    let offset = text
        .lines()
        .find_map(|line| line.strip_prefix("; extruder_offset = "))
        .unwrap();
    let mut offset = offset.split('x').map(|n| n.parse::<f64>().unwrap());
    let offset = [(); 2].map(|()| offset.next().unwrap());
    let middle = |ends: [[f64; 2]; 2]| {
        let [x, y] = ends.map(|[from, to]| (from + to) / 2.0);
        [x + offset[0], y + offset[1]]
    };
    objects.into_values().map(middle).collect()
}

/// F-511: a plate with several parts is sliced as one file, each piece where
/// the app shows it, also one that the user moved and turned. It takes about
/// as much filament as its pieces alone.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON and a slicer in ACW_SLICER"]
fn a_real_slicer_prints_each_piece_where_the_app_put_it() {
    let dir = tempfile::tempdir().unwrap();
    let run = start(dir.path(), None);
    part(&run, "bar", &[(60.0, 20.0, 0.0, json!(3.0))]);
    part(&run, "block", &[(30.0, 30.0, 0.0, json!(3.0))]);
    let alone = [("bar", 1.0), ("block", 3.0)]
        .map(|(part, count)| count * number(&of(&run, part), "grams"));
    let pieces = json!([{ "part": "bar", "count": 1 }, { "part": "block", "count": 3 }]);
    run.edit("arrange_plates", json!({ "pieces": pieces }));
    let plate = || {
        let row = |rows: &Value| rows.as_array().and_then(|r| r.first().cloned());
        sliced("the plate", || {
            row(&run.slices()["slicing"]["plates"]).unwrap_or(Value::Null)
        })
    };
    let first = plate();
    // The user puts the bar in the far corner, along the plate's side.
    run.edit(
        "change_plates",
        json!({ "place": { "part": "bar", "copy": 1, "plate": 1, "at_mm": [220, 200], "turn_deg": 90 } }),
    );
    let began = Instant::now();
    while plate() == first {
        assert!(began.elapsed() < PATIENCE, "still the plate as it was");
        std::thread::sleep(Duration::from_millis(20));
    }
    let now = plate();
    println!("F-511 a plate of four: {}", now["sliced"]);
    // Each piece alone also primes the nozzle, which a plate does once.
    let (grams, sum) = (number(&now, "grams"), alone.iter().sum::<f64>());
    assert!(
        (0.7..1.02).contains(&(grams / sum)),
        "{grams} g for {sum} g"
    );

    // In its window the slicer would move them all to the middle of the bed.
    // On the command line it leaves each where it is.
    let shown = run.slices()["build_plates"]["plates"][0].clone();
    assert!(shown["in_slicer"]["move_mm"].is_array(), "{shown}");
    let shown = shown["pieces"].as_array().unwrap();
    let mut printed = printed_at(&dir.path().join("last.gcode"));
    println!("F-511 printed at {printed:.1?}");
    for piece in shown {
        let at: [f64; 2] = serde_json::from_value(piece["at_mm"].clone()).unwrap();
        let near = |p: &[f64; 2]| (0..2).all(|i| (p[i] - at[i]).abs() < 0.2);
        let found = printed.iter().position(near);
        let found = found.unwrap_or_else(|| panic!("nothing at {at:?} in {printed:?}"));
        printed.remove(found);
    }
    assert!(printed.is_empty(), "more on the plate: {printed:?}");
    let bar = shown.iter().find(|p| p["part"] == "bar").unwrap();
    assert_eq!(
        (&bar["at_mm"], &bar["turn_deg"]),
        (&json!([220.0, 200.0]), &json!(90))
    );
    run.stop();
}

/// F-504, F-510: what the checks warn about gets support in the slicer, also
/// where its own preset leaves the part bare: a side that leans 55 degrees,
/// since the preset has support from 60 degrees on, and a narrow ledge, a small
/// overhang to the slicer. A side at 40 degrees prints by itself (ACW-263).
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON and a slicer in ACW_SLICER"]
fn each_overhang_the_checks_warn_about_gets_support() {
    let dir = tempfile::tempdir().unwrap();
    let run = start(dir.path(), None);
    let ledge = [
        (20.0, 20.0, 0.0, json!(10.0)),
        (23.0, 20.0, 10.0, json!(3.0)),
    ];
    part(&run, "ledge", &ledge);
    for (part, degrees) in [("leaning", 55.0_f64), ("upright", 40.0)] {
        let over = 10.0 * degrees.to_radians().tan();
        let corners = [[0.0, 0.0], [10.0, 0.0], [10.0 + over, 10.0], [over, 10.0]];
        let lines: Vec<Value> = (0..4)
            .map(|i| {
                json!({ "id": format!("side_{i}"),
                        "line": { "from_mm": corners[i], "to_mm": corners[(i + 1) % 4] } })
            })
            .collect();
        run.edit("create_part", json!({ "part": part }));
        run.edit(
            "add_sketch",
            json!({ "part": part, "id": "outline", "intent": "A block that leans",
                    "on": { "plane": "XZ", "offset_mm": 0 }, "entities": lines }),
        );
        run.edit(
            "add_extrude",
            json!({ "part": part, "id": "body", "intent": "The block", "profile": "outline",
                    "distance_mm": 20, "operation": "new" }),
        );
    }
    for (part, supports) in [("ledge", true), ("leaning", true), ("upright", false)] {
        let row = of(&run, part);
        println!("F-504 {part}: {}", row["sliced"]);
        assert_eq!(row["supports"], supports, "{row}");
        let grams = number(&row, "support_grams");
        assert_eq!(grams > 0.02, supports, "{part}: {grams} g of support");
    }
    run.stop();
}

/// F-511, F-504: on a plate where one part needs support, the slicer gives it
/// to that part alone, as when each is printed by itself. Two bars with an eye
/// through them lie as near to a block as the app puts them. With support for
/// everything, the slicer props the eyes up too, and the feet of its trees run
/// into the block: it then refuses the plate (ACW-258).
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON and a slicer in ACW_SLICER"]
fn only_the_part_that_needs_support_gets_it_on_a_plate() {
    let dir = tempfile::tempdir().unwrap();
    let run = start(dir.path(), None);
    let table = [
        (10.0, 10.0, 0.0, json!(15.0)),
        (40.0, 40.0, 15.0, json!(3.0)),
    ];
    part(&run, "table", &table);
    part(&run, "block", &[(10.0, 84.0, 0.0, json!(10.0))]);
    part(&run, "bar", &[(4.0, 78.0, 0.0, json!(7.0))]);
    run.edit(
        "add_sketch",
        json!({ "part": "bar", "id": "eyes_outline", "intent": "A pin goes through each end",
                "on": { "plane": "YZ", "offset_mm": -10 },
                "entities": [{ "id": "a", "circle": { "centre_mm": [-36, 3.5], "d_mm": 3 } },
                             { "id": "b", "circle": { "centre_mm": [36, 3.5], "d_mm": 3 } }] }),
    );
    run.edit(
        "add_extrude",
        json!({ "part": "bar", "id": "eyes", "intent": "The eyes", "profile": "eyes_outline",
                "distance_mm": 20, "operation": "cut" }),
    );
    let alone = ["table", "bar", "block"].map(|part| of(&run, part));
    assert_eq!(
        alone.each_ref().map(|part| part["supports"].clone()),
        [true, false, false]
    );
    let pieces = [("table", 1), ("block", 1), ("bar", 2)];
    let pieces = pieces.map(|(part, count)| json!({ "part": part, "count": count }));
    run.edit("arrange_plates", json!({ "pieces": pieces }));
    let plate = sliced("the plate", || run.slices()["slicing"]["plates"][0].clone());
    println!(
        "F-511 a plate with one part on supports: {}",
        plate["sliced"]
    );
    assert_eq!(plate["supports"], true);
    let (all, one) = (
        number(&plate, "support_grams"),
        number(&alone[0], "support_grams"),
    );
    assert!(
        one > 0.5 && (all - one).abs() < 0.02 * one,
        "{all} g for {one} g"
    );
    run.stop();
}

/// F-807, F-810: the print dialog of a table that needs support. It waits
/// for the user's word on the overhang, then shows the plate as the slicer
/// made it. Start writes that file, with the printer's model in it, and has
/// Bambu Connect open it. The slicer here is a real one; Bambu Connect needs
/// a printer.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON and a slicer in ACW_SLICER"]
fn a_print_goes_to_bambu_connect_as_the_dialog_shows_it() {
    let dir = tempfile::tempdir().unwrap();
    let run = start(dir.path(), None);
    let opened = Arc::new(Mutex::new(Vec::new()));
    let noted = Arc::clone(&opened);
    // Any program that can be started stands in for Bambu Connect.
    let connect = std::env::current_exe().unwrap();
    run.app.state::<Bench>().read(Workbench::programs).stand_in(
        Roots {
            link: Some(format!("\"{}\" \"%1\"", connect.display())),
            ..roots()
        },
        Arc::new(move |command| {
            let link = command.get_args().next().unwrap().to_str().unwrap();
            noted.lock().unwrap().push(link.to_string());
            Ok(())
        }),
    );
    part(
        &run,
        "table",
        &[
            (10.0, 10.0, 0.0, json!(15.0)),
            (40.0, 40.0, 15.0, json!(3.0)),
        ],
    );
    let until = |what: &str, seen: &dyn Fn(&Value) -> bool| {
        let began = Instant::now();
        loop {
            let dialog = run.slices()["print"].clone();
            if seen(&dialog) {
                return dialog;
            }
            assert!(dialog["not_sliced"].is_null(), "{what}: {dialog}");
            assert!(began.elapsed() < PATIENCE, "{what}: {dialog}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let of = json!({ "part": "table" });
    run.invoke("print_dialog", json!({ "of": of })).unwrap();
    until("nobody accepted the overhang", &|dialog| {
        dialog["held"] == "not_checked"
    });
    let accept = json!({ "part": "table", "check": "overhang", "reason": "With supports" });
    run.edit("accept_warning", accept);
    let dialog = until("no job", &|dialog| dialog["job"].is_object());
    let job = &dialog["job"];
    println!("F-807 the job: {job}");
    assert_eq!(dialog["supports"], true);
    assert!(job["support_grams"].as_f64().unwrap() > 0.5, "{job}");
    assert_eq!(job["profile"]["printer"], "Bambu Lab P1S 0.4 nozzle");
    let warm = json!("bed_temperature_too_high_than_filament");
    assert!(job["warnings"].as_array().unwrap().contains(&warm), "{job}");

    let id = job["id"].clone();
    let png = run.invoke("print_picture", json!({ "job": id })).unwrap();
    let png = BASE64.decode(png.as_str().unwrap()).unwrap();
    if let Some(folder) = std::env::var_os("ACW_PICTURES") {
        std::fs::write(Path::new(&folder).join("table.png"), &png).unwrap();
    }
    let picture = png::Decoder::new(std::io::Cursor::new(png));
    let picture = picture.read_info().unwrap();
    assert!(picture.info().width >= 600, "{:?}", picture.info());

    let mut input = of.clone();
    input["job"] = id;
    let call = json!({ "tool": "start_print", "label": "Print", "input": input });
    let answer = run.invoke("export_call", call.clone()).unwrap();
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["measure"]["sent_to"], "Bambu Connect", "{answer}");
    let file = answer["measure"]["file"].as_str().unwrap();
    let links = opened.lock().unwrap().clone();
    assert_eq!(links.len(), 1);
    let name = file.rsplit('/').next().unwrap();
    assert!(links[0].contains(&format!("{name}&name=")), "{links:?}");
    let sent = std::fs::File::open(run.project.join(file)).unwrap();
    let mut sent = zip::ZipArchive::new(sent).unwrap();
    let mut read = |entry: &str| {
        let mut text = String::new();
        let mut entry = sent.by_name(entry).unwrap();
        std::io::Read::read_to_string(&mut entry, &mut text).unwrap();
        text
    };
    let about = read("Metadata/slice_info.config");
    let model = r#"key="printer_model_id" value="C12""#;
    assert!(about.contains(model), "{about}");
    let gcode = std::fs::read_to_string(dir.path().join("last.gcode")).unwrap();
    assert_eq!(read("Metadata/plate_1.gcode"), gcode);
    let status = run.slices()["parts"][0]["lifecycle"]["status"].clone();
    assert_eq!(status, "print_ready");

    // Closed, the same job starts nothing.
    run.invoke("print_dialog", json!({ "of": null })).unwrap();
    let answer = run.invoke("export_call", call).unwrap();
    assert_eq!(answer["error"]["field"], "job", "{answer}");
    assert_eq!(opened.lock().unwrap().len(), 1);
    run.stop();
}

/// ACW-153, "Done when" (F-513): the block round the seat of a 608 bearing
/// prints in under 20 minutes by the slicer's estimate, as the form shows
/// it, and in a fraction of the part's own time. Once the form is closed,
/// nothing slices it.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON and a slicer in ACW_SLICER"]
fn a_test_piece_of_a_bearings_seat_prints_in_under_twenty_minutes() {
    let dir = tempfile::tempdir().unwrap();
    let run = start(dir.path(), None);
    part(&run, "hub", &[(120.0, 80.0, 0.0, json!(16.0))]);
    run.edit(
        "add_hole",
        json!({ "part": "hub", "id": "seat", "intent": "The wheel runs on a 608",
                "on": { "face": "body_0.end" }, "kind": "bearing_seat", "size": "608",
                "at": [{ "id": "a", "at_mm": [-45, 0] }] }),
    );
    let ask = |choice: Value| {
        run.invoke("test_piece", json!({ "choice": choice }))
            .unwrap()
    };
    let asked = ask(json!({ "part": "hub", "feature": "seat" }));
    assert_eq!(asked["piece"]["error"], Value::Null, "{asked}");
    let piece = sliced("the test piece", || {
        run.slices()["slicing"]["test_piece"].clone()
    });
    println!("F-513 the block of a 608 seat: {}", piece["sliced"]);
    let time = number(&piece, "time_s");
    assert!((60.0..1200.0).contains(&time), "{time} s");
    let whole = of(&run, "hub");
    println!("F-513 its part: {}", whole["sliced"]);
    assert!(number(&whole, "time_s") > 3.0 * time, "{whole}");

    ask(Value::Null);
    assert_eq!(run.slices()["slicing"]["test_piece"], Value::Null);
    run.stop();
}

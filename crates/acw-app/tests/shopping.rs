//! ACW-129, "Done when" (AC-09): on a car that stands on its wheels, with
//! the real geometry worker, every part and every fastener is counted right,
//! the count follows an edit and its undo, the prices are there after the
//! app was closed, and the two files are in the project's `exports/`.
//!
//! The car is the one of the evaluation task `what-to-buy`: a chassis with
//! six M3 heat inserts, and a wheel with a 625 bearing on each side that
//! stands at four places. The test needs the worker's Python in
//! `ACW_PYTHON`, as those of `workflow.rs` do.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod window;

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use window::Run;

/// How long the test waits for what the kernel's first load may hold up.
const PATIENCE: Duration = Duration::from_secs(180);

/// The list, once every part that has a shape has its grams.
fn list(run: &Run) -> Value {
    let began = Instant::now();
    loop {
        let shown = run.slices()["shopping"].clone();
        let printed = shown["printed"].as_array().unwrap();
        if printed.iter().all(|row| row["missing"] != "waits") {
            return shown;
        }
        assert!(began.elapsed() < PATIENCE, "still rebuilding: {shown}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// What is to be bought: the key of each kind and how many of it.
fn bought(list: &Value) -> Vec<(String, u64)> {
    let rows = list["bought"].as_array().unwrap().iter();
    rows.map(|row| {
        (
            row["key"].as_str().unwrap().to_owned(),
            row["count"].as_u64().unwrap(),
        )
    })
    .collect()
}

/// The parts to print: each with how many of it.
fn printed(list: &Value) -> Vec<(&str, u64)> {
    let rows = list["printed"].as_array().unwrap().iter();
    rows.map(|row| {
        (
            row["part"].as_str().unwrap(),
            row["count"].as_u64().unwrap(),
        )
    })
    .collect()
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_car_is_counted_priced_and_exported() {
    let dir = tempfile::tempdir().unwrap();
    let run = window::start(dir.path(), None);
    let setup = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../eval/setup/car-to-buy-for.json"
    );
    let steps: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(setup).unwrap()).unwrap();
    for step in steps {
        run.edit(step["tool"].as_str().unwrap(), step["input"].clone());
    }
    let kind = |key: &str, count: u64| (key.to_owned(), count);
    let car = [
        kind("heat_insert.M3x5.7", 6),
        kind("screw.M3", 6),
        kind("bearing.625", 8),
    ];
    let shown = list(&run);
    assert_eq!(bought(&shown), car, "{shown:#}");
    assert_eq!(printed(&shown), [("chassis", 1), ("wheel", 4)]);
    // The grams of the part's own estimate (F-600), four times for the wheel.
    let grams = |row: usize, field: &str| shown["printed"][row][field].as_f64().unwrap();
    let wheel = run.part("wheel")["weight"]["mass_g"].as_f64().unwrap();
    assert_eq!(grams(1, "mass_g"), wheel);
    assert!((grams(1, "total_g") - 4.0 * wheel).abs() < 1e-9);
    let filament = &shown["filament"][0];
    let sum = grams(0, "total_g") + grams(1, "total_g");
    assert!((filament["mass_g"].as_f64().unwrap() - sum).abs() < 1e-9);

    // The motor and the four screws that hold the cover come with an edit,
    // and go with its undo.
    run.edit(
        "add_component",
        json!({ "part": "chassis", "id": "motor", "component": "hobbywing-quicrun-3652sl-g2",
                "on": { "face": "floor.end" }, "at_mm": [0, 0], "intent": "It drives the car" }),
    );
    run.edit(
        "add_standard_part",
        json!({ "part": "chassis", "id": "cover_screws", "kind": "screw", "size": "M3",
                "length_mm": 8, "on": { "face": "floor.end" }, "at": { "hole": "cover_inserts" },
                "intent": "They hold the cover" }),
    );
    let complete = [
        kind("heat_insert.M3x5.7", 6),
        kind("screw.M3.8", 6),
        kind("bearing.625", 8),
        kind("component.hobbywing-quicrun-3652sl-g2", 1),
    ];
    assert_eq!(bought(&list(&run)), complete);
    // A fifth wheel, as a spare: with its bearings.
    run.edit(
        "place_part",
        json!({ "part": "wheel", "place": "spare", "on": { "skeleton": "chassis_underside" },
                "anchor": { "face": "tyre.start" }, "intent": "A spare wheel" }),
    );
    let spare = list(&run);
    assert_eq!(printed(&spare), [("chassis", 1), ("wheel", 5)]);
    assert_eq!(bought(&spare)[2], kind("bearing.625", 10));
    let back = |cmd: &str| {
        let revision = run.slices()["project"]["revision"].clone();
        run.invoke(cmd, json!({ "based_on": revision })).unwrap();
    };
    back("edit_undo");
    assert_eq!(bought(&list(&run)), complete);
    back("edit_undo");
    assert_eq!(bought(&list(&run))[1], car[1]);
    back("edit_redo");

    run.edit(
        "set_prices",
        json!({ "items": [
            { "item": "bearing.625", "price": 6.9, "pack_count": 10, "supplier": "=Bearing shop" },
            { "item": "screw.M3.8", "price": 0.05 },
        ]}),
    );
    let export = |format: &str| {
        let exported = run
            .invoke(
                "export_call",
                json!({ "tool": "export_shopping_list", "label": "Export",
                        "input": { "format": format, "language": "en" } }),
            )
            .unwrap();
        assert_eq!(exported["ok"], true, "{exported}");
        let file = exported["measure"]["file"].as_str().unwrap().to_owned();
        let bytes = std::fs::read(run.project.join(&file)).unwrap();
        assert_eq!(exported["measure"]["bytes"], bytes.len());
        (file, bytes)
    };
    let (file, csv) = export("csv");
    assert_eq!(file, "exports/shopping-list.csv");
    let csv = String::from_utf8(csv).unwrap();
    // The supplier's name is no formula in the file.
    assert!(csv.contains("\"'=Bearing shop\""), "{csv}");
    assert!(csv.contains("\"625 bearing\",,8,"), "{csv}");
    let (file, xlsx) = export("xlsx");
    assert_eq!(file, "exports/shopping-list.xlsx");
    assert!(xlsx.starts_with(b"PK\x03\x04"));
    // The same list again is the same file (NF-09); one with another price
    // stands beside it.
    assert_eq!(export("xlsx"), (file, xlsx));
    run.edit("set_prices", json!({ "currency": "CHF" }));
    assert_eq!(export("xlsx").0, "exports/shopping-list-2.xlsx");

    // A month later the prices are there.
    let folder = run.project.to_str().unwrap();
    run.invoke("project_close", json!({})).unwrap();
    assert_eq!(run.slices()["shopping"]["bought"], json!([]));
    run.invoke("project_open", json!({ "folder": folder }))
        .unwrap();
    let again = list(&run);
    assert_eq!(bought(&again), complete);
    assert_eq!(again["currency"], "CHF");
    // One pack of ten bearings, and six screws at five cents each.
    assert_eq!(again["total"], 7.2);
    assert_eq!(
        again["unpriced"],
        json!([
            "heat_insert.M3x5.7",
            "component.hobbywing-quicrun-3652sl-g2"
        ])
    );
    run.stop();
}

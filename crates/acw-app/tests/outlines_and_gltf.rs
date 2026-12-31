//! ACW-140, "Done when" (F-703): the outline of a plate goes out as a DXF
//! and an SVG at its size, and a car as one glTF file with every part where
//! it stands, through the window's command and with the real geometry worker.
//!
//! The car is the one of the evaluation task `what-to-buy`: a chassis with
//! holes for six heat inserts, and a wheel that stands at four places. A
//! motor and six screws of ours come on the chassis. The test needs the worker's Python in
//! `ACW_PYTHON`, as those of `workflow.rs` do.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod window;

use serde_json::{Value, json};
use window::Run;

/// The answer to the window's call of `export@1`, and the file it names.
fn export(run: &Run, input: Value) -> (Value, Vec<u8>) {
    let call = json!({ "tool": "export", "label": "Export", "input": input });
    let answer = run.invoke("export_call", call).unwrap();
    assert_eq!(answer["ok"], true, "{answer:#}");
    let file = answer["measure"]["file"].as_str().unwrap();
    let bytes = std::fs::read(run.project.join(file)).unwrap();
    assert_eq!(answer["measure"]["bytes"], bytes.len());
    (answer, bytes)
}

/// The description at the start of a glTF file.
fn described(glb: &[u8]) -> Value {
    assert_eq!(&glb[..4], b"glTF");
    let long = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&glb[20..20 + long]).unwrap()
}

/// The pairs of a DXF file's lines: a code and its value.
fn pairs(dxf: &str) -> Vec<(&str, &str)> {
    let lines: Vec<&str> = dxf.lines().map(str::trim).collect();
    lines.chunks_exact(2).map(|two| (two[0], two[1])).collect()
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_car_goes_to_other_programs_as_outlines_and_as_gltf() {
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

    // The plate that carries the car, from below: 220 x 90 mm. The holes for
    // the inserts do not go through it, so it is more than a cut sheet.
    let below = json!({ "part": "chassis", "format": "dxf", "face": "floor.start" });
    let (answer, dxf) = export(&run, below);
    let outline = &answer["measure"]["outline"];
    assert_eq!(*outline, json!({ "size_mm": [220.0, 90.0], "holes": 0 }));
    assert_eq!(answer["warnings"][0]["code"], "NOT_A_PLATE", "{answer:#}");
    let version = answer["measure"]["version"].as_str().unwrap();
    assert_eq!(
        answer["measure"]["file"],
        format!("exports/Chassis-{version}-floor-start.dxf")
    );
    let text = String::from_utf8(dxf).unwrap();
    let at = pairs(&text);
    // In millimetres, and one closed line round four corners.
    let unit = at.iter().position(|pair| *pair == ("9", "$INSUNITS"));
    assert_eq!(at[unit.unwrap() + 1], ("70", "4"));
    let count = |what: &str| at.iter().filter(|pair| **pair == ("0", what)).count();
    assert_eq!((count("LWPOLYLINE"), count("CIRCLE")), (1, 0));
    assert!(at.contains(&("90", "4")));

    // From above there are the six round holes, which stay round.
    let above = json!({ "part": "chassis", "format": "dxf", "face": "floor.end" });
    let (answer, dxf) = export(&run, above);
    assert_eq!(answer["measure"]["outline"]["holes"], 6);
    let text = String::from_utf8(dxf).unwrap();
    let round = pairs(&text)
        .iter()
        .filter(|p| **p == ("0", "CIRCLE"))
        .count();
    assert_eq!(round, 6);

    // The wheel's rim, as an SVG at its size.
    let rim = json!({ "part": "wheel", "format": "svg", "face": "tyre.end" });
    let (answer, svg) = export(&run, rim);
    let size = &answer["measure"]["outline"]["size_mm"];
    assert_eq!(*size, json!([60.0, 60.0]));
    let svg = String::from_utf8(svg).unwrap();
    assert!(
        svg.contains(r#"width="60.0mm" height="60.0mm""#),
        "{}",
        &svg[..300.min(svg.len())]
    );

    // One part: its own body, 220 mm long, in one colour, without the motor.
    let (_, glb) = export(&run, json!({ "part": "chassis", "format": "glb" }));
    let alone = described(&glb);
    assert_eq!(alone["nodes"].as_array().unwrap().len(), 2);
    assert_eq!(alone["materials"].as_array().unwrap().len(), 1);
    assert_eq!(alone["accessors"][0]["max"][0], 110.0);

    // The car: the chassis and the wheel once each with what was bought for
    // them, and the wheel at its four places.
    let car = json!({ "format": "glb" });
    let (answer, glb) = export(&run, car.clone());
    assert_eq!(answer["warnings"], json!([]));
    let version = answer["measure"]["version"].as_str().unwrap();
    let file = format!("exports/assembly-{version}.glb");
    assert_eq!(answer["measure"]["file"], file);
    let all = described(&glb);
    let nodes = all["nodes"].as_array().unwrap();
    assert_eq!(nodes[0]["children"].as_array().unwrap().len(), 5);
    assert_eq!(all["meshes"].as_array().unwrap().len(), 2);
    // Two parts, the motor and the screws: four colours.
    assert_eq!(all["materials"].as_array().unwrap().len(), 4);
    let wheels: Vec<&Value> = nodes[1..].iter().filter(|n| n["mesh"] == 1).collect();
    let mut along: Vec<f64> = (wheels.iter())
        .map(|wheel| wheel["matrix"][12].as_f64().unwrap())
        .collect();
    along.sort_by(f64::total_cmp);
    assert_eq!(along.len(), 4);
    assert!((along[3] - along[0] - 300.0).abs() < 1e-6, "{along:?}");
    // The same car again is the same file (NF-09).
    assert_eq!(export(&run, car.clone()).0["measure"], answer["measure"]);

    // A part without a place is not in it, and the answer names it.
    run.edit("create_part", json!({ "part": "wing" }));
    let (answer, _) = export(&run, car);
    assert_eq!(answer["measure"]["file"], file);
    assert_eq!(answer["warnings"][0]["code"], "NOT_PLACED");
    let why = answer["warnings"][0]["message"].as_str().unwrap();
    assert!(why.contains("wing"), "{why}");
    run.stop();
}

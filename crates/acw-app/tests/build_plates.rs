//! ACW-177, "Done when" (F-511): twelve parts of a test car, a wheel among
//! them that stands at four corners, go on plates in the app with the real
//! geometry worker. No two pieces overlap, each keeps the slicer's distance,
//! the plates are the same every time, and the file of each plate holds
//! every piece where the window shows it. What a real slicer makes of a
//! plate's file is in `print_time.rs`.
//!
//! The tests need the worker's Python in `ACW_PYTHON`, as those of
//! `workflow.rs` do.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]
// The test prints what it measured to its own output; the app's lines
// pass the redaction filter (NF-13, crates/acw-app/clippy.toml).
#![allow(clippy::disallowed_macros)]

mod window;

use std::io::Read as _;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use window::Run;

/// How long the test waits for what the kernel's first load may hold up.
const PATIENCE: Duration = Duration::from_secs(180);

/// What PrusaSlicer keeps between two parts by default, in mm.
const APART_MM: f64 = 6.0;
/// What a part with supports keeps free on each of its sides, in mm.
const SUPPORTS_MM: f64 = 12.0;
/// What Bambu Studio keeps to the corner of the filament cutter, in mm.
/// OrcaSlicer refuses a plate where a part touches it.
const ZONE_MM: f64 = 1.0;
/// What two numbers of the kernel may differ by, in mm.
const NOISE_MM: f64 = 0.01;
/// How much larger the outline of a long part may be than the part, in mm.
const MESH_MM: f64 = 0.5;

fn rect(length: f64, width: f64) -> Value {
    json!([{ "id": "r", "rect": { "centre_mm": [0, 0], "length_mm": length, "width_mm": width } }])
}

/// A new part: `outline` extruded upward by `height`.
fn part(run: &Run, part: &str, outline: Value, height: f64) {
    run.edit("create_part", json!({ "part": part }));
    run.edit(
        "add_sketch",
        json!({ "part": part, "id": "outline", "intent": "Its outline",
                "on": { "plane": "XY" }, "entities": outline }),
    );
    run.edit(
        "add_extrude",
        json!({ "part": part, "id": "body", "intent": "Its body", "profile": "outline",
                "distance_mm": height, "operation": "new" }),
    );
}

/// Twelve parts of a car. The wheel stands at its four corners, the bumper
/// is of PETG, the end plate prints on its side, and the pylon needs
/// supports.
fn car(run: &Run) {
    part(run, "floor_front", rect(200.0, 110.0), 4.0);
    part(run, "floor_rear", rect(200.0, 110.0), 4.0);
    part(run, "nose", rect(120.0, 50.0), 40.0);
    part(run, "side_pod", rect(110.0, 45.0), 40.0);
    part(run, "front_wing", rect(180.0, 50.0), 12.0);
    part(run, "rear_wing", rect(160.0, 40.0), 12.0);
    part(run, "endplate", rect(60.0, 3.0), 40.0);
    part(run, "engine_cover", rect(140.0, 60.0), 35.0);
    part(run, "motor_mount", rect(40.0, 60.0), 30.0);
    let arm =
        json!([{ "id": "s", "slot": { "from_mm": [0, 0], "to_mm": [60, 45], "width_mm": 14 } }]);
    part(run, "wishbone", arm, 6.0);
    part(run, "bumper", rect(150.0, 20.0), 8.0);
    let tyre = json!([{ "id": "c", "circle": { "centre_mm": [0, 0], "d_mm": 62 } }]);
    part(run, "wheel", tyre, 26.0);

    run.edit(
        "set_orientation",
        json!({ "part": "endplate", "face": "body.side[r.north]" }),
    );
    // The user picks the material in a dialog, which is the confirmation.
    run.change(
        "edit_call",
        json!({ "tool": "set_target", "input": { "part": "bumper", "material": "petg" },
                "label": "Make the bumper of PETG", "confirmed": true }),
    );
    // A roof on the mount that hangs over, which the user prints with
    // supports.
    run.edit(
        "add_sketch",
        json!({ "part": "motor_mount", "id": "roof_outline", "intent": "The roof over the motor",
                "on": { "plane": "XY", "offset_mm": 30 }, "entities": rect(60.0, 60.0) }),
    );
    run.edit(
        "add_extrude",
        json!({ "part": "motor_mount", "id": "roof", "intent": "It keeps the dirt off",
                "profile": "roof_outline", "distance_mm": 4, "operation": "add" }),
    );
    run.edit(
        "accept_warning",
        json!({ "part": "motor_mount", "check": "overhang", "reason": "Print it with supports" }),
    );

    run.edit(
        "set_skeleton",
        json!({ "name": "middle", "point_mm": [0, 0, 0], "intent": "The middle of the car" }),
    );
    for (corner, x, y) in [("fl", 1, 1), ("fr", 1, -1), ("rl", -1, 1), ("rr", -1, -1)] {
        run.edit(
            "place_part",
            json!({ "part": "wheel", "place": format!("wheel_{corner}"), "on": { "skeleton": "middle" },
                    "offset_mm": [130 * x, 80 * y, 31], "turn_deg": [90, 0, 0], "intent": "A corner of the car" }),
        );
    }
}

fn plates(run: &Run) -> Value {
    run.slices()["build_plates"].clone()
}

/// What there is to arrange, once every part passed its checks.
fn ready(run: &Run, parts: usize) -> Value {
    let began = Instant::now();
    loop {
        let now = plates(run)["to_arrange"].clone();
        if now.as_array().unwrap().len() == parts {
            return now;
        }
        assert!(began.elapsed() < PATIENCE, "not ready: {now}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The button "Plate": what is ready, `parts` parts, goes on plates.
fn arrange(run: &Run, parts: usize) -> Value {
    let pieces: Vec<Value> = ready(run, parts)
        .as_array()
        .unwrap()
        .iter()
        .map(|part| json!({ "part": part["part"], "count": part["count"] }))
        .collect();
    let began = Instant::now();
    let measure = run.edit("arrange_plates", json!({ "pieces": pieces }));
    println!("F-511 {parts} parts arranged in {:?}", began.elapsed());
    assert_eq!(measure["left"], json!([]));
    plates(run)["plates"].clone()
}

/// A box on a plate: from and to along X, then along Y.
type Rect = [[f64; 2]; 2];

fn around(at: [f64; 2], size: [f64; 2]) -> Rect {
    [0, 1].map(|i| [at[i] - size[i] / 2.0, at[i] + size[i] / 2.0])
}

/// The air between two boxes along the axis that has more of it. Below zero
/// they overlap.
fn air(a: &Rect, b: &Rect) -> f64 {
    let along = |i: usize| (a[i][0] - b[i][1]).max(b[i][0] - a[i][1]);
    along(0).max(along(1))
}

fn two(value: &Value) -> [f64; 2] {
    serde_json::from_value(value.clone()).unwrap()
}

/// Each piece of `plate`: its part, and its box as the window shows it.
fn shown(plate: &Value) -> Vec<(String, Rect)> {
    let pieces = plate["pieces"].as_array().unwrap();
    pieces
        .iter()
        .map(|piece| {
            assert_eq!(piece["in_the_way"], json!([]), "{piece}");
            let rect = around(two(&piece["at_mm"]), two(&piece["size_mm"]));
            (piece["part"].as_str().unwrap().to_owned(), rect)
        })
        .collect()
}

/// The box of every mesh in the plate's file `file`, where the file puts it.
/// Each stands on the plate.
fn in_file(file: &Path) -> Vec<Rect> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(file).unwrap()).unwrap();
    let mut model = String::new();
    zip.by_name("3D/3dmodel.model")
        .unwrap()
        .read_to_string(&mut model)
        .unwrap();
    let value = |tag: &str, key: &str| -> Option<String> {
        let from = tag.find(&format!(" {key}=\""))? + key.len() + 3;
        tag[from..].split('"').next().map(str::to_owned)
    };
    let number = |tag: &str, key: &str| value(tag, key).unwrap().parse::<f64>().unwrap();
    let tags = |text: &str, name: &str| -> Vec<String> {
        let open = format!("<{name} ");
        let found = text.split(open.as_str()).skip(1);
        found
            .map(|rest| format!(" {}", rest.split('>').next().unwrap()))
            .collect()
    };
    let objects: Vec<(String, Vec<[f64; 3]>)> = model
        .split("<object ")
        .skip(1)
        .map(|rest| {
            let body = rest.split("</object>").next().unwrap();
            let id = value(&format!(" {body}"), "id").unwrap();
            let points = tags(body, "vertex");
            let points = points.iter().map(|v| ["x", "y", "z"].map(|k| number(v, k)));
            (id, points.collect())
        })
        .collect();
    tags(&model, "item")
        .iter()
        .map(|item| {
            let id = value(item, "objectid").unwrap();
            let moved: Vec<f64> = value(item, "transform")
                .unwrap()
                .split(' ')
                .map(|n| n.parse().unwrap())
                .collect();
            let (_, points) = objects.iter().find(|(own, _)| *own == id).unwrap();
            assert!(!points.is_empty(), "object {id} has no mesh of its own");
            let along = |i: usize| {
                let ends = points
                    .iter()
                    .map(|p| moved[9 + i] + (0..3).map(|k| p[k] * moved[3 * k + i]).sum::<f64>());
                ends.fold([f64::MAX, f64::MIN], |[low, high], v| {
                    [low.min(v), high.max(v)]
                })
            };
            assert!(along(2)[0].abs() < NOISE_MM, "object {id} is off the plate");
            [along(0), along(1)]
        })
        .collect()
}

/// What `tool` answers, which writes a file for the slicer.
fn for_slicer(run: &Run, tool: &str, input: Value) -> Value {
    let done = run
        .invoke(
            "export_call",
            json!({ "tool": tool, "input": input, "label": "For the slicer" }),
        )
        .unwrap();
    assert_eq!(done["ok"], true, "{done}");
    assert_eq!(done["warnings"], json!([]), "{done}");
    done["measure"].clone()
}

fn written(run: &Run, measure: &Value) -> std::path::PathBuf {
    run.project.join(measure["file"].as_str().unwrap())
}

fn export(run: &Run, plate: &Value) -> std::path::PathBuf {
    let input = json!({ "plate": plate["number"] });
    written(run, &for_slicer(run, "export_plate", input))
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn twelve_parts_of_a_car_lie_on_plates_as_the_file_has_them() {
    let dir = tempfile::tempdir().unwrap();
    let run = window::start(dir.path(), None);
    car(&run);
    let laid = arrange(&run, 12);
    let all = laid.as_array().unwrap();
    for plate in all {
        let material = plate["target"]["material"]["name"].as_str().unwrap();
        let pieces = shown(plate);
        // F-509: a slicer opens it as the window shows it.
        assert_eq!(plate["in_slicer"], Value::Null, "{plate}");
        println!(
            "F-511 plate {} of {material}: {pieces:.0?}",
            plate["number"]
        );
        // Its check found an overhang on this one alone.
        for piece in plate["pieces"].as_array().unwrap() {
            assert_eq!(piece["supports"], piece["part"] == "motor_mount", "{piece}");
        }
        // One material per plate (F-800).
        for (part, _) in &pieces {
            assert_eq!(material == "PETG", part == "bumper", "{part}");
        }
        let reach = |part: &str| match part {
            "motor_mount" => SUPPORTS_MM,
            _ => APART_MM / 2.0,
        };
        for (n, (part, rect)) in pieces.iter().enumerate() {
            for (other, beside) in &pieces[n + 1..] {
                let air = air(rect, beside);
                let least = reach(part) + reach(other);
                assert!(air > least - NOISE_MM, "{air} mm from {part} to {other}");
            }
            let size = two(&plate["plate"]["size_mm"]);
            let inside = |i: usize| rect[i][0] > -NOISE_MM && rect[i][1] < size[i] + NOISE_MM;
            assert!(inside(0) && inside(1), "{part} is off the plate");
            for zone in plate["plate"]["zones"].as_array().unwrap() {
                let (low, high) = (two(&zone["min_mm"]), two(&zone["max_mm"]));
                let zone = [0, 1].map(|i| [low[i], high[i]]);
                let air = air(rect, &zone);
                assert!(air > ZONE_MM - NOISE_MM, "{part} lies {air} mm from a zone");
            }
        }
    }
    let count = |part: &str| {
        let pieces = all.iter().flat_map(shown);
        pieces.filter(|(own, _)| own == part).count()
    };
    assert_eq!((count("wheel"), count("nose")), (4, 1));
    let total: usize = all.iter().map(|plate| shown(plate).len()).sum();
    assert_eq!(total, 15, "each part once, and the wheel four times");
    // Eleven parts of PLA with three more wheels take three plates, and the
    // bumper has one of its own.
    assert_eq!(all.len(), 4, "{laid}");
    // The end plate lies on its side, so it is 40 mm deep and not 3 mm.
    let (_, endplate) = all
        .iter()
        .flat_map(shown)
        .find(|(part, _)| part == "endplate")
        .unwrap();
    let mut lengths = endplate.map(|[from, to]| (to - from).round());
    lengths.sort_by(f64::total_cmp);
    assert_eq!(lengths, [40.0, 60.0]);

    // The file has every piece where the window shows it.
    for plate in all {
        let file = export(&run, plate);
        let mut there = in_file(&file);
        for (part, rect) in shown(plate) {
            let same = |own: &Rect| {
                let far = (0..2).flat_map(|i| (0..2).map(move |k| (own[i][k] - rect[i][k]).abs()));
                far.fold(0.0, f64::max) < NOISE_MM
            };
            let at = there.iter().position(same);
            let at = at.unwrap_or_else(|| panic!("no {part} at {rect:?} in {there:?}"));
            there.remove(at);
        }
        assert!(there.is_empty(), "more in the file: {there:?}");
        // The file makes the parts on the plate print-ready (F-900).
        for (part, _) in shown(plate) {
            assert_eq!(run.status(&part), "print_ready", "{part}");
        }
        // The same plate again is the same file (NF-09).
        let bytes = std::fs::read(&file).unwrap();
        let again = export(&run, plate);
        assert_eq!(std::fs::read(again).unwrap(), bytes);
    }

    // Undone and arranged again it is the same, and so it is in another
    // project with the same parts.
    let revision = run.slices()["project"]["revision"].clone();
    run.invoke("edit_undo", json!({ "based_on": revision, "to": null }))
        .unwrap();
    assert_eq!(plates(&run)["plates"], json!([]));
    let bare = |mut plates: Value| {
        for plate in plates.as_array_mut().unwrap() {
            plate.as_object_mut().unwrap().remove("prepared");
        }
        plates
    };
    assert_eq!(bare(arrange(&run, 12)), bare(laid.clone()));
    run.stop();
    let other = tempfile::tempdir().unwrap();
    let run = window::start(other.path(), None);
    car(&run);
    assert_eq!(bare(arrange(&run, 12)), bare(laid.clone()));
    run.stop();
}

/// The outline of a part with these corners.
fn lines(corners: &[[f64; 2]]) -> Value {
    let next = corners.iter().cycle().skip(1);
    let lines = corners.iter().zip(next).enumerate();
    lines
        .map(|(n, (from, to))| {
            json!({ "id": format!("l{n}"), "line": { "from_mm": from, "to_mm": to } })
        })
        .collect()
}

/// That `file` holds one piece, where the window shows it: at `rect`. The
/// window shows a turned piece a little larger than it is, by how far a mesh
/// may lie off the part's surface.
fn holds_it_there(file: &Path, rect: &Rect) {
    let there = in_file(file);
    assert_eq!(there.len(), 1);
    for (now, shown) in there[0].iter().zip(rect) {
        let more = [now[0] - shown[0], shown[1] - now[1]];
        let close = more.iter().all(|mm| (-NOISE_MM..MESH_MM).contains(mm));
        assert!(close, "{there:?} is not {rect:?}");
    }
}

/// ACW-281 (F-802): a beam longer than the plate passes its checks, since it
/// fits on the slant. It gets a plate to itself, and its files hold it as the
/// window shows it. A longer one with slender ends fits by its outline, where
/// its box does not. A small one the user turns by hand is where the window
/// shows it too.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_part_longer_than_the_plate_lies_on_the_slant_in_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let run = window::start(dir.path(), None);
    part(&run, "beam", rect(277.0, 80.2), 20.0);
    let corners = [
        [-165.0, -3.0],
        [0.0, -30.0],
        [165.0, -3.0],
        [165.0, 3.0],
        [0.0, 30.0],
        [-165.0, 3.0],
    ];
    part(&run, "blade", lines(&corners), 4.0);
    let corners = [
        [0.0, 0.0],
        [90.0, 0.0],
        [90.0, 20.0],
        [20.0, 20.0],
        [20.0, 90.0],
        [0.0, 90.0],
    ];
    part(&run, "elbow", lines(&corners), 5.0);

    let laid = arrange(&run, 3);
    let all = laid.as_array().unwrap();
    assert_eq!(all.len(), 3, "{laid}");
    for name in ["beam", "blade"] {
        let checks = run.slices()["checks"].clone();
        let checks = checks.as_array().unwrap().iter();
        let of_part = checks.clone().find(|c| c["part"] == name).unwrap();
        let results = of_part["results"].as_array().unwrap();
        let volume = results.iter().find(|r| r["check"] == "build_volume");
        let turn = volume.unwrap()["turn_deg"].as_u64().unwrap();
        assert_eq!(volume.unwrap()["status"], "pass");
        // The plate's front left corner is the filament cutter's.
        assert_eq!(turn, if name == "beam" { 45 } else { 135 });

        let plate = all.iter().find(|p| p["pieces"][0]["part"] == name).unwrap();
        assert_eq!(plate["pieces"].as_array().unwrap().len(), 1);
        assert_eq!(plate["pieces"][0]["turn_deg"].as_u64(), Some(turn));
        assert_eq!(plate["in_slicer"], Value::Null, "{plate}");
        let (_, rect) = shown(plate).remove(0);
        assert!(rect.iter().all(|[low, high]| *low > 0.0 && *high < 256.0));
        let own = for_slicer(&run, "export_slicer_3mf", json!({ "part": name }));
        assert_eq!(own["turn_deg"].as_u64(), Some(turn), "{own}");
        for file in [export(&run, plate), written(&run, &own)] {
            holds_it_there(&file, &rect);
        }
    }

    let of_elbow = |p: &&Value| p["pieces"][0]["part"] == "elbow";
    let number = all.iter().find(of_elbow).unwrap()["number"].clone();
    run.edit(
        "change_plates",
        json!({ "place": { "part": "elbow", "copy": 1, "plate": number, "turn_deg": 45 } }),
    );
    let now = plates(&run)["plates"].clone();
    let plate = now.as_array().unwrap().iter().find(of_elbow).unwrap();
    assert_eq!(plate["pieces"][0]["turn_deg"], 45);
    holds_it_there(&export(&run, plate), &shown(plate).remove(0).1);
    run.stop();
}

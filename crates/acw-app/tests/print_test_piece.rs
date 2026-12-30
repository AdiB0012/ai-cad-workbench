//! ACW-153, "Done when" (F-513): a block round the seat of a 608 bearing, cut
//! by the real geometry worker, has the same seat, the same material round
//! it and the same direction as the part that is printed later.
//! "Too tight" on it changes the seat in the part, as one undo step. And a
//! joint of two parts, whose sides go onto one plate. How long the block
//! takes to print is in `print_time.rs`.
//!
//! The tests need the worker's Python in `ACW_PYTHON`, as those of
//! `workflow.rs` do.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod window;

use std::io::Read as _;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use window::Run;

/// How long the test waits for the kernel's first load and the checks.
const PATIENCE: Duration = Duration::from_secs(180);
/// What two numbers of the kernel may differ by, in mm.
const NOISE_MM: f64 = 0.01;
/// What stays beside what the block is cut round, in mm
/// (`acw_rules::test_piece`).
const SIDE_MM: f64 = 5.0;
/// From the middle of the hub's seat to its nearest end, in mm.
const EDGE_MM: f64 = 15.0;

/// A plate `part` of `size`, with its lower face on the XY plane.
fn plate(run: &Run, part: &str, [length, width, height]: [f64; 3]) {
    run.edit("create_part", json!({ "part": part }));
    run.edit(
        "add_sketch",
        json!({ "part": part, "id": "outline", "intent": "The plate's outline",
                "on": { "plane": "XY" },
                "entities": [{ "id": "r", "rect": { "centre_mm": [0, 0], "length_mm": length, "width_mm": width } }] }),
    );
    run.edit(
        "add_extrude",
        json!({ "part": part, "id": "body", "intent": "The plate", "profile": "outline",
                "distance_mm": height, "operation": "new" }),
    );
}

/// What a tool that writes a file answers.
fn export(run: &Run, tool: &str, input: Value) -> Value {
    let call = json!({ "tool": tool, "input": input, "label": "For the slicer" });
    let done = run.invoke("export_call", call).unwrap();
    assert_eq!(done["ok"], true, "{done}");
    done
}

/// The corners of every body in the slicer file that `done` names, where the
/// file puts them on the plate.
fn bodies(run: &Run, done: &Value) -> Vec<Vec<[f64; 3]>> {
    let file = run.project.join(done["measure"]["file"].as_str().unwrap());
    let mut zip = zip::ZipArchive::new(std::fs::File::open(file).unwrap()).unwrap();
    let mut model = String::new();
    zip.by_name("3D/3dmodel.model")
        .unwrap()
        .read_to_string(&mut model)
        .unwrap();
    let value = |tag: &str, key: &str| -> String {
        let from = tag.find(&format!(" {key}=\"")).unwrap() + key.len() + 3;
        tag[from..].split('"').next().unwrap().to_owned()
    };
    let tags = |text: &str, name: &str| -> Vec<String> {
        let open = format!("<{name} ");
        let found = text.split(open.as_str()).skip(1);
        found
            .map(|rest| format!(" {}", rest.split('>').next().unwrap()))
            .collect()
    };
    let object = |id: &str| {
        let mut all = model.split("<object ").skip(1);
        let own = all.find(|rest| value(&format!(" {rest}"), "id") == id);
        own.unwrap().split("</object>").next().unwrap()
    };
    let placed = |item: &String| {
        let moved = value(item, "transform");
        let moved: Vec<f64> = moved.split(' ').map(|n| n.parse().unwrap()).collect();
        let corner = |tag: &String| {
            let p = ["x", "y", "z"].map(|key| value(tag, key).parse::<f64>().unwrap());
            [0, 1, 2].map(|i| moved[9 + i] + (0..3).map(|k| p[k] * moved[3 * k + i]).sum::<f64>())
        };
        let own = object(&value(item, "objectid"));
        tags(own, "vertex").iter().map(corner).collect()
    };
    tags(&model, "item").iter().map(placed).collect()
}

/// From where to where `body` goes along an axis.
fn along(body: &[[f64; 3]], axis: usize) -> [f64; 2] {
    let ends = body.iter().map(|p| p[axis]);
    ends.fold([f64::MAX, f64::MIN], |[low, high], v| {
        [low.min(v), high.max(v)]
    })
}

/// The heights over the plate at which the upright round wall of diameter
/// `across` round `middle` begins and ends in `body`, or nothing where there
/// is none: a few corners of another face may be as far from `middle`.
fn round_wall(body: &[[f64; 3]], across: f64, middle: [f64; 2]) -> Vec<f64> {
    let on = |p: &&[f64; 3]| {
        ((p[0] - middle[0]).hypot(p[1] - middle[1]) - across / 2.0).abs() < NOISE_MM
    };
    let mut heights: Vec<f64> = body.iter().filter(on).map(|p| p[2]).collect();
    if heights.len() < 30 {
        return Vec::new();
    }
    heights.sort_by(f64::total_cmp);
    heights.dedup_by(|a, b| (*a - *b).abs() < NOISE_MM);
    heights
}

/// The diameter of the hole `feature` in the committed part, as the kernel
/// measures its wall.
fn diameter(run: &Run, part: &str, feature: &str) -> f64 {
    let wall = json!({ "part": part, "what": "radius",
                       "refs": [{ "face": format!("{feature}[a].wall") }] });
    let answer = run
        .invoke("read_call", json!({ "tool": "measure", "input": wall }))
        .unwrap();
    assert_eq!(answer["ok"], true, "{answer}");
    2.0 * answer["measure"]["radius_mm"].as_f64().unwrap()
}

fn near(got: f64, want: f64) {
    assert!((got - want).abs() < NOISE_MM, "{got} is not {want}");
}

/// Waits until the checks of every part are done, so nothing changes the
/// slices any more by itself.
fn settled(run: &Run) {
    let began = Instant::now();
    loop {
        let checks = run.slices()["checks"].clone();
        let mut parts = checks.as_array().unwrap().iter();
        if parts.all(|part| part["state"] == "checked") {
            return;
        }
        assert!(began.elapsed() < PATIENCE, "{checks}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The hub of a wheel: thick enough for the seat, with a thin wall on one
/// side of it and a lot of material on the other. It prints with the seat
/// down.
fn hub(run: &Run) {
    plate(run, "hub", [120.0, 80.0, 16.0]);
    run.edit(
        "add_hole",
        json!({ "part": "hub", "id": "seat", "intent": "The wheel runs on a 608",
                "on": { "face": "body.end" }, "kind": "bearing_seat", "size": "608",
                "at": [{ "id": "a", "at_mm": [-45, 0] }] }),
    );
    run.edit(
        "set_orientation",
        json!({ "part": "hub", "face": "body.end" }),
    );
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_bearings_seat_prints_as_in_the_part_and_too_tight_corrects_it() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = window::start(dir.path(), None);
    hub(&run);
    settled(&run);
    let before = diameter(&run, "hub", "seat");
    let status = run.status("hub");
    let shopping = run.slices()["shopping"].clone();

    // The form shows the block, and the file has it as the part's own has
    // the seat.
    let choice = json!({ "part": "hub", "feature": "seat" });
    let asked = run
        .invoke("test_piece", json!({ "choice": choice }))
        .unwrap();
    let piece = &asked["piece"];
    assert_eq!(piece["error"], Value::Null, "{piece}");
    assert_eq!(piece["tries"][0]["kind"], "bearing_seat");
    assert!(piece["blocks"][0]["png"].is_string(), "{piece}");
    let done = export(&run, "export_test_piece", choice.clone());
    let block = &bodies(&run, &done)[0];
    let whole = export(&run, "export_slicer_3mf", json!({ "part": "hub" }));
    let whole = &bodies(&run, &whole)[0];

    // Turned over about either axis, the seat is near one end or the other.
    // The hub ends 15 mm from its middle, which leaves less than 4 mm of
    // wall there: the block has that very wall.
    let seat_of = |body: &[[f64; 3]]| {
        let ([left, right], [front, back]) = (along(body, 0), along(body, 1));
        let middle = f64::midpoint(front, back);
        [left + EDGE_MM, right - EDGE_MM]
            .into_iter()
            .map(|x| round_wall(body, before, [x, middle]))
            .find(|heights| !heights.is_empty())
            .expect("no seat 15 mm from an end")
    };
    // The same heights of the same wall over the plate: the seat opens down
    // in both, 7 mm deep.
    let (own, there) = (seat_of(block), seat_of(whole));
    assert_eq!(own.len(), there.len(), "{own:?} {there:?}");
    for (own, part) in own.iter().zip(&there) {
        near(*own, *part);
    }
    near(own[0], 0.0);
    // On the other sides, and over the seat, the block keeps 5 mm of the
    // part.
    let size = [0, 1, 2].map(|axis| along(block, axis)[1] - along(block, axis)[0]);
    near(size[0], EDGE_MM + before / 2.0 + SIDE_MM);
    near(size[1], before + 2.0 * SIDE_MM);
    near(size[2], own.last().unwrap() + SIDE_MM);
    near(along(block, 2)[0], 0.0);

    // Its print is no print of the part.
    let record = run.edit("record_test_piece", choice)["records"][0].clone();
    assert_eq!(run.status("hub"), status);
    assert_eq!(run.slices()["shopping"], shopping);
    let print = run.part("hub")["prints"][0].clone();
    assert_eq!(print["test_piece"], json!(["seat"]), "{print}");
    assert_eq!(print["asks"], true, "{print}");

    let tight = json!([{ "feature": "seat", "fit": "too_tight" }]);
    run.edit(
        "report_fit",
        json!({ "record": record["record"], "fits": tight }),
    );
    let steps = run.undo().as_array().unwrap().len();
    run.edit("propose_fit_correction", json!({ "part": "hub" }));
    assert!(diameter(&run, "hub", "seat") > before + 0.09);
    assert_eq!(run.part("hub")["prints"][0]["outdated"], true);
    assert_eq!(run.undo().as_array().unwrap().len(), steps + 1);
    let based_on = run.slices()["project"]["revision"].clone();
    run.invoke("edit_undo", json!({ "based_on": based_on }))
        .unwrap();
    near(diameter(&run, "hub", "seat"), before);
    run.stop();
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn both_sides_of_a_joint_go_onto_one_plate() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = window::start(dir.path(), None);
    for (part, id, end) in [("mount", "socket", "hole"), ("arm", "axle", "pin")] {
        plate(&run, part, [80.0, 50.0, 12.0]);
        run.edit(
            "add_pin",
            json!({ "part": part, "id": id, "intent": "The arm turns in the mount",
                    "on": { "face": "body.end" }, "end": end, "diameter_mm": 6, "length_mm": 8,
                    "fit": "sliding", "at": [{ "id": "a", "at_mm": [0, 0] }] }),
        );
    }
    settled(&run);
    // Asked for by the pin, it is reported on the hole: that one takes the
    // room.
    let choice = json!({ "part": "arm", "feature": "axle" });
    let done = export(&run, "export_test_piece", choice.clone());
    let names = |rows: &Value| -> Vec<(Value, Value)> {
        let rows = rows.as_array().unwrap().iter();
        rows.map(|r| (r["part"].clone(), r["feature"].clone()))
            .collect()
    };
    let sides = [
        (json!("arm"), json!("axle")),
        (json!("mount"), json!("socket")),
    ];
    assert_eq!(names(&done["measure"]["blocks"]), sides);
    let two = bodies(&run, &done);
    assert_eq!(two.len(), 2);
    let gap = |axis: usize| {
        let [a, b] = [0, 1].map(|i| along(&two[i], axis));
        (a[0] - b[1]).max(b[0] - a[1])
    };
    assert!(gap(0).max(gap(1)) > 5.0, "the blocks lie on each other");

    let records = run.edit("record_test_piece", choice)["records"].clone();
    assert_eq!(records.as_array().unwrap().len(), 1, "{records}");
    assert_eq!(records[0]["part"], "mount");
    assert_eq!(records[0]["features"], json!(["socket"]));
    assert_eq!(run.part("arm")["prints"], json!([]));

    // A peg that sticks out of the arm's side hangs over, and the hole it
    // goes into prints upright: only one of the blocks needs supports.
    for (part, id, face, at_mm, end) in [
        ("arm", "peg", "body.side[r.north]", [20, -6], "pin"),
        ("mount", "eye", "body.end", [20, 0], "hole"),
    ] {
        run.edit(
            "add_pin",
            json!({ "part": part, "id": id, "intent": "The arm hangs in the mount",
                    "on": { "face": face }, "end": end, "diameter_mm": 7, "length_mm": 8,
                    "fit": "sliding", "at": [{ "id": "a", "at_mm": at_mm }] }),
        );
    }
    settled(&run);
    let choice = json!({ "choice": { "part": "arm", "feature": "peg" } });
    let shown = run.invoke("test_piece", choice).unwrap()["piece"].clone();
    let needs = shown["blocks"].as_array().unwrap().iter();
    let needs: Vec<_> = needs
        .map(|block| (block["part"].clone(), block["supports"].clone()))
        .collect();
    let expected = [(json!("arm"), json!(true)), (json!("mount"), json!(false))];
    assert_eq!(needs, expected, "{}", shown["error"]);
    run.stop();
}

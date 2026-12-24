//! Which placed parts run into each other, in the app with the real geometry
//! worker (ACW-107, F-112): a wheel in the chassis with its volume, one with
//! too little air, and an assembly of 30 parts that is compared again within
//! a second after one of them moved.
//!
//! The tests need the worker's Python in `ACW_PYTHON`, as those of
//! `workflow.rs` do.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]
// The test prints what it measured to its own output; the app's lines
// pass the redaction filter (NF-13, crates/acw-app/clippy.toml).
#![allow(clippy::disallowed_macros)]

mod window;

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use window::Run;

/// How long the test waits for what the kernel's first load may hold up.
const PATIENCE: Duration = Duration::from_secs(180);

/// How long an assembly of 30 parts may take to be compared again after one
/// of them moved (ACW-107, "Done when").
const AGAIN: Duration = Duration::from_secs(1);

/// The app without a model.
struct Assembly {
    run: Run,
}

impl Assembly {
    fn new(dir: &Path) -> Self {
        let assembly = Self {
            run: window::start(dir, None),
        };
        assembly.edit(
            "set_skeleton",
            json!({ "name": "middle", "point_mm": [0, 0, 0], "intent": "The middle of the car" }),
        );
        assembly
    }

    fn edit(&self, tool: &str, input: Value) -> Value {
        self.run.edit(tool, input)
    }

    /// A new part `part` with one body, extruded from `outline` upward.
    fn part(&self, part: &str, outline: Value, height: f64) {
        self.edit("create_part", json!({ "part": part }));
        self.edit(
            "add_sketch",
            json!({ "part": part, "id": "outline", "intent": "Its outline",
                    "on": { "plane": "XY" }, "entities": outline }),
        );
        self.edit(
            "add_extrude",
            json!({ "part": part, "id": "body", "intent": "Its body", "profile": "outline",
                    "distance_mm": height, "operation": "new" }),
        );
    }

    /// Puts `part` at `place`, its origin at `at` from the middle and turned
    /// by `turn`.
    fn place(&self, place: &str, part: &str, at: [f64; 3], turn: [f64; 3]) {
        self.edit(
            "place_part",
            json!({ "part": part, "place": place, "on": { "skeleton": "middle" },
                    "offset_mm": at, "turn_deg": turn, "intent": "Its place in the car" }),
        );
    }

    /// The collisions as the window shows them, once every pair of the model
    /// has its answer.
    fn compared(&self) -> Value {
        let began = Instant::now();
        loop {
            let shown = self.run.slices()["collisions"].clone();
            if shown["state"] == "checked" {
                return shown;
            }
            assert!(began.elapsed() < PATIENCE, "still comparing: {shown}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits until every part's print checks have their results.
    fn printable(&self) {
        let began = Instant::now();
        let busy =
            |part: &Value| part["state"] == "checking" || part["orientation"]["scoring"] == true;
        while self.run.slices()["checks"]
            .as_array()
            .unwrap()
            .iter()
            .any(busy)
        {
            assert!(began.elapsed() < PATIENCE, "still checking");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn names(finding: &Value) -> [String; 2] {
    ["a", "b"].map(|side| finding[side]["place"].as_str().unwrap().to_owned())
}

/// ACW-107, "Done when": a wheel pushed 1 mm into the chassis is found with
/// the right volume, one with 0.3 mm of air at a clearance of 0.5 mm, and
/// undoing the move takes the finding away.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_wheel_in_the_chassis_is_found_with_its_volume() {
    let dir = tempfile::tempdir().unwrap();
    let car = Assembly::new(dir.path());
    // The floor is 10 mm thick and ends at y = 50. The wheel's inner side
    // stands on it, its axle along Y and level with the floor's middle.
    car.part(
        "floor",
        json!([{ "id": "r", "rect": { "centre_mm": [0, 0], "length_mm": 200, "width_mm": 100 } }]),
        10.0,
    );
    car.part(
        "wheel",
        json!([{ "id": "tire", "circle": { "centre_mm": [0, 0], "d_mm": 60 } }]),
        20.0,
    );
    car.place("floor", "floor", [0.0; 3], [0.0; 3]);
    let upright = [-90.0, 0.0, 0.0];
    car.place("wheel_fl", "wheel", [40.0, 60.0, 5.0], upright);
    let apart = |y: f64| {
        car.place("wheel_fl", "wheel", [40.0, y, 5.0], upright);
        car.compared()
    };
    assert_eq!(apart(50.3)["findings"], json!([]));

    // 1 mm deep: a slice of the wheel as high as the floor.
    let pushed = apart(49.0);
    let found = &pushed["findings"][0];
    assert_eq!(names(found), ["floor", "wheel_fl"], "{pushed}");
    assert_eq!(found["kind"], "overlap", "{pushed}");
    let (r, half): (f64, f64) = (30.0, 5.0);
    let slice = 2.0 * (half * (r * r - half * half).sqrt() + r * r * (half / r).asin());
    let volume = found["volume_mm3"].as_f64().unwrap();
    assert!((volume / slice - 1.0).abs() < 0.001, "{volume} of {slice}");
    assert_eq!(found["a"]["faces"][0], "body.side[r.north]", "{pushed}");
    assert_eq!(found["b"]["faces"][0], "body.start", "{pushed}");
    let mesh = found["shape"]["mesh"].as_str().unwrap();
    assert!(!mesh.is_empty(), "{pushed}");

    // Undoing the push takes the finding away.
    car.run
        .invoke(
            "edit_undo",
            json!({ "based_on": car.run.slices()["project"]["revision"] }),
        )
        .unwrap();
    assert_eq!(car.compared()["findings"], json!([]));

    // With 0.5 mm of air asked for, the 0.3 mm it has are too little.
    car.edit("set_clearance", json!({ "clearance_mm": 0.5 }));
    let tight = car.compared();
    let found = &tight["findings"][0];
    assert_eq!(found["kind"], "close", "{tight}");
    let gap = found["gap_mm"].as_f64().unwrap();
    assert!((gap - 0.3).abs() < 1e-6, "{tight}");
    car.run.stop();
}

/// ACW-107, "Done when": an assembly of 30 parts is compared again within a
/// second after one of them moved.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn thirty_parts_are_compared_again_within_a_second() {
    let dir = tempfile::tempdir().unwrap();
    let car = Assembly::new(dir.path());
    floor(&car);
    wheel(&car);
    upright(&car);
    beam(&car);
    let mut places = 0;
    let mut put = |place: &str, part: &str, at: [f64; 3], turn: [f64; 3]| {
        car.place(place, part, at, turn);
        places += 1;
    };
    put("floor", "floor", [0.0; 3], [0.0; 3]);
    for (n, x) in [-100.0, 100.0].into_iter().enumerate() {
        put(
            &format!("wheel_l{n}"),
            "wheel",
            [x, 72.0, 12.0],
            [-90.0, 0.0, 0.0],
        );
        put(
            &format!("wheel_r{n}"),
            "wheel",
            [x, -72.0, 12.0],
            [90.0, 0.0, 0.0],
        );
        put(
            &format!("upright_l{n}"),
            "upright",
            [x, 60.0, 12.0],
            [-90.0, 0.0, 0.0],
        );
        put(
            &format!("upright_r{n}"),
            "upright",
            [x, -60.0, 12.0],
            [90.0, 0.0, 0.0],
        );
    }
    for n in 0..21_u8 {
        let x = f64::from(n) * 11.0 - 110.0;
        put(&format!("beam_{n}"), "beam", [x, 0.0, 9.0], [0.0; 3]);
    }
    assert_eq!(places, 30);
    let first = car.compared();
    assert_eq!(first["not_compared"], json!([]), "{first}");
    // The worker also checks how each part prints; this is about a car that
    // was open for a while.
    car.printable();

    // A wheel goes to three places it was not at yet, so its pairs are
    // measured each time. The fastest counts: another program may hold up
    // the computer once.
    let mut fastest = Duration::MAX;
    for y in [66.0, 65.5, 65.0] {
        let moved = Instant::now();
        car.place("wheel_l0", "wheel", [-100.0, y, 12.0], [-90.0, 0.0, 0.0]);
        let shown = car.compared();
        let took = moved.elapsed();
        println!(
            "ACW-107: 30 parts compared again after {:.0} ms",
            took.as_secs_f64() * 1000.0
        );
        let findings = shown["findings"].as_array().unwrap();
        assert!(
            findings
                .iter()
                .any(|f| names(f).contains(&"wheel_l0".to_owned())),
            "{shown}"
        );
        fastest = fastest.min(took);
    }
    assert!(fastest < AGAIN, "{fastest:?}");
    car.run.stop();
}

/// A floor of 300 x 100 x 8 mm with 16 screw holes and rounded edges.
fn floor(car: &Assembly) {
    car.part(
        "floor",
        json!([{ "id": "r", "rect": { "centre_mm": [0, 0], "length_mm": 300, "width_mm": 100,
                                      "corner_radius_mm": 8 } }]),
        8.0,
    );
    let at: Vec<Value> = (0..16)
        .map(|n| {
            let (x, y) = (
                f64::from(n % 8) * 35.0 - 122.5,
                if n < 8 { -40 } else { 40 },
            );
            json!({ "id": format!("h{n}"), "at_mm": [x, y] })
        })
        .collect();
    car.edit(
        "add_hole",
        json!({ "part": "floor", "id": "holes", "intent": "For the screws", "kind": "clearance",
                "size": "M3", "on": { "face": "body.end" }, "at": at, "depth_mm": "through" }),
    );
    car.edit(
        "add_standard_part",
        json!({ "part": "floor", "id": "screws", "intent": "They hold the beams", "kind": "screw",
                "style": "button_head", "size": "M3", "length_mm": 12, "on": { "face": "body.end" },
                "at": { "hole": "holes" } }),
    );
}

/// A wheel of 60 mm with a bearing seat's step, five holes and a rounded
/// tread.
fn wheel(car: &Assembly) {
    car.part(
        "wheel",
        json!([{ "id": "tire", "circle": { "centre_mm": [0, 0], "d_mm": 60 } },
               { "id": "bore", "circle": { "centre_mm": [0, 0], "d_mm": 12 } }]),
        20.0,
    );
    let at: Vec<Value> = (0..5)
        .map(|n| {
            let (y, x) = (f64::from(n) * 72.0).to_radians().sin_cos();
            json!({ "id": format!("h{n}"), "at_mm": [18.0 * x, 18.0 * y] })
        })
        .collect();
    car.edit(
        "add_hole",
        json!({ "part": "wheel", "id": "spokes", "intent": "Less weight", "kind": "plain",
                "diameter_mm": 9, "on": { "face": "body.end" }, "at": at, "depth_mm": "through" }),
    );
    car.edit(
        "add_fillet",
        json!({ "part": "wheel", "id": "tread", "intent": "It rolls over edges", "radius_mm": 3,
                "edges": [{ "id": "out", "edge": ["body.side[tire]", "body.end"] },
                          { "id": "in", "edge": ["body.side[tire]", "body.start"] }] }),
    );
}

/// What a wheel stands on: a block with an axle's bore.
fn upright(car: &Assembly) {
    car.part(
        "upright",
        json!([{ "id": "r", "rect": { "centre_mm": [0, 0], "length_mm": 24, "width_mm": 30,
                                      "corner_radius_mm": 4 } },
               { "id": "bore", "circle": { "centre_mm": [0, 0], "d_mm": 8 } }]),
        10.0,
    );
}

/// A beam across the floor, 1 mm above it.
fn beam(car: &Assembly) {
    car.part(
        "beam",
        json!([{ "id": "r", "rect": { "centre_mm": [0, 0], "length_mm": 8, "width_mm": 60,
                                      "corner_radius_mm": 3 } }]),
        12.0,
    );
}

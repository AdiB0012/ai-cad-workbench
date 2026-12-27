//! Which placed parts run into each other, in the app with the real geometry
//! worker (ACW-107, F-112): a wheel in the chassis with its volume, one with
//! too little air, and an assembly of 30 parts that is compared again within
//! a second after one of them moved. And what the window measures on the cut
//! of its section view, on one part and between two (ACW-152, F-109). And two
//! parts that share an interface: their holes and outlines meet on the real
//! shapes, before and after what they hang on changes (ACW-121, F-118, AC-19).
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

/// ACW-152: on a cut through the middle of a hole, the window measures the
/// floor below it, the hole itself, and the air to a lid that stands turned
/// over the block, all where the plane goes through them.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_lines_of_a_cut_are_measured_on_the_real_shapes() {
    let dir = tempfile::tempdir().unwrap();
    let car = Assembly::new(dir.path());
    let plate =
        json!([{ "id": "r", "rect": { "centre_mm": [0, 0], "length_mm": 30, "width_mm": 20 } }]);
    let hole = |part: &str, d_mm: f64, depth: Value| {
        car.edit(
            "add_hole",
            json!({ "part": part, "id": "hole", "intent": "For the screw", "kind": "plain",
                    "diameter_mm": d_mm, "on": { "face": "body.end" },
                    "at": [{ "id": "a", "at_mm": [4, 0] }], "depth_mm": depth }),
        );
    };
    car.part("block", plate.clone(), 10.0);
    hole("block", 5.0, json!(8));
    car.part("lid", plate, 3.0);
    hole("lid", 3.4, json!("through"));
    car.place("block", "block", [0.0; 3], [0.0; 3]);
    // Upside down, 0.3 mm above the block: its hole is over the block's again.
    car.place("lid", "lid", [0.0, 0.0, 13.3], [180.0, 0.0, 0.0]);

    let line = |face: &str, at: [f64; 3]| json!({ "face": face, "cut": { "at_mm": at, "normal_unit": [0, 1, 0] } });
    let answer = |mut input: Value, what: &str, refs: Value| {
        input["what"] = json!(what);
        input["refs"] = refs;
        let call = json!({ "tool": "measure_cut", "input": input });
        car.run.invoke("read_call", call).unwrap()
    };
    let near = |answer: &Value, key: &str, mm: f64| {
        let got = answer["measure"][key].as_f64().unwrap_or(f64::NAN);
        assert!(
            (got - mm).abs() < 1e-6,
            "{key} is {got}, not {mm}: {answer}"
        );
    };

    let alone = json!({ "part": "block" });
    let wall = line("hole[a].wall", [1.5, 0.0, 6.0]);
    let below = line("body.start", [4.0, 0.0, 0.0]);
    let floor = answer(alone.clone(), "distance", json!([below, wall]));
    near(&floor, "distance_mm", 2.0);
    near(
        &answer(alone.clone(), "length", json!([wall])),
        "length_mm",
        8.0,
    );
    let sides = json!([wall, line("hole[a].wall", [6.5, 0.0, 6.0])]);
    near(&answer(alone, "distance", sides), "distance_mm", 5.0);

    // Between the two where they stand: the lid's top as modeled looks down.
    let both = json!({ "part": "block", "place": "block", "to_part": "lid", "to_place": "lid" });
    let air = json!([
        line("body.end", [-9.0, 0.0, 10.0]),
        line("body.end", [-9.0, 0.0, 10.3])
    ]);
    near(&answer(both.clone(), "distance", air), "distance_mm", 0.3);
    // The lid's hole is 0.8 mm narrower on each side, and 0.3 mm above.
    let walls = json!([wall, line("hole[a].wall", [2.3, 0.0, 11.0])]);
    let nearest = f64::hypot(0.8, 0.3);
    near(&answer(both, "distance", walls), "distance_mm", nearest);
    car.run.stop();
}

/// ACW-121, "Done when": a nose on a bulkhead shares four pins and a tongue
/// with it, on an upright plane and turned. The axes of both sides' holes are
/// one, and so are the sides of the tongue and of its pocket. They stay so when
/// the wheelbase, the height of the nose and one of the holes change, each in
/// one undo step.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_two_sides_of_an_interface_meet_on_the_real_shapes() {
    let dir = tempfile::tempdir().unwrap();
    let car = Assembly::new(dir.path());
    let plate = |length: i32, width: i32| {
        json!([{ "id": "r", "rect": {
            "centre_mm": [0, 0], "length_mm": length, "width_mm": width } }])
    };
    for (name, value) in [("wheelbase", "300 mm"), ("nose_z", "5 mm")] {
        car.edit("set_parameter", json!({ "name": name, "value": value }));
    }
    for (name, back) in [("bulkhead_back", 5), ("bulkhead_front", 0)] {
        let offset = json!({ "expr": format!("wheelbase / 2 - {back} mm") });
        car.edit(
            "set_skeleton",
            json!({ "name": name, "plane": { "plane": "YZ", "offset_mm": offset } }),
        );
    }
    let holes = |a: [i32; 2]| {
        json!([{ "id": "a", "at_mm": a }, { "id": "b", "at_mm": [15, -8] },
               { "id": "c", "at_mm": [15, 8] }, { "id": "d", "at_mm": [-15, 8] }])
    };
    car.edit(
        "set_interface",
        json!({ "name": "nose_joint", "on": { "skeleton": "bulkhead_front" },
                "at_mm": [0, { "expr": "nose_z" }], "turn_deg": 30, "holes": holes([-15, -8]),
                "joint": { "kind": "pins", "diameter_mm": 4, "length_mm": 3, "fit": "sliding" },
                "outline": { "length_mm": 20, "width_mm": 8, "corner_radius_mm": 2 } }),
    );
    car.part("bulkhead", plate(90, 80), 5.0);
    car.edit(
        "place_part",
        json!({ "part": "bulkhead", "on": { "skeleton": "bulkhead_back" },
                "anchor": { "axis": "Z" } }),
    );
    car.part("nose", plate(40, 26), 30.0);
    for (part, side, face) in [
        ("bulkhead", "base", "body.end"),
        ("nose", "attached", "body.start"),
    ] {
        let take = |more: Value| {
            let mut input = json!({ "part": part, "interface": "nose_joint", "side": side,
                                    "intent": "Where the nose meets the bulkhead" });
            let all = input.as_object_mut().unwrap();
            all.extend(more.as_object().unwrap().clone());
            car.edit("apply_interface", input)
        };
        take(json!({ "id": "pins", "on": { "face": face } }));
        take(json!({ "id": "shape", "item": "outline", "on": { "face": face } }));
    }
    // The nose's tongue goes 1 mm into the bulkhead's pocket.
    let deep = |part: &str, operation: &str, direction: &str| {
        car.edit(
            "add_extrude",
            json!({ "part": part, "id": "tongue", "intent": "Keeps the nose from turning",
                    "profile": "shape", "distance_mm": 1, "operation": operation,
                    "direction": direction }),
        );
    };
    deep("bulkhead", "cut", "reverse");
    deep("nose", "add", "normal");

    let between = |what: &str, a: &str, b: &str| -> f64 {
        let input = json!({ "part": "bulkhead", "place": "bulkhead", "to_part": "nose",
                            "to_place": "nose", "what": what,
                            "refs": [{ "face": a }, { "face": b }] });
        let call = json!({ "tool": "measure", "input": input });
        let answer = car.run.invoke("read_call", call).unwrap();
        answer["measure"]["distance_mm"]
            .as_f64()
            .unwrap_or_else(|| panic!("{a} to {b}: {answer}"))
    };
    let meet = |when: &str| {
        for id in ["a", "b", "c", "d"] {
            let (hole, pin) = (format!("pins[{id}].wall"), format!("pins[{id}].outer"));
            let off = between("axis_distance", &hole, &pin);
            assert!(off < 1e-6, "{when}: {id} is {off} mm off");
        }
        for side in ["north", "east", "south_west"] {
            let side = format!("tongue.side[o.{side}]");
            let off = between("distance", &side, &side);
            assert!(off < 1e-6, "{when}: {side} is {off} mm off");
        }
    };
    meet("as built");
    let off = between("axis_distance", "pins[b].wall", "pins[c].outer");
    assert!((off - 16.0).abs() < 1e-6, "two holes are {off} mm apart");

    // An edit's whole answer: its measurements do not say what it reaches.
    let edit = |tool: &str, input: Value| -> Value {
        let based_on = car.run.slices()["project"]["revision"].clone();
        let call = json!({ "tool": tool, "input": input, "label": tool, "based_on": based_on });
        let done = car.run.invoke("edit_call", call).unwrap()["result"].clone();
        assert_eq!(done["ok"], true, "{done}");
        done
    };
    // Nothing of the two parts moved against the other, so neither is built
    // again: both move along.
    let longer = edit(
        "set_parameter",
        json!({ "name": "wheelbase", "value": "330 mm" }),
    );
    assert_eq!(longer["affected"], json!([]), "{longer}");
    assert_eq!(longer["moves"].as_array().unwrap().len(), 2, "{longer}");
    meet("with a longer wheelbase");
    // The nose goes up, and the bulkhead's holes and pocket with it.
    let higher = edit(
        "set_parameter",
        json!({ "name": "nose_z", "value": "11 mm" }),
    );
    assert_eq!(higher["affected"], json!(["bulkhead"]), "{higher}");
    meet("with a higher nose");
    // One hole of the pattern moves in both.
    let moved = edit(
        "set_interface",
        json!({ "name": "nose_joint", "holes": holes([-12, -7]) }),
    );
    assert_eq!(moved["affected"], json!(["bulkhead", "nose"]), "{moved}");
    meet("with a moved hole");
    let apart = |mm: f64| {
        let off = between("axis_distance", "pins[a].wall", "pins[b].outer");
        assert!((off - mm).abs() < 1e-6, "a and b are {off} mm apart");
    };
    apart(27.0_f64.hypot(1.0));
    let revision = car.run.slices()["project"]["revision"].clone();
    car.run
        .invoke("edit_undo", json!({ "based_on": revision }))
        .unwrap();
    apart(30.0);
    meet("after undo");
    assert_eq!(car.compared()["findings"], json!([]));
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

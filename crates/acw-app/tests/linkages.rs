//! ACW-242, "Done when" (F-111, F-400): the front corner of a car of our own
//! moves through its whole travel, in the app with the real geometry worker.
//! Two wishbones hold an upright with its wheel, a rack and a tie rod steer
//! it, and a push rod turns a rocker, which pushes a bought shock together
//! that lies along the car.
//!
//! The test needs the worker's Python in `ACW_PYTHON`, as those of
//! `workflow.rs` do.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod window;

use serde_json::{Value, json};
use window::Run;

/// What a joint may be off by (the ticket, "Done when").
const CLOSED_MM: f64 = 0.01;

/// The shock stands this long in its place. The spec says how far it goes.
const SHOCK_MM: f64 = 92.0;
const SHOCK: &str = "rc4wd-king-dual-spring-110";

/// How long the two wishbones are, from hinge to ball.
const LOWER_MM: f64 = 60.0;
const UPPER_MM: f64 = 54.0;

fn rect(centre: [f64; 2], size: [f64; 2]) -> Value {
    json!([{ "id": "r", "rect": { "centre_mm": centre, "length_mm": size[0],
                                  "width_mm": size[1] } }])
}

struct Corner {
    run: Run,
}

impl Corner {
    fn edit(&self, tool: &str, input: Value) -> Value {
        self.run.edit(tool, input)
    }

    /// The codes of the warnings that the user's edit with `tool` gets.
    fn warned(&self, tool: &str, input: Value) -> Vec<Value> {
        let args = json!({ "tool": tool, "input": input, "label": tool,
                           "based_on": self.run.slices()["project"]["revision"] });
        let done = self.run.invoke("edit_call", args).unwrap();
        assert_eq!(done["result"]["ok"], true, "{done}");
        let warnings = done["result"]["warnings"].as_array();
        let codes = warnings.into_iter().flatten().map(|w| w["code"].clone());
        codes.collect()
    }

    /// A block or a hole of `part`: `outline` on `plane`, `offset` along the
    /// way it looks, and `far` deep.
    fn block(&self, part: &str, id: &str, on: (&str, f64), outline: Value, far: f64) {
        let first =
            (self.run.slices()["parts"].as_array().unwrap().iter()).all(|p| p["id"] != part);
        if first {
            self.edit("create_part", json!({ "part": part }));
        }
        self.extrude(
            part,
            id,
            on,
            outline,
            json!(far),
            if first { "new" } else { "add" },
        );
    }

    /// A round hole through `part` at each of `at`, by its id.
    fn holes(&self, part: &str, id: &str, plane: &str, at: &[(&str, [Value; 2], f64)]) {
        let circle = |(id, centre, d): &(&str, [Value; 2], f64)| json!({ "id": id, "circle": { "centre_mm": centre, "d_mm": d } });
        let circles: Vec<Value> = at.iter().map(circle).collect();
        self.extrude(part, id, (plane, -100.0), json!(circles), json!(200), "cut");
    }

    fn extrude(
        &self,
        part: &str,
        id: &str,
        (plane, offset): (&str, f64),
        outline: Value,
        far: Value,
        operation: &str,
    ) {
        let sketch = format!("{id}_outline");
        self.edit(
            "add_sketch",
            json!({ "part": part, "id": sketch, "intent": "Its outline", "entities": outline,
                    "on": { "plane": plane, "offset_mm": offset } }),
        );
        self.edit(
            "add_extrude",
            json!({ "part": part, "id": id, "intent": "A piece of the corner", "profile": sketch,
                    "distance_mm": far, "operation": operation }),
        );
    }

    /// Puts `part` with its origin at `at`, turned about X by `about_x`.
    fn place(&self, part: &str, at: [f64; 3], about_x: f64, more: Value) {
        let mut input = json!({ "part": part, "on": { "skeleton": "middle" }, "offset_mm": at,
            "turn_deg": [about_x, 0, 0], "intent": "Its place in the corner" });
        let more = more.as_object().unwrap().clone();
        input.as_object_mut().unwrap().extend(more);
        self.edit("place_part", input);
    }

    /// The corner without its joints: +X is the front, +Y is left, and the
    /// ground is at Z = 0.
    fn parts(&self) {
        for (name, value) in [("lower_length", LOWER_MM), ("upper_length", UPPER_MM)] {
            self.edit(
                "set_parameter",
                json!({ "name": name, "value": format!("{value} mm") }),
            );
        }
        let element = |name: &str, how: Value| {
            let mut input = json!({ "name": name, "intent": "Where the suspension is held" });
            input
                .as_object_mut()
                .unwrap()
                .extend(how.as_object().unwrap().clone());
            self.edit("set_skeleton", input);
        };
        element("middle", json!({ "point_mm": [0, 0, 0] }));
        for (name, axis, through) in [
            ("lower_hinge", "X", [0.0, 32.0, 15.0]),
            ("upper_hinge", "X", [0.0, 32.0, 47.0]),
            ("rocker_pin", "Z", [-20.0, 4.0, 55.0]),
            ("shock_pin", "Z", [-20.0 - SHOCK_MM, -26.0, 55.0]),
            ("rack_line", "Y", [20.0, 0.0, 27.0]),
        ] {
            element(
                name,
                json!({ "axis": { "axis": axis, "through_mm": through } }),
            );
        }

        self.block(
            "chassis",
            "body",
            ("XY", 0.0),
            rect([-70.0, 0.0], [160.0, 60.0]),
            50.0,
        );
        self.block(
            "chassis",
            "post",
            ("XY", 49.0),
            rect([-20.0 - SHOCK_MM, -26.0], [10.0, 12.0]),
            7.0,
        );
        // Room for the push rod on its way up to the rocker.
        self.extrude(
            "chassis",
            "notch",
            ("XY", 40.0),
            rect([5.0, 24.0], [14.0, 14.0]),
            json!(11),
            "cut",
        );
        self.place("chassis", [0.0, 0.0, 5.0], 0.0, json!({}));

        // Each wishbone has its hinge at its origin, and its ball at its end.
        let end = |length: &str| [json!(0), json!({ "expr": length })];
        let arm = json!([{ "id": "r", "rect": {
            "centre_mm": [0, { "expr": "lower_length / 2 + 1 mm" }], "length_mm": 28,
            "width_mm": { "expr": "lower_length + 6 mm" } } }]);
        self.block("lower_arm", "body", ("XY", 0.0), arm, 5.0);
        self.block(
            "lower_arm",
            "lug",
            ("YZ", -3.0),
            rect([40.0, 9.0], [10.0, 12.0]),
            6.0,
        );
        self.holes(
            "lower_arm",
            "ball",
            "XY",
            &[("c", end("lower_length"), 4.0)],
        );
        self.holes(
            "lower_arm",
            "rod",
            "YZ",
            &[("c", [json!(40), json!(10)], 3.0)],
        );
        self.place("lower_arm", [0.0, 32.0, 15.0], 0.0, json!({}));
        self.block(
            "upper_arm",
            "body",
            ("XY", 0.0),
            rect([0.0, 28.0], [36.0, 60.0]),
            5.0,
        );
        self.extrude(
            "upper_arm",
            "window",
            ("XY", -1.0),
            rect([0.0, 20.0], [20.0, 48.0]),
            json!(7),
            "cut",
        );
        self.holes(
            "upper_arm",
            "ball",
            "XY",
            &[("c", end("upper_length"), 4.0)],
        );
        self.place("upper_arm", [0.0, 32.0, 47.0], 0.0, json!({}));

        // The upright has a pin through the end of each wishbone.
        let pin = |y: f64| json!([{ "id": "c", "circle": { "centre_mm": [0, y], "d_mm": 3.6 } }]);
        self.block(
            "upright",
            "body",
            ("XY", 0.0),
            rect([0.0, 5.0], [16.0, 10.0]),
            47.0,
        );
        self.block(
            "upright",
            "low_lug",
            ("XY", 12.0),
            rect([0.0, -7.0], [12.0, 16.0]),
            5.0,
        );
        self.block("upright", "low_pin", ("XY", 3.0), pin(-10.0), 9.0);
        self.block(
            "upright",
            "high_lug",
            ("XY", 30.0),
            rect([0.0, -10.0], [12.0, 22.0]),
            5.0,
        );
        self.block("upright", "high_pin", ("XY", 35.0), pin(-16.0), 9.0);
        self.block(
            "upright",
            "steering",
            ("XY", 16.0),
            rect([12.5, -5.0], [25.0, 14.0]),
            5.0,
        );
        self.holes(
            "upright",
            "tie",
            "XY",
            &[("c", [json!(20), json!(-6)], 3.0)],
        );
        self.place("upright", [0.0, 102.0, 10.0], 0.0, json!({}));
        let tire = json!([{ "id": "c", "circle": { "centre_mm": [0, 0], "d_mm": 60 } }]);
        self.block("wheel", "body", ("XY", 0.0), tire, 26.0);
        self.place("wheel", [0.0, 114.0, 30.0], -90.0, json!({}));

        self.block(
            "rack",
            "body",
            ("XY", 0.0),
            rect([0.0, 0.0], [10.0, 84.0]),
            8.0,
        );
        self.holes("rack", "tie", "XY", &[("c", [json!(0), json!(36)], 3.0)]);
        self.place("rack", [20.0, 0.0, 23.0], 0.0, json!({}));
        let two = |far: f64| {
            [
                ("a", [json!(0), json!(0)], 3.0),
                ("b", [json!(0), json!(far)], 3.0),
            ]
        };
        self.block(
            "tie_rod",
            "body",
            ("XY", 0.0),
            rect([0.0, 30.0], [8.0, 68.0]),
            4.0,
        );
        self.holes("tie_rod", "eyes", "XY", &two(60.0));
        self.place("tie_rod", [20.0, 36.0, 31.0], 0.0, json!({}));

        // The push rod leans from the lower wishbone up to the rocker.
        let (across, up) = (-58.0f64, 42.0f64);
        let long = across.hypot(up);
        self.block(
            "push_rod",
            "body",
            ("YZ", 3.0),
            rect([long / 2.0, 0.0], [long + 6.0, 7.0]),
            4.0,
        );
        let eyes = [
            ("a", [json!(0), json!(0)], 3.0),
            ("b", [json!(long), json!(0)], 3.0),
        ];
        self.holes("push_rod", "eyes", "YZ", &eyes);
        self.place(
            "push_rod",
            [0.0, 72.0, 25.0],
            up.atan2(across).to_degrees(),
            json!({}),
        );
        self.block(
            "rocker",
            "body",
            ("XY", 0.0),
            rect([9.0, 10.0], [28.0, 10.0]),
            5.0,
        );
        self.block(
            "rocker",
            "short",
            ("XY", 0.0),
            rect([0.0, -10.0], [10.0, 50.0]),
            5.0,
        );
        self.block(
            "rocker",
            "lug",
            ("YZ", 17.0),
            rect([10.0, 10.0], [10.0, 14.0]),
            6.0,
        );
        self.holes(
            "rocker",
            "pins",
            "XY",
            &[
                ("hub", [json!(0), json!(0)], 4.0),
                ("shock", [json!(0), json!(-30)], 3.0),
            ],
        );
        self.extrude(
            "rocker",
            "rod",
            ("YZ", 10.0),
            json!([{ "id": "c", "circle": { "centre_mm": [10, 11], "d_mm": 3 } }]),
            json!(20),
            "cut",
        );
        self.place("rocker", [-20.0, 4.0, 56.0], 0.0, json!({}));
        let shock = json!({ "component": SHOCK, "length_mm": SHOCK_MM });
        self.place("damper", [-20.0 - SHOCK_MM, -26.0, 61.0], 0.0, shock);
    }

    /// The joint `name`: `at` names the spot on the part it moves and `on_at`
    /// the same one on the part it hangs on.
    fn join(&self, name: &str, kind: &str, moves: &str, on: &str, more: Value) -> Value {
        let mut input = json!({ "name": name, "kind": kind, "moves": moves, "on": on,
                                "intent": "How the corner moves" });
        input
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        self.edit("set_moving_joint", input)
    }

    fn joints(&self) -> Value {
        for (name, moves, hinge) in [
            ("lower_in", "lower_arm", "lower_hinge"),
            ("upper_in", "upper_arm", "upper_hinge"),
        ] {
            let hinge = json!({ "at": { "axis": "X" }, "on_at": { "skeleton": hinge },
                                "range_deg": [-40, 40] });
            self.join(name, "revolute", moves, "chassis", hinge);
        }
        let ball = |name: &str, moves: &str, face: &str, on: &str, on_face: &str| {
            let meets =
                json!({ "at": { "face": face }, "on_at": { "face": on_face }, "tilt_deg": 50 });
            self.join(name, "ball", moves, on, meets)
        };
        ball(
            "lower_out",
            "upright",
            "low_pin.side[c]",
            "lower_arm",
            "ball.side[c]",
        );
        ball(
            "upper_out",
            "upright",
            "high_pin.side[c]",
            "upper_arm",
            "ball.side[c]",
        );
        self.join(
            "roll",
            "revolute",
            "wheel",
            "upright",
            json!({ "at": { "axis": "Z" } }),
        );
        self.join(
            "steer",
            "slider",
            "rack",
            "chassis",
            json!({ "at": { "skeleton": "rack_line" }, "range_mm": [-6, 6] }),
        );
        ball("tie_in", "tie_rod", "eyes.side[a]", "rack", "tie.side[c]");
        ball(
            "tie_out",
            "tie_rod",
            "eyes.side[b]",
            "upright",
            "tie.side[c]",
        );
        ball(
            "rod_in",
            "push_rod",
            "eyes.side[a]",
            "lower_arm",
            "rod.side[c]",
        );
        ball(
            "rod_out",
            "push_rod",
            "eyes.side[b]",
            "rocker",
            "rod.side[c]",
        );
        self.join(
            "rock",
            "revolute",
            "rocker",
            "chassis",
            json!({ "at": { "face": "pins.side[hub]" }, "on_at": { "skeleton": "rocker_pin" }, "range_deg": [-60, 60] }),
        );
        self.join(
            "shock_in",
            "revolute",
            "damper",
            "chassis",
            json!({ "at": { "face": "damper[m1].wall" }, "on_at": { "skeleton": "shock_pin" }, "range_deg": [-30, 30] }),
        );
        ball(
            "shock_out",
            "damper",
            "damper[m2].wall",
            "rocker",
            "pins.side[shock]",
        )
    }

    fn moved(&self, asked: &Value) -> Value {
        let there = self
            .run
            .invoke("joint_positions", json!({ "asked": asked }))
            .unwrap();
        assert!(there.get("open").is_none(), "{there}");
        there
    }
}

/// How far the upright leans and turns from its place, as its wheel says it
/// (F-412), held against the pose the window draws it with. +X is the front,
/// and the corner is the left one.
fn stands_as_measured(slices: &Value, there: &Value) -> f64 {
    let along = |there: &Value, to: [f64; 3]| {
        let from = point(slices, there, "upright", [0.0; 3]);
        let to = point(slices, there, "upright", to);
        std::array::from_fn::<f64, 3, _>(|i| to[i] - from[i])
    };
    // The way of the upright that points outward in its place.
    let rest = json!({ "poses": {} });
    let own: [f64; 3] = std::array::from_fn(|i| {
        let axis = std::array::from_fn(|j| f64::from(u8::from(i == j)));
        along(&rest, axis)[1]
    });
    let out = along(there, own);
    let wheel = &there["wheels"]["wheel"];
    let number = |name: &str| wheel[name].as_f64().unwrap();
    let camber = -out[2].asin().to_degrees();
    assert!((number("camber_deg") - camber).abs() < 1e-6, "{wheel}");
    let toe = out[0].atan2(out[1]).to_degrees();
    assert!((number("toe_deg") - toe).abs() < 1e-6, "{wheel}");
    camber
}

/// Where the point `at` of the piece `piece` is, with the parts where `there`
/// puts them, or in their places.
fn point(slices: &Value, there: &Value, piece: &str, at: [f64; 3]) -> [f64; 3] {
    let place = piece.split('/').next().unwrap();
    let places = slices["places"].as_array().unwrap();
    let stands = places.iter().find(|p| p["place"] == place).unwrap();
    let pose = there["poses"].get(piece).unwrap_or(&stands["pose"]);
    let number = |value: &Value| value.as_f64().unwrap();
    std::array::from_fn(|i| {
        let turned = (0..3).map(|j| number(&pose["rotation"][i][j]) * at[j]);
        turned.sum::<f64>() + number(&pose["move_mm"][i])
    })
}

fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f64>()
        .sqrt()
}

/// A joint, and its spot on each of the two pieces it holds together.
type Meets = (&'static str, &'static str, [f64; 3], &'static str, [f64; 3]);

/// The spots that every ball of the corner holds together, on each part by
/// its own sizes.
fn balls(lower: f64) -> Vec<Meets> {
    let long = 58f64.hypot(42.0);
    vec![
        (
            "lower_out",
            "upright",
            [0.0, -10.0, 7.5],
            "lower_arm",
            [0.0, lower, 2.5],
        ),
        (
            "upper_out",
            "upright",
            [0.0, -16.0, 39.5],
            "upper_arm",
            [0.0, UPPER_MM, 2.5],
        ),
        (
            "tie_in",
            "tie_rod",
            [0.0, 0.0, 2.0],
            "rack",
            [0.0, 36.0, 10.0],
        ),
        (
            "tie_out",
            "tie_rod",
            [0.0, 60.0, 2.0],
            "upright",
            [20.0, -6.0, 23.0],
        ),
        (
            "rod_in",
            "push_rod",
            [5.0, 0.0, 0.0],
            "lower_arm",
            [5.0, 40.0, 10.0],
        ),
        (
            "rod_out",
            "push_rod",
            [5.0, long, 0.0],
            "rocker",
            [25.0, 10.0, 11.0],
        ),
        (
            "shock_out",
            "damper/damper",
            [SHOCK_MM, 0.0, 3.15],
            "rocker",
            [0.0, -30.0, 8.15],
        ),
    ]
}

/// Whether every joint of the corner is closed, and how long the shock is.
fn closed(slices: &Value, there: &Value, lower: f64) -> f64 {
    let at = |piece: &str, at: [f64; 3]| point(slices, there, piece, at);
    for (joint, a, on_a, b, on_b) in balls(lower) {
        let gap = apart(at(a, on_a), at(b, on_b));
        assert!(gap < CLOSED_MM, "{joint} is open by {gap} mm: {there}");
    }
    // What is bolted to the chassis stays where it is.
    for (joint, piece, on, still) in [
        ("lower_in", "lower_arm", [0.0; 3], [0.0, 32.0, 15.0]),
        ("upper_in", "upper_arm", [0.0; 3], [0.0, 32.0, 47.0]),
        ("rock", "rocker", [0.0; 3], [-20.0, 4.0, 56.0]),
        (
            "shock_in",
            "damper",
            [0.0; 3],
            [-20.0 - SHOCK_MM, -26.0, 61.0],
        ),
    ] {
        let gap = apart(at(piece, on), still);
        assert!(gap < CLOSED_MM, "{joint} moved by {gap} mm: {there}");
    }
    let eyes = [
        at("damper", [0.0, 0.0, 3.15]),
        at("damper/damper", [SHOCK_MM, 0.0, 3.15]),
    ];
    let long = apart(eyes[0], eyes[1]);
    let said = there["positions"]["damper/damper"][0].as_f64().unwrap();
    assert!(
        (long - said).abs() < CLOSED_MM,
        "{long} mm, and it says {said}"
    );
    long
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_front_corner_moves_through_its_whole_travel() {
    let dir = tempfile::tempdir().unwrap();
    let corner = Corner {
        run: window::start(dir.path(), None),
    };
    corner.parts();
    let last = corner.joints();
    corner.run.all_built();
    let slices = corner.run.slices();
    let loops = last["in_loop_with"].as_array().unwrap();
    for name in ["lower_in", "steer", "damper/damper"] {
        assert!(loops.contains(&json!(name)), "{last}");
    }

    let wheel = |up: f64| json!({ "place": "wheel", "up_mm": up });
    let steer = |at: f64| json!({ "joint": "steer", "position": [at] });
    let travel = |asked: Value| {
        let args = json!({ "asked": asked, "place": "wheel" });
        corner.run.invoke("lift_travel", args).unwrap()
    };
    for turned in [0.0, -6.0, 6.0] {
        let far = travel(json!([steer(turned)]));
        // Up, the shock is as short as it goes, and down as long.
        for (end, highest) in [(0, true), (1, false)] {
            assert_eq!(
                far["ends"][end],
                json!({ "joint": { "joint": "damper/damper", "highest": highest } }),
                "{far}"
            );
        }
        let [low, high] = ["lowest", "highest"].map(|end| far[end].as_f64().unwrap());
        assert!(low < -15.0 && high > 15.0, "{far}");
        // The shorter upper arm leans the wheel in at the top of its way, and
        // the travel says so from end to end.
        assert_eq!(far["wheel"]["place"], "wheel");
        let way = far["wheel"]["at"].as_array().unwrap();
        let cambers = way.iter().map(|at| at["camber_deg"].as_f64().unwrap());
        let cambers: Vec<f64> = cambers.collect();
        assert!(way.len() > 12);
        assert_eq!(way[0]["up_mm"], far["lowest"]);
        assert_eq!(way[way.len() - 1]["up_mm"], far["highest"]);
        assert!(cambers[way.len() - 1] < -0.3, "{cambers:?}");
        assert!(way.iter().all(|at| at["caster_deg"].is_number()));
        for step in 0..=20 {
            let up = low + (high - low) * f64::from(step) / 20.0;
            let there = corner.moved(&json!([steer(turned), wheel(up)]));
            assert!((there["lifts"]["wheel"].as_f64().unwrap() - up).abs() < CLOSED_MM);
            stands_as_measured(&slices, &there);
            let long = closed(&slices, &there, LOWER_MM);
            assert!(
                (75.0 - CLOSED_MM..=110.0 + CLOSED_MM).contains(&long),
                "{long}"
            );
        }
        let there = corner.moved(&json!([steer(turned), wheel(500.0)]));
        assert!((closed(&slices, &there, LOWER_MM) - 75.0).abs() < CLOSED_MM);
        assert_eq!(there["stopped"], far["ends"][1]);
    }

    // Whoever pushes the shock together lifts the wheel.
    let pushed = json!({ "joint": "damper/damper", "position": [80] });
    let there = corner.moved(&json!([pushed]));
    assert!((closed(&slices, &there, LOWER_MM) - 80.0).abs() < CLOSED_MM);
    assert!(there["lifts"]["wheel"].as_f64().unwrap() > 10.0, "{there}");

    // A longer wishbone keeps the loop closed, and one that is far too long
    // is named with the joint that opens.
    let length = |mm: f64| {
        let input = json!({ "name": "lower_length", "value": format!("{mm} mm") });
        let codes = corner.warned("set_parameter", input);
        corner.run.all_built();
        codes
    };
    assert_eq!(length(62.0), [json!(null); 0]);
    closed(&corner.run.slices(), &corner.moved(&json!([])), 62.0);
    assert_eq!(length(140.0), ["JOINTS_OPEN"]);
    let there = corner
        .run
        .invoke("joint_positions", json!({ "asked": [] }))
        .unwrap();
    let open = &there["open"][0];
    // Several joints share what is missing.
    assert!(open["gap_mm"].as_f64().unwrap() > 5.0, "{there}");
    let places = open["places"].as_array().unwrap();
    assert!(places.contains(&json!("lower_arm")), "{there}");
    corner.run.stop();
}

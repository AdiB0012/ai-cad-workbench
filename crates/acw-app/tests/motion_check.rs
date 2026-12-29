//! ACW-165, "Done when" (F-113, AC-13): the motion check finds a collision
//! planted in a steering linkage, and none in one without it, in the app with
//! the real geometry worker. A rack and a tie rod turn a knuckle with its
//! wheel about a kingpin.
//!
//! The test needs the worker's Python in `ACW_PYTHON`, as those of
//! `workflow.rs` do.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod window;

use serde_json::{Value, json};
use window::Run;

/// What the angle at the first touch may be off by (the ticket, "Done when").
const RIGHT_DEG: f64 = 0.5;

fn rect(centre: [f64; 2], size: [f64; 2]) -> Value {
    json!([{ "id": "r", "rect": { "centre_mm": centre, "length_mm": size[0],
                                  "width_mm": size[1] } }])
}

fn circle(centre: [f64; 2], d: f64) -> Value {
    json!([{ "id": "c", "circle": { "centre_mm": centre, "d_mm": d } }])
}

struct Axle {
    run: Run,
}

impl Axle {
    fn solid(
        &self,
        part: &str,
        id: &str,
        (plane, offset): (&str, f64),
        outline: Value,
        far: f64,
        operation: &str,
    ) {
        let parts = self.run.slices()["parts"].clone();
        let new = parts.as_array().unwrap().iter().all(|p| p["id"] != part);
        if new {
            self.run.edit("create_part", json!({ "part": part }));
        }
        let sketch = format!("{id}_outline");
        self.run.edit(
            "add_sketch",
            json!({ "part": part, "id": sketch, "intent": "Its outline", "entities": outline,
                    "on": { "plane": plane, "offset_mm": offset } }),
        );
        self.run.edit(
            "add_extrude",
            json!({ "part": part, "id": id, "intent": "A piece of the axle", "profile": sketch,
                    "distance_mm": far, "operation": if new { "new" } else { operation } }),
        );
    }

    fn add(&self, part: &str, id: &str, z: f64, outline: Value, high: f64) {
        self.solid(part, id, ("XY", z), outline, high, "add");
    }

    fn cut(&self, part: &str, id: &str, outline: Value) {
        self.solid(part, id, ("XY", -100.0), outline, 200.0, "cut");
    }

    fn place(&self, part: &str, at: [f64; 3], about_x: f64) {
        self.run.edit(
            "place_part",
            json!({ "part": part, "on": { "skeleton": "middle" }, "offset_mm": at,
                    "turn_deg": [about_x, 0, 0], "intent": "Its place on the axle" }),
        );
    }

    /// +Y is left, +X the front. The kingpin stands at (0, 50).
    fn parts(&self) {
        for (name, how) in [
            ("middle", json!({ "point_mm": [0, 0, 0] })),
            (
                "kingpin",
                json!({ "axis": { "axis": "Z", "through_mm": [0, 50, 0] } }),
            ),
            (
                "rack_line",
                json!({ "axis": { "axis": "Y", "through_mm": [-20, 0, 7] } }),
            ),
        ] {
            let mut input = json!({ "name": name, "intent": "What the steering hangs on" });
            let how = how.as_object().unwrap().clone();
            input.as_object_mut().unwrap().extend(how);
            self.run.edit("set_skeleton", input);
        }
        self.add("chassis", "plate", 0.0, rect([0.0, 0.0], [60.0, 60.0]), 4.0);
        self.add("chassis", "beam", 0.0, rect([0.0, 40.0], [14.0, 40.0]), 4.0);
        self.add("chassis", "pin", 3.0, circle([0.0, 50.0], 6.0), 39.0);
        self.place("chassis", [0.0; 3], 0.0);

        // Its hub on the kingpin, the arm that steers it, and the wheel's stub.
        self.add("knuckle", "hub", 5.0, circle([0.0, 0.0], 14.0), 35.0);
        self.add("knuckle", "arm", 5.0, rect([-12.5, 0.0], [25.0, 8.0]), 4.0);
        self.cut("knuckle", "bore", circle([0.0, 0.0], 6.4));
        self.add("knuckle", "ball", 8.0, circle([-20.0, 0.0], 3.0), 10.0);
        // The XZ plane looks to the right.
        self.solid(
            "knuckle",
            "stub",
            ("XZ", -30.0),
            circle([0.0, 35.0], 6.0),
            24.0,
            "add",
        );
        self.place("knuckle", [0.0, 50.0, 0.0], 0.0);
        self.add("wheel", "body", 0.0, circle([0.0, 0.0], 50.0), 16.0);
        self.cut("wheel", "bore", circle([0.0, 0.0], 6.4));
        self.place("wheel", [0.0, 66.0, 35.0], -90.0);

        self.add("rack", "body", 0.0, rect([0.0, 0.0], [8.0, 40.0]), 4.0);
        self.add("rack", "ball", 3.0, circle([0.0, 15.0], 3.0), 10.0);
        self.place("rack", [-20.0, 0.0, 5.0], 0.0);
        self.add("tie_rod", "body", 0.0, rect([0.0, 17.5], [7.0, 42.0]), 4.0);
        for (id, y) in [("near", 0.0), ("far", 35.0)] {
            self.cut("tie_rod", id, circle([0.0, y], 4.0));
        }
        self.place("tie_rod", [-20.0, 15.0, 10.0], 0.0);
    }

    fn joints(&self) {
        let join = |name: &str, kind: &str, moves: &str, on: &str, more: Value| {
            let mut input = json!({ "name": name, "kind": kind, "moves": moves, "on": on,
                                    "intent": "How the axle steers" });
            let more = more.as_object().unwrap().clone();
            input.as_object_mut().unwrap().extend(more);
            self.run.edit("set_moving_joint", input);
        };
        join(
            "kingpin",
            "revolute",
            "knuckle",
            "chassis",
            json!({ "at": { "skeleton": "kingpin" }, "range_deg": [-40, 40] }),
        );
        join(
            "roll",
            "revolute",
            "wheel",
            "knuckle",
            json!({ "at": { "axis": "Z" } }),
        );
        join(
            "steer",
            "slider",
            "rack",
            "chassis",
            json!({ "at": { "skeleton": "rack_line" }, "range_mm": [-10, 10] }),
        );
        for (name, face, on, on_face) in [
            ("tie_in", "near.side[c]", "rack", "ball.side[c]"),
            ("tie_out", "far.side[c]", "knuckle", "ball.side[c]"),
        ] {
            join(
                name,
                "ball",
                "tie_rod",
                on,
                json!({ "at": { "face": face }, "on_at": { "face": on_face }, "tilt_deg": 15 }),
            );
        }
    }

    /// What the check says once it is done.
    fn on_the_way(&self) -> Value {
        self.run.all_built();
        let slices = self
            .run
            .wait_for(|slices| slices["on_the_way"]["state"] == "checked");
        slices["on_the_way"].clone()
    }

    /// How far the knuckle is turned with the joints moved as `asked`.
    fn turned(&self, asked: &Value) -> f64 {
        let there = self
            .run
            .invoke("joint_positions", json!({ "asked": asked }))
            .unwrap();
        there["positions"]["kingpin"][0].as_f64().unwrap()
    }
}

/// How far something goes round the kingpin until its flat right side, `side`
/// mm to the left of the kingpin, meets a round post of the radius `r` that
/// stands to the right of it at (x, y) as seen from there, in degrees.
fn meets(side: f64, r: f64, [x, y]: [f64; 2]) -> f64 {
    // Seen from what turns, the post is `y cos t - x sin t` to the left.
    let gap = |t: f64| side - r - (y * t.cos() - x * t.sin());
    let far = 40.0_f64.to_radians();
    let (mut free, mut met) = (0.0, if gap(far) < 0.0 { far } else { -far });
    for _ in 0..60 {
        let middle = f64::midpoint(free, met);
        *(if gap(middle) > 0.0 {
            &mut free
        } else {
            &mut met
        }) = middle;
    }
    met.to_degrees()
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_collision_planted_in_a_steering_linkage_is_found_and_a_clean_one_has_none() {
    let dir = tempfile::tempdir().unwrap();
    let axle = Axle {
        run: window::start(dir.path(), None),
    };
    axle.parts();
    axle.joints();
    let clean = axle.on_the_way();
    assert_eq!(clean["findings"], json!([]), "{clean:#}");
    assert_eq!(clean["not_compared"], json!([]), "{clean:#}");
    // The rack moves the axle, and the wheel rolls.
    assert_eq!(clean["moving_count"], 2, "{clean:#}");

    // Two posts on the chassis: the wheel's inner side meets the one, and the
    // arm that steers it the other. Nothing touches where the parts stand.
    axle.add(
        "chassis",
        "front",
        0.0,
        rect([20.0, 42.0], [8.0, 34.0]),
        4.0,
    );
    axle.add(
        "chassis",
        "wheel_post",
        3.0,
        circle([20.0, 55.0], 6.0),
        47.0,
    );
    axle.add(
        "chassis",
        "back",
        0.0,
        rect([-18.0, 34.0], [8.0, 12.0]),
        4.0,
    );
    axle.add("chassis", "arm_post", 3.0, circle([-18.0, 36.0], 4.0), 6.0);
    let hit = axle.on_the_way();
    let at_rest = axle.run.slices()["collisions"]["findings"].clone();
    assert_eq!(at_rest, json!([]), "{at_rest:#}");
    let findings = hit["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 2, "{hit:#}");
    for (place, post, at) in [
        (
            "knuckle",
            "arm_post.side[c]",
            meets(-4.0, 2.0, [-18.0, -14.0]),
        ),
        ("wheel", "wheel_post.side[c]", meets(16.0, 3.0, [20.0, 5.0])),
    ] {
        let found = findings.iter().find(|found| found["b"]["place"] == place);
        let found = found.unwrap_or_else(|| panic!("nothing hits {place}: {hit:#}"));
        assert_eq!(found["kind"], "hit", "{found:#}");
        assert_eq!(found["a"]["place"], "chassis", "{found:#}");
        let faces = found["a"]["faces"].as_array().unwrap();
        assert!(faces.contains(&json!(post)), "{found:#}");
        let turned = axle.turned(&found["asked"]);
        assert!(
            (turned - at).abs() < RIGHT_DEG,
            "{place} meets it at {turned} degrees, and not at {at}"
        );
    }
    axle.run.stop();
}

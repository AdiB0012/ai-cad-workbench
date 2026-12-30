//! A sketch on a base plane that is turned about a line in it (F-101;
//! Appendix B, 4.2): the worker gets where the plane ends up, a parameter
//! turns it, and a tilt that cannot be names its field.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use acw_core::rebuild::{Build, part_build};
use acw_core::{ChangeSet, Error, Intent, ProjectState, Why};
use serde_json::{Value, json};

/// A part `pipe` with `features`, and the parameters of a bend.
fn state(features: Vec<Value>) -> ProjectState {
    let intent = Intent {
        part: Some("pipe".into()),
        feature: None,
        text: "why".into(),
        author: acw_core::Author::User,
        at: "2026-12-30T00:00:00Z".into(),
    };
    let change = ChangeSet::default()
        .set_parameter("bend", "90 deg")
        .set_parameter("bend_r", "40 mm")
        .set_parameter("rise", "20 mm")
        .set_part(
            "pipe",
            json!({ "schema_version": 1, "part": "pipe", "bodies": ["main"],
                    "features": features }),
        )
        .add_intent("i", intent);
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    state
}

fn build(state: &ProjectState) -> Result<Arc<Build>, Error> {
    let values = state.params().evaluate();
    part_build(state, "pipe", &values).map(Option::unwrap)
}

fn section(id: &str, on: Value) -> Value {
    json!({ "type": "sketch", "id": id, "intent": "i", "on": on, "entities": [
        { "id": "skin", "circle": { "centre": ["0 mm", "0 mm"], "d": "16 mm" } }
    ] })
}

/// A section of the bend, `angle` round it.
fn round(id: &str, angle: &str) -> Value {
    section(
        id,
        json!({ "plane": "XY", "offset": "rise",
                "tilt": { "about": "Y", "angle": angle, "hinge": "bend_r" } }),
    )
}

/// The `on` the worker gets for the sketch that lies `on`.
fn plane(on: Value) -> Value {
    let build = build(&state(vec![section("s", on)])).unwrap();
    build.request["features"][0]["on"].clone()
}

/// The field, the message and the reason of a refused part.
fn refused(features: Vec<Value>) -> (String, String, Option<Why>) {
    match build(&state(features)) {
        Err(Error::Feature {
            field,
            message,
            why,
            ..
        }) => (field, message, why.map(|why| *why)),
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn the_worker_gets_where_the_plane_ends_up() {
    // Halfway round the bend: 40 mm times (1 - cos 45) out, sin 45 up.
    let half = std::f64::consts::FRAC_1_SQRT_2;
    let on = plane(json!({ "plane": "XY", "offset": "rise",
        "tilt": { "about": "Y", "angle": "bend / 2", "hinge": "bend_r" } }));
    let frame = &on["frame"];
    let near = |key: &str, want: [f64; 3]| {
        let got: [f64; 3] = serde_json::from_value(frame[key].clone()).unwrap();
        let off = got.iter().zip(want).map(|(a, b)| (a - b).abs());
        assert!(off.fold(0.0, f64::max) < 1e-9, "{key}: {got:?}");
    };
    near("origin_mm", [40.0 - 40.0 * half, 0.0, 20.0 + 40.0 * half]);
    near("x", [half, 0.0, -half]);
    near("normal", [half, 0.0, half]);
    // Whoever reads the plane by its name must not take it for a flat one.
    assert_eq!(on.as_object().unwrap().len(), 1, "{on}");
}

#[test]
fn a_tilt_needs_neither_an_offset_nor_a_hinge() {
    assert_eq!(
        plane(json!({ "plane": "YZ", "tilt": { "about": "Z", "angle": "90 deg" } })),
        json!({ "frame": {
            "origin_mm": [0.0, 0.0, 0.0], "x": [-1.0, 0.0, 0.0], "normal": [0.0, 1.0, 0.0]
        } })
    );
}

/// A sketch without a tilt goes to the worker as it always did.
#[test]
fn a_flat_sketch_keeps_its_request() {
    assert_eq!(
        plane(json!({ "plane": "XZ", "offset": "4 mm" })),
        json!({ "plane": "XZ", "offset_mm": 4.0 })
    );
}

#[test]
fn a_parameter_turns_every_section_that_uses_it() {
    let sections = ["0 deg", "bend / 4", "bend / 2", "3 * bend / 4", "bend"];
    let ids = ["s1", "s2", "s3", "s4", "s5"];
    let mut features: Vec<Value> = ids
        .iter()
        .zip(sections)
        .map(|(id, angle)| round(id, angle))
        .collect();
    features.push(json!({ "type": "loft", "id": "tube", "intent": "i",
        "profiles": ids, "operation": "new" }));
    let mut state = state(features);
    let before = build(&state).unwrap();
    state
        .apply(&ChangeSet::default().set_parameter("bend", "60 deg"))
        .unwrap();
    let after = build(&state).unwrap();
    let on = |build: &Build, i: usize| build.request["features"][i]["on"].clone();
    let turned: Vec<bool> = (0..ids.len())
        .map(|i| on(&before, i) != on(&after, i))
        .collect();
    assert_eq!(
        turned,
        [false, true, true, true, true],
        "the first one is at the start"
    );
}

#[test]
fn a_plane_turns_only_about_an_axis_that_lies_in_it() {
    for (plane, about, choices) in [
        ("XY", "Z", ["X", "Y"]),
        ("XZ", "Y", ["X", "Z"]),
        ("YZ", "X", ["Y", "Z"]),
    ] {
        let on = json!({ "plane": plane, "tilt": { "about": about, "angle": "30 deg" } });
        let (field, message, why) = refused(vec![section("s", on)]);
        assert_eq!(field, "on.tilt.about");
        assert!(message.contains(&choices.join(" or ")), "{message}");
        let choices = choices.map(String::from).to_vec();
        assert_eq!(why, Some(Why::NotAChoice { choices }));
    }
}

#[test]
fn a_wrong_number_names_its_field() {
    for (tilt, want) in [
        (json!({ "about": "Y", "angle": "30 mm" }), "on.tilt.angle"),
        (
            json!({ "about": "Y", "angle": "30 deg", "hinge": "bend" }),
            "on.tilt.hinge",
        ),
    ] {
        let on = json!({ "plane": "XY", "tilt": tilt });
        assert_eq!(refused(vec![section("s", on)]).0, want);
    }
}

#[test]
fn a_line_traced_on_a_blueprint_is_not_tilted() {
    let traced = json!({ "type": "sketch", "id": "s", "intent": "i",
        "on": { "plane": "XZ", "tilt": { "about": "X", "angle": "5 deg" } },
        "traced": "top",
        "entities": [{ "id": "line", "spline": { "points": [
            ["0 mm", "0 mm"], ["20 mm", "4 mm"], ["40 mm", "0 mm"]
        ] } }] });
    let (field, message, _) = refused(vec![traced]);
    assert_eq!(field, "on.tilt", "{message}");
}

/// Only a sketch is turned: the plane of a mirror takes no tilt, and a file
/// that gives it one does not read.
#[test]
fn nothing_but_a_sketch_takes_a_tilt() {
    let mirrored = |plane: Value| {
        let post = json!({ "type": "extrude", "id": "post", "intent": "i", "profile": "s",
            "distance": "10 mm", "operation": "new" });
        let mirror = json!({ "type": "mirror", "id": "m", "intent": "i",
            "features": ["post"], "plane": plane });
        build(&state(vec![round("s", "0 deg"), post, mirror]))
    };
    mirrored(json!({ "plane": "YZ" })).unwrap();
    let tilt = json!({ "about": "Z", "angle": "5 deg" });
    let refused = mirrored(json!({ "plane": "YZ", "tilt": tilt })).unwrap_err();
    assert!(refused.to_string().contains("does not read"), "{refused}");
}

/// The side of a turned shape that lies on the axis sweeps no face. Whether
/// it does is worked out where the tilted plane ends up.
#[test]
fn a_tilted_shape_knows_which_side_lies_on_the_axis() {
    // The west side stands on the sketch's own Y axis, 1 to 11 mm up.
    let turned = |on: Value, face: &str| {
        build(&state(vec![
            json!({ "type": "sketch", "id": "s", "intent": "i", "on": on,
                    "entities": [{ "id": "r", "rect": { "centre": ["2.5 mm", "6 mm"],
                                   "length": "5 mm", "width": "10 mm" } }] }),
            json!({ "type": "revolve", "id": "boss", "intent": "i", "profile": "s",
                    "axis": { "axis": "Z" }, "operation": "new" }),
            json!({ "type": "sketch", "id": "t", "intent": "i", "on": { "face": face },
                    "entities": [{ "id": "p", "point": { "at": ["0 mm", "0 mm"] } }] }),
        ]))
    };
    // XZ turned about Z still holds the Z axis, and so does XY turned up
    // about X; XY turned a little less holds it no more.
    let about = |plane: &str, axis: &str, angle: &str| json!({ "plane": plane, "tilt": { "about": axis, "angle": angle } });
    for on in [about("XZ", "Z", "25 deg"), about("XY", "X", "90 deg")] {
        turned(on.clone(), "boss.side[r.east]").unwrap();
        let Err(Error::Feature { message, .. }) = turned(on, "boss.side[r.west]") else {
            panic!("a side on the axis has no face");
        };
        assert!(message.contains("lies on the revolve axis"), "{message}");
    }
    turned(about("XY", "X", "80 deg"), "boss.side[r.west]").unwrap();
}

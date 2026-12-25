//! Shapes in a sketch by their sizes (F-101): the core draws a rectangle, a
//! slot or a polygon as the lines and arcs the worker builds, names its
//! sides (F-106; Appendix B, 5.1), and refuses a size that cannot be.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use acw_core::rebuild::part_request;
use acw_core::{ChangeSet, Error, Intent, ProjectState};
use serde_json::{Value, json};

/// A part whose first sketch holds `entities`, extruded 6 mm, then `more`.
fn state(entities: Value, more: Vec<Value>) -> ProjectState {
    let mut features = vec![
        json!({ "type": "sketch", "id": "s", "intent": "i", "on": { "plane": "XY" },
                "entities": entities }),
        json!({ "type": "extrude", "id": "plate", "intent": "i", "profile": "s",
                "distance": "6 mm", "operation": "new" }),
    ];
    features.extend(more);
    let intent = Intent {
        part: Some("plate".into()),
        feature: None,
        text: "why".into(),
        author: acw_core::Author::User,
        at: "2026-12-23T00:00:00Z".into(),
    };
    let change = ChangeSet::default()
        .set_parameter("w", "40 mm")
        .set_parameter("n", "6")
        .set_part(
            "plate",
            json!({ "schema_version": 1, "part": "plate", "bodies": ["main"],
                    "features": features }),
        )
        .add_intent("i", intent);
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    state
}

fn request(entities: Value, more: Vec<Value>) -> Result<Value, (String, String, String)> {
    let state = state(entities, more);
    let values = state.params().evaluate();
    match part_request(&state, "plate", &values) {
        Ok(request) => Ok(request.unwrap()),
        Err(Error::Feature {
            feature,
            field,
            message,
            ..
        }) => Err((feature, field, message)),
        Err(other) => panic!("not a feature error: {other:?}"),
    }
}

/// The curves the worker gets for one entity, and their ids.
fn drawn(entity: Value) -> (Value, Vec<String>) {
    let request = request(json!([entity]), vec![]).unwrap();
    let curves = request["features"][0]["entities"].clone();
    let ids = curves.as_array().unwrap().iter();
    let ids = ids.map(|e| e["id"].as_str().unwrap().to_owned()).collect();
    (curves, ids)
}

fn refused(entity: Value) -> (String, String) {
    let (feature, field, message) = request(json!([entity]), vec![]).unwrap_err();
    assert_eq!(feature, "s");
    (field, message)
}

fn rect(patch: Value) -> Value {
    let mut rect = json!({ "centre": ["0 mm", "0 mm"], "length": "60 mm", "width": "w" });
    for (key, value) in patch.as_object().unwrap() {
        rect[key] = value.clone();
    }
    json!({ "id": "r", "rect": rect })
}

fn hexagon(patch: Value) -> Value {
    let mut polygon = json!({ "centre": ["0 mm", "0 mm"], "sides": 6 });
    for (key, value) in patch.as_object().unwrap() {
        polygon[key] = value.clone();
    }
    json!({ "id": "p", "polygon": polygon })
}

/// A sketch on `face`, which only needs the face to have a name.
fn on(face: &str) -> Vec<Value> {
    vec![
        json!({ "type": "sketch", "id": "t", "intent": "i", "on": { "face": face },
                 "entities": [{ "id": "q", "point": { "at": ["0 mm", "0 mm"] } }] }),
    ]
}

#[test]
fn a_rectangle_reaches_the_worker_as_lines_by_their_sides() {
    let (curves, ids) = drawn(rect(json!({})));
    assert_eq!(ids, ["r.south", "r.east", "r.north", "r.west"]);
    // The width is a parameter, 40 mm.
    assert_eq!(
        curves[1],
        json!({ "id": "r.east", "line": { "from_mm": [30.0, -20.0], "to_mm": [30.0, 20.0] } })
    );

    let (curves, ids) = drawn(rect(json!({ "corner_radius": "w / 8", "angle": "90 deg" })));
    assert_eq!(ids.len(), 8);
    assert_eq!(curves[0]["id"], "r.south");
    // Turned a quarter: the length runs along the second axis.
    assert_eq!(
        curves[0]["line"],
        json!({ "from_mm": [20.0, -25.0], "to_mm": [20.0, 25.0] })
    );
    assert_eq!(curves[1]["id"], "r.south_east");
    assert_eq!(curves[1]["arc"]["from_mm"], json!([20.0, 25.0]));
    assert_eq!(curves[1]["arc"]["to_mm"], json!([15.0, 30.0]));
}

#[test]
fn a_slot_and_a_polygon_reach_the_worker_as_their_curves() {
    let slot = json!({ "id": "a", "slot": { "centre": ["10 mm", "0 mm"],
                       "between_centres": "8 mm", "width": "w / 10" } });
    let (curves, ids) = drawn(slot);
    assert_eq!(ids, ["a.south", "a.east", "a.north", "a.west"]);
    assert_eq!(
        curves[1]["arc"],
        json!({ "from_mm": [14.0, -2.0], "through_mm": [16.0, 0.0], "to_mm": [14.0, 2.0] })
    );

    // A count of sides may be a parameter too.
    let (_, ids) = drawn(hexagon(json!({ "sides": "n", "across_flats": "10 mm" })));
    assert_eq!(ids, ["p.s1", "p.s2", "p.s3", "p.s4", "p.s5", "p.s6"]);
    let (curves, _) = drawn(hexagon(json!({ "across_corners": "10 mm" })));
    assert_eq!(curves[0]["line"]["from_mm"], json!([5.0, 0.0]));
}

/// ACW-208: a slot between two points runs from one to the other, so it
/// follows both, and its sides have the names they have in any slot.
#[test]
fn a_slot_between_two_points_follows_them() {
    let arm = |to: Value| json!({ "id": "arm", "slot": { "from": ["0 mm", "0 mm"], "to": to, "width": "w / 10" } });
    let (curves, ids) = drawn(arm(json!(["w", "0 mm"])));
    assert_eq!(ids, ["arm.south", "arm.east", "arm.north", "arm.west"]);
    assert_eq!(
        curves[1]["arc"],
        json!({ "from_mm": [40.0, -2.0], "through_mm": [42.0, 0.0], "to_mm": [40.0, 2.0] })
    );
    // The same numbers as by its middle and its length.
    let (around, _) = drawn(json!({ "id": "arm", "slot": { "centre": ["w / 2", "0 mm"],
        "between_centres": "w", "width": "w / 10" } }));
    assert_eq!(curves, around);
    // The other end moves up, 3 to 4 to 5: the arm turns with it.
    let (curves, turned) = drawn(arm(json!(["w * 3 / 4", "w"])));
    assert_eq!(turned, ids);
    let end = &curves[1]["arc"]["through_mm"];
    let [x, y] = [0, 1].map(|i| end[i].as_f64().unwrap());
    assert!(
        (x - 31.2).abs() < 1e-9 && (y - 41.6).abs() < 1e-9,
        "{x}, {y}"
    );
}

#[test]
fn a_size_that_cannot_be_names_its_field() {
    let between = |to: Value, patch: Value| {
        let mut slot = json!({ "from": ["w", "0 mm"], "to": to, "width": "4 mm" });
        for (key, value) in patch.as_object().unwrap() {
            slot[key] = value.clone();
        }
        json!({ "id": "a", "slot": slot })
    };
    let cases = [
        (
            rect(json!({ "corner_radius": "25 mm" })),
            "rect.corner_radius",
            "a corner radius of 25 mm does not fit a rectangle of 60 x 40 mm; the largest that \
             fits is 20 mm",
        ),
        (
            rect(json!({ "width": "100 mm / 3", "corner_radius": "20 mm" })),
            "rect.corner_radius",
            "the largest that fits is 16.666 mm",
        ),
        (
            rect(json!({ "corner_radius": "0 mm" })),
            "rect.corner_radius",
            "above zero",
        ),
        (
            rect(json!({ "length": "0 mm" })),
            "rect.length",
            "above zero",
        ),
        (
            rect(json!({ "angle": "5 mm" })),
            "rect.angle",
            "this needs an angle",
        ),
        (
            json!({ "id": "a", "slot": { "centre": ["0 mm", "0 mm"],
                    "between_centres": "-1 mm", "width": "4 mm" } }),
            "slot.between_centres",
            "above zero",
        ),
        (
            between(json!(["40 mm", "0 mm"]), json!({})),
            "slot.to",
            "from and to are the same point",
        ),
        (
            between(json!(["0 mm", "5 deg"]), json!({})),
            "slot.to[1]",
            "this needs a length",
        ),
        (
            between(json!(["0 mm", "0 mm"]), json!({ "angle": "5 deg" })),
            "slot",
            "never both",
        ),
        (
            between(
                json!(["0 mm", "0 mm"]),
                json!({ "centre": ["0 mm", "0 mm"] }),
            ),
            "slot",
            "never both",
        ),
        (
            json!({ "id": "a", "slot": { "from": ["0 mm", "0 mm"], "width": "4 mm" } }),
            "slot",
            "or from and to",
        ),
        (
            hexagon(json!({ "sides": 2, "across_flats": "4 mm" })),
            "polygon.sides",
            "from 3 to 100",
        ),
        (
            hexagon(json!({ "sides": "n / 4", "across_flats": "4 mm" })),
            "polygon.sides",
            "from 3 to 100",
        ),
        (
            hexagon(json!({ "sides": "nn", "across_flats": "4 mm" })),
            "polygon.sides",
            "nn",
        ),
        (hexagon(json!({})), "polygon", "exactly one"),
        (
            hexagon(json!({ "across_flats": "4 mm", "across_corners": "4 mm" })),
            "polygon",
            "exactly one",
        ),
    ];
    for (entity, field, says) in cases {
        let (at, message) = refused(entity.clone());
        assert_eq!(at, format!("entities[0].{field}"), "{entity}: {message}");
        assert!(message.contains(says), "{entity}: {message}");
    }
    // The largest radius that the message names does fit.
    let (_, ids) = drawn(rect(
        json!({ "width": "100 mm / 3", "corner_radius": "16.666 mm" }),
    ));
    assert_eq!(ids.len(), 8);
    // Half the width, however it is rounded, leaves the short sides out.
    let (_, ids) = drawn(rect(
        json!({ "width": "100 mm / 3", "corner_radius": "100 mm / 6" }),
    ));
    assert_eq!(ids.len(), 6);
}

#[test]
fn a_face_is_named_after_a_side_of_the_shape() {
    let round = rect(json!({ "corner_radius": "5 mm" }));
    let hex = hexagon(json!({ "sides": "n", "across_flats": "10 mm" }));
    for (entity, face) in [
        (rect(json!({})), "plate.side[r.north]"),
        (round.clone(), "plate.side[r.south_east]"),
        (hex.clone(), "plate.side[p.s6]"),
        (
            json!({ "id": "a", "slot": { "from": ["0 mm", "0 mm"], "to": ["9 mm", "5 mm"],
                    "width": "4 mm" } }),
            "plate.side[a.south]",
        ),
    ] {
        let request = request(json!([entity]), on(face)).unwrap();
        assert_eq!(request["features"][2]["on"]["face"], face);
    }
    for (entity, face, says) in [
        (
            rect(json!({})),
            "plate.side[r]",
            "\"r\" is a rectangle, whose faces are side[r.<side>], with the side one of south, \
             east, north, west",
        ),
        (
            rect(json!({})),
            "plate.side[r.south_east]",
            "one of south, east, north, west",
        ),
        (round, "plate.side[r.top]", "south_east"),
        (
            hex,
            "plate.side[p.s7]",
            "\"p\" is a polygon, whose faces are side[p.<side>], with the side one of s1 to s6",
        ),
        (
            json!({ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "9 mm" } }),
            "plate.side[c.south]",
            "\"c\" is one curve, so its face is side[c]",
        ),
    ] {
        let (feature, field, message) = request(json!([entity]), on(face)).unwrap_err();
        assert_eq!((feature.as_str(), field.as_str()), ("t", "on.face"));
        assert!(message.contains(says), "{face}: {message}");
    }
}

/// A section of 5 x 10 mm beside the Z axis, turned about `axis`.
fn turned(axis: Value) -> Vec<Value> {
    vec![
        json!({ "type": "sketch", "id": "section", "intent": "i", "on": { "plane": "XZ" },
                "entities": [{ "id": "r", "rect": { "centre": ["2.5 mm", "11 mm"],
                               "length": "5 mm", "width": "10 mm" } }] }),
        json!({ "type": "revolve", "id": "boss", "intent": "i", "profile": "section",
                "axis": axis, "operation": "add" }),
    ]
}

#[test]
fn a_straight_side_is_a_sketch_line() {
    let plate = json!([rect(json!({ "corner_radius": "5 mm" }))]);
    let line = |name: &str| json!({ "sketch_line": name });
    let made = request(plate.clone(), turned(line("section.r.west"))).unwrap();
    assert_eq!(
        made["features"][3]["axis"],
        json!({ "sketch_line": "section.r.west", "reverse": false })
    );
    for name in ["section.r", "s.r.south_east", "section.r.s1"] {
        let (_, field, message) = request(plate.clone(), turned(line(name))).unwrap_err();
        assert_eq!(field, "axis.sketch_line");
        assert!(message.contains("has no line"), "{name}: {message}");
    }
    // The side on the axis sweeps no face, however the axis is given.
    for axis in [json!({ "axis": "Z" }), line("section.r.west")] {
        let with = |face: &str| {
            let mut more = turned(axis.clone());
            more.extend(on(face));
            request(plate.clone(), more)
        };
        with("boss.side[r.east]").unwrap();
        let (_, _, message) = with("boss.side[r.west]").unwrap_err();
        assert!(message.contains("lies on the revolve axis"), "{message}");
    }
}

#[test]
fn a_shape_is_no_path_for_a_sweep() {
    let slot = json!({ "id": "a", "slot": { "centre": ["0 mm", "0 mm"],
                       "between_centres": "8 mm", "width": "4 mm" } });
    let more = vec![
        json!({ "type": "sketch", "id": "path", "intent": "i", "on": { "plane": "XZ" },
                "entities": [slot] }),
        json!({ "type": "sweep", "id": "pipe", "intent": "i", "profile": "s", "path": "path",
                "operation": "add" }),
    ];
    let (_, field, message) = request(json!([rect(json!({}))]), more).unwrap_err();
    assert_eq!(field, "path");
    assert!(message.contains("slot \"a\", which is closed"), "{message}");
}

/// F-505: a circle with a roof is drawn as an arc and lines. Its round side
/// keeps the circle's name, so what was named after the hole still is.
#[test]
fn a_circle_with_a_roof_keeps_its_name_where_it_is_round() {
    let circle = |roof: Value| json!({ "id": "bore", "circle": { "centre": ["2 mm", "3 mm"], "d": "10 mm", "roof": roof } });
    let (curves, ids) = drawn(circle(json!({ "shape": "teardrop", "toward": "90 deg" })));
    assert_eq!(ids, ["bore", "bore.right", "bore.left"]);
    let lowest = &curves[0]["arc"]["through_mm"];
    assert!((lowest[0].as_f64().unwrap() - 2.0).abs() < 1e-9);
    assert!((lowest[1].as_f64().unwrap() + 2.0).abs() < 1e-9);
    let (_, ids) = drawn(circle(
        json!({ "shape": "flat", "toward": "w / 1 mm * 1 deg" }),
    ));
    assert_eq!(ids, ["bore", "bore.right", "bore.flat", "bore.left"]);

    let teardrop = circle(json!({ "shape": "teardrop", "toward": "90 deg" }));
    for face in [
        "plate.side[bore]",
        "plate.side[bore.left]",
        "plate.side[bore.right]",
    ] {
        request(json!([teardrop.clone()]), on(face)).unwrap();
    }
    let (_, _, message) =
        request(json!([teardrop.clone()]), on("plate.side[bore.flat]")).unwrap_err();
    assert!(message.contains("circle with a roof"), "{message}");
    let round = json!({ "id": "bore", "circle": { "centre": ["0 mm", "0 mm"], "d": "10 mm" } });
    request(json!([round]), on("plate.side[bore.left]")).unwrap_err();

    let (field, _) = refused(circle(json!({ "shape": "teardrop", "toward": "3 mm" })));
    assert_eq!(field, "entities[0].circle.roof.toward");
}

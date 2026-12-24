//! Text on a part (ACW-99): the graph keeps the words and their sizes, and
//! the worker gets the letters as lines and arcs from the app's lettering
//! (AD-04, NF-09).

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use acw_core::rebuild::part_request;
use acw_core::{ChangeSet, Error, Intent, ProjectState};
use serde_json::{Value, json};

/// "L" engraved 0.6 mm deep in the top of a plate, with `patch` on top. A
/// null takes a field away.
fn text(patch: Value) -> Value {
    let mut base = json!({
        "type": "text", "id": "label", "intent": "i-3", "on": { "face": "plate.end" },
        "text": "L", "style": "engraved", "height": "5 mm", "depth": "0.6 mm",
        "at": ["0 mm", "0 mm"]
    });
    if let (Value::Object(b), Value::Object(patch)) = (&mut base, patch) {
        for (key, value) in patch {
            if value.is_null() {
                b.remove(&key);
            } else {
                b.insert(key, value);
            }
        }
    }
    base
}

/// A 60 x 40 x 10 mm plate, then `features` on it.
fn state(features: &[Value], aliases: Value) -> ProjectState {
    let mut graph = json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"], "aliases": aliases,
        "features": [
            { "type": "sketch", "id": "s", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [{ "id": "p", "rect": { "centre": ["0 mm", "0 mm"],
                             "length": "60 mm", "width": "40 mm" } }] },
            { "type": "extrude", "id": "plate", "intent": "i-2", "profile": "s",
              "distance": "10 mm", "operation": "new" },
        ]
    });
    let list = graph["features"].as_array_mut().unwrap();
    list.extend(features.iter().cloned());
    let mut change = ChangeSet::default().set_part("plate", graph);
    for id in ["i-1", "i-2", "i-3"] {
        let why = Intent {
            part: Some("plate".into()),
            feature: None,
            text: format!("why {id}"),
            author: acw_core::Author::User,
            at: "2026-12-24T00:00:00Z".into(),
        };
        change = change.add_intent(id, why);
    }
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    state
}

fn request(state: &ProjectState) -> Result<Value, Error> {
    let values = state.params().evaluate();
    part_request(state, "plate", &values).map(Option::unwrap)
}

fn resolved(patch: Value) -> Value {
    request(&state(&[text(patch)], json!({}))).unwrap()["features"][2].clone()
}

fn refused(features: &[Value], aliases: Value) -> (String, String, String) {
    match request(&state(features, aliases)).unwrap_err() {
        Error::Feature {
            feature,
            field,
            message,
            ..
        } => (feature, field, message),
        other => panic!("not a feature error: {other:?}"),
    }
}

/// Every point of a resolved text's outlines.
fn points(text: &Value) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    let pieces = text["letters"].as_array().unwrap().iter();
    for piece in pieces.flat_map(|l| l["pieces"].as_array().unwrap()) {
        let loops = std::iter::once(&piece["outline"]).chain(piece["holes"].as_array().unwrap());
        for curve in loops.flat_map(|l| l["curves"].as_array().unwrap()) {
            let numbers: Vec<f64> = serde_json::from_value(curve.clone()).unwrap();
            let [.., x, y] = numbers.as_slice() else {
                panic!("not a point: {curve}")
            };
            out.push([*x, *y]);
        }
    }
    out
}

fn extent(text: &Value, axis: usize) -> (f64, f64) {
    let along = points(text).into_iter().map(|p| p[axis]);
    along.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
        (lo.min(v), hi.max(v))
    })
}

#[test]
fn a_text_goes_out_as_the_outlines_of_its_letters() {
    let t = resolved(json!({ "text": "L i", "at": ["3 mm", "4 mm"] }));
    assert_eq!(
        (&t["type"], &t["style"], &t["body"], &t["on"]),
        (
            &json!("text"),
            &json!("engraved"),
            &json!("main"),
            &json!({ "face": "plate.end", "expect": "one" })
        )
    );
    assert_eq!(t["at_mm"], json!([3.0, 4.0]));
    assert_eq!(
        (&t["depth_mm"], &t["height_mm"], &t["angle_deg"]),
        (&json!(0.6), &json!(5.0), &json!(0.0))
    );
    // A space is no letter, and an "i" has its dot.
    let letters = t["letters"].as_array().unwrap();
    assert_eq!(letters.len(), 2);
    assert_eq!(
        (&letters[0]["char"], &letters[1]["char"]),
        (&json!("L"), &json!("i"))
    );
    assert_eq!(letters[1]["pieces"].as_array().unwrap().len(), 2);
    // The words stay with the core: the worker draws no font.
    assert!(t.get("text").is_none());
    // Held in its middle: as far to the left as to the right.
    let (left, right) = extent(&t, 0);
    let width = t["width_mm"].as_f64().unwrap();
    assert!((left + width / 2.0).abs() < 0.1 && (right - width / 2.0).abs() < 0.1);
    assert!(t["detail_mm"].as_f64().unwrap() > 0.5);
}

#[test]
fn an_end_and_an_angle_place_the_text() {
    let l = resolved(json!({ "align": "left" }));
    let (left, _) = extent(&l, 0);
    assert!(left.abs() < 0.01, "{left}");
    let r = resolved(json!({ "align": "right" }));
    let (_, right) = extent(&r, 0);
    assert!(right.abs() < 0.01, "{right}");

    // A quarter turn is exact: what was up is to the left.
    let flat = resolved(json!({}));
    let turned = resolved(json!({ "angle": "90 deg" }));
    let expected: Vec<[f64; 2]> = points(&flat).iter().map(|[x, y]| [0.0 - y, *x]).collect();
    assert_eq!(points(&turned), expected);
    // Any turn is taken within one full one.
    let back = resolved(json!({ "angle": "-270 deg" }));
    assert_eq!(
        (&back["angle_deg"], &back["hash"]),
        (&json!(90.0), &turned["hash"])
    );
    // The numbers are whole nanometres, so they are short, and the same on
    // every system.
    let odd = resolved(json!({ "angle": "33 deg" }));
    assert!(
        points(&odd)
            .iter()
            .flatten()
            .all(|v| v.to_string().len() <= 10)
    );
}

#[test]
fn sizes_come_from_parameters_and_every_size_counts() {
    let base = resolved(json!({}));
    assert_eq!(
        resolved(json!({ "height": "2 mm + 3 mm" }))["hash"],
        base["hash"]
    );
    for patch in [
        json!({ "text": "R" }),
        json!({ "height": "6 mm" }),
        json!({ "depth": "0.8 mm" }),
        json!({ "style": "raised" }),
        json!({ "at": ["1 mm", "0 mm"] }),
        json!({ "align": "left" }),
        json!({ "angle": "10 deg" }),
    ] {
        assert_ne!(resolved(patch.clone())["hash"], base["hash"], "{patch}");
    }
}

#[test]
fn a_text_that_cannot_be_drawn_is_refused_at_its_field() {
    for (patch, field, says) in [
        (json!({ "text": "" }), "text", "the text is empty"),
        (json!({ "text": "前" }), "text", "no '前'"),
        (json!({ "text": "a\nb" }), "text", "a text is one line"),
        (json!({ "height": "0 mm" }), "height", "above zero"),
        (json!({ "depth": "-1 mm" }), "depth", "above zero"),
        (json!({ "height": "5 deg" }), "height", ""),
        (json!({ "angle": "5 mm" }), "angle", ""),
        (json!({ "on": { "face": "plate" } }), "on.face", ""),
        (json!({ "body": "other" }), "body", ""),
    ] {
        let (feature, at, message) = refused(&[text(patch.clone())], json!({}));
        assert_eq!(
            (feature.as_str(), at.as_str()),
            ("label", field),
            "{patch}: {message}"
        );
        assert!(message.contains(says), "{patch}: {message}");
    }
}

#[test]
fn an_engraved_text_makes_wall_and_floor_and_a_raised_one_outer_and_top() {
    for (style, made, not, says) in [
        (
            "engraved",
            ["label.wall", "label.floor"],
            "label.top",
            "makes wall and floor",
        ),
        (
            "raised",
            ["label.outer", "label.top"],
            "label.wall",
            "makes outer and top",
        ),
    ] {
        let label = [text(json!({ "style": style }))];
        for name in made {
            assert!(
                request(&state(&label, json!({ "x": name }))).is_ok(),
                "{name}"
            );
        }
        for name in [not, "label[a].wall", "label.start"] {
            let (_, field, message) = refused(&label, json!({ "x": name }));
            assert_eq!(field, "aliases.x", "{name}");
            assert!(message.contains(says), "{name}: {message}");
        }
    }
}

/// A pattern repeats a text. A mirror would turn it into mirror writing.
#[test]
fn a_pattern_copies_text_and_a_mirror_does_not() {
    let row = json!({
        "type": "pattern", "id": "row", "intent": "i-3", "features": ["label"],
        "linear": { "direction": { "axis": "X" }, "count": 2, "spacing": "10 mm" }
    });
    let mirror = |of: &str| {
        json!({ "type": "mirror", "id": "m", "intent": "i-3", "features": [of],
                "plane": { "plane": "YZ" } })
    };
    let aliases = json!({ "x": "row[1]/label.floor" });
    assert!(request(&state(&[text(json!({})), row.clone()], aliases)).is_ok());
    for features in [
        vec![text(json!({})), mirror("label")],
        vec![text(json!({})), row, mirror("row")],
    ] {
        let (feature, field, message) = refused(&features, json!({}));
        assert_eq!((feature.as_str(), field.as_str()), ("m", "features[0]"));
        assert!(
            message.contains("mirror image of the text \"label\""),
            "{message}"
        );
        assert!(message.contains("a text of its own"), "{message}");
    }
}

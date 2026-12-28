//! A bought component that stands in the project by itself, and the holes that
//! another part has for it (F-404; Appendix B, 5.3): where it lies in that
//! part follows from where both stand.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use acw_core::{Author, ChangeSet, Element, Intent, Placement, ProjectState, carried};
use serde_json::{Value, json};

const MOTOR: &str = "hobbywing-quicrun-3652sl-g2";

fn component(patch: &Value) -> Value {
    let mut feature = json!({ "type": "component", "id": "motor", "intent": "i-1",
                              "component": MOTOR, "on": { "plane": "XY" } });
    for (key, value) in patch.as_object().unwrap() {
        feature[key] = value.clone();
    }
    feature
}

fn part(id: &str, features: Vec<Value>) -> Value {
    json!({ "schema_version": 1, "part": id, "bodies": ["main"], "features": features })
}

fn state(parts: Vec<(&str, Value)>, places: &[(&str, Value)]) -> ProjectState {
    let element = |value: Value| serde_json::from_value::<Element>(value).unwrap();
    let spec = acw_rules::component::builtin_component(MOTOR)
        .unwrap()
        .unwrap();
    let mut change = ChangeSet::default()
        .add_intent(
            "i-1",
            Intent {
                part: None,
                feature: None,
                text: "why".into(),
                author: Author::User,
                at: "2026-12-24T00:00:00Z".into(),
            },
        )
        .set_component(MOTOR, serde_json::to_value(&spec).unwrap())
        .set_element(
            "rear",
            element(json!({ "kind": "point", "at": ["-50 mm", "0 mm", "10 mm"] })),
        )
        .set_element(
            "deck",
            element(json!({ "kind": "plane", "plane": "XY", "offset": "10 mm" })),
        );
    for (id, graph) in parts {
        change = change.set_part(id, graph);
    }
    for (place, held) in places {
        let held: Placement = serde_json::from_value(held.clone()).unwrap();
        change = change.set_placement(place, held);
    }
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    state
}

/// Only a part that is the component as it comes stands for it: one that moves
/// it, or holds more, is a part of the user's.
#[test]
fn a_part_is_a_component_only_as_it_comes() {
    let alone = |patch: Value| {
        let state = state(vec![("motor", part("motor", vec![component(&patch)]))], &[]);
        carried::carried(&state, "motor").map(|of| of.component.to_string())
    };
    assert_eq!(alone(json!({})).as_deref(), Some(MOTOR));
    assert_eq!(alone(json!({ "reverse": false })).as_deref(), Some(MOTOR));
    for moved in [
        json!({ "at": ["1 mm", "0 mm"] }),
        json!({ "turn": "90 deg" }),
        json!({ "offset": "2 mm" }),
        json!({ "reverse": true }),
        json!({ "suppressed": true }),
        json!({ "on": { "plane": "XZ" } }),
    ] {
        assert_eq!(alone(moved.clone()), None, "{moved}");
    }
    let mut second = component(&json!({}));
    second["id"] = json!("other");
    let two = part("motor", vec![component(&json!({})), second]);
    let state = state(vec![("motor", two)], &[]);
    assert!(carried::carried(&state, "motor").is_none());
    assert_eq!(carried::all(&state).count(), 0);
}

/// A shock by itself is as long as its feature says, and the parts it hangs on
/// find its eyes there.
#[test]
fn a_component_by_itself_can_have_a_length() {
    let of = "rc4wd-king-dual-spring-110";
    let shock = |length: Value| {
        let patch = json!({ "component": of, "length": length });
        let parts = vec![("damper", part("damper", vec![component(&patch)]))];
        let place = json!({ "part": "damper", "on": { "skeleton": "rear" } });
        let mut state = state(parts, &[("damper", place)]);
        let spec = acw_rules::component::builtin_component(of)
            .unwrap()
            .unwrap();
        let spec = serde_json::to_value(spec).unwrap();
        let change = ChangeSet::default().set_component(of, spec);
        state.apply(&change).unwrap();
        let values = state.params().evaluate();
        assert_eq!(carried::carried(&state, "damper").unwrap().component, of);
        carried::set_at(&state, &values, "damper").map(|spec| spec.mounting_holes()[1].x_mm)
    };
    assert_eq!(shock(json!(null)), Ok(110.0));
    assert_eq!(shock(json!("95 mm")), Ok(95.0));
    assert!(shock(json!("60 mm")).unwrap_err().contains("75 to 110 mm"));
}

/// Where the component lies in the plate, whichever of the two is turned.
#[test]
fn where_it_lies_in_another_part_follows_from_both_places() {
    let at = |motor: Value, plate: &[(&str, Value)]| {
        let mut places = vec![("motor", motor)];
        places.extend_from_slice(plate);
        let parts = vec![
            ("motor", part("motor", vec![component(&json!({}))])),
            ("plate", part("plate", vec![])),
        ];
        let state = state(parts, &places);
        let values = state.params().evaluate();
        carried::seat_in(&state, &values, "motor", "plate")
    };
    let motor =
        |turn: [&str; 3]| json!({ "part": "motor", "on": { "skeleton": "rear" }, "turn": turn });
    let upright = ["0 deg", "0 deg", "0 deg"];
    let plate = |turn: &str| {
        json!({ "part": "plate", "on": { "skeleton": "deck" }, "offset": ["20 mm", "0 mm", "0 mm"],
                "turn": ["0 deg", "0 deg", turn] })
    };
    let near = |a: [f64; 3], b: [f64; 3]| {
        let off = a.iter().zip(b).map(|(a, b)| (a - b).abs());
        assert!(off.fold(0.0, f64::max) < 1e-9, "{a:?} is not {b:?}");
    };

    // The motor stands at X -50 and the plate at X 20.
    let seat = at(motor(upright), &[("plate", plate("0 deg"))]).unwrap();
    near(seat.apply([0.0; 3]), [-70.0, 0.0, 0.0]);
    // The plate is turned a quarter to the left, so what lay along its -X lies along its +Y.
    let seat = at(motor(upright), &[("plate", plate("90 deg"))]).unwrap();
    near(seat.apply([0.0; 3]), [0.0, 70.0, 0.0]);
    // A motor that lies along Y points that way in the plate too.
    let seat = at(
        motor(["-90 deg", "0 deg", "0 deg"]),
        &[("plate", plate("0 deg"))],
    )
    .unwrap();
    near(seat.apply([0.0, 0.0, 30.0]), [-70.0, 30.0, 0.0]);

    // Without one place there is no one answer.
    let nowhere = at(motor(upright), &[]).unwrap_err();
    assert!(nowhere.contains("stands nowhere yet"), "{nowhere}");
    let twice = [("plate", plate("0 deg")), ("spare", plate("90 deg"))];
    let twice = at(motor(upright), &twice).unwrap_err();
    assert!(twice.contains("stands in 2 places"), "{twice}");
}

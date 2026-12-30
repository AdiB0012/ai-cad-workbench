//! What each feature is in one line, and the bought parts a project holds:
//! what the project panel lists (F-107, F-401, F-407).

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use acw_core::gist::{Bought, bought, of_part, stand_under};
use acw_core::{ChangeSet, ProjectState};
use serde_json::{Value, json};

const MOTOR: &str = "hobbywing-quicrun-3652sl-g2";

fn part(id: &str, features: Value) -> Value {
    json!({ "schema_version": 1, "part": id, "bodies": ["main"], "features": features })
}

fn applied(change: &ChangeSet) -> ProjectState {
    let mut state = ProjectState::new();
    state.apply(change).unwrap();
    state
}

/// Each feature of a part of `features` as `what main count`, `-` for none.
fn lines(change: ChangeSet, features: Value) -> Vec<String> {
    let state = applied(&change.set_part("plate", part("plate", features)));
    let gists = of_part(&state, "plate", &state.params().evaluate());
    let line = |gist: Value| match gist {
        Value::Null => "-".to_string(),
        gist => {
            let count = gist["count"].as_u64();
            let count = count.map_or_else(|| "-".to_string(), |n| n.to_string());
            let main = match &gist["main"] {
                Value::Null => "-".to_string(),
                main => main.to_string(),
            };
            format!("{} {main} {count}", gist["what"].as_str().unwrap())
        }
    };
    gists.into_iter().map(|g| line(json!(g))).collect()
}

fn sketch(id: &str, entities: Value) -> Value {
    json!({ "type": "sketch", "id": id, "intent": "i", "on": { "plane": "XY" }, "entities": entities })
}

fn extrude(id: &str, profile: &str, distance: &str, operation: &str) -> Value {
    json!({ "type": "extrude", "id": id, "intent": "i", "profile": profile, "distance": distance,
            "operation": operation })
}

fn slot(id: &str, x: &str) -> Value {
    json!({ "id": id, "slot": { "centre": [x, "0 mm"], "between_centres": "20 mm", "width": "4 mm" } })
}

fn screws(id: &str, at: Value) -> Value {
    json!({ "type": "standard_part", "id": id, "intent": "i", "on": { "plane": "XY" }, "at": at,
            "kind": "screw", "size": "M3", "length": "8 mm" })
}

fn two_points() -> Value {
    json!([{ "id": "a", "at": ["0 mm", "0 mm"] }, { "id": "b", "at": ["9 mm", "0 mm"] }])
}

#[test]
fn a_size_comes_with_its_parameters_worked_out() {
    let change = ChangeSet::default()
        .set_parameter("base_t", "4 mm")
        .set_parameter("bore", "base_t * 3 + 1 mm")
        .set_parameter("n", "2 + 1");
    let features = json!([
        sketch("outline", json!([{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "60 mm" } }])),
        extrude("floor", "outline", "base_t / 2", "new"),
        { "type": "hole", "id": "hub", "intent": "i", "on": { "face": "floor.end" }, "kind": "plain",
          "diameter": "bore", "at": two_points() },
        { "type": "fillet", "id": "soft", "intent": "i", "radius": "base_t / 4",
          "edges": [{ "id": "e", "edge": ["floor.end", "floor.side[c]"] }] },
        { "type": "pattern", "id": "ring", "intent": "i", "features": ["hub"],
          "polar": { "axis": { "axis": "Z" }, "count": "n" } },
        extrude("lost", "outline", "nobody", "add"),
    ]);
    assert_eq!(
        lines(change, features),
        [
            "sketch - -",
            r#"extrude {"length_mm":2.0} -"#,
            r#"hole {"diameter_mm":13.0} 2"#,
            r#"fillet {"radius_mm":1.0} -"#,
            "pattern - 3",
            // A size that does not evaluate shows as none.
            "extrude - -",
        ]
    );
}

#[test]
fn what_a_cut_is_comes_from_its_sketch() {
    let circle = json!({ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "6 mm" } });
    let features = json!([
        sketch("slots", json!([slot("s1", "0 mm"), slot("s2", "30 mm")])),
        sketch("mixed", json!([slot("s1", "0 mm"), circle])),
        extrude("vents", "slots", "through", "cut"),
        extrude("rail", "slots", "3 mm", "add"),
        extrude("pocket", "mixed", "through", "cut"),
        extrude("dent", "gone", "1 mm", "cut"),
    ]);
    assert_eq!(
        lines(ChangeSet::default(), features)[2..],
        [
            r#"slot "through" 2"#,
            r#"extrude {"length_mm":3.0} -"#,
            r#"cut "through" -"#,
            r#"cut {"length_mm":1.0} -"#,
        ]
    );
}

#[test]
fn a_hole_by_kind_shows_the_size_its_table_names() {
    let hole = |id: &str, kind: &str, size: &str, at: Value| {
        json!({ "type": "hole", "id": id, "intent": "i", "on": { "face": "floor.end" }, "kind": kind,
                "size": size, "at": at })
    };
    let points = json!([
        { "id": "p1", "point": { "at": ["0 mm", "0 mm"] } },
        { "id": "p2", "point": { "at": ["5 mm", "0 mm"] } },
        { "id": "p3", "point": { "at": ["9 mm", "0 mm"] } },
        { "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "30 mm" } },
    ]);
    let features = json!([
        sketch("spots", points),
        hole("through_holes", "clearance", "M3", two_points()),
        hole("inserts", "heat_insert", "M3", json!({ "sketch": "spots" })),
        hole("seat", "bearing_seat", "608", json!([{ "id": "a", "at": ["0 mm", "0 mm"] }])),
        // A feature nobody can read costs the others nothing.
        { "type": "wormhole", "id": "odd" },
        screws("bolts", json!({ "hole": "inserts" })),
    ]);
    let shown = lines(ChangeSet::default(), features);
    assert_eq!(
        shown[1..5],
        [
            r#"hole {"size":"M3"} 2"#,
            r#"insert_hole {"size":"M3"} 3"#,
            r#"bearing_seat {"size":"608"} 1"#,
            "-",
        ]
    );
    assert!(shown[5].starts_with(r#"standard_part {"bought":"#) && shown[5].ends_with(" 3"));
}

/// Each bought part as `kind size length count: part/feature count, …`.
fn listed(all: &[Bought]) -> Vec<String> {
    let line = |b: &Bought| {
        let at =
            b.at.iter()
                .map(|h| format!("{}/{} {}", h.part, h.feature, h.count));
        let at: Vec<String> = at.collect();
        let what = match &b.item.component {
            Some(component) => component.model.clone(),
            None => b.item.size.clone().unwrap(),
        };
        let style = b.item.style.unwrap_or("-");
        let length = b.item.length_mm.unwrap_or_default();
        format!(
            "{} {what} {style} {length} × {}: {}",
            b.item.kind,
            b.count,
            at.join(", ")
        )
    };
    all.iter().map(line).collect()
}

#[test]
fn bought_parts_are_counted_across_the_project_with_every_copy() {
    let pattern = |id: &str, of: &str, count: u32| {
        json!({ "type": "pattern", "id": id, "intent": "i", "features": [of],
                "linear": { "direction": { "axis": "X" }, "count": count, "spacing": "20 mm" } })
    };
    let mut hidden = screws("spare", two_points());
    hidden["suppressed"] = json!(true);
    let mut long = screws("long", two_points());
    long["length"] = json!("l");
    let mut button = screws("button", two_points());
    button["style"] = json!("button_head");
    let floor = json!([
        screws("bolts", two_points()),
        pattern("row", "bolts", 3),
        // A copy of copies: the row's four, once more.
        { "type": "mirror", "id": "other_side", "intent": "i", "features": ["row"],
          "plane": { "plane": "YZ" } },
        hidden, long, button,
        { "type": "standard_part", "id": "seat", "intent": "i", "on": { "plane": "XY" },
          "at": two_points(), "kind": "bearing", "size": "608" },
        { "type": "component", "id": "motor", "intent": "i", "component": MOTOR,
          "on": { "plane": "XY" } },
    ]);
    let insert = json!([{ "type": "standard_part", "id": "inserts", "intent": "i",
        "on": { "plane": "XY" }, "at": two_points(), "kind": "heat_insert", "size": "M3" },
        // The usual head, said out loud, is the same screw.
        screws("bolts", json!([{ "id": "a", "at": ["0 mm", "0 mm"] }]))]);
    let mut wheel = insert.clone();
    wheel[1]["style"] = json!("socket_head");
    let motor = acw_rules::component::builtin_component(MOTOR)
        .unwrap()
        .unwrap();
    let place = |x: &str| {
        let place =
            json!({ "part": "wheel", "on": { "skeleton": "axle" }, "offset": [x, "0 mm", "0 mm"] });
        serde_json::from_value(place).unwrap()
    };
    let change = ChangeSet::default()
        .set_parameter("l", "10 mm")
        .set_component(MOTOR, serde_json::to_value(&motor).unwrap())
        .set_part("floor", part("floor", floor))
        .set_part("wheel", part("wheel", wheel))
        .set_placement("wheel_left", place("-1 mm"))
        .set_placement("wheel_right", place("1 mm"));
    let state = applied(&change);
    let model = &motor.model;
    assert_eq!(
        listed(&bought(&state, &state.params().evaluate())),
        [
            // The wheel stands at two places, the floor at none yet.
            "heat_insert M3x5.7 - 0 × 4: wheel/inserts 4".to_string(),
            "screw M3 - 8 × 12: floor/bolts 10, wheel/bolts 2".to_string(),
            "screw M3 - 10 × 2: floor/long 2".to_string(),
            "screw M3 button_head 8 × 2: floor/button 2".to_string(),
            "bearing 608 - 0 × 2: floor/seat 2".to_string(),
            format!("component {model} - 0 × 1: floor/motor 1"),
        ]
    );
}

#[test]
fn a_component_nobody_can_read_goes_by_its_id() {
    let features = json!([{ "type": "component", "id": "motor", "intent": "i", "component": "gone",
        "on": { "plane": "XY" } }]);
    let state = applied(&ChangeSet::default().set_part("floor", part("floor", features)));
    let all = bought(&state, &state.params().evaluate());
    assert_eq!(listed(&all), ["component gone - 0 × 1: floor/motor 1"]);
    assert_eq!(all[0].item.component.as_ref().unwrap().category, None);
}

/// F-406: the solids of a rebuild stand under the feature that placed or
/// copied them, so a weight is counted there.
#[test]
fn bought_parts_are_counted_under_the_feature_that_copies_them() {
    let row = json!({ "type": "pattern", "id": "row", "intent": "i", "features": ["screws"],
                      "linear": { "direction": { "axis": "X" }, "spacing": "10 mm", "count": 3 } });
    let twin = json!({ "type": "mirror", "id": "twin", "intent": "i", "plane": { "plane": "YZ" },
                       "features": ["screws", "row"] });
    let features = json!([screws("screws", two_points()), row, twin]);
    let state = applied(&ChangeSet::default().set_part("plate", part("plate", features)));
    let values = state.params().evaluate();
    let under = stand_under(&state, "plate", &values);
    let counts: Vec<(&str, u32)> = under
        .iter()
        .map(|(feature, items)| (feature.as_str(), items.iter().map(|(_, n)| n).sum()))
        .collect();
    assert_eq!(counts, [("row", 4), ("screws", 2), ("twin", 6)]);
    assert_eq!(bought(&state, &values)[0].count, 12);
    // An M3 of 8 mm: 0.95 g for 10 mm, and 2 mm less of its thread.
    let mass_g = under["row"][0].0.mass_g().unwrap();
    assert!((mass_g - 0.863).abs() < 0.005, "{mass_g}");
}

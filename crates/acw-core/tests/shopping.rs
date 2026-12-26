//! What the project needs, counted from its parts: the shopping list's
//! counts (F-706, AC-09).

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use acw_core::gist::{Bought, Holder};
use acw_core::shopping::{Needed, needed, pieces};
use acw_core::{ChangeSet, Price, Prices, ProjectState};
use serde_json::{Value, json};

const MOTOR: &str = "hobbywing-quicrun-3652sl-g2";

fn part(features: Value) -> Value {
    json!({ "schema_version": 1, "bodies": ["main"], "features": features })
}

/// A model of these parts, each at that many places. None: not placed.
fn model(parts: Vec<(&str, usize, Value)>) -> ProjectState {
    let mut change = ChangeSet::default();
    for (id, places, features) in parts {
        change = change.set_part(id, part(features));
        for place in 0..places {
            let on = json!({ "part": id, "on": { "skeleton": "axle" } });
            let on = serde_json::from_value(on).unwrap();
            change = change.set_placement(&format!("{id}_{place}"), on);
        }
    }
    applied(&change)
}

fn applied(change: &ChangeSet) -> ProjectState {
    let mut state = ProjectState::new();
    state.apply(change).unwrap();
    state
}

fn points(count: usize) -> Value {
    let point =
        |i: usize| json!({ "id": format!("p{i}"), "at": [format!("{} mm", i * 9), "0 mm"] });
    (0..count).map(point).collect()
}

fn hole(id: &str, kind: &str, size: &str, at: Value) -> Value {
    json!({ "type": "hole", "id": id, "intent": "i", "on": { "face": "floor.end" }, "kind": kind,
            "size": size, "at": at })
}

fn stands(id: &str, kind: &str, size: &str, at: Value) -> Value {
    json!({ "type": "standard_part", "id": id, "intent": "i", "on": { "plane": "XY" }, "at": at,
            "kind": kind, "size": size })
}

fn screw(id: &str, size: &str, length: &str, at: Value) -> Value {
    let mut screw = stands(id, "screw", size, at);
    screw["length"] = json!(length);
    screw
}

fn row(id: &str, of: &[&str], count: u32) -> Value {
    json!({ "type": "pattern", "id": id, "intent": "i", "features": of,
            "linear": { "direction": { "axis": "X" }, "count": count, "spacing": "20 mm" } })
}

fn needs(state: &ProjectState) -> Needed {
    needed(state, &state.params().evaluate())
}

/// Each thing to buy as `key × count`.
fn listed(items: &[Bought]) -> Vec<String> {
    let line = |b: &Bought| format!("{} × {}", b.item.key(), b.count);
    items.iter().map(line).collect()
}

fn list(state: &ProjectState) -> Vec<String> {
    listed(&needs(state).items)
}

fn at(holders: &[Holder]) -> Vec<String> {
    let line = |h: &Holder| format!("{}/{} {}", h.part, h.feature, h.count);
    holders.iter().map(line).collect()
}

/// The reference car's parts that hold something bought.
///
/// | Part | Pieces | In one piece |
/// | --- | --- | --- |
/// | floor_front | 1 | flange, head side: 3 screws M3x10; 2 inserts for the nose, copied twice |
/// | floor_rear | 1 | flange, insert side: 3 inserts; 4 nuts M3 in pockets |
/// | motor_mount | 1 | the motor on 6 of its holes, with 6 screws M3x6; 4 clearance holes to the floor |
/// | nose | 1 | 4 clearance holes, 4 screws M3x12 in them |
/// | upright | 4 | 2 seats for a 608, a bearing drawn in one of them; a shaft of 8 mm |
/// | wheel | 4 | nothing |
fn car() -> ProjectState {
    let motor = acw_rules::component::builtin_component(MOTOR)
        .unwrap()
        .unwrap();
    let on_motor = json!({ "component": "motor", "item": "mount.holes" });
    let lugs = |id: &str, thick: &str| {
        let lug = |i: usize| json!({ "id": format!("p{i}"), "at": [format!("{} mm", i * 30), "0 mm"], "toward": "90 deg" });
        let at: Vec<Value> = (0..3).map(lug).collect();
        json!({ "type": "split_joint", "id": id, "intent": "i", "shape": "lug", "end": "plug",
                "on": { "face": "floor.end" }, "length": "20 mm", "width": "12 mm", "depth": thick,
                "wall": "5 mm", "at": at })
    };
    let mut state = model(vec![
        (
            "floor_front",
            1,
            json!([
                lugs("seam_head_lugs", "4.5 mm"),
                hole("seam_screw_holes", "clearance", "M3", points(3)),
                hole("nose_inserts", "heat_insert", "M3", points(2)),
                row("nose_rows", &["nose_inserts"], 2),
            ]),
        ),
        (
            "floor_rear",
            1,
            json!([
                lugs("seam_insert_lugs", "8 mm"),
                hole("seam_inserts", "heat_insert", "M3", points(3)),
                hole("mount_nuts", "captive_nut", "M3", points(4)),
            ]),
        ),
        (
            "motor_mount",
            1,
            json!([
                { "type": "component", "id": "motor", "intent": "i", "component": MOTOR,
                  "on": { "plane": "XY" } },
                hole("motor_holes", "clearance", "M3", on_motor),
                screw("motor_screws", "M3", "6 mm", json!({ "hole": "motor_holes" })),
                hole("floor_holes", "clearance", "M3", points(4)),
            ]),
        ),
        (
            "nose",
            1,
            json!([
                hole("floor_holes", "clearance", "M3", points(4)),
                screw("floor_screws", "M3", "12 mm", points(4)),
            ]),
        ),
        (
            "upright",
            4,
            json!([
                hole("inner", "bearing_seat", "608", points(1)),
                stands("inner_bearing", "bearing", "608ZZ", json!({ "hole": "inner" })),
                hole("outer", "bearing_seat", "608", points(1)),
                { "type": "standard_part", "id": "axle", "intent": "i", "on": { "plane": "XY" },
                  "at": points(1), "kind": "shaft", "size": "8", "length": "track / 10" },
            ]),
        ),
        ("wheel", 4, json!([])),
    ]);
    let change = ChangeSet::default()
        .set_parameter("track", "280 mm")
        .set_component(MOTOR, serde_json::to_value(&motor).unwrap());
    state.apply(&change).unwrap();
    state
}

#[test]
fn every_part_and_fastener_of_the_car_is_counted_and_follows_an_edit_and_its_undo() {
    let mut state = car();
    let count = pieces(&state, &state.params().evaluate());
    assert_eq!(count.values().sum::<u32>(), 12);
    assert_eq!((count["wheel"], count["upright"], count["nose"]), (4, 4, 1));
    let whole = [
        "heat_insert.M3x5.7 × 7",
        // The mount's four nuts have no screw in the model yet.
        "screw.M3 × 4",
        "screw.M3.6 × 6",
        // The flange's: through 4.5 mm of lug into an insert's hole.
        "screw.M3.10 × 3",
        "screw.M3.12 × 4",
        "nut.M3 × 4",
        // Two seats in four uprights. The bearing that is drawn is one of them.
        "bearing.608 × 8",
        "shaft.8.28 × 4",
        "component.hobbywing-quicrun-3652sl-g2 × 1",
    ];
    assert_eq!(list(&state), whole);
    let screws = &needs(&state).items[1];
    assert_eq!(screws.item.length_mm, None);
    // Its threads are named: all that a screw M3 may go into.
    assert_eq!(
        at(&screws.at),
        [
            "floor_front/nose_inserts 4",
            "floor_rear/seam_inserts 3",
            "floor_rear/mount_nuts 4",
            "motor_mount/motor_holes 6",
        ]
    );
    // 3 + 6 + 4 + 4 clearance holes for 17 screws: none too many.
    assert_eq!(needs(&state).passing, []);

    // A fifth upright, a thicker lug and a longer axle, and back.
    let mut front = state.part("floor_front").unwrap().clone();
    front["features"][0]["depth"] = json!("10 mm");
    let on = json!({ "part": "upright", "on": { "skeleton": "axle" } });
    let edit = ChangeSet::default()
        .set_part("floor_front", front)
        .set_parameter("track", "300 mm")
        .set_placement("upright_spare", serde_json::from_value(on).unwrap());
    let undo = state.apply(&edit).unwrap();
    let changed = list(&state);
    for line in ["screw.M3.16 × 3", "bearing.608 × 10", "shaft.8.30 × 5"] {
        assert!(changed.iter().any(|l| l == line), "{line}: {changed:?}");
    }
    assert_eq!(changed.len(), whole.len());
    state.apply(&undo).unwrap();
    assert_eq!(list(&state), whole);
}

#[test]
fn a_hole_asks_for_one_part_whether_or_not_it_is_drawn() {
    let one = |features: Value| list(&model(vec![("hub", 0, features)]));
    let insert = || hole("inserts", "heat_insert", "M3", points(4));
    // Nothing drawn, and a screw drawn in the insert's hole.
    assert_eq!(
        one(json!([insert()])),
        ["heat_insert.M3x5.7 × 4", "screw.M3 × 4"]
    );
    assert_eq!(
        one(json!([
            insert(),
            screw("bolts", "M3", "8 mm", json!({ "hole": "inserts" }))
        ])),
        ["heat_insert.M3x5.7 × 4", "screw.M3.8 × 4"]
    );
    // Drawn in the holes, or at points of their own: the same four.
    let drawn = stands(
        "made_of_brass",
        "heat_insert",
        "M3",
        json!({ "hole": "inserts" }),
    );
    let beside = stands("made_of_brass", "heat_insert", "M3x5.7", points(4));
    for there in [drawn.clone(), beside] {
        assert_eq!(
            one(json!([insert(), there])),
            ["heat_insert.M3x5.7 × 4", "screw.M3 × 4"]
        );
    }
    // The holes were copied and the inserts in them were not.
    assert_eq!(
        one(json!([insert(), drawn, row("rows", &["inserts"], 3)])),
        ["heat_insert.M3x5.7 × 12", "screw.M3 × 12"]
    );
    // More are drawn than there are holes: those count.
    let many = stands("spare", "heat_insert", "M3", points(6));
    assert_eq!(
        one(json!([insert(), many])),
        ["heat_insert.M3x5.7 × 6", "screw.M3 × 6"]
    );
    // Another size than the hole's is another part to buy.
    let long = stands("long", "nut", "M4", points(1));
    assert_eq!(
        one(json!([
            hole("pocket", "captive_nut", "M3", points(1)),
            long
        ])),
        ["screw.M3 × 1", "screw.M4 × 1", "nut.M3 × 1", "nut.M4 × 1"]
    );
    let mut off = insert();
    off["suppressed"] = json!(true);
    assert_eq!(one(json!([off])), Vec::<String>::new());
}

#[test]
fn a_screw_counts_at_its_thread_and_holes_without_one_are_named() {
    let state = model(vec![
        (
            "lid",
            0,
            json!([
                hole("holes", "clearance", "M3", points(4)),
                hole("others", "clearance", "M10", points(1)),
                hole("plain", "plain", "M3", points(9))
            ]),
        ),
        (
            "gasket",
            2,
            json!([hole("holes", "clearance", "M3", points(4))]),
        ),
        (
            "box_base",
            0,
            json!([hole("threads", "tapped", "M3", points(4))]),
        ),
    ]);
    let found = needs(&state);
    // Through the lid and two gaskets into the box: four screws, not twelve.
    assert_eq!(listed(&found.items), ["screw.M3 × 4"]);
    let passing: Vec<(&str, u32, u32)> = found
        .passing
        .iter()
        .map(|p| (p.thread.as_str(), p.holes, p.screws))
        .collect();
    assert_eq!(passing, [("M3", 12, 4), ("M10", 1, 0)]);
    assert_eq!(at(&found.passing[0].at), ["gasket/holes 8", "lid/holes 4"]);
}

/// A size may be written `m3`, as the tables of the rules engine read it.
#[test]
fn a_thread_is_the_same_however_its_size_is_written() {
    let tapped = hole("tapped", "tapped", "m3", points(2));
    let bolts = |at: Value| screw("bolts", "M3", "8 mm", at);
    let state = model(vec![(
        "block",
        0,
        json!([tapped, bolts(json!({ "hole": "tapped" }))]),
    )]);
    assert_eq!(list(&state), ["screw.M3.8 × 2"]);
    // Clearance holes in two spellings are holes for one thread.
    let state = model(vec![(
        "lid",
        0,
        json!([
            hole("left", "clearance", "m3", points(2)),
            hole("right", "clearance", "M3", points(1)),
            bolts(json!({ "hole": "left" })),
        ]),
    )]);
    let found = needs(&state);
    assert_eq!(listed(&found.items), ["screw.M3.8 × 2"]);
    let passing = &found.passing[0];
    assert_eq!((passing.thread.as_str(), found.passing.len()), ("M3", 1));
    assert_eq!((passing.holes, passing.screws), (3, 2));
}

#[test]
fn a_joints_loose_pins_and_keys_count_as_often_as_it_takes_them() {
    let pins = |id: &str, count: usize| {
        json!({ "type": "alignment_pin", "id": id, "intent": "i", "on": { "face": "floor.end" },
                "at": points(count), "end": "hole", "diameter": "3 mm", "length": "8 mm",
                "fit": "press" })
    };
    let slot = |id: &str| {
        json!({ "type": "dovetail", "id": id, "intent": "i", "on": { "face": "floor.end" },
                "from": ["0 mm", "0 mm"], "to": ["9 mm", "0 mm"], "end": "slot", "depth": "2 mm",
                "fit": "sliding" })
    };
    let front = || {
        json!([
            pins("seam_holes_a", 3),
            slot("tie_slot_a1"),
            slot("tie_slot_a2"),
            slot("tie_slot_ab")
        ])
    };
    let rear = || {
        json!([
            pins("seam_holes_b", 3),
            slot("tie_slot_b1"),
            slot("tie_slot_b2")
        ])
    };
    let count = |places: usize, own: usize| {
        let state = model(vec![
            ("front", places, front()),
            ("rear", places, rear()),
            ("seam_pin", own, json!([])),
            ("tie_key", 0, json!([])),
            // Named alike, and no joint's.
            ("crank_pin", 0, json!([])),
        ]);
        let count = pieces(&state, &state.params().evaluate());
        (count["seam_pin"], count["tie_key"], count["crank_pin"])
    };
    assert_eq!(count(0, 0), (3, 2, 1));
    // Two of the whole thing.
    assert_eq!(count(2, 0), (6, 4, 1));
    // One that stands somewhere leaves the others to be made, and more of
    // them than the joint takes are all meant.
    assert_eq!(count(1, 1), (3, 2, 1));
    assert_eq!(count(1, 5), (5, 2, 1));
}

#[test]
fn prices_are_one_item_with_an_exact_inverse() {
    let prices = |price: f64| {
        let screws = Price {
            price: Some(price),
            pack: 50,
            supplier: Some("Shop".into()),
        };
        Prices {
            currency: Some("CHF".into()),
            items: [("screw.M3.8".to_string(), screws)].into(),
        }
    };
    let mut state = ProjectState::new();
    let before = state.clone();
    let change = ChangeSet::default().set_prices(prices(4.35));
    // The journal reads back what was applied.
    let line = serde_json::to_string(&change).unwrap();
    assert_eq!(serde_json::from_str::<ChangeSet>(&line).unwrap(), change);
    let undo = state.apply(&change).unwrap();
    assert_eq!(state.prices(), &prices(4.35));
    assert_eq!(before.diff(&state), change);
    let redo = state.apply(&undo).unwrap();
    assert_eq!(state, before);
    state.apply(&redo).unwrap();
    // Two changes make one with the later prices.
    let later = ChangeSet::default().set_prices(prices(5.0));
    assert_eq!(change.clone().then(&later).prices, later.prices);
    assert_eq!(change.clone().then(&ChangeSet::default()), change);
    assert!(state.apply(&change).unwrap().is_empty());
    // Prices that cannot be kept are refused, and nothing changes.
    let err = state
        .apply(&ChangeSet::default().set_prices(prices(-1.0)))
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "the prices cannot be kept: \"screw.M3.8\": a price is from 0 to 1000000"
    );
    assert_eq!(state.prices(), &prices(4.35));
}

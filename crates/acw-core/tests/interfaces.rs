//! Interfaces two parts share (F-118): one entry holds the holes and the
//! outline of both sides, and where it lies in each part follows from where
//! the part stands.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use acw_core::interface::{Side, seat_in, taken_by};
use acw_core::rebuild::part_request;
use acw_core::transaction::{Source, Transactions};
use acw_core::{ChangeSet, Element, Error, Intent, Interface, Placement, ProjectState};
use serde_json::{Value, json};

const TARGET: &str = "bambu_lab_p1s_pla";

/// A plate `part` of 60 x 40 x 10 mm, then `feature` on it.
fn plate(part: &str, feature: Value) -> Value {
    json!({
        "schema_version": 1, "part": part, "bodies": ["main"],
        "features": [
            { "type": "sketch", "id": "s", "intent": "why", "on": { "plane": "XY" },
              "entities": [{ "id": "r", "rect": {
                  "centre": ["0 mm", "0 mm"], "length": "60 mm", "width": "40 mm" } }] },
            { "type": "extrude", "id": "body", "intent": "why", "profile": "s",
              "distance": "10 mm", "operation": "new" },
            feature
        ]
    })
}

fn hole(side: &str, face: &str, patch: Value) -> Value {
    let (kind, size) = if side == "base" {
        ("clearance", "M3")
    } else {
        ("heat_insert", "M3x5.7")
    };
    let base = json!({
        "type": "hole", "id": "h", "intent": "why", "on": { "face": face },
        "at": { "interface": "mount", "item": "hole_points", "side": side },
        "kind": kind, "size": size,
    });
    with(base, patch)
}

fn with(mut base: Value, patch: Value) -> Value {
    for (key, value) in patch.as_object().unwrap() {
        if value.is_null() {
            base.as_object_mut().unwrap().remove(key);
        } else {
            base[key] = value.clone();
        }
    }
    base
}

fn interface(patch: Value) -> Interface {
    serde_json::from_value(entry(patch)).unwrap()
}

/// Four M3 screws into heat inserts, on the deck in front of the middle.
fn entry(patch: Value) -> Value {
    let base = json!({
        "on": { "skeleton": "deck" }, "at": ["wheelbase / 2 - 60 mm", "0 mm"],
        "holes": [
            { "id": "a", "at": ["-15 mm", "-10 mm"] }, { "id": "b", "at": ["15 mm", "-10 mm"] },
            { "id": "c", "at": ["15 mm", "10 mm"] }, { "id": "d", "at": ["-15 mm", "10 mm"] }
        ],
        "joint": { "kind": "screws", "size": "M3x5.7", "into": "heat_insert" },
        "outline": { "rect": {
            "length": "40 mm", "width": "30 mm", "corner_radius": "3 mm" } },
    });
    with(base, patch)
}

fn element(value: Value) -> Element {
    serde_json::from_value(value).unwrap()
}

fn placement(value: Value) -> Placement {
    serde_json::from_value(value).unwrap()
}

/// A chassis that stands on the floor and a motor mount that stands on the
/// interface between the two.
fn car() -> ProjectState {
    let pla = acw_rules::builtin_material("pla").unwrap().unwrap();
    let table = acw_rules::fit::default_table("bambu-lab-p1s", "pla").unwrap();
    let why = Intent {
        part: None,
        feature: None,
        text: "why".into(),
        author: acw_core::Author::User,
        at: "2026-12-27T00:00:00Z".into(),
    };
    let change = ChangeSet::default()
        .set_parameter("wheelbase", "430 mm")
        .set_element(
            "floor",
            element(json!({ "kind": "plane", "plane": "XY", "offset": "30 mm" })),
        )
        .set_element(
            "deck",
            element(json!({ "kind": "plane", "plane": "XY", "offset": "40 mm" })),
        )
        .set_interface("mount", interface(json!({})))
        .set_part(
            "chassis",
            plate("chassis", hole("base", "body.end", json!({}))),
        )
        .set_part(
            "motor_mount",
            plate("motor_mount", hole("attached", "body.start", json!({}))),
        )
        .set_placement(
            "chassis",
            placement(json!({ "part": "chassis", "on": { "skeleton": "floor" } })),
        )
        .set_placement(
            "motor_mount",
            placement(json!({ "part": "motor_mount", "on": { "interface": "mount" } })),
        )
        .add_intent("why", why)
        .set_target(
            TARGET,
            json!({ "printer": { "id": "bambu-lab-p1s" }, "material": pla, "fit_table": table }),
        )
        .set_default_target(Some(TARGET));
    changed(&ProjectState::new(), change)
}

fn changed(state: &ProjectState, change: ChangeSet) -> ProjectState {
    let mut after = state.clone();
    after.apply(&change).unwrap();
    after
}

fn request(state: &ProjectState, part: &str) -> Value {
    let values = state.params().evaluate();
    part_request(state, part, &values).unwrap().unwrap()
}

/// The last feature as the rebuild gets it.
fn last(state: &ProjectState, part: &str) -> Value {
    request(state, part)["features"][2].clone()
}

/// The field and the message a rebuild of `part` is refused with.
fn refused(state: &ProjectState, part: &str) -> (String, String) {
    let values = state.params().evaluate();
    match part_request(state, part, &values).unwrap_err() {
        Error::Feature { field, message, .. } => (field, message),
        other => panic!("{other}"),
    }
}

fn vector(value: &Value) -> [f64; 3] {
    std::array::from_fn(|i| value[i].as_f64().unwrap())
}

/// Where the holes of `part` lie in the project, by id, worked out from its
/// request and from its place alone.
fn holes_at(state: &ProjectState, part: &str, place: &str) -> Vec<(String, [f64; 3])> {
    let values = state.params().evaluate();
    let held = state.placement(place).unwrap();
    let anchor = held.anchored(place, state, None).unwrap();
    let pose = held.mount(place, state, &values).unwrap().pose(&anchor);
    let made = last(state, part);
    let [origin, x, z] = ["origin_mm", "x", "normal"].map(|key| vector(&made["seat"][key]));
    let y = [
        z[1] * x[2] - z[2] * x[1],
        z[2] * x[0] - z[0] * x[2],
        z[0] * x[1] - z[1] * x[0],
    ];
    let points = made["points"].as_array().unwrap().iter();
    points
        .map(|p| {
            let at = [0, 1].map(|i| p["at_mm"][i].as_f64().unwrap());
            let in_part = std::array::from_fn(|i| origin[i] + at[0] * x[i] + at[1] * y[i]);
            (p["id"].as_str().unwrap().to_string(), pose.apply(in_part))
        })
        .collect()
}

fn meet(state: &ProjectState) -> Vec<(String, [f64; 3])> {
    let base = holes_at(state, "chassis", "chassis");
    let attached = holes_at(state, "motor_mount", "motor_mount");
    assert_eq!(base.len(), attached.len());
    for ((id, a), (other, b)) in base.iter().zip(&attached) {
        assert_eq!(id, other);
        assert!(
            (0..3).all(|i| (a[i] - b[i]).abs() < 1e-6),
            "{id}: {a:?} {b:?}"
        );
    }
    base
}

#[test]
fn both_sides_have_their_holes_at_the_same_points_of_the_project() {
    let state = car();
    let holes = meet(&state);
    assert_eq!(holes[0], ("a".into(), [140.0, -10.0, 40.0]));
    // Each side has what the joint gives it.
    let (base, attached) = (last(&state, "chassis"), last(&state, "motor_mount"));
    assert_eq!(
        (&base["kind"], &base["through"]),
        (&json!("clearance"), &json!(true))
    );
    assert_eq!(attached["kind"], "heat_insert");
    // The chassis stands at the floor, so the interface lies in it where the
    // deck is; the mount stands on the interface itself.
    assert_eq!(base["seat"]["origin_mm"], json!([155.0, 0.0, 10.0]));
    assert_eq!(attached["seat"]["origin_mm"], json!([0.0, 0.0, 0.0]));
}

#[test]
fn moving_one_hole_moves_it_in_both_parts_in_one_undo_step() {
    let mut project = Transactions::new(car(), 1);
    let before = project.state().clone();
    let mut moved = entry(json!({}));
    moved["holes"][1]["at"] = json!(["18 mm", "-10 mm"]);
    let change =
        ChangeSet::default().set_interface("mount", serde_json::from_value(moved).unwrap());
    let mut journal = Vec::new();
    project
        .edit(
            Source::Hand,
            "Move a hole",
            change,
            1,
            &mut Keep(&mut journal),
        )
        .unwrap();
    let holes = meet(project.state());
    assert_eq!(holes[1], ("b".into(), [173.0, -10.0, 40.0]));
    for part in ["chassis", "motor_mount"] {
        assert_ne!(request(project.state(), part), request(&before, part));
        assert_eq!(
            project.state().part(part),
            before.part(part),
            "no copy in {part}"
        );
    }
    assert_eq!(journal.len(), 1);
    project
        .undo(Source::Hand, 2, &mut Keep(&mut journal))
        .unwrap();
    assert_eq!(project.state(), &before);
}

/// A journal that keeps its entries in memory.
struct Keep<'a>(&'a mut Vec<acw_core::JournalEntry>);

impl acw_core::Journal for Keep<'_> {
    fn append(&mut self, entries: &[acw_core::JournalEntry]) -> Result<(), String> {
        // As the file holds it, so that a change set with an interface reads
        // back (NF-08).
        for entry in entries {
            let line = serde_json::to_string(entry).unwrap();
            self.0.push(serde_json::from_str(&line).unwrap());
        }
        Ok(())
    }
}

#[test]
fn a_longer_wheelbase_leaves_the_interface_lined_up() {
    let before = car();
    let after = changed(
        &before,
        ChangeSet::default().set_parameter("wheelbase", "460 mm"),
    );
    assert_eq!(meet(&after)[0], ("a".into(), [155.0, -10.0, 40.0]));
    // The mount goes along with the interface and stays the part it was; the
    // chassis gets its holes elsewhere (AD-14).
    assert_eq!(
        request(&after, "motor_mount"),
        request(&before, "motor_mount")
    );
    assert_ne!(request(&after, "chassis"), request(&before, "chassis"));
}

#[test]
fn a_turned_interface_on_an_upright_plane_still_meets() {
    let state = changed(
        &car(),
        ChangeSet::default()
            .set_element(
                "deck",
                element(json!({ "kind": "plane", "plane": "XZ", "offset": "20 mm" })),
            )
            .set_interface(
                "mount",
                interface(json!({ "at": ["12 mm", "35 mm"], "turn": "30 deg" })),
            )
            .set_part(
                "chassis",
                plate("chassis", hole("base", "body.side[r.south]", json!({}))),
            )
            .set_placement(
                "motor_mount",
                placement(json!({
                    "part": "motor_mount", "on": { "interface": "mount" },
                    "offset": ["0 mm", "0 mm", "0.2 mm"], "turn": ["0 deg", "0 deg", "90 deg"]
                })),
            ),
    );
    let holes = holes_at(&state, "chassis", "chassis");
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let a = [
        12.0 - 15.0 * cos + 10.0 * sin,
        -20.0,
        35.0 - 15.0 * sin - 10.0 * cos,
    ];
    assert!(
        (0..3).all(|i| (holes[0].1[i] - a[i]).abs() < 1e-6),
        "{holes:?} {a:?}"
    );
    meet(&state);
}

#[test]
fn an_interface_lies_where_its_plane_s_own_axes_say() {
    // Appendix B, 4.2: the first and the second axis of each base plane.
    for (plane, a) in [
        ("XY", [7.0, 9.0, 5.0]),
        ("XZ", [7.0, -5.0, 9.0]),
        ("YZ", [5.0, 7.0, 9.0]),
    ] {
        let state = changed(
            &car(),
            ChangeSet::default()
                .set_element(
                    "deck",
                    element(json!({ "kind": "plane", "plane": plane, "offset": "5 mm" })),
                )
                .set_interface("mount", interface(json!({ "at": ["7 mm", "9 mm"] }))),
        );
        let values = state.params().evaluate();
        let mount = state.interface("mount").unwrap();
        let lies = mount.resolve("mount", &state, &values).unwrap();
        assert_eq!(lies.pose.apply([0.0; 3]), a, "{plane}");
    }
}

#[test]
fn a_side_has_what_the_joint_gives_it() {
    let state = car();
    for (part, wrong, says) in [
        (
            "chassis",
            hole("base", "body.end", json!({ "size": "M4" })),
            "the base side of interface \"mount\" has clearance holes for M3, and this feature \
             makes clearance holes for M4",
        ),
        (
            "motor_mount",
            hole(
                "attached",
                "body.start",
                json!({ "kind": "tapped", "size": "M3" }),
            ),
            "has heat insert holes for M3x5.7, and this feature makes tapped holes for M3",
        ),
    ] {
        let state = changed(
            &state,
            ChangeSet::default().set_part(part, plate(part, wrong)),
        );
        let (field, message) = refused(&state, part);
        assert_eq!(field, "at.side");
        assert!(message.contains(says), "{message}");
        assert!(message.contains("set_interface"), "{message}");
    }
}

#[test]
fn pins_stand_on_the_attached_side_and_go_into_the_base() {
    let pin = |side: &str, face: &str, end: &str| {
        json!({
            "type": "pin", "id": "h", "intent": "why", "on": { "face": face },
            "at": { "interface": "mount", "item": "hole_points", "side": side },
            "end": end, "diameter": "4 mm", "length": "wheelbase / 86", "fit": "sliding",
        })
    };
    let joint = json!({ "kind": "pins", "diameter": "4 mm", "length": "wheelbase / 86",
                        "fit": "sliding" });
    let state = changed(
        &car(),
        ChangeSet::default()
            .set_interface("mount", interface(json!({ "joint": joint })))
            .set_part("chassis", plate("chassis", pin("base", "body.end", "hole")))
            .set_part(
                "motor_mount",
                plate("motor_mount", pin("attached", "body.start", "pin")),
            ),
    );
    meet(&state);
    assert_eq!(last(&state, "motor_mount")["length_mm"], 5.0);
    assert_eq!(last(&state, "motor_mount")["diameter_mm"], 4.0);

    let state = changed(
        &state,
        ChangeSet::default().set_part("chassis", plate("chassis", pin("base", "body.end", "pin"))),
    );
    let (field, message) = refused(&state, "chassis");
    assert_eq!(field, "at.side");
    assert!(
        message.contains("has holes for pins 4 mm wide"),
        "{message}"
    );

    let mut alignment = pin("base", "body.end", "hole");
    alignment["type"] = json!("alignment_pin");
    let state = changed(
        &state,
        ChangeSet::default().set_part("chassis", plate("chassis", alignment)),
    );
    let (field, message) = refused(&state, "chassis");
    assert_eq!(
        (field.as_str(), message.contains("pin features")),
        ("at", true)
    );
}

#[test]
fn a_sketch_draws_the_shared_outline() {
    let sketch = json!({
        "type": "sketch", "id": "pad", "intent": "why", "on": { "face": "body.end" },
        "entities": [{ "id": "o", "outline": { "interface": "mount" } }]
    });
    let state = changed(
        &car(),
        ChangeSet::default().set_part("chassis", plate("chassis", sketch.clone())),
    );
    let drawn = last(&state, "chassis");
    assert_eq!(drawn["seat"]["origin_mm"], json!([155.0, 0.0, 10.0]));
    // Four sides and four corners, named like a rectangle's.
    let names: Vec<&str> = drawn["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), 8);
    assert!(names.contains(&"o.north_east"), "{names:?}");

    // A later feature finds the outline's own sides.
    let mut graph = plate("chassis", sketch.clone());
    let features = graph["features"].as_array_mut().unwrap();
    features.push(json!({
        "type": "extrude", "id": "boss", "intent": "why", "profile": "pad",
        "distance": "2 mm", "operation": "add"
    }));
    let round = |side: &str| {
        json!({
            "type": "fillet", "id": "round", "intent": "why", "radius": "1 mm",
            "edges": [{ "id": "e", "edge": [format!("boss.side[{side}]"), "boss.end"] }]
        })
    };
    for (side, wrong) in [
        ("o.north", None),
        ("o", Some("is a rectangle")),
        ("o.up", Some("up")),
    ] {
        let mut graph = graph.clone();
        graph["features"].as_array_mut().unwrap().push(round(side));
        let state = changed(&state, ChangeSet::default().set_part("chassis", graph));
        match wrong {
            None => assert_eq!(request(&state, "chassis")["features"][4]["type"], "fillet"),
            Some(says) => {
                let (_, message) = refused(&state, "chassis");
                assert!(message.contains(says), "{message}");
            }
        }
    }

    // A round outline is one curve.
    let round_one = changed(
        &state,
        ChangeSet::default().set_interface(
            "mount",
            interface(json!({ "outline": { "circle": { "d": "25 mm" } } })),
        ),
    );
    assert_eq!(
        last(&round_one, "chassis")["entities"],
        json!([{ "id": "o", "circle": { "centre_mm": [0.0, 0.0], "d_mm": 25.0 } }])
    );

    // What else would stand in the sketch lies in another frame.
    let mut both = sketch;
    both["entities"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "5 mm" } }));
    let state = changed(
        &state,
        ChangeSet::default().set_part("chassis", plate("chassis", both)),
    );
    let (field, message) = refused(&state, "chassis");
    assert_eq!(
        (field.as_str(), message.contains("alone")),
        ("entities[0]", true)
    );
}

#[test]
fn a_part_says_why_the_interface_has_no_place_in_it() {
    let car = car();
    let place = |id: &str, value: Value| ChangeSet::default().set_placement(id, placement(value));
    let nowhere = ChangeSet::default().remove_placement("chassis");
    let by_face = place(
        "chassis",
        json!({ "part": "chassis", "anchor": { "face": "body.start" },
                "on": { "skeleton": "floor" } }),
    );
    let twice = place(
        "spare",
        json!({ "part": "chassis", "on": { "skeleton": "deck" } }),
    );
    let two_ways = place(
        "spare",
        json!({ "part": "motor_mount", "on": { "interface": "mount" },
                "turn": ["0 deg", "0 deg", "90 deg"] }),
    );
    let gone = ChangeSet::default().remove_interface("mount");
    let no_plane = ChangeSet::default().remove_element("deck");
    for (part, change, field, says) in [
        ("chassis", nowhere, "at.interface", "stands nowhere yet"),
        (
            "chassis",
            by_face,
            "at.interface",
            "held at \"chassis\" by its own face",
        ),
        ("chassis", twice, "at.interface", "stands in 2 places"),
        ("motor_mount", two_ways, "at.interface", "in two ways"),
        ("chassis", gone, "at.interface", "no interface \"mount\""),
        (
            "chassis",
            no_plane,
            "at.interface",
            "the skeleton has no \"deck\"",
        ),
    ] {
        let (at, message) = refused(&changed(&car, change), part);
        assert_eq!(at, field, "{message}");
        assert!(message.contains(says), "{message}");
    }
    // The same place twice is one place.
    let same = place(
        "spare",
        json!({ "part": "motor_mount", "on": { "interface": "mount" } }),
    );
    let state = changed(&car, same);
    assert_eq!(request(&state, "motor_mount"), request(&car, "motor_mount"));
}

#[test]
fn an_entry_says_what_is_wrong_with_it() {
    let hole = |id: &str| json!({ "id": id, "at": ["0 mm", "0 mm"] });
    for (patch, says) in [
        (
            json!({ "holes": null, "joint": null, "outline": null }),
            "holes, an outline or both",
        ),
        (json!({ "joint": null }), "need a joint"),
        (json!({ "holes": null }), "its joint needs holes"),
        (json!({ "holes": [hole("A")] }), "not \"A\""),
        (
            json!({ "holes": [hole("a"), hole("a")] }),
            "two of its holes",
        ),
    ] {
        let change = ChangeSet::default().set_interface("mount", interface(patch));
        let err = car().apply(&change).unwrap_err();
        assert!(matches!(err, Error::BadInterface { .. }));
        assert!(err.to_string().contains(says), "{err}");
    }
    for (name, patch, field, says) in [
        ("at", json!({ "at": ["x", "0 mm"] }), "at[0]", "x"),
        ("turn", json!({ "turn": "3 mm" }), "turn", "angle"),
        (
            "size",
            json!({ "outline": { "circle": { "d": "0 mm" } } }),
            "outline.circle.d",
            "not above zero",
        ),
        (
            "corners",
            json!({ "outline": { "rect": {
                "length": "40 mm", "width": "30 mm", "corner_radius": "16 mm"
            } } }),
            "outline.rect.corner_radius",
            "largest that fits",
        ),
        (
            "plane",
            json!({ "on": { "skeleton": "axle" } }),
            "on.skeleton",
            "lies on a plane",
        ),
    ] {
        let axle = element(json!({
            "kind": "axis", "axis": "Y", "through": ["0 mm", "0 mm", "0 mm"]
        }));
        let state = changed(
            &car(),
            ChangeSet::default()
                .set_element("axle", axle)
                .set_interface("mount", interface(patch)),
        );
        let values = state.params().evaluate();
        let mount = state.interface("mount").unwrap();
        match mount.resolve("mount", &state, &values).unwrap_err() {
            Error::Interface {
                field: at, message, ..
            } => {
                assert_eq!(at, field, "{name}");
                assert!(message.contains(says), "{message}");
            }
            other => panic!("{other}"),
        }
    }
    // A typo in the file is refused and not dropped.
    assert!(serde_json::from_value::<Interface>(entry(json!({ "hole": [] }))).is_err());
}

#[test]
fn an_interface_knows_who_takes_it() {
    let state = car();
    let taken = taken_by(&state, "mount");
    let sides: Vec<(&str, &str, Option<Side>)> = taken
        .iter()
        .map(|t| (t.part.as_str(), t.feature.as_str(), t.side))
        .collect();
    assert_eq!(
        sides,
        [
            ("chassis", "h", Some(Side::Base)),
            ("motor_mount", "h", Some(Side::Attached)),
        ]
    );
    assert!(taken_by(&state, "other").is_empty());
    let values = state.params().evaluate();
    assert!(seat_in(&state, &values, "other", "chassis").is_err());
}

#[test]
fn every_expression_of_an_entry_can_be_read_and_rewritten() {
    let mut pins = interface(json!({
        "turn": "5 deg",
        "joint": { "kind": "pins", "diameter": "4 mm", "length": "6 mm", "fit": "press" }
    }));
    let read: Vec<String> = pins
        .quantities()
        .iter()
        .map(|(_, s)| (*s).to_string())
        .collect();
    let written: Vec<String> = pins
        .quantities_mut()
        .into_iter()
        .map(|q| q.clone())
        .collect();
    assert_eq!(read, written);
    // Two of `at`, the turn, two of each hole, the pin and the outline.
    assert_eq!(read.len(), 2 + 1 + 8 + 2 + 3);
}

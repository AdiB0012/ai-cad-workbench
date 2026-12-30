//! The sizes a change alters and the faces each acts at (F-109, F-205): what
//! the viewport writes beside the model while a change waits.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use acw_core::fits::moved_sizes;
use acw_core::resized::{Resized, Unit, sizes};
use acw_core::{ChangeSet, Intent, ProjectState};
use acw_rules::fit::default_table;
use serde_json::{Value, json};

/// A part of `features`, made for PLA on the P1S or for `material`.
fn made_for(material: &str, features: Value) -> ProjectState {
    let intent = Intent {
        part: Some("plate".into()),
        feature: None,
        text: "why".into(),
        author: acw_core::Author::User,
        at: "2026-12-24T00:00:00Z".into(),
    };
    let target = json!({
        "printer": { "id": "bambu-lab-p1s" },
        "material": acw_rules::builtin_material(material).unwrap().unwrap(),
        "fit_table": default_table("bambu-lab-p1s", material).unwrap().unwrap(),
    });
    let change = ChangeSet::default()
        .set_parameter("base_t", "4 mm")
        .set_target("print", target)
        .set_default_target(Some("print"))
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

fn state(features: Value) -> ProjectState {
    made_for("pla", features)
}

/// What the change from `before` to `after` does to the plate's sizes.
fn changed(before: &ProjectState, after: &ProjectState) -> Vec<Resized> {
    let (was, now) = (before.params().evaluate(), after.params().evaluate());
    sizes("plate", (before, &was), (after, &now))
}

/// Each change as `feature size was now`, rounded as the app shows it.
fn listed(changed: &[Resized]) -> Vec<String> {
    let line = |s: &Resized| format!("{} {} {:.2} {:.2}", s.feature, s.size, s.was, s.now);
    changed.iter().map(line).collect()
}

fn sketch(id: &str, on: Value, entities: Value) -> Value {
    json!({ "type": "sketch", "id": id, "intent": "i", "on": on, "entities": entities })
}

/// A rectangle around the origin, by its shape.
fn rect(length: &str, width: &str, radius: &str) -> Value {
    json!([{ "id": "r", "rect": { "centre": ["0 mm", "0 mm"], "length": length, "width": width,
                                  "corner_radius": radius } }])
}

fn extrude(id: &str, profile: &str, distance: &str, operation: &str) -> Value {
    json!({ "type": "extrude", "id": id, "intent": "i", "profile": profile,
            "distance": distance, "operation": operation })
}

fn plate(distance: &str) -> Vec<Value> {
    vec![
        sketch(
            "s",
            json!({ "plane": "XY" }),
            rect("60 mm", "40 mm", "5 mm"),
        ),
        extrude("floor", "s", distance, "new"),
    ]
}

fn with(mut base: Vec<Value>, more: &[Value]) -> Value {
    base.extend_from_slice(more);
    Value::Array(base)
}

/// The names a mesh of the plate carries.
const NAMES: [&str; 9] = [
    "floor.start",
    "floor.end",
    "floor.side[r.south]",
    "floor.side[r.east]",
    "floor.side[r.north]",
    "floor.side[r.north_east]",
    "bore[a].wall",
    "row[1]/bore[a].wall",
    "rim.face[top]",
];

/// ACW-118's own scene: a parameter makes the base thicker, and its top is
/// where that shows. The feature's own file did not change.
#[test]
fn a_parameter_changes_the_size_that_uses_it_at_the_face_it_moves() {
    let before = state(with(plate("base_t"), &[]));
    let mut after = before.clone();
    after
        .apply(&ChangeSet::default().set_parameter("base_t", "7 mm"))
        .unwrap();
    let changed = changed(&before, &after);
    assert_eq!(listed(&changed), ["floor distance_mm 4.00 7.00"]);
    assert_eq!(changed[0].unit, Unit::Mm);
    assert_eq!(changed[0].faces(NAMES.into_iter()), ["floor.end"]);
    // Its top is cut away: what is left of the feature shows the change.
    let sides = changed[0].faces(NAMES.into_iter().skip(2));
    assert_eq!(sides.len(), 4, "{sides:?}");
    assert!(changed[0].faces(["bore[a].wall"].into_iter()).is_empty());
    // A name no feature makes is no place, and stops nothing.
    assert!(changed[0].faces(["top", ""].into_iter()).is_empty());
}

#[test]
fn a_shapes_sizes_act_at_the_sides_they_move() {
    let before = state(with(plate("4 mm"), &[]));
    let mut wider = plate("4 mm");
    wider[0]["entities"] = rect("70 mm", "36 mm", "6.5 mm");
    let changed = changed(&before, &state(Value::Array(wider)));
    assert_eq!(
        listed(&changed),
        [
            "s r.length_mm 60.00 70.00",
            "s r.width_mm 40.00 36.00",
            "s r.corner_radius_mm 5.00 6.50",
        ]
    );
    let at: Vec<_> = changed.iter().map(|s| s.faces(NAMES.into_iter())).collect();
    assert_eq!(
        at,
        [
            ["floor.side[r.east]"],
            ["floor.side[r.north]"],
            ["floor.side[r.north_east]"]
        ]
    );
}

#[test]
fn lines_arcs_circles_slots_and_polygons_have_sizes_and_points_have_none() {
    let curves = |x: &str, bulge: &str, d: &str, w: &str, across: &str| {
        let entities = json!([
            { "id": "a", "line": { "from": ["0 mm", "0 mm"], "to": [x, "0 mm"] } },
            { "id": "b", "arc": { "from": [x, "0 mm"], "through": ["0 mm", bulge], "to": ["0 mm", "0 mm"] } },
        ]);
        let holes = json!([
            { "id": "c", "circle": { "centre": ["100 mm", "0 mm"], "d": d } },
            { "id": "g", "slot": { "centre": ["200 mm", "0 mm"], "between_centres": "10 mm", "width": w } },
            { "id": "p", "polygon": { "centre": ["300 mm", "0 mm"], "sides": 6, "across_flats": across } },
        ]);
        let points = json!([{ "id": "m", "point": { "at": [x, "0 mm"] } }]);
        state(json!([
            sketch("s", json!({ "plane": "XY" }), holes),
            extrude("pads", "s", "4 mm", "new"),
            sketch("open", json!({ "plane": "XY" }), entities),
            sketch("marks", json!({ "plane": "XY" }), points),
        ]))
    };
    let before = curves("10 mm", "-10 mm", "8 mm", "4 mm", "9 mm");
    let after = curves("20 mm", "-20 mm", "7 mm", "4.5 mm", "10 mm");
    let changed = changed(&before, &after);
    assert_eq!(
        listed(&changed),
        [
            "s c.d_mm 8.00 7.00",
            "s g.width_mm 4.00 4.50",
            "s p.across_flats_mm 9.00 10.00",
            "open a.length_mm 10.00 20.00",
            "open b.radius_mm 7.07 14.14",
        ]
    );
    let names = ["pads.side[c]", "pads.side[g.north]", "pads.side[p.s1]"];
    for (size, name) in changed.iter().zip(names) {
        assert_eq!(size.faces(names.into_iter()), [name]);
    }
    // No feature makes a face of these.
    assert!(changed[3].faces(names.into_iter()).is_empty());
}

/// ACW-208: a slot between two points gets longer when one of them moves.
#[test]
fn a_slot_between_two_points_is_as_long_as_they_are_apart() {
    let arm = |x: &str| {
        let slot = json!({ "from": ["0 mm", "0 mm"], "to": [x, "40 mm"], "width": "6 mm" });
        state(json!([
            sketch(
                "s",
                json!({ "plane": "XY" }),
                json!([{ "id": "arm", "slot": slot }])
            ),
            extrude("bar", "s", "5 mm", "new"),
        ]))
    };
    let changed = changed(&arm("30 mm"), &arm("96 mm"));
    assert_eq!(listed(&changed), ["s arm.between_centres_mm 50.00 104.00"]);
    let names = ["bar.side[arm.south]", "bar.side[arm.east]"];
    assert_eq!(changed[0].faces(names.into_iter()), ["bar.side[arm.east]"]);
}

#[test]
fn holes_roundings_and_copies_act_at_their_own_faces() {
    let more = |d: &str, spacing: &str, r: &str, depth: &str| {
        let hole = json!({ "type": "hole", "id": "bore", "intent": "i",
            "on": { "face": "floor.end" }, "kind": "plain", "diameter": d, "depth": depth,
            "at": [{ "id": "a", "at": ["-20 mm", "0 mm"] }] });
        let row = json!({ "type": "pattern", "id": "row", "intent": "i", "features": ["bore"],
            "linear": { "direction": { "axis": "X" }, "count": 2, "spacing": spacing } });
        let rim = json!({ "type": "fillet", "id": "rim", "intent": "i", "radius": r,
            "edges": [{ "id": "top", "edge": ["floor.end", "floor.side[r.south]"] }] });
        state(with(plate("4 mm"), &[hole, row, rim]))
    };
    let before = more("3 mm", "10 mm", "1 mm", "2 mm");
    let changed = changed(&before, &more("3.4 mm", "12 mm", "0.5 mm", "3 mm"));
    assert_eq!(
        listed(&changed),
        [
            "bore diameter_mm 3.00 3.40",
            "bore depth_mm 2.00 3.00",
            "row linear.spacing_mm 10.00 12.00",
            "rim radius_mm 1.00 0.50",
        ]
    );
    let at = |i: usize| changed[i].faces(NAMES.into_iter());
    // The hole's own wall, not its copy's.
    assert_eq!(at(0), ["bore[a].wall"]);
    // This mesh has no floor: the hole's own faces stand in for it.
    assert_eq!(at(1), ["bore[a].wall"]);
    assert_eq!(at(2), ["row[1]/bore[a].wall"]);
    assert_eq!(at(3), ["rim.face[top]"]);
}

/// The height of a text shows at the letters' sides and its depth at their
/// ends, cut in or raised. Other words, another place and a turn are no sizes.
#[test]
fn a_texts_height_and_depth_act_at_its_letters() {
    let label = |style: &str, height: &str, depth: &str, words: &str| {
        let text = json!({ "type": "text", "id": "label", "intent": "i",
            "on": { "face": "floor.end" }, "text": words, "style": style,
            "height": height, "depth": depth, "at": ["0 mm", "0 mm"] });
        state(with(plate("4 mm"), &[text]))
    };
    let names = [
        "floor.end",
        "label.wall",
        "label.floor",
        "label.outer",
        "label.top",
    ];
    for (style, across, end) in [
        ("engraved", "label.wall", "label.floor"),
        ("raised", "label.outer", "label.top"),
    ] {
        // A mesh holds the faces of one style only.
        let own = names.iter().copied().filter(|n| [across, end].contains(n));
        let before = label(style, "6 mm", "0.6 mm", "L");
        let changed = changed(&before, &label(style, "8 mm", "1 mm", "R"));
        assert_eq!(
            listed(&changed),
            ["label height_mm 6.00 8.00", "label depth_mm 0.60 1.00"]
        );
        assert_eq!(changed[0].faces(own.clone()), [across]);
        assert_eq!(changed[1].faces(own), [end]);
    }
    let words = label("engraved", "6 mm", "0.6 mm", "R");
    assert!(changed(&label("engraved", "6 mm", "0.6 mm", "L"), &words).is_empty());
}

/// A loft's first profile names its sides, its last one its end, and one in
/// between shows on the sides. A plane that moves takes its cap along.
#[test]
fn a_lofts_profiles_act_at_the_ends_and_sides_they_shape() {
    let loft = |d: [&str; 3], top: &str| {
        let section = |id: &str, offset: &str, d: &str| {
            sketch(
                id,
                json!({ "plane": "XY", "offset": offset }),
                json!([{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": d } }]),
            )
        };
        state(json!([
            section("low", "0 mm", d[0]),
            section("mid", "20 mm", d[1]),
            section("high", top, d[2]),
            { "type": "loft", "id": "neck", "intent": "i", "profiles": ["low", "mid", "high"],
              "operation": "new" },
        ]))
    };
    let before = loft(["10 mm", "12 mm", "14 mm"], "40 mm");
    let changed = changed(&before, &loft(["11 mm", "13 mm", "15 mm"], "45 mm"));
    let names = ["neck.start", "neck.side[c]", "neck.end"];
    let at: Vec<String> = changed
        .iter()
        .map(|s| format!("{}.{} {:?}", s.feature, s.size, s.faces(names.into_iter())))
        .collect();
    assert_eq!(
        at,
        [
            r#"low.c.d_mm ["neck.side[c]"]"#,
            r#"mid.c.d_mm ["neck.side[c]"]"#,
            r#"high.on.offset_mm ["neck.end"]"#,
            r#"high.c.d_mm ["neck.end"]"#,
        ]
    );
}

/// A tilt is a turn and no size, like every other angle. What its plane
/// stands off is a size, though the worker gets only where the plane ends up.
#[test]
fn a_tilted_plane_keeps_its_offset_as_a_size() {
    let post = |offset: &str, angle: &str| {
        let on = json!({ "plane": "XY", "offset": offset,
                         "tilt": { "about": "Y", "angle": angle, "hinge": "30 mm" } });
        let round = json!([{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "8 mm" } }]);
        state(json!([
            sketch("s", on, round),
            extrude("post", "s", "10 mm", "new")
        ]))
    };
    let listed = |offset, angle| listed(&changed(&post("5 mm", "20 deg"), &post(offset, angle)));
    assert_eq!(listed("7 mm", "20 deg"), ["s on.offset_mm 5.00 7.00"]);
    assert!(listed("5 mm", "35 deg").is_empty());
}

/// A sweep's profile names its sides, and a longer path moves its end.
#[test]
fn a_sweeps_path_acts_at_its_end() {
    let tube = |d: &str, long: &str| {
        state(json!([
            sketch("ring", json!({ "plane": "XY" }),
                json!([{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": d } }])),
            sketch("way", json!({ "plane": "XZ" }),
                json!([{ "id": "up", "line": { "from": ["0 mm", "0 mm"], "to": ["0 mm", long] } }])),
            { "type": "sweep", "id": "tube", "intent": "i", "profile": "ring", "path": "way",
              "operation": "new" },
        ]))
    };
    let changed = changed(&tube("8 mm", "30 mm"), &tube("9 mm", "40 mm"));
    assert_eq!(
        listed(&changed),
        ["ring c.d_mm 8.00 9.00", "way up.length_mm 30.00 40.00"]
    );
    let names = ["tube.start", "tube.side[c]", "tube.end"];
    assert_eq!(changed[0].faces(names.into_iter()), ["tube.side[c]"]);
    assert_eq!(changed[1].faces(names.into_iter()), ["tube.end"]);
}

/// What the change adds, takes away, suppresses, makes of another type or
/// moves has no size to compare, nor has a change too small to show.
#[test]
fn only_sizes_both_sides_have_are_listed() {
    let boss = |at: &str| {
        [
            sketch(
                "b",
                json!({ "face": "floor.end" }),
                json!([{ "id": "c", "circle": { "centre": [at, "0 mm"], "d": "8 mm" } }]),
            ),
            extrude("boss", "b", "5 mm", "add"),
        ]
    };
    let plain = state(with(plate("4 mm"), &[]));
    let raised = state(with(plate("4 mm"), &boss("0 mm")));
    assert!(changed(&plain, &raised).is_empty());
    assert!(changed(&raised, &plain).is_empty());
    assert!(changed(&raised, &state(with(plate("4 mm"), &boss("9 mm")))).is_empty());
    let mut hidden = boss("0 mm").to_vec();
    hidden[1]["suppressed"] = json!(true);
    hidden[1]["distance"] = json!("9 mm");
    assert!(changed(&raised, &state(with(plate("4 mm"), &hidden))).is_empty());
    assert!(changed(&plain, &state(with(plate("4.004 mm"), &[]))).is_empty());
    let cut = |distance: &str| {
        let mut cut = boss("0 mm").to_vec();
        cut[1] = extrude("boss", "b", distance, "cut");
        state(with(plate("4 mm"), &cut))
    };
    // A cut through the part has no depth.
    assert!(changed(&cut("2 mm"), &cut("through")).is_empty());
    // A part the core refuses to build says why itself.
    let broken = state(with(plate("0 mm"), &[]));
    assert!(changed(&plain, &broken).is_empty());
    assert!(changed(&ProjectState::new(), &plain).is_empty());
}

/// F-805: another material moves the arm of a hook and an insert's hole, by
/// the numbers the list of what the target changed names (ACW-62).
#[test]
fn a_new_target_changes_the_sizes_its_list_names() {
    let more = [
        json!({ "type": "snap_fit", "id": "clip", "intent": "i", "on": { "face": "floor.end" },
            "at": [{ "id": "a", "at": ["-15 mm", "0 mm"] }], "end": "hook", "toward": "90 deg",
            "length": "15 mm", "width": "6 mm", "undercut": "1.2 mm", "use": "once",
            "fit": "loose" }),
        json!({ "type": "hole", "id": "insert", "intent": "i", "on": { "face": "floor.end" },
            "kind": "heat_insert", "size": "M3", "at": [{ "id": "a", "at": ["15 mm", "0 mm"] }] }),
    ];
    let features = with(plate("10 mm"), &more);
    let (before, after) = (
        made_for("pla", features.clone()),
        made_for("petg", features),
    );
    let changed = changed(&before, &after);
    let named: Vec<(String, String, f64, f64)> = moved_sizes(&before, &after)
        .into_iter()
        .flat_map(|m| {
            let of = m.feature;
            let row = move |s: acw_core::fits::SizeChange| {
                (of.clone(), s.size.to_string(), s.was_mm, s.now_mm)
            };
            m.sizes.into_iter().map(row)
        })
        .filter(|(_, _, was, now)| (now - was).abs() >= 0.005)
        .collect();
    let shown: Vec<_> = changed
        .iter()
        .map(|s| (s.feature.clone(), s.size.clone(), s.was, s.now))
        .collect();
    assert_eq!(shown, named);
    assert_eq!(shown[0].1, "thickness_mm");
    let names = [
        "clip[a].side[front]",
        "clip[a].side[back]",
        "insert[a].wall",
    ];
    assert_eq!(changed[0].faces(names.into_iter()), ["clip[a].side[back]"]);
}

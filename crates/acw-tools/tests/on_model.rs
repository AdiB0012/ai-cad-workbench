//! ACW-151: the sizes the view writes on the model beside what the user
//! picked, where the inputs hold each, and how far its face moves.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use acw_core::{Author, ChangeSet, Intent, ProjectState};
use acw_rules::fit::default_table;
use acw_tools::edit::{field_at, to_input};
use acw_tools::on_model::{ModelSize, sizes_at};
use serde_json::{Value, json};

/// A part of `features` made for PLA on the P1S, with the parameter
/// `plate_t` of 4 mm.
fn part(features: Value) -> ProjectState {
    let intent = Intent {
        part: Some("plate".into()),
        feature: None,
        text: "why".into(),
        author: Author::User,
        at: "2026-12-26T00:00:00Z".into(),
    };
    let target = json!({
        "printer": { "id": "bambu-lab-p1s" },
        "material": acw_rules::builtin_material("pla").unwrap().unwrap(),
        "fit_table": default_table("bambu-lab-p1s", "pla").unwrap().unwrap(),
    });
    let mut features = features;
    for feature in features.as_array_mut().unwrap() {
        feature["intent"] = json!("i");
    }
    let change = ChangeSet::default()
        .set_parameter("plate_t", "4 mm")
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

fn rect(id: &str, at: [&str; 2], length: &str, width: &str) -> Value {
    json!({ "id": id, "rect": { "centre": at, "length": length, "width": width } })
}

/// A plate of 60 x 40 mm, as thick as `plate_t`, with `more` on it.
fn plate(more: &[Value]) -> ProjectState {
    let mut features = vec![
        json!({ "type": "sketch", "id": "outline", "on": { "plane": "XY" },
                "entities": [rect("r", ["0 mm", "0 mm"], "60 mm", "40 mm")] }),
        json!({ "type": "extrude", "id": "base", "profile": "outline", "distance": "plate_t",
                "operation": "new" }),
    ];
    features.extend_from_slice(more);
    part(Value::Array(features))
}

fn bore(id: &str, kind: Value) -> Value {
    let mut hole = json!({ "type": "hole", "id": id, "on": { "face": "base.end" },
        "at": [{ "id": "a", "at": ["-20 mm", "0 mm"] }, { "id": "b", "at": ["20 mm", "0 mm"] }] });
    for (key, value) in kind.as_object().unwrap() {
        hole[key] = value.clone();
    }
    hole
}

/// The sizes at `reference` of a part whose mesh has the faces `names`.
fn at(state: &ProjectState, reference: Value, names: &[&str]) -> Vec<ModelSize> {
    let values = state.params().evaluate();
    sizes_at(state, "plate", &values, &reference, names.iter().copied())
}

/// Each size as `feature name value field moves faces`.
fn told(sizes: &[ModelSize]) -> Vec<String> {
    let line = |s: &ModelSize| {
        let moves = s.moves.map_or("-".to_string(), |m| m.to_string());
        let field = s.field.as_deref().unwrap_or("locked");
        let faces = s.faces.join(" ");
        format!(
            "{} {} {:.3} {field} {moves} [{faces}]",
            s.feature, s.name, s.value
        )
    };
    sizes.iter().map(line).collect()
}

const PLATE: [&str; 6] = [
    "base.start",
    "base.end",
    "base.side[r.south]",
    "base.side[r.east]",
    "base.side[r.north]",
    "base.side[r.west]",
];

/// The ticket's own plate: its thickness at its top, and the length and the
/// width of the sketch it is made from at the sides they move.
#[test]
fn a_plate_shows_its_thickness_its_length_and_its_width() {
    let state = plate(&[]);
    let all = [
        "base distance_mm 4.000 distance_mm 1 [base.end]",
        "outline r.length_mm 60.000 entities[r].rect.length_mm 0.5 [base.side[r.east]]",
        "outline r.width_mm 40.000 entities[r].rect.width_mm 0.5 [base.side[r.north]]",
    ];
    for pick in [
        json!({ "feature": "base" }),
        json!({ "face": "base.end" }),
        json!({ "face": "base.side[r.west]" }),
        json!({ "edge": ["base.end", "base.side[r.south]"] }),
    ] {
        assert_eq!(told(&at(&state, pick.clone(), &PLATE)), all, "{pick}");
    }
    // The sketch picked in the project tree has its own sizes only.
    let sketch = at(&state, json!({ "feature": "outline" }), &PLATE);
    assert_eq!(told(&sketch), all[1..]);
    // Each field is one the inputs have, as `set_feature` takes them.
    let graph = state.part("plate").unwrap();
    for size in at(&state, json!({ "feature": "base" }), &PLATE) {
        let features = graph["features"].as_array().unwrap();
        let feature = features.iter().find(|f| f["id"] == size.feature).unwrap();
        let field = size.field.unwrap();
        assert!(
            field_at(&to_input(feature), &field).is_some(),
            "{field} is no input"
        );
    }
    // Without a mesh a size has no place yet.
    let waits = at(&state, json!({ "feature": "base" }), &[]);
    assert!(waits.iter().all(|size| size.faces.is_empty()), "{waits:?}");
    assert!(waits.iter().all(|size| size.moves.is_none()), "{waits:?}");
}

/// Only what the feature is built with counts: nothing picked, a feature
/// that is left out and a part that does not build have no sizes.
#[test]
fn what_is_not_built_has_no_sizes() {
    let mut hidden = bore("pilot", json!({ "kind": "plain", "diameter": "3 mm" }));
    hidden["suppressed"] = json!(true);
    let state = plate(&[hidden]);
    for pick in [
        json!({ "feature": "pilot" }),
        json!({ "feature": "gone" }),
        json!({ "face": "no name" }),
        json!({ "edge": ["base.end"] }),
        json!({ "edge": ["base.end", "gone.end"] }),
        Value::Null,
    ] {
        assert!(at(&state, pick.clone(), &PLATE).is_empty(), "{pick}");
    }
    let broken = plate(&[bore(
        "pilot",
        json!({ "kind": "plain", "diameter": "0 mm" }),
    )]);
    assert!(at(&broken, json!({ "feature": "base" }), &PLATE).is_empty());
    let values = state.params().evaluate();
    let other = sizes_at(
        &state,
        "lid",
        &values,
        &json!({ "feature": "base" }),
        PLATE.into_iter(),
    );
    assert!(other.is_empty());
}

/// F-101: the sizes of a mirrored part are its original's, so they are
/// changed there and none stands beside its own faces.
#[test]
fn a_part_that_follows_another_one_has_no_sizes_of_its_own() {
    let mut state = plate(&[]);
    let link = json!({ "of": "plate", "plane": "XZ", "intent": "i" });
    let link = serde_json::from_value(link).unwrap();
    let other = acw_core::mirrored::graph("other", None, &link);
    state
        .apply(&ChangeSet::default().set_part("other", other))
        .unwrap();
    let values = state.params().evaluate();
    let of = |part: &str| {
        let base = json!({ "feature": "base" });
        sizes_at(&state, part, &values, &base, PLATE.into_iter()).len()
    };
    assert!(of("plate") > 0);
    assert_eq!(of("other"), 0);
}

const HOLES: [&str; 8] = [
    "base.end",
    "pilot[a].wall",
    "pilot[a].floor",
    "pilot[b].wall",
    "pilot[b].floor",
    "row[1]/pilot[a].wall",
    "row[1]/pilot[b].wall",
    "row[1]/pilot[b].floor",
];

/// A hole has its diameter at the wall that was picked, also at a copy of
/// it, whose pattern adds how far the copies lie apart.
#[test]
fn a_hole_and_its_copies_show_the_diameter_where_it_was_picked() {
    let pilot = bore(
        "pilot",
        json!({ "kind": "plain", "diameter": "3 mm", "depth": "2 mm" }),
    );
    let row = json!({ "type": "pattern", "id": "row", "features": ["pilot"],
        "linear": { "direction": { "axis": "Y" }, "count": 2, "spacing": "9 mm" } });
    let state = plate(&[pilot, row]);
    assert_eq!(
        told(&at(&state, json!({ "face": "pilot[b].wall" }), &HOLES)),
        [
            "pilot diameter_mm 3.000 diameter_mm - [pilot[b].wall pilot[a].wall]",
            // The floor looks out of the material, so a deeper hole moves it back.
            "pilot depth_mm 2.000 depth_mm -1 [pilot[a].floor pilot[b].floor]",
        ]
    );
    let copy = json!({ "face": "row[1]/pilot[b].wall" });
    let copied = told(&at(&state, copy, &HOLES));
    assert_eq!(
        copied[0],
        "pilot diameter_mm 3.000 diameter_mm - [row[1]/pilot[b].wall pilot[a].wall]"
    );
    assert!(copied[2].starts_with("row linear.spacing_mm 9.000 linear.spacing_mm - [row[1]/"));
    // The rim of a hole is an edge of the plate too: the hole is meant.
    let rim = json!({ "edge": ["pilot[a].wall", "base.end"] });
    assert!(told(&at(&state, rim, &HOLES))[0].starts_with("pilot diameter_mm"));
}

/// What the rules engine worked out is locked: no input holds the number.
#[test]
fn a_size_from_the_fit_table_has_no_field() {
    let insert = bore("insert", json!({ "kind": "heat_insert", "size": "M3" }));
    let thick = json!({ "type": "extrude", "id": "base", "profile": "outline",
        "distance": "12 mm", "operation": "new" });
    let mut state = plate(&[insert]);
    let mut graph = state.part("plate").unwrap().clone();
    graph["features"][1] = {
        let mut thick = thick;
        thick["intent"] = json!("i");
        thick
    };
    state
        .apply(&ChangeSet::default().set_part("plate", graph))
        .unwrap();
    let names = ["base.end", "insert[a].wall", "insert[a].floor"];
    let sizes = at(&state, json!({ "face": "insert[a].wall" }), &names);
    let told = told(&sizes);
    assert_eq!(
        told[0],
        "insert diameter_mm 4.404 locked - [insert[a].wall]"
    );
    assert!(
        sizes.iter().all(|s| s.field.is_none() && s.moves.is_none()),
        "{told:?}"
    );
}

/// A pin is as wide as it was typed, and its hole wider by the fit: the
/// first can be changed at its wall, the second not.
#[test]
fn a_pins_hole_is_locked_and_the_pin_is_not() {
    let pin = |end: &str, id: &str| {
        json!({ "type": "pin", "id": id, "on": { "face": "base.end" }, "end": end,
            "diameter": "3 mm", "length": "3 mm", "fit": "sliding",
            "at": [{ "id": "a", "at": ["0 mm", if end == "pin" { "10 mm" } else { "-10 mm" }] }] })
    };
    let state = plate(&[pin("pin", "peg"), pin("hole", "socket")]);
    let names = [
        "base.end",
        "peg[a].outer",
        "peg[a].top",
        "socket[a].wall",
        "socket[a].floor",
    ];
    let peg = told(&at(&state, json!({ "feature": "peg" }), &names));
    assert_eq!(peg[0], "peg diameter_mm 3.000 diameter_mm - [peg[a].outer]");
    assert_eq!(peg[1], "peg length_mm 3.000 length_mm 1 [peg[a].top]");
    let socket = at(&state, json!({ "feature": "socket" }), &names);
    assert!(socket[0].value > 3.0 && socket[0].field.is_none());
    assert_eq!(socket[0].faces, ["socket[a].wall"]);
}

/// A pocket's walls and floor look into it, so they move the other way than
/// a body's faces, and so do the sides of a hole in a profile. A symmetric
/// one grows at both its ends.
#[test]
fn a_face_moves_along_the_way_it_looks() {
    let sketch = |id: &str, entities: Value| json!({ "type": "sketch", "id": id, "on": { "face": "base.end" }, "entities": entities });
    let extrude = |id: &str, profile: &str, operation: &str, direction: &str| {
        json!({ "type": "extrude", "id": id, "profile": profile, "distance": "2 mm",
                "direction": direction, "operation": operation })
    };
    let ring = json!([
        rect("out", ["0 mm", "0 mm"], "20 mm", "10 mm"),
        rect("in", ["0 mm", "0 mm"], "10 mm", "6 mm"),
        { "id": "six", "polygon": { "centre": ["20 mm", "0 mm"], "sides": 6, "across_flats": "8 mm" } },
        { "id": "way", "slot": { "centre": ["-20 mm", "0 mm"], "between_centres": "4 mm", "width": "3 mm" } },
    ]);
    let moved = |operation: &str, direction: &str, face: &str| {
        let state = plate(&[
            sketch("s", ring.clone()),
            extrude("x", "s", operation, direction),
        ]);
        let sizes = at(&state, json!({ "face": face }), &[face]);
        let found = sizes.iter().find(|size| size.moves.is_some());
        found.map(|size| (size.name.clone(), size.moves.unwrap()))
    };
    let half = |name: &str, by: f64| Some((name.to_string(), by));
    assert_eq!(moved("add", "normal", "x.end"), half("distance_mm", 1.0));
    assert_eq!(moved("cut", "reverse", "x.end"), half("distance_mm", -1.0));
    assert_eq!(moved("add", "normal", "x.start"), None);
    assert_eq!(
        moved("add", "symmetric", "x.start"),
        half("distance_mm", 0.5)
    );
    assert_eq!(
        moved("cut", "symmetric", "x.end"),
        half("distance_mm", -0.5)
    );
    for (face, name, by) in [
        ("x.side[out.east]", "out.length_mm", 0.5),
        ("x.side[out.north]", "out.width_mm", 0.5),
        ("x.side[in.east]", "in.length_mm", -0.5),
        ("x.side[six.s1]", "six.across_flats_mm", 0.5),
        ("x.side[way.north]", "way.width_mm", 0.5),
    ] {
        assert_eq!(moved("add", "normal", face), half(name, by), "{face}");
        assert_eq!(moved("cut", "reverse", face), half(name, -by), "{face}");
    }
    // The round end of a slot moves, but it is no flat face to drag.
    assert_eq!(moved("add", "normal", "x.side[way.east]"), None);
}

/// A click on a side of a profile shows that shape's sizes alone, and a
/// profile of many shapes as many as leave the model in sight.
#[test]
fn a_profile_of_many_shapes_shows_the_picked_one() {
    let mut entities = vec![rect("r", ["0 mm", "0 mm"], "60 mm", "40 mm")];
    for i in 0..9 {
        let x = format!("{} mm", -24 + 6 * i);
        entities.push(
            json!({ "id": format!("c{i}"), "circle": { "centre": [x, "0 mm"], "d": "3 mm" } }),
        );
    }
    let state = part(json!([
        { "type": "sketch", "id": "outline", "on": { "plane": "XY", "offset": "1 mm" }, "entities": entities },
        { "type": "extrude", "id": "base", "profile": "outline", "distance": "4 mm", "operation": "new" },
    ]));
    let names = ["base.end", "base.side[c4]", "base.side[r.east]"];
    let one = told(&at(&state, json!({ "face": "base.side[c4]" }), &names));
    assert_eq!(
        one,
        [
            "base distance_mm 4.000 distance_mm 1 [base.end]",
            "outline c4.d_mm 3.000 entities[c4].circle.d_mm - [base.side[c4]]",
        ]
    );
    let all = at(&state, json!({ "feature": "base" }), &names);
    assert_eq!(all.len(), 8);
    // Where the sketch stands is no size of the plate, but of the sketch.
    assert!(all.iter().all(|size| size.name != "on.offset_mm"));
    let sketch = at(&state, json!({ "feature": "outline" }), &names);
    assert_eq!(sketch[0].name, "on.offset_mm");
}

/// A loft has the sizes of its first and its last profile, and its height
/// where the last one stands.
#[test]
fn a_loft_shows_its_ends() {
    let section = |id: &str, offset: &str, d: &str| {
        json!({ "type": "sketch", "id": id, "on": { "plane": "XY", "offset": offset },
                "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": d } }] })
    };
    let state = part(json!([
        section("low", "0 mm", "20 mm"),
        section("mid", "20 mm", "30 mm"),
        section("high", "40 mm", "16 mm"),
        { "type": "loft", "id": "neck", "profiles": ["low", "mid", "high"], "operation": "new" },
    ]));
    let names = ["neck.start", "neck.end", "neck.side[c]"];
    let low = "low c.d_mm 20.000 entities[c].circle.d_mm - [neck.side[c]]";
    let high = [
        "high on.offset_mm 40.000 on.offset_mm - [neck.end]",
        "high c.d_mm 16.000 entities[c].circle.d_mm - [neck.end]",
    ];
    let shown = |pick: Value| told(&at(&state, pick, &names));
    assert_eq!(shown(json!({ "feature": "neck" })), [low, high[0], high[1]]);
    assert_eq!(shown(json!({ "face": "neck.side[c]" })), [low]);
    assert_eq!(shown(json!({ "face": "neck.end" })), high);
}

/// A bought screw has a length of its own; the rest is in the tables.
#[test]
fn a_screw_shows_the_length_that_can_be_chosen() {
    let screw = json!({ "type": "standard_part", "id": "bolt", "kind": "screw", "size": "M3",
        "length": "12 mm", "on": { "face": "base.end" },
        "at": [{ "id": "a", "at": ["0 mm", "0 mm"] }] });
    let state = plate(&[screw]);
    let names = ["bolt[a].shank", "bolt[a].bottom"];
    assert_eq!(
        told(&at(&state, json!({ "feature": "bolt" }), &names)),
        ["bolt nominal.length_mm 12.000 length_mm - [bolt[a].bottom]"]
    );
}

/// A shell's wall can be dragged at its inner faces while it grows inward.
#[test]
fn a_shells_wall_grows_into_the_hollow() {
    let shell = |direction: &str| {
        plate(&[
            json!({ "type": "shell", "id": "tub", "open": [{ "face": "base.end" }],
                    "thickness": "1.2 mm", "direction": direction }),
        ])
    };
    let names = ["tub.inner[base.start]", "tub.inner[base.side[r.east]]"];
    let wall = |direction: &str| {
        let sizes = at(&shell(direction), json!({ "face": names[1] }), &names);
        assert_eq!(sizes.len(), 1, "{sizes:?}");
        (sizes[0].faces[0].clone(), sizes[0].moves)
    };
    assert_eq!(wall("inward"), (names[1].to_string(), Some(1.0)));
    assert_eq!(wall("outward"), (names[1].to_string(), None));
}

/// A part of `features` with the parameters `a` of 20 mm and `half`, which
/// is half of it.
fn by_parameter(features: Value) -> ProjectState {
    let mut state = part(features);
    let change = ChangeSet::default()
        .set_parameter("a", "20 mm")
        .set_parameter("half", "a / 2");
    state.apply(&change).unwrap();
    state
}

/// What the size `name` at `face` moves, for a drag that changes `a`.
fn moved(state: &ProjectState, face: &str, name: &str) -> Option<f64> {
    let sizes = at(state, json!({ "face": face }), &[face]);
    let size = sizes.iter().find(|size| size.name == name);
    size.unwrap_or_else(|| panic!("no {name} in {sizes:?}"))
        .moves
}

fn drawn(id: &str, on: Value, entities: Value) -> Value {
    json!({ "type": "sketch", "id": id, "on": on, "entities": entities })
}

fn swept(id: &str, profile: &str, distance: &str, operation: &str) -> Value {
    json!({ "type": "extrude", "id": id, "profile": profile, "distance": distance,
            "operation": operation })
}

/// A parameter can move the middle of a shape too, so its sides go as far as
/// the shape is drawn, not half as far as it grows.
#[test]
fn a_parameter_that_places_a_shape_too_moves_its_side_as_far_as_it_goes() {
    let side = |centre: &str, side: &str, name: &str| {
        let shape = json!([rect("r", [centre, "0 mm"], "a", "a")]);
        let state = by_parameter(json!([
            drawn("s", json!({ "plane": "XY" }), shape),
            swept("x", "s", "a", "new"),
        ]));
        moved(&state, &format!("x.side[r.{side}]"), &format!("r.{name}"))
    };
    let east = |centre: &str| side(centre, "east", "length_mm");
    assert_eq!(east("0 mm"), Some(0.5));
    assert_eq!(east("-7 mm"), Some(0.5));
    // Drawn from its west side, and from its east side.
    assert_eq!(east("a / 2"), Some(1.0));
    assert_eq!(east("half"), Some(1.0));
    assert_eq!(east("-a / 2"), None);
    assert_eq!(east("-a"), Some(-0.5));
    // The middle goes along the other side only.
    assert_eq!(side("a / 2", "north", "width_mm"), Some(0.5));
}

/// A face goes with what its feature stands on, when that takes the same
/// parameter.
#[test]
fn a_parameter_carries_a_face_with_what_it_stands_on() {
    let square =
        |on: Value, id: &str| drawn(id, on, json!([rect("r", ["0 mm", "0 mm"], "9 mm", "9 mm")]));
    let on = |face: &str| json!({ "face": face });
    let block = |offset: &str, thick: &str, more: &[Value]| {
        let mut features = vec![
            square(json!({ "plane": "XY", "offset": offset }), "s"),
            swept("x", "s", thick, "new"),
        ];
        features.extend_from_slice(more);
        by_parameter(Value::Array(features))
    };
    let top = |state: &ProjectState, face: &str| moved(state, face, "distance_mm");
    assert_eq!(top(&block("2 mm", "a", &[]), "x.end"), Some(1.0));
    assert_eq!(top(&block("a", "a", &[]), "x.end"), Some(2.0));
    assert_eq!(top(&block("-a", "a", &[]), "x.end"), None);

    let boss = [square(on("x.end"), "t"), swept("y", "t", "a", "add")];
    assert_eq!(top(&block("0 mm", "4 mm", &boss), "y.end"), Some(1.0));
    assert_eq!(top(&block("0 mm", "a", &boss), "y.end"), Some(2.0));
    // Its underside faces down, so it goes the other way.
    let below = [square(on("x.start"), "t"), swept("y", "t", "a", "add")];
    assert_eq!(top(&block("a", "4 mm", &below), "y.end"), None);
    // A pocket's floor stays where it is when the part grows as fast.
    let mut pocket = swept("y", "t", "a", "cut");
    pocket["direction"] = json!("reverse");
    let pocket = [square(on("x.end"), "t"), pocket];
    assert_eq!(top(&block("0 mm", "a + 5 mm", &pocket), "y.end"), None);
    assert_eq!(top(&block("0 mm", "40 mm", &pocket), "y.end"), Some(-1.0));

    let drilled = |thick: &str| {
        let hole = json!({ "type": "hole", "id": "h", "on": { "face": "x.end" }, "kind": "plain",
            "diameter": "3 mm", "depth": "a", "at": [{ "id": "a", "at": ["0 mm", "0 mm"] }] });
        moved(&block("0 mm", thick, &[hole]), "h[a].floor", "depth_mm")
    };
    assert_eq!(drilled("40 mm"), Some(-1.0));
    assert_eq!(drilled("3 * a"), Some(2.0));
}

/// A tilted plane that moves also slides along itself, so no single number
/// says how far the faces on it go: the window offers no handle there.
#[test]
fn a_parameter_that_moves_a_tilted_plane_has_no_handle() {
    let post = |offset: &str, angle: &str| {
        let on = json!({ "plane": "XY", "offset": offset,
                         "tilt": { "about": "Y", "angle": angle } });
        let square = json!([rect("r", ["0 mm", "0 mm"], "9 mm", "9 mm")]);
        let post = swept("x", "s", "a", "new");
        moved(
            &by_parameter(json!([drawn("s", on, square), post])),
            "x.end",
            "distance_mm",
        )
    };
    // The post grows along its own way, however the plane under it leans.
    assert_eq!(post("2 mm", "20 deg"), Some(1.0));
    assert_eq!(post("a", "20 deg"), None);
    assert_eq!(post("2 mm", "a / 1 mm * 2 deg"), None);
}

/// The inside of a wall goes with its outside, and a wall that grows outward
/// takes the faces before it along: only the kernel knows how far.
#[test]
fn a_parameter_of_a_wall_moves_its_inside() {
    let tub = |thick: &str, direction: &str| {
        by_parameter(json!([
            drawn("s", json!({ "plane": "XY" }), json!([rect("r", ["0 mm", "0 mm"], "90 mm", "90 mm")])),
            swept("x", "s", thick, "new"),
            { "type": "shell", "id": "w", "open": [{ "face": "x.end" }], "thickness": "a",
              "direction": direction },
        ]))
    };
    let floor = |state: &ProjectState| moved(state, "w.inner[x.start]", "thickness_mm");
    assert_eq!(floor(&tub("80 mm", "inward")), Some(1.0));
    assert_eq!(floor(&tub("4 * a", "inward")), Some(1.0));
    assert_eq!(moved(&tub("a", "outward"), "x.start", "distance_mm"), None);
    assert_eq!(moved(&tub("a", "outward"), "x.end", "distance_mm"), None);
}

/// A copy goes as its original does, unless the copies move as well.
#[test]
fn a_parameter_moves_a_copy_only_when_the_copies_stay_apart() {
    let row = |spacing: &str| {
        let state = by_parameter(json!([
            drawn("s", json!({ "plane": "XY" }), json!([rect("r", ["0 mm", "0 mm"], "90 mm", "90 mm")])),
            swept("x", "s", "8 mm", "new"),
            drawn("t", json!({ "face": "x.end" }), json!([rect("r", ["0 mm", "0 mm"], "9 mm", "9 mm")])),
            swept("y", "t", "a", "add"),
            { "type": "pattern", "id": "row", "features": ["y"],
              "linear": { "direction": { "axis": "X" }, "count": 2, "spacing": spacing } },
        ]));
        let copy = json!({ "face": "row[1]/y.end" });
        let sizes = at(&state, copy, &["y.end", "row[1]/y.end"]);
        assert_eq!(sizes[0].faces, ["row[1]/y.end"]);
        sizes[0].moves
    };
    assert_eq!(row("30 mm"), Some(1.0));
    assert_eq!(row("a"), None);
}

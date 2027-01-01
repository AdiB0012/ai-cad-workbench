//! The built-in components and the rules a spec keeps (F-400, F-402).

// Helpers outside #[test] functions unwrap too; a panic is a failed test.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use acw_rules::component::{
    Basis, Category, Component, Feature, Size, Unmeasured, builtin, builtin_component,
};
use serde_json::json;

/// A box with ears, four plain holes, an offset shaft and every optional
/// group: the shape of a servo.
const SERVO: &str = r#"
schema_version = 1
id = "user-servo"
model = "Servo"
category = "servo"

[envelope]
shape = "box"
length_mm = 40.0
width_mm = 20.0
height_mm = 37.0
sinks_mm = 27.0
measured = true

[flange]
length_mm = 54.0
width_mm = 20.0
thickness_mm = 2.5
measured = true

[shaft]
diameter_mm = 6.0
length_mm = 4.0
side = "away"
offset_mm = 10.0
measured = true

[mount]
measured = true

[[mount.holes]]
thread = "M4"
spacing_x_mm = 49.5
spacing_y_mm = 10.0
diameter_mm = 4.5

[[keep_out.zones]]
zone = "cables"
side = "west"
reach_mm = 15.0

[mass]
g = 45.0

[electrical]
min_voltage_v = 4.8
max_voltage_v = 6.0

[price]
amount = 12.5
currency = "EUR"
"#;

fn servo() -> Component {
    Component::parse_edited("servo", SERVO).unwrap()
}

/// `SERVO` with `from` replaced by `to`, and why it is refused.
fn refused(from: &str, to: &str) -> String {
    assert!(SERVO.contains(from), "{from}");
    Component::parse_edited("servo", &SERVO.replacen(from, to, 1))
        .unwrap_err()
        .to_string()
}

#[test]
fn every_built_in_component_reads_and_cites_its_sources() {
    let all = builtin().unwrap();
    let ids: BTreeSet<&str> = all.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids.len(), all.len(), "each id once");
    for component in &all {
        assert_eq!(component.validate(), Ok(()), "{}", component.id);
        assert!(!component.sources.is_empty(), "{}", component.id);
        assert!(!component.id.starts_with("user-"), "{}", component.id);
        assert!(component.license.is_some(), "{} (F-709)", component.id);
        // Nobody measured them for the app, so each one says so.
        assert!(!component.unmeasured().is_empty(), "{}", component.id);
        assert_eq!(
            Component::parse("again", &component.to_toml().unwrap()).as_ref(),
            Ok(component)
        );
    }
    // Something to drive, steer and power a car with, and what its
    // suspension is bought for.
    let categories: BTreeSet<Category> = all.iter().map(|c| c.category).collect();
    for wanted in [
        Category::MotorBrushless,
        Category::MotorBrushed,
        Category::Servo,
        Category::Battery,
        Category::Esc,
        Category::Receiver,
        Category::Wheel,
        Category::Shock,
        Category::BallJoint,
        Category::Differential,
        Category::DriveShaft,
    ] {
        assert!(categories.contains(&wanted), "{wanted:?}");
    }
    assert_eq!(builtin_component("nothing").unwrap(), None);
}

/// The sizes as the makers publish them, so a slip in a data file shows.
#[test]
fn the_built_in_sizes_are_the_published_ones() {
    let motor = builtin_component("hobbywing-quicrun-3652sl-g2")
        .unwrap()
        .unwrap();
    assert_eq!(motor.title(), "Hobbywing QuicRun 3652SL G2 4000KV");
    assert_eq!(motor.envelope.across_mm(), [36.0, 36.0]);
    assert_eq!(motor.envelope.tall_mm(), 52.0);
    let holes = motor.mounting_holes();
    assert_eq!(holes.len(), 6);
    assert_eq!((holes[0].x_mm, holes[0].y_mm), (12.7, 0.0));
    assert_eq!((holes[3].x_mm, holes[3].y_mm), (-12.7, 0.0));
    assert_eq!(holes[0].thread, "M3");
    assert_eq!(holes[0].depth_mm, Some(5.5));
    assert_eq!(motor.unknown, BTreeSet::from([Feature::Boss]));

    let brushed = builtin_component("mabuchi-rs-540sh").unwrap().unwrap();
    let holes = brushed.mounting_holes();
    let places: Vec<(f64, f64)> = holes.iter().map(|h| (h.x_mm, h.y_mm)).collect();
    assert_eq!(places, [(12.5, 0.0), (-12.5, 0.0)]);
    assert_eq!(brushed.envelope.across_mm(), [35.8, 35.8]);

    let battery = builtin_component("gens-ace-redline-2s-5000")
        .unwrap()
        .unwrap();
    assert_eq!(battery.envelope.across_mm(), [139.0, 47.0]);
    assert_eq!(battery.envelope.tall_mm(), 18.5);
    assert!(battery.mounting_holes().is_empty());
}

#[test]
fn a_component_says_which_sizes_nobody_measured() {
    let measured = servo();
    assert_eq!(measured.unmeasured(), []);
    let mut open = measured.clone();
    open.flange.as_mut().unwrap().measured = false;
    open.shaft = None;
    open.unknown = BTreeSet::from([Feature::Shaft]);
    assert_eq!(open.validate_edited(), Ok(()));
    assert_eq!(
        open.unmeasured(),
        [
            Unmeasured {
                size: Size::Flange,
                basis: Basis::Typed
            },
            Unmeasured {
                size: Size::Shaft,
                basis: Basis::Unknown
            },
        ]
    );
    let motor = builtin_component("hobbywing-quicrun-3652sl-g2")
        .unwrap()
        .unwrap();
    assert!(motor.unmeasured().contains(&Unmeasured {
        size: Size::Mount,
        basis: Basis::Published
    }));
}

#[test]
fn a_servo_hangs_below_the_face_its_ears_rest_on() {
    let servo = servo();
    assert_eq!(servo.envelope.span_mm(), [-27.0, 10.0]);
    let holes = servo.mounting_holes();
    let places: Vec<(&str, f64, f64)> = holes
        .iter()
        .map(|h| (h.id.as_str(), h.x_mm, h.y_mm))
        .collect();
    assert_eq!(
        places,
        [
            ("m1", -24.75, -5.0),
            ("m2", 24.75, -5.0),
            ("m3", 24.75, 5.0),
            ("m4", -24.75, 5.0),
        ]
    );
    assert_eq!(holes[0].diameter_mm, Some(4.5));
    assert_eq!(holes[0].depth_mm, None);
}

/// Two pairs of holes, 16 and 19 mm apart, as on many outrunners.
#[test]
fn a_motor_can_have_two_pairs_of_holes() {
    let text = SERVO.replacen(
        "spacing_x_mm = 49.5\nspacing_y_mm = 10.0\ndiameter_mm = 4.5",
        "pitch_circle_mm = 16.0\ncount = 2\ndepth_mm = 4.0\n\n[[mount.holes]]\nthread = \
         \"M3\"\npitch_circle_mm = 19.0\ncount = 2\nfirst_deg = 90.0\ndepth_mm = 4.0",
        1,
    );
    let component = Component::parse_edited("motor", &text).unwrap();
    let places: Vec<(f64, f64)> = component
        .mounting_holes()
        .iter()
        .map(|h| (h.x_mm, h.y_mm))
        .collect();
    assert_eq!(places, [(8.0, 0.0), (-8.0, 0.0), (0.0, 9.5), (0.0, -9.5)]);
    let ids: Vec<String> = component
        .mounting_holes()
        .into_iter()
        .map(|h| h.id)
        .collect();
    assert_eq!(ids, ["m1", "m2", "m3", "m4"]);
}

#[test]
fn a_spec_that_makes_no_sense_is_refused_with_the_reason() {
    for (from, to, why) in [
        (
            "schema_version = 1",
            "schema_version = 2",
            "reads version 1",
        ),
        ("id = \"user-servo\"", "id = \"User\"", "lowercase words"),
        (
            "model = \"Servo\"",
            "model = \" \"",
            "model must not be empty",
        ),
        ("model = \"Servo\"", "model = \"a\\nb\"", "must be one line"),
        ("height_mm = 37.0\n", "", "a box has a length_mm"),
        (
            "shape = \"box\"",
            "shape = \"cylinder\"",
            "a cylinder has a diameter_mm",
        ),
        (
            "length_mm = 40.0",
            "length_mm = 4000.0",
            "more than 1000 mm",
        ),
        ("length_mm = 40.0", "length_mm = nan", "above zero"),
        (
            "sinks_mm = 27.0",
            "sinks_mm = 37.0",
            "less than the body's height",
        ),
        (
            "length_mm = 54.0",
            "length_mm = 40.0",
            "no wider than the body",
        ),
        (
            "thickness_mm = 2.5",
            "thickness_mm = 12.0",
            "above the mounting face",
        ),
        ("offset_mm = 10.0", "offset_mm = 18.0", "outside the body"),
        // A point left out: 6.0 and 49.5 typed ten times as large.
        (
            "diameter_mm = 6.0\nlength_mm = 4.0\nside = \"away\"\noffset_mm = 10.0",
            "diameter_mm = 60.0\nlength_mm = 4.0\nside = \"away\"",
            "more than the body is wide, 20",
        ),
        (
            "[shaft]",
            "[boss]\ndiameter_mm = 22.0\nheight_mm = 3.0\n\n[shaft]",
            "more than the body is wide, 20",
        ),
        (
            "spacing_x_mm = 49.5",
            "spacing_x_mm = 495.0",
            "outside the body and the ears",
        ),
        (
            "offset_mm = 10.0",
            "flat_mm = 6.5",
            "between half the shaft's diameter",
        ),
        (
            "offset_mm = 10.0",
            "flat_length_mm = 3.0",
            "needs a shaft.flat_mm",
        ),
        (
            "offset_mm = 10.0",
            "flat_mm = 5.5\nflat_length_mm = 9.0",
            "longer than the shaft",
        ),
        ("thread = \"M4\"", "thread = \"M47\"", "M47"),
        (
            "diameter_mm = 4.5",
            "diameter_mm = 4.5\ndepth_mm = 3.0",
            "threaded hole",
        ),
        ("spacing_y_mm = 10.0", "count = 4", "holes on a circle"),
        (
            "spacing_y_mm = 10.0",
            "first_deg = 4.0",
            "turns holes on a circle",
        ),
        ("spacing_y_mm = 10.0", "spacing_y_mm = 0.2", "overlap"),
        ("reach_mm = 15.0", "reach_mm = 0.0", "above zero"),
        (
            "min_voltage_v = 4.8",
            "min_voltage_v = 8.0",
            "is larger than",
        ),
        (
            "currency = \"EUR\"",
            "currency = \"euro\"",
            "three capital letters",
        ),
        (
            "category = \"servo\"",
            "category = \"servo\"\nunknown = [\"mount\"]",
            "listed as unknown",
        ),
        (
            "category = \"servo\"",
            "category = \"servo\"\nscale = 2.0",
            "unknown field",
        ),
        (
            "g = 45.0",
            "g = 45.0\ncite = [\"nowhere\"]",
            "sources does not list",
        ),
    ] {
        let err = refused(from, to);
        assert!(err.contains(why), "{to}: {err}");
    }
}

/// The holes of a servo whose ears nobody has measured lie beside its body.
#[test]
fn holes_may_lie_in_ears_of_an_unknown_size() {
    let start = SERVO.find("[flange]").unwrap();
    let end = SERVO.find("[shaft]").unwrap();
    let bare = format!("{}{}", &SERVO[..start], &SERVO[end..]);
    let err = Component::parse_edited("servo", &bare).unwrap_err();
    assert!(err.to_string().contains("outside the body"), "{err}");
    let open = bare.replacen(
        "category = \"servo\"",
        "category = \"servo\"\nunknown = [\"flange\"]",
        1,
    );
    assert_eq!(
        Component::parse_edited("servo", &open)
            .unwrap()
            .mounting_holes()
            .len(),
        4
    );
}

/// A round body has no corners to hold a hole.
#[test]
fn a_round_body_holds_the_holes_on_its_face() {
    let motor = |circle: &str| {
        let text = builtin_component("hobbywing-quicrun-3652sl-g2")
            .unwrap()
            .unwrap()
            .to_toml()
            .unwrap();
        assert!(text.contains("pitch_circle_mm = 25.4"));
        Component::parse("motor", &text.replacen("pitch_circle_mm = 25.4", circle, 1))
    };
    assert!(motor("pitch_circle_mm = 36.0").is_ok(), "on the rim");
    for outside in ["pitch_circle_mm = 36.1", "pitch_circle_mm = 254.0"] {
        let err = motor(outside).unwrap_err().to_string();
        assert!(err.contains("outside the body"), "{err}");
    }
}

/// A shipped spec says where each value comes from; the user's may not.
#[test]
fn a_built_in_spec_needs_a_source_for_every_group() {
    let err = Component::parse("servo", SERVO).unwrap_err().to_string();
    assert!(err.contains("keep_out cites no source"), "{err}");
}

/// F-407: nothing in a spec depends on a project, so no scale and no
/// parameter can change it.
#[test]
fn a_size_is_a_number_and_never_an_expression() {
    let err = refused("length_mm = 40.0", "length_mm = \"40 * scale\"");
    assert!(err.contains("invalid type"), "{err}");
}

/// The shape that is built (F-407), in the spec's own frame: Z leaves the
/// mounting face into the component.
#[test]
fn a_solid_has_every_size_of_the_spec_and_nothing_else() {
    let solid = serde_json::to_value(servo().solid().unwrap()).unwrap();
    let hole = |id: &str, x: f64, y: f64| {
        json!({ "id": id, "at_mm": [x, y], "d_mm": 4.5, "from_mm": 0.0, "to_mm": 2.5,
                "floor": false })
    };
    assert_eq!(
        solid,
        json!({
            // It hangs 27 mm through the mount.
            "body": { "size_mm": [40.0, 20.0], "from_mm": -27.0, "to_mm": 10.0 },
            "flange": { "size_mm": [54.0, 20.0], "to_mm": 2.5 },
            "shaft": { "d_mm": 6.0, "x_mm": 10.0, "from_mm": 10.0, "to_mm": 14.0 },
            "holes": [
                hole("m1", -24.75, -5.0), hole("m2", 24.75, -5.0),
                hole("m3", 24.75, 5.0), hole("m4", -24.75, 5.0),
            ],
        })
    );
    // A mass or a price builds nothing, so changing it changes no part.
    let heavier = SERVO.replace("g = 45.0", "g = 60.0");
    assert_eq!(
        Component::parse_edited("servo", &heavier)
            .unwrap()
            .solid()
            .unwrap(),
        servo().solid().unwrap()
    );
}

#[test]
fn a_motors_shaft_reaches_into_the_mount_and_its_holes_end_inside() {
    let motor = builtin_component("hobbywing-quicrun-3652sl-g2")
        .unwrap()
        .unwrap();
    let solid = serde_json::to_value(motor.solid().unwrap()).unwrap();
    assert_eq!(
        solid["body"],
        json!({ "d_mm": 36.0, "from_mm": 0.0, "to_mm": 52.0 })
    );
    assert_eq!(
        solid["shaft"],
        json!({ "d_mm": 3.175, "x_mm": 0.0, "from_mm": 0.0, "to_mm": -15.0,
                "flat": { "across_mm": 2.8, "from_mm": -3.0 } })
    );
    // Six holes on a circle of 25.4 mm. The boss is not known, so none is
    // made up.
    let holes = solid["holes"].as_array().unwrap();
    assert_eq!(holes.len(), 6);
    assert_eq!(
        holes[1],
        json!({ "id": "m2", "at_mm": [6.35, 10.998523], "d_mm": 3.0, "from_mm": 0.0,
                "to_mm": 5.5, "floor": true })
    );
    assert!(solid.get("boss").is_none());
}

#[test]
fn every_built_in_component_can_be_built() {
    for component in builtin().unwrap() {
        assert!(component.solid().is_ok(), "{}", component.id);
        let takes = component.takes();
        assert!(!takes.is_empty(), "{}", component.id);
        for (what, block) in takes {
            for way in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
                let [low, high] = block.reach(way);
                assert!(low < high, "{} {}", component.id, what.word());
            }
        }
    }
}

/// A project pins the whole spec as JSON (F-402).
#[test]
fn a_pinned_spec_reads_back_as_it_was_and_is_checked() {
    for component in builtin().unwrap().into_iter().chain([servo()]) {
        let pinned = serde_json::to_value(&component).unwrap();
        assert_eq!(
            Component::pinned(&component.id, &pinned).unwrap(),
            component
        );
    }
    let mut thin = serde_json::to_value(servo()).unwrap();
    thin["envelope"]["width_mm"] = json!(-20.0);
    assert!(Component::pinned("user-servo", &thin).is_err());
    // Its key in the lock is its own id.
    let own = serde_json::to_value(servo()).unwrap();
    assert!(Component::pinned("user-other", &own).is_err());
}

// ---- Components with two ends, wheels and differentials --------------------

/// A shock with its spring round it, as [`SERVO`] is a servo.
const SHOCK: &str = r#"
schema_version = 1
id = "user-shock"
model = "Shock"
category = "shock"

[envelope]
shape = "cylinder"
diameter_mm = 16.0
length_mm = 110.0
measured = true

[span]
longest_mm = 100.0
shortest_mm = 70.0
measured = true

[eyes]
hole_mm = 3.0
width_mm = 6.0
thread = "M3"
tilt_deg = 30.0
measured = true

[rod]
diameter_mm = 4.0
housing_mm = 12.0
measured = true
"#;

const BALL_JOINT: &str = r#"
schema_version = 1
id = "user-ball-joint"
model = "Ball joint"
category = "ball_joint"

[envelope]
shape = "box"
length_mm = 18.0
width_mm = 9.0
height_mm = 5.0

[span]
longest_mm = 13.5

[eyes]
hole_mm = 3.0
width_mm = 5.0
thread = "M3"

[rod]
diameter_mm = 4.8
thread = "M3"
depth_mm = 9.0
"#;

const DRIVE_SHAFT: &str = r#"
schema_version = 1
id = "user-drive-shaft"
model = "Drive shaft"
category = "drive_shaft"

[envelope]
shape = "cylinder"
diameter_mm = 8.0
length_mm = 98.0

[span]
longest_mm = 90.0
shortest_mm = 74.0

[rod]
diameter_mm = 5.0
"#;

const WHEEL: &str = r#"
schema_version = 1
id = "user-wheel"
model = "Wheel"
category = "wheel"

[envelope]
shape = "cylinder"
diameter_mm = 100.0
length_mm = 42.0
sinks_mm = 25.0

[rim]
diameter_mm = 70.0

[hex]
across_mm = 17.0
depth_mm = 6.0

[bore]
diameter_mm = 8.0
"#;

const DIFFERENTIAL: &str = r#"
schema_version = 1
id = "user-differential"
model = "Differential"
category = "differential"

[envelope]
shape = "cylinder"
diameter_mm = 38.0
length_mm = 28.0

[shaft]
diameter_mm = 10.0
length_mm = 9.0
side = "both"

[bearings]
size = "6800"
"#;

fn spec(text: &str) -> Component {
    Component::parse_edited("spec", text).unwrap()
}

fn solid(component: &Component) -> serde_json::Value {
    serde_json::to_value(component.solid().unwrap()).unwrap()
}

/// The bars of each solid of `component`, as `name: d from..to`.
fn bars(component: &Component) -> Vec<String> {
    let solid = solid(component);
    let pieces = solid["pieces"].as_array().unwrap().iter();
    pieces
        .flat_map(|piece| {
            piece["bars"].as_array().unwrap().iter().map(|bar| {
                format!(
                    "{}: {} {} {}..{}",
                    piece["name"].as_str().unwrap(),
                    bar["along"].as_str().unwrap(),
                    bar["d_mm"],
                    bar["from_mm"],
                    bar["to_mm"]
                )
            })
        })
        .collect()
}

/// F-402: a shock is held by its two eyes, which are as far apart as it is
/// set, and its body lies half an eye over the face it rests on.
#[test]
fn a_shock_is_held_by_its_eyes() {
    let shock = spec(SHOCK);
    let holes = |shock: &Component| -> Vec<(String, f64, Option<f64>)> {
        let holes = shock.mounting_holes().into_iter();
        holes.map(|h| (h.id, h.x_mm, h.diameter_mm)).collect()
    };
    let at = |x: f64| [("m1".into(), 0.0, Some(3.0)), ("m2".into(), x, Some(3.0))];
    assert_eq!(holes(&shock), at(100.0));
    assert_eq!(
        shock.extent_mm(),
        [[-5.0, 105.0], [-8.0, 8.0], [-5.0, 11.0]]
    );
    assert_eq!(shock.lengths_mm(), Some([70.0, 100.0]));

    let short = shock.at_length(80.0).unwrap();
    assert_eq!(holes(&short), at(80.0));
    assert_eq!(short.extent_mm()[0], [-5.0, 85.0]);
    assert_eq!(short.lengths_mm(), Some([70.0, 80.0]));
    assert_eq!(shock.at_length(100.0).unwrap(), shock);
    for wrong in [69.0, 101.0, f64::NAN] {
        let why = shock.at_length(wrong).unwrap_err();
        assert!(
            why.contains("is 70 to 100 mm long between its ends"),
            "{why}"
        );
    }
}

/// The housing keeps its length, and the rod slides out of it. Pushed
/// together, the two still have the rod's eye between them.
#[test]
fn a_shock_is_drawn_at_the_length_it_is_set_to() {
    let shock = spec(SHOCK);
    let drawn = |to: f64| -> Vec<String> {
        [
            "housing: z 10.0 0.0..6.0".to_string(),
            "housing: x 5.4 0.0..18.75".into(),
            "housing: x 12.0 5.5..64.0".into(),
            format!("spring: x 16.0 5.5..{:?}", to - 5.5),
            "rod: z 10.0 0.0..6.0".into(),
            format!("rod: x 4.0 64.0..{to:?}"),
        ]
        .into()
    };
    assert_eq!(bars(&shock), drawn(100.0));
    assert_eq!(bars(&shock.at_length(70.0).unwrap()), drawn(70.0));
    // Without a housing of its own there is no spring to draw, and the
    // housing is as wide as the body.
    let bare = spec(&SHOCK.replacen("housing_mm = 12.0\n", "", 1));
    assert!(bars(&bare).iter().all(|bar| !bar.starts_with("spring")));
    assert!(bars(&bare).contains(&"housing: x 16.0 5.5..64.0".to_string()));
}

/// F-402: where nobody knows a size, the solid is as wide as the body, so
/// what clears it clears the real one. A shock without known eyes rests on
/// its body, and both of its ends are as wide.
#[test]
fn a_shock_of_unknown_sizes_is_as_wide_as_its_body() {
    let text = SHOCK.replacen(
        "category = \"shock\"",
        "category = \"shock\"\nunknown = [\"eyes\"]",
        1,
    );
    let eyes = text.find("[eyes]").unwrap()..text.find("[rod]").unwrap();
    let mut without = text.clone();
    without.replace_range(eyes, "");
    let shock = spec(&without);
    assert!(shock.mounting_holes().is_empty());
    assert_eq!(shock.extent_mm(), [[-5.0, 105.0], [-8.0, 8.0], [0.0, 16.0]]);
    assert_eq!(
        bars(&shock),
        [
            "housing: x 16.0 -5.0..5.0",
            "housing: x 12.0 0.0..64.0",
            "spring: x 16.0 5.5..94.5",
            "rod: x 16.0 95.0..105.0",
            "rod: x 4.0 64.0..100.0"
        ]
    );
    let names: Vec<serde_json::Value> = solid(&shock)["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|piece| {
            let end = &piece["bars"][0];
            json!([end["low"], end["side"], end["high"]])
        })
        .collect();
    assert_eq!(
        [&names[0], &names[2]],
        [
            &json!([".face[m1_end]", ".side[m1_end]", ".face[m1_end_in]"]),
            &json!([".face[m2_end_in]", ".side[m2_end]", ".face[m2_end]"])
        ]
    );
    // A housing as wide as the body reaches to the end itself.
    let plain = spec(&without.replacen("housing_mm = 12.0\n", "", 1));
    assert_eq!(bars(&plain)[0], "housing: x 16.0 -5.0..64.0");
    let rod = SHOCK.find("[rod]").unwrap();
    let shock = spec(&SHOCK[..rod].replacen(
        "category = \"shock\"",
        "category = \"shock\"\nunknown = [\"rod\"]",
        1,
    ));
    let bars = bars(&shock);
    assert!(
        bars.contains(&"housing: x 16.0 5.5..64.0".to_string()),
        "{bars:?}"
    );
    assert!(
        bars.contains(&"rod: x 16.0 64.0..94.5".to_string()),
        "{bars:?}"
    );
}

/// F-402: nobody knows how far apart the eyes of a shock are, nor their
/// sizes: it is its body, which stands on its mounting face.
#[test]
fn a_shock_of_unknown_length_is_its_body() {
    let mut text = SHOCK[..SHOCK.find("[span]").unwrap()].to_string();
    text = text.replacen(
        "category = \"shock\"",
        "category = \"shock\"\nunknown = [\"eyes\", \"span\", \"rod\"]",
        1,
    );
    let shock = spec(&text);
    assert!(!shock.lies());
    assert_eq!(shock.lengths_mm(), None);
    assert_eq!(shock.extent_mm(), [[-8.0, 8.0], [-8.0, 8.0], [0.0, 110.0]]);
    assert_eq!(solid(&shock)["body"]["d_mm"], json!(16.0));
}

/// A ball joint has one eye, and its shank ends where the length says.
#[test]
fn a_ball_joint_has_one_eye_and_a_shank() {
    let joint = spec(BALL_JOINT);
    let holes = joint.mounting_holes();
    assert_eq!(holes.len(), 1);
    assert_eq!((holes[0].x_mm, holes[0].thread.as_str()), (0.0, "M3"));
    assert_eq!(joint.extent_mm(), [[-4.5, 13.5], [-4.5, 4.5], [0.0, 5.0]]);
    let solid = solid(&joint);
    assert_eq!(solid["pieces"].as_array().unwrap().len(), 1);
    let thread = &solid["pieces"][0]["bores"][1];
    assert_eq!(
        (&thread["from_mm"], &thread["to_mm"], &thread["d_mm"]),
        (&json!(4.5), &json!(13.5), &json!(3.0))
    );
    let why = joint.at_length(14.0).unwrap_err();
    assert!(why.contains("always 13.5 mm long"), "{why}");
}

/// A drive shaft turns about Z, with its balls half past the length.
#[test]
fn a_drive_shaft_is_a_bar_between_two_balls() {
    let shaft = spec(DRIVE_SHAFT);
    assert!(!shaft.lies());
    assert_eq!(
        bars(&shaft),
        [
            "shaft: z 8.0 0.0..8.0",
            "shaft: z 8.0 90.0..98.0",
            "shaft: z 5.0 4.0..94.0"
        ]
    );
    let short = shaft.at_length(74.0).unwrap();
    assert_eq!(short.extent_mm()[2], [0.0, 82.0]);
    // Without its bar it is as wide as its balls all the way.
    let rod = DRIVE_SHAFT.find("[rod]").unwrap();
    let unknown = DRIVE_SHAFT[..rod].replacen("[envelope]", "unknown = [\"rod\"]\n[envelope]", 1);
    assert_eq!(solid(&spec(&unknown))["body"]["d_mm"], json!(8.0));
}

/// F-402: a wheel's hub rests on the mounting face, and its rim reaches
/// round what holds it.
#[test]
fn a_wheel_has_room_inside_its_rim() {
    let wheel = solid(&spec(WHEEL));
    assert_eq!(
        wheel["body"],
        json!({ "d_mm": 100.0, "from_mm": -25.0, "to_mm": 17.0 })
    );
    assert_eq!(wheel["rim_d_mm"], json!(70.0));
    assert_eq!(wheel["hex"], json!({ "across_mm": 17.0, "to_mm": 6.0 }));
    // A hex nobody knows the depth of is not drawn.
    let flat = spec(&WHEEL.replacen("depth_mm = 6.0\n", "", 1));
    assert_eq!(solid(&flat).get("hex"), None);
}

/// F-402: a differential has an output on each side.
#[test]
fn a_differential_has_two_outputs() {
    let differential = solid(&spec(DIFFERENTIAL));
    let ends = |shaft: &serde_json::Value| (shaft["from_mm"].clone(), shaft["to_mm"].clone());
    assert_eq!(ends(&differential["shaft"]), (json!(0.0), json!(-9.0)));
    assert_eq!(ends(&differential["shaft_far"]), (json!(28.0), json!(37.0)));
    // Every other shaft has one end.
    assert_eq!(solid(&servo()).get("shaft_far"), None);
}

/// ACW-264: one whose outputs nobody has measured is as long as it is over
/// them. In a part made for it, it is its case alone, in the middle.
#[test]
fn a_differential_nobody_measured_is_its_case_where_a_part_holds_it() {
    let all = builtin().unwrap();
    let whole = all.iter().find(|one| one.id == "hsp-02024-differential");
    let whole = whole.unwrap();
    assert!(whole.hides_its_case() && whole.is_alike_both_ways());
    let case = whole.at_length(30.0).unwrap();
    assert_eq!(case.extent_mm()[2], [0.0, 30.0]);
    // 47 mm over both outputs, so 8.5 mm of it lie past each end.
    assert_eq!(whole.ends_before_mm(&case), 8.5);
    assert_eq!(whole.at_length(47.0).unwrap(), *whole);
    for wrong in [0.0, -1.0, 47.1, f64::NAN] {
        let why = whole.at_length(wrong).unwrap_err();
        assert!(why.contains("47 mm long over both outputs"), "{why}");
    }
    // One without a word on its outputs has them all the same.
    let from = DIFFERENTIAL.find("[shaft]").unwrap();
    let to = DIFFERENTIAL.find("[bearings]").unwrap();
    let silent = spec(&[&DIFFERENTIAL[..from], &DIFFERENTIAL[to..]].concat());
    assert!(silent.hides_its_case());
    // A measured one has its length, and no other.
    let measured = spec(DIFFERENTIAL);
    assert!(!measured.hides_its_case() && measured.is_alike_both_ways());
    assert!(measured.at_length(28.0).is_err());
    assert_eq!(measured.ends_before_mm(&case), 0.0);
}

#[test]
fn an_end_a_wheel_or_a_bearing_that_makes_no_sense_is_refused() {
    let eyes =
        |text: &'static str| &text[text.find("[eyes]").unwrap()..text.find("[rod]").unwrap()];
    for (text, from, to, why) in [
        (
            SHOCK,
            "shortest_mm = 70.0",
            "shortest_mm = 100.0",
            "must be less than span.longest_mm",
        ),
        (
            SHOCK,
            "longest_mm = 100.0",
            "longest_mm = 111.0",
            "more than the whole length",
        ),
        (
            SHOCK,
            "longest_mm = 100.0",
            "longest_mm = 107.0",
            "leaves nothing of an eye",
        ),
        (
            SHOCK,
            "shortest_mm = 70.0",
            "shortest_mm = 11.0",
            "leave no room",
        ),
        (SHOCK, "shortest_mm = 70.0\n", "", "needs span.shortest_mm"),
        (SHOCK, eyes(SHOCK), "", "give their sizes, or say"),
        (BALL_JOINT, eyes(BALL_JOINT), "", "give their sizes, or say"),
        (
            SHOCK,
            "[span]\nlongest_mm = 100.0\nshortest_mm = 70.0\nmeasured = true\n",
            "",
            "rod goes with a span",
        ),
        (
            SHOCK,
            "housing_mm = 12.0",
            "housing_mm = 17.0",
            "more than the body is wide",
        ),
        (
            SHOCK,
            "housing_mm = 12.0",
            "housing_mm = 4.0",
            "less than rod.housing_mm",
        ),
        (
            SHOCK,
            "housing_mm = 12.0",
            "thread = \"M3\"",
            "a ball joint's shank",
        ),
        (
            SHOCK,
            "tilt_deg = 30.0",
            "tilt_deg = 180.0",
            "less than 180",
        ),
        (SHOCK, "thread = \"M3\"", "thread = \"M47\"", "M47"),
        (
            SHOCK,
            "length_mm = 110.0",
            "length_mm = 110.0\nsinks_mm = 3.0",
            "does not go with eyes",
        ),
        (
            SHOCK,
            "[rod]",
            "[bore]\ndiameter_mm = 3.0\n[rod]",
            "has no bore",
        ),
        (
            SHOCK,
            "[rod]",
            "[[mount.holes]]\nthread = \"M3\"\nspacing_x_mm = 5.0\ndiameter_mm = 3.0\n[rod]",
            "has no mounting holes",
        ),
        (
            BALL_JOINT,
            "thread = \"M3\"\ndepth_mm = 9.0",
            "depth_mm = 9.0",
            "needs a rod.thread",
        ),
        (
            BALL_JOINT,
            "thread = \"M3\"\ndepth_mm = 9.0",
            "thread = \"M5\"",
            "no room for an M5",
        ),
        (
            BALL_JOINT,
            "depth_mm = 9.0",
            "depth_mm = 14.0",
            "longer than the shank",
        ),
        (
            WHEEL,
            "sinks_mm = 25.0\n",
            "",
            "goes with a round body and envelope.sinks_mm",
        ),
        (
            WHEEL,
            "diameter_mm = 70.0",
            "diameter_mm = 100.0",
            "less than the body is wide",
        ),
        (
            WHEEL,
            "across_mm = 17.0",
            "across_mm = 65.0",
            "over its corners",
        ),
        (
            WHEEL,
            "depth_mm = 6.0",
            "depth_mm = 17.0",
            "past the mounting face",
        ),
        (DIFFERENTIAL, "size = \"6800\"", "size = \"6899\"", "6899"),
    ] {
        assert!(text.contains(from), "{from}");
        let err = Component::parse_edited("spec", &text.replacen(from, to, 1))
            .unwrap_err()
            .to_string();
        assert!(err.contains(why), "{from} -> {to}: {err}");
    }
}

/// The sizes of the bought suspension parts, as their pages give them.
#[test]
fn the_built_in_suspension_parts_are_the_published_ones() {
    let part = |id: &str| builtin_component(id).unwrap().unwrap();
    let shock = part("rc4wd-king-dual-spring-110");
    assert_eq!(shock.lengths_mm(), Some([75.0, 110.0]));
    let eyes: Vec<(f64, Option<f64>)> = shock
        .mounting_holes()
        .iter()
        .map(|h| (h.x_mm, h.diameter_mm))
        .collect();
    assert_eq!(eyes, [(0.0, Some(3.0)), (110.0, Some(3.0))]);
    assert_eq!(shock.extent_mm()[1], [-8.4, 8.4]);

    let joint = part("bambu-lab-m3-rod-end");
    let eyes = joint.eyes.as_ref().unwrap();
    assert_eq!((eyes.hole_mm, eyes.width_mm), (3.05, 4.7));
    assert_eq!(joint.extent_mm()[0], [-4.5, 13.5]);

    for (id, size) in [
        ("arrma-dboots-hoons-42-100", [100.0, 42.0]),
        ("arrma-dboots-hoons-53-107", [107.0, 53.0]),
    ] {
        let wheel = part(id);
        assert_eq!(
            [wheel.envelope.across_mm()[0], wheel.envelope.tall_mm()],
            size
        );
        assert_eq!(wheel.hex.unwrap().across_mm, 17.0);
        assert_eq!(wheel.unknown, BTreeSet::from([Feature::Bore, Feature::Rim]));
    }
    assert_eq!(
        part("rc4me-dogbone-8x150").lengths_mm(),
        Some([150.0, 150.0])
    );
    let shaft = part("hsp-08029-drive-shaft");
    assert_eq!(shaft.lengths_mm(), Some([85.0, 85.0]));
    assert_eq!(shaft.unknown, BTreeSet::from([Feature::Rod]));
    let differential = part("hsp-02024-differential");
    assert_eq!(
        differential.unknown,
        BTreeSet::from([Feature::Shaft, Feature::Bearings])
    );
}

/// The end of a drive shaft belongs into an output of a differential, and
/// nothing else of the two may share room.
#[test]
fn a_differential_takes_the_end_of_a_drive_shaft_alone() {
    let part = |id: &str| builtin_component(id).unwrap().unwrap();
    // 47 mm long, and the shaft 89 mm long and 6 mm wide.
    let (differential, shaft) = (
        part("hsp-02024-differential"),
        part("hsp-08029-drive-shaft"),
    );
    let takes = |at: [f64; 3], at_shaft: [f64; 3]| differential.takes_end_of(&shaft, at, at_shaft);
    // Half as deep as the shaft reaches in, at either end of both.
    for z in [3.0, 5.8, 41.2, 44.0] {
        for along in [3.0, 5.8, 83.2, 86.0] {
            assert!(takes([0.5, 0.0, z], [0.0, 0.0, along]), "{z} {along}");
        }
    }
    for (what, at, at_shaft) in [
        ("too deep", [0.0, 0.0, 6.0], [0.0, 0.0, 6.0]),
        ("right through it", [0.0, 0.0, 23.5], [0.0, 0.0, 44.5]),
        ("beside its output", [15.0, 0.0, 3.0], [0.0, 0.0, 3.0]),
        ("its middle", [0.0, 0.0, 3.0], [0.0, 0.0, 44.5]),
    ] {
        assert!(!takes(at, at_shaft), "{what}");
    }
    let near = [0.0, 0.0, 3.0];
    assert!(!shaft.takes_end_of(&differential, near, near));
    assert!(!part("mabuchi-rs-540sh").takes_end_of(&shaft, near, near));
    assert!(!differential.takes_end_of(&part("bambu-lab-m3-rod-end"), near, near));
}

/// ACW-272: a rod is thinner than the ends of its shaft, so the middle of what
/// reaches in is nearer to the end than half the depth. And a differential is
/// as long with measured outputs as without.
#[test]
fn a_drive_shaft_with_its_rod_reaches_in_no_deeper_than_another() {
    // The ends are 8 mm wide and 8 mm long, the rod 5 mm wide. The case is
    // 28 mm long and each output 9 mm, so a quarter of it all is 11.5 mm.
    let (differential, shaft) = (spec(DIFFERENTIAL), spec(DRIVE_SHAFT));
    assert_eq!(differential.over_outputs_mm(), [-9.0, 37.0]);
    assert_eq!(shaft.over_outputs_mm(), [0.0, 98.0]);
    for (deep, belongs) in [(3.0, true), (8.0, true), (11.4, true), (11.6, false)] {
        let end = f64::min(deep, 8.0);
        let (thick, thin) = (64.0 * end, 25.0 * (deep - end));
        let middle = (thick * end / 2.0 + thin * (end + deep) / 2.0) / (thick + thin);
        let out = deep - middle;
        for (at, at_shaft) in [(out - 9.0, middle), (37.0 - out, 98.0 - middle)] {
            let (at, at_shaft) = ([0.0, 0.0, at], [0.0, 0.0, at_shaft]);
            let takes = differential.takes_end_of(&shaft, at, at_shaft);
            assert_eq!(takes, belongs, "{deep} mm deep, the middle at {at:?}");
        }
    }
}

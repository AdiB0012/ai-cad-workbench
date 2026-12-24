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
    // The categories the ticket asks for: something to drive, steer and
    // power a car with.
    let categories: BTreeSet<Category> = all.iter().map(|c| c.category).collect();
    for wanted in [
        Category::MotorBrushless,
        Category::MotorBrushed,
        Category::Servo,
        Category::Battery,
        Category::Esc,
        Category::Receiver,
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
        let solid = component.solid().unwrap();
        assert!(solid.body.to_mm > solid.body.from_mm, "{}", component.id);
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

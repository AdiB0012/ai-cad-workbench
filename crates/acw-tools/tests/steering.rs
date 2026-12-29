//! ACW-166 (F-412): `set_steering` on the command path. The call names the
//! lock and the servo. Every length comes from the rules engine (AD-04), is
//! a parameter that follows the car (F-102), and stands in the skeleton
//! where the rods are hinged (F-117). The joints of a real steering at those
//! points turn both wheels as far as they should.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use acw_core::motion::wheels::{WheelAngles, drives, wheel_angles};
use acw_core::motion::{Asked, Axle, Kind, Link, Moved, Range, moved};
use acw_core::transaction::NoJournal;
use acw_core::{Pose, ProjectState, Transactions, Why};
use acw_rules::steering::{Car, Drive, Linkage, TopView};
use acw_tools::steering::steerings;
use acw_tools::{
    Actor, CommandPath, CoreExecutor, Envelope, ErrorCode, Geometry, MemoryLog, Registry, Request,
    Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-29T18:00:00Z";
type Point = [f64; 3];

/// No part has a shape here, so nothing is rebuilt.
struct NoWorker;

impl Geometry for NoWorker {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        Ok(json!({ "part": request["part"], "bodies": {}, "features": [], "references": [] }))
    }

    fn query(&mut self, _: &Value) -> Result<Value, ToolError> {
        panic!("nothing to measure");
    }
}

struct Bench(CommandPath);

impl Bench {
    fn new() -> Self {
        Self(CommandPath::new(
            Registry::new(),
            Box::new(CoreExecutor),
            Box::new(NoWorker),
            Transactions::new(ProjectState::new(), 1),
        ))
    }

    /// A neutral car that drives along X: king pins 208 mm apart, a rack 40 mm
    /// behind them, and a rocker's pin 30 mm behind.
    fn car() -> Self {
        let mut bench = Self::new();
        for (name, value) in [
            ("wheelbase", "379 mm"),
            ("kingpin_y", "104 mm"),
            ("axle_h", "50 mm"),
            ("steer_x", "40 mm"),
            ("wishbone_l", "56 mm"),
        ] {
            bench.parameter(name, value);
        }
        let front = json!({ "expr": "wheelbase / 2" });
        let height = json!({ "expr": "axle_h" });
        for (name, axis, through) in [
            (
                "kingpin_left",
                "Z",
                json!([front, { "expr": "kingpin_y" }, height]),
            ),
            (
                "kingpin_right",
                "Z",
                json!([front, { "expr": "-kingpin_y" }, height]),
            ),
            (
                "rear_axle",
                "Y",
                json!([{ "expr": "-wheelbase / 2" }, 0, height]),
            ),
            (
                "rack_line",
                "Y",
                json!([{ "expr": "wheelbase / 2 - steer_x" }, 0, 45]),
            ),
            (
                "rocker_pin",
                "Z",
                json!([{ "expr": "wheelbase / 2 - 30 mm" }, 0, 45]),
            ),
        ] {
            bench.done(
                "set_skeleton",
                json!({ "name": name, "axis": { "axis": axis, "through_mm": through } }),
            );
        }
        bench
    }

    fn parameter(&mut self, name: &str, value: &str) {
        self.done("set_parameter", json!({ "name": name, "value": value }));
    }

    fn hand(&mut self, tool: &str, input: &Value) -> Envelope {
        let based_on = self.0.transactions().revision();
        let request = Request {
            tool,
            input,
            confirmation: None,
            at: AT,
        };
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        };
        let envelope = self.0.hand(request, tool, based_on, &mut sinks);
        self.0.registry().conforms(tool, &envelope).unwrap();
        envelope
    }

    fn done(&mut self, tool: &str, input: Value) -> Envelope {
        let envelope = self.hand(tool, &input);
        assert!(envelope.ok, "{tool} {input}: {:?}", envelope.error);
        envelope
    }

    fn refused(&mut self, tool: &str, input: Value) -> ToolError {
        let envelope = self.hand(tool, &input);
        assert!(!envelope.ok, "{tool} {input} went through");
        envelope.error.unwrap()
    }

    /// The field a steering is refused for, and why.
    fn no(&mut self, patch: Value) -> (String, String) {
        let err = self.refused("set_steering", patched(rack(), patch));
        assert_eq!(err.code, ErrorCode::InvalidInput);
        (err.field.clone().unwrap_or_default(), err.message.clone())
    }

    fn state(&self) -> &ProjectState {
        self.0.transactions().state()
    }

    fn value(&self, name: &str) -> f64 {
        let values = self.state().params().evaluate();
        let value = values.value(name);
        value.unwrap_or_else(|| panic!("no {name}")).value
    }

    fn has(&self, name: &str) -> bool {
        self.state().params().source(name).is_some()
    }

    fn point(&self, name: &str) -> Point {
        let values = self.state().params().evaluate();
        let element = self.state().skeleton_element(name);
        let element = element.unwrap_or_else(|| panic!("no {name}"));
        element.resolve(name, &values).unwrap().point
    }
}

fn patched(mut base: Value, patch: Value) -> Value {
    for (key, value) in patch.as_object().unwrap() {
        if value.is_null() {
            base.as_object_mut().unwrap().remove(key);
        } else {
            base[key] = value.clone();
        }
    }
    base
}

/// A rack behind the king pins, as the ticket has it.
fn rack() -> Value {
    json!({
        "name": "steering",
        "kingpins": ["kingpin_left", "kingpin_right"],
        "rear": "rear_axle",
        "at": "rack_line",
        "lock_deg": 30,
        "turn_deg": 45,
        "rod_mm": { "expr": "wishbone_l" }
    })
}

fn rocker() -> Value {
    patched(
        rack(),
        json!({ "at": "rocker_pin", "rod_mm": null, "turn_deg": 45, "apart_mm": 20 }),
    )
}

fn near(value: f64, wanted: f64, within: f64) {
    assert!(
        (value - wanted).abs() <= within,
        "{value} is not {wanted} within {within}"
    );
}

/// The car as the rules engine has it.
const CAR: Car = Car {
    kingpins_mm: 208.0,
    wheelbase_mm: 379.0,
    share: 1.0,
    lock_deg: 30.0,
    behind_mm: 40.0,
};

fn joint(kind: Kind, name: &str, moves: &str, on: Option<&str>, axle: Axle) -> Link {
    let range = match kind {
        Kind::Ball => (0.0, 60.0),
        _ => (-80.0, 80.0),
    };
    Link {
        name: name.into(),
        kind,
        moves: moves.into(),
        on: on.map(str::to_string),
        axles: Some((axle, axle)),
        range: Some(Range {
            lowest: range.0,
            highest: range.1,
            free: false,
        }),
        zero: 0.0,
    }
}

fn toward(from: Point, to: Point) -> Point {
    let way: Point = std::array::from_fn(|i| to[i] - from[i]);
    let far = way.iter().map(|c| c * c).sum::<f64>().sqrt();
    way.map(|c| c / far)
}

/// How far the left and the right wheel turn to the left when the steering of
/// `bench` is moved by `by`: millimetres of a rack along `across`, or
/// degrees of a rocker. Its parts hang on joints at the points the tool
/// wrote.
fn turned(bench: &Bench, across: Point, by: f64) -> (f64, f64) {
    let up = [0.0, 0.0, 1.0];
    let at = |point: Point, direction: Point| Axle { point, direction };
    let rocker = !bench.has("steering_rack");
    let (kind, from, way) = if rocker {
        (Kind::Revolute, bench.point("rocker_pin"), up)
    } else {
        (Kind::Slider, bench.point("rack_line"), across)
    };
    let mut links = vec![joint(kind, "drive", "drive", None, at(from, way))];
    for side in ["left", "right"] {
        let name = |what: &str| format!("{what}_{side}");
        let (upright, rod) = (name("upright"), name("rod"));
        let (pin, arm, end) = (
            bench.point(&name("kingpin")),
            bench.point(&name("steering_arm")),
            bench.point(&name("steering_rod")),
        );
        near(arm[2], from[2], 1e-9);
        // A king pin that leans runs through the two ball joints.
        let (pin, up) = if bench.has("steering_caster") {
            let [low, high] = ["lower", "upper"].map(|end| {
                let name = format!("steering_{end}_{side}");
                bench.point(&name)
            });
            (low, toward(low, high))
        } else {
            (pin, up)
        };
        links.push(joint(
            Kind::Revolute,
            &name("steer"),
            &upright,
            None,
            at(pin, up),
        ));
        links.push(joint(
            Kind::Ball,
            &name("inner"),
            &rod,
            Some("drive"),
            at(end, up),
        ));
        links.push(joint(
            Kind::Ball,
            &name("outer"),
            &rod,
            Some(&upright),
            at(arm, up),
        ));
    }
    let placed: BTreeMap<String, Pose> = links
        .iter()
        .map(|link| (link.moves.clone(), Pose::AS_MODELED))
        .collect();
    let Moved {
        positions,
        open,
        stopped,
        ..
    } = moved(&links, &placed, &[Asked::joint("drive", &[by])]);
    assert!(open.is_empty() && stopped.is_none(), "{open:?} {stopped:?}");
    (positions["steer_left"][0], positions["steer_right"][0])
}

/// Both wheels do what the steering promises, to either side.
fn holds(bench: &Bench, across: Point) {
    let (lock, outer) = (bench.value("steering_lock"), bench.value("steering_outer"));
    let far = if bench.has("steering_rack") {
        bench.value("steering_travel")
    } else {
        bench.value("steering_turn")
    };
    let (left, right) = turned(bench, across, far);
    // Which way it turns depends on where the steering is, not how far.
    let (inner, other) = if left.abs() > right.abs() {
        (left, right)
    } else {
        (right, left)
    };
    near(inner.abs(), lock, 1e-3);
    near(other.abs(), outer, 1e-3);
    assert!(inner * other > 0.0);
    let (back_left, back_right) = turned(bench, across, -far);
    near(back_left, -right, 1e-3);
    near(back_right, -left, 1e-3);
}

const Y: Point = [0.0, 1.0, 0.0];

#[test]
fn a_rack_turns_both_wheels_as_far_as_asked() {
    let mut bench = Bench::car();
    let made = bench.done("set_steering", rack());
    let wanted = Linkage::new(CAR, Drive::Rack { rod_mm: 56.0 }).unwrap();
    let measure = &made.measure;
    assert_eq!(measure["drive"], "rack");
    let number = |name: &str| measure[name].as_f64().unwrap();
    near(number("arm_mm"), wanted.arm_mm, 1e-4);
    near(number("travel_mm"), wanted.travel, 1e-4);
    near(number("rack_mm"), wanted.reach_mm, 1e-4);
    near(number("outer_deg"), CAR.outer_deg(30.0), 1e-4);
    near(number("arm_deg"), CAR.arm_deg(), 1e-4);
    near(number("off_deg"), wanted.worst_deg(), 1e-4);
    assert_eq!(number("turn_deg"), 45.0);
    near(
        number("horn_mm"),
        wanted.travel / 45.0_f64.to_radians().sin(),
        1e-4,
    );
    let view: TopView = serde_json::from_value(measure["top_view"].clone()).unwrap();
    assert_eq!(view, wanted.top_view().rounded(10.0));
    holds(&bench, Y);

    // Its parameters read as the user would write them.
    let params = bench.state().params();
    assert_eq!(params.source("steering_rod"), Some("wishbone_l"));
    assert_eq!(params.source("steering_kingpins"), Some("2 * kingpin_y"));
    assert_eq!(
        params.source("steering_arm"),
        Some(
            "rack_arm(steering_kingpins, wheelbase, steering_ackermann, steering_lock, steer_x, steering_rod)"
        )
    );
    let why = bench.state().intent("parameter.steering_arm").unwrap();
    assert!(why.text.starts_with("How long the steering arms are"));

    // They follow the car, without another call.
    for (name, value) in [
        ("wheelbase", "300 mm"),
        ("kingpin_y", "95 mm"),
        ("steer_x", "33 mm"),
        ("steering_lock", "25 deg"),
        ("steering_ackermann", "0.6"),
        ("wishbone_l", "50 mm"),
    ] {
        let before = bench.value("steering_arm");
        bench.parameter(name, value);
        assert_ne!(bench.value("steering_arm"), before, "{name}");
        holds(&bench, Y);
    }
    // In front of the king pins the same formulas hold.
    bench.parameter("steer_x", "-33 mm");
    holds(&bench, Y);
    assert!(bench.point("steering_arm_left")[0] > bench.point("kingpin_left")[0]);
}

#[test]
fn a_rocker_turns_them_too() {
    let mut bench = Bench::car();
    let made = bench.done("set_steering", rocker());
    assert_eq!(made.measure["drive"], "rocker");
    let drive = Drive::Rocker {
        apart_mm: 20.0,
        turn_deg: 45.0,
    };
    let car = Car {
        behind_mm: 30.0,
        ..CAR
    };
    let wanted = Linkage::new(car, drive).unwrap();
    near(bench.value("steering_arm"), wanted.arm_mm, 1e-9);
    near(bench.value("steering_horn"), wanted.reach_mm, 1e-9);
    near(bench.value("steering_rod"), wanted.rod_mm, 1e-9);
    holds(&bench, Y);
    // Its holes lie toward the front axle.
    let (hole, pin) = (bench.point("steering_rod_left"), bench.point("rocker_pin"));
    near(hole[0] - pin[0], wanted.reach_mm, 1e-9);
    near(hole[1], 10.0, 1e-9);
    bench.parameter("steering_lock", "22 deg");
    bench.parameter("wheelbase", "340 mm");
    holds(&bench, Y);
    // A servo that turns its own horn: both rods on one screw.
    bench.done(
        "set_steering",
        patched(rocker(), json!({ "apart_mm": null, "turn_deg": 30 })),
    );
    assert_eq!(
        bench.point("steering_rod_left"),
        bench.point("steering_rod_right")
    );
    holds(&bench, Y);
}

/// The car with a wishbone above the axles and one below, each on a hinge.
fn sprung() -> Bench {
    let mut bench = Bench::car();
    for (name, z) in [("lower_hinge", 30), ("upper_hinge", 70)] {
        let axis = json!({ "axis": "X", "through_mm": [0, 40, z] });
        bench.done("set_skeleton", json!({ "name": name, "axis": axis }));
    }
    bench
}

/// The left front corner of the car: two wishbones on the hinges, the upright
/// on their ball joints, and a wheel on it.
fn corner(bench: &Bench) -> WheelAngles {
    let mut links = Vec::new();
    for end in ["lower", "upper"] {
        let hinge = bench.point(&format!("{end}_hinge"));
        let ball = bench.point(&format!("steering_{end}_left"));
        let along = Axle {
            point: hinge,
            direction: [1.0, 0.0, 0.0],
        };
        let upright = Axle {
            point: ball,
            direction: [0.0, 0.0, 1.0],
        };
        let hinged = format!("{end}_in");
        links.push(joint(Kind::Revolute, &hinged, end, None, along));
        let held = format!("{end}_out");
        links.push(joint(Kind::Ball, &held, "upright", Some(end), upright));
    }
    let axle = Axle {
        point: bench.point("kingpin_left"),
        direction: Y,
    };
    let mut rolls = joint(Kind::Revolute, "rolls", "wheel", Some("upright"), axle);
    rolls.range = Some(Range {
        lowest: -180.0,
        highest: 180.0,
        free: true,
    });
    links.push(rolls);
    let placed: BTreeMap<String, Pose> = ["lower", "upper", "upright", "wheel"]
        .map(|place| (place.to_string(), Pose::AS_MODELED))
        .into();
    let there = moved(&links, &placed, &[]);
    let axles = ["rear_axle", "kingpin_left"].map(|name| bench.point(name));
    wheel_angles(&links, &placed, &there, drives(axles))["wheel"]
}

#[test]
fn king_pins_lean_as_far_as_asked() {
    let mut bench = sprung();
    let leaning = json!({
        "balls": ["lower_hinge", "upper_hinge"],
        "camber_deg": -1.5, "toe_deg": 0.5, "caster_deg": 8, "kingpin_deg": 10
    });
    let made = bench.done("set_steering", patched(rack(), leaning.clone()));
    let points = made.measure["points"].as_array().unwrap();
    assert!(
        points.contains(&json!("steering_upper_right")),
        "{points:?}"
    );
    for (role, wanted) in [("camber", -1.5), ("toe", 0.5), ("balls", 40.0)] {
        near(bench.value(&format!("steering_{role}")), wanted, 1e-9);
    }
    // Back and in at the top, forward and out at the bottom, and the king pin
    // of the skeleton half way between.
    let (left, pin) = (
        bench.point("steering_upper_left"),
        bench.point("kingpin_left"),
    );
    assert!(left[0] < pin[0] && left[1] < pin[1]);
    let right = bench.point("steering_upper_right");
    assert_eq!([right[0], right[1], right[2]], [left[0], -left[1], left[2]]);
    let low = bench.point("steering_lower_left");
    for i in 0..3 {
        near(f64::midpoint(low[i], left[i]), pin[i], 1e-9);
    }
    // Measured on the joints of the suspension, they lean as asked.
    let stands = corner(&bench);
    near(stands.caster_deg.unwrap(), 8.0, 1e-6);
    near(stands.kingpin_deg.unwrap(), 10.0, 1e-6);

    // The rack still turns both wheels about their leaning king pins.
    let travel = bench.value("steering_travel");
    // The rods leave their level plane a little as the arms turn, so the
    // wheels are not as exact as with upright ones.
    let (outer, inner) = turned(&bench, Y, travel);
    near(inner.abs(), 30.0, 1.0);
    near(outer.abs(), bench.value("steering_outer"), 1.0);

    // The lengths follow a change of an angle, as they follow the car.
    let arm = bench.value("steering_arm");
    bench.parameter("steering_kingpin_angle", "4 deg");
    assert_ne!(bench.value("steering_arm"), arm);
    near(corner(&bench).kingpin_deg.unwrap(), 4.0, 1e-6);
    // Upright ones are where a steering without them has them.
    for upright in ["steering_kingpin_angle", "steering_caster"] {
        bench.parameter(upright, "0 deg");
    }
    let plain = Linkage::new(CAR, Drive::Rack { rod_mm: 56.0 }).unwrap();
    near(bench.value("steering_arm"), plain.arm_mm, 1e-9);
    holds(&bench, Y);

    // Camber and toe need no ball joints. What the call no longer asks for goes.
    bench.done("set_steering", patched(rack(), json!({ "camber_deg": -1 })));
    assert_eq!(bench.value("steering_toe"), 0.0);
    assert!(!bench.has("steering_caster") && !bench.has("steering_balls"));
    assert!(
        bench
            .state()
            .skeleton_element("steering_upper_left")
            .is_none()
    );
    bench.done("set_steering", rack());
    assert!(!bench.has("steering_camber"));
}

/// The car may drive along Y, and either way.
#[test]
fn it_works_whichever_way_the_car_drives() {
    for (front, forward) in [(100.0, 1.0), (-100.0, -1.0)] {
        let mut bench = Bench::new();
        // Seen in the way it drives, the left one is on the left.
        for (name, axis, through) in [
            ("kingpin_left", "Z", [-80.0 * forward, front, 30.0]),
            ("kingpin_right", "Z", [80.0 * forward, front, 30.0]),
            ("rear_axle", "X", [0.0, -front * 1.5, 30.0]),
            // Its point is not in the middle, which says nothing of a line.
            ("rack_line", "X", [12.0, front - 25.0 * forward, 28.0]),
        ] {
            bench.done(
                "set_skeleton",
                json!({ "name": name, "axis": { "axis": axis, "through_mm": through } }),
            );
        }
        let made = bench.done("set_steering", patched(rack(), json!({ "rod_mm": 45 })));
        holds(&bench, [1.0, 0.0, 0.0]);
        near(bench.value("steering_kingpins"), 160.0, 1e-9);
        near(bench.value("steering_wheelbase"), 250.0, 1e-9);
        near(bench.value("steering_behind"), 25.0, 1e-9);
        assert_eq!(made.measure["parameters"].as_array().unwrap().len(), 13);
        let arm = bench.point("steering_arm_left");
        assert!((arm[1] - front) * forward < 0.0, "{arm:?}");
        assert!(arm[0].abs() < 80.0);
        near(
            bench.point("steering_rod_left")[1],
            front - 25.0 * forward,
            1e-9,
        );
    }
}

/// The largest lock that a refusal names.
fn largest(err: &ToolError) -> f64 {
    let Some(Why::LockTooLarge { largest }) = &err.why else {
        panic!("{err:?}")
    };
    assert!(err.message.contains(&format!("is {largest}°")), "{err:?}");
    largest.parse().unwrap()
}

#[test]
fn a_lock_the_servo_cannot_reach_names_the_largest_it_can() {
    let mut bench = Bench::car();
    let short = |lock: f64| {
        patched(
            rack(),
            json!({ "horn_mm": 12, "turn_deg": 60, "lock_deg": lock }),
        )
    };
    let err = bench.refused("set_steering", short(30.0));
    assert_eq!(err.field.as_deref(), Some("lock_deg"));
    let most = largest(&err);
    assert!((10.0..30.0).contains(&most), "{most}");
    // It can, and a tenth more it cannot.
    let made = bench.done("set_steering", short(most));
    let turn = made.measure["turn_deg"].as_f64().unwrap();
    assert!((58.0..=60.0).contains(&turn), "{turn}");
    holds(&bench, Y);
    assert!(!bench.hand("set_steering", &short(most + 0.1)).ok);
    // The lock is a parameter like any other, and changing that says the
    // same.
    let err = bench.refused(
        "set_parameter",
        json!({ "name": "steering_lock", "value": "30 deg" }),
    );
    assert_eq!(largest(&err), most);
    for (value, why) in [
        (
            "70 deg",
            Why::LockTooLarge {
                largest: most.to_string(),
            },
        ),
        (
            "0 deg",
            Why::LockTooSmall {
                smallest: "1".into(),
            },
        ),
    ] {
        let input = json!({ "name": "steering_lock", "value": value });
        assert_eq!(bench.refused("set_parameter", input).why, Some(why));
    }
    // Without a horn of its own the servo gets one that reaches.
    let made = bench.done("set_steering", rack());
    assert!(made.measure["horn_mm"].as_f64().unwrap() > 12.0);
    assert!(!bench.has("steering_servo"));
}

#[test]
fn the_servo_says_how_far_it_turns() {
    let mut bench = Bench::car();
    let library = acw_rules::component::builtin().unwrap();
    let servo = library
        .iter()
        .find(|spec| spec.id == "hitec-hs-422")
        .unwrap();
    assert_eq!(servo.electrical.as_ref().unwrap().turn_deg, Some(60.0));
    bench.done(
        "place_part",
        json!({ "part": "servo", "component": "hitec-hs-422", "place": "servo_bay",
                "on": { "skeleton": "rack_line" } }),
    );
    let with = |patch: Value| {
        patched(
            rack(),
            patched(json!({ "servo": "servo", "turn_deg": null }), patch),
        )
    };
    let made = bench.done("set_steering", with(json!({})));
    assert_eq!(made.measure["turn_deg"], 45.0);
    let made = bench.done(
        "set_steering",
        with(json!({ "turn_deg": 60, "servo": "servo_bay" })),
    );
    assert_eq!(made.measure["turn_deg"], 60.0);
    let (field, why) = bench.no(json!({ "servo": "servo", "turn_deg": 70 }));
    assert_eq!(field, "turn_deg");
    assert!(why.contains("60 degrees each way"), "{why}");
    // A horn of its own may use all of it.
    bench.done("set_steering", with(json!({ "horn_mm": 30 })));
    assert_eq!(bench.value("steering_servo"), 60.0);
    // One whose travel nobody wrote down is asked for.
    bench.done(
        "place_part",
        json!({ "part": "motor", "component": "mabuchi-rs-540sh", "on": { "skeleton": "rack_line" } }),
    );
    let (field, why) = bench.no(json!({ "servo": "motor", "turn_deg": null }));
    assert_eq!(field, "turn_deg");
    assert!(why.contains("data sheet"), "{why}");
    let (field, _) = bench.no(json!({ "servo": "nothing", "turn_deg": null }));
    assert_eq!(field, "servo");
}

#[test]
fn a_steering_is_written_anew_and_taken_away() {
    let mut bench = Bench::car();
    bench.done("set_steering", rack());
    bench.done("set_steering", rocker());
    assert!(bench.has("steering_apart"));
    for gone in ["steering_rack", "steering_travel"] {
        assert!(!bench.has(gone), "{gone}");
        assert!(bench.state().intent(&format!("parameter.{gone}")).is_none());
    }
    // What something uses is not taken away.
    bench.done("set_steering", rack());
    bench.parameter("cover", "steering_rack + 4 mm");
    let err = bench.refused("set_steering", rocker());
    assert!(
        err.message
            .contains("steering_rack is in use by the parameter cover")
    );
    bench.done("delete_parameter", json!({ "name": "cover" }));
    bench.done("create_part", json!({ "part": "ball" }));
    bench.done(
        "place_part",
        json!({ "part": "ball", "on": { "skeleton": "steering_arm_left" } }),
    );
    let alone = json!({ "name": "steering" });
    let err = bench.refused("set_steering", alone.clone());
    assert!(err.message.contains("ball is on"), "{}", err.message);
    bench.done("place_part", json!({ "part": "ball" }));
    let gone = bench.done("set_steering", alone.clone());
    assert_eq!(gone.measure.len(), 0);
    assert!(
        bench
            .state()
            .params()
            .names()
            .all(|name| !name.starts_with("steering_"))
    );
    assert!(
        bench
            .state()
            .skeleton()
            .all(|(name, _)| !name.starts_with("steering_"))
    );
    assert_eq!(bench.state().params().len(), 5, "the car's own sizes stay");
    let err = bench.refused("set_steering", alone);
    assert_eq!(err.field.as_deref(), Some("name"));
}

#[test]
fn what_is_wrong_is_named() {
    let mut bench = Bench::car();
    for (patch, field) in [
        (
            json!({ "kingpins": ["kingpin_left", "gone"] }),
            "kingpins[1]",
        ),
        (
            json!({ "kingpins": ["kingpin_left", "rack_line"] }),
            "kingpins[1]",
        ),
        (
            json!({ "kingpins": ["kingpin_left", "kingpin_left"] }),
            "kingpins",
        ),
        (json!({ "kingpins": null }), "kingpins"),
        (json!({ "rear": "kingpin_left" }), "rear"),
        (json!({ "at": "rear_axle", "rod_mm": 20 }), "lock_deg"),
        (json!({ "rod_mm": null }), "rod_mm"),
        (json!({ "rod_mm": 150 }), "rod_mm"),
        (json!({ "rod_mm": { "expr": "nothing" } }), "rod_mm"),
        (json!({ "apart_mm": 3 }), "apart_mm"),
        (json!({ "at": "rocker_pin" }), "rod_mm"),
        (
            json!({ "at": "rocker_pin", "rod_mm": null, "apart_mm": 500 }),
            "apart_mm",
        ),
        (json!({ "at": "kingpin_left", "rod_mm": null }), "at"),
        (json!({ "lock_deg": 70 }), "lock_deg"),
        (json!({ "lock_deg": { "expr": "70 deg" } }), "lock_deg"),
        (json!({ "lock_deg": { "expr": "wheelbase" } }), "lock_deg"),
        (json!({ "turn_deg": null }), "servo"),
        (json!({ "turn_deg": 95 }), "turn_deg"),
        (json!({ "ackermann_pct": 200 }), "ackermann_pct"),
        (json!({ "caster_deg": 8 }), "balls"),
        (json!({ "camber_deg": -40 }), "camber_deg"),
        (
            json!({ "balls": ["rack_line", "rear_axle"], "caster_deg": { "expr": "axle_h" } }),
            "caster_deg",
        ),
        (json!({ "toe_deg": { "expr": "axle_h" } }), "toe_deg"),
        (json!({ "balls": ["rear_axle", "rack_line"] }), "balls"),
        (
            json!({ "balls": ["rack_line", "kingpin_left"] }),
            "balls[1]",
        ),
    ] {
        let (at, why) = bench.no(patch.clone());
        assert_eq!(at, field, "{patch}: {why}");
    }
    // A name of something else is not written over.
    bench.parameter("steering_arm", "20 mm");
    let (field, why) = bench.no(json!({}));
    assert_eq!(field, "name");
    assert!(why.contains("another name"), "{why}");
    bench.done("set_steering", patched(rack(), json!({ "name": "front" })));
    assert_eq!(bench.value("steering_arm"), 20.0);
    holds_named(&bench);
}

/// The points of a steering with another name are named after it.
fn holds_named(bench: &Bench) {
    for point in ["arm_left", "arm_right", "rod_left", "rod_right"] {
        bench.point(&format!("front_{point}"));
    }
}

/// The steering as the window shows it, with the call that makes it.
#[test]
fn the_window_finds_the_call_that_made_a_steering() {
    let shown = |bench: &Bench| {
        let values = bench.state().params().evaluate();
        steerings(bench.state(), &values)
    };
    assert!(shown(&sprung()).is_empty());
    for (patch, back) in [
        (json!({}), json!({})),
        (
            json!({ "horn_mm": 30, "ackermann_pct": 80, "lock_deg": { "expr": "20 deg + 5 deg" } }),
            json!({}),
        ),
        (
            json!({ "at": "rocker_pin", "rod_mm": null, "apart_mm": 20 }),
            json!({}),
        ),
        (
            json!({ "balls": ["lower_hinge", "upper_hinge"], "caster_deg": 8, "camber_deg": -1 }),
            json!({ "toe_deg": 0.0, "kingpin_deg": 0.0 }),
        ),
    ] {
        let mut bench = sprung();
        let input = patched(rack(), patch);
        let made = bench.done("set_steering", input.clone());
        let [steering] = shown(&bench).try_into().unwrap();
        assert_eq!(steering.name, "steering");
        assert_eq!(json!(steering.measure), json!(made.measure));
        assert!(steering.as_made);
        let found = steering.input;
        let share = input
            .get("ackermann_pct")
            .map_or(100.0, |pct| pct.as_f64().unwrap());
        let mut wanted = patched(input, back);
        wanted["ackermann_pct"] = json!(share);
        let same = |a: &Value, b: &Value| match (a.as_f64(), b.as_f64()) {
            (Some(a), Some(b)) => a == b,
            _ => a == b,
        };
        assert_eq!(found.len(), wanted.as_object().unwrap().len(), "{found:?}");
        for (field, value) in &found {
            assert!(same(value, &wanted[field]), "{field}: {value}");
        }
    }
    // One whose arms were turned by hand is still shown, and its call still
    // says what was asked for, but does not make it as it is.
    let mut bench = sprung();
    bench.done("set_steering", rack());
    bench.parameter("steering_angle", "12 deg");
    let [steering] = shown(&bench).try_into().unwrap();
    assert!(!steering.as_made && steering.measure.is_some());
    assert_eq!(steering.input["lock_deg"].as_f64(), Some(30.0));
    assert_eq!(steering.input["rear"], "rear_axle");
    // Without its rack line, no call can name it.
    bench.done("set_skeleton", json!({ "name": "rack_line" }));
    let [steering] = shown(&bench).try_into().unwrap();
    assert!(!steering.as_made && !steering.input.contains_key("at"));
}

/// A line of the skeleton along `way` through `at`.
fn line(name: &str, way: &str, at: Value) -> Value {
    json!({ "name": name, "axis": { "axis": way, "through_mm": at } })
}

/// The steering stands at the elements it was asked for: one that moves
/// takes it along, in the same undo step (F-412).
#[test]
fn a_steering_follows_the_elements_it_stands_at() {
    let moved_to = |bench: &mut Bench, behind: f64| {
        let at = json!([{ "expr": format!("wheelbase / 2 - {behind} mm") }, 0, 45]);
        bench.done("set_skeleton", line("rack_line", "Y", at))
    };
    let mut bench = Bench::car();
    let wanted = patched(rack(), json!({ "intent": "Tight turns" }));
    bench.done("set_steering", wanted.clone());
    let record = |bench: &Bench| bench.state().intent("parameter.steering_lock").cloned();
    let was = (bench.value("steering_arm"), record(&bench));
    moved_to(&mut bench, 52.0);
    let arm = bench.value("steering_arm");
    assert!(arm > was.0 + 5.0, "{arm}");
    assert_eq!(bench.value("steering_lock"), 30.0);
    assert_eq!(record(&bench), was.1, "the reason for the lock stays");
    near(
        bench.point("steering_rod_left")[0],
        379.0 / 2.0 - 52.0,
        1e-9,
    );
    // It is the steering that a new call makes there.
    let same = bench.done("set_steering", wanted);
    assert_eq!(
        same.measure["arm_mm"].as_f64().map(f64::round),
        Some(arm.round())
    );
    assert_eq!(bench.value("steering_arm"), arm);
    // Back in one undo step for both.
    let before = bench.state().clone();
    moved_to(&mut bench, 40.0);
    near(bench.value("steering_arm"), was.0, 1e-9);
    let based_on = bench.0.transactions().revision();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    bench.0.undo(Actor::User, based_on, AT, &mut sinks).unwrap();
    assert_eq!(bench.state(), &before);
    // The king pins and the rear axle take it along too, also as numbers.
    for (name, way, at) in [
        ("rear_axle", "Y", json!([-150, 0, 50])),
        (
            "kingpin_left",
            "Z",
            json!([{ "expr": "wheelbase / 2" }, 110, 50]),
        ),
        (
            "kingpin_right",
            "Z",
            json!([{ "expr": "wheelbase / 2" }, -110, 50]),
        ),
    ] {
        let arm = bench.value("steering_arm");
        bench.done("set_skeleton", line(name, way, at));
        assert!((bench.value("steering_arm") - arm).abs() > 0.01, "{name}");
        let values = bench.state().params().evaluate();
        assert!(steerings(bench.state(), &values)[0].as_made, "{name}");
    }
    // Where the lock cannot be, it is refused with the largest one there.
    let near_pins = json!([{ "expr": "wheelbase / 2 - 1 mm" }, 0, 45]);
    let err = bench.refused("set_skeleton", line("rack_line", "Y", near_pins));
    assert_eq!(err.field.as_deref(), Some("axis"));
    assert!(
        err.message.starts_with("steering would fail there: "),
        "{}",
        err.message
    );
    // Another scale changes the car's sizes, and the steering with them.
    let arm = bench.value("steering_arm");
    let scale = json!({ "one_to": 0.95, "follow": ["wheelbase", "wishbone_l"] });
    bench.done("set_scale", scale);
    assert!((bench.value("steering_arm") - arm).abs() > 0.01);
    let values = bench.state().params().evaluate();
    assert!(steerings(bench.state(), &values)[0].as_made);
    // One that was changed by hand stays as it is.
    bench.parameter("steering_angle", "12 deg");
    let arm = bench.value("steering_arm");
    moved_to(&mut bench, 60.0);
    assert_eq!(bench.value("steering_arm"), arm);
}

/// `steering_rise` is how far the rods are above the front axle, and the arms
/// stand by it. An axis along Z is at every height, so its point says nothing
/// of the axle.
#[test]
fn a_steering_says_how_far_its_rods_are_above_the_front_axle() {
    let source = |bench: &Bench, name: &str| {
        let source = bench.state().params().source(name);
        source.map(str::to_string)
    };
    let as_made = |bench: &Bench| {
        let values = bench.state().params().evaluate();
        steerings(bench.state(), &values)[0].as_made
    };
    let front = |height: Value| line("front_axle", "Y", json!([189.5, 0, height]));
    let up = |bench: &mut Bench, height: f64| {
        let at = json!([{ "expr": "wheelbase / 2 - steer_x" }, 0, height]);
        bench.done("set_skeleton", line("rack_line", "Y", at));
    };
    let mut bench = Bench::car();
    let made = bench.done("set_steering", rack());
    assert!(!bench.has("steering_rise"));
    let listed = |made: &Envelope| {
        let names = made.measure["parameters"].as_array().unwrap();
        names.contains(&json!("steering_rise"))
    };
    assert!(!listed(&made));
    // A name that is the user's stays the user's.
    bench.parameter("steering_rise", "7 mm");
    up(&mut bench, 47.0);
    let made = bench.done("set_steering", rack());
    assert!(!listed(&made) && as_made(&bench));
    assert_eq!(bench.value("steering_rise"), 7.0);
    bench.done("delete_parameter", json!({ "name": "steering_rise" }));

    // The axle is found by where it is, however that is written. One that
    // comes later changes nothing by itself.
    bench.done("set_skeleton", front(json!({ "expr": "axle_h" })));
    assert!(as_made(&bench) && !bench.has("steering_rise"));
    assert!(listed(&bench.done("set_steering", rack())));
    assert_eq!(
        source(&bench, "steering_rise").as_deref(),
        Some("-axle_h + 47 mm")
    );
    let stands = |bench: &Bench, rise: f64, arm: f64| {
        near(bench.value("steering_rise"), rise, 1e-9);
        near(bench.point("steering_arm_left")[2], arm, 1e-9);
        near(bench.point("steering_arm_right")[2], arm, 1e-9);
        assert!(as_made(bench));
    };
    stands(&bench, -3.0, 47.0);
    // It follows the rack and the axle, also as numbers.
    up(&mut bench, 52.0);
    stands(&bench, 2.0, 52.0);
    bench.parameter("axle_h", "51 mm");
    stands(&bench, 1.0, 52.0);
    bench.done("set_skeleton", front(json!(49)));
    stands(&bench, 3.0, 52.0);
    // Another axis there could be the axle too, so the one it has stays.
    let other = line("roll_bar", "Y", json!([189.5, 0, 80]));
    bench.done("set_skeleton", other);
    stands(&bench, 3.0, 52.0);
    bench.done("set_steering", patched(rack(), json!({ "lock_deg": 25 })));
    stands(&bench, 3.0, 52.0);
    bench.done("set_skeleton", json!({ "name": "roll_bar" }));
    // So does the height of an axle that is gone.
    bench.done("set_skeleton", json!({ "name": "front_axle" }));
    up(&mut bench, 53.0);
    stands(&bench, 4.0, 53.0);
    bench.done("set_steering", json!({ "name": "steering" }));
    assert!(!bench.has("steering_rise"));

    // A king pin that is a point is at the height of the axle, and two ball
    // joints are as far above it as below.
    for side in ["left", "right"] {
        let y = if side == "left" { 104 } else { -104 };
        let pin = json!({ "name": format!("kingpin_{side}"), "point_mm": [189.5, y, 48] });
        bench.done("set_skeleton", pin);
    }
    bench.done("set_steering", rack());
    stands(&bench, 5.0, 53.0);
    let mut bench = sprung();
    let leant = json!({ "balls": ["lower_hinge", "upper_hinge"], "caster_deg": 8 });
    bench.done("set_steering", patched(rack(), leant));
    let middle = f64::midpoint(bench.point("lower_hinge")[2], bench.point("upper_hinge")[2]);
    let arm = bench.point("rack_line")[2];
    stands(&bench, arm - middle, arm);
}

/// What the user named like a part of the steering is neither taken away nor
/// written over.
#[test]
fn what_no_steering_made_stays() {
    let mut bench = sprung();
    bench.done("set_steering", rack());
    for (name, value) in [
        ("steering_servo", "20 mm"),
        ("steering_apart", "12 mm"),
        ("steering_camber", "-1 deg"),
        ("steering_wheelbase", "379 mm"),
    ] {
        bench.parameter(name, value);
    }
    let point = json!({ "name": "steering_lower_left", "point_mm": [1, 2, 3] });
    bench.done("set_skeleton", point);
    let made = bench.done("set_steering", patched(rack(), json!({ "lock_deg": 25 })));
    let listed = made.measure["parameters"].as_array().unwrap();
    assert!(!listed.contains(&json!("steering_servo")), "{listed:?}");
    for (name, value) in [
        ("servo", 20.0),
        ("apart", 12.0),
        ("camber", -1.0),
        ("wheelbase", 379.0),
    ] {
        assert_eq!(bench.value(&format!("steering_{name}")), value);
    }
    assert_eq!(bench.point("steering_lower_left"), [1.0, 2.0, 3.0]);
    let values = bench.state().params().evaluate();
    let [steering] = steerings(bench.state(), &values).try_into().unwrap();
    assert!(steering.as_made && !steering.input.contains_key("camber_deg"));
    // A call that needs such a name says so and changes nothing.
    for (patch, name) in [
        (json!({ "horn_mm": 30 }), "steering_servo"),
        (json!({ "toe_deg": 1 }), "steering_camber"),
        (
            json!({ "at": "rocker_pin", "rod_mm": null, "apart_mm": 20 }),
            "steering_apart",
        ),
    ] {
        let (field, why) = bench.no(patch);
        assert_eq!(field, "name");
        assert!(why.contains(name) && why.contains("rename it"), "{why}");
    }
    // Neither does taking the steering away.
    bench.done("set_steering", json!({ "name": "steering" }));
    assert!(!bench.has("steering_arm") && !bench.has("steering_lock"));
    assert!(bench.has("steering_servo") && bench.has("steering_camber"));
    assert_eq!(bench.point("steering_lower_left"), [1.0, 2.0, 3.0]);
    // What the steering made goes with it, the ball joints too.
    let mut bench = sprung();
    let leant = json!({ "balls": ["lower_hinge", "upper_hinge"], "caster_deg": 8 });
    bench.done("set_steering", patched(rack(), leant));
    bench.done("set_steering", patched(rack(), json!({ "horn_mm": 30 })));
    assert!(!bench.has("steering_caster") && !bench.has("steering_toe"));
    assert!(
        bench
            .state()
            .skeleton_element("steering_upper_right")
            .is_none()
    );
    bench.done("set_steering", json!({ "name": "steering" }));
    assert!(
        bench
            .state()
            .params()
            .names()
            .all(|name| !name.starts_with("steering_"))
    );
}

/// The neutral car with suspension that a project can start from has all a
/// steering needs (F-413).
#[test]
fn the_suspension_car_gets_its_steering() {
    let mut bench = Bench::new();
    let target = {
        let catalog = acw_print::Catalog::builtin().unwrap();
        let selection = catalog.default_selection("bambu-lab-p1s").unwrap();
        serde_json::to_value(catalog.resolve(&selection).unwrap()).unwrap()
    };
    let mut state = ProjectState::new();
    state
        .apply(
            &acw_core::ChangeSet::default()
                .set_target("pla", target)
                .set_default_target(Some("pla")),
        )
        .unwrap();
    bench.0 = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(NoWorker),
        Transactions::new(state, 1),
    );
    let input = json!({ "layout": "suspension_car" });
    let agent = acw_tools::Context::user();
    let checked = bench
        .0
        .registry()
        .check(&agent, "start_layout", &input)
        .unwrap();
    let click = acw_tools::Confirmation::user_clicked(&checked);
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    let request = Request {
        tool: "start_layout",
        input: &input,
        confirmation: Some(&click),
        at: AT,
    };
    let based_on = bench.0.transactions().revision();
    assert!(
        bench
            .0
            .hand(request, "start_layout", based_on, &mut sinks)
            .ok
    );
    let made = bench.done(
        "set_steering",
        json!({
            "name": "steering",
            "kingpins": ["kingpin_front_left", "kingpin_front_right"],
            "rear": "rear_axle",
            "at": "steering_line",
            "lock_deg": 30,
            "turn_deg": 45,
            "rod_mm": { "expr": "arm_l" }
        }),
    );
    assert!(made.measure["off_deg"].as_f64().unwrap() < 1.0);
    // The rods are as long as the wishbones, and near level with them.
    near(bench.value("steering_rod"), bench.value("arm_l"), 1e-9);
    // The axis of the motor's shaft meets the rear axle, and is not named for it.
    let values = bench.state().params().evaluate();
    let shown = steerings(bench.state(), &values);
    assert_eq!(shown[0].input["rear"], "rear_axle");
}

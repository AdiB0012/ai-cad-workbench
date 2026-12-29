//! ACW-123 (F-411, F-103): the measures of a vehicle, taken from its placed
//! parts through the command path. A plate on four printed wheels, with a
//! gear on the rear axle that is turned by half a tooth.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use acw_checks::vehicle::Measure;
use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_tools::geometry::{Is, Measured, Vehicle};
use acw_tools::{
    CommandPath, CoreExecutor, Envelope, Geometry, MemoryLog, Registry, Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-29T12:00:00Z";

/// A stand-in for the worker: a circle about the origin or the car's plate,
/// drawn upwards.
#[derive(Clone, Default)]
struct Kernel {
    /// The parts whose box was asked for where they stand.
    asked: Arc<Mutex<Vec<Value>>>,
}

/// The two halves across, the height, and the volume.
fn size(request: &Value) -> ([f64; 3], f64) {
    let entity = &request["features"][0]["entities"][0];
    let high = request["features"][1]["distance_mm"].as_f64().unwrap();
    match entity["circle"]["d_mm"].as_f64() {
        Some(d) => ([d / 2.0, d / 2.0, high], 0.785 * d * d * high),
        // The plate.
        None => ([150.0, 45.0, high], 300.0 * 90.0 * high),
    }
}

/// The box round a cylinder about the axis Z of its part, once the part is
/// turned by the rows of `rotation`.
fn cylinder(rotation: &Value, d: f64, [from, to]: [f64; 2]) -> Value {
    let way: [f64; 3] = std::array::from_fn(|i| rotation[i][2].as_f64().unwrap());
    let half = way.map(|c| (to - from) / 2.0 * c.abs() + d / 2.0 * (1.0 - c * c).max(0.0).sqrt());
    let middle = way.map(|c| c * (from + to) / 2.0);
    let corner = |side: f64| -> [f64; 3] { std::array::from_fn(|i| middle[i] + side * half[i]) };
    json!({ "bbox_mm": { "min": corner(-1.0), "max": corner(1.0) } })
}

/// The bodies of a part and the components in it. Turned, all of them are
/// round here.
fn solids(request: &Value, rotation: Option<&Value>) -> Value {
    let ([x, y, z], volume) = size(request);
    let as_modeled = json!([[1, 0, 0], [0, 1, 0], [0, 0, 1]]);
    let about = |along: [f64; 2]| {
        json!({ "kind": "axis", "point": [0.0, 0.0, 0.0], "direction": [0.0, 0.0, 1.0],
                "along_mm": along })
    };
    let mut body = match rotation {
        Some(rotation) => cylinder(rotation, 2.0 * x, [0.0, z]),
        None => json!({ "bbox_mm": { "min": [-x, -y, 0.0], "max": [x, y, z] } }),
    };
    body["volume_mm3"] = json!(volume);
    body["names"] = json!({ "body.side": 1 });
    body["frames"] = json!({ "body.side": about([0.0, z]) });
    let mut found = json!({ "bodies": { "main": body }, "standard_parts": {} });
    for one in request["features"].as_array().unwrap() {
        if one["type"] == "component" {
            let tyre = &one["solid"]["body"];
            let mm = |name: &str| tyre[name].as_f64().unwrap();
            let along = [mm("from_mm"), mm("to_mm")];
            let mut made = cylinder(rotation.unwrap_or(&as_modeled), mm("d_mm"), along);
            let id = one["id"].as_str().unwrap();
            made["frames"] = json!({ format!("{id}.outer"): about(along) });
            found["standard_parts"][id] = made;
        }
    }
    found
}

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let mut built = solids(request, None);
        built["part"] = request["part"].clone();
        built["references"] = json!([]);
        let made = request["features"].as_array().unwrap().iter();
        built["features"] = made
            .map(|one| json!({ "id": one["id"], "faces_made": [] }))
            .collect();
        Ok(built)
    }

    fn query(&mut self, request: &Value) -> Result<Value, ToolError> {
        assert_eq!(request["measure"]["bought"], true);
        self.asked.lock().unwrap().push(request["part"].clone());
        Ok(solids(request, Some(&request["measure"]["at"]["rotation"])))
    }
}

fn block(part: &str, entity: Value, high: &str) -> Value {
    json!({ "schema_version": 1, "part": part, "bodies": ["main"], "aliases": {}, "features": [
        { "type": "sketch", "id": "outline", "intent": "why", "on": { "plane": "XY" },
          "entities": [entity] },
        { "type": "extrude", "id": "body", "intent": "why", "profile": "outline",
          "distance": high, "operation": "new" },
    ] })
}

fn round(part: &str, d: &str, high: &str) -> Value {
    let circle = json!({ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": d } });
    block(part, circle, high)
}

fn read<T: serde::de::DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).unwrap()
}

/// 1:10, 270 mm from axle to axle and 164 mm from wheel to wheel. The plate
/// is 5 mm above the ground.
fn car() -> ChangeSet {
    let why = Intent {
        part: None,
        feature: None,
        text: "A part of the car".into(),
        author: Author::User,
        at: AT.into(),
    };
    let axle = |x: &str| json!({ "kind": "axis", "axis": "Y", "through": [x, "0 mm", "30 mm"] });
    let plane = |z: &str| json!({ "kind": "plane", "plane": "XY", "offset": z });
    let wheel = |axle: &str, y: &str| {
        read(
            json!({ "part": "wheel", "on": { "skeleton": axle }, "anchor": { "axis": "Z" },
                     "offset": ["0 mm", y, "0 mm"] }),
        )
    };
    let plate = json!({ "id": "r", "rect": { "centre": ["0 mm", "0 mm"],
                                             "length": "300 mm", "width": "90 mm" } });
    ChangeSet::default()
        .set_scale(0.1)
        .set_parameter("wheelbase", "2700 mm / scale")
        .set_parameter("track", "164 mm")
        .set_parameter("ride_height", "5 mm")
        .add_intent("why", why)
        .set_part("wheel", round("wheel", "60 mm", "26 mm"))
        .set_part("chassis", block("chassis", plate, "3 mm"))
        .set_part("spur", round("spur", "49 mm", "6 mm"))
        .set_element("ground", read(plane("0 mm")))
        .set_element("floor", read(plane("ride_height")))
        .set_element("front_axle", read(axle("wheelbase / 2")))
        .set_element("rear_axle", read(axle("-wheelbase / 2")))
        .set_placement("front_left", wheel("front_axle", "track / 2 - 13 mm"))
        .set_placement("front_right", wheel("front_axle", "-track / 2 - 13 mm"))
        .set_placement("rear_left", wheel("rear_axle", "track / 2 - 13 mm"))
        .set_placement("rear_right", wheel("rear_axle", "-track / 2 - 13 mm"))
        .set_placement(
            "chassis",
            read(json!({ "part": "chassis", "on": { "skeleton": "floor" } })),
        )
}

fn open(change: ChangeSet) -> (CommandPath, Kernel) {
    let kernel = Kernel::default();
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(kernel.clone()),
        Transactions::new(state, 1),
    );
    assert!(
        !path.vehicle(&BTreeSet::new(), true).done(),
        "nothing is rebuilt yet"
    );
    path.shown(&["wheel", "chassis", "spur"]);
    (path, kernel)
}

fn done(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let based_on = path.transactions().revision();
    let request = Request {
        tool,
        input: &input,
        confirmation: None,
        at: AT,
    };
    let mut log = MemoryLog::default();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut log,
    };
    let envelope = path.hand(request, "edit", based_on, &mut sinks);
    path.registry().conforms(tool, &envelope).unwrap();
    assert!(envelope.ok, "{tool} {input}: {:?}", envelope.error);
    envelope
}

fn of(vehicle: &Vehicle, measure: Measure) -> &Measured {
    let mut found = vehicle.measures.iter();
    found.find(|one| one.measure == measure).unwrap()
}

fn known(vehicle: &Vehicle, measure: Measure) -> (f64, Option<f64>) {
    match &of(vehicle, measure).is {
        Is::Known { mm, off_mm, .. } => (*mm, *off_mm),
        other => panic!("{measure:?} is {other:?}"),
    }
}

fn codes(envelope: &Envelope) -> Vec<&str> {
    let warnings = envelope.warnings.iter();
    warnings.map(|warning| warning.code.as_str()).collect()
}

#[test]
fn the_measures_come_from_where_the_parts_stand() {
    let (mut path, _) = open(car());
    let vehicle = path.vehicle(&BTreeSet::new(), false);
    assert!(vehicle.done() && vehicle.left_out.is_empty());
    assert_eq!(known(&vehicle, Measure::Wheelbase), (270.0, None));
    assert_eq!(known(&vehicle, Measure::FrontTrack), (164.0, None));
    assert_eq!(known(&vehicle, Measure::RearTrack), (164.0, None));
    assert_eq!(known(&vehicle, Measure::GroundClearance), (5.0, None));
    let clears = of(&vehicle, Measure::GroundClearance);
    assert_eq!(clears.parameter, "ride_height");
    assert_eq!(
        json!(clears),
        json!({ "measure": "ground_clearance", "parameter": "ride_height", "limit_mm": 5.0,
                "state": "known", "mm": 5.0, "off_mm": null, "places": ["chassis"],
                "item": null })
    );
}

/// The ticket: a chassis lowered below the ground clearance is found, with
/// how much is missing.
#[test]
fn a_chassis_that_is_lowered_is_found_with_what_is_missing() {
    let (mut path, _) = open(car());
    let lower = |mm: f64| {
        json!({ "part": "chassis", "place": "chassis", "on": { "skeleton": "floor" },
                "offset_mm": [0, 0, mm] })
    };
    let low = done(&mut path, "place_part", lower(-1.8));
    assert_eq!(codes(&low), ["VEHICLE_SIZE"]);
    assert_eq!(
        low.warnings[0].message.as_deref(),
        Some(
            "the ground clearance is 3.2 mm, 1.8 mm less than the 5 mm of the parameter \
             ride_height: chassis reaches lowest"
        )
    );
    let vehicle = path.vehicle(&BTreeSet::new(), false);
    assert_eq!(known(&vehicle, Measure::GroundClearance), (3.2, Some(-1.8)));
    // Told once: a change that leaves it as it is says nothing.
    let other = json!({ "name": "note", "value": "4 mm" });
    assert!(codes(&done(&mut path, "set_parameter", other)).is_empty());
    // As does one with another height and the same 1.8 mm missing.
    let higher = json!({ "name": "ride_height", "value": "6 mm" });
    assert!(codes(&done(&mut path, "set_parameter", higher)).is_empty());
    let vehicle = path.vehicle(&BTreeSet::new(), false);
    assert_eq!(known(&vehicle, Measure::GroundClearance), (4.2, Some(-1.8)));
    let worse = done(&mut path, "place_part", lower(-2.0));
    assert_eq!(codes(&worse), ["VEHICLE_SIZE"]);
    let back = json!({ "name": "ride_height", "value": "5 mm" });
    done(&mut path, "set_parameter", back);
    // Higher is no fault.
    assert!(codes(&done(&mut path, "place_part", lower(2.0))).is_empty());
    let vehicle = path.vehicle(&BTreeSet::new(), false);
    assert_eq!(known(&vehicle, Measure::GroundClearance), (7.0, None));
}

#[test]
fn an_axle_that_is_moved_and_a_wheel_that_stands_wrong_are_found() {
    let (mut path, _) = open(car());
    let axle = json!({ "name": "front_axle", "axis": { "axis": "Y",
                       "through_mm": [{ "expr": "wheelbase / 2 + 6 mm" }, 0, 30] } });
    let moved = done(&mut path, "set_skeleton", axle);
    assert_eq!(codes(&moved), ["VEHICLE_SIZE"]);
    assert_eq!(moved.warnings[0].reference.as_deref(), Some("wheelbase"));
    let vehicle = path.vehicle(&BTreeSet::new(), false);
    assert_eq!(known(&vehicle, Measure::Wheelbase), (276.0, Some(6.0)));

    // Its origin is at its end, not in its middle.
    let wheel = json!({ "part": "wheel", "place": "front_left", "on": { "skeleton": "front_axle" },
                        "anchor": { "axis": "Z" }, "offset_mm": [0, 82, 0] });
    assert_eq!(
        codes(&done(&mut path, "place_part", wheel)),
        ["VEHICLE_SIZE"]
    );
    let vehicle = path.vehicle(&BTreeSet::new(), false);
    assert_eq!(known(&vehicle, Measure::FrontTrack), (177.0, Some(13.0)));
    assert_eq!(known(&vehicle, Measure::RearTrack), (164.0, None));
}

/// F-103: from 1:10 to 1:8 the axles move apart with the parameter that
/// follows the scale, and the check holds for the new size.
#[test]
fn a_new_scale_moves_the_axles_and_their_limit() {
    let (mut path, _) = open(car());
    done(&mut path, "set_scale", json!({ "one_to": 8 }));
    let vehicle = path.vehicle(&BTreeSet::new(), false);
    assert_eq!(known(&vehicle, Measure::Wheelbase), (337.5, None));
    assert_eq!(of(&vehicle, Measure::Wheelbase).limit_mm, 337.5);
    assert_eq!(known(&vehicle, Measure::FrontTrack), (164.0, None));
}

/// The gear leaves 5.5 mm to the ground, but the box round it, turned by 2
/// degrees, only 4.7. The worker says how low it really is, once.
#[test]
fn a_part_that_leans_is_measured_where_it_stands() {
    let (mut path, kernel) = open(car());
    let gear = |x: f64| {
        json!({ "part": "spur", "place": "spur", "on": { "skeleton": "rear_axle" },
                "anchor": { "axis": "Z" }, "turn_deg": [0, 2, 0], "offset_mm": [x, 0, 0] })
    };
    assert!(codes(&done(&mut path, "place_part", gear(0.0))).is_empty());
    assert_eq!(*kernel.asked.lock().unwrap(), ["spur"]);
    let vehicle = path.vehicle(&BTreeSet::new(), false);
    assert_eq!(known(&vehicle, Measure::GroundClearance), (5.0, None));
    // Moved along, it is turned as before.
    done(&mut path, "place_part", gear(1.0));
    assert_eq!(kernel.asked.lock().unwrap().len(), 1);
}

/// Steered, leaning or turned about its own axis, a wheel stays a wheel, and
/// what is lowest is the plate.
#[test]
fn a_wheel_that_is_steered_or_leans_is_not_the_lowest_point() {
    for turn in [[0, 0, 12], [4, 0, 0], [0, 33, 0], [3, 20, 25]] {
        let (mut path, _) = open(car());
        let wheel = json!({ "part": "wheel", "place": "front_left", "on": { "skeleton": "front_axle" },
                            "anchor": { "axis": "Z" }, "turn_deg": turn,
                            "offset_mm": [0, { "expr": "track / 2 - 13 mm" }, 0] });
        let turned = done(&mut path, "place_part", wheel);
        let clearance = known(
            &path.vehicle(&BTreeSet::new(), false),
            Measure::GroundClearance,
        );
        assert_eq!(clearance, (5.0, None), "{turn:?}");
        let warned = turned
            .warnings
            .iter()
            .filter_map(|w| w.reference.as_deref());
        assert!(warned.into_iter().all(|limit| limit != "ride_height"));
    }
}

/// A corner of the car: a small bracket with a bought wheel on it. The wheel
/// counts as one that stands by itself, and the bracket lies in it.
#[test]
fn a_wheel_that_was_bought_into_a_part_is_a_wheel() {
    let bracket = json!({ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "20 mm" } });
    // The axis Z of the corner points along Y, so its tyre starts there.
    let corner = |axle: &str, side: f64| {
        read(
            json!({ "part": "corner", "on": { "skeleton": axle }, "anchor": { "axis": "Z" },
                     "offset": ["0 mm", format!("{} mm", side * 82.0 - 21.0), "0 mm"] }),
        )
    };
    let axle =
        |x: &str| read(json!({ "kind": "axis", "axis": "Y", "through": [x, "0 mm", "50 mm"] }));
    let change = car()
        .set_part("corner", block("corner", bracket, "8 mm"))
        .set_parameter("ride_height", "9 mm")
        .set_element("front_axle", axle("wheelbase / 2"))
        .set_element("rear_axle", axle("-wheelbase / 2"))
        .set_placement("front_left", corner("front_axle", 1.0))
        .set_placement("front_right", corner("front_axle", -1.0))
        .set_placement("rear_left", corner("rear_axle", 1.0))
        .set_placement("rear_right", corner("rear_axle", -1.0));
    let (mut path, kernel) = open(change);
    let wheel = json!({ "part": "corner", "id": "tyre", "component": "arrma-dboots-hoons-42-100",
                        "on": { "plane": "XY" }, "intent": "It rolls" });
    done(&mut path, "add_component", wheel);
    let vehicle = path.vehicle(&BTreeSet::new(), false);
    assert!(vehicle.left_out.is_empty());
    assert_eq!(known(&vehicle, Measure::Wheelbase), (270.0, None));
    assert_eq!(known(&vehicle, Measure::FrontTrack), (164.0, None));
    assert_eq!(known(&vehicle, Measure::RearTrack), (164.0, None));
    assert_eq!(known(&vehicle, Measure::GroundClearance), (9.0, None));
    assert_eq!(kernel.asked.lock().unwrap().len(), 0);

    // With a camber of 3 degrees the corner leans, and its tyre is still none
    // of what hangs low.
    let leans = json!({ "part": "corner", "place": "front_left", "on": { "skeleton": "front_axle" },
                        "anchor": { "axis": "Z" }, "turn_deg": [3, 0, 0], "offset_mm": [0, 61, 0] });
    done(&mut path, "place_part", leans);
    let vehicle = path.vehicle(&BTreeSet::new(), true);
    assert_eq!(known(&vehicle, Measure::GroundClearance), (9.0, None));
}

#[test]
fn a_window_asks_the_worker_beside_the_model() {
    let gear = json!({ "part": "spur", "on": { "skeleton": "rear_axle" },
                       "anchor": { "axis": "Z" }, "turn": ["0 deg", "2 deg", "0 deg"] });
    let (mut path, kernel) = open(car().set_placement("spur", read(gear)));
    let open = path.vehicle(&BTreeSet::new(), false);
    assert_eq!(of(&open, Measure::GroundClearance).is, Is::Checking);
    assert_eq!(known(&open, Measure::Wheelbase), (270.0, None));
    let question = path.vehicle_question(&BTreeSet::new()).unwrap();
    assert!(path.still_asked(&question));
    let answer = kernel.clone().query(question.call());
    path.answered(&question, answer).unwrap();
    assert!(!path.still_asked(&question));
    assert_eq!(path.vehicle_question(&BTreeSet::new()), None);
    assert!(path.vehicle(&BTreeSet::new(), false).done());
}

#[test]
fn what_is_not_there_yet_is_said_and_no_vehicle_has_no_measures() {
    let (mut path, _) = open(car());
    for place in ["front_left", "front_right"] {
        done(
            &mut path,
            "place_part",
            json!({ "part": "wheel", "place": place }),
        );
    }
    let vehicle = path.vehicle(&BTreeSet::new(), false);
    assert_eq!(of(&vehicle, Measure::Wheelbase).is, Is::NoWheels);
    assert_eq!(of(&vehicle, Measure::FrontTrack).is, Is::NoWheels);
    assert_eq!(known(&vehicle, Measure::RearTrack), (164.0, None));

    let mut empty = ProjectState::new();
    let lamp = ChangeSet::default().set_parameter("shade_d", "120 mm");
    empty.apply(&lamp).unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Kernel::default()),
        Transactions::new(empty, 1),
    );
    assert_eq!(path.vehicle(&BTreeSet::new(), true), Vehicle::default());
}

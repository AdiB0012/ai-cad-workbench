//! ACW-167 (F-406): what a car weighs, how it rests on its axles, and how long
//! its cables are, taken from its placed parts through the command path. Every
//! number is worked out by hand beside it.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_print::Catalog;
use acw_rules::component::Component;
use acw_tools::geometry::{AxleLoads, Balance, NoWeight, Shown};
use acw_tools::{
    CommandPath, Confirmation, Context, CoreExecutor, Envelope, Geometry, MemoryLog, Registry,
    Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-30T12:00:00Z";
const BATTERY: &str = "gens-ace-redline-2s-5000";
const ESC: &str = "hobbywing-quicrun-wp-1060";
const RECEIVER: &str = "flysky-fs-ia6b";

/// PLA, in g/mm³.
const PLA: f64 = 1.24e-3;
/// An M3 of 10 mm with a socket head, in g: a head of 5.5 by 3 mm less its
/// socket, and a thread counted at its pitch diameter, of steel.
const SCREW: f64 = 0.952;

/// A stand-in for the worker: a body of so much plastic that is all wall.
struct Scale;

/// A body of `volume` with its middle at `centre`. So thin that its walls
/// fill it: then its mass is its volume times the density.
fn body(volume: f64, centre: [f64; 3], half: [f64; 3]) -> Value {
    let corner = |side: f64| -> [f64; 3] { std::array::from_fn(|i| centre[i] + side * half[i]) };
    json!({
        "volume_mm3": volume, "area_mm2": 100.0 * volume,
        "bbox_mm": { "min": corner(-1.0), "max": corner(1.0) },
        "solids": 1, "faces": 6, "edges": 12, "centre_mm": centre,
        "inertia_mm5": [1.0, 1.0, 1.0, 0.0, 0.0, 0.0],
        "area_centre_mm": centre, "area_inertia_mm4": [1.0, 1.0, 1.0, 0.0, 0.0, 0.0],
        "names": {}, "frames": {},
    })
}

/// The box about `centre` that lies as its component comes, with the faces
/// the kernel names.
fn boxed(id: &str, [long, wide, high]: [f64; 3], [x, y, z]: [f64; 3]) -> Value {
    let plane = |point: [f64; 3], direction: [f64; 3]| json!({ "kind": "plane", "point": point, "direction": direction });
    json!({
        "volume_mm3": long * wide * high, "centre_mm": [x, y, z],
        "bbox_mm": { "min": [x - long / 2.0, y - wide / 2.0, z - high / 2.0],
                     "max": [x + long / 2.0, y + wide / 2.0, z + high / 2.0] },
        "names": {},
        "frames": {
            format!("{id}.top"): plane([x, y, z + high / 2.0], [0.0, 0.0, 1.0]),
            format!("{id}.seat"): plane([x, y, z - high / 2.0], [0.0, 0.0, -1.0]),
            format!("{id}.side[east]"): plane([x + long / 2.0, y, z], [1.0, 0.0, 0.0]),
            format!("{id}.side[north]"): plane([x, y + wide / 2.0, z], [0.0, 1.0, 0.0]),
        },
    })
}

impl Geometry for Scale {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let mut bodies = json!({});
        let mut bought = json!({});
        match request["part"].as_str().unwrap() {
            "wheel" => {
                let mut wheel = body(10_000.0, [0.0, 0.0, 13.0], [30.0, 30.0, 13.0]);
                wheel["names"] = json!({ "tyre.side": 1 });
                wheel["frames"] = json!({ "tyre.side": { "kind": "axis", "along_mm": [0.0, 26.0],
                    "point": [0.0, 0.0, 0.0], "direction": [0.0, 0.0, 1.0] } });
                bodies["main"] = wheel;
            }
            "chassis" => {
                bodies["main"] = body(27_000.0, [0.0, 0.0, 1.5], [150.0, 45.0, 1.5]);
                bought["esc"] = boxed("esc", [36.5, 32.0, 18.0], [-60.0, 20.0, 12.0]);
                bought["receiver"] = boxed("receiver", [47.0, 26.2, 15.0], [60.0, 0.0, 10.5]);
                bought["bolts"] = json!({ "volume_mm3": 480.0, "centre_mm": [100.0, 0.0, 2.0],
                    "bbox_mm": { "min": [90.0, -20.0, -7.0], "max": [110.0, 20.0, 6.0] },
                    "names": {}, "frames": {} });
            }
            "spoiler" => bodies["main"] = body(5_000.0, [0.0; 3], [60.0, 10.0, 1.0]),
            BATTERY_PART => {
                bought["battery"] = boxed("battery", [139.0, 47.0, 18.5], [0.0, 0.0, 9.25])
            }
            other => panic!("no part {other} expected"),
        }
        let made = request["features"].as_array().unwrap().iter();
        let features: Vec<Value> = made
            .map(|one| json!({ "id": one["id"], "faces_made": [] }))
            .collect();
        Ok(
            json!({ "part": request["part"], "bodies": bodies, "standard_parts": bought,
                   "references": [], "features": features }),
        )
    }
}

const BATTERY_PART: &str = "battery";

fn read<T: serde::de::DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).unwrap()
}

fn spec(id: &str) -> Component {
    acw_rules::component::builtin_component(id)
        .unwrap()
        .unwrap()
}

fn part(id: &str, more: &[Value]) -> Value {
    let circle = json!({ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "60 mm" } });
    let mut features = vec![
        json!({ "type": "sketch", "id": "outline", "intent": "why", "on": { "plane": "XY" },
                "entities": [circle] }),
        json!({ "type": "extrude", "id": "tyre", "intent": "why", "profile": "outline",
                "distance": "26 mm", "operation": "new" }),
    ];
    features.extend_from_slice(more);
    json!({ "schema_version": 1, "part": id, "bodies": ["main"], "aliases": {},
            "features": features })
}

/// 270 mm from axle to axle, the ground at 0 and a floor 5 mm above it. A
/// battery of 224 g stands 20 mm behind the middle.
fn car() -> ChangeSet {
    let why = Intent {
        part: None,
        feature: None,
        text: "A part of the car".into(),
        author: Author::User,
        at: AT.into(),
    };
    let target = {
        let catalog = Catalog::builtin().unwrap();
        let mut selection = catalog.default_selection("bambu-lab-p1s").unwrap();
        selection.material = "pla".into();
        catalog.resolve(&selection).unwrap()
    };
    let mut nameless = spec(RECEIVER);
    nameless.mass = None;
    let axle = |x: &str| json!({ "kind": "axis", "axis": "Y", "through": [x, "0 mm", "30 mm"] });
    let plane = |z: &str| json!({ "kind": "plane", "plane": "XY", "offset": z });
    let wheel = |axle: &str, y: &str| {
        read(
            json!({ "part": "wheel", "on": { "skeleton": axle }, "anchor": { "axis": "Z" },
                     "offset": ["0 mm", y, "0 mm"] }),
        )
    };
    let held = |id: &str, component: &str| {
        json!({ "type": "component", "id": id, "intent": "why", "component": component,
                "on": { "plane": "XY" } })
    };
    let at = |n: i32| json!({ "id": format!("p{n}"), "at": [format!("{} mm", 10 * n), "0 mm"] });
    let bolts = json!({ "type": "standard_part", "id": "bolts", "intent": "why",
                        "on": { "plane": "XY" }, "at": [at(0), at(1), at(2), at(3)],
                        "kind": "screw", "size": "M3", "length": "10 mm" });
    let more = [held("esc", ESC), held("receiver", RECEIVER), bolts];
    let floor = |part: &str, x: &str| {
        read(json!({ "part": part, "on": { "skeleton": "floor" }, "offset": [x, "0 mm", "0 mm"] }))
    };
    let mut change = ChangeSet::default();
    for id in [BATTERY, ESC] {
        change = change.set_component(id, serde_json::to_value(spec(id)).unwrap());
    }
    let name = target.name();
    change
        .set_component(RECEIVER, serde_json::to_value(&nameless).unwrap())
        .set_target(&name, serde_json::to_value(&target).unwrap())
        .set_default_target(Some(&name))
        .set_parameter("wheelbase", "270 mm")
        .add_intent("why", why)
        .set_part("wheel", part("wheel", &[]))
        .set_part("chassis", part("chassis", &more))
        .set_part(
            BATTERY_PART,
            acw_core::carried::graph(BATTERY_PART, BATTERY, "why"),
        )
        .set_element("ground", read(plane("0 mm")))
        .set_element("floor", read(plane("5 mm")))
        .set_element("front_axle", read(axle("wheelbase / 2")))
        .set_element("rear_axle", read(axle("-wheelbase / 2")))
        .set_placement("front_left", wheel("front_axle", "69 mm"))
        .set_placement("front_right", wheel("front_axle", "-95 mm"))
        .set_placement("rear_left", wheel("rear_axle", "69 mm"))
        .set_placement("rear_right", wheel("rear_axle", "-95 mm"))
        .set_placement("chassis", floor("chassis", "0 mm"))
        .set_placement("battery", floor(BATTERY_PART, "-20 mm"))
}

fn open(change: ChangeSet) -> CommandPath {
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Scale),
        Transactions::new(state, 8),
    );
    assert!(balance(&mut path).waits, "nothing is rebuilt yet");
    let state = path.transactions().state();
    let there = ["wheel", "chassis", BATTERY_PART, "spoiler"].into_iter();
    let parts: Vec<&str> = there.filter(|part| state.part(part).is_some()).collect();
    path.shown(&parts);
    path
}

fn balance(path: &mut CommandPath) -> Balance {
    path.balance(&BTreeSet::new())
}

fn hand(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let based_on = path.transactions().revision();
    let checked = path.registry().check(&Context::user(), tool, &input);
    let click = checked.ok().map(|call| Confirmation::user_clicked(&call));
    let request = Request {
        tool,
        input: &input,
        confirmation: click.as_ref(),
        at: AT,
    };
    let mut log = MemoryLog::default();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut log,
    };
    let envelope = path.hand(request, "edit", based_on, &mut sinks);
    path.registry().conforms(tool, &envelope).unwrap();
    envelope
}

fn done(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let envelope = hand(path, tool, input.clone());
    assert!(envelope.ok, "{tool} {input}: {:?}", envelope.error);
    envelope
}

fn near(value: f64, by_hand: f64, off: f64) {
    assert!((value - by_hand).abs() <= off, "{value}, by hand {by_hand}");
}

fn front_pct(balance: &Balance) -> f64 {
    match balance.axles {
        AxleLoads::Two { split, .. } => split.unwrap().front_pct,
        other => panic!("{other:?}"),
    }
}

/// The ticket: mass and split of a test car match the sum worked out by hand,
/// and a component without a weight is named.
#[test]
fn mass_and_split_match_the_sum_worked_out_by_hand() {
    let mut path = open(car());
    let found = balance(&mut path);
    assert!(found.placed && !found.waits);

    let wheel = 10_000.0 * PLA; // 12.4 g
    let chassis = 27_000.0 * PLA; // 33.48 g
    let bolts = 4.0 * SCREW; // 3.8 g
    let whole = 4.0 * wheel + chassis + 39.0 + 224.0 + bolts; // 349.9 g
    let all = found.all.unwrap();
    near(all.mass_g, whole, 0.02);
    near(found.printed.mass_g, 4.0 * wheel + chassis, 0.001);
    assert_eq!(found.printed.count, 5);
    near(found.components.mass_g, 39.0 + 224.0, 1e-9);
    assert_eq!(found.components.count, 2);
    near(found.standard.mass_g, bolts, 0.02);
    assert_eq!(found.standard.count, 4);

    // Moments about the rear axle, at x = -135 mm.
    let moments =
        2.0 * wheel * 270.0 + chassis * 135.0 + 39.0 * 75.0 + bolts * 235.0 + 224.0 * 115.0;
    let ahead = moments / whole; // 116.6 mm
    near(front_pct(&found), 100.0 * ahead / 270.0, 0.01); // 43.2 %
    let AxleLoads::Two {
        split: Some(split),
        centre: Some(centre),
        from_wheels: true,
        rear_at_mm: [-135.0, 0.0, 0.0],
        front_at_mm: [135.0, 0.0, 0.0],
        ..
    } = found.axles
    else {
        panic!("{:?}", found.axles);
    };
    near(split.front_g + split.rear_g, whole, 0.02);
    near(centre.ahead_mm, ahead, 0.02);
    // The speed controller lies 20 mm left of the middle, all else on it.
    near(centre.left_mm, 39.0 * 20.0 / whole, 0.01);
    let heights =
        4.0 * wheel * 30.0 + chassis * 6.5 + 39.0 * 17.0 + bolts * 7.0 + 224.0 * (5.0 + 18.5 / 2.0);
    near(centre.above_mm, heights / whole, 0.02);

    let missing: Vec<_> = (found.missing.iter())
        .map(|one| (one.why, one.part.as_deref().unwrap(), one.count))
        .collect();
    assert_eq!(missing, [(NoWeight::Unknown, "chassis", 1)]);
    let item = found.missing[0].item.as_ref().unwrap();
    assert_eq!(item.component.as_ref().unwrap().id, RECEIVER);
}

/// What the app tells the assistant, in the words of the tool.
#[test]
fn the_assistant_reads_the_same_numbers() {
    let mut path = open(car());
    let mut log = MemoryLog::default();
    let request = Request {
        tool: "check_balance",
        input: &json!({}),
        confirmation: None,
        at: AT,
    };
    let envelope = path.read(request, &mut log);
    path.registry()
        .conforms("check_balance", &envelope)
        .unwrap();
    let measure = envelope.measure;
    assert_eq!(measure["complete"], false);
    near(measure["mass_g"].as_f64().unwrap(), 349.9, 0.051);
    near(measure["axles"]["front_pct"].as_f64().unwrap(), 43.2, 0.051);
    let missing = &measure["not_counted"][0];
    assert_eq!(missing["why"], "unknown");
    assert!(
        missing["item"].as_str().unwrap().contains("FS-iA6B"),
        "{missing}"
    );

    let mut empty = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Scale),
        Transactions::new(ProjectState::new(), 1),
    );
    let refused = empty.read(request, &mut log);
    assert!(refused.error.unwrap().message.contains("place_part"));
}

/// Each way something can be left out of the sum has its name.
#[test]
fn what_is_not_in_the_sum_is_named() {
    let hole = json!({ "type": "hole", "id": "lid", "intent": "why", "on": { "face": "tyre.end" },
                       "kind": "heat_insert", "size": "M3", "at": [{ "id": "a", "at": ["0 mm", "0 mm"] }] });
    let change = car()
        .set_part("spoiler", part("spoiler", &[]))
        .set_part("wheel", part("wheel", &[hole]));
    let mut path = open(change);
    let found = balance(&mut path);
    let named: Vec<_> = (found.missing.iter())
        .map(|one| {
            let kind = one.item.as_ref().map(|item| item.kind);
            (one.why, one.part.as_deref(), kind, one.count)
        })
        .collect();
    assert_eq!(
        named,
        [
            (NoWeight::Unknown, Some("chassis"), Some("component"), 1),
            (NoWeight::Nowhere, Some("spoiler"), None, 1),
            // One in each of the four wheels.
            (NoWeight::NotDrawn, None, Some("heat_insert"), 4),
        ]
    );
    assert!(found.missing[2].mass_g.is_some_and(|g| g > 0.5 && g < 3.0));
    // Without a printer and material nobody knows what the plastic weighs.
    let mut path = open(car().set_default_target(None));
    let found = balance(&mut path);
    let plastic: Vec<_> = (found.missing.iter())
        .filter(|one| one.why == NoWeight::NoTarget)
        .map(|one| (one.part.as_deref().unwrap(), one.count))
        .collect();
    assert_eq!(plastic, [("chassis", 1), ("wheel", 4)]);
    near(found.all.unwrap().mass_g, 263.0 + 4.0 * SCREW, 0.02);
}

/// F-404: nobody knows what a part weighs that is bought, so it is named and
/// not taken for plastic.
#[test]
fn a_bought_part_is_no_plastic() {
    let mut path = open(car());
    let before = balance(&mut path);
    done(
        &mut path,
        "set_target",
        json!({ "part": "chassis", "bought": true }),
    );
    let found = balance(&mut path);
    let named: Vec<_> = found
        .missing
        .iter()
        .map(|one| (one.why, one.item.as_ref().map(acw_core::gist::Item::key)))
        .collect();
    let of_the_car: Vec<_> = before
        .missing
        .iter()
        .map(|one| (one.why, one.item.as_ref().map(acw_core::gist::Item::key)))
        .collect();
    // Beside what was unknown before, the chassis is named, once.
    assert_eq!(
        named,
        [vec![(NoWeight::Unknown, None)], of_the_car].concat()
    );
}

/// 224 g of 349.9 g on 270 mm: 10 mm ahead bring 2.37 points.
#[test]
fn a_battery_that_is_pushed_changes_the_split() {
    let mut path = open(car().set_parameter("front_weight_pct", "50"));
    let before = balance(&mut path);
    let battery = &before.batteries[0];
    assert!(battery.moves);
    let points = 100.0 * 224.0 / 349.9 * 10.0 / 270.0;
    near(battery.points_per_10_mm.unwrap(), points, 0.01);
    assert_eq!(before.wanted_pct, Some(50.0));
    near(before.off_points.unwrap(), front_pct(&before) - 50.0, 1e-9);
    // 6.8 points are missing.
    let way = battery.to_wanted_mm.unwrap();
    near(way, (50.0 - front_pct(&before)) / points * 10.0, 0.05);

    // Seen before it is kept, as while it is dragged.
    let push = |mm: f64| json!({ "place": "battery", "by_mm": [mm, 0.0, 0.0] });
    let input = push(10.0);
    let asked = [Request {
        tool: "nudge_part",
        input: &input,
        confirmation: None,
        at: AT,
    }];
    let based_on = path.transactions().revision();
    let (answers, after) = path.preview_all(&asked, based_on);
    assert!(answers[0].ok, "{:?}", answers[0].error);
    let pushed = path.balance_of(&after.unwrap().model, &BTreeSet::new());
    near(front_pct(&pushed) - front_pct(&before), points, 0.01);
    assert_eq!(balance(&mut path), before, "nothing is kept yet");

    let kept = done(&mut path, "nudge_part", push(way));
    assert_eq!(kept.measure["part"], "battery");
    let after = balance(&mut path);
    near(front_pct(&after), 50.0, 0.001);
    assert_eq!(after.off_points, None);
}

/// A front share that no place between the axles gives is not promised.
#[test]
fn a_battery_stays_between_the_axles() {
    let mut path = open(car().set_parameter("front_weight_pct", "95"));
    let found = balance(&mut path);
    assert!(found.off_points.is_some());
    assert_eq!(found.batteries[0].to_wanted_mm, None);
}

#[test]
fn what_a_place_follows_it_follows_after_a_push_too() {
    let mut path = open(car());
    let place = json!({ "part": "battery", "place": "battery", "on": { "skeleton": "floor" },
                        "offset_mm": [{ "expr": "-wheelbase / 10" }, 0, 0] });
    done(&mut path, "place_part", place);
    for _ in 0..2 {
        let input = json!({ "place": "battery", "by_mm": [2.5, 0.0, 0.0] });
        done(&mut path, "nudge_part", input);
    }
    let kept = path.transactions().state().placement("battery").unwrap();
    assert_eq!(kept.offset.as_ref().unwrap()[0], "-wheelbase / 10 + 5 mm");

    for (input, field) in [
        (
            json!({ "place": "gone", "by_mm": [1.0, 0.0, 0.0] }),
            "place",
        ),
        (
            json!({ "place": "battery", "by_mm": [0.0, 0.0, 0.0] }),
            "by_mm",
        ),
        (
            json!({ "place": "battery", "by_mm": [0.0, 9e9, 0.0] }),
            "by_mm[1]",
        ),
    ] {
        let refused = hand(&mut path, "nudge_part", input).error.unwrap();
        assert_eq!(refused.field.as_deref(), Some(field), "{}", refused.message);
    }
}

fn cable(from: Value, to: Value) -> Value {
    json!({ "name": "power", "from": from, "to": to })
}

/// From the middle of the battery to the middle of the speed controller, since
/// neither spec says where a cable leaves: 40 mm ahead, 20 mm aside, 2.75 mm
/// up.
#[test]
fn a_cable_is_as_long_as_its_way_and_a_margin() {
    let mut path = open(car());
    let battery = json!({ "place": "battery" });
    let esc = json!({ "place": "chassis", "item": "esc" });
    done(&mut path, "set_cable", cable(battery.clone(), esc.clone()));
    let found = balance(&mut path);
    let ends: Vec<_> = (found.ends.iter())
        .map(|end| (end.place.as_str(), end.item.as_deref()))
        .collect();
    assert_eq!(
        ends,
        [
            ("battery", None),
            ("chassis", Some("esc")),
            ("chassis", Some("receiver"))
        ]
    );
    let run = found.cables[0].run.clone().unwrap();
    near(run.way_mm, 40.0 + 20.0 + (17.0 - 14.25), 1e-6);
    // 62.75 mm and 10 % are 69.03 mm.
    assert_eq!(run.cut_mm, 70.0);
    assert!(!run.plugs_known);

    // It gets shorter with the battery that comes nearer.
    let input = json!({ "place": "battery", "by_mm": [-30.0, 0.0, 0.0] });
    done(&mut path, "nudge_part", input);
    let run = balance(&mut path).cables[0].run.clone().unwrap();
    near(run.way_mm, 10.0 + 20.0 + 2.75, 1e-6);

    let mut generous = cable(battery.clone(), esc.clone());
    generous["margin_pct"] = json!(50);
    let set = done(&mut path, "set_cable", generous);
    assert_eq!(set.measure["margin_pct"], 50.0);
    assert_eq!(
        balance(&mut path).cables[0].run.as_ref().unwrap().cut_mm,
        50.0
    );

    // The battery goes, and the cable says that it ends nowhere.
    let leave = json!({ "part": "battery", "place": "battery" });
    done(&mut path, "place_part", leave);
    let found = balance(&mut path);
    assert_eq!(found.cables.len(), 1);
    assert_eq!(found.cables[0].run, None);
    done(&mut path, "set_cable", json!({ "name": "power" }));
    assert!(balance(&mut path).cables.is_empty());
}

#[test]
fn a_cable_needs_two_components() {
    let mut path = open(car());
    let battery = json!({ "place": "battery" });
    for (input, field) in [
        (
            cable(battery.clone(), json!({ "place": "gone" })),
            "to.place",
        ),
        (
            cable(battery.clone(), json!({ "place": "chassis" })),
            "to.item",
        ),
        (
            cable(
                battery.clone(),
                json!({ "place": "chassis", "item": "bolts" }),
            ),
            "to.item",
        ),
        (
            cable(
                json!({ "place": "battery", "item": "battery" }),
                battery.clone(),
            ),
            "from.item",
        ),
        (cable(battery.clone(), battery.clone()), "to"),
        (json!({ "name": "power", "from": battery }), "to"),
        (json!({ "name": "power" }), "name"),
    ] {
        let refused = hand(&mut path, "set_cable", input.clone()).error.unwrap();
        assert_eq!(
            refused.field.as_deref(),
            Some(field),
            "{input}: {}",
            refused.message
        );
    }
}

/// Without wheels the axles of the skeleton say where the car rests.
#[test]
fn a_car_without_wheels_rests_on_its_skeleton() {
    let mut change = car();
    for place in ["front_left", "front_right", "rear_left", "rear_right"] {
        change = change.remove_placement(place);
    }
    let mut path = open(change);
    let found = balance(&mut path);
    assert!(matches!(
        found.axles,
        AxleLoads::Two {
            from_wheels: false,
            ..
        }
    ));
    // The wheels are parts that stand nowhere.
    assert!(found.missing.iter().any(|one| one.why == NoWeight::Nowhere));
    let bolts = 4.0 * SCREW;
    let moments = 33.48 * 135.0 + 39.0 * 75.0 + bolts * 235.0 + 224.0 * 115.0;
    let whole = 33.48 + 263.0 + bolts;
    near(front_pct(&found), 100.0 * moments / whole / 270.0, 0.01);
}

/// NF-05: what was worked out holds for the next command, and no longer than
/// what it was worked out from.
#[test]
fn the_car_is_weighed_again_once_something_it_was_weighed_from_is_gone() {
    let mut path = open(car());
    let found = balance(&mut path);
    assert_eq!(balance(&mut path), found);

    let shown = path.shown(&[]);
    let (_, chassis) = shown.iter().find(|(part, _)| part == "chassis").unwrap();
    let Shown::Request { key, .. } = chassis else {
        panic!("{chassis:?}");
    };
    path.forget_rebuild(key);
    let without = balance(&mut path);
    assert!(without.waits && without.printed.count == found.printed.count - 1);
    // A part that will have no rebuild is not waited for.
    let never = BTreeSet::from(["chassis".to_string()]);
    assert!(!path.balance(&never).waits);
    path.shown(&["chassis"]);
    assert_eq!(balance(&mut path), found);

    done(
        &mut path,
        "set_parameter",
        json!({ "name": "front_weight_pct", "value": "45", "intent": "Grip in front" }),
    );
    assert_eq!(balance(&mut path).wanted_pct, Some(45.0));
}

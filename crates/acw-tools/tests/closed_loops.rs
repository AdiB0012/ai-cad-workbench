//! ACW-242 (F-111, F-106): joints that close a loop, through the command
//! path. Two arms on pins and an upright between them, as in a suspension
//! seen from the front.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use acw_core::motion::{Asked, Moved, moved};
use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_tools::{
    CommandPath, CoreExecutor, Envelope, Geometry, MemoryLog, Registry, Request, Sinks, ToolError,
    links, poses,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-28T12:00:00Z";

/// A stand-in for the worker: holes go along Z, 6 mm deep, at their points.
struct Kernel;

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let (mut names, mut frames) = (json!({ "body.end": 1 }), json!({}));
        frames["body.end"] = json!({
            "kind": "plane", "point": [0.0, 0.0, 6.0], "direction": [0.0, 0.0, 1.0]
        });
        for feature in request["features"].as_array().unwrap() {
            for point in feature["points"].as_array().into_iter().flatten() {
                let id = feature["id"].as_str().unwrap();
                let wall = format!("{id}[{}].wall", point["id"].as_str().unwrap());
                names[&wall] = json!(1);
                frames[&wall] = json!({
                    "kind": "axis", "point": [point["at_mm"][0], point["at_mm"][1], 0.0],
                    "direction": [0.0, 0.0, 1.0], "along_mm": [0.0, 6.0]
                });
            }
        }
        Ok(
            json!({ "part": request["part"], "references": [], "bodies": { "main": {
            "volume_mm3": 1.0, "names": names, "frames": frames,
            "bbox_mm": { "min": [0.0, 0.0, 0.0], "max": [9.0, 9.0, 6.0], "size": [9.0, 9.0, 6.0] }
        } } }),
        )
    }
}

/// A bar with the holes `pin[a]` and `pin[b]`.
fn bar(part: &str, a: [&str; 2], b: [&str; 2]) -> Value {
    json!({ "schema_version": 1, "part": part, "bodies": ["main"], "aliases": {}, "features": [
        { "type": "sketch", "id": "outline", "intent": "why", "on": { "plane": "XY" },
          "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "60 mm" } }] },
        { "type": "extrude", "id": "body", "intent": "why", "profile": "outline",
          "distance": "6 mm", "operation": "new" },
        { "type": "hole", "id": "pin", "intent": "why", "on": { "face": "body.end" },
          "at": [{ "id": "a", "at": a }, { "id": "b", "at": b }], "kind": "plain",
          "diameter": "3 mm" },
    ] })
}

/// The arms are 40 and 32 mm long and their pins 30 mm apart, and so are the
/// upright's.
fn parts() -> ChangeSet {
    let read = |value: Value| serde_json::from_value(value).unwrap();
    let axis = |x: &str, y: &str| json!({ "kind": "axis", "axis": "Z", "through": [x, y, "0 mm"] });
    let on = |part: &str, element: &str| -> acw_core::Placement {
        serde_json::from_value(json!({ "part": part, "on": { "skeleton": element } })).unwrap()
    };
    let why = Intent {
        part: None,
        feature: None,
        text: "A part of the corner".into(),
        author: Author::User,
        at: AT.into(),
    };
    ChangeSet::default()
        .set_parameter("lower_arm", "40 mm")
        .set_part(
            "lower",
            bar("lower", ["0 mm", "0 mm"], ["lower_arm", "0 mm"]),
        )
        .set_part("upper", bar("upper", ["0 mm", "0 mm"], ["32 mm", "0 mm"]))
        .set_part(
            "upright",
            bar("upright", ["0 mm", "0 mm"], ["-8 mm", "30 mm"]),
        )
        .add_intent("why", why)
        .set_element("lower_pin", read(axis("0 mm", "0 mm")))
        .set_element("upper_pin", read(axis("0 mm", "30 mm")))
        .set_element("outer", read(axis("40 mm", "0 mm")))
        .set_placement("lower_l", on("lower", "lower_pin"))
        .set_placement("upper_l", on("upper", "upper_pin"))
        .set_placement("upright_l", on("upright", "outer"))
}

fn open() -> CommandPath {
    let mut state = ProjectState::new();
    state.apply(&parts()).unwrap();
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Kernel),
        Transactions::new(state, 1),
    )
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

/// The four joints; the last one closes the loop.
fn joined() -> (CommandPath, Envelope) {
    let mut path = open();
    for (name, moves, pin) in [
        ("lower_in", "lower_l", "lower_pin"),
        ("upper_in", "upper_l", "upper_pin"),
    ] {
        let joint = json!({ "name": name, "kind": "revolute", "moves": moves,
            "at": { "face": "pin[a].wall" }, "on_at": { "skeleton": pin },
            "range_deg": [-50, 50] });
        done(&mut path, "set_moving_joint", joint);
    }
    let outer = |name: &str, on: &str, pin: &str| {
        json!({ "name": name, "kind": "revolute", "moves": "upright_l", "on": on,
                "at": { "face": format!("pin[{pin}].wall") }, "on_at": { "face": "pin[b].wall" } })
    };
    let first = done(
        &mut path,
        "set_moving_joint",
        outer("lower_out", "lower_l", "a"),
    );
    assert!(first.measure.get("in_loop_with").is_none());
    let last = done(
        &mut path,
        "set_moving_joint",
        outer("upper_out", "upper_l", "b"),
    );
    (path, last)
}

fn there(path: &mut CommandPath, asked: &[Asked]) -> Moved {
    let places = path.places();
    let joints = path.joints(&places);
    let links = links(path.transactions().state(), &places, &joints);
    moved(&links, &poses(&places), asked)
}

/// Where the two ends of the upright are, and those of the arms they hang on.
fn ends(path: &mut CommandPath, asked: &[Asked], lower_arm: f64) -> [[f64; 3]; 4] {
    let there = there(path, asked);
    assert!(there.open.is_empty(), "{:?}", there.open);
    let placed = poses(&path.places());
    let at = |place: &str, x: f64, y: f64| {
        let pose = there.poses.get(place).unwrap_or(&placed[place]);
        pose.apply([x, y, 0.0])
    };
    [
        at("upright_l", 0.0, 0.0),
        at("lower_l", lower_arm, 0.0),
        at("upright_l", -8.0, 30.0),
        at("upper_l", 32.0, 0.0),
    ]
}

fn meets(a: [f64; 3], b: [f64; 3]) {
    let off = a.iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum::<f64>();
    assert!(off.sqrt() < 0.01, "{a:?} does not meet {b:?}");
}

#[test]
fn the_joint_that_closes_a_loop_says_what_it_moves_with() {
    let (mut path, last) = joined();
    assert!(last.warnings.is_empty(), "{:?}", last.warnings);
    assert_eq!(
        last.measure["in_loop_with"],
        json!(["lower_in", "lower_out", "upper_in"])
    );
    assert_eq!(last.measure["carries"], json!(["lower_l", "upper_l"]));
    // It turns all the way round by itself, and in the loop an arm stops it.
    assert!(last.measure.get("range_deg").is_none());
    let travel: [f64; 2] = serde_json::from_value(last.measure["travel_deg"].clone()).unwrap();
    assert!(travel[0] < -30.0 && travel[1] > 30.0, "{travel:?}");
    let stops = last.measure["travel_ends_at"].as_array().unwrap();
    assert!(stops.iter().all(|stop| stop == "upper_in"), "{stops:?}");

    // The upright goes up and down with both its ends on the arms, and says
    // where that ends.
    for up in [-25.0, -10.0, 0.0, 12.0, 24.0] {
        let [a, on_a, b, on_b] = ends(&mut path, &[Asked::joint("lower_in", &[up])], 40.0);
        meets(a, on_a);
        meets(b, on_b);
    }
    let far = there(&mut path, &[Asked::joint("lower_in", &[50.0])]);
    assert!(far.stopped.is_some());
    assert!((far.positions["upper_in"][0] - 50.0).abs() < 1e-3);
}

/// "A change of a wishbone's length keeps the loop closed or says why it
/// cannot."
#[test]
fn a_longer_arm_keeps_the_loop_closed_or_says_why_not() {
    let (mut path, _) = joined();
    let long = |mm: f64| json!({ "name": "lower_arm", "value": format!("{mm} mm") });
    let longer = done(&mut path, "set_parameter", long(43.0));
    assert!(longer.warnings.is_empty(), "{:?}", longer.warnings);
    let [a, on_a, b, on_b] = ends(&mut path, &[], 43.0);
    meets(a, on_a);
    meets(b, on_b);

    // The upright bridges 31 mm, and the arms' ends are further apart.
    let broken = done(&mut path, "set_parameter", long(140.0));
    let [warning] = broken.warnings.as_slice() else {
        panic!("{:?}", broken.warnings)
    };
    assert_eq!(warning.code, "JOINTS_OPEN");
    let says = warning.message.as_deref().unwrap();
    assert!(says.contains("lower_l, upper_l, upright_l"), "{says}");
    let named = warning.reference.as_deref().unwrap();
    assert!(says.contains(&format!("at {named} ")), "{says}");
    let open = there(&mut path, &[Asked::joint("lower_in", &[9.0])]);
    assert!(open.poses.is_empty());
    assert!(open.open[0].gap_mm > 10.0);

    // Another change says it again only when it changes what is missing.
    let intent = json!({ "name": "spare", "value": "3 mm" });
    assert!(done(&mut path, "set_parameter", intent).warnings.is_empty());
    let nearer = done(&mut path, "set_parameter", long(120.0));
    assert_eq!(nearer.warnings.len(), 1);
    let mended = done(&mut path, "set_parameter", long(41.0));
    assert!(mended.warnings.is_empty(), "{:?}", mended.warnings);
}

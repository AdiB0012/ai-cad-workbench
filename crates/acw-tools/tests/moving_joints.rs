//! ACW-122 (F-111, F-106, F-119): the joints that move, through the command
//! path. The front left corner of a car: an upright that steers about its
//! king pin, with a wheel that turns on it.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use acw_core::motion::{Asked, Link, moved};
use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, Pose, ProjectState, Transactions};
use acw_tools::{
    Actor, CommandPath, Confirmation, Context, CoreExecutor, Envelope, ErrorCode, Geometry,
    Jointed, MemoryLog, Placed, Registry, Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-28T10:00:00Z";

/// A stand-in for the worker. A part is a block from its extrude; a hole
/// goes along Z through the block, at its own point.
#[derive(Clone, Default)]
struct Kernel {
    rebuilds: Arc<Mutex<Vec<String>>>,
    /// Whether the next rebuilds crash.
    crashes: Arc<Mutex<bool>>,
}

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let part = request["part"].as_str().unwrap();
        self.rebuilds.lock().unwrap().push(part.to_string());
        if *self.crashes.lock().unwrap() {
            return Err(ToolError::new(ErrorCode::WorkerCrashed, "the worker died"));
        }
        let (mut names, mut frames) = (json!({}), json!({}));
        let mut height = 0.0;
        for feature in request["features"].as_array().unwrap() {
            let id = feature["id"].as_str().unwrap();
            if feature["type"] == "extrude" {
                height = feature["distance_mm"].as_f64().unwrap();
                names[format!("{id}.end")] = json!(1);
                frames[format!("{id}.end")] = json!({
                    "kind": "plane", "point": [0.0, 0.0, height], "direction": [0.0, 0.0, 1.0]
                });
            }
            for point in feature["points"].as_array().into_iter().flatten() {
                let wall = format!("{id}[{}].wall", point["id"].as_str().unwrap());
                let (x, y) = (&point["at_mm"][0], &point["at_mm"][1]);
                names[&wall] = json!(1);
                frames[&wall] = json!({
                    "kind": "axis", "point": [x, y, 0.0], "direction": [0.0, 0.0, 1.0],
                    "along_mm": [0.0, height]
                });
            }
        }
        Ok(
            json!({ "part": part, "references": [], "bodies": { "main": {
            "volume_mm3": 1.0, "names": names, "frames": frames,
            "bbox_mm": { "min": [-30.0, -30.0, 0.0], "max": [30.0, 30.0, height],
                         "size": [60.0, 60.0, height] }
        } } }),
        )
    }
}

/// A block with a hole called `hole` at 5, 0.
fn block(part: &str, hole: &str) -> Value {
    json!({ "schema_version": 1, "part": part, "bodies": ["main"], "aliases": {}, "features": [
        { "type": "sketch", "id": "outline", "intent": "why", "on": { "plane": "XY" },
          "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "60 mm" } }] },
        { "type": "extrude", "id": "body", "intent": "why", "profile": "outline",
          "distance": "20 mm", "operation": "new" },
        { "type": "hole", "id": hole, "intent": "why", "on": { "face": "body.end" },
          "at": [{ "id": "a", "at": ["5 mm", "0 mm"] }], "kind": "plain", "diameter": "8 mm" },
    ] })
}

/// The upright at the knuckle, the wheel 20 mm further out on the axle, and
/// the chassis. Nothing is joined yet.
fn corner() -> ChangeSet {
    let read = |value: Value| serde_json::from_value(value).unwrap();
    let axis = json!({ "kind": "axis", "axis": "Y", "through": ["200 mm", "0 mm", "50 mm"] });
    let point = json!({ "kind": "point", "at": ["200 mm", "70 mm", "50 mm"] });
    let plane = json!({ "kind": "plane", "plane": "XY" });
    ChangeSet::default()
        .set_parameter("lock", "30 deg")
        .set_part("chassis", block("chassis", "slot"))
        .set_part("upright", block("upright", "king_pin"))
        .set_part("wheel", block("wheel", "bore"))
        .add_intent(
            "why",
            Intent {
                part: None,
                feature: None,
                text: "A part of the car".into(),
                author: Author::User,
                at: AT.into(),
            },
        )
        .set_element("front_axle", read(axis))
        .set_element("knuckle", read(point))
        .set_element("ground", read(plane))
        .set_placement(
            "chassis",
            serde_json::from_value(json!({ "part": "chassis", "on": { "skeleton": "ground" } }))
                .unwrap(),
        )
        .set_placement(
            "upright_fl",
            serde_json::from_value(json!({ "part": "upright", "on": { "skeleton": "knuckle" } }))
                .unwrap(),
        )
        .set_placement(
            "wheel_fl",
            serde_json::from_value(json!({ "part": "wheel", "on": { "skeleton": "front_axle" },
                "anchor": { "axis": "Z" }, "offset": ["0 mm", "90 mm", "0 mm"] }))
            .unwrap(),
        )
}

fn open(change: &ChangeSet, kernel: &Kernel) -> CommandPath {
    let mut state = ProjectState::new();
    state.apply(change).unwrap();
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(kernel.clone()),
        Transactions::new(state, 1),
    )
}

fn hand(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let based_on = path.transactions().revision();
    let envelope = path.hand(
        Request {
            tool,
            input: &input,
            confirmation: None,
            at: AT,
        },
        "edit",
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    );
    path.registry().conforms(tool, &envelope).unwrap();
    envelope
}

fn done(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let envelope = hand(path, tool, input.clone());
    assert!(envelope.ok, "{tool} {input}: {:?}", envelope.error);
    assert!(envelope.warnings.is_empty(), "{:?}", envelope.warnings);
    envelope
}

fn refused(path: &mut CommandPath, tool: &str, input: Value) -> ToolError {
    let before = path.transactions().state().clone();
    let envelope = hand(path, tool, input.clone());
    let err = envelope
        .error
        .unwrap_or_else(|| panic!("{tool} {input} went through"));
    assert_eq!(path.transactions().state(), &before);
    err
}

fn steer() -> Value {
    json!({ "name": "steer_fl", "kind": "revolute", "moves": "upright_fl", "on": "chassis",
            "at": { "face": "king_pin[a].wall" },
            "range_deg": [{ "expr": "-lock" }, { "expr": "lock" }],
            "intent": "The front left wheel steers about its king pin" })
}

fn spin() -> Value {
    json!({ "name": "spin_fl", "kind": "revolute", "moves": "wheel_fl", "on": "upright_fl",
            "at": { "skeleton": "front_axle" } })
}

/// The corner with its two joints.
fn joined(kernel: &Kernel) -> CommandPath {
    let mut path = open(&corner(), kernel);
    done(&mut path, "set_moving_joint", steer());
    done(&mut path, "set_moving_joint", spin());
    path
}

/// Where the places stand with `asked` moved, as the window works it out.
fn stands(path: &mut CommandPath, asked: &[(&str, f64)]) -> (Vec<Link>, Vec<(String, Pose)>) {
    let places = path.places();
    let joints = path.joints(&places);
    let state = path.transactions().state();
    let links: Vec<Link> = joints
        .into_iter()
        .map(|(name, at)| {
            let joint = state.joint(&name).unwrap();
            let Jointed::At { axle, range } = at else {
                panic!("{name}: {at:?}")
            };
            Link {
                name,
                kind: joint.kind,
                moves: joint.moves.clone(),
                on: joint.on.clone(),
                axle,
                range,
            }
        })
        .collect();
    let placed = places
        .into_iter()
        .map(|(place, placed)| match placed {
            Placed::At(pose) => (place, pose),
            other => panic!("{place}: {other:?}"),
        })
        .collect();
    let asked: Vec<Asked> = asked
        .iter()
        .map(|(joint, to)| Asked {
            joint: (*joint).into(),
            position: vec![*to],
        })
        .collect();
    let poses = moved(&links, &placed, &asked).poses;
    (links, poses.into_iter().collect())
}

#[test]
fn an_upright_steers_about_its_king_pin_with_the_wheel_on_it() {
    let mut path = open(&corner(), &Kernel::default());
    let placed = path.transactions().state().clone();
    done(&mut path, "set_moving_joint", spin());
    let before = path.transactions().state().clone();
    let made = done(&mut path, "set_moving_joint", steer());
    // The king pin is 5 mm in front of the knuckle.
    assert_eq!(
        Value::Object(made.measure),
        json!({ "name": "steer_fl", "kind": "revolute", "point_mm": [205.0, 70.0, 60.0],
                "direction_unit": [0.0, 0.0, 1.0], "range_deg": [-30.0, 30.0],
                "carries": ["wheel_fl"] })
    );
    assert_eq!(made.affected, ["upright"]);
    assert!(made.moves.is_empty());
    let state = path.transactions().state();
    assert_eq!(
        json!(state.joint("steer_fl").unwrap()),
        json!({ "kind": "revolute", "moves": "upright_fl", "on": "chassis",
                "at": { "face": "king_pin[a].wall" }, "lowest": "-lock", "highest": "lock" })
    );
    assert!(state.intent("joint.steer_fl").is_some());

    // It swings by 30 degrees each way, and no further.
    for (asked, took) in [(30.0, 30.0), (-90.0, -30.0)] {
        let (_, poses) = stands(&mut path, &[("steer_fl", asked)]);
        let names: Vec<&str> = poses.iter().map(|(place, _)| place.as_str()).collect();
        assert_eq!(names, ["upright_fl", "wheel_fl"]);
        let (sin, cos) = f64::to_radians(took).sin_cos();
        // The wheel stands 5 mm behind the king pin and 20 mm further out.
        let want = [
            205.0 - 5.0 * cos - 20.0 * sin,
            70.0 - 5.0 * sin + 20.0 * cos,
            50.0,
        ];
        let is = poses[1].1.move_mm;
        assert!(
            is.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-9),
            "{is:?} is not {want:?}"
        );
    }
    // Looking at it changed nothing.
    let revision = path.transactions().revision();
    assert_eq!(revision, 3);

    // It goes in one step, with the record of why it was there, and comes
    // back in one.
    let with = path.transactions().state().clone();
    let gone = done(&mut path, "set_moving_joint", json!({ "name": "steer_fl" }));
    assert_eq!(
        Value::Object(gone.measure),
        json!({ "name": "steer_fl", "carries": [] })
    );
    assert_eq!(path.transactions().state(), &before);
    assert_ne!(before, placed);
    path.undo(
        Actor::User,
        revision + 1,
        AT,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    )
    .unwrap();
    assert_eq!(path.transactions().state(), &with);
}

/// F-106: the joint is at a face, so it goes where an edit takes the face,
/// and an edit that takes it away is refused.
#[test]
fn a_joint_keeps_to_its_axis_when_the_part_is_edited() {
    let mut path = joined(&Kernel::default());
    let edit = |x: f64| {
        json!({ "part": "upright", "id": "king_pin",
                "set": { "at": [{ "id": "a", "at_mm": [x, 3] }] } })
    };
    done(&mut path, "set_feature", edit(-4.0));
    let (links, _) = stands(&mut path, &[]);
    let axle = links
        .iter()
        .find(|l| l.name == "steer_fl")
        .unwrap()
        .axle
        .unwrap();
    assert_eq!(axle.point, [196.0, 73.0, 60.0]);

    let err = refused(
        &mut path,
        "delete_feature",
        json!({ "part": "upright", "id": "king_pin" }),
    );
    assert_eq!(err.code, ErrorCode::RefNotFound);
    assert_eq!(err.reference.as_deref(), Some("king_pin[a].wall"));
    assert_eq!(err.part.as_deref(), Some("upright"));
    assert!(err.message.contains("steer_fl"), "{}", err.message);
}

#[test]
fn what_a_joint_needs_is_not_taken_away() {
    let mut path = joined(&Kernel::default());
    // The wheel's own place is on the axle too, and that is said first.
    let axle = json!({ "name": "front_axle" });
    let err = refused(&mut path, "set_skeleton", axle.clone());
    assert!(err.message.contains("wheel_fl"), "{}", err.message);
    done(
        &mut path,
        "place_part",
        json!({ "part": "wheel", "place": "wheel_fl", "on": { "skeleton": "knuckle" } }),
    );
    for (tool, input, gone, joint) in [
        ("set_skeleton", axle, "front_axle", "spin_fl"),
        (
            "place_part",
            json!({ "part": "wheel", "place": "wheel_fl" }),
            "wheel_fl",
            "spin_fl",
        ),
        (
            "place_part",
            json!({ "part": "chassis" }),
            "chassis",
            "steer_fl",
        ),
    ] {
        let err = refused(&mut path, tool, input);
        assert_eq!(err.code, ErrorCode::RefNotFound);
        assert_eq!(err.reference.as_deref(), Some(gone));
        assert!(err.message.contains(joint), "{}", err.message);
        assert!(err.message.contains("set_moving_joint"), "{}", err.message);
    }
    // An interface, the same way.
    done(
        &mut path,
        "set_interface",
        json!({ "name": "hub", "on": { "skeleton": "ground" }, "outline": { "d_mm": 12 } }),
    );
    let mut at_hub = spin();
    at_hub["at"] = json!({ "interface": "hub" });
    done(&mut path, "set_moving_joint", at_hub);
    let err = refused(&mut path, "set_interface", json!({ "name": "hub" }));
    assert_eq!(err.code, ErrorCode::RefNotFound);
    assert!(err.message.contains("spin_fl"), "{}", err.message);
}

/// A part that goes takes the joints along that move it or hang on it.
#[test]
fn a_deleted_part_takes_its_joints_along() {
    let mut path = joined(&Kernel::default());
    let based_on = path.transactions().revision();
    let input = json!({ "part": "upright" });
    let checked = path
        .registry()
        .check(&Context::user(), "delete_part", &input)
        .unwrap();
    let click = Confirmation::user_clicked(&checked);
    let envelope = path.hand(
        Request {
            tool: "delete_part",
            input: &input,
            confirmation: Some(&click),
            at: AT,
        },
        "delete",
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    );
    assert!(envelope.ok, "{:?}", envelope.error);
    assert_eq!(envelope.measure["places_removed"], json!(["upright_fl"]));
    assert_eq!(
        envelope.measure["joints_removed"],
        json!(["spin_fl", "steer_fl"])
    );
    let state = path.transactions().state();
    assert_eq!(state.joints().count(), 0);
    assert!(state.intent("joint.steer_fl").is_none());
    assert!(state.placement("wheel_fl").is_some());
}

/// F-102, F-119: how far a joint goes can hang on a parameter, which then
/// says so, and follows a new name.
#[test]
fn a_range_follows_its_parameter() {
    let mut path = joined(&Kernel::default());
    let lock = done(
        &mut path,
        "set_parameter",
        json!({ "name": "lock", "value": "25 deg" }),
    );
    assert_eq!(lock.measure["joints"], json!(["steer_fl"]));
    let (_, poses) = stands(&mut path, &[("steer_fl", 90.0)]);
    let turned = poses[0].1.rotation[1][0];
    assert!((turned - f64::to_radians(25.0).sin()).abs() < 1e-12);

    let renamed = done(
        &mut path,
        "rename_parameter",
        json!({ "name": "lock", "to": "steer_max" }),
    );
    assert_eq!(renamed.measure["joints"], json!(["steer_fl"]));
    let joint = path.transactions().state().joint("steer_fl").unwrap();
    assert_eq!(joint.lowest.as_deref(), Some("-steer_max"));

    let err = refused(
        &mut path,
        "delete_parameter",
        json!({ "name": "steer_max" }),
    );
    assert!(
        err.message.contains("the moving joint steer_fl"),
        "{}",
        err.message
    );
    // The part stands at 0, so a range without it is none.
    let err = refused(
        &mut path,
        "set_parameter",
        json!({ "name": "steer_max", "value": "-5 deg" }),
    );
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert!(err.message.contains("steer_fl"), "{}", err.message);
}

#[test]
fn a_wrong_joint_says_which_field_is_wrong() {
    let mut path = joined(&Kernel::default());
    let with = |changes: Value| {
        let mut call = json!({ "name": "new", "kind": "revolute", "moves": "chassis",
                               "at": { "axis": "Z" } });
        for (field, value) in changes.as_object().unwrap() {
            call[field] = value.clone();
            if value.is_null() {
                call.as_object_mut().unwrap().remove(field);
            }
        }
        call
    };
    for (changes, code, field, says) in [
        (json!({ "kind": null }), "INVALID_INPUT", "kind", "fixed"),
        (json!({ "moves": null }), "INVALID_INPUT", "moves", "place"),
        (json!({ "at": null }), "INVALID_INPUT", "at", "king_pin"),
        (json!({ "at": {} }), "INVALID_INPUT", "at", "one of"),
        (
            json!({ "at": { "axis": "Z", "face": "body.end" } }),
            "INVALID_INPUT",
            "at",
            "one of",
        ),
        (
            json!({ "range_mm": [0, 3] }),
            "INVALID_INPUT",
            "range_mm",
            "range_deg",
        ),
        (
            json!({ "kind": "slider" }),
            "INVALID_INPUT",
            "range_mm",
            "how far",
        ),
        (
            json!({ "kind": "ball" }),
            "INVALID_INPUT",
            "tilt_deg",
            "how far",
        ),
        (json!({ "kind": "fixed" }), "INVALID_INPUT", "at", "no at"),
        (
            json!({ "moves": "roof" }),
            "REF_NOT_FOUND",
            "moves",
            "no part stands",
        ),
        (
            json!({ "on": "roof" }),
            "REF_NOT_FOUND",
            "on",
            "no part stands",
        ),
        (
            json!({ "on": "chassis" }),
            "INVALID_INPUT",
            "on",
            "on itself",
        ),
        (
            json!({ "on": "wheel_fl" }),
            "INVALID_INPUT",
            "on",
            "hangs on chassis itself",
        ),
        (
            json!({ "moves": "wheel_fl" }),
            "INVALID_INPUT",
            "moves",
            "spin_fl",
        ),
        (
            json!({ "at": { "skeleton": "rear_axle" } }),
            "REF_NOT_FOUND",
            "at.skeleton",
            "no such element",
        ),
        (
            json!({ "at": { "skeleton": "ground" } }),
            "INVALID_INPUT",
            "at.skeleton",
            "about an axis",
        ),
        (
            json!({ "at": { "interface": "hub" } }),
            "REF_NOT_FOUND",
            "at.interface",
            "no such interface",
        ),
        (
            json!({ "at": { "face": "tray.wall" } }),
            "REF_NOT_FOUND",
            "at.face",
            "no face",
        ),
        (
            json!({ "at": { "face": "body.end" } }),
            "INVALID_INPUT",
            "at.face",
            "about an axis",
        ),
        (
            json!({ "range_deg": [5, 30] }),
            "INVALID_INPUT",
            "range_deg[0]",
            "stands at 0",
        ),
        (
            json!({ "range_deg": [0, { "expr": "lokc" }] }),
            "INVALID_INPUT",
            "range_deg[1]",
            "lokc",
        ),
        (
            json!({ "kind": "ball", "at": { "skeleton": "knuckle" }, "tilt_deg": 0 }),
            "INVALID_INPUT",
            "tilt_deg",
            "more than 0",
        ),
        (
            json!({ "kind": "slider", "range_mm": [0, 0] }),
            "INVALID_INPUT",
            "range_mm[1]",
            "nothing moves",
        ),
    ] {
        let err = refused(&mut path, "set_moving_joint", with(changes.clone()));
        assert_eq!(json!(err.code), json!(code), "{changes}: {err:?}");
        assert_eq!(err.field.as_deref(), Some(field), "{changes}: {err:?}");
        assert!(err.message.contains(says), "{changes}: {}", err.message);
    }
    let err = refused(&mut path, "set_moving_joint", json!({ "name": "new" }));
    assert!(err.message.contains("no moving joint"), "{}", err.message);
}

/// The joint that would close a ring is the one refused, whatever its name,
/// and not one that was there before.
#[test]
fn the_joint_that_closes_a_ring_is_at_fault() {
    let mut path = open(&corner(), &Kernel::default());
    done(&mut path, "set_moving_joint", spin());
    for name in ["aa", "zz"] {
        let closes = json!({ "name": name, "kind": "fixed", "moves": "upright_fl",
                             "on": "wheel_fl" });
        let err = refused(&mut path, "set_moving_joint", closes);
        assert_eq!(err.field.as_deref(), Some("on"), "{err:?}");
        let says = "wheel_fl hangs on upright_fl itself";
        assert!(err.message.contains(name), "{}", err.message);
        assert!(err.message.contains(says), "{}", err.message);
    }
}

/// A joint that was broken before, as after a merge of the files, blocks no
/// edit, moves nothing, and is named in the summary.
#[test]
fn a_broken_joint_blocks_no_edit_and_can_be_mended() {
    let read = |value: Value| serde_json::from_value(value).unwrap();
    let change = corner()
        .set_joint(
            "steer_fl",
            read(
                json!({ "kind": "revolute", "moves": "upright_fl", "at": { "face": "pin.wall" } }),
            ),
        )
        .set_joint(
            "spin_fl",
            read(json!({ "kind": "fixed", "moves": "wheel_fl", "on": "upright_fr" })),
        );
    let mut path = open(&change, &Kernel::default());
    done(
        &mut path,
        "set_parameter",
        json!({ "name": "lock", "value": "20 deg" }),
    );
    done(
        &mut path,
        "set_feature",
        json!({ "part": "upright", "id": "body", "set": { "distance_mm": 25 } }),
    );
    let places = path.places();
    for (name, at) in path.joints(&places) {
        assert!(matches!(at, Jointed::Nowhere(_)), "{name}: {at:?}");
    }
    let summary = done(&mut path, "get_model_summary", json!({}));
    let warnings = summary.measure["warnings"].as_array().unwrap();
    let broken: Vec<&Value> = warnings
        .iter()
        .filter(|w| w["code"] == "JOINT_ERROR")
        .map(|w| &w["joint"])
        .collect();
    // Only the rebuild knows of the face.
    assert_eq!(broken, ["spin_fl"]);
    done(&mut path, "set_moving_joint", steer());
    done(&mut path, "set_moving_joint", json!({ "name": "spin_fl" }));
    stands(&mut path, &[]);
}

/// The place and the face come from kept rebuilds, so looking at the joints
/// rebuilds nothing.
#[test]
fn a_joint_waits_for_the_rebuild_of_its_part() {
    let kernel = Kernel::default();
    let read = |value: Value| serde_json::from_value(value).unwrap();
    let change = corner()
        .set_joint(
            "steer_fl",
            read(json!({ "kind": "revolute", "moves": "upright_fl",
                         "at": { "face": "king_pin[a].wall" } })),
        )
        .set_joint(
            "spin_fl",
            read(json!({ "kind": "revolute", "moves": "wheel_fl",
                         "at": { "skeleton": "front_axle" } })),
        );
    let mut path = open(&change, &kernel);
    let places = path.places();
    let joints = path.joints(&places);
    assert!(matches!(joints[0].1, Jointed::At { .. }), "{:?}", joints[0]);
    assert_eq!(joints[1].1, Jointed::Waits);
    assert!(kernel.rebuilds.lock().unwrap().is_empty());
    path.shown(&["upright"]);
    assert!(matches!(
        path.joints(&places)[1].1,
        Jointed::At { axle: Some(axle), .. } if axle.point == [205.0, 70.0, 60.0]
    ));
    // A change that has nothing to do with a joint asks for no rebuild.
    kernel.rebuilds.lock().unwrap().clear();
    done(
        &mut path,
        "set_parameter",
        json!({ "name": "lock", "value": "20 deg" }),
    );
    assert!(kernel.rebuilds.lock().unwrap().is_empty());
}

#[test]
fn a_crash_while_a_joint_is_worked_out_lets_no_change_through() {
    let kernel = Kernel::default();
    let mut path = open(&corner(), &kernel);
    *kernel.crashes.lock().unwrap() = true;
    let err = refused(&mut path, "set_moving_joint", steer());
    assert_eq!(err.code, ErrorCode::WorkerCrashed);
}

#[test]
fn the_summary_says_what_moves() {
    let mut path = joined(&Kernel::default());
    done(
        &mut path,
        "set_moving_joint",
        json!({ "name": "ride", "kind": "slider", "moves": "chassis", "at": { "axis": "Z" },
                "range_mm": [-3, 8] }),
    );
    let summary = done(&mut path, "get_model_summary", json!({}));
    assert_eq!(
        summary.measure["joints"],
        json!({
            "ride": "slider: chassis at its axis Z, -3 mm to 8 mm",
            "spin_fl": "revolute: wheel_fl on upright_fl at front_axle",
            "steer_fl": "revolute: upright_fl on chassis at king_pin[a].wall, -lock to lock"
        })
    );
    let wheel = done(
        &mut path,
        "get_model_summary",
        json!({ "part": "wheel", "detail": "features" }),
    );
    let joints = wheel.measure["joints"].as_object().unwrap();
    assert_eq!(joints.keys().collect::<Vec<_>>(), ["spin_fl"]);
}

/// What the window's form starts from is a call that gives the same joint.
#[test]
fn a_joint_reads_back_as_the_call_that_made_it() {
    let mut path = joined(&Kernel::default());
    let calls = [
        steer(),
        spin(),
        json!({ "name": "ride", "kind": "ball", "moves": "chassis",
                "at": { "skeleton": "knuckle" }, "tilt_deg": 12.5 }),
        json!({ "name": "ride", "kind": "slider", "moves": "chassis",
                "at": { "skeleton": "ground" }, "range_mm": [-0.5, { "expr": "wide / 2" }] }),
        json!({ "name": "ride", "kind": "fixed", "moves": "chassis" }),
    ];
    done(
        &mut path,
        "set_parameter",
        json!({ "name": "wide", "value": "9 mm" }),
    );
    for mut call in calls {
        done(&mut path, "set_moving_joint", call.clone());
        let name = call["name"].as_str().unwrap().to_string();
        let joint = path.transactions().state().joint(&name).unwrap();
        let mut input = acw_tools::motion::joint_input(joint);
        input.insert("name".into(), json!(name));
        call.as_object_mut().unwrap().remove("intent");
        assert_eq!(Value::Object(input), call);
    }
}

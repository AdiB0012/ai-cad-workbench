//! ACW-94 (F-111, F-117, F-119, AD-14): the project's skeleton and its
//! placed parts through the command path. A car of a chassis plate, one
//! wheel at four corners and a nose stands on a skeleton that hangs on the
//! wheelbase.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use acw_core::rebuild::part_version;
use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, Pose, ProjectState, Transactions};
use acw_tools::registry::Validate;
use acw_tools::tools::submit_plan::SubmitPlanInput;
use acw_tools::verify::{Depth, Status};
use acw_tools::{
    Actor, CommandPath, Context, CoreExecutor, Envelope, ErrorCode, Geometry, MemoryLog, Moved,
    Phase, Placed, Registry, Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-23T10:00:00Z";

/// A stand-in for the worker. Every sketch is a 60 mm circle about the
/// origin; an extrude makes a disc from it, and a hole at the origin goes
/// through it. It counts the rebuilds it is asked for, by part.
#[derive(Clone, Default)]
struct Kernel {
    rebuilds: Arc<Mutex<Vec<String>>>,
    /// How many of the next rebuilds crash.
    crashes: Arc<Mutex<u32>>,
    /// The measurements it was asked for (F-109).
    queries: Arc<Mutex<Vec<Value>>>,
    /// The error the next measurement stops with.
    refuses: Arc<Mutex<Option<ToolError>>>,
}

impl Kernel {
    fn taken(&self) -> Vec<String> {
        std::mem::take(&mut *self.rebuilds.lock().unwrap())
    }
}

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let part = request["part"].as_str().unwrap();
        self.rebuilds.lock().unwrap().push(part.to_string());
        let mut crashes = self.crashes.lock().unwrap();
        if *crashes > 0 {
            *crashes -= 1;
            return Err(ToolError::new(ErrorCode::WorkerCrashed, "the worker died"));
        }
        let (mut names, mut frames) = (json!({}), json!({}));
        let mut height = 0.0;
        for feature in request["features"].as_array().unwrap() {
            let id = feature["id"].as_str().unwrap();
            match feature["type"].as_str().unwrap() {
                "extrude" => {
                    height = feature["distance_mm"].as_f64().unwrap();
                    for (role, z, way) in [("start", 0.0, -1.0), ("end", height, 1.0)] {
                        names[format!("{id}.{role}")] = json!(1);
                        frames[format!("{id}.{role}")] = json!({
                            "kind": "plane", "point": [0.0, 0.0, z], "direction": [0.0, 0.0, way]
                        });
                    }
                }
                "hole" => {
                    names[format!("{id}[a].wall")] = json!(1);
                    frames[format!("{id}[a].wall")] = json!({
                        "kind": "axis", "point": [0.0, 0.0, 0.0], "direction": [0.0, 0.0, 1.0]
                    });
                }
                _ => {}
            }
        }
        let bodies = if height > 0.0 {
            json!({ "main": {
                "volume_mm3": 1.0, "names": names, "frames": frames,
                "bbox_mm": { "min": [-30.0, -30.0, 0.0], "max": [30.0, 30.0, height],
                             "size": [60.0, 60.0, height] }
            }})
        } else {
            json!({})
        };
        Ok(json!({ "part": part, "bodies": bodies, "references": [] }))
    }

    /// Every measurement is 6 mm.
    fn query(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.queries.lock().unwrap().push(request.clone());
        match self.refuses.lock().unwrap().take() {
            Some(err) => Err(err),
            None => Ok(json!({ "distance_mm": 6.0 })),
        }
    }
}

/// A disc named `id`, `height` high, with a hole through its middle.
fn disc(part: &str, id: &str, height: &str, bore: bool) -> Value {
    let mut features = vec![
        json!({ "type": "sketch", "id": "outline", "intent": "why", "on": { "plane": "XY" },
                "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "60 mm" } }] }),
        json!({ "type": "extrude", "id": id, "intent": "why", "profile": "outline",
                "distance": height, "operation": "new" }),
    ];
    if bore {
        features.push(json!({
            "type": "hole", "id": "bore", "intent": "why", "on": { "face": format!("{id}.end") },
            "at": [{ "id": "a", "at": ["0 mm", "0 mm"] }], "kind": "plain", "diameter": "8 mm"
        }));
    }
    json!({ "schema_version": 1, "part": part, "bodies": ["main"], "aliases": {}, "features": features })
}

/// The car's parts and parameters, with nothing placed yet. `hub_w` lies
/// between the inner sides of two wheels, so it is no track width, which
/// goes from the middle of a wheel to the middle of the other.
fn parts() -> ChangeSet {
    ChangeSet::default()
        .set_parameter("wheelbase", "430 mm")
        .set_parameter("hub_w", "160 mm")
        .set_parameter("axle_h", "30 mm")
        .set_parameter("floor_t", "4 mm")
        .set_part("chassis", disc("chassis", "floor", "floor_t", false))
        .set_part("wheel", disc("wheel", "rim", "25 mm", true))
        .set_part("nose", disc("nose", "shell", "80 mm", false))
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

const CORNERS: [(&str, &str, i32); 4] = [
    ("wheel_fl", "front_axle", 1),
    ("wheel_fr", "front_axle", -1),
    ("wheel_rl", "rear_axle", 1),
    ("wheel_rr", "rear_axle", -1),
];

/// The car on its wheels, built with the two tools alone.
fn car(kernel: &Kernel) -> CommandPath {
    let mut path = open(&parts(), kernel);
    for (name, x) in [
        ("front_axle", "wheelbase / 2"),
        ("rear_axle", "-wheelbase / 2"),
    ] {
        done(
            &mut path,
            "set_skeleton",
            json!({ "name": name, "axis": { "axis": "Y",
                    "through_mm": [{ "expr": x }, 0, { "expr": "axle_h" }] } }),
        );
    }
    done(
        &mut path,
        "set_skeleton",
        json!({ "name": "deck", "plane": { "plane": "XY", "offset_mm": 12 } }),
    );
    done(
        &mut path,
        "set_skeleton",
        json!({ "name": "nose_split", "plane": { "plane": "YZ",
                "offset_mm": { "expr": "wheelbase / 2 + 40 mm" } } }),
    );
    for (place, axle, side) in CORNERS {
        let out = if side > 0 { "hub_w / 2" } else { "-hub_w / 2" };
        done(
            &mut path,
            "place_part",
            json!({ "part": "wheel", "place": place, "on": { "skeleton": axle },
                    "anchor": { "face": "bore[a].wall" }, "flip": side < 0,
                    "offset_mm": [0, { "expr": out }, 0] }),
        );
    }
    done(
        &mut path,
        "place_part",
        json!({ "part": "chassis", "on": { "skeleton": "deck" }, "anchor": { "face": "floor.start" } }),
    );
    done(
        &mut path,
        "place_part",
        json!({ "part": "nose", "on": { "skeleton": "nose_split" }, "anchor": { "face": "shell.start" } }),
    );
    path
}

fn origin(envelope: &Envelope) -> [f64; 3] {
    serde_json::from_value(envelope.measure["origin_mm"].clone()).unwrap()
}

/// Where the window shows a place.
fn shown(path: &mut CommandPath, place: &str) -> Placed {
    let mut places = path.places().into_iter();
    places.find(|(id, _)| id == place).unwrap().1
}

fn pose(path: &mut CommandPath, place: &str) -> Pose {
    match shown(path, place) {
        Placed::At(pose) => pose,
        other => panic!("{place}: {other:?}"),
    }
}

fn version(state: &ProjectState, part: &str) -> String {
    part_version(state, part, &state.params().evaluate())
        .unwrap()
        .unwrap()
}

fn moved(places: &[(&str, &str)]) -> Vec<Moved> {
    places
        .iter()
        .map(|(place, part)| Moved {
            place: (*place).into(),
            part: (*part).into(),
        })
        .collect()
}

#[test]
fn a_part_comes_to_its_place_and_says_where_it_stands() {
    let mut path = open(&parts(), &Kernel::default());
    let axle = done(
        &mut path,
        "set_skeleton",
        json!({ "name": "front_axle", "intent": "The front wheels turn about it",
                "axis": { "axis": "Y", "through_mm": [{ "expr": "wheelbase / 2" }, 0, 30] } }),
    );
    assert_eq!(
        Value::Object(axle.measure),
        json!({ "name": "front_axle", "kind": "axis", "point_mm": [215.0, 0.0, 30.0],
                "direction_unit": [0.0, 1.0, 0.0], "places": [] })
    );
    // The file keeps the expressions, and the zero with its unit.
    let state = path.transactions().state();
    assert_eq!(
        json!(state.skeleton_element("front_axle").unwrap()),
        json!({ "kind": "axis", "axis": "Y", "through": ["wheelbase / 2", "0 mm", "30 mm"] })
    );
    assert_eq!(
        state.intent("skeleton.front_axle").map(|i| i.text.as_str()),
        Some("The front wheels turn about it")
    );
    let left = done(
        &mut path,
        "place_part",
        json!({ "part": "wheel", "place": "wheel_fl", "on": { "skeleton": "front_axle" },
                "anchor": { "face": "bore[a].wall" }, "turn_deg": [0, 0, 0],
                "offset_mm": [0, { "expr": "hub_w / 2" }, 0], "intent": "Front left" }),
    );
    // The wheel's axis was Z and is Y now, so its 25 mm go outwards.
    assert_eq!(
        Value::Object(left.measure.clone()),
        json!({ "place": "wheel_fl", "part": "wheel", "origin_mm": [215.0, 80.0, 30.0],
                "bbox_mm": { "min": [185.0, 80.0, 0.0], "max": [245.0, 105.0, 60.0],
                             "size": [60.0, 25.0, 60.0] } })
    );
    assert_eq!(left.affected, ["wheel"]);
    // A new place moves nothing that stood somewhere.
    assert!(left.moves.is_empty());
    let state = path.transactions().state();
    assert_eq!(
        json!(state.placement("wheel_fl").unwrap()),
        json!({ "part": "wheel", "on": { "skeleton": "front_axle" },
                "anchor": { "face": "bore[a].wall" }, "offset": ["0 mm", "hub_w / 2", "0 mm"] })
    );
    // Changing the place moves it, and the part's id names its first place.
    let along = done(
        &mut path,
        "place_part",
        json!({ "part": "wheel", "place": "wheel_fl", "on": { "skeleton": "front_axle" } }),
    );
    assert_eq!(origin(&along), [215.0, 0.0, 30.0]);
    assert_eq!(along.moves, moved(&[("wheel_fl", "wheel")]));
    done(
        &mut path,
        "place_part",
        json!({ "part": "nose", "on": { "skeleton": "front_axle" } }),
    );
    assert!(path.transactions().state().placement("nose").is_some());
}

#[test]
fn a_new_wheelbase_moves_the_wheels_in_one_undo_step() {
    let kernel = Kernel::default();
    let mut path = car(&kernel);
    let before = path.transactions().state().clone();
    let versions = |state: &ProjectState| {
        state
            .part_ids()
            .map(|id| version(state, id))
            .collect::<Vec<_>>()
    };
    kernel.taken();
    // Before it is applied, the app says what it would move (F-119).
    let wheelbase = json!({ "name": "wheelbase", "value": "450 mm" });
    let revision = path.transactions().revision();
    let asked = path.preview(
        Request {
            tool: "set_parameter",
            input: &wheelbase,
            confirmation: None,
            at: AT,
        },
        revision,
    );
    let all = moved(&[
        ("nose", "nose"),
        ("wheel_fl", "wheel"),
        ("wheel_fr", "wheel"),
        ("wheel_rl", "wheel"),
        ("wheel_rr", "wheel"),
    ]);
    assert_eq!(asked.moves, all);
    assert_eq!(path.transactions().state(), &before);

    let changed = done(&mut path, "set_parameter", wheelbase);
    assert_eq!(changed.moves, all);
    assert!(changed.affected.is_empty(), "nothing is rebuilt");
    assert_eq!(changed.measure["used_by"], json!([]));
    assert_eq!(
        changed.measure["elements"],
        json!(["front_axle", "nose_split", "rear_axle"])
    );
    // No part is rebuilt for a move, and none gets a new version (AD-14).
    assert_eq!(kernel.taken(), Vec::<String>::new());
    assert_eq!(versions(path.transactions().state()), versions(&before));

    for (place, _, side) in CORNERS {
        let pose = pose(&mut path, place);
        let x = if place.starts_with("wheel_f") {
            225.0
        } else {
            -225.0
        };
        assert_eq!(pose.move_mm, [x, 80.0 * f64::from(side), 30.0], "{place}");
        // The wheel's outer face looks away from the car on both sides.
        let outside = pose.apply([0.0, 0.0, 25.0]);
        assert!((outside[1] - 105.0 * f64::from(side)).abs() < 1e-9);
    }
    // One undo step puts the whole car back.
    let revision = path.transactions().revision();
    path.undo(
        Actor::User,
        revision,
        AT,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    )
    .unwrap();
    assert_eq!(path.transactions().state(), &before);
    assert_eq!(pose(&mut path, "wheel_fl").move_mm, [215.0, 80.0, 30.0]);
}

#[test]
fn print_records_stay_valid_when_a_part_only_moves() {
    let mut path = car(&Kernel::default());
    let printed = version(path.transactions().state(), "wheel");
    done(
        &mut path,
        "set_parameter",
        json!({ "name": "hub_w", "value": "170 mm" }),
    );
    done(
        &mut path,
        "place_part",
        json!({ "part": "wheel", "place": "wheel_fl", "on": { "skeleton": "rear_axle" } }),
    );
    assert_eq!(version(path.transactions().state(), "wheel"), printed);
    // A change of the wheel itself is another matter.
    done(
        &mut path,
        "set_feature",
        json!({ "part": "wheel", "id": "rim", "set": { "distance_mm": 26 } }),
    );
    assert_ne!(version(path.transactions().state(), "wheel"), printed);
}

#[test]
fn an_element_parts_stand_on_is_not_taken_away() {
    let mut path = car(&Kernel::default());
    let err = refused(&mut path, "set_skeleton", json!({ "name": "front_axle" }));
    assert_eq!(err.code, ErrorCode::RefNotFound);
    assert_eq!(err.reference.as_deref(), Some("front_axle"));
    assert_eq!(err.part.as_deref(), Some("wheel"));
    assert_eq!(
        err.message,
        "wheel_fl, wheel_fr stand on \"front_axle\": place them on another element first, or \
         take them out"
    );
    for place in ["wheel_fl", "wheel_fr"] {
        let gone = done(
            &mut path,
            "place_part",
            json!({ "part": "wheel", "place": place }),
        );
        assert_eq!(
            Value::Object(gone.measure),
            json!({ "place": place, "part": "wheel" })
        );
    }
    done(&mut path, "set_skeleton", json!({ "name": "front_axle" }));
    assert!(
        path.transactions()
            .state()
            .skeleton_element("front_axle")
            .is_none()
    );
    let err = refused(&mut path, "set_skeleton", json!({ "name": "front_axle" }));
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.field.as_deref(), Some("name"));
}

#[test]
fn a_place_on_a_name_that_is_not_there_is_not_found() {
    let mut path = car(&Kernel::default());
    let err = refused(
        &mut path,
        "place_part",
        json!({ "part": "nose", "on": { "skeleton": "bumper" } }),
    );
    assert_eq!(err.code, ErrorCode::RefNotFound);
    assert_eq!(err.reference.as_deref(), Some("bumper"));
    assert_eq!(err.field.as_deref(), Some("on.skeleton"));
    let err = refused(
        &mut path,
        "place_part",
        json!({ "part": "nose", "on": { "skeleton": "deck" }, "anchor": { "face": "tip.end" } }),
    );
    assert_eq!(err.code, ErrorCode::RefNotFound);
    assert_eq!(err.reference.as_deref(), Some("tip.end"));
    assert_eq!(err.field.as_deref(), Some("anchor.face"));
    assert_eq!(err.part.as_deref(), Some("nose"));
    assert_eq!(err.tool.as_deref(), Some("place_part@1"));
}

#[test]
fn an_edit_that_takes_away_the_face_a_part_is_held_by_is_refused() {
    let mut path = car(&Kernel::default());
    // Without its bore the wheel has nothing on the axles. The nearest
    // face, the rim's, never takes its place (F-106).
    let err = refused(
        &mut path,
        "set_feature",
        json!({ "part": "wheel", "id": "bore", "suppressed": true }),
    );
    assert_eq!(err.code, ErrorCode::RefNotFound);
    assert_eq!(err.reference.as_deref(), Some("bore[a].wall"));
    assert_eq!(err.part.as_deref(), Some("wheel"));
    assert!(err.message.contains("wheel_fl"), "{}", err.message);
    // The chassis can grow thicker: it stays on the deck, and a part whose
    // held face moves away moves the other way.
    let thicker = done(
        &mut path,
        "set_parameter",
        json!({ "name": "floor_t", "value": "6 mm" }),
    );
    assert_eq!(thicker.affected, ["chassis"]);
    assert!(thicker.moves.is_empty());
    done(
        &mut path,
        "place_part",
        json!({ "part": "chassis", "on": { "skeleton": "deck" }, "anchor": { "face": "floor.end" },
                "flip": true }),
    );
    let thinner = done(
        &mut path,
        "set_parameter",
        json!({ "name": "floor_t", "value": "4 mm" }),
    );
    assert_eq!(thinner.affected, ["chassis"]);
    assert_eq!(thinner.moves, moved(&[("chassis", "chassis")]));
}

/// Review of PR 113: an alias is in no rebuild request, so the gate looks
/// at what it points to.
#[test]
fn an_alias_that_holds_a_part_is_followed_and_not_taken_away() {
    let mut path = car(&Kernel::default());
    done(
        &mut path,
        "set_alias",
        json!({ "part": "chassis", "alias": "under", "face": "floor.start" }),
    );
    let same = done(
        &mut path,
        "place_part",
        json!({ "part": "chassis", "on": { "skeleton": "deck" }, "anchor": { "face": "under" } }),
    );
    assert!(same.moves.is_empty());
    let err = refused(
        &mut path,
        "set_alias",
        json!({ "part": "chassis", "alias": "under" }),
    );
    assert_eq!(err.code, ErrorCode::RefNotFound);
    assert_eq!(err.reference.as_deref(), Some("under"));
    // Pointing it at the top turns the plate over, onto that face.
    let turned = done(
        &mut path,
        "set_alias",
        json!({ "part": "chassis", "alias": "under", "face": "floor.end" }),
    );
    assert_eq!(turned.moves, moved(&[("chassis", "chassis")]));
}

/// Review of PR 113: a merge of the files can leave the place of a part
/// that is gone.
#[test]
fn a_place_of_a_part_that_is_gone_can_be_taken_out() {
    let left = broken().set_placement(
        "spoiler",
        serde_json::from_value(json!({ "part": "spoiler", "on": { "skeleton": "deck" } })).unwrap(),
    );
    let mut path = open(&left, &Kernel::default());
    let on = json!({ "part": "spoiler", "on": { "skeleton": "deck" } });
    let err = refused(&mut path, "place_part", on);
    assert_eq!(err.field.as_deref(), Some("part"));
    done(&mut path, "place_part", json!({ "part": "spoiler" }));
    assert!(path.transactions().state().placement("spoiler").is_none());
}

/// A project whose files hold a place on an element that is gone, as after
/// a hand edit or a merge.
fn broken() -> ChangeSet {
    parts()
        .set_placement(
            "nose",
            serde_json::from_value(json!({ "part": "nose", "on": { "skeleton": "gone" } }))
                .unwrap(),
        )
        .set_placement(
            "wheel",
            serde_json::from_value(json!({ "part": "wheel", "on": { "skeleton": "deck" },
                                           "anchor": { "face": "bore[a].wall" } }))
            .unwrap(),
        )
        .set_element(
            "deck",
            serde_json::from_value(json!({ "kind": "plane", "plane": "XY", "offset": "axle_h" }))
                .unwrap(),
        )
}

#[test]
fn a_place_that_was_broken_blocks_no_edit_and_can_be_mended() {
    let kernel = Kernel::default();
    let mut path = open(&broken(), &kernel);
    let Placed::Nowhere(err) = shown(&mut path, "nose") else {
        panic!("the nose stands somewhere");
    };
    assert_eq!(err.code, ErrorCode::RefNotFound);
    // The wheel is held by its bore, which its rebuild has to find first.
    assert_eq!(shown(&mut path, "wheel"), Placed::Waits);
    // An edit elsewhere goes through, and asks for no rebuild of a part it
    // does not touch.
    done(
        &mut path,
        "set_parameter",
        json!({ "name": "hub_w", "value": "150 mm" }),
    );
    assert_eq!(kernel.taken(), Vec::<String>::new());
    // The edit of the broken place itself must mend it.
    let err = refused(
        &mut path,
        "place_part",
        json!({ "part": "nose", "on": { "skeleton": "still_gone" } }),
    );
    assert_eq!(err.code, ErrorCode::RefNotFound);
    let mended = done(
        &mut path,
        "set_skeleton",
        json!({ "name": "gone", "point_mm": [1, 2, 3] }),
    );
    assert_eq!(mended.measure["places"], json!(["nose"]));
    assert_eq!(pose(&mut path, "nose").move_mm, [1.0, 2.0, 3.0]);
}

#[test]
fn a_crash_while_a_place_is_worked_out_lets_no_change_through() {
    let kernel = Kernel::default();
    let mut path = open(&broken(), &kernel);
    // The wheel is held by its bore, so the move needs its rebuild. The one
    // before the change crashes, the one after it does not: the place is
    // whole, so the edit goes through, and the wheel counts as moved.
    *kernel.crashes.lock().unwrap() = 1;
    let up = json!({ "name": "axle_h", "value": "35 mm" });
    let raised = done(&mut path, "set_parameter", up);
    assert_eq!(raised.moves, moved(&[("wheel", "wheel")]));
    assert_eq!(pose(&mut path, "wheel").move_mm, [0.0, 0.0, 35.0]);

    // Both crash: whether the new place is whole is not known.
    let kernel = Kernel::default();
    let mut path = open(&broken(), &kernel);
    *kernel.crashes.lock().unwrap() = 2;
    let place = json!({ "part": "wheel", "on": { "skeleton": "deck" },
                        "anchor": { "face": "rim.end" } });
    let err = refused(&mut path, "place_part", place.clone());
    assert_eq!(err.code, ErrorCode::WorkerCrashed);
    assert_eq!(err.part.as_deref(), Some("wheel"));
    done(&mut path, "place_part", place);
}

#[test]
fn an_input_error_names_the_field_as_the_call_wrote_it() {
    let mut path = car(&Kernel::default());
    for (tool, input, field) in [
        (
            "set_skeleton",
            json!({ "name": "deck", "plane": { "plane": "XY", "offset_mm": { "expr": "4 deg" } } }),
            "plane.offset_mm",
        ),
        (
            "set_skeleton",
            json!({ "name": "deck", "axis": { "axis": "X", "through_mm": [0, { "expr": "camber" }, 0] } }),
            "axis.through_mm[1]",
        ),
        (
            "set_skeleton",
            json!({ "name": "deck", "point_mm": [0, 0, { "expr": "3 deg" }] }),
            "point_mm[2]",
        ),
        (
            "set_skeleton",
            json!({ "name": "deck", "point_mm": [0, 0, 1], "plane": { "plane": "XY" } }),
            "name",
        ),
        (
            "place_part",
            json!({ "part": "nose", "on": { "skeleton": "deck" }, "offset_mm": [0, { "expr": "camber" }, 0] }),
            "offset_mm[1]",
        ),
        (
            "place_part",
            json!({ "part": "nose", "on": { "skeleton": "deck" }, "turn_deg": [0, 0, { "expr": "3 mm" }] }),
            "turn_deg[2]",
        ),
        (
            "place_part",
            json!({ "part": "nose", "on": { "skeleton": "deck" }, "flip": true }),
            "flip",
        ),
        ("place_part", json!({ "part": "nose", "flip": true }), "on"),
        (
            "place_part",
            json!({ "part": "wing", "on": { "skeleton": "deck" } }),
            "part",
        ),
        (
            "place_part",
            json!({ "part": "nose", "place": "wheel_fl", "on": { "skeleton": "deck" } }),
            "place",
        ),
        (
            "place_part",
            json!({ "part": "nose", "place": "spare" }),
            "place",
        ),
        (
            "place_part",
            json!({ "part": "nose", "on": { "skeleton": "deck" },
                    "anchor": { "face": "shell.end", "axis": "Z" } }),
            "anchor",
        ),
    ] {
        let err = refused(&mut path, tool, input.clone());
        assert_eq!(err.code, ErrorCode::InvalidInput, "{input}");
        assert_eq!(err.field.as_deref(), Some(field), "{input}: {err}");
    }
}

/// NF-19: a value of the layout that does not resolve gives its reason as
/// data too, for the window to say in the user's language.
#[test]
fn a_refused_value_of_the_layout_says_why_as_data() {
    let mut path = car(&Kernel::default());
    let on = json!({ "skeleton": "deck" });
    for (tool, input, why) in [
        (
            "set_skeleton",
            json!({ "name": "deck", "point_mm": [0, 0, { "expr": "3 deg" }] }),
            json!({ "kind": "wrong_unit", "needs": "length" }),
        ),
        (
            "set_skeleton",
            json!({ "name": "deck", "point_mm": [{ "expr": "wide" }, 0, 0] }),
            json!({ "kind": "no_parameter", "name": "wide" }),
        ),
        (
            "place_part",
            json!({ "part": "nose", "on": on, "turn_deg": [0, 0, { "expr": "3 mm" }] }),
            json!({ "kind": "wrong_unit", "needs": "angle" }),
        ),
        (
            "place_part",
            json!({ "part": "nose", "on": on, "flip": true }),
            json!(null),
        ),
    ] {
        let err = refused(&mut path, tool, input.clone());
        assert_eq!(serde_json::to_value(&err.why).unwrap(), why, "{input}");
        // The assistant reads the message alone.
        assert!(serde_json::to_value(&err).unwrap().get("why").is_none());
    }
}

#[test]
fn a_deleted_part_leaves_its_places() {
    let mut path = car(&Kernel::default());
    let input = json!({ "part": "wheel" });
    let checked = path
        .registry()
        .check(&Context::user(), "delete_part", &input)
        .unwrap();
    let click = acw_tools::Confirmation::user_clicked(&checked);
    let based_on = path.transactions().revision();
    let gone = path.hand(
        Request {
            tool: "delete_part",
            input: &input,
            confirmation: Some(&click),
            at: AT,
        },
        "edit",
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    );
    assert!(gone.ok, "{:?}", gone.error);
    assert_eq!(
        gone.measure["places_removed"],
        json!(["wheel_fl", "wheel_fr", "wheel_rl", "wheel_rr"])
    );
    let state = path.transactions().state();
    assert_eq!(
        state.placements().map(|(id, _)| id).collect::<Vec<_>>(),
        ["chassis", "nose"]
    );
}

#[test]
fn the_assistant_builds_and_reads_the_same_layout() {
    let kernel = Kernel::default();
    let mut path = open(&parts(), &kernel);
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Act);
    path.begin(&agent, 1, AT, &mut log).unwrap();
    let mut call = |path: &mut CommandPath, tool: &str, input: Value| {
        path.call(
            &agent,
            Request {
                tool,
                input: &input,
                confirmation: None,
                at: AT,
            },
            &mut log,
        )
    };
    // The second call stands on what the first staged.
    assert!(
        call(
            &mut path,
            "set_skeleton",
            json!({ "name": "deck", "plane": { "plane": "XY", "offset_mm": { "expr": "axle_h" } } })
        )
        .ok
    );
    let placed = call(
        &mut path,
        "place_part",
        json!({ "part": "chassis", "on": { "skeleton": "deck" }, "anchor": { "face": "floor.start" },
                "turn_deg": [0, 0, 90] }),
    );
    assert_eq!(origin(&placed), [0.0, 0.0, 30.0]);
    let summary = call(&mut path, "get_model_summary", json!({}));
    assert_eq!(
        summary.measure["skeleton"],
        json!({ "deck": "plane XY offset axle_h" })
    );
    assert_eq!(
        summary.measure["places"],
        json!({ "chassis": "chassis by floor.start on deck, turn 0 deg, 0 deg, 90 deg" })
    );
    // One part's summary has its own places, and the outline has none.
    let one = call(&mut path, "get_model_summary", json!({ "part": "nose" }));
    assert!(one.measure.get("places").is_none() && one.measure.get("skeleton").is_some());
    let outline = call(
        &mut path,
        "get_model_summary",
        json!({ "detail": "outline" }),
    );
    assert!(outline.measure.get("skeleton").is_none());
    let revision = path
        .accept(
            &Context::user(),
            "Put the chassis in place",
            AT,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut log,
            },
        )
        .unwrap();
    assert_eq!(revision, Some(2));
}

#[test]
fn the_summary_names_a_broken_element_and_a_broken_place() {
    let change = broken().set_element(
        "axle",
        serde_json::from_value(json!({ "kind": "point", "at": ["0 mm", "camber", "0 mm"] }))
            .unwrap(),
    );
    let mut path = open(&change, &Kernel::default());
    let summary = path.core_read("get_model_summary", &json!({}));
    let warnings: Vec<(&str, &str)> = summary.measure["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|w| {
            let name = w.get("element").or(w.get("place"))?;
            Some((w["code"].as_str()?, name.as_str()?))
        })
        .collect();
    assert_eq!(
        warnings,
        [("SKELETON_ERROR", "axle"), ("PLACE_ERROR", "nose")]
    );
}

/// `measure@1` from the window, and what the worker was asked.
fn measure(path: &mut CommandPath, kernel: &Kernel, input: Value) -> (Envelope, Value) {
    ask(path, kernel, "measure", input)
}

/// The same for either tool that measures.
fn ask(path: &mut CommandPath, kernel: &Kernel, tool: &str, input: Value) -> (Envelope, Value) {
    let request = Request {
        tool,
        input: &input,
        confirmation: None,
        at: AT,
    };
    let envelope = path.read(request, &mut MemoryLog::default());
    path.registry().conforms(tool, &envelope).unwrap();
    let asked = std::mem::take(&mut *kernel.queries.lock().unwrap());
    assert!(asked.len() <= 1, "one measurement is one question");
    (envelope, asked.into_iter().next().unwrap_or_default())
}

/// F-109: a part is measured where it stands when the call names its place,
/// alone or against another part, and the worker gets finished places.
#[test]
fn parts_are_measured_where_they_stand() {
    let kernel = Kernel::default();
    let mut path = car(&kernel);
    let at = |path: &mut CommandPath, place: &str| {
        let pose = pose(path, place);
        json!({ "rotation": pose.rotation, "move_mm": pose.move_mm })
    };
    let (front, rear) = (at(&mut path, "wheel_fl"), at(&mut path, "wheel_rl"));
    let chassis = at(&mut path, "chassis");
    let bore = json!({ "face": "bore[a].wall" });

    // One part, in the project's axes.
    let (alone, asked) = measure(
        &mut path,
        &kernel,
        json!({ "part": "wheel", "place": "wheel_fl", "what": "bbox" }),
    );
    assert!(alone.ok && alone.warnings.is_empty(), "{alone:?}");
    assert_eq!(asked["part"], "wheel");
    assert_eq!(asked["measure"], json!({ "what": "bbox", "at": front }));

    // The wheelbase, as the car has it: one part at two places.
    let (wheelbase, asked) = measure(
        &mut path,
        &kernel,
        json!({ "part": "wheel", "place": "wheel_fl", "to_place": "wheel_rl",
                "what": "axis_distance", "refs": [bore, bore] }),
    );
    assert!(wheelbase.warnings.is_empty(), "{wheelbase:?}");
    assert_eq!(wheelbase.affected, ["wheel"]);
    assert_eq!(
        asked["measure"],
        json!({ "what": "axis_distance", "refs": [bore, bore], "at": front, "to": { "at": rear } })
    );

    // The gap between two parts: the worker gets both feature lists.
    let (gap, asked) = measure(
        &mut path,
        &kernel,
        json!({ "part": "wheel", "place": "wheel_fl", "to_part": "chassis",
                "to_place": "chassis", "what": "distance" }),
    );
    assert!(gap.ok && gap.warnings.is_empty(), "{gap:?}");
    assert_eq!(gap.affected, ["chassis", "wheel"]);
    let other = &asked["measure"]["to"];
    assert_eq!(asked["measure"]["at"], front);
    assert_eq!(other["at"], chassis);
    assert_eq!(other["part"]["part"], "chassis");
    assert_eq!(other["part"]["features"][1]["id"], "floor");
}

/// F-109: a line of the section view's cut goes to the worker as the face it
/// lies on with the plane, and all else is as for `measure@1`.
#[test]
fn the_lines_of_a_cut_are_measured_where_the_parts_stand() {
    let kernel = Kernel::default();
    let mut path = car(&kernel);
    let front = {
        let pose = pose(&mut path, "wheel_fl");
        json!({ "rotation": pose.rotation, "move_mm": pose.move_mm })
    };
    let cut = json!({ "at_mm": [150.0, 60.0, 12.0], "normal_unit": [0.0, 1.0, 0.0] });
    let bore = json!({ "face": "bore[a].wall", "cut": cut });
    let (alone, asked) = ask(
        &mut path,
        &kernel,
        "measure_cut",
        json!({ "part": "wheel", "place": "wheel_fl", "what": "length", "refs": [bore] }),
    );
    assert!(alone.ok && alone.warnings.is_empty(), "{alone:?}");
    assert_eq!(asked["part"], "wheel");
    assert_eq!(
        asked["measure"],
        json!({ "what": "length", "refs": [bore], "at": front })
    );

    // To a whole face of another part, whose places the call left out.
    let floor = json!({ "face": "floor.end" });
    let (two, asked) = ask(
        &mut path,
        &kernel,
        "measure_cut",
        json!({ "part": "wheel", "place": "wheel_fl", "to_part": "chassis",
                "what": "distance", "refs": [bore, floor] }),
    );
    assert_eq!(asked["measure"]["refs"], json!([bore, floor]));
    assert_eq!(asked["measure"]["to"]["part"]["part"], "chassis");
    assert_eq!(two.warnings[0].code, "AS_MODELED");
}

/// A call without a cut is one for `measure@1`, and a plane needs a direction.
#[test]
fn a_cut_that_is_none_is_refused_before_the_worker_is_asked() {
    let kernel = Kernel::default();
    let mut path = car(&kernel);
    let cut = |normal: [f64; 3]| json!({ "at_mm": [0.0, 0.0, 0.0], "normal_unit": normal });
    let (up, none) = (cut([0.0, 0.0, 1.0]), cut([0.0; 3]));
    for (what, refs, field, says) in [
        (
            "distance",
            json!([{ "face": "a.end" }, { "face": "a.start" }]),
            "refs",
            "use measure",
        ),
        (
            "length",
            json!([{ "face": "a.end", "cut": none }]),
            "refs[0].cut.normal_unit",
            "no direction",
        ),
        (
            "length",
            json!([{ "edge": ["a.end", "a.start"], "cut": up }]),
            "refs[0]",
            "a reference is",
        ),
        (
            "distance",
            json!([{ "face": "a.end", "cut": up }]),
            "refs",
            "takes two references, not 1",
        ),
        ("bbox", json!([]), "refs", ""),
    ] {
        let (refused, asked) = ask(
            &mut path,
            &kernel,
            "measure_cut",
            json!({ "part": "wheel", "what": what, "refs": refs }),
        );
        let error = refused.error.unwrap();
        assert_eq!(error.code, ErrorCode::InvalidInput, "{refs}");
        assert_eq!(error.field.as_deref(), Some(field), "{refs}");
        assert!(error.message.contains(says), "{}", error.message);
        assert_eq!(asked, Value::Null, "the worker is not asked");
    }
}

/// A call about two parts that names no place measures them as modeled, and
/// says so where a part stands somewhere: a number never hides that it is
/// not the car's.
#[test]
fn two_parts_without_their_places_are_measured_as_modeled_and_it_says_so() {
    let kernel = Kernel::default();
    let mut path = car(&kernel);
    let gap = json!({ "part": "wheel", "to_part": "chassis", "what": "distance" });
    let (measured, asked) = measure(&mut path, &kernel, gap.clone());
    assert!(measured.ok);
    assert!(asked["measure"].get("at").is_none());
    assert!(asked["measure"]["to"].get("at").is_none());
    let said: Vec<_> = measured
        .warnings
        .iter()
        .map(|w| (w.code.as_str(), w.part.as_deref().unwrap()))
        .collect();
    assert_eq!(said, [("AS_MODELED", "wheel"), ("AS_MODELED", "chassis")]);
    let why = measured.warnings[0].message.as_deref().unwrap();
    assert!(
        why.ends_with("in place: wheel_fl, wheel_fr, wheel_rl, wheel_rr"),
        "{why}"
    );
    let why = measured.warnings[1].message.as_deref().unwrap();
    assert!(why.ends_with("in to_place: chassis"), "{why}");
    // Parts that stand nowhere have no other way to be measured.
    let mut apart = open(&parts(), &kernel);
    assert_eq!(measure(&mut apart, &kernel, gap).0.warnings, []);
}

#[test]
fn a_measurement_that_names_a_wrong_part_or_place_says_which() {
    let kernel = Kernel::default();
    let mut path = car(&kernel);
    let face = json!({ "face": "floor.end" });
    for (input, field, says) in [
        (
            json!({ "part": "chassis", "place": "wheel_fl", "what": "bbox" }),
            "place",
            "It stands at chassis",
        ),
        (
            json!({ "part": "chassis", "to_part": "wheel", "to_place": "chassis", "what": "distance" }),
            "to_place",
            "It stands at wheel_fl, wheel_fr, wheel_rl, wheel_rr",
        ),
        (
            json!({ "part": "chassis", "to_part": "wing", "what": "distance" }),
            "to_part",
            "there is no part",
        ),
        // What is of one part names no second one.
        (
            json!({ "part": "chassis", "to_part": "wheel", "what": "bbox" }),
            "to_part",
            "only a distance",
        ),
        (
            json!({ "part": "wheel", "to_place": "wheel_fl", "what": "radius", "refs": [face] }),
            "to_place",
            "only a distance",
        ),
        (
            json!({ "part": "chassis", "what": "distance" }),
            "refs",
            "two references, not 0",
        ),
        (
            json!({ "part": "chassis", "to_part": "wheel", "what": "distance", "refs": [face] }),
            "refs",
            "none for the gap",
        ),
        (
            json!({ "part": "chassis", "to_part": "wheel", "what": "angle" }),
            "refs",
            "two references, not 0",
        ),
        (
            json!({ "part": "chassis", "what": "diameter" }),
            "refs",
            "one reference, not 0",
        ),
        (
            json!({ "part": "chassis", "to_part": "chassis", "what": "distance" }),
            "to_part",
            "to itself",
        ),
    ] {
        let (refused, asked) = measure(&mut path, &kernel, input.clone());
        let err = refused
            .error
            .unwrap_or_else(|| panic!("{input} was measured"));
        assert_eq!(err.code, ErrorCode::InvalidInput, "{input}: {err}");
        assert_eq!(err.field.as_deref(), Some(field), "{input}: {err}");
        assert!(err.message.contains(says), "{input}: {err}");
        assert!(asked.is_null(), "{input} reached the worker");
    }
    let mut apart = open(&parts(), &kernel);
    let input = json!({ "part": "nose", "place": "nose", "what": "bbox" });
    let err = measure(&mut apart, &kernel, input).0.error.unwrap();
    assert!(err.message.contains("nose has no place yet"), "{err}");
}

/// The worker says which of two parts an error is about.
#[test]
fn an_error_of_the_second_part_names_it() {
    let kernel = Kernel::default();
    let mut path = car(&kernel);
    let gap = json!({ "part": "wheel", "place": "wheel_fl", "to_part": "chassis",
                      "to_place": "chassis", "what": "distance" });
    let stopped = |code| ToolError::new(code, "it stopped").at_feature("floor");
    *kernel.refuses.lock().unwrap() = Some(stopped(ErrorCode::KernelFailed).in_part("chassis"));
    let err = measure(&mut path, &kernel, gap.clone()).0.error.unwrap();
    // `measure@1` has no kernel failure: the part cannot be measured.
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.part.as_deref(), Some("chassis"));
    assert!(err.message.starts_with("chassis does not rebuild"), "{err}");
    *kernel.refuses.lock().unwrap() = Some(stopped(ErrorCode::KernelFailed));
    let err = measure(&mut path, &kernel, gap).0.error.unwrap();
    assert_eq!(err.part.as_deref(), Some("wheel"));
}

/// What Verify says of a single clearance on the car, and what the worker
/// was asked for it.
fn clearance(
    path: &mut CommandPath,
    kernel: &Kernel,
    depth: Depth,
    fields: Value,
) -> (acw_tools::verify::Check, Vec<Value>) {
    let mut assertion = json!({ "id": "gap", "kind": "clearance", "min_mm": 5 });
    for (field, value) in fields.as_object().unwrap() {
        assertion[field] = value.clone();
    }
    let plan: SubmitPlanInput =
        serde_json::from_value(json!({ "steps": ["Put it there"], "assertions": [assertion] }))
            .unwrap();
    plan.validate().unwrap();
    kernel.queries.lock().unwrap().clear();
    let mut verdict = path.verify(&plan, depth, None);
    let asked = std::mem::take(&mut *kernel.queries.lock().unwrap());
    // The parts it names hold no component, so there is no check but this.
    assert_eq!(verdict.checks.len(), 1, "{verdict:?}");
    (verdict.checks.remove(0), asked)
}

/// ACW-206 (F-204, F-111): a check measures from a face of one part to a
/// face of another, where the two stand. A part in several places counts
/// with the one that comes closest.
#[test]
fn a_check_measures_to_a_face_of_another_part_where_the_two_stand() {
    let kernel = Kernel::default();
    let mut path = car(&kernel);
    let gap = json!({ "part": "wheel", "ref": "rim.end", "to": "floor.end", "to_part": "chassis" });
    let (check, asked) = clearance(&mut path, &kernel, Depth::Quick, gap.clone());
    assert_eq!(check.status, Status::Pending);
    assert!(asked.is_empty());

    let (check, asked) = clearance(&mut path, &kernel, Depth::Full, gap.clone());
    assert_eq!(
        (check.status, check.measured_mm),
        (Status::Passed, Some(6.0))
    );
    let places: Vec<Value> = ["wheel_fl", "wheel_fr", "wheel_rl", "wheel_rr"]
        .map(|place| {
            let pose = pose(&mut path, place);
            json!({ "rotation": pose.rotation, "move_mm": pose.move_mm })
        })
        .into();
    let at: Vec<Value> = asked.iter().map(|a| a["measure"]["at"].clone()).collect();
    assert_eq!(at, places);
    assert!(
        asked
            .iter()
            .all(|a| a["measure"]["to"]["part"]["part"] == "chassis")
    );
    assert_eq!(asked[0]["measure"]["what"], "distance");

    let mut wide = gap.clone();
    wide["min_mm"] = json!(7);
    let (check, _) = clearance(&mut path, &kernel, Depth::Full, wide);
    assert_eq!(
        check.detail.as_deref(),
        Some(
            "the distance from rim.end to floor.end of chassis is 6 mm; the plan wants at least 7 mm"
        )
    );

    // From the middle of the wheel's bore.
    let mut middle = gap;
    (middle["kind"], middle["ref"]) = (json!("axis_distance"), json!("bore[a].wall"));
    let (check, asked) = clearance(&mut path, &kernel, Depth::Full, middle);
    assert_eq!(check.status, Status::Passed);
    assert_eq!(asked[0]["measure"]["what"], "axis_distance");
}

#[test]
fn a_check_between_two_parts_says_what_is_missing() {
    let kernel = Kernel::default();
    let mut path = open(&parts(), &kernel);
    let gap =
        json!({ "part": "nose", "ref": "shell.start", "to": "floor.end", "to_part": "chassis" });
    let (check, _) = clearance(&mut path, &kernel, Depth::Full, gap.clone());
    assert_eq!(check.status, Status::Failed);
    let why = check.detail.unwrap();
    assert!(
        why.contains("nose does not stand in the project yet"),
        "{why}"
    );
    let mut nobody = gap;
    nobody["to_part"] = json!("wing");
    let why = clearance(&mut path, &kernel, Depth::Full, nobody)
        .0
        .detail
        .unwrap();
    assert!(why.contains("there is no part \"wing\""), "{why}");
}

/// The plan of 2026-12-24 named a face of the bulkhead as one of the nose.
/// The message says whose it is.
#[test]
fn a_face_of_another_part_is_named_with_that_part() {
    let kernel = Kernel::default();
    let mut path = car(&kernel);
    let mut why = |from: &str, to: &str| {
        let missing = ToolError::new(ErrorCode::RefNotFound, "no feature made this face");
        *kernel.refuses.lock().unwrap() = Some(missing);
        let gap = json!({ "part": "nose", "ref": from, "to": to });
        let (check, _) = clearance(&mut path, &kernel, Depth::Full, gap);
        assert_eq!(check.status, Status::Failed);
        check.detail.unwrap()
    };
    let named = why("shell.start", "floor.end");
    assert!(
        named.ends_with(
            "no feature made this face. nose has no face floor.end, but chassis has: a face of \
             another part goes in `to`, and that part in `to_part`"
        ),
        "{named}"
    );
    // A name no part has gets no such hint, and neither does one it has.
    let nowhere = why("shell.start", "wing.end");
    assert!(nowhere.ends_with("no feature made this face"), "{nowhere}");
}

/// What Verify says of one position on the car, measured without the kernel.
fn position(
    path: &mut CommandPath,
    kernel: &Kernel,
    depth: Depth,
    fields: Value,
) -> acw_tools::verify::Check {
    let mut assertion = json!({ "id": "there", "kind": "position" });
    for (field, value) in fields.as_object().unwrap() {
        assertion[field] = value.clone();
    }
    let plan: SubmitPlanInput =
        serde_json::from_value(json!({ "steps": ["Put it there"], "assertions": [assertion] }))
            .unwrap();
    plan.validate().unwrap();
    kernel.queries.lock().unwrap().clear();
    let mut verdict = path.verify(&plan, depth, None);
    assert!(kernel.queries.lock().unwrap().is_empty());
    assert_eq!(verdict.checks.len(), 1, "{verdict:?}");
    verdict.checks.remove(0)
}

/// ACW-186 (F-204, F-111): a plan that asks for a wheel at the front left
/// holds with the wheel there. At the front right it fails, with where the
/// wheel stands, and it asks the kernel nothing at either depth.
#[test]
fn a_check_says_where_a_part_stands() {
    let kernel = Kernel::default();
    let mut path = car(&kernel);
    let left = |place: &str| json!({ "part": "wheel", "place": place, "axis": "Y", "min_mm": 92.4, "max_mm": 92.6 });
    for depth in [Depth::Quick, Depth::Full] {
        // The wheel is 25 mm wide and starts at half of hub_w.
        let check = position(&mut path, &kernel, depth, left("wheel_fl"));
        assert_eq!(
            (check.status, check.measured_mm, check.detail),
            (Status::Passed, Some(92.5), None)
        );
        let check = position(&mut path, &kernel, depth, left("wheel_fr"));
        assert_eq!(
            (check.status, check.measured_mm),
            (Status::Failed, Some(-92.5))
        );
        assert_eq!(
            check.detail.as_deref(),
            Some(
                "the middle of wheel_fr along Y is -92.5 mm; the plan wants 92.4 to 92.6 mm. \
                 Its box reaches from -105 to -80 mm there"
            )
        );
    }
    // A part that stands once needs no name: its place has its own id.
    for (part, axis, at) in [("chassis", "Z", 14.0), ("nose", "X", 295.0)] {
        let fields = json!({ "part": part, "axis": axis, "min_mm": at, "max_mm": at });
        let check = position(&mut path, &kernel, Depth::Full, fields);
        assert_eq!(
            (check.status, check.measured_mm),
            (Status::Passed, Some(at))
        );
    }
}

/// F-119: a new wheelbase is in `moves` and in no `affected`, and the next
/// check goes by where the wheels stand now.
#[test]
fn a_check_follows_a_part_that_only_moved() {
    let kernel = Kernel::default();
    let mut path = car(&kernel);
    let at = |mm: f64| {
        json!({ "part": "wheel", "place": "wheel_rl", "axis": "X",
                "min_mm": mm - 0.05, "max_mm": mm + 0.05 })
    };
    let check = position(&mut path, &kernel, Depth::Quick, at(-215.0));
    assert_eq!(check.status, Status::Passed);
    kernel.taken();
    let longer = done(
        &mut path,
        "set_parameter",
        json!({ "name": "wheelbase", "value": "450 mm" }),
    );
    assert!(longer.affected.is_empty());
    assert!(longer.moves.iter().any(|moved| moved.place == "wheel_rl"));
    let check = position(&mut path, &kernel, Depth::Quick, at(-215.0));
    assert_eq!(
        (check.status, check.measured_mm),
        (Status::Failed, Some(-225.0))
    );
    let check = position(&mut path, &kernel, Depth::Full, at(-225.0));
    assert_eq!(check.status, Status::Passed);
    // From the kept rebuild: no part was built for it.
    assert_eq!(kernel.taken(), [""; 0]);
}

/// The middle of the part's box is one point of the part, so it is right at
/// any angle: here the nose leans by 30 degrees about its lower face.
#[test]
fn a_check_finds_the_middle_of_a_part_that_leans() {
    let kernel = Kernel::default();
    let mut path = car(&kernel);
    done(
        &mut path,
        "place_part",
        json!({ "part": "nose", "on": { "skeleton": "deck" }, "turn_deg": [0, 30, 0] }),
    );
    // 40 mm up the nose's own axis, from the deck at 12 mm.
    let up = 12.0 + 40.0 * 30f64.to_radians().cos();
    let fields = json!({ "part": "nose", "axis": "Z", "min_mm": up - 0.001, "max_mm": up + 0.001 });
    let check = position(&mut path, &kernel, Depth::Full, fields);
    assert_eq!(check.status, Status::Passed, "{check:?}");
}

/// F-106: a name that is not there fails and is never taken for another
/// place. After a step it waits, since a later one may make it.
#[test]
fn a_check_of_a_place_that_is_not_there_says_which() {
    let kernel = Kernel::default();
    let mut path = open(&parts(), &kernel);
    let why = |path: &mut CommandPath, fields: Value| {
        let mut fields = fields;
        (fields["axis"], fields["min_mm"]) = (json!("X"), json!(0));
        let step = position(path, &kernel, Depth::Quick, fields.clone());
        assert_eq!(step.status, Status::Pending, "{step:?}");
        let check = position(path, &kernel, Depth::Full, fields);
        assert_eq!((check.status, check.measured_mm), (Status::Failed, None));
        check.detail.unwrap()
    };
    let front_left = json!({ "part": "wheel", "place": "wheel_fl" });
    assert_eq!(
        why(&mut path, front_left),
        "there is no place \"wheel_fl\": wheel stands nowhere in the project yet"
    );
    let mut path = car(&kernel);
    let wrong = json!({ "part": "wheel", "place": "front_left" });
    assert_eq!(
        why(&mut path, wrong),
        "there is no place \"front_left\": wheel stands at wheel_fl, wheel_fr, wheel_rl, wheel_rr"
    );
    // Four places and no name: none of them is the one meant.
    let which = why(&mut path, json!({ "part": "wheel" }));
    assert!(
        which.starts_with("there is no place \"wheel\": wheel stands at wheel_fl"),
        "{which}"
    );
    let other = json!({ "part": "nose", "place": "wheel_fl" });
    assert_eq!(
        why(&mut path, other),
        "\"wheel_fl\" is a place of wheel: nose stands at nose"
    );
}

/// F-307: the model reads a check again when it changed. One that waits for
/// its place reads the same while the part gets its other places.
#[test]
fn a_check_that_waits_for_its_place_stays_the_same() {
    let kernel = Kernel::default();
    let mut path = car(&kernel);
    let rear = json!({ "part": "wheel", "place": "spare", "axis": "X", "max_mm": 0 });
    let before = position(&mut path, &kernel, Depth::Quick, rear.clone());
    assert_eq!(before.status, Status::Pending);
    done(
        &mut path,
        "place_part",
        json!({ "part": "wheel", "place": "another", "on": { "skeleton": "front_axle" } }),
    );
    assert_eq!(position(&mut path, &kernel, Depth::Quick, rear), before);
}

/// The only place of a part is the one meant, whatever its name.
#[test]
fn a_check_without_a_name_takes_the_part_s_only_place() {
    let kernel = Kernel::default();
    let mut path = car(&kernel);
    done(&mut path, "place_part", json!({ "part": "nose" }));
    done(
        &mut path,
        "place_part",
        json!({ "part": "nose", "place": "nose_tip", "on": { "skeleton": "deck" } }),
    );
    let fields = json!({ "part": "nose", "axis": "Z", "min_mm": 52, "max_mm": 52 });
    let check = position(&mut path, &kernel, Depth::Full, fields);
    assert_eq!(check.status, Status::Passed, "{check:?}");
}

/// A place whose element or face is gone, as after an edit of the files by
/// hand, fails with the name that is missing (F-106).
#[test]
fn a_check_of_a_broken_place_names_what_is_gone() {
    let kernel = Kernel::default();
    let lid =
        json!({ "part": "chassis", "on": { "skeleton": "deck" }, "anchor": { "face": "lid.end" } });
    let files = broken().set_placement("chassis", serde_json::from_value(lid).unwrap());
    let mut path = open(&files, &kernel);
    for (part, gone) in [("nose", "gone"), ("chassis", "lid.end")] {
        for depth in [Depth::Quick, Depth::Full] {
            let fields = json!({ "part": part, "axis": "X", "min_mm": 0 });
            let check = position(&mut path, &kernel, depth, fields);
            assert_eq!((check.status, check.measured_mm), (Status::Failed, None));
            let why = check.detail.unwrap();
            assert!(
                why.starts_with(&format!("where {part} stands is not known: "))
                    && why.contains(gone),
                "{why}"
            );
        }
    }
}

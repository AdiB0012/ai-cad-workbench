//! ACW-147: the mirror image of a whole part, through the command path
//! (architecture, "Mirrored parts"; Appendix B, section 2). A side pod hangs
//! on the left of a deck, and `mirror_part` makes the right one of it. What
//! the kernel makes of it is tested in `workers/tests/test_mirror_image.py`
//! and in `crates/acw-app/tests/mirrored_parts.rs`.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use acw_core::rebuild::{part_request, part_version};
use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, Pose, ProjectState, Transactions, Why};
use acw_tools::spec::Effect;
use acw_tools::{
    CommandPath, CoreExecutor, Envelope, ErrorCode, Geometry, MemoryLog, Placed, Registry, Request,
    Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-29T10:00:00Z";

/// A stand-in for the worker: an extrude makes a slab on its plane, a hole its
/// walls, and an image changes the side of what is there. A feature on a face
/// nobody made fails as the worker says it.
#[derive(Clone, Default)]
struct Kernel;

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let part = request["part"].as_str().unwrap();
        let (mut names, mut frames) = (json!({}), json!({}));
        let mut references = Vec::new();
        let mut height = 0.0;
        for feature in request["features"].as_array().unwrap() {
            let id = feature["id"].as_str().unwrap();
            if let Some(face) = feature["on"]["face"].as_str() {
                let Some(frame) = frames.get(face) else {
                    let mut err = ToolError::new(
                        ErrorCode::RefNotFound,
                        format!("feature {id:?} stands on {face:?}, which is not there"),
                    )
                    .at_reference(face)
                    .in_part(part)
                    .at_feature(id);
                    err.field = Some("on.face".into());
                    return Err(err);
                };
                references.push(json!({ "feature": id, "reference": face, "faces": 1,
                    "kind": "plane", "facing": frame["direction"] }));
            }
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
                    for point in feature["points"].as_array().unwrap() {
                        names[format!("{id}[{}].wall", point["id"].as_str().unwrap())] = json!(1);
                    }
                }
                "mirror_image" => {
                    let axis = match feature["plane"].as_str().unwrap() {
                        "YZ" => 0,
                        "XZ" => 1,
                        _ => 2,
                    };
                    for frame in frames.as_object_mut().unwrap().values_mut() {
                        for key in ["point", "direction"] {
                            let c = frame[key][axis].as_f64().unwrap();
                            frame[key][axis] = json!(0.0 - c);
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(
            json!({ "part": part, "references": references, "bodies": { "main": {
                "volume_mm3": 1.0, "names": names, "frames": frames,
                "bbox_mm": { "min": [-20.0, -15.0, 0.0], "max": [20.0, 15.0, height],
                             "size": [40.0, 30.0, height] }
            }}}),
        )
    }

    fn query(&mut self, _: &Value) -> Result<Value, ToolError> {
        Err(ToolError::denied("nothing is measured here"))
    }
}

struct Car {
    path: CommandPath,
}

impl Car {
    fn with(state: ProjectState) -> Self {
        Self {
            path: CommandPath::new(
                Registry::new(),
                Box::new(CoreExecutor),
                Box::new(Kernel),
                Transactions::new(state, 1),
            ),
        }
    }

    fn hand(&mut self, tool: &str, input: Value) -> Envelope {
        let based_on = self.path.transactions().revision();
        let click = acw_tools::Context::user();
        let click = self.path.user_clicked(&click, tool, &input);
        let envelope = self.path.hand(
            Request {
                tool,
                input: &input,
                confirmation: click.as_ref(),
                at: AT,
            },
            "edit",
            based_on,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        );
        self.path.registry().conforms(tool, &envelope).unwrap();
        envelope
    }

    fn done(&mut self, tool: &str, input: Value) -> Envelope {
        let envelope = self.hand(tool, input.clone());
        assert!(envelope.ok, "{tool} {input}: {:?}", envelope.error);
        envelope
    }

    fn refused(&mut self, tool: &str, input: Value) -> ToolError {
        let before = self.state().clone();
        let envelope = self.hand(tool, input.clone());
        let err = envelope
            .error
            .unwrap_or_else(|| panic!("{tool} {input} went through"));
        assert_eq!(self.state(), &before);
        err
    }

    fn undo(&mut self) {
        let based_on = self.path.transactions().revision();
        let mut log = MemoryLog::default();
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut log,
        };
        self.path
            .undo(acw_tools::Actor::User, based_on, AT, &mut sinks)
            .unwrap();
    }

    fn state(&self) -> &ProjectState {
        self.path.transactions().state()
    }

    fn pose(&mut self, place: &str) -> Pose {
        let placed = self.path.places();
        let (_, at) = placed.iter().find(|(id, _)| id == place).unwrap();
        match at {
            Placed::At(pose) => *pose,
            other => panic!("{place}: {other:?}"),
        }
    }

    fn request(&self, part: &str) -> Value {
        let values = self.state().params().evaluate();
        part_request(self.state(), part, &values).unwrap().unwrap()
    }

    fn version(&self, part: &str) -> String {
        let values = self.state().params().evaluate();
        part_version(self.state(), part, &values).unwrap().unwrap()
    }

    fn codes(envelope: &Envelope) -> Vec<&str> {
        let codes = envelope.warnings.iter().map(|w| w.code.as_str());
        codes.filter(|code| *code != "FIT_UNCALIBRATED").collect()
    }
}

/// A project for PETG on a P1S, with a side pod on the left: a slab with a
/// hole for a heat insert, 60 mm from the middle of the car.
fn car() -> Car {
    let mut car = Car::with(ProjectState::new());
    for (tool, input) in [
        (
            "set_target",
            json!({ "printer": "bambu-lab-p1s", "material": "petg" }),
        ),
        ("create_part", json!({ "part": "pod_left" })),
        (
            "add_sketch",
            json!({ "part": "pod_left", "id": "s", "intent": "Outline", "on": { "plane": "XY" },
                "entities": [{ "id": "o", "rect": { "centre_mm": [0, 0], "length_mm": 40,
                                                     "width_mm": 30 } }] }),
        ),
        (
            "add_extrude",
            json!({ "part": "pod_left", "id": "slab", "intent": "The pod", "profile": "s",
                "distance_mm": 8, "operation": "new" }),
        ),
        ("add_hole", hole("seat", 10.0, 5.0)),
        (
            "set_skeleton",
            json!({ "name": "middle", "plane": { "plane": "XZ" } }),
        ),
        (
            "set_skeleton",
            json!({ "name": "floor", "plane": { "plane": "XY", "offset_mm": 12 } }),
        ),
        (
            "place_part",
            json!({ "part": "pod_left", "on": { "skeleton": "floor" },
                "anchor": { "face": "slab.start" }, "offset_mm": [30, 60, 0] }),
        ),
    ] {
        car.done(tool, input);
    }
    car
}

fn hole(id: &str, u: f64, v: f64) -> Value {
    json!({ "part": "pod_left", "id": id, "intent": "An insert", "on": { "face": "slab.end" },
        "kind": "heat_insert", "size": "M3x5.7", "at": [{ "id": "a", "at_mm": [u, v] }] })
}

fn mirrored() -> Car {
    let mut car = car();
    car.done(
        "mirror_part",
        json!({ "part": "pod_right", "of": "pod_left", "across": "middle" }),
    );
    car
}

fn features(car: &Car, part: &str) -> Vec<String> {
    let request = car.request(part);
    let features = request["features"].as_array().unwrap().iter();
    features
        .map(|f| f["id"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_part_gets_its_mirror_image_on_the_other_side_in_one_step() {
    let mut car = car();
    let before = car.state().clone();
    let made = car.done(
        "mirror_part",
        json!({ "part": "pod_right", "of": "pod_left", "across": "middle",
            "intent": "The other side of the car" }),
    );
    assert_eq!(
        Value::Object(made.measure.clone()),
        json!({ "part": "pod_right", "follows": "pod_left", "plane": "XZ",
            "places": ["pod_right"] })
    );
    assert_eq!(made.affected, ["pod_right"]);
    assert_eq!(Car::codes(&made), [""; 0]);
    let why = car.state().intent("feature.pod_right.mirror_image");
    assert_eq!(why.unwrap().text, "The other side of the car");

    let (left, right) = (car.pose("pod_left"), car.pose("pod_right"));
    // The slab's underside lies on the floor, so its outside looks down.
    assert_eq!(left.move_mm[2], 12.0);
    assert_eq!(right.move_mm, [left.move_mm[0], -60.0, left.move_mm[2]]);
    assert_eq!(
        features(&car, "pod_right"),
        ["s", "slab", "seat", "mirror_image"]
    );

    car.undo();
    assert_eq!(car.state(), &before);
}

#[test]
fn an_edit_of_the_left_part_changes_the_right_one_in_the_same_step() {
    let mut car = mirrored();
    let before = car.state().clone();
    let made = car.done("add_hole", hole("vent", -10.0, -5.0));
    // Both are rebuilt, and what there is to say is said once.
    assert_eq!(made.affected, ["pod_left", "pod_right"]);
    assert_eq!(made.warnings.len(), 1, "{:?}", made.warnings);
    assert_eq!(made.warnings[0].part.as_deref(), Some("pod_left"));
    let seat = |part: &str, id: &str| {
        let request = car.request(part);
        let features = request["features"].as_array().unwrap().clone();
        features.into_iter().find(|f| f["id"] == id).unwrap()
    };
    assert_eq!(seat("pod_left", "vent"), seat("pod_right", "vent"));
    assert_eq!(
        seat("pod_left", "vent")["diameter_mm"],
        seat("pod_right", "seat")["diameter_mm"]
    );
    car.undo();
    assert_eq!(car.state(), &before);

    // So does its place.
    let made = car.done(
        "place_part",
        json!({ "part": "pod_left", "on": { "skeleton": "floor" },
            "anchor": { "face": "slab.start" }, "offset_mm": [40, 70, 0] }),
    );
    let moved: Vec<&str> = made.moves.iter().map(|m| m.place.as_str()).collect();
    assert_eq!(moved, ["pod_left", "pod_right"]);
    assert_eq!(car.pose("pod_right").move_mm[..2], [40.0, -70.0]);
}

/// The face that holds the left part goes: the place of both would have
/// nothing to hold on to.
#[test]
fn a_place_that_loses_its_face_takes_its_image_along() {
    let mut car = mirrored();
    let err = car.refused(
        "set_feature",
        json!({ "part": "pod_left", "id": "slab", "suppressed": true }),
    );
    assert_eq!(err.part.as_deref(), Some("pod_left"));
}

/// Every tool that proposes a change to a part either leaves its features
/// alone or is refused for one that follows another. A new tool has to be put
/// on one side or the other.
#[test]
fn no_tool_changes_the_features_of_a_part_that_follows() {
    let mut car = mirrored();
    let own: BTreeSet<&str> = [
        "accept_warning",
        "add_ready_part",
        "create_part",
        "delete_part",
        "mirror_part",
        "optimize_part",
        "place_part",
        "print_with_supports",
        "propose_fit_correction",
        "record_print",
        "record_test_piece",
        "set_name",
        "set_orientation",
        "set_target",
        "split_part",
    ]
    .into();
    let tools: Vec<(&str, Value)> = Registry::new()
        .entries()
        .filter(|entry| entry.spec.effect == Effect::Propose)
        .map(|entry| (entry.spec.name, entry.example().input))
        .collect();
    let mut changed = 0;
    for (tool, mut input) in tools {
        let mut named = false;
        for at in ["/part", "/a/part", "/pinion/part"] {
            if let Some(part) = input.pointer_mut(at) {
                *part = json!("pod_right");
                named = true;
            }
        }
        if !named || own.contains(tool) {
            continue;
        }
        changed += 1;
        let err = car.refused(tool, input);
        assert_eq!(err.code, ErrorCode::InvalidInput, "{tool}: {err:?}");
        let original = "pod_left".to_string();
        assert_eq!(err.why, Some(Why::Follows { original }), "{tool}: {err:?}");
    }
    assert!(changed > 25, "{changed}");
    let named = car.refused(
        "set_name",
        json!({ "part": "pod_right", "id": "seat", "name": "Insert" }),
    );
    assert!(named.message.contains("make the change in pod_left"));
}

#[test]
fn what_a_part_has_for_itself_stays_its_own() {
    let mut car = mirrored();
    car.done(
        "set_name",
        json!({ "part": "pod_right", "name": "Right pod" }),
    );
    car.done(
        "set_orientation",
        json!({ "part": "pod_right", "up": "+X" }),
    );
    car.done("add_hole", hole("vent", -10.0, -5.0));
    let graph = car.state().part("pod_right").unwrap();
    assert_eq!(graph["name"], "Right pod");
    assert_eq!(graph["orientation"], json!({ "up": "+X" }));
    assert!(car.state().part("pod_left").unwrap()["orientation"].is_null());
    assert_eq!(features(&car, "pod_right").len(), 5);
}

#[test]
fn nothing_goes_while_something_follows_it() {
    let mut car = mirrored();
    let err = car.refused("delete_part", json!({ "part": "pod_left" }));
    let image = "pod_right".to_string();
    assert_eq!(err.why, Some(Why::HasImage { image }));
    assert!(err.message.contains("delete it first"), "{}", err.message);

    let err = car.refused("place_part", json!({ "part": "pod_left" }));
    assert_eq!(err.code, ErrorCode::RefNotFound);
    assert!(
        err.message
            .starts_with("pod_right stands in the mirror image of")
    );

    let err = car.refused("set_skeleton", json!({ "name": "middle" }));
    assert_eq!(err.reference.as_deref(), Some("middle"));
    assert!(
        err.message
            .starts_with("pod_right stands mirrored across \"middle\""),
        "{}",
        err.message
    );
    let place = "pod_right".to_string();
    assert_eq!(err.why, Some(Why::MirroredAcross { place }));
    // It can move, and the image with it.
    let moved = car.done(
        "set_skeleton",
        json!({ "name": "middle", "plane": { "plane": "XZ", "offset_mm": 5 } }),
    );
    assert_eq!(moved.measure["places"], json!(["pod_right"]));
    // The XZ plane faces along -Y.
    assert_eq!(car.pose("pod_right").move_mm[1], -70.0);
    // And what is no plane any more cannot be mirrored across.
    let err = car.refused(
        "set_skeleton",
        json!({ "name": "middle", "axis": { "axis": "X", "through_mm": [0, 0, 0] } }),
    );
    assert!(err.message.contains("is no plane"), "{}", err.message);

    // The image goes first, with its place. It has no features of its own.
    let gone = car.done("delete_part", json!({ "part": "pod_right" }));
    assert_eq!(gone.measure["features_removed"], json!([]));
    assert_eq!(gone.measure["places_removed"], json!(["pod_right"]));
    car.done("delete_part", json!({ "part": "pod_left" }));
}

#[test]
fn each_place_gets_its_image_with_the_name_of_the_other_side() {
    let mut car = car();
    for (place, x) in [("pod_fl", 100), ("pod_rl", -80)] {
        car.done(
            "place_part",
            json!({ "part": "pod_left", "place": place, "on": { "skeleton": "floor" },
                "offset_mm": [x, 60, 0] }),
        );
    }
    let made = car.done(
        "mirror_part",
        json!({ "part": "pod_right", "of": "pod_left", "across": "middle" }),
    );
    assert_eq!(
        made.measure["places"],
        json!(["pod_fr", "pod_right", "pod_rr"])
    );
    assert_eq!(car.pose("pod_fr").move_mm[..2], [100.0, -60.0]);

    // Across another plane, the places stay and stand elsewhere.
    let made = car.done(
        "mirror_part",
        json!({ "part": "pod_right", "of": "pod_left", "across": "YZ" }),
    );
    assert_eq!(made.measure["plane"], "YZ");
    assert_eq!(car.state().placements().count(), 6);
    assert_eq!(car.pose("pod_fr").move_mm[..2], [-100.0, 60.0]);
}

#[test]
fn a_part_that_stands_on_both_sides_is_taken_out_of_one_first() {
    let mut car = car();
    car.done(
        "place_part",
        json!({ "part": "pod_left", "place": "other_side", "on": { "skeleton": "floor" },
            "anchor": { "face": "slab.start" }, "offset_mm": [30, -60, 0] }),
    );
    let input = json!({ "part": "pod_right", "of": "pod_left" });
    let err = car.refused("mirror_part", input.clone());
    assert!(matches!(err.why, Some(Why::BothSides { .. })), "{err:?}");
    car.done(
        "place_part",
        json!({ "part": "pod_left", "place": "other_side" }),
    );
    car.done("mirror_part", input);
}

/// The part keeps upright: it is mirrored in the plane of its own that lies
/// nearest to the one between the two.
#[test]
fn a_turned_part_is_mirrored_in_the_plane_that_fits() {
    let mut car = car();
    car.done(
        "place_part",
        json!({ "part": "pod_left", "on": { "skeleton": "floor" }, "offset_mm": [30, 60, 0],
            "turn_deg": [0, 0, 90] }),
    );
    car.done("set_orientation", json!({ "part": "pod_left", "up": "-X" }));
    let made = car.done(
        "mirror_part",
        json!({ "part": "pod_right", "of": "pod_left" }),
    );
    assert_eq!(made.measure["plane"], "YZ");
    let (left, right) = (car.pose("pod_left"), car.pose("pod_right"));
    for j in [1, 2] {
        let axis = |pose: &Pose| pose.rotation.map(|row| (row[j] * 1e9).round() / 1e9);
        let [x, y, z] = axis(&left);
        assert_eq!(axis(&right), [x, 0.0 - y, z], "axis {j}");
    }
    // It lies on the plate as the other one does, mirrored.
    let graph = car.state().part("pod_right").unwrap();
    assert_eq!(graph["orientation"], json!({ "up": "+X" }));
}

#[test]
fn a_part_that_stands_nowhere_has_an_image_that_does_too() {
    let mut car = car();
    car.done("place_part", json!({ "part": "pod_left" }));
    let made = car.done(
        "mirror_part",
        json!({ "part": "pod_right", "of": "pod_left", "across": "YZ" }),
    );
    assert_eq!(made.measure["plane"], "YZ");
    assert_eq!(made.measure["places"], json!([]));
}

#[test]
fn a_text_says_something_else_on_the_other_side() {
    let mut car = car();
    car.done(
        "add_text",
        json!({ "part": "pod_left", "id": "mark", "intent": "Which side",
            "on": { "face": "slab.end" }, "text": "L", "style": "engraved", "height_mm": 6,
            "depth_mm": 0.6, "at_mm": [-10, 0] }),
    );
    let made = car.done(
        "mirror_part",
        json!({ "part": "pod_right", "of": "pod_left" }),
    );
    assert_eq!(Car::codes(&made), ["TEXT_NOT_MIRRORED"]);
    assert_eq!(made.measure["texts"], json!({ "mark": "L" }));

    let made = car.done(
        "mirror_part",
        json!({ "part": "pod_right", "of": "pod_left",
            "texts": [{ "id": "mark", "text": "R" }] }),
    );
    assert_eq!(Car::codes(&made), [""; 0]);
    assert_eq!(made.measure["texts"], json!({ "mark": "R" }));
    let mark = |car: &Car, part: &str| {
        let graph = car.state().part(part).unwrap()["features"].clone();
        let features = graph.as_array().unwrap().iter();
        let mut marks = features.filter(|f| f["id"] == "mark");
        marks.next().unwrap()["text"].clone()
    };
    assert_eq!(
        (mark(&car, "pod_left"), mark(&car, "pod_right")),
        (json!("L"), json!("R"))
    );

    let err = car.refused(
        "mirror_part",
        json!({ "part": "pod_right", "of": "pod_left",
            "texts": [{ "id": "seat", "text": "R" }] }),
    );
    assert_eq!(err.field.as_deref(), Some("texts[0].id"));
    assert!(err.message.contains("it has mark"), "{}", err.message);
}

#[test]
fn only_a_part_to_make_has_an_image() {
    let mut car = mirrored();
    for (input, said) in [
        (
            json!({ "part": "third", "of": "pod_right" }),
            "mirror pod_left",
        ),
        (json!({ "part": "third", "of": "nose" }), "no part \"nose\""),
        (json!({ "part": "pod_left", "of": "pod_left" }), "of itself"),
        (json!({ "part": "third" }), "no part \"third\""),
        (json!({ "part": "pod_left" }), "follows no other part"),
        (
            json!({ "part": "third", "of": "pod_left", "across": "floor_2" }),
            "no \"floor_2\"",
        ),
        (
            json!({ "part": "third", "of": "pod_left", "across": "xy z" }),
            "is no plane",
        ),
        (
            json!({ "part": "pod_right", "across": "XZ" }),
            "name that one in of",
        ),
    ] {
        let err = car.refused("mirror_part", input.clone());
        assert!(err.message.contains(said), "{input}: {}", err.message);
    }
    car.done("create_part", json!({ "part": "nose" }));
    let err = car.refused("mirror_part", json!({ "part": "nose", "of": "pod_left" }));
    assert!(
        err.message.contains("features of its own"),
        "{}",
        err.message
    );
    // A bought component is made on one side only.
    car.done(
        "place_part",
        json!({ "part": "servo", "component": "mabuchi-rs-540sh", "on": { "skeleton": "floor" } }),
    );
    let err = car.refused("mirror_part", json!({ "part": "servo_2", "of": "servo" }));
    assert!(err.message.contains("bought component"), "{}", err.message);
}

/// F-404: the other one of two steel rods is bought like the first, until it
/// says otherwise itself.
#[test]
fn the_image_of_a_bought_part_is_bought_too() {
    let mut car = mirrored();
    let was = car.state().clone();
    let bought = car.done("set_target", json!({ "part": "pod_left", "bought": true }));
    assert_eq!(bought.measure["parts"], json!(["pod_left", "pod_right"]));
    assert!(car.state().is_bought("pod_right"));
    // One is printed in place of the bought one, and then not.
    car.done(
        "set_target",
        json!({ "part": "pod_right", "bought": false }),
    );
    assert!(car.state().is_bought("pod_left") && !car.state().is_bought("pod_right"));
    car.done("set_target", json!({ "part": "pod_right", "bought": true }));
    assert_eq!(car.state().part("pod_right"), was.part("pod_right"));
    // A new image of a bought part, and one that goes its own way.
    car.done("mirror_part", json!({ "part": "pod_right" }));
    assert!(car.state().is_bought("pod_right"));
    car.done("set_target", json!({ "part": "pod_left", "bought": false }));
    assert!(car.state().is_bought("pod_right"));
}

/// A text that the original gets later is on the image in the same step, so
/// that step says so. One change says it once.
#[test]
fn a_later_text_that_says_the_same_on_both_sides_is_told() {
    let mut car = car();
    car.done(
        "mirror_part",
        json!({ "part": "pod_right", "of": "pod_left" }),
    );
    let text = |id: &str, at: f64| {
        json!({ "part": "pod_left", "id": id, "intent": "Which side",
            "on": { "face": "slab.end" }, "text": "L", "style": "engraved", "height_mm": 6,
            "depth_mm": 0.6, "at_mm": [at, 0] })
    };
    let made = car.done("add_text", text("mark", -10.0));
    assert_eq!(Car::codes(&made), ["TEXT_NOT_MIRRORED"]);
    let told = &made.warnings.iter().find(|w| w.code == "TEXT_NOT_MIRRORED");
    let told = told.unwrap();
    assert_eq!(
        (told.part.as_deref(), told.feature.as_deref()),
        (Some("pod_right"), Some("mark"))
    );
    let made = car.done("add_hole", hole("vent", -10.0, -9.0));
    assert_eq!(Car::codes(&made), [""; 0]);

    // Once the image has a text of its own, a new one there is no matter.
    let given = json!({ "part": "pod_right", "of": "pod_left",
        "texts": [{ "id": "mark", "text": "R" }] });
    assert_eq!(Car::codes(&car.done("mirror_part", given)), [""; 0]);
    let made = car.done(
        "set_feature",
        json!({ "part": "pod_left", "id": "mark", "set": { "text": "LH" } }),
    );
    assert_eq!(Car::codes(&made), [""; 0]);
    let made = car.done("add_text", text("other", 12.0));
    assert_eq!(Car::codes(&made), ["TEXT_NOT_MIRRORED"]);
    let made = car.done(
        "set_feature",
        json!({ "part": "pod_left", "id": "other", "set": { "text": "LL" } }),
    );
    assert_eq!(Car::codes(&made), ["TEXT_NOT_MIRRORED"]);
}

/// Holes for a bought part are mirrored, and the part is not. Where its own
/// are alike on neither side, it does not fit there.
#[test]
fn a_bought_part_that_misses_its_mirrored_holes_is_told() {
    for (first, codes) in [
        (0.0, vec![]),
        (90.0, vec![]),
        (10.0, vec!["COMPONENT_NOT_MIRRORED"]),
    ] {
        let builtin = acw_rules::component::builtin_component("hobbywing-quicrun-3652sl-g2");
        let mut spec = json!(builtin.unwrap().unwrap());
        spec["id"] = json!("a-motor");
        spec["mount"]["holes"] = json!([{ "thread": "M3", "pitch_circle_mm": 25.0, "count": 3,
            "first_deg": first, "depth_mm": 5.0 }]);
        let was = car();
        let mut graph = was.state().part("pod_left").unwrap().clone();
        let features = graph["features"].as_array_mut().unwrap();
        let why = features[1]["intent"].clone();
        features.push(json!({ "id": "motor", "type": "component", "intent": why,
            "component": "a-motor", "on": { "face": "slab.end" } }));
        let mut state = was.state().clone();
        let change = ChangeSet::default()
            .set_component("a-motor", spec)
            .set_part("pod_left", graph);
        state.apply(&change).unwrap();
        let mut car = Car::with(state);

        // It only stands there: no hole is made for it.
        let input = json!({ "part": "pod_right", "of": "pod_left" });
        let made = car.done("mirror_part", input);
        assert_eq!(Car::codes(&made), [""; 0], "{first}");
        let made = car.done(
            "add_hole",
            json!({ "part": "pod_left", "id": "screws", "intent": "Its screws",
                "on": { "face": "slab.end" }, "kind": "clearance", "size": "M3",
                "at": { "component": "motor", "item": "mount.holes" } }),
        );
        let told = made
            .warnings
            .iter()
            .filter(|w| w.code != "FIT_UNCALIBRATED");
        let told: Vec<_> = told.map(|w| (w.code.as_str(), w.part.as_deref())).collect();
        let want: Vec<_> = codes
            .iter()
            .map(|code| (*code, Some("pod_right")))
            .collect();
        assert_eq!(told, want, "{first}");
    }
}

#[test]
fn a_part_that_goes_its_own_way_keeps_what_it_is() {
    let mut car = mirrored();
    let was = car.version("pod_right");
    let stood = car.pose("pod_right");
    let made = car.done("mirror_part", json!({ "part": "pod_right" }));
    assert_eq!(
        Value::Object(made.measure.clone()),
        json!({ "part": "pod_right", "places": ["pod_right"] })
    );
    // The same part, so its prints stay good.
    assert_eq!(car.version("pod_right"), was);
    assert_eq!(car.pose("pod_right"), stood);

    // It stands in an image still, so it has none itself until it stands on
    // something of its own.
    let again = json!({ "part": "third", "of": "pod_right", "across": "YZ" });
    let err = car.refused("mirror_part", again.clone());
    let (place, other) = ("pod_right".to_string(), "pod_left".to_string());
    assert_eq!(err.why, Some(Why::StillMirrored { place, other }));
    car.done(
        "place_part",
        json!({ "part": "pod_right", "on": { "skeleton": "floor" }, "offset_mm": [30, -60, 0] }),
    );
    let made = car.done("mirror_part", again);
    assert_eq!(made.measure["places"], json!(["third"]));
    car.undo();
    car.undo();

    // The two go apart from here.
    car.done("add_hole", hole("vent", -10.0, -5.0));
    assert_eq!(features(&car, "pod_right").len(), 4);
    car.done(
        "set_feature",
        json!({ "part": "pod_right", "id": "slab", "set": { "distance_mm": 12 } }),
    );
    // Its place still mirrors the other one's.
    let err = car.refused("delete_part", json!({ "part": "pod_left" }));
    assert!(
        err.message.contains("stands in the mirror image"),
        "{}",
        err.message
    );
    car.done(
        "place_part",
        json!({ "part": "pod_right", "on": { "skeleton": "floor" } }),
    );
    car.done("delete_part", json!({ "part": "pod_left" }));
}

/// A part of its own target keeps it when it goes.
#[test]
fn a_part_that_goes_stays_made_for_what_its_original_is() {
    let mut car = mirrored();
    car.done(
        "set_target",
        json!({ "part": "pod_left", "material": "pla" }),
    );
    let made_for = car.state().target_of("pod_left").unwrap().to_string();
    assert_eq!(car.state().target_of("pod_right"), Some(made_for.as_str()));
    let was = car.version("pod_right");
    car.done("mirror_part", json!({ "part": "pod_right" }));
    assert_eq!(car.state().own_target("pod_right"), Some(made_for.as_str()));
    assert_eq!(car.version("pod_right"), was);
}

/// Holes at an interface lie where the interface does, on the original's side.
/// The image has them mirrored, and keeps them as numbers when it goes.
#[test]
fn holes_that_two_parts_share_are_pinned_down() {
    for (face, flips) in [("slab.start", true), ("slab.end", false)] {
        let mut car = car();
        // Held by its origin, since holes at an interface cannot follow a face.
        car.done(
            "place_part",
            json!({ "part": "pod_left", "on": { "skeleton": "floor" },
                "offset_mm": [30, 60, 0] }),
        );
        car.done(
            "set_interface",
            json!({ "name": "mount", "on": { "skeleton": "floor" }, "at_mm": [30, 60],
                "holes": [{ "id": "a", "at_mm": [-12, 7] }, { "id": "b", "at_mm": [12, -3] }],
                "joint": { "kind": "screws", "size": "M3" }, "intent": "Two screws" }),
        );
        car.done(
            "apply_interface",
            json!({ "part": "pod_left", "interface": "mount", "side": "attached", "id": "bolts",
                "intent": "Brass threads", "on": { "face": face } }),
        );
        car.done(
            "mirror_part",
            json!({ "part": "pod_right", "of": "pod_left" }),
        );
        let sent = |car: &Car| {
            let request = car.request("pod_right");
            let features = request["features"].as_array().unwrap().iter();
            features
                .clone()
                .find(|f| f["id"] == "bolts")
                .unwrap()
                .clone()
        };
        let before = sent(&car);
        assert!(before["seat"].is_object());
        let made = car.done("mirror_part", json!({ "part": "pod_right" }));
        assert_eq!(made.measure["pinned_down"], json!(["bolts"]));
        let after = sent(&car);
        assert!(after["seat"].is_null());
        assert_eq!(after["diameter_mm"], before["diameter_mm"]);
        // The face's frame has the part's X, and its Y or the opposite.
        let v = |v: f64| if flips { 0.0 - v } else { v };
        let points = after["points"].as_array().unwrap().iter();
        let points: Vec<(f64, f64)> = points
            .map(|p| serde_json::from_value(p["at_mm"].clone()).unwrap())
            .collect();
        assert_eq!(points, [(-12.0, v(7.0)), (12.0, v(-3.0))], "{face}");
        // The interface has the one side it had.
        car.done(
            "set_interface",
            json!({ "name": "mount", "on": { "skeleton": "floor" }, "at_mm": [31, 60],
                "holes": [{ "id": "a", "at_mm": [-12, 7] }, { "id": "b", "at_mm": [12, -3] }],
                "joint": { "kind": "screws", "size": "M3" }, "intent": "Two screws" }),
        );
        assert_eq!(sent(&car), after);
    }
}

/// Hooks at an interface are mirrored with their part. When the image goes its
/// own way they would lose the way each one points, so it does not go
/// (ACW-234).
#[test]
fn hooks_that_two_parts_share_keep_the_image_with_its_original() {
    let mut car = car();
    car.done(
        "place_part",
        json!({ "part": "pod_left", "on": { "skeleton": "floor" }, "offset_mm": [30, 60, 0] }),
    );
    car.done(
        "set_interface",
        json!({ "name": "lid", "on": { "skeleton": "floor" }, "at_mm": [30, 60],
            "holes": [{ "id": "a", "at_mm": [-12, 0], "toward_deg": 180 },
                      { "id": "b", "at_mm": [12, 0] }],
            "joint": { "kind": "snap_fit", "length_mm": 12, "width_mm": 5, "undercut_mm": 1,
                       "use": "repeated", "fit": "sliding" }, "intent": "Two hooks" }),
    );
    car.done(
        "apply_interface",
        json!({ "part": "pod_left", "interface": "lid", "side": "attached", "id": "hooks",
            "intent": "They hold it down", "on": { "face": "slab.start" } }),
    );
    let image = json!({ "part": "pod_right", "of": "pod_left" });
    let made = car.done("mirror_part", image);
    assert_eq!(made.affected, ["pod_right"]);
    let hooks = |part: &str| {
        let request = car.request(part);
        let features = request["features"].as_array().unwrap().iter();
        features
            .clone()
            .find(|f| f["id"] == "hooks")
            .unwrap()
            .clone()
    };
    assert_eq!(hooks("pod_right")["points"], hooks("pod_left")["points"]);
    let refused = car.refused("mirror_part", json!({ "part": "pod_right" }));
    assert_eq!(refused.feature.as_deref(), Some("hooks"));
    assert!(
        refused.message.contains("make one for this side"),
        "{refused:?}"
    );
}

#[test]
fn the_summary_says_whose_image_a_part_is() {
    let mut car = mirrored();
    let summary = car
        .path
        .core_read("get_model_summary", &json!({ "detail": "inputs" }));
    let parts = summary.measure["parts"].as_array().unwrap();
    let right = parts.iter().find(|p| p["part"] == "pod_right").unwrap();
    assert_eq!(
        right,
        &json!({ "part": "pod_right", "mirror_image_of": "pod_left" })
    );
    assert_eq!(
        summary.measure["places"]["pod_right"],
        "pod_right in the mirror image of pod_left, across middle"
    );
}

#[test]
fn a_parameter_is_used_by_the_original_alone() {
    let mut car = car();
    car.done("set_parameter", json!({ "name": "pod_h", "value": "8 mm" }));
    car.done(
        "set_feature",
        json!({ "part": "pod_left", "id": "slab", "set": { "distance_mm": { "expr": "pod_h" } } }),
    );
    car.done(
        "mirror_part",
        json!({ "part": "pod_right", "of": "pod_left" }),
    );
    let made = car.done("set_parameter", json!({ "name": "pod_h", "value": "9 mm" }));
    assert_eq!(made.measure["used_by"], json!(["pod_left/slab"]));
    assert_eq!(made.affected, ["pod_left", "pod_right"]);
    let made = car.done(
        "rename_parameter",
        json!({ "name": "pod_h", "to": "pod_height" }),
    );
    assert_eq!(made.measure["used_by"], json!(["pod_left/slab"]));
    let slab = &car.state().part("pod_right").unwrap()["features"][1];
    assert_eq!(slab["distance"], "pod_height");
}

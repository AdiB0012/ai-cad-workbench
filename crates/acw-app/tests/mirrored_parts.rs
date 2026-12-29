//! A part that is the mirror image of another one, on the real geometry
//! worker (F-101, F-111; architecture, "Mirrored parts"): a side pod whose
//! holes, seats and letters the right one gets from the left one in the same
//! step, and a ready-made upright of a suspension, which needs a left and a
//! right one.
//!
//! The tests need the geometry worker's Python in `ACW_PYTHON`, as those of
//! `rebuild.rs` do. What the kernel makes of each kind of feature is tested
//! in `workers/tests/test_mirror_image.py`, and what the tool changes in
//! `crates/acw-tools/tests/mirror_part.rs`.

// Tests may unwrap (.claude/rules/rust.md).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use acw_app::geometry::{session, worker_spec};
use acw_app::turn::Halt;
use acw_app::workbench::{EditCall, EditResult, MeshState, PartView, Slices, Workbench};
use serde_json::{Value, json};

const AT: &str = "2026-12-29T10:00:00Z";
const LEFT: &str = "side_pod_left";
const RIGHT: &str = "side_pod_right";

/// An open project of its own, made for PETG on a P1S.
struct App {
    wb: Workbench,
    root: PathBuf,
    _dir: tempfile::TempDir,
}

impl App {
    fn new() -> Self {
        let python = std::env::var_os("ACW_PYTHON").expect("set ACW_PYTHON to the worker's Python");
        let mut spec = worker_spec(PathBuf::from(python), None);
        // The first rebuild waits for the kernel to load.
        spec.call_limit = Duration::from_secs(180);
        let (_, make) = session(spec, 1, Halt::default());
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("car");
        let mut wb = Workbench::new();
        wb.set_geometry(make);
        wb.create(&root, AT).unwrap();
        wb.publish();
        let mut app = Self {
            wb,
            root,
            _dir: dir,
        };
        let target = json!({ "printer": "bambu-lab-p1s", "material": "petg" });
        // The user's own click confirms it.
        let made = app.wb.edit("set_target", &target, "Target", true, 0, AT);
        assert!(made.unwrap().ok);
        app.wb.publish();
        app
    }

    fn revision(&self) -> u64 {
        self.wb.snapshot().slices.project.unwrap().revision
    }

    fn try_edit(&mut self, calls: &[EditCall]) -> EditResult {
        let based_on = self.revision();
        let done = self.wb.edit_all(calls, "Edit", based_on, AT).unwrap();
        self.wb.publish();
        done
    }

    /// One change of the user's, in one step.
    fn make(&mut self, calls: &[(&str, Value)]) -> EditResult {
        let calls: Vec<EditCall> = calls
            .iter()
            .map(|(tool, input)| EditCall {
                tool: (*tool).to_string(),
                input: input.clone(),
            })
            .collect();
        let done = self.try_edit(&calls);
        assert!(done.ok, "{:?}", done.error);
        done
    }

    fn undo(&mut self) {
        let based_on = self.revision();
        self.wb.undo(based_on, AT).unwrap();
        self.wb.publish();
    }

    /// What the window shows once every part is rebuilt and checked.
    fn settle(&mut self) -> Slices {
        let started = Instant::now();
        self.wb.publish();
        while self.wb.build_view() || self.wb.build_checks() {
            self.wb.publish();
            assert!(started.elapsed() < Duration::from_secs(300));
        }
        self.wb.publish();
        let slices = self.wb.snapshot().slices;
        for mesh in &slices.meshes {
            let state = (mesh.state, &mesh.error);
            assert_eq!(state, (MeshState::Ready, &None), "{}", mesh.part);
        }
        slices
    }

    fn read(&mut self, tool: &str, input: Value) -> Value {
        let answer = self.wb.read(tool, &input, AT).unwrap();
        assert!(answer.ok, "{input}: {:?}", answer.error);
        Value::Object(answer.measure)
    }

    /// The box round a face of `part`, or round all of it, where it stands:
    /// its lowest and its highest corner.
    fn bbox(&mut self, part: &str, face: Option<&str>, place: Option<&str>) -> [[f64; 3]; 2] {
        let mut input = json!({ "part": part, "what": "bbox" });
        if let Some(face) = face {
            input["refs"] = json!([{ "face": face }]);
        }
        if let Some(place) = place {
            input["place"] = json!(place);
        }
        let found = self.read("measure", input)["bbox_mm"].take();
        ["min", "max"].map(|corner| serde_json::from_value(found[corner].clone()).unwrap())
    }

    fn radius(&mut self, part: &str, face: &str) -> f64 {
        let input = json!({ "part": part, "what": "radius", "refs": [{ "face": face }] });
        self.read("measure", input)["radius_mm"].as_f64().unwrap()
    }

    /// The names of the round faces of `part`, sorted.
    fn round_faces(&mut self, part: &str) -> Vec<String> {
        let found = self.read("find_faces", json!({ "part": part, "surface": "cylinder" }));
        let faces = found["faces"].as_array().unwrap().iter();
        let mut names: Vec<String> = faces
            .map(|face| face["name"].as_str().unwrap().to_owned())
            .collect();
        names.sort();
        names
    }
}

fn part<'a>(slices: &'a Slices, id: &str) -> &'a PartView {
    slices.parts.iter().find(|part| part.id == id).unwrap()
}

fn volume(slices: &Slices, id: &str) -> f64 {
    part(slices, id).weight.as_ref().unwrap().volume_mm3
}

/// `corners` seen in a mirror that stands across Y.
fn seen([low, high]: [[f64; 3]; 2]) -> [[f64; 3]; 2] {
    [[low[0], -high[1], low[2]], [high[0], -low[1], high[2]]]
}

fn assert_close(is: [[f64; 3]; 2], expected: [[f64; 3]; 2], what: &str) {
    for (is, expected) in is.iter().flatten().zip(expected.iter().flatten()) {
        assert!(
            (is - expected).abs() < 1e-6,
            "{what}: {is} is not {expected}"
        );
    }
}

/// A call the window's form makes, from `ui/tests/mirrored-by-hand.json`.
fn by_hand(what: &str) -> Vec<EditCall> {
    let calls: Value =
        serde_json::from_str(include_str!("../../../ui/tests/mirrored-by-hand.json")).unwrap();
    let call = &calls[what];
    vec![EditCall {
        tool: call["tool"].as_str().unwrap().to_owned(),
        input: call["input"].clone(),
    }]
}

fn hole(id: &str, kind: Value, at: [f64; 2]) -> (&'static str, Value) {
    let mut input = json!({ "part": LEFT, "id": id, "intent": "Holds the cover",
        "on": { "face": "shell.end" }, "at": [{ "id": "a", "at_mm": at }] });
    for (key, value) in kind.as_object().unwrap() {
        input[key] = value.clone();
    }
    ("add_hole", input)
}

/// A side pod with a slanted outer side, an insert's seat and an L, 90 mm to
/// the left of the car's middle.
fn left_pod() -> App {
    let mut app = App::new();
    app.make(&[
        (
            "create_part",
            json!({ "part": LEFT, "name": "Side pod left" }),
        ),
        (
            "add_sketch",
            json!({ "part": LEFT, "id": "outline", "intent": "Wide at its front, narrow at its rear",
                "on": { "plane": "XY" }, "entities": [
                    { "id": "inner", "line": { "from_mm": [-60, -20], "to_mm": [60, -20] } },
                    { "id": "front", "line": { "from_mm": [60, -20], "to_mm": [60, 25] } },
                    { "id": "outer", "line": { "from_mm": [60, 25], "to_mm": [-60, 5] } },
                    { "id": "rear", "line": { "from_mm": [-60, 5], "to_mm": [-60, -20] } }] }),
        ),
        (
            "add_extrude",
            json!({ "part": LEFT, "id": "shell", "intent": "The pod", "profile": "outline",
                "distance_mm": 12, "operation": "new" }),
        ),
        hole("seat", json!({ "kind": "heat_insert", "size": "M3x5.7" }), [40.0, 8.0]),
        (
            "add_text",
            json!({ "part": LEFT, "id": "label", "intent": "Tells the two apart",
                "on": { "face": "shell.end" }, "text": "L", "style": "engraved",
                "height_mm": 10, "depth_mm": 0.6, "at_mm": [0, -8] }),
        ),
        (
            "set_skeleton",
            json!({ "name": "floor", "plane": { "plane": "XY", "offset_mm": 15 } }),
        ),
        (
            "place_part",
            json!({ "part": LEFT, "on": { "skeleton": "floor" }, "offset_mm": [-30, 90, 0] }),
        ),
    ]);
    app
}

/// Done when: a hole added to the left side pod is in the right one at the
/// mirrored place, in one undo step, and the seat of a heat insert has the
/// same diameter to the last digit. The call is the one the form makes.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_hole_added_to_the_left_pod_is_in_the_right_one_where_a_mirror_shows_it() {
    let mut app = left_pod();
    let made = app.try_edit(&by_hand("make"));
    assert!(made.ok, "{:?}", made.error);
    assert_eq!(made.warnings, []);
    let slices = app.settle();
    let right = part(&slices, RIGHT);
    assert_eq!(right.follows.as_deref(), Some(LEFT));
    assert_eq!(part(&slices, LEFT).follows, None);

    // The same shape on the other side of the car, with the same seat.
    let place = |app: &mut App, id: &str| app.bbox(id, None, Some(id));
    let (left_at, right_at) = (place(&mut app, LEFT), place(&mut app, RIGHT));
    assert_close(right_at, seen(left_at), "where it stands");
    assert!(
        left_at[0][1] > 60.0 && right_at[1][1] < -60.0,
        "{right_at:?}"
    );
    let seat = "seat[a].wall";
    let seats = [LEFT, RIGHT].map(|id| app.radius(id, seat));
    assert_eq!(seats[0].to_bits(), seats[1].to_bits(), "{seats:?}");
    let seat_at = app.bbox(LEFT, Some(seat), None);
    assert_close(app.bbox(RIGHT, Some(seat), None), seen(seat_at), seat);

    // One change of the left one, and both have the hole.
    let steps = app.revision();
    let vent = hole(
        "vent",
        json!({ "kind": "plain", "diameter_mm": 6.5 }),
        [-35.0, -9.0],
    );
    let done = app.make(&[vent]);
    assert_eq!(app.revision(), steps + 1);
    let mut affected = done.affected.clone();
    affected.sort();
    assert_eq!(affected, [LEFT, RIGHT]);
    let vent = "vent[a].wall";
    let vent_at = app.bbox(LEFT, Some(vent), None);
    assert!(vent_at[1][1] < 0.0);
    assert_close(app.bbox(RIGHT, Some(vent), None), seen(vent_at), vent);
    let radii = [LEFT, RIGHT].map(|id| app.radius(id, vent));
    assert_eq!(radii[0].to_bits(), radii[1].to_bits(), "{radii:?}");
    // Both are checked, each for itself.
    let slices = app.settle();
    let checked: Vec<_> = slices.checks.iter().map(|c| c.part.as_str()).collect();
    assert_eq!(checked, [LEFT, RIGHT]);

    // One step back takes it out of both.
    app.undo();
    for id in [LEFT, RIGHT] {
        let faces = app.round_faces(id);
        assert!(faces.iter().any(|face| face == seat), "{faces:?}");
        assert!(!faces.iter().any(|face| face == vent), "{id}: {faces:?}");
    }
}

/// The link is in the project's files, and a part that goes its own way keeps
/// its shape and takes changes of its own.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_part_that_goes_its_own_way_keeps_its_shape_and_takes_its_own_holes() {
    let mut app = left_pod();
    assert!(app.try_edit(&by_hand("make")).ok);
    // It follows after the project was closed, too.
    app.settle();
    app.wb.close().unwrap();
    app.wb.open(&app.root, AT).unwrap();
    assert_eq!(part(&app.settle(), RIGHT).follows.as_deref(), Some(LEFT));

    let mut own = hole(
        "vent",
        json!({ "kind": "plain", "diameter_mm": 6.5 }),
        [-35.0, 9.0],
    );
    own.1["part"] = json!(RIGHT);
    // The loop of the R leaves a piece of its own of the face.
    own.1["on"]["expect"] = json!("all");
    let refused = app.try_edit(&[EditCall {
        tool: own.0.to_owned(),
        input: own.1.clone(),
    }]);
    let error = refused.error.unwrap();
    assert_eq!(error.reference.as_deref(), Some(LEFT));

    // What it lies on is its own, and nothing else is there to optimize.
    let optimized = app.make(&[("optimize_part", json!({ "part": RIGHT }))]);
    assert_eq!(optimized.affected, [RIGHT]);

    let slices = app.settle();
    let (was, stood) = (volume(&slices, RIGHT), app.bbox(RIGHT, None, Some(RIGHT)));
    assert!((was - volume(&slices, LEFT)).abs() > 0.1, "an R is no L");
    assert!(app.try_edit(&by_hand("free")).ok);
    let slices = app.settle();
    assert_eq!(part(&slices, RIGHT).follows, None);
    assert!((volume(&slices, RIGHT) - was).abs() < 1e-6);
    assert_close(app.bbox(RIGHT, None, Some(RIGHT)), stood, "where it stands");

    // Now each has its own holes. The face still looks along Z, so the point
    // is where it says.
    app.make(&[own]);
    let vent = "vent[a].wall";
    let [low, high] = app.bbox(RIGHT, Some(vent), None);
    let middle = [0, 1].map(|axis| (low[axis] + high[axis]) / 2.0);
    assert!((middle[0] + 35.0).abs() < 1e-6 && (middle[1] - 9.0).abs() < 1e-6);
    assert!(!app.round_faces(LEFT).iter().any(|face| face == vent));
}

/// ACW-243: a car needs a left and a right upright. The right one is the
/// mirror image of the ready-made part: every seat for a bearing and an
/// insert has the diameter it has on the left, at the mirrored spot, and it
/// prints as well.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_ready_made_upright_has_a_right_one_with_the_same_seats() {
    let mut app = App::new();
    let made =
        json!({ "ready_part": "front_upright", "part": "upright_left", "name": "Upright left" });
    app.make(&[("add_ready_part", made)]);
    app.make(&[(
        "mirror_part",
        json!({ "part": "upright_right", "of": "upright_left" }),
    )]);
    let slices = app.settle();
    let faces = app.round_faces("upright_left");
    assert_eq!(app.round_faces("upright_right"), faces);
    assert!(faces.len() > 5, "{faces:?}");
    for face in &faces {
        let radii = ["upright_left", "upright_right"].map(|id| app.radius(id, face));
        assert_eq!(radii[0].to_bits(), radii[1].to_bits(), "{face}: {radii:?}");
        let there = app.bbox("upright_left", Some(face), None);
        assert_close(
            app.bbox("upright_right", Some(face), None),
            seen(there),
            face,
        );
    }
    let found = |id: &str| {
        let checks = slices.checks.iter().find(|c| c.part == id).unwrap();
        let results = checks.results.iter();
        results
            .map(|result| (result.check, result.status))
            .collect::<Vec<_>>()
    };
    assert_eq!(found("upright_right"), found("upright_left"));
}

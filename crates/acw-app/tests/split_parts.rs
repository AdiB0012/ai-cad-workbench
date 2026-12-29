//! A chassis that is longer than the plate of its printer, printed in pieces
//! on the real geometry worker (F-803, F-507, AC-08; architecture, "Split
//! parts"): one click cuts it, each piece fits the plate with its joints and
//! its number, and an edit of the whole chassis reaches the pieces in the
//! same step.
//!
//! The tests need the geometry worker's Python in `ACW_PYTHON`, as those of
//! `rebuild.rs` do. Where the planner cuts a part is tested in
//! `acw-tools/src/split/plan.rs`, what the kernel makes of a cut in
//! `workers/tests/test_cut_piece.py`.

// Tests may unwrap (.claude/rules/rust.md).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use acw_app::geometry::{session, worker_spec};
use acw_app::turn::Halt;
use acw_app::workbench::{EditCall, EditResult, MeshState, Slices, Workbench};
use serde_json::{Value, json};

const AT: &str = "2026-12-30T10:00:00Z";
const WHOLE: &str = "chassis";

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

    fn try_edit(&mut self, calls: &[(&str, Value)]) -> EditResult {
        let calls: Vec<EditCall> = calls
            .iter()
            .map(|(tool, input)| EditCall {
                tool: (*tool).to_string(),
                input: input.clone(),
            })
            .collect();
        let based_on = self.revision();
        let done = self.wb.edit_all(&calls, "Edit", based_on, AT).unwrap();
        self.wb.publish();
        done
    }

    /// One change of the user's, in one step.
    fn make(&mut self, calls: &[(&str, Value)]) -> EditResult {
        let done = self.try_edit(calls);
        assert!(done.ok, "{:?}", done.error);
        done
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

    /// Deletes a part, with the click that confirms it.
    fn delete(&mut self, part: &str) -> EditResult {
        let based_on = self.revision();
        let input = json!({ "part": part });
        let done = self
            .wb
            .edit("delete_part", &input, "Delete", true, based_on, AT);
        self.wb.publish();
        done.unwrap()
    }

    fn undo(&mut self) {
        let based_on = self.revision();
        self.wb.undo(based_on, AT).unwrap();
        self.wb.publish();
    }

    fn volume(&mut self, part: &str) -> f64 {
        let found = self.read("mass_properties", json!({ "part": part }));
        found["volume_mm3"].as_f64().unwrap()
    }

    /// The box round a face of `part`, or round all of it.
    fn bbox(&mut self, part: &str, face: Option<&str>) -> [[f64; 3]; 2] {
        let mut input = json!({ "part": part, "what": "bbox" });
        if let Some(face) = face {
            input["refs"] = json!([{ "face": face }]);
        }
        let found = self.read("measure", input)["bbox_mm"].take();
        ["min", "max"].map(|corner| serde_json::from_value(found[corner].clone()).unwrap())
    }

    fn read(&mut self, tool: &str, input: Value) -> Value {
        let answer = self.wb.read(tool, &input, AT).unwrap();
        assert!(answer.ok, "{input}: {:?}", answer.error);
        Value::Object(answer.measure)
    }
}

/// A trough 486 mm long, 130 mm wide and 32 mm high, with walls of 6 mm, and
/// four holes for a motor plate round its middle.
fn chassis() -> App {
    let mut app = App::new();
    app.make(&[
        ("create_part", json!({ "part": WHOLE, "name": "Chassis" })),
        (
            "set_parameter",
            json!({ "name": "wall", "value": "6 mm" }),
        ),
        (
            "set_parameter",
            json!({ "name": "length", "value": "486 mm" }),
        ),
        (
            "add_sketch",
            json!({ "part": WHOLE, "id": "outline", "intent": "The room for the electronics",
                "on": { "plane": "XY" }, "entities": [
                    { "id": "floor", "rect": { "centre_mm": [{ "expr": "length / 2" }, 0], "length_mm": { "expr": "length" }, "width_mm": 130 } }] }),
        ),
        (
            "add_extrude",
            json!({ "part": WHOLE, "id": "tub", "intent": "The chassis", "profile": "outline",
                "distance_mm": 32, "operation": "new" }),
        ),
        (
            "add_shell",
            json!({ "part": WHOLE, "id": "hollow", "intent": "Open at the top",
                "open": [{ "face": "tub.end" }], "thickness_mm": { "expr": "wall" } }),
        ),
        (
            "add_hole",
            json!({ "part": WHOLE, "id": "motor", "intent": "Holds the motor plate",
                "on": { "face": "tub.start" }, "kind": "plain", "diameter_mm": 3.4,
                "at": [
                    { "id": "a", "at_mm": [{ "expr": "length / 2 - 10 mm" }, -20] },
                    { "id": "b", "at_mm": [{ "expr": "length / 2 + 10 mm" }, -20] },
                    { "id": "c", "at_mm": [{ "expr": "length / 2 - 10 mm" }, 20] },
                    { "id": "d", "at_mm": [{ "expr": "length / 2 + 10 mm" }, 20] }] }),
        ),
    ]);
    app
}

fn split(app: &mut App) -> EditResult {
    app.make(&[("split_part", json!({ "part": WHOLE }))])
}

fn part_ids(slices: &Slices) -> Vec<&str> {
    slices.parts.iter().map(|part| part.id.as_str()).collect()
}

fn codes(done: &EditResult) -> Vec<&str> {
    done.warnings.iter().map(|w| w.code.as_str()).collect()
}

/// Done when (AC-08): one click cuts the chassis into pieces that fit the
/// plate, joined and numbered, and the cut leaves the motor's holes alone.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn one_click_cuts_a_chassis_into_pieces_that_fit() {
    let mut app = chassis();
    let whole = app.volume(WHOLE);
    let started = Instant::now();
    let made = split(&mut app);
    // NF-01 leaves a tool of this kind a few seconds.
    assert!(started.elapsed() < Duration::from_secs(20));
    let measure = Value::Object(made.measure.clone());
    let pieces = measure["pieces"].as_array().unwrap();
    assert_eq!(pieces.len(), 2);
    for piece in pieces {
        assert_eq!(piece["fits"], true, "{piece}");
        assert!(piece["numbered"].is_string(), "{piece}");
        for mm in piece["size_mm"].as_array().unwrap() {
            assert!(mm.as_f64().unwrap() <= 256.0, "{piece}");
        }
    }
    assert_eq!(measure["cuts"].as_array().unwrap().len(), 1);
    assert_eq!(measure["joints"][0]["kind"], "pins");
    assert_eq!(codes(&made), ["FIT_UNCALIBRATED"; 2]);

    let slices = app.settle();
    let pin = "chassis_joint_1_2_pin";
    assert_eq!(part_ids(&slices), [WHOLE, "chassis_1", "chassis_2", pin]);
    // Together they are the chassis, but for the pin holes and the numbers.
    let [one, two] = ["chassis_1", "chassis_2"].map(|id| app.volume(id));
    let taken = whole - one - two;
    assert!((50.0..800.0).contains(&taken), "{taken}");
    // The holes for the pins lie on one line (within 0.3 mm of each other in
    // print; here to the last digit that is shown).
    for n in 1..=3 {
        let at = |app: &mut App, id: &str, side: &str| {
            let face = format!("chassis_joint_1_2_holes_{side}[p{n}].wall");
            let [low, high] = app.bbox(id, Some(&face));
            [1, 2].map(|i| f64::midpoint(low[i], high[i]))
        };
        let (a, b) = (
            at(&mut app, "chassis_1", "a"),
            at(&mut app, "chassis_2", "b"),
        );
        assert!(
            a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6),
            "{a:?} {b:?}"
        );
    }
}

/// An edit of the chassis is in its pieces in the same step, one step back
/// takes it out of all of them, and the joints follow the cut (F-804).
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn an_edit_of_the_chassis_reaches_its_pieces_and_their_joints() {
    let mut app = chassis();
    split(&mut app);
    let was = ["chassis_1", "chassis_2"].map(|id| app.volume(id));

    // A hole far from the cut changes the piece it is in and no joint.
    let vent = json!({ "part": WHOLE, "id": "vent", "intent": "Lets the motor breathe",
        "on": { "face": "tub.start" }, "kind": "plain", "diameter_mm": 20,
        "at": [{ "id": "a", "at_mm": [60, 0] }] });
    let done = app.make(&[("add_hole", vent)]);
    assert_eq!(codes(&done), [""; 0], "{:?}", done.warnings);
    let bored = std::f64::consts::PI * 100.0 * 6.0;
    let now = ["chassis_1", "chassis_2"].map(|id| app.volume(id));
    assert!((was[0] - now[0] - bored).abs() < 0.01, "{was:?} {now:?}");
    assert!((was[1] - now[1]).abs() < 1e-6, "{was:?} {now:?}");

    // A thicker wall makes another face at the cut, so the pins move.
    let pins = |app: &mut App| app.bbox("chassis_1", Some("chassis_joint_1_2_holes_a[p1].wall"));
    let stood = pins(&mut app);
    let revision = app.revision();
    let done = app.make(&[("set_parameter", json!({ "name": "wall", "value": "8 mm" }))]);
    assert_eq!(app.revision(), revision + 1);
    assert!(
        codes(&done).contains(&"JOINT_PLACED_ANEW"),
        "{:?}",
        done.warnings
    );
    assert_ne!(pins(&mut app), stood);
    app.settle();
    app.undo();
    assert_eq!(pins(&mut app), stood);
    app.settle();

    // A chassis that ends before the cut leaves its second piece empty.
    let refused = app.try_edit(&[(
        "set_parameter",
        json!({ "name": "length", "value": "200 mm" }),
    )]);
    let error = refused.error.unwrap();
    assert_eq!(error.part.as_deref(), Some(WHOLE), "{error:?}");
}

/// The pieces are in the project's files, and the split is taken back in one
/// step.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_split_lasts_in_the_files_until_it_is_taken_back() {
    let mut app = chassis();
    let whole = app.volume(WHOLE);
    split(&mut app);
    let pieces = ["chassis_1", "chassis_2"].map(|id| app.volume(id));
    app.settle();
    app.wb.close().unwrap();
    app.wb.open(&app.root, AT).unwrap();
    app.settle();
    assert_eq!(["chassis_1", "chassis_2"].map(|id| app.volume(id)), pieces);

    // A piece goes with the split, not on its own.
    let refused = app.delete("chassis_2");
    assert_eq!(refused.error.unwrap().reference.as_deref(), Some(WHOLE));
    app.make(&[("split_part", json!({ "part": WHOLE, "cuts": [] }))]);
    assert_eq!(part_ids(&app.settle()), [WHOLE]);
    assert!((app.volume(WHOLE) - whole).abs() < 1e-6);
    app.undo();
    assert_eq!(part_ids(&app.settle()).len(), 4);

    // The chassis takes them along when it goes.
    let gone = app.delete(WHOLE);
    assert!(gone.ok, "{:?}", gone.error);
    let gone = Value::Object(gone.measure);
    assert_eq!(gone["pieces_removed"].as_array().unwrap().len(), 3);
    assert_eq!(app.settle().parts.len(), 0);
}

/// Cuts that somebody names: one that follows a parameter, and one that goes
/// through one side of it alone.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_cuts_of_a_call_go_where_it_says_and_no_further() {
    let mut app = chassis();
    let made = app.make(&[(
        "split_part",
        json!({ "part": WHOLE, "cuts": [
            { "id": "middle", "across": "X", "at_mm": { "expr": "length / 2" }, "joint": "screw_flange" },
            { "id": "keel", "across": "Y", "at_mm": 0, "within": [{ "cut": "middle", "side": "after" }] },
        ] }),
    )]);
    let measure = Value::Object(made.measure.clone());
    assert_eq!(measure["pieces"].as_array().unwrap().len(), 3, "{measure}");
    assert_eq!(measure["cuts"][0]["at_mm"], 243.0);
    // Longer by 14 mm, and the first cut is still in the middle.
    app.make(&[(
        "set_parameter",
        json!({ "name": "length", "value": "500 mm" }),
    )]);
    let [low, high] = app.bbox("chassis_1", None);
    assert!(high[0] - low[0] >= 250.0 - 1e-6, "{low:?} {high:?}");
    // One through nothing, and one that leaves the rim loose.
    for (cut, field) in [
        (
            json!({ "id": "c", "across": "X", "at_mm": 900 }),
            "cuts[0].at_mm",
        ),
        (
            json!({ "id": "c", "across": "Z", "at_mm": 100 }),
            "cuts[0].at_mm",
        ),
    ] {
        let refused = app.try_edit(&[("split_part", json!({ "part": WHOLE, "cuts": [cut] }))]);
        assert_eq!(refused.error.unwrap().field.as_deref(), Some(field));
    }
}

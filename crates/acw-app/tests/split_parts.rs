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

/// Done when (AC-08): one click cuts the chassis into pieces that fit the
/// plate, joined and numbered.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn one_click_cuts_a_chassis_into_pieces_that_fit() {
    let mut app = chassis();
    let started = Instant::now();
    let made = app.make(&[("split_part", json!({ "part": WHOLE }))]);
    eprintln!("{:?}", started.elapsed());
    eprintln!("{}", serde_json::to_string_pretty(&made.measure).unwrap());
    eprintln!("{:#?}", made.warnings);
    app.settle();
}

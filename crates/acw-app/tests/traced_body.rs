//! A nose cone along lines traced on blueprints, as the app builds it with
//! the real geometry worker (F-700, F-101, F-103; Appendix A, 2.52). The car
//! is the invented one of the golden project `imports`. What the finished
//! solid measures is read from its exported mesh, so nothing here goes by the
//! number the app itself reports. The worker's own tests of a loft with
//! guides are in `workers/tests/test_guided.py`.
//!
//! The tests need the geometry worker's Python, named by `ACW_PYTHON` (see
//! `rebuild.rs`).

// Tests may unwrap (.claude/rules/rust.md).
#![allow(clippy::unwrap_used, clippy::expect_used)]

// The other tests use the rest of it.
#[allow(dead_code)]
mod common;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use acw_app::geometry::{session, worker_spec};
use acw_app::imports::{self, Looker, Picked, TraceView};
use acw_app::turn::Halt;
use acw_app::workbench::{EditCall, EditResult, Slices, Workbench};
use common::golden;
use serde_json::{Value, json};

const AT: &str = "2026-12-30T10:00:00Z";

/// An open project with the picture of a car, 900 x 300 pixels.
struct App {
    wb: Workbench,
    picture: Picked,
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
        let files = std::fs::read_dir(golden("imports").join("references")).unwrap();
        let picture = files
            .map(|entry| entry.unwrap().path())
            .find(|path| path.extension().is_some_and(|ext| ext == "png"));
        let bytes = std::fs::read(picture.unwrap()).unwrap();
        let looker = Looker::default();
        let picked = imports::take(&looker, root.clone(), "car.png".to_owned(), bytes);
        let picture = tauri::async_runtime::block_on(picked).map_err(|failure| failure.code);
        Self {
            wb,
            picture: picture.unwrap(),
            root,
            _dir: dir,
        }
    }

    fn revision(&self) -> u64 {
        self.wb.snapshot().slices.project.unwrap().revision
    }

    fn done(&mut self, calls: &[(&str, Value)]) -> EditResult {
        let based_on = self.revision();
        let calls = edits(calls);
        let done = self.wb.edit_all(&calls, "Trace", based_on, AT).unwrap();
        self.wb.publish();
        assert!(done.ok, "{:?}", done.error);
        assert!(done.warnings.is_empty(), "{:?}", done.warnings);
        done
    }

    /// What the window shows once every part is rebuilt.
    fn settle(&mut self) -> Slices {
        let started = Instant::now();
        self.wb.publish();
        while self.wb.build_view() {
            self.wb.publish();
            assert!(started.elapsed() < Duration::from_secs(300));
        }
        self.wb.publish();
        self.wb.snapshot().slices
    }

    /// The part's solid, as triangles.
    fn solid(&mut self) -> Vec<Triangle> {
        let input = json!({ "part": "nose", "format": "stl" });
        let done = self.wb.export("export", &input, "Export", false, AT);
        let done = done.unwrap();
        assert!(done.ok, "{:?}", done.error);
        let file = self.root.join(done.measure["file"].as_str().unwrap());
        let bytes = std::fs::read(file).unwrap();
        let number = |at: usize| f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()).into();
        let corner = |at: usize| [number(at), number(at + 4), number(at + 8)];
        (84..bytes.len())
            .step_by(50)
            .map(|at| [corner(at + 12), corner(at + 24), corner(at + 36)])
            .collect()
    }
}

type Triangle = [[f64; 3]; 3];

fn edits(calls: &[(&str, Value)]) -> Vec<EditCall> {
    let edit = |(tool, input): &(&str, Value)| EditCall {
        tool: (*tool).to_string(),
        input: input.clone(),
    };
    calls.iter().map(edit).collect()
}

/// Where `solid` is cut by the plane at `at` along `axis`, as pieces of its
/// outline.
fn cut(solid: &[Triangle], axis: usize, at: f64) -> Vec<[[f64; 3]; 2]> {
    let meets = |a: [f64; 3], b: [f64; 3]| {
        let (from, to) = (a[axis] - at, b[axis] - at);
        ((from < 0.0) != (to < 0.0)).then(|| {
            let share = from / (from - to);
            std::array::from_fn(|i| a[i] + (b[i] - a[i]) * share)
        })
    };
    let piece = |[a, b, c]: &Triangle| {
        let ends: Vec<[f64; 3]> = [(a, b), (b, c), (c, a)]
            .iter()
            .filter_map(|(from, to)| meets(**from, **to))
            .collect();
        <[[f64; 3]; 2]>::try_from(ends).ok()
    };
    solid.iter().filter_map(piece).collect()
}

/// Every height at which a section has its outline at `y`, from low to high.
fn heights(section: &[[[f64; 3]; 2]], y: f64) -> Vec<f64> {
    let mut found: Vec<f64> = section
        .iter()
        .filter(|[a, b]| (a[1] < y) != (b[1] < y))
        .map(|[a, b]| a[2] + (b[2] - a[2]) * (y - a[1]) / (b[1] - a[1]))
        .collect();
    found.sort_by(f64::total_cmp);
    found
}

/// How far across the line lies at `x`: its height, or its side.
fn reach(line: &TraceView, across: usize, x: f64) -> f64 {
    let next = line.curve_mm.partition_point(|at| at[0] < x);
    let [a, b] = [line.curve_mm[next - 1], line.curve_mm[next]];
    a[across] + (b[across] - a[across]) * (x - a[0]) / (b[0] - a[0])
}

/// The blueprints of a car at 1:7, its axles 3600 mm apart. One picture
/// stands for both views, since only the places of the points count here.
fn blueprints(picture: &Picked) -> Vec<(&'static str, Value)> {
    let laid = |id: &str, plane: &str, level: u32| {
        json!({ "id": id, "blueprint": { "file": picture.file, "plane": plane,
            "from_px": [200, level], "to_px": [700, level], "apart_mm": 3600,
            "full_size": true, "opacity_pct": 60 } })
    };
    vec![
        ("create_part", json!({ "part": "nose" })),
        ("set_scale", json!({ "one_to": 7 })),
        (
            "keep_reference",
            json!({ "file": picture.file, "name": picture.name, "bytes": picture.bytes,
                "size_px": picture.size_px, "source": "Drawn for this repository",
                "license": "Apache-2.0", "may_share": true }),
        ),
        ("set_blueprint", laid("side_view", "XZ", 220)),
        ("set_blueprint", laid("top_view", "XY", 150)),
    ]
}

fn trace(id: &str, edge: &str, points: &[[f64; 2]]) -> (&'static str, Value) {
    let view = ["top_view", "side_view"][usize::from(edge != "side")];
    (
        "trace_line",
        json!({ "part": "nose", "id": id, "intent": "An edge of the nose, as the drawing shows it",
            "blueprint": view, "edge": edge, "points_px": points }),
    )
}

/// The clicks along the nose of the car: its tip is at the pixel 40.
const UPPER: [[f64; 2]; 6] = [
    [40.0, 206.0],
    [42.5, 199.5],
    [60.0, 190.0],
    [120.0, 180.0],
    [190.0, 172.5],
    [260.0, 158.0],
];
const LOWER: [[f64; 2]; 5] = [
    [40.0, 206.0],
    [43.0, 211.0],
    [70.0, 214.5],
    [160.0, 214.0],
    [260.0, 216.0],
];
const SIDE: [[f64; 2]; 6] = [
    [40.0, 150.0],
    [42.0, 141.0],
    [62.0, 131.5],
    [130.0, 124.0],
    [200.0, 113.0],
    [260.0, 96.0],
];

/// The ticket's own measure of done (ACW-148): the body lies within 0.5 mm of
/// each line all along, does not twist, and has a wall of 1.2 mm.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_nose_cone_stays_on_the_traced_lines() {
    let mut app = App::new();
    let mut calls = blueprints(&app.picture);
    calls.extend([
        trace("upper", "top", &UPPER),
        trace("lower", "bottom", &LOWER),
        trace("left", "side", &SIDE),
    ]);
    app.done(&calls);
    let made = app.done(&[(
        "add_traced_body",
        json!({ "part": "nose", "id": "skin", "intent": "The nose", "wall_mm": 1.2,
            "sections": [{ "id": "tip", "at_mm": -160, "shape": "round" },
                { "id": "front_of_cockpit", "at_mm": 40, "shape": "boxy" }] }),
    )]);
    let slices = app.settle();
    let traces = slices.imports.traces;
    let solid = app.solid();

    // The drawing at 1:7: 500 pixels are 3600 mm of the real car.
    let mm = 3600.0 / 7.0 / 500.0;
    let ends = ["from_mm", "to_mm"].map(|key| made.measure[key].as_f64().unwrap());
    assert!((ends[1] - 60.0 * mm).abs() < 0.01, "{ends:?}");
    assert!((0.0..4.0).contains(&(ends[0] + 160.0 * mm)), "{ends:?}");
    let [upper, lower, left] = &traces[..] else {
        panic!("{traces:?}")
    };
    for step in 1..200 {
        let x = ends[0] + (ends[1] - ends[0]) * f64::from(step) / 200.0;
        let section = cut(&solid, 0, x);
        let reaches = |i: usize| {
            let all = section.iter().flatten().map(|at| at[i]);
            let low = all.clone().fold(f64::INFINITY, f64::min);
            [low, all.fold(f64::NEG_INFINITY, f64::max)]
        };
        let [bottom, top] = reaches(2);
        let [right, wide] = reaches(1);
        let side = reach(left, 1, x);
        for off in [
            top - reach(upper, 2, x),
            bottom - reach(lower, 2, x),
            wide - side,
            right + side,
        ] {
            assert!(off.abs() < 0.5, "{off} mm off at {x} mm");
        }
        // A section that had turned would stand higher on one side.
        let shoulder = |share: f64| *heights(&section, side * share).last().unwrap();
        for share in [0.4, 0.8] {
            let leans = shoulder(share) - shoulder(-share);
            assert!(leans.abs() < 0.1, "leans by {leans} mm at {x} mm");
        }
        // The wall over the middle, square to the line above it.
        if x > ends[0] + 5.0 && x < ends[1] - 5.0 {
            let up = heights(&section, 0.0);
            let slope = reach(upper, 2, x + 0.05) - reach(upper, 2, x - 0.05);
            let wall = (up[3] - up[2]) / (1.0 + (slope / 0.1).powi(2)).sqrt();
            assert!((wall - 1.2).abs() < 0.06, "a wall of {wall} mm at {x} mm");
        }
    }

    // The window says the same with each line, and where on it that is.
    for (line, across) in [(upper, 2), (lower, 2), (left, 1)] {
        let [body] = &line.bodies[..] else {
            panic!("{line:?}")
        };
        assert_eq!(body.feature, "skin");
        assert!(body.off_mm <= 0.05, "{body:?}");
        assert!((body.at_mm[across] - reach(line, across, body.at_mm[0])).abs() < 1e-6);
        assert_eq!(
            line.blueprint.as_deref(),
            Some(["", "top_view", "side_view"][across])
        );
    }
    for (at, was) in upper.points_px.iter().zip(UPPER) {
        assert!((at[0] - was[0]).hypot(at[1] - was[1]) < 2e-3, "{at:?}");
    }
}

/// A line drawn anew: the form shows it before it is kept, with the body along
/// it, and the body follows it (F-205, F-105).
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_body_follows_a_line_that_is_drawn_anew() {
    let mut app = App::new();
    let mut calls = blueprints(&app.picture);
    calls.extend([
        trace("upper", "top", &UPPER),
        trace("left", "side", &SIDE),
        (
            "add_traced_body",
            json!({ "part": "nose", "id": "skin", "intent": "The nose", "flat_at_mm": 4,
                "wall_mm": 1.2, "from_mm": -150 }),
        ),
    ]);
    app.done(&calls);
    app.settle();

    let mut higher = UPPER;
    higher[4][1] -= 12.0;
    let again = [trace("upper", "top", &higher)];
    let based_on = app.revision();
    let draft = app.wb.preview_all(&edits(&again), based_on, AT).unwrap();
    assert!(draft.result.ok, "{:?}", draft.result.error);
    let drawn = draft.preview.unwrap().traces.unwrap();
    // 12 pixels of the drawing at 1:7.
    let moved =
        |traces: &[TraceView], was: &TraceView| reach(&traces[0], 2, -10.3) - reach(was, 2, -10.3);
    let was = app.wb.snapshot().slices.imports.traces;
    assert!((moved(&drawn, &was[0]) - 12.34).abs() < 0.05);
    assert_eq!(drawn[0].bodies.len(), 1);

    let top = |app: &mut App| {
        let section = cut(&app.solid(), 0, -10.3);
        *heights(&section, 0.0).last().unwrap()
    };
    let before = top(&mut app);
    app.done(&again);
    let after = top(&mut app);
    assert!((after - before - 12.34).abs() < 0.2, "{before} to {after}");
    // Open underneath, where it is flat: nothing closes it at 4 mm.
    let section = cut(&app.solid(), 0, -10.3);
    assert_eq!(heights(&section, 0.0).len(), 2);
}

/// The body ends where its lines do, also when one is drawn anew and shorter:
/// the worker takes no guide that is shorter than its loft (F-700, F-101).
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_body_ends_where_a_line_that_is_drawn_anew_does() {
    let mut app = App::new();
    let mut calls = blueprints(&app.picture);
    calls.extend([
        trace("upper", "top", &UPPER),
        trace("lower", "bottom", &LOWER),
        trace("left", "side", &SIDE),
        (
            "add_traced_body",
            json!({ "part": "nose", "id": "skin", "intent": "The nose", "wall_mm": 1.2,
                "sections": [{ "id": "front_of_cockpit", "at_mm": 10, "shape": "boxy" }] }),
        ),
    ]);
    app.done(&calls);
    let mm = 3600.0 / 7.0 / 500.0;
    // The pixel 200 is at X 0.
    for end in [260.0, 230.0, 250.0] {
        let mut upper = UPPER;
        upper[5][0] = end;
        app.done(&[trace("upper", "top", &upper)]);
        let traces = app.settle().imports.traces;
        for line in &traces {
            assert!(line.followed && line.bodies[0].off_mm <= 0.05, "{line:?}");
        }
        let solid = app.solid();
        let furthest = solid.iter().flatten().map(|at| at[0]);
        let furthest = furthest.fold(f64::NEG_INFINITY, f64::max);
        let to = (end - 200.0) * mm;
        assert!((furthest - to).abs() < 0.02, "{furthest} for {to}");
        // Open at that end, with a wall on both sides of the hollow.
        let section = cut(&solid, 0, furthest - 0.5);
        assert_eq!(heights(&section, 0.0).len(), 4);
    }
}

/// The calls the window's two forms make, which `ui/src/lib/menu/trace.test.ts`
/// holds them to: a line into a new part, one beside it, and a body with a
/// section the user named.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn what_the_forms_send_makes_a_body() {
    let text = include_str!("../../../ui/tests/traced-by-hand.json");
    let by_hand: Value = serde_json::from_str(text).unwrap();
    let steps = |of: &Value| serde_json::from_value::<Vec<EditCall>>(of.clone()).unwrap();
    let mut app = App::new();
    let laid = blueprints(&app.picture);
    app.done(&laid);
    let sent = [&by_hand["lines"][0], &by_hand["lines"][1], &by_hand["body"]];
    for calls in sent.map(steps) {
        let draft = app.wb.preview_all(&calls, app.revision(), AT).unwrap();
        assert!(draft.result.ok, "{:?}", draft.result.error);
        let done = app.wb.edit_all(&calls, "By hand", app.revision(), AT);
        assert!(done.unwrap().ok);
        app.wb.publish();
    }
    let slices = app.settle();
    let near = |line: &TraceView| (line.part == "body").then_some(line.bodies.len());
    let near: Vec<_> = slices.imports.traces.iter().map(near).collect();
    assert_eq!(near, [Some(1), Some(1)]);
    let part = slices.parts.iter().find(|part| part.id == "body").unwrap();
    let ids: Vec<&str> = part.features.iter().map(|f| f.id.as_str()).collect();
    assert!(ids.contains(&"body_front_of_cockpit"), "{ids:?}");
}

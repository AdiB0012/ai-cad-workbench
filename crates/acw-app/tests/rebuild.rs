//! A part rebuilds through the core and the real geometry worker (F-104,
//! NF-02, NF-09).
//!
//! The tests need the geometry worker's Python, named by `ACW_PYTHON`: a
//! runtime staged with `workers/stage_runtime.py`. CI runs them in the
//! installer job on Linux, which stages one. Locally:
//!
//! ```text
//! ACW_PYTHON=target/python-runtime/python/bin/python3 \
//!     cargo test -p acw-app --test rebuild -- --ignored --nocapture
//! ```

// Tests may unwrap (.claude/rules/rust.md).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use acw_app::geometry::{WorkerGeometry, worker_spec};
use acw_core::Transactions;
use acw_core::transaction::NoJournal;
use acw_store::session::load_state;
use acw_store::{Project, layout};
use acw_tools::{
    CommandPath, CoreExecutor, Envelope, ErrorCode, MemoryLog, Registry, Request, Sinks,
};
use acw_workers::Supervisor;
use serde_json::{Value, json};

/// NF-02: a part with up to 50 features rebuilds in under 2 s.
const BUDGET: Duration = Duration::from_secs(2);

fn golden(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../golden")
        .join(name)
        .join("project")
}

/// Opening a project writes its folders, so the test opens a copy.
fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// The golden project `name` with the real worker behind its gate, which
/// writes meshes to the project's cache as the app's does.
fn open(name: &str, scratch: &Path) -> CommandPath {
    let python = std::env::var_os("ACW_PYTHON").expect("set ACW_PYTHON to the worker's Python");
    let root = scratch.join(name);
    copy_dir(&golden(name), &root);
    let state = load_state(&Project::open(&root).unwrap()).unwrap();
    let runtime = tauri::async_runtime::handle().inner().clone();
    let supervisor = {
        let _entered = runtime.enter();
        let mut spec = worker_spec(PathBuf::from(python), None);
        // The first rebuild waits for the kernel to load.
        spec.call_limit = Duration::from_secs(180);
        Supervisor::new([spec])
    };
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(
            WorkerGeometry::new(Arc::new(supervisor), runtime)
                .with_meshes(&layout::mesh_dir(&root)),
        ),
        Transactions::new(state, 1),
    )
}

fn set(path: &mut CommandPath, name: &str, value: &str) -> (Envelope, Duration) {
    let input = json!({ "name": name, "value": value });
    let based_on = path.transactions().revision();
    let started = Instant::now();
    let envelope = path.hand(
        Request {
            tool: "set_parameter",
            input: &input,
            confirmation: None,
            at: "2026-12-18T10:00:00Z",
        },
        "edit",
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    );
    (envelope, started.elapsed())
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn fifty_features_rebuild_within_the_budget_through_the_core() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("fifty", scratch.path());
    // The first edit starts the worker and waits for its kernel.
    let (warm, _) = set(&mut path, "deck_t", "4.5 mm");
    assert!(warm.ok, "{warm:?}");
    // The plate's thickness feeds the first features, so all 50 replay:
    // the worst case (architecture, "Performance budgets").
    let mut times = Vec::new();
    for value in ["5 mm", "5.5 mm", "6 mm"] {
        let (edit, took) = set(&mut path, "deck_t", value);
        assert!(edit.ok, "{edit:?}");
        times.push(took);
    }
    times.sort();
    let median = times[1];
    eprintln!(
        "NF-02 through the core: 50 features rebuilt in {:.3} s (median of {:?}; budget {} s)",
        median.as_secs_f64(),
        times,
        BUDGET.as_secs()
    );
    assert!(median < BUDGET);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn an_edit_that_breaks_the_part_is_refused_at_the_feature() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("fifty", scratch.path());
    // A corner radius wider than half the deck: the fillet fails.
    let (refused, _) = set(&mut path, "corner_r", "60 mm");
    assert!(!refused.ok);
    let err = refused.error.unwrap();
    assert_eq!(err.code, ErrorCode::KernelFailed, "{err}");
    assert_eq!(err.part.as_deref(), Some("deck"));
    assert_eq!(err.feature.as_deref(), Some("corners"));
    assert_eq!(path.transactions().revision(), 1);
    // The core stops a request it cannot make before the worker sees it.
    let (refused, _) = set(&mut path, "standoff_h", "0 mm");
    let err = refused.error.unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput, "{err}");
    assert_eq!(err.part.as_deref(), Some("deck"));
    assert_eq!(err.feature.as_deref(), Some("standoff0"));
    assert_eq!(err.field.as_deref(), Some("distance"));
    // And a good edit still goes through.
    let (edit, _) = set(&mut path, "corner_r", "8 mm");
    assert!(edit.ok, "{edit:?}");
    assert_eq!(path.transactions().revision(), 2);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_groove_that_splits_the_top_is_reported_as_a_moved_reference() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("split", scratch.path());
    let moved = |envelope: &Envelope| -> Vec<String> {
        assert!(envelope.ok, "{envelope:?}");
        envelope
            .warnings
            .iter()
            .map(|w| {
                assert_eq!(w.code, "REF_MOVED");
                assert_eq!(w.part.as_deref(), Some("grooved"));
                format!(
                    "{} {}: {}",
                    w.feature.as_deref().unwrap(),
                    w.reference.as_deref().unwrap(),
                    w.message.as_deref().unwrap()
                )
            })
            .collect()
    };
    // The groove runs out at the back, so the top is two faces now, and the
    // chamfer of its front edges takes both (F-106; Appendix B, 5.4).
    let (longer, _) = set(&mut path, "slot_l", "45 mm");
    assert_eq!(
        moved(&longer),
        ["edge base.end: it resolved to 1 face before this change and to 2 faces now"]
    );
    // A groove that is only deeper moves no reference.
    let (deeper, _) = set(&mut path, "slot_depth", "3 mm");
    assert!(moved(&deeper).is_empty());
    let (shorter, _) = set(&mut path, "slot_l", "30 mm");
    assert_eq!(
        moved(&shorter),
        ["edge base.end: it resolved to 2 faces before this change and to 1 face now"]
    );
    assert_eq!(path.transactions().revision(), 4);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_hand_edit_of_a_feature_is_measured_on_the_worker_s_rebuild() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("split", scratch.path());
    let based_on = path.transactions().revision();
    // F-107: the slot's own depth, not the parameter it was built with.
    let edited = path.hand(
        Request {
            tool: "set_feature",
            input: &json!({ "part": "grooved", "id": "slot", "set": { "distance_mm": 3 } }),
            confirmation: None,
            at: "2026-12-18T10:00:00Z",
        },
        "edit",
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    );
    assert!(edited.ok, "{edited:?}");
    // The 60 x 40 x 6 mm plate loses a 4 x 29 x 3 mm slot and the 0.5 mm
    // chamfer of its front edge either side of the slot: 14400 - 348 - 7.
    // The golden part, with a 2 mm slot, is 14161 mm³.
    let close = |key: &str, want: f64| {
        let got = edited.measure[key].as_f64().unwrap();
        assert!((got - want).abs() <= 14_400.0 * 1e-4, "{key}: {got}");
    };
    close("volume_mm3", 14_045.0);
    close("volume_change_mm3", -116.0);
    let size: Vec<f64> = edited.measure["bbox_mm"]["size"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    for (got, want) in size.iter().zip([60.0, 40.0, 6.0]) {
        assert!((got - want).abs() <= want * 1e-4, "size {size:?}");
    }
    // A deeper slot keeps its names, so the edit made none.
    assert_eq!(edited.measure["faces_made"], json!([]));
    let graph = path.transactions().state().part("grooved").unwrap();
    assert_eq!(graph["features"][3]["distance"], "3 mm");
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_rebuild_writes_the_part_s_mesh_to_the_project_s_cache() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("fifty", scratch.path());
    let meshes = layout::mesh_dir(&scratch.path().join("fifty"));
    let files = || -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = std::fs::read_dir(&meshes)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        found.sort();
        found
    };
    let (edit, _) = set(&mut path, "deck_t", "4.5 mm");
    assert!(edit.ok, "{edit:?}");
    // The first edit after opening also rebuilds the state before it, for
    // the reference check: one mesh for each state of the deck's body.
    let written = files();
    assert_eq!(written.len(), 2, "{written:?}");
    for file in &written {
        let bytes = std::fs::read(file).unwrap();
        assert_eq!(&bytes[..4], b"ACWM");
        // Named after its bytes (AD-05): 64 hex digits.
        let name = file.file_stem().unwrap().to_str().unwrap();
        assert_eq!(name.len(), 64);
        assert!(name.bytes().all(|b| b.is_ascii_hexdigit()));
    }
    // Going back to a state the deck held writes nothing new.
    let (back, _) = set(&mut path, "deck_t", "4 mm");
    assert!(back.ok, "{back:?}");
    assert_eq!(files(), written);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn an_opened_part_is_built_for_the_view_and_its_mesh_is_served() {
    use acw_app::mesh;
    use acw_app::workbench::{MeshState, Workbench};

    let python = std::env::var_os("ACW_PYTHON").expect("set ACW_PYTHON to the worker's Python");
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().join("fifty");
    copy_dir(&golden("fifty"), &root);
    let runtime = tauri::async_runtime::handle().inner().clone();
    let supervisor = {
        let _entered = runtime.enter();
        let mut spec = worker_spec(PathBuf::from(python), None);
        spec.call_limit = Duration::from_secs(180);
        Arc::new(Supervisor::new([spec]))
    };
    let mut wb = Workbench::new();
    wb.set_geometry(Arc::new(move |project: &Path| {
        Box::new(
            WorkerGeometry::new(Arc::clone(&supervisor), runtime.clone())
                .with_meshes(&layout::mesh_dir(project)),
        )
    }));
    wb.open(&root, "2026-12-18T10:00:00Z").unwrap();
    wb.publish();
    assert!(wb.view_waiting());
    assert!(wb.build_view());
    wb.publish();
    let meshes = wb.snapshot().slices.meshes;
    assert_eq!(meshes.len(), 1);
    assert_eq!(meshes[0].state, MeshState::Ready, "{:?}", meshes[0].error);
    let body = &meshes[0].bodies[0];
    assert!(body.triangles > 0);
    assert!(body.faces.iter().any(|names| !names.is_empty()));
    // The viewport loads it through the scheme, as bytes.
    let (status, bytes) = mesh::serve(Some(&root), &format!("/{}", body.handle));
    assert_eq!(status, tauri::http::StatusCode::OK);
    assert_eq!(&bytes[..4], b"ACWM");
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_part_is_measured_on_the_worker_from_its_named_faces() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("bracket", scratch.path());
    let mut measure = |input: Value| {
        path.read(
            Request {
                tool: "measure",
                input: &input,
                confirmation: None,
                at: "2026-12-18T10:00:00Z",
            },
            &mut MemoryLog::default(),
        )
    };
    let close = |got: &Value, want: f64| {
        let got = got.as_f64().unwrap();
        assert!((got - want).abs() < 1e-6, "{got} is not {want}");
    };
    // F-109: the plate is plate_t thick, and the pocket's wall is a 10 mm circle.
    let thick = measure(json!({ "part": "base_plate", "what": "distance",
        "refs": [{ "face": "plate.start" }, { "face": "plate.end" }] }));
    assert!(thick.ok, "{thick:?}");
    close(&thick.measure["distance_mm"], 4.0);
    let wall = measure(json!({ "part": "base_plate", "what": "radius",
        "refs": [{ "face": "pocket.side[c]" }] }));
    assert!(wall.ok, "{wall:?}");
    close(&wall.measure["radius_mm"], 5.0);
    let flat = measure(json!({ "part": "base_plate", "what": "radius",
        "refs": [{ "face": "plate.start" }] }));
    let err = flat.error.unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.reference.as_deref(), Some("plate.start"));
    assert_eq!(err.tool.as_deref(), Some("measure@1"));
}

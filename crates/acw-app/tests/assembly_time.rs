//! How long the app takes with a project as large as a whole car (NF-03,
//! NF-07): 150 parts with 3,500 features, 1,000 bought parts among them. Its
//! folder is written by `tools/make_big_car.py`.
//!
//! The timing has this file to itself, as in `rebuild_time.rs`, and the two
//! tests here wait for each other: next to other rebuilds this would measure
//! how many of them the computer runs at once.
//!
//! It needs the geometry worker's Python in `ACW_PYTHON` (tests/rebuild.rs
//! says how to get it), as an absolute path:
//!
//! ```text
//! ACW_PYTHON=$PWD/target/python-runtime/python/bin/python3 \
//!     cargo test -p acw-app --test assembly_time -- --ignored --nocapture
//! ```

// Tests may unwrap (.claude/rules/rust.md).
#![allow(clippy::unwrap_used, clippy::expect_used)]
// The test prints what it measured to its own output; the app's lines
// pass the redaction filter (NF-13, crates/acw-app/clippy.toml).
#![allow(clippy::disallowed_macros)]

mod window;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use acw_app::pool;
use acw_print::Catalog;
use serde_json::{Value, json};
use tempfile::TempDir;
use window::Run;

/// NF-03: an assembly of 150 parts is rebuilt in under 10 s after one change.
const CHANGE: Duration = Duration::from_secs(10);
/// A command that alters no part works nothing out again, however many there
/// are: about 0.2 s in this debug build, 0.02 s in a release build. If it
/// looked at each part anew, it would take over ten times as long.
const CLICK: Duration = Duration::from_secs(1);

/// One of the two tests runs at a time.
static TURN: Mutex<()> = Mutex::new(());

struct Car {
    run: Run,
    _folder: TempDir,
}

impl Car {
    /// The app with a car of `parts` parts open and built on `workers`
    /// workers, and how long that took.
    fn open(parts: usize, workers: usize) -> (Self, Duration) {
        let folder = tempfile::tempdir().unwrap();
        let car = folder.path().join("car");
        make(&car, parts);
        pin(&car);
        let run = window::launch_with(folder.path(), None, workers, |_| {});
        let began = Instant::now();
        run.invoke("project_open", json!({ "folder": car.to_str().unwrap() }))
            .unwrap();
        run.all_built();
        let took = began.elapsed();
        let car = Self {
            run,
            _folder: folder,
        };
        (car, took)
    }

    /// Sets the wheelbase by hand, and says how long it took until the view
    /// showed the car with it.
    fn wheelbase(&self, value: &str) -> Duration {
        let began = Instant::now();
        self.run.edit(
            "set_parameter",
            json!({ "name": "wheelbase", "value": value }),
        );
        self.run.all_built();
        began.elapsed()
    }

    /// What the window shows of the model: a mesh's handle names its content.
    fn shown(&self) -> Value {
        let mut slices = self.run.slices();
        [
            "parts",
            "meshes",
            "places",
            "bought",
            "analysis",
            "collisions",
        ]
        .map(|slice| slices[slice].take())
        .into()
    }

    fn close(self) {
        self.run.close_for_good();
        self.run.stop();
    }
}

fn make(folder: &Path, parts: usize) {
    let python = std::env::var_os("ACW_PYTHON").expect("set ACW_PYTHON to the worker's Python");
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/make_big_car.py");
    let made = Command::new(python)
        .arg(script)
        .arg(folder)
        .args(["--parts", &parts.to_string()])
        .status();
    assert!(made.unwrap().success());
}

/// Makes the car in `folder` for the first printer and material of the app,
/// as "Made for" pins them. So its print checks run too, on the worker beside
/// those that rebuild, as they do for a user.
fn pin(folder: &Path) {
    let catalog = Catalog::builtin().unwrap();
    let selection = catalog.default_selection("bambu-lab-p1s").unwrap();
    let target = catalog.resolve(&selection).unwrap();
    let name = target.name();
    let lock = json!({ "schema_version": 1, "targets": { &name: target } });
    std::fs::write(folder.join("targets.lock"), lock.to_string()).unwrap();
    let project = folder.join("project.toml");
    let text = std::fs::read_to_string(&project).unwrap();
    std::fs::write(project, format!("{text}target = {name:?}\n")).unwrap();
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_car_of_150_parts_is_rebuilt_within_the_budget() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let (car, opened) = Car::open(150, pool::size());
    let meshes = car.run.slices()["meshes"].clone();
    let meshes = meshes.as_array().unwrap();
    assert_eq!(meshes.len(), 150);
    for mesh in meshes {
        assert!(mesh["error"].is_null(), "{mesh}");
    }

    // The new length alters 20 parts, and every part stands elsewhere. Each
    // is a length the worker has not met.
    let mut times = ["520 mm", "530 mm", "535 mm"].map(|value| car.wheelbase(value));
    times.sort();
    let median = times[1];
    // A click in the tree, with nothing to rebuild.
    let began = Instant::now();
    car.run.invoke("selection_clear", json!({})).unwrap();
    let click = began.elapsed();
    eprintln!(
        "NF-03 with {} workers: the car opened in {:.1} s; the wheelbase changed in {:.1} s \
         (median of {times:?}; budget {} s); a click took {click:?}",
        pool::size(),
        opened.as_secs_f64(),
        median.as_secs_f64(),
        CHANGE.as_secs(),
    );
    assert!(median < CHANGE);
    assert!(click < CLICK);
    car.close();
}

/// NF-09: it does not matter how many workers rebuild a car, nor which.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn four_workers_make_the_car_that_one_makes() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let [one, four] = [1, 4].map(|workers| {
        let (car, _) = Car::open(24, workers);
        assert_eq!(car.run.workers_running(), workers);
        let before = car.shown();
        car.wheelbase("527 mm");
        let after = car.shown();
        assert_ne!(before[1], after[1], "the change altered no mesh");
        car.close();
        [before, after]
    });
    assert_eq!(one, four);
}

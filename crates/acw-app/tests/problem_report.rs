//! ACW-158, "Done when" (NF-16): a crash of the geometry worker and one of
//! the app are both in a problem report, with the place in the code.
//!
//! The app that crashes is this test's own program, started once more: it
//! sets up its logs as the app does and dies in a function that cannot
//! unwind, as a callback from the window system would. The next start then
//! says so.
//!
//! The worker crashes for real: a read of address 0 in C code while it
//! rebuilds a part. That test needs the worker's Python in `ACW_PYTHON`
//! (tests/rebuild.rs says how to get it), as an absolute path, so it is
//! ignored in the normal run. From the repository's folder:
//!
//! ```text
//! ACW_PYTHON=$PWD/target/python-runtime/python/bin/python3 \
//!     cargo test --workspace --test problem_report -- --ignored
//! ```

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use acw_app::commands::Bench;
use acw_app::geometry::worker_spec;
use acw_app::problem_report::{ReportView, Reports, WindowInfo};
use acw_app::problems::{Problems, worker_log};
use acw_app::scrub::Scrub;
use acw_app::startup::StartClock;
use acw_app::workbench::{MeshState, PartMesh};
use acw_app::{Options, Shell, report};
use tauri::test::{MockRuntime, mock_builder, mock_context, noop_assets};
use tauri::{App, Manager};

/// The folder of the logs, for the program that dies.
const DIES_IN: &str = "ACW_TEST_DIES_IN";

/// A panic cannot leave this function: the program aborts.
extern "C" fn called_back() {
    panic!("no plate under the part");
}

/// The app that crashes, when [`crash_of_the_app`] starts it. In the normal
/// run it does nothing.
#[test]
fn the_app_that_dies() {
    let Some(logs) = std::env::var_os(DIES_IN) else {
        return;
    };
    report::redact_panics();
    let problems = Problems::new(Path::new(&logs), Scrub::system());
    report::keep(problems.clone());
    problems.start_run();
    acw_app::report!("the last words before it");
    called_back();
}

fn crash_of_the_app(logs: &Path) {
    let died = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "the_app_that_dies", "--nocapture"])
        .env(DIES_IN, logs)
        .output()
        .unwrap();
    assert!(!died.status.success(), "{died:?}");
}

/// The next start of the app, with the logs in `logs`.
fn app(logs: &Path) -> App<MockRuntime> {
    let mut shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
    shell.problems = Problems::new(logs, Scrub::system());
    shell.problems.start_run();
    acw_app::builder(mock_builder(), shell)
        .build(mock_context(noop_assets()))
        .unwrap()
}

fn report_of(app: &App<MockRuntime>) -> ReportView {
    let reports = app.state::<Reports>();
    tauri::async_runtime::block_on(reports.prepare(app.handle(), WindowInfo::default())).unwrap()
}

fn text<'a>(report: &'a ReportView, name: &str) -> &'a str {
    let file = report.files.iter().find(|file| file.name == name);
    &file.unwrap_or_else(|| panic!("no {name}")).text
}

#[test]
fn a_crash_of_the_app_is_told_at_the_next_start_and_is_in_the_report() {
    let dir = tempfile::TempDir::new().unwrap();
    crash_of_the_app(dir.path());
    let app = app(dir.path());
    let last = app.state::<Bench>().snapshot().slices.last_run.unwrap();
    assert!(last.crashed);

    let report = report_of(&app);
    let errors = text(&report, "errors.txt");
    let place = format!("panicked at {}:", file!().replace('\\', "/"));
    assert!(errors.replace('\\', "/").contains(&place), "{errors}");
    for kept in [
        "no plate under the part",
        // The function that called it.
        "called_back",
        "the last words before it",
        "the app crashed in the run that started ",
    ] {
        assert!(errors.contains(kept), "no {kept:?} in {errors}");
    }
}

/// The real worker, whose rebuild reads address 0 in C code.
const CRASHING_WORKER: &str = "
import ctypes, sys
import acw_geometry.server as server

def rebuild(id_, params, kernel):
    kernel.wait()
    ctypes.string_at(0)

server.rebuild = rebuild
sys.exit(server.main())
";

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_crash_of_the_worker_and_one_of_the_app_are_in_one_report() {
    let python = std::env::var_os("ACW_PYTHON").expect("set ACW_PYTHON to the worker's Python");
    let dir = tempfile::TempDir::new().unwrap();
    let logs = dir.path().join("logs");
    crash_of_the_app(&logs);
    let app = app(&logs);

    let mut spec = worker_spec(PathBuf::from(python), Some(worker_log(&logs)));
    spec.args = vec!["-I".into(), "-c".into(), CRASHING_WORKER.into()];
    spec.call_limit = Duration::from_secs(180);
    let bench = app.state::<Bench>();
    // The app's own wiring (geometry::start).
    let (supervisor, make) = acw_app::geometry::session(spec, 1, bench.worker_halt());
    let problems = app.state::<Shell>().problems.clone();
    supervisor.on_failure(move |err, said| problems.worker_failed(err, said));
    app.state::<Reports>().set_worker(supervisor);
    bench.set_geometry(make);
    let project = dir.path().join("fifty");
    copy_dir(&golden("fifty"), &project);
    bench
        .change(app.handle(), |wb, at| wb.open(&project, at))
        .unwrap();
    // The view rebuilds the part on a thread of its own.
    let asked = Instant::now();
    let failed = |mesh: &PartMesh| mesh.state == MeshState::Failed;
    while !bench.snapshot().slices.meshes.iter().any(failed) {
        assert!(asked.elapsed() < Duration::from_secs(120));
        std::thread::sleep(Duration::from_millis(50));
    }

    let report = report_of(&app);
    let errors = text(&report, "errors.txt");
    for kept in [
        // The app's.
        "no plate under the part",
        // The worker's: that it died, and the Python line it died in.
        "the geometry worker died during rebuild_part",
        "File \"<string>\", line 7 in rebuild",
    ] {
        assert!(errors.contains(kept), "no {kept:?} in {errors}");
    }
    assert!(text(&report, "geometry.txt").contains("geometry worker 0"));
    let facts = text(&report, "problem.txt");
    assert!(facts.contains("does not rebuild"), "{facts}");
}

fn golden(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../golden")
        .join(name)
        .join("project")
}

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

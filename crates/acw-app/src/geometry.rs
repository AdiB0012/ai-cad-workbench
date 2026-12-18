//! The geometry worker on the bundled Python (ACW-71, AD-19).
//!
//! The installer carries a pinned standalone CPython with build123d, OCP and
//! the `acw_geometry` package in the app's resource folder, under `python/`
//! (`workers/stage_runtime.py`). No system Python is needed. The worker runs
//! in isolated mode, so `PYTHON*` variables, the user's site-packages and
//! the current folder cannot change what it loads.
//!
//! In a debug build, `ACW_PYTHON` names another Python: one with the
//! packages of `workers/uv.lock` and the `acw_geometry` package, such as a
//! runtime staged into `target/`. A release build ignores it and always runs
//! the Python it ships with.
//!
//! `acw-app --check-geometry` starts the worker, waits until its kernel has
//! loaded and passed its self-test, prints a [`CheckReport`] and exits. CI
//! runs it on every installed package and records the times.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use acw_workers::{Supervisor, WorkerSpec};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::Error;

/// The environment variable that names a Python for development.
pub const PYTHON_ENV: &str = "ACW_PYTHON";
/// The geometry worker's name in the supervisor.
pub const WORKER: &str = "geometry";
/// How long a check waits for the kernel. A first start after install reads
/// several hundred megabytes of libraries from a cold disk.
pub const KERNEL_WAIT: Duration = Duration::from_secs(180);
/// How often a check asks whether the kernel has loaded.
const POLL: Duration = Duration::from_millis(50);
/// The heartbeat's time limit for the geometry worker. The kernel loads on a
/// thread while the worker answers `health`, but importing OCP holds the
/// interpreter for a moment; on a cold disk that is longer than the
/// supervisor's default of 2 s allows (slowest answer measured on Linux after
/// dropping the page cache: 0.36 s). A check fails when any answer takes
/// longer than this, so CI measures it on every installer.
pub const HEALTH_LIMIT: Duration = Duration::from_secs(10);

/// Exit code of a check whose worker started and whose kernel passed.
pub const EXIT_OK: i32 = 0;
/// Exit code of a check that found no Python, or whose worker or kernel
/// failed.
pub const EXIT_FAILED: i32 = 5;

/// The bundled Python inside the app's resource folder.
pub fn bundled_python(resource_dir: &Path) -> PathBuf {
    let dir = resource_dir.join("python");
    if cfg!(windows) {
        dir.join("python.exe")
    } else {
        dir.join("bin").join("python3")
    }
}

/// The Python the worker runs on: `env` when set and not empty, else the
/// bundled one.
pub fn python(resource_dir: &Path, env: Option<OsString>) -> PathBuf {
    match env {
        Some(path) if !path.is_empty() => PathBuf::from(path),
        _ => bundled_python(resource_dir),
    }
}

/// `ACW_PYTHON` in a debug build. A release build runs only the Python it
/// ships with, so no variable in the app's environment picks what the worker
/// executes.
pub fn python_override() -> Option<OsString> {
    if cfg!(debug_assertions) {
        std::env::var_os(PYTHON_ENV)
    } else {
        None
    }
}

/// How the supervisor runs the geometry worker on `python`.
pub fn worker_spec(python: PathBuf, log_file: Option<PathBuf>) -> WorkerSpec {
    let mut spec = WorkerSpec::new(WORKER, python);
    // -I: isolated mode. Python ignores PYTHON* variables, the user's
    // site-packages and the current folder.
    spec.args = ["-I", "-m", "acw_geometry"].map(String::from).to_vec();
    spec.log_file = log_file;
    spec.health_limit = HEALTH_LIMIT;
    spec
}

/// What `--check-geometry` prints: one JSON line.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CheckReport {
    /// From starting the worker until its first answer.
    pub start_ms: u64,
    /// From starting the worker until the kernel had loaded and built its
    /// test cube.
    pub kernel_ms: u64,
    /// The slowest `health` answer after the first, while the kernel
    /// loaded. The heartbeat restarts a worker that is slower than its
    /// `health_limit`.
    pub health_max_ms: u64,
    /// The worker's `health` result: worker build, Python, build123d and
    /// OCP versions, and the kernel's state.
    pub health: Map<String, Value>,
}

/// The kernel's state in a `health` result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kernel {
    Loading,
    Ready,
    Failed(String),
}

/// Reads the kernel's state from a `health` result.
pub fn kernel_state(health: &Value) -> Result<Kernel, Error> {
    match health.get("kernel").and_then(Value::as_str) {
        Some("loading") => Ok(Kernel::Loading),
        Some("ready") => Ok(Kernel::Ready),
        Some("failed") => Ok(Kernel::Failed(
            health
                .get("kernel_error")
                .and_then(Value::as_str)
                .unwrap_or("no reason given")
                .to_owned(),
        )),
        _ => Err(Error::Geometry(format!(
            "the worker's health answer has no kernel state: {health}"
        ))),
    }
}

/// Starts the worker, waits until the kernel is ready and stops the worker.
/// Every `health` answer after the first must come within the spec's
/// `health_limit`, as the heartbeat demands. Call it inside a Tokio runtime.
pub async fn check(spec: WorkerSpec, wait: Duration) -> Result<CheckReport, Error> {
    let health_limit = spec.health_limit;
    let supervisor = Supervisor::new([spec]);
    let result = check_with(&supervisor, wait, health_limit).await;
    supervisor.shutdown().await;
    result
}

async fn check_with(
    supervisor: &Supervisor,
    wait: Duration,
    health_limit: Duration,
) -> Result<CheckReport, Error> {
    let started = Instant::now();
    let worker_error = |err| Error::Geometry(format!("the geometry worker failed: {err}"));
    let mut health = supervisor
        .call_with_limit(WORKER, "health", json!({}), wait)
        .await
        .map_err(worker_error)?;
    let start_ms = millis(started.elapsed());
    let mut health_max = Duration::ZERO;
    loop {
        match kernel_state(&health)? {
            Kernel::Ready => break,
            Kernel::Failed(reason) => {
                return Err(Error::Geometry(format!(
                    "the geometry kernel did not load: {reason}"
                )));
            }
            Kernel::Loading if started.elapsed() >= wait => {
                return Err(Error::Geometry(format!(
                    "the geometry kernel did not load within {} s",
                    wait.as_secs()
                )));
            }
            Kernel::Loading => tokio::time::sleep(POLL).await,
        }
        let asked = Instant::now();
        health = supervisor
            .call_with_limit(WORKER, "health", json!({}), wait)
            .await
            .map_err(worker_error)?;
        let took = asked.elapsed();
        health_max = health_max.max(took);
        if took > health_limit {
            return Err(Error::Geometry(format!(
                "the worker answered health after {} ms while its kernel loaded; \
                 the heartbeat restarts it after {} ms",
                millis(took),
                millis(health_limit)
            )));
        }
    }
    let kernel_ms = millis(started.elapsed());
    let health = match health {
        Value::Object(map) => map,
        other => {
            return Err(Error::Geometry(format!(
                "the worker's health answer is not an object: {other}"
            )));
        }
    };
    Ok(CheckReport {
        start_ms,
        kernel_ms,
        health_max_ms: millis(health_max),
        health,
    })
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// `--check-geometry`: finds the Python, runs [`check`], prints the report
/// or the reason it failed, and returns the exit code.
pub fn run_check(package_info: &tauri::PackageInfo) -> i32 {
    let resource_dir =
        match tauri::utils::platform::resource_dir(package_info, &tauri::Env::default()) {
            Ok(dir) => dir,
            Err(err) => {
                eprintln!("the app's resource folder is unknown: {err}");
                return EXIT_FAILED;
            }
        };
    let python = python(&resource_dir, python_override());
    if !python.exists() {
        eprintln!(
            "no Python at {}: the installer ships one; a debug build reads {PYTHON_ENV}",
            python.display()
        );
        return EXIT_FAILED;
    }
    // The worker's own output goes to a log that is shown when it fails.
    let log = std::env::temp_dir().join(format!("acw-check-geometry-{}.log", std::process::id()));
    let spec = worker_spec(python, Some(log.clone()));
    let result = tauri::async_runtime::block_on(check(spec, KERNEL_WAIT));
    let code = match result {
        Ok(report) => match serde_json::to_string(&report) {
            Ok(line) => {
                println!("{line}");
                EXIT_OK
            }
            Err(err) => {
                eprintln!("the report could not be written: {err}");
                EXIT_FAILED
            }
        },
        Err(err) => {
            eprintln!("{err}");
            if let Ok(text) = std::fs::read_to_string(&log) {
                eprintln!("worker log:\n{text}");
            }
            EXIT_FAILED
        }
    };
    let _ = std::fs::remove_file(&log);
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_python_sits_in_the_resource_folder() {
        let python = bundled_python(Path::new("res"));
        if cfg!(windows) {
            assert_eq!(python, Path::new("res").join("python").join("python.exe"));
        } else {
            assert_eq!(python, Path::new("res/python/bin/python3"));
        }
    }

    #[test]
    fn acw_python_overrides_the_bundled_one_unless_empty() {
        let res = Path::new("res");
        assert_eq!(
            python(res, Some(OsString::from("/opt/py/bin/python3"))),
            PathBuf::from("/opt/py/bin/python3")
        );
        assert_eq!(python(res, Some(OsString::new())), bundled_python(res));
        assert_eq!(python(res, None), bundled_python(res));
    }

    #[test]
    fn the_worker_runs_isolated_with_a_longer_health_limit() {
        let spec = worker_spec(PathBuf::from("py"), None);
        assert_eq!(spec.name, WORKER);
        assert_eq!(spec.args, ["-I", "-m", "acw_geometry"]);
        assert_eq!(spec.health_limit, HEALTH_LIMIT);
        assert!(spec.health_limit > WorkerSpec::new("x", "y").health_limit);
    }

    #[test]
    fn only_a_debug_build_reads_acw_python() {
        // Tests run as debug builds; the release branch is `None` by
        // construction.
        assert_eq!(
            cfg!(debug_assertions),
            python_override() == std::env::var_os(PYTHON_ENV)
        );
    }

    /// A Python for the fake worker: `ACW_TEST_PYTHON`, else the first of
    /// `python3` and `python` that runs.
    fn test_python() -> PathBuf {
        if let Some(path) = std::env::var_os("ACW_TEST_PYTHON") {
            return PathBuf::from(path);
        }
        let names: &[&str] = if cfg!(windows) {
            &["python", "python3"]
        } else {
            &["python3", "python"]
        };
        for name in names {
            let runs = std::process::Command::new(name)
                .arg("--version")
                .output()
                .is_ok_and(|out| out.status.success());
            if runs {
                return PathBuf::from(name);
            }
        }
        panic!("the fake worker needs Python 3 on the PATH, or set ACW_TEST_PYTHON");
    }

    /// The fake worker in `testdata/`, which answers like `acw_geometry`.
    fn fake_worker(mode: &str) -> WorkerSpec {
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("testdata")
            .join("fake_geometry_worker.py");
        let mut spec = worker_spec(test_python(), None);
        spec.args = vec!["-I".into(), script.display().to_string(), mode.into()];
        spec
    }

    #[test]
    fn a_check_waits_until_the_kernel_is_ready() {
        let report =
            tauri::async_runtime::block_on(check(fake_worker("loads"), Duration::from_secs(30)))
                .unwrap();
        assert_eq!(report.health["kernel"], "ready");
        assert_eq!(report.health["worker"], "fake");
        assert!(report.kernel_ms >= report.start_ms, "{report:?}");
        assert!(report.health_max_ms <= millis(HEALTH_LIMIT), "{report:?}");
        let line = serde_json::to_value(&report).unwrap();
        for key in ["start_ms", "kernel_ms", "health_max_ms", "health"] {
            assert!(line.get(key).is_some(), "{key} missing from {line}");
        }
    }

    #[test]
    fn a_kernel_that_fails_to_load_fails_the_check_with_its_reason() {
        let err =
            tauri::async_runtime::block_on(check(fake_worker("fails"), Duration::from_secs(30)))
                .unwrap_err();
        assert!(
            err.to_string()
                .contains("the geometry kernel did not load: ImportError: no OCP"),
            "{err}"
        );
    }

    #[test]
    fn a_health_answer_slower_than_the_heartbeat_allows_fails_the_check() {
        let mut spec = fake_worker("slow");
        spec.health_limit = Duration::from_millis(100);
        let err = tauri::async_runtime::block_on(check(spec, Duration::from_secs(30))).unwrap_err();
        assert!(
            err.to_string()
                .contains("the heartbeat restarts it after 100 ms"),
            "{err}"
        );
    }

    #[test]
    fn kernel_states() {
        assert_eq!(
            kernel_state(&json!({"kernel": "loading"})).unwrap(),
            Kernel::Loading
        );
        assert_eq!(
            kernel_state(&json!({"kernel": "ready"})).unwrap(),
            Kernel::Ready
        );
        assert_eq!(
            kernel_state(&json!({"kernel": "failed", "kernel_error": "ImportError: OCP"})).unwrap(),
            Kernel::Failed("ImportError: OCP".into())
        );
        assert_eq!(
            kernel_state(&json!({"kernel": "failed"})).unwrap(),
            Kernel::Failed("no reason given".into())
        );
        assert!(kernel_state(&json!({"ok": true})).is_err());
        assert!(kernel_state(&json!({"kernel": "maybe"})).is_err());
    }

    #[test]
    fn a_worker_that_cannot_start_fails_the_check() {
        let spec = worker_spec(PathBuf::from("no-such-python-for-acw"), None);
        let err = tauri::async_runtime::block_on(check(spec, Duration::from_secs(5))).unwrap_err();
        assert!(err.to_string().contains("geometry worker failed"), "{err}");
    }
}

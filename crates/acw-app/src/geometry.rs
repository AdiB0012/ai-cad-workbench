//! The geometry worker on the bundled Python (ACW-71, AD-19).
//!
//! The installer carries a pinned standalone CPython with build123d, OCP and
//! the `acw_geometry` package in the app's resource folder, under `python/`
//! (`workers/stage_runtime.py`). No system Python is needed. The worker runs
//! in isolated mode, so `PYTHON*` variables, the user's site-packages and
//! the current folder cannot change what it loads.
//!
//! `ACW_PYTHON` names another Python, for development: one with the
//! packages of `workers/uv.lock` and the `acw_geometry` package, such as a
//! runtime staged into `target/`.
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

/// The Python the worker runs on: `ACW_PYTHON` when set and not empty,
/// else the bundled one.
pub fn python(resource_dir: &Path, env: Option<OsString>) -> PathBuf {
    match env {
        Some(path) if !path.is_empty() => PathBuf::from(path),
        _ => bundled_python(resource_dir),
    }
}

/// How the supervisor runs the geometry worker on `python`.
pub fn worker_spec(python: PathBuf, log_file: Option<PathBuf>) -> WorkerSpec {
    let mut spec = WorkerSpec::new(WORKER, python);
    // -I: isolated mode. Python ignores PYTHON* variables, the user's
    // site-packages and the current folder.
    spec.args = ["-I", "-m", "acw_geometry"].map(String::from).to_vec();
    spec.log_file = log_file;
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
/// Call it inside a Tokio runtime.
pub async fn check(spec: WorkerSpec, wait: Duration) -> Result<CheckReport, Error> {
    let supervisor = Supervisor::new([spec]);
    let result = check_with(&supervisor, wait).await;
    supervisor.shutdown().await;
    result
}

async fn check_with(supervisor: &Supervisor, wait: Duration) -> Result<CheckReport, Error> {
    let started = Instant::now();
    let worker_error = |err| Error::Geometry(format!("the geometry worker failed: {err}"));
    let mut health = supervisor
        .call_with_limit(WORKER, "health", json!({}), wait)
        .await
        .map_err(worker_error)?;
    let start_ms = millis(started.elapsed());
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
        health = supervisor
            .call_with_limit(WORKER, "health", json!({}), wait)
            .await
            .map_err(worker_error)?;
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
    let python = python(&resource_dir, std::env::var_os(PYTHON_ENV));
    if !python.exists() {
        eprintln!(
            "no Python at {}: the installer ships one, or set {PYTHON_ENV}",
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
    fn the_worker_runs_isolated() {
        let spec = worker_spec(PathBuf::from("py"), None);
        assert_eq!(spec.name, WORKER);
        assert_eq!(spec.args, ["-I", "-m", "acw_geometry"]);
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

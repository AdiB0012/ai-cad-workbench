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
use std::sync::Arc;
use std::time::{Duration, Instant};

use acw_core::Resolution;
use acw_core::rebuild::lies;
use acw_store::{files, layout, references};
use acw_tools::geometry::{Aside, FileLabel, GoOn, Method, Question};
use acw_tools::tools::export::{Exported, Format, laid_tag};
use acw_tools::tools::export_slicer_3mf;
use acw_tools::{ErrorCode, Geometry, ToolError, resolution};
use acw_workers::{Supervisor, WorkerError, WorkerSpec, rpc};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::Error;
use crate::pool::{self, Helper};
use crate::problems::{Problems, checks_log, worker_log};
use crate::turn::Halt;
use crate::workbench::MakeGeometry;

/// The environment variable that names a Python for development.
pub const PYTHON_ENV: &str = "ACW_PYTHON";
/// The geometry worker's name in the supervisor.
pub const WORKER: &str = "geometry";
/// The name of the second geometry worker, which runs the print checks while
/// the first one rebuilds (NF-05, AD-12).
pub const CHECKS: &str = "checks";
/// The time limit of a part's print checks, on either worker: those of a
/// large part take a minute.
pub const CHECKS_LIMIT: Duration = Duration::from_secs(180);
/// How often a running check asks whether it is still needed.
const LOOK: Duration = Duration::from_millis(50);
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

/// The worker's argument that names the app's own cache folder.
pub const APP_CACHE_ARG: &str = "--app-cache";

/// `spec` with the app's own cache folder, whose `.cache/` takes the
/// worker's files for work outside a project, such as the calibration
/// coupon (F-501; architecture, "Runtime processes"). The path travels as
/// text: one that is not absolute and Unicode is left out, and such work
/// then fails with the worker's refusal.
#[must_use]
pub fn with_app_cache(mut spec: WorkerSpec, folder: &Path) -> WorkerSpec {
    if let Some(text) = mesh_dir_text(folder) {
        spec.args.extend([APP_CACHE_ARG.to_owned(), text]);
    }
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

/// What [`start`] gives the app: what makes each project's geometry, the
/// exporter for parts outside a project, and the worker's state.
pub struct Started {
    pub make: MakeGeometry,
    pub exporter: Exporter,
    /// The worker's supervisor, which knows how it is.
    pub worker: Arc<Supervisor>,
}

/// Start the geometry supervisor for the app's session and return what
/// makes each project's geometry. The worker itself starts on the first
/// rebuild and is kept warm (architecture, "Runtime processes"); its own
/// output goes to `geometry.log` in the app's log folder, and the one of the
/// print checks writes `geometry-checks.log`. `halt` stops the
/// worker's running call when the user stops an AI turn (F-209). `problems`
/// keeps its crashes, also those a retry hides (F-121).
pub fn start<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    halt: Halt,
    problems: Problems,
) -> Result<Started, Error> {
    use tauri::Manager as _;
    let resource_dir = app
        .path()
        .resource_dir()
        .map_err(|e| Error::Geometry(format!("the app's resource folder is unknown: {e}")))?;
    let python = python(&resource_dir, python_override());
    if !python.exists() {
        return Err(Error::Geometry(format!(
            "no Python at {}: the installer ships one; a debug build reads {PYTHON_ENV}",
            python.display()
        )));
    }
    let log = app.path().app_log_dir().ok().and_then(|dir| {
        std::fs::create_dir_all(&dir)
            .ok()
            .map(|()| worker_log(&dir))
    });
    let app_cache = app.path().app_cache_dir().ok();
    let mut spec = worker_spec(python, log);
    if let Some(folder) = &app_cache {
        spec = with_app_cache(spec, folder);
    }
    let (supervisor, make) = session(spec, pool::size(), halt);
    supervisor.on_failure(move |err, said| problems.worker_failed(err, said));
    let exporter = Exporter::new(Arc::clone(&supervisor), app_cache.as_deref());
    Ok(Started {
        make,
        exporter,
        worker: supervisor,
    })
}

/// The worker [`CHECKS`] beside the one that `first` runs. It gives way, so
/// no part's rebuild waits for a processor core that a check has.
fn checks_spec(first: &WorkerSpec) -> WorkerSpec {
    WorkerSpec {
        name: CHECKS.into(),
        call_limit: first.call_limit.max(CHECKS_LIMIT),
        log_file: first.log_file.as_deref().map(checks_log),
        gives_way: true,
        ..first.clone()
    }
}

/// The supervisor of the worker `spec` runs, and what makes each project's
/// geometry with it. `halt` is connected to the supervisor, and each
/// project's geometry watches it too, so a stopped AI turn ends the
/// worker's running call (F-209, F-309). A second worker of the same
/// program, [`CHECKS`], runs the print checks after a commit; it starts
/// with the first of them. No turn waits for it, so `halt` leaves it alone.
/// `workers` of the same program rebuild parts side by side (AD-12): the
/// first, and its helpers ([`pool`]).
/// [`start`] uses this for the app's session; a test can give its own
/// worker the same wiring.
pub fn session(spec: WorkerSpec, workers: usize, halt: Halt) -> (Arc<Supervisor>, MakeGeometry) {
    let runtime = tauri::async_runtime::handle().inner().clone();
    let checks = checks_spec(&spec);
    let supervisor = {
        // The supervisor's heartbeat runs on the app's runtime.
        let _entered = runtime.enter();
        let helpers = pool::specs(&spec, workers);
        Arc::new(Supervisor::new(helpers.into_iter().chain([spec, checks])))
    };
    let cancel = Arc::clone(&supervisor);
    halt.connect(move || {
        for worker in pool::helpers(workers).chain([WORKER.to_owned()]) {
            // The only error is an unknown worker, and these are known.
            let _ = cancel.cancel(&worker);
        }
    });
    let worker = Arc::clone(&supervisor);
    let make: MakeGeometry = Arc::new(move |root: &Path| {
        Box::new(
            WorkerGeometry::new(Arc::clone(&worker), runtime.clone())
                .with_helpers(workers)
                .with_halt(halt.clone())
                .with_checks_aside()
                .with_meshes(&layout::mesh_dir(root))
                .with_exports(root),
        )
    });
    (supervisor, make)
}

/// The worker's method that writes a part's bodies as one file (F-702).
pub const EXPORT: &str = "export";

/// Writes parts that belong to no project as files, through the geometry
/// worker: the calibration coupon (F-501). The worker writes the file to
/// the `.cache/export/` of the app's own cache folder and names it by its
/// hash; the caller copies it to where the user wants it.
#[derive(Clone)]
pub struct Exporter {
    supervisor: Arc<Supervisor>,
    /// The app's `.cache/export/`, or `None` when the app's cache folder
    /// is unknown.
    folder: Option<PathBuf>,
}

impl Exporter {
    pub fn new(supervisor: Arc<Supervisor>, app_cache: Option<&Path>) -> Self {
        Self {
            supervisor,
            folder: app_cache.map(|dir| dir.join(".cache").join("export")),
        }
    }

    /// Has the worker write the bodies of `request`, a rebuild request, as
    /// one file in `format` (`3mf` or `stl`), and returns the file's path.
    pub async fn export(&self, request: &Value, format: &str) -> Result<PathBuf, ToolError> {
        let folder = self.folder.as_ref().ok_or_else(|| {
            ToolError::new(ErrorCode::InvalidInput, "the app's cache folder is unknown")
        })?;
        let params = export_params(request, Some(format), folder)?;
        let result = self
            .supervisor
            .call(WORKER, EXPORT, params)
            .await
            .map_err(|err| tool_error(&err))?;
        Ok(folder.join(named_file(&result, format)?))
    }
}

/// `request`, a rebuild request, as the worker's `export` takes it: with
/// the format and the folder it writes to. For `export_plate`, whose file is
/// a 3MF always, `format` is `None`.
fn export_params(request: &Value, format: Option<&str>, folder: &Path) -> Result<Value, ToolError> {
    let out_dir = mesh_dir_text(folder).ok_or_else(|| {
        // No path in the message: it may hold the user's name (NF-13).
        ToolError::new(
            ErrorCode::InvalidInput,
            "the cache folder has a path that is not Unicode, so it cannot be sent to the \
             geometry worker",
        )
    })?;
    let mut params = request.clone();
    if let Some(fields) = params.as_object_mut() {
        if let Some(format) = format {
            fields.insert("format".into(), Value::from(format));
        }
        fields.insert("out_dir".into(), Value::from(out_dir));
    }
    Ok(params)
}

/// [`exported_file`], or the error for an answer that names no such file:
/// it breaks the protocol, which the tool layer reports as a crashed
/// worker.
fn named_file<'a>(result: &'a Value, format: &str) -> Result<&'a str, ToolError> {
    exported_file(result, format).ok_or_else(|| {
        ToolError::new(
            ErrorCode::WorkerCrashed,
            format!("the worker's export answer names no {format} file: {result}"),
        )
    })
}

/// The `exports/` folder of the project at `root`. A link there is refused:
/// the export would leave the project without the user's say (F-209), and a
/// shared project can bring one along.
pub fn exports_dir(root: &Path) -> Result<PathBuf, ToolError> {
    let exports = root.join(layout::EXPORTS);
    // On Windows a junction counts as a link too.
    if std::fs::symlink_metadata(&exports).is_ok_and(|there| there.is_symlink()) {
        return Err(ToolError::new(
            ErrorCode::InvalidInput,
            format!(
                "{0}/ is a link, so the file would leave the project; put a folder in its place",
                layout::EXPORTS
            ),
        ));
    }
    Ok(exports)
}

/// Copies an export from the cache to `exports`, as [`place_bytes`] does.
pub fn place_export(
    cached: &Path,
    exports: &Path,
    stem: &str,
    extension: &str,
) -> std::io::Result<(String, u64)> {
    place_bytes(&std::fs::read(cached)?, exports, stem, extension)
}

/// Writes `bytes` to `<stem>.<extension>` in `exports`, and returns the name it got and its size. A file that is there already
/// and differs is never replaced (F-209): a slicer may have saved the
/// user's work over an earlier export, or another version may share the
/// stem's digits. The copy then takes the next free name,
/// `<stem>-2.<extension>` and so on; a file with the same bytes is the
/// export itself.
fn place_bytes(
    bytes: &[u8],
    exports: &Path,
    stem: &str,
    extension: &str,
) -> std::io::Result<(String, u64)> {
    // A clone of the project has no exports/ until something is in it.
    std::fs::create_dir_all(exports)?;
    let size = bytes.len() as u64;
    let mut copy = 1u32;
    loop {
        let name = match copy {
            1 => format!("{stem}.{extension}"),
            n => format!("{stem}-{n}.{extension}"),
        };
        let target = exports.join(&name);
        // The link itself, not what it points to: a link is not replaced.
        match std::fs::symlink_metadata(&target) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                files::write_atomic_bytes(&target, bytes).map_err(|err| match err {
                    acw_store::Error::Io { source, .. } => source,
                    other => std::io::Error::other(other.to_string()),
                })?;
                return Ok((name, size));
            }
            Err(err) => return Err(err),
            Ok(there) => {
                if there.len() == size && std::fs::read(&target)? == bytes {
                    return Ok((name, size));
                }
            }
        }
        copy += 1;
    }
}

/// The most bytes of a face's name in a file's name: it follows the part's
/// name and its version, and a file system takes 255 for all of it.
const MAX_FACE_BYTES: usize = 64;

/// `face`, such as `plate.side[front]`, as a piece of a file's name:
/// `plate-side-front`. Two faces that come to one name still get two files
/// ([`place_bytes`]).
pub(crate) fn face_tag(face: &str) -> String {
    let words = face.split(|c: char| !c.is_alphanumeric() && c != '_');
    let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    let mut tag = words.join("-");
    tag.truncate(tag.floor_char_boundary(MAX_FACE_BYTES));
    tag
}

/// The file an `export` result names: the SHA-256 of its bytes in hex and
/// the format's extension. Any other name is refused, so a reply cannot
/// point the copy at another file.
pub fn exported_file<'a>(result: &'a Value, format: &str) -> Option<&'a str> {
    let file = result.get("file")?.as_str()?;
    let (hash, extension) = file.split_once('.')?;
    let hex = hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    (hex && extension == format).then_some(file)
}

/// The worker's method that replays a part.
pub const REBUILD: &str = "rebuild_part";

/// The worker's method that measures a part (`measure@1`, F-109).
pub const QUERY: &str = "query";

/// The worker's method that reads the outlines of an SVG or DXF file (F-701).
pub const OUTLINES: &str = "read_drawing";

/// The worker's method that runs a part's print checks (F-504).
pub const CHECK: &str = "check";

/// The worker's method that writes several parts as one file, each piece
/// where it lies on a build plate (F-511).
pub const EXPORT_PLATE: &str = "export_plate";

/// The worker's method that compares placed parts (F-112).
pub const COLLIDE: &str = "collide";

/// The worker's method that says what stands in the way when placed parts are
/// taken apart (F-112).
pub const APART: &str = "apart";

/// The worker's method that says what placed parts meet while a joint moves
/// (F-113).
pub const MOTION: &str = "motion";

/// How often a call is tried when the worker dies or runs out of time.
#[derive(Clone, Copy)]
enum Tries {
    One,
    Two,
    /// Each with this time limit instead of the worker's own.
    TwoWithin(Duration),
}

/// Rebuilds parts on the geometry worker for the command path's gate
/// (F-104). It waits for the worker's answer, so it runs off the async
/// runtime: the app's commands run on Tauri's blocking threads (NF-05).
pub struct WorkerGeometry {
    supervisor: Arc<Supervisor>,
    runtime: tokio::runtime::Handle,
    /// The project's `.cache/mesh/` folder, as text for the request.
    meshes: Option<String>,
    /// The project's folder, whose `exports/` takes its exports (F-702) and
    /// whose `references/` holds the files its imports name (F-700).
    project: Option<PathBuf>,
    /// While a stopped AI turn's call unwinds, calls fail at once instead of
    /// starting the worker again (F-209).
    halt: Option<Halt>,
    /// The workers that rebuild parts beside the first one (AD-12).
    helpers: Vec<Helper>,
    /// The supervisor has the second worker, which answers beside the model
    /// (NF-05).
    aside: bool,
}

/// The geometry worker [`CHECKS`]: it answers the questions of the print
/// checks and of the collision check while the model is free for the next
/// command (NF-05).
struct CheckWorker {
    supervisor: Arc<Supervisor>,
    runtime: tokio::runtime::Handle,
    /// As [`WorkerGeometry`]'s.
    meshes: Option<String>,
    /// The project's folder, whose cache takes the files for a slicer
    /// (F-510), and whose `references/` holds the files its imports name.
    project: Option<PathBuf>,
}

impl Aside for CheckWorker {
    /// A crash is tried once more on a fresh worker, as for
    /// [`WorkerGeometry`]. A question nobody needs any more ends at once: a
    /// kernel call stops only with its process, so the worker is killed.
    fn ask(
        &self,
        question: &Question,
        needed: &dyn Fn() -> bool,
    ) -> Option<Result<Value, ToolError>> {
        if !needed() {
            return None;
        }
        let method = match question.method() {
            Method::Check => CHECK,
            Method::Query => QUERY,
            Method::Collide => COLLIDE,
            Method::Apart => APART,
            Method::Motion => MOTION,
            Method::Export => EXPORT,
            Method::ExportPlate => EXPORT_PLATE,
        };
        let call = match question.method() {
            Method::Collide => with_meshes(question.call(), self.meshes.as_deref()),
            Method::Check | Method::Query | Method::Apart | Method::Motion => {
                question.call().clone()
            }
            Method::Export | Method::ExportPlate => match self.export_call(question) {
                Ok(call) => call,
                Err(err) => return Some(Err(err)),
            },
        };
        let call = with_files(call, self.project.as_deref());
        let answer = self.runtime.block_on(async {
            let call = self.supervisor.call_with_retry(CHECKS, method, call);
            tokio::pin!(call);
            loop {
                tokio::select! {
                    biased;
                    answer = &mut call => return answer,
                    () = tokio::time::sleep(LOOK) => if !needed() {
                        // The only error is an unknown worker.
                        let _ = self.supervisor.cancel(CHECKS);
                    },
                }
            }
        });
        match answer {
            Err(WorkerError::Cancelled { .. }) => None,
            Err(err) => Some(Err(tool_error(&err))),
            Ok(answer) if matches!(question.method(), Method::Export | Method::ExportPlate) => {
                // The name goes into a path later.
                Some(
                    named_file(&answer, PRINT_FORMAT)
                        .map(|_| ())
                        .map(|()| answer),
                )
            }
            Ok(answer) => Some(Ok(answer)),
        }
    }
}

/// The format a slicer gets a part in (F-509).
const PRINT_FORMAT: &str = "3mf";

impl CheckWorker {
    /// The call of `question` with the format and the folder in the project's
    /// cache that the worker writes a file for a slicer to. A plate is a 3MF
    /// always, so its call names no format.
    fn export_call(&self, question: &Question) -> Result<Value, ToolError> {
        let root = self.project.as_deref().ok_or_else(|| {
            ToolError::new(
                ErrorCode::InvalidInput,
                "this part belongs to no project folder, so its file has no place to go to",
            )
        })?;
        let format = (question.method() == Method::Export).then_some(PRINT_FORMAT);
        export_params(question.call(), format, &layout::export_cache_dir(root))
    }
}

impl WorkerGeometry {
    pub fn new(supervisor: Arc<Supervisor>, runtime: tokio::runtime::Handle) -> Self {
        Self {
            supervisor,
            runtime,
            meshes: None,
            project: None,
            halt: None,
            helpers: Vec::new(),
            aside: false,
        }
    }

    /// `workers` rebuild parts side by side (AD-12). The supervisor must
    /// know the helpers of the first one: [`pool::specs`].
    #[must_use]
    pub fn with_helpers(mut self, workers: usize) -> Self {
        self.helpers = pool::helpers(workers).map(Helper::new).collect();
        self
    }

    /// The print checks after a commit go to the worker [`CHECKS`], which
    /// the supervisor must know, so no command waits for them (NF-05).
    #[must_use]
    pub fn with_checks_aside(mut self) -> Self {
        self.aside = true;
        self
    }

    /// Calls fail as cancelled while `halt` is held (F-209).
    #[must_use]
    pub fn with_halt(mut self, halt: Halt) -> Self {
        self.halt = Some(halt);
        self
    }

    /// Have the worker write each rebuilt body's display mesh to `folder`,
    /// the project's `.cache/mesh/` (rebuild pipeline, step 6; AD-05). A
    /// folder whose path is not Unicode cannot travel in JSON: the parts
    /// still rebuild, without meshes, and the log says why.
    #[must_use]
    pub fn with_meshes(mut self, folder: &Path) -> Self {
        self.meshes = mesh_dir_text(folder);
        if self.meshes.is_none() {
            // No path in the log: it may hold the user's name (NF-13).
            crate::report!(
                "this project shows no meshes: its folder's path is not Unicode, \
                 so it cannot be sent to the geometry worker"
            );
        }
        self
    }

    /// Exports go to `exports/` in the project folder `root` (F-702). The
    /// worker writes them to the project's `.cache/export/` first.
    #[must_use]
    pub fn with_exports(mut self, root: &Path) -> Self {
        self.project = Some(root.to_owned());
        self
    }

    fn call_method(
        &self,
        method: &str,
        request: Value,
        tries: Tries,
    ) -> Result<Value, WorkerError> {
        self.call_worker(WORKER, method, request, tries)
    }

    fn call_worker(
        &self,
        worker: &str,
        method: &str,
        request: Value,
        tries: Tries,
    ) -> Result<Value, WorkerError> {
        if self.halt.as_ref().is_some_and(Halt::held) {
            return Err(WorkerError::Cancelled {
                worker: worker.into(),
                method: method.into(),
            });
        }
        let request = with_files(request, self.project.as_deref());
        let supervisor = &self.supervisor;
        let halt = self.halt.clone();
        self.runtime.block_on(async move {
            let call = async {
                match tries {
                    Tries::One => supervisor.call(worker, method, request).await,
                    Tries::Two => supervisor.call_with_retry(worker, method, request).await,
                    Tries::TwoWithin(limit) => {
                        supervisor
                            .retry_with_limit(worker, method, request, limit)
                            .await
                    }
                }
            };
            let Some(halt) = halt else {
                return call.await;
            };
            // F-209: a stop that comes after the check above, as the call
            // starts, may cancel the worker before the call watches for it.
            // So the call also watches the halt. It is polled first, so it
            // watches the worker's cancel before the halt is looked at;
            // cancelling again then reaches it.
            tokio::pin!(call);
            tokio::select! {
                biased;
                out = &mut call => out,
                () = halt.until_held() => {
                    // The only error is an unknown worker, and this one is known.
                    let _ = supervisor.cancel(worker);
                    call.await
                }
            }
        })
    }
}

impl Geometry for WorkerGeometry {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.rebuild_alone(request, Tries::Two)
    }

    fn rebuild_parts(
        &mut self,
        requests: &[&Value],
        go_on: GoOn<'_>,
    ) -> Vec<Option<Result<Value, ToolError>>> {
        pool::rebuild(
            (&self.supervisor, &self.runtime),
            &self.helpers,
            requests,
            go_on,
            |worker, request| {
                let request = with_meshes(request, self.meshes.as_deref());
                self.call_worker(worker, REBUILD, request, Tries::One)
            },
            |request| self.rebuild_alone(request, Tries::One),
        )
    }

    /// A query writes no mesh. A crash is tried once more on a fresh
    /// worker; a second is reported as it is, since a query changes
    /// nothing a search for the crashing feature could find.
    fn query(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.call_method(QUERY, request.clone(), Tries::Two)
            .map_err(|err| tool_error(&err))
    }

    /// It writes nothing, and the second worker has read the file before
    /// ([`crate::imports`]). A crash is tried once more, as for a query.
    fn outlines(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.call_method(OUTLINES, request.clone(), Tries::Two)
            .map_err(|err| tool_error(&err))
    }

    /// The checks write nothing. A crash is tried once more on a fresh
    /// worker, as for a query.
    fn check(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.call_method(CHECK, request.clone(), Tries::TwoWithin(CHECKS_LIMIT))
            .map_err(|err| tool_error(&err))
    }

    /// A comparison writes the shapes of the overlaps to the mesh cache. A
    /// crash is tried once more on a fresh worker, as for a query.
    fn collide(&mut self, request: &Value) -> Result<Value, ToolError> {
        let with_meshes = with_meshes(request, self.meshes.as_deref());
        self.call_method(COLLIDE, with_meshes, Tries::TwoWithin(CHECKS_LIMIT))
            .map_err(|err| tool_error(&err))
    }

    /// It writes nothing. A crash is tried once more on a fresh worker, as
    /// for a query.
    fn apart(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.call_method(APART, request.clone(), Tries::TwoWithin(CHECKS_LIMIT))
            .map_err(|err| tool_error(&err))
    }

    /// As [`Geometry::apart`].
    fn motion(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.call_method(MOTION, request.clone(), Tries::TwoWithin(CHECKS_LIMIT))
            .map_err(|err| tool_error(&err))
    }

    /// The worker writes the file to the project's cache, and the core
    /// copies it to `exports/`: a worker writes no project file
    /// (architecture, rule 7). A crash is tried once more, as for a query.
    fn export(
        &mut self,
        request: &Value,
        format: Format,
        label: &FileLabel,
    ) -> Result<Exported, ToolError> {
        self.write_export(request, format.extension(), label, None)
    }

    /// As [`WorkerGeometry::export`]. The file is told from the outlines of
    /// the part's other faces by the face's name.
    fn export_outline(
        &mut self,
        request: &Value,
        face: &str,
        format: Format,
        label: &FileLabel,
    ) -> Result<Exported, ToolError> {
        let cache = layout::export_cache_dir(folder_of(self.project.as_deref())?);
        let extension = format.extension();
        let mut params = export_params(request, Some(extension), &cache)?;
        if let Some(fields) = params.as_object_mut() {
            fields.insert("face".into(), Value::from(face));
        }
        let FileLabel { name, version, .. } = label;
        let stem = format!("{name}-{version}-{}", face_tag(face));
        let written = self.write_file(EXPORT, params, extension, &stem)?;
        let shown = written.answer.get("outline").cloned().unwrap_or_default();
        let outline = serde_json::from_value(shown).map_err(|err| {
            // An answer that breaks the protocol is a crashed worker's.
            ToolError::new(
                ErrorCode::WorkerCrashed,
                format!("the worker's export answer describes no outline: {err}"),
            )
        })?;
        Ok(Exported {
            outline: Some(outline),
            ..written.exported(label)
        })
    }

    /// The same file the window reads for its viewport.
    fn mesh(&mut self, handle: &str) -> Option<Vec<u8>> {
        let (status, bytes) = crate::mesh::serve(self.project.as_deref(), handle);
        status.is_success().then_some(bytes)
    }

    fn save_export(
        &mut self,
        name: &str,
        extension: &str,
        bytes: &[u8],
    ) -> Result<(String, u64), ToolError> {
        let exports = exports_dir(folder_of(self.project.as_deref())?)?;
        let (name, size) =
            place_bytes(bytes, &exports, name, extension).map_err(|err| unwritten(&err))?;
        Ok((format!("{}/{name}", layout::EXPORTS), size))
    }

    /// As [`WorkerGeometry::export`], with the core's placement and
    /// metadata in the request (F-509), under a name of its own.
    fn export_for_slicer(
        &mut self,
        request: &Value,
        layout: &Value,
        label: &FileLabel,
    ) -> Result<Exported, ToolError> {
        self.write_export(request, PRINT_FORMAT, label, Some(layout))
    }

    /// As [`WorkerGeometry::export`], with every piece of a build plate in
    /// one file (F-511). `label` holds the plate's name and version, and how
    /// fine the triangles are, which `request` asks for already.
    fn export_plate(&mut self, request: &Value, label: &FileLabel) -> Result<Exported, ToolError> {
        let cache = layout::export_cache_dir(folder_of(self.project.as_deref())?);
        let params = export_params(request, None, &cache)?;
        let stem = format!(
            "{}-{}{}-{}",
            label.name,
            label.version,
            resolution::tag(label.resolution),
            export_slicer_3mf::SUFFIX
        );
        let written = self.write_file(EXPORT_PLATE, params, PRINT_FORMAT, &stem)?;
        Ok(Exported {
            volume_mm3: written.answer.get("volume_mm3").and_then(Value::as_f64),
            ..written.exported(label)
        })
    }

    fn aside(&self) -> Option<Arc<dyn Aside>> {
        self.aside.then(|| {
            Arc::new(CheckWorker {
                supervisor: Arc::clone(&self.supervisor),
                runtime: self.runtime.clone(),
                meshes: self.meshes.clone(),
                project: self.project.clone(),
            }) as Arc<dyn Aside>
        })
    }

    fn starts(&self) -> u32 {
        self.supervisor.status(WORKER).map_or(0, |s| s.starts)
    }
}

/// A file that could not be written to `exports/`: the kind, not the text,
/// which may hold the path and in it the user's name (NF-13).
fn unwritten(err: &std::io::Error) -> ToolError {
    ToolError::new(
        ErrorCode::KernelFailed,
        format!(
            "the file could not be written to {}/: {}",
            layout::EXPORTS,
            err.kind()
        ),
    )
}

/// The project folder an export goes to. A part outside a project has none.
fn folder_of(project: Option<&Path>) -> Result<&Path, ToolError> {
    project.ok_or_else(|| {
        ToolError::new(
            ErrorCode::InvalidInput,
            "there is no project folder, so there is no exports/ to write to",
        )
    })
}

impl WorkerGeometry {
    /// Rebuilds a part on the first worker, as often as `tries` says while it
    /// crashes or runs out of time, each on a fresh one. The last crash is
    /// found at its feature (see [`crashed_at`]).
    fn rebuild_alone(&self, request: &Value, tries: Tries) -> Result<Value, ToolError> {
        let with_meshes = with_meshes(request, self.meshes.as_deref());
        match self.call_method(REBUILD, with_meshes, tries) {
            Ok(result) => Ok(result),
            Err(err @ (WorkerError::Crashed { .. } | WorkerError::Protocol { .. })) => {
                Err(crashed_at(request, &err, |prefix| {
                    self.call_method(REBUILD, prefix, Tries::One)
                }))
            }
            Err(err) => Err(tool_error(&err)),
        }
    }

    /// Has the worker write the part of `request` as `extension` to the
    /// project's `.cache/export/`, and copies the file to `exports/` as
    /// `<name>-<version>.<extension>`, as `label` gives both. With `print`,
    /// the worker's field of that name, the file is the one for a slicer,
    /// `<name>-<version>-print.3mf`. A part that `request` turns has
    /// [`laid_tag`] after the version, and triangles coarser than the finest
    /// have [`resolution::tag`] after that.
    fn write_export(
        &mut self,
        request: &Value,
        extension: &str,
        label: &FileLabel,
        print: Option<&Value>,
    ) -> Result<Exported, ToolError> {
        let cache = layout::export_cache_dir(folder_of(self.project.as_deref())?);
        let mut params = export_params(request, Some(extension), &cache)?;
        // A STEP file holds the exact surfaces, so none is finer (F-702).
        let resolution = if extension == Format::Step.extension() {
            Resolution::Fine
        } else {
            label.resolution
        };
        if let Some(fields) = params.as_object_mut() {
            if let Some(print) = print {
                fields.insert("print".into(), print.clone());
            }
            if let Some(resolution) = resolution::worker_field(resolution) {
                fields.insert("resolution".into(), resolution);
            }
        }
        let FileLabel { name, version, .. } = label;
        let laid = laid_tag(&lies(request));
        let fine = resolution::tag(resolution);
        let stem = match print {
            None => format!("{name}-{version}{laid}{fine}"),
            Some(_) => format!("{name}-{version}{laid}{fine}-{}", export_slicer_3mf::SUFFIX),
        };
        let written = self.write_file(EXPORT, params, extension, &stem)?;
        let volume_mm3 = written
            .answer
            .get("bodies")
            .and_then(Value::as_object)
            .map(|bodies| {
                bodies
                    .values()
                    .filter_map(|body| body.get("volume_mm3")?.as_f64())
                    .sum()
            });
        Ok(Exported {
            volume_mm3,
            ..written.exported(label)
        })
    }

    /// Has the worker's `method` write a file to the project's
    /// `.cache/export/`, and copies it to `exports/` as `<stem>.<extension>`.
    fn write_file(
        &mut self,
        method: &str,
        params: Value,
        extension: &str,
        stem: &str,
    ) -> Result<Written, ToolError> {
        let root = folder_of(self.project.as_deref())?;
        let exports = exports_dir(root)?;
        let answer = self
            .call_method(method, params, Tries::Two)
            .map_err(|err| tool_error(&err))?;
        let cached = layout::export_cache_dir(root).join(named_file(&answer, extension)?);
        let (name, bytes) =
            place_export(&cached, &exports, stem, extension).map_err(|err| unwritten(&err))?;
        Ok(Written {
            file: format!("{}/{name}", layout::EXPORTS),
            bytes,
            answer,
        })
    }
}

/// A file in `exports/`, and what the worker said of it.
struct Written {
    file: String,
    bytes: u64,
    answer: Value,
}

impl Written {
    /// The file as the export tools report it, without its volume, which
    /// each of the worker's methods words its own way.
    fn exported(self, label: &FileLabel) -> Exported {
        Exported {
            file: self.file,
            version: label.version.clone(),
            bytes: self.bytes,
            triangles: self.answer.get("triangles").and_then(Value::as_u64),
            volume_mm3: None,
            outline: None,
        }
    }
}

/// `folder` as the worker's request names it: absolute, as the worker
/// requires, and Unicode, as JSON requires. `None` when it cannot be.
pub fn mesh_dir_text(folder: &Path) -> Option<String> {
    std::path::absolute(folder)
        .ok()?
        .to_str()
        .map(str::to_owned)
}

/// `request` with the folder its meshes go to. The search for a crashed
/// feature replays shorter requests without it, so no mesh of a part cut
/// short lands in the cache.
pub fn with_meshes(request: &Value, folder: Option<&str>) -> Value {
    let mut out = request.clone();
    if let (Some(folder), Some(fields)) = (folder, out.as_object_mut()) {
        fields.insert("mesh_dir".into(), Value::from(folder));
    }
    out
}

/// The folders of the project at `root` where the worker finds the files an
/// import names (F-700): `references/`, then the one where a file waits
/// that is not the project's yet. One that is a link is left out, so a
/// project that brings such a link along loses its imports and no more.
pub fn files_dirs(root: &Path) -> Vec<String> {
    [references::folder(root), references::waiting(root)]
        .iter()
        .filter(|dir| !std::fs::symlink_metadata(dir).is_ok_and(|there| there.is_symlink()))
        .filter_map(|dir| mesh_dir_text(dir))
        .collect()
}

/// `request` with those folders of the project at `root`. They are no part
/// of what the gate keeps an answer by: a file never changes under its name.
fn with_files(mut request: Value, root: Option<&Path>) -> Value {
    if let (Some(root), Some(fields)) = (root, request.as_object_mut()) {
        fields.insert("files_dirs".into(), Value::from(files_dirs(root)));
    }
    request
}

/// The tool error for a worker's failure (architecture, "Error codes"). A
/// rebuild that stopped carries the worker's code, feature and reference
/// in the error's `data`.
pub fn tool_error(err: &WorkerError) -> ToolError {
    match err {
        WorkerError::Rpc {
            code: rpc::code::TOOL_FAILED,
            data: Some(data),
            message,
            ..
        } => {
            let text = |key: &str| data.get(key).and_then(Value::as_str);
            let code = text("code")
                .and_then(|c| ErrorCode::ALL.into_iter().find(|k| k.as_str() == c))
                .unwrap_or(ErrorCode::KernelFailed);
            let mut out = ToolError::new(code, text("message").unwrap_or(message));
            if let Some(feature) = text("feature") {
                out = out.at_feature(feature);
            }
            if let Some(reference) = text("reference") {
                out = out.at_reference(reference);
            }
            // Only a measurement between two parts names one: the other.
            if let Some(part) = text("part") {
                out = out.in_part(part);
            }
            out
        }
        WorkerError::Rpc { .. } => ToolError::new(
            ErrorCode::InvalidInput,
            format!("the worker refused the request: {err}"),
        ),
        WorkerError::TimedOut { .. } | WorkerError::Cancelled { .. } => {
            ToolError::new(ErrorCode::LimitExceeded, err.to_string())
        }
        WorkerError::Unknown { .. }
        | WorkerError::Start { .. }
        | WorkerError::Crashed { .. }
        | WorkerError::Protocol { .. }
        | WorkerError::Stopped { .. } => ToolError::new(ErrorCode::WorkerCrashed, err.to_string()),
    }
}

/// Find the feature a twice-crashed rebuild died at (architecture,
/// "Runtime processes"). Rebuilds are deterministic, so the first `n`
/// features crash if and only if the feature that kills the worker is
/// among them: halving the list finds it in about log2(n) rebuilds, each
/// on a fresh worker. `rebuild` replays a request once, without a retry.
///
/// The answer is `KERNEL_FAILED` at that feature, so guided recovery
/// offers its fixes (F-214). A shorter rebuild that stops with an error of
/// its own reports that error.
pub fn crashed_at(
    request: &Value,
    crash: &WorkerError,
    mut rebuild: impl FnMut(Value) -> Result<Value, WorkerError>,
) -> ToolError {
    let features = request
        .get("features")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if features.is_empty() {
        return tool_error(crash);
    }
    // No feature: nothing to crash. All of them: crashed twice.
    let (mut works, mut crashes) = (0, features.len());
    while crashes - works > 1 {
        let mid = works + (crashes - works) / 2;
        let mut prefix = request.clone();
        prefix["features"] = Value::Array(features[..mid].to_vec());
        match rebuild(prefix) {
            Ok(_) => works = mid,
            Err(WorkerError::Crashed { .. } | WorkerError::Protocol { .. }) => crashes = mid,
            Err(err) => return tool_error(&err),
        }
    }
    let feature = features[crashes - 1]
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("?");
    ToolError::new(
        ErrorCode::KernelFailed,
        format!("the geometry worker died twice while it rebuilt this feature: {crash}"),
    )
    .at_feature(feature)
}

/// `--check-geometry`: finds the Python, runs [`check`], prints the report
/// or the reason it failed, and returns the exit code.
pub fn run_check(package_info: &tauri::PackageInfo) -> i32 {
    let resource_dir =
        match tauri::utils::platform::resource_dir(package_info, &tauri::Env::default()) {
            Ok(dir) => dir,
            Err(err) => {
                crate::report!("the app's resource folder is unknown: {err}");
                return EXIT_FAILED;
            }
        };
    let python = python(&resource_dir, python_override());
    if !python.exists() {
        crate::report!(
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
                crate::report::say(&line);
                EXIT_OK
            }
            Err(err) => {
                crate::report!("the report could not be written: {err}");
                EXIT_FAILED
            }
        },
        Err(err) => {
            crate::report!("{err}");
            if let Ok(text) = std::fs::read_to_string(&log) {
                crate::report!("worker log:\n{text}");
            }
            EXIT_FAILED
        }
    };
    let _ = std::fs::remove_file(&log);
    code
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn the_app_cache_goes_to_the_worker_as_an_absolute_path() {
        let folder = std::env::temp_dir().join("acw-app-cache");
        let spec = with_app_cache(worker_spec(PathBuf::from("py"), None), &folder);
        let text = folder.to_str().unwrap().to_owned();
        assert_eq!(
            spec.args[spec.args.len() - 2..],
            [APP_CACHE_ARG.to_owned(), text]
        );
        // The isolated run comes first.
        assert_eq!(spec.args[..3], ["-I", "-m", "acw_geometry"]);
    }

    #[test]
    fn the_name_of_a_face_goes_into_a_file_s_name() {
        for (face, tag) in [
            ("plate.end", "plate-end"),
            ("body.side[front_left]", "body-side-front_left"),
            ("holes[a].cut.side", "holes-a-cut-side"),
            ("../exports\\x:y", "exports-x-y"),
        ] {
            assert_eq!(face_tag(face), tag);
        }
        // A long one is cut between two letters, never inside one.
        let long = face_tag(&"\u{fc}".repeat(80));
        assert_eq!(long, "\u{fc}".repeat(MAX_FACE_BYTES / 2));
        assert_eq!(face_tag(&format!("a{long}")).len(), MAX_FACE_BYTES - 1);
    }

    #[test]
    fn an_export_answer_names_only_a_hash_with_the_format() {
        let hash = "0123456789abcdef".repeat(4);
        let file = format!("{hash}.3mf");
        assert_eq!(
            exported_file(&json!({ "file": file }), "3mf"),
            Some(file.as_str())
        );
        for bad in [
            format!("{hash}.stl"),
            format!("{}.3mf", hash.to_uppercase()),
            format!("{}.3mf", &hash[1..]),
            format!("../{hash}.3mf"),
            format!("{hash}.3mf.exe"),
            "coupon.3mf".to_owned(),
        ] {
            assert_eq!(exported_file(&json!({ "file": bad }), "3mf"), None, "{bad}");
        }
        assert_eq!(exported_file(&json!({ "file": 3 }), "3mf"), None);
        assert_eq!(exported_file(&json!({}), "3mf"), None);
    }

    #[test]
    fn an_export_never_replaces_a_file_that_differs() {
        let dir = tempfile::tempdir().unwrap();
        let cached = dir.path().join("cached.step");
        let exports = dir.path().join("exports");
        let place = || place_export(&cached, &exports, "plate-3f9a2c1e", "step").unwrap();
        std::fs::write(&cached, "first").unwrap();
        // git keeps no empty folder, so a cloned project lacks exports/.
        assert_eq!(place(), ("plate-3f9a2c1e.step".to_owned(), 5));
        // The same bytes are the same export: no second copy.
        assert_eq!(place().0, "plate-3f9a2c1e.step");
        // A slicer or CAD tool saved over it: that work stays (F-209).
        std::fs::write(exports.join("plate-3f9a2c1e.step"), "saved by the user").unwrap();
        assert_eq!(place().0, "plate-3f9a2c1e-2.step");
        assert_eq!(place().0, "plate-3f9a2c1e-2.step");
        let read = |name: &str| std::fs::read_to_string(exports.join(name)).unwrap();
        assert_eq!(read("plate-3f9a2c1e.step"), "saved by the user");
        assert_eq!(read("plate-3f9a2c1e-2.step"), "first");
        // No temporary file is left.
        assert_eq!(std::fs::read_dir(&exports).unwrap().count(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_exports_folder_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("project");
        std::fs::create_dir(&root).unwrap();
        // None yet, as in a clone, and a folder are both fine.
        assert_eq!(exports_dir(&root).unwrap(), root.join("exports"));
        std::fs::create_dir(root.join("exports")).unwrap();
        exports_dir(&root).unwrap();
        std::fs::remove_dir(root.join("exports")).unwrap();
        std::os::unix::fs::symlink(dir.path(), root.join("exports")).unwrap();
        let err = exports_dir(&root).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput);
        assert!(
            !err.message.contains(dir.path().to_str().unwrap()),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn an_exporter_without_an_app_cache_says_so() {
        let supervisor = Arc::new(Supervisor::new([worker_spec(
            PathBuf::from("no-such-python-for-acw"),
            None,
        )]));
        let err = Exporter::new(supervisor, None)
            .export(&json!({ "part": "p", "features": [] }), "3mf")
            .await
            .unwrap_err();
        assert!(err.message.contains("cache folder is unknown"), "{err:?}");
    }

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

    fn crash() -> WorkerError {
        WorkerError::Crashed {
            worker: WORKER.into(),
            method: REBUILD.into(),
            code: Some(3),
            signal: None,
        }
    }

    fn part(ids: &[&str]) -> Value {
        let features: Vec<Value> = ids.iter().map(|id| json!({ "id": id })).collect();
        json!({ "part": "plate", "features": features })
    }

    fn ids(request: &Value) -> Vec<String> {
        request["features"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["id"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn a_stopped_rebuild_keeps_the_worker_s_code_feature_and_reference() {
        let err = tool_error(&WorkerError::Rpc {
            worker: WORKER.into(),
            method: REBUILD.into(),
            code: rpc::code::TOOL_FAILED,
            message: "REF_NOT_FOUND in feature 'cut'".into(),
            data: Some(json!({ "code": "REF_NOT_FOUND", "feature": "cut",
                               "message": "no feature made a face with this name",
                               "reference": "plate.top" })),
        });
        assert_eq!(err.code, ErrorCode::RefNotFound);
        assert_eq!(err.feature.as_deref(), Some("cut"));
        assert_eq!(err.reference.as_deref(), Some("plate.top"));
        assert_eq!(err.message, "no feature made a face with this name");
    }

    #[test]
    fn worker_failures_map_to_the_fixed_codes() {
        let worker = || WORKER.to_string();
        let method = || REBUILD.to_string();
        let cases = [
            (crash(), ErrorCode::WorkerCrashed),
            (
                WorkerError::Protocol {
                    worker: worker(),
                    message: "a stray line".into(),
                },
                ErrorCode::WorkerCrashed,
            ),
            (
                WorkerError::TimedOut {
                    worker: worker(),
                    method: method(),
                    limit: Duration::from_secs(60),
                },
                ErrorCode::LimitExceeded,
            ),
            (
                WorkerError::Cancelled {
                    worker: worker(),
                    method: method(),
                },
                ErrorCode::LimitExceeded,
            ),
            (
                WorkerError::Rpc {
                    worker: worker(),
                    method: method(),
                    code: rpc::code::INVALID_PARAMS,
                    message: "rebuild_part takes a part id and a feature list".into(),
                    data: None,
                },
                ErrorCode::InvalidInput,
            ),
        ];
        for (err, code) in cases {
            assert_eq!(tool_error(&err).code, code, "{err}");
        }
    }

    #[test]
    fn a_double_crash_is_found_at_its_feature() {
        let all = ["a", "b", "c", "d", "e", "f", "g", "h"];
        for (at, culprit) in all.iter().enumerate() {
            let mut probes = 0;
            let err = crashed_at(&part(&all), &crash(), |prefix| {
                probes += 1;
                if ids(&prefix).len() > at {
                    Err(crash())
                } else {
                    Ok(json!({}))
                }
            });
            assert_eq!(err.code, ErrorCode::KernelFailed);
            assert_eq!(err.feature.as_deref(), Some(*culprit));
            assert!(err.message.contains("died twice"), "{}", err.message);
            // About log2(8) rebuilds.
            assert!(probes <= 3, "{probes} rebuilds to find {culprit}");
        }
    }

    #[test]
    fn a_shorter_rebuild_that_stops_reports_its_own_error() {
        let err = crashed_at(&part(&["a", "b", "c", "d"]), &crash(), |_| {
            Err(WorkerError::Rpc {
                worker: WORKER.into(),
                method: REBUILD.into(),
                code: rpc::code::TOOL_FAILED,
                message: "KERNEL_FAILED".into(),
                data: Some(json!({ "code": "KERNEL_FAILED", "feature": "b",
                                   "message": "the fillet failed" })),
            })
        });
        assert_eq!(err.feature.as_deref(), Some("b"));
        assert_eq!(err.message, "the fillet failed");
        // A request without features has nothing to look for.
        let err = crashed_at(&part(&[]), &crash(), |_| unreachable!());
        assert_eq!(err.code, ErrorCode::WorkerCrashed);
    }

    /// The fake worker's geometry on the app's runtime, as a session has it.
    fn fake_geometry() -> WorkerGeometry {
        let runtime = tauri::async_runtime::handle().inner().clone();
        let _entered = runtime.enter();
        let mut spec = fake_worker("loads");
        spec.backoff_first = Duration::from_millis(10);
        WorkerGeometry::new(Arc::new(Supervisor::new([spec])), runtime)
    }

    #[test]
    fn the_worker_rebuilds_a_part_or_says_where_it_stopped() {
        let mut geometry = fake_geometry();
        let built = geometry.rebuild_part(&part(&["outline", "plate"])).unwrap();
        assert_eq!(built["features"][1]["id"], "plate");
        let err = geometry
            .rebuild_part(&part(&["outline", "bad", "plate"]))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::KernelFailed);
        assert_eq!(err.feature.as_deref(), Some("bad"));
        assert_eq!(err.reference.as_deref(), Some("plate.end"));
    }

    #[test]
    fn meshes_go_to_the_project_s_cache_folder() {
        // A relative folder goes out absolute, as the worker requires.
        let folder = Path::new("proj").join(".cache").join("mesh");
        let mut geometry = fake_geometry().with_meshes(&folder);
        let built = geometry.rebuild_part(&part(&["outline"])).unwrap();
        let sent = PathBuf::from(built["mesh_dir"].as_str().unwrap());
        assert!(sent.is_absolute(), "{sent:?}");
        assert!(sent.ends_with(&folder), "{sent:?}");
        // Without a folder, the worker writes no mesh.
        let built = fake_geometry().rebuild_part(&part(&["outline"])).unwrap();
        assert!(built.get("mesh_dir").is_none(), "{built}");
        // The request is left as it was when there is no folder to add.
        let request = part(&["outline"]);
        assert_eq!(with_meshes(&request, None), request);
        assert_eq!(with_meshes(&json!([1]), Some("x")), json!([1]));
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_is_not_unicode_turns_meshes_off() {
        use std::os::unix::ffi::OsStrExt as _;
        let folder = Path::new(std::ffi::OsStr::from_bytes(b"/proj\xff/.cache/mesh"));
        assert_eq!(mesh_dir_text(folder), None);
        let mut geometry = fake_geometry().with_meshes(folder);
        let built = geometry.rebuild_part(&part(&["outline"])).unwrap();
        assert!(built.get("mesh_dir").is_none(), "{built}");
    }

    #[test]
    fn a_worker_that_dies_at_a_feature_is_found_out() {
        let mut geometry = fake_geometry();
        let err = geometry
            .rebuild_part(&part(&["outline", "plate", "pocket", "boom", "vents"]))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::KernelFailed);
        assert_eq!(err.feature.as_deref(), Some("boom"));
        // The worker is fit for the next rebuild.
        assert!(geometry.rebuild_part(&part(&["outline"])).is_ok());
    }

    /// As [`fake_geometry`], with `workers` that rebuild side by side.
    fn fake_pool(workers: usize) -> (Arc<Supervisor>, WorkerGeometry, Halt) {
        let runtime = tauri::async_runtime::handle().inner().clone();
        let mut spec = fake_worker("loads");
        spec.backoff_first = Duration::from_millis(10);
        let supervisor = {
            let _entered = runtime.enter();
            let helpers = pool::specs(&spec, workers);
            Arc::new(Supervisor::new(helpers.into_iter().chain([spec])))
        };
        let halt = Halt::default();
        let geometry = WorkerGeometry::new(Arc::clone(&supervisor), runtime)
            .with_helpers(workers)
            .with_halt(halt.clone());
        (supervisor, geometry, halt)
    }

    /// `count` parts that take `ms` each, and the folder that shows who
    /// rebuilt them.
    fn slow_parts(count: usize, ms: u64, seen: &Path) -> Vec<Value> {
        let one = |n: usize| {
            json!({ "part": format!("part_{n}"), "features": [{ "id": "plate" }],
                    "sleep_ms": ms, "seen": seen.to_str().unwrap() })
        };
        (0..count).map(one).collect()
    }

    /// The processes that rebuilt something, and the parts they rebuilt.
    fn seen(folder: &Path) -> (std::collections::BTreeSet<String>, Vec<String>) {
        let names = std::fs::read_dir(folder).unwrap().map(|file| {
            let name = file.unwrap().file_name().into_string().unwrap();
            let (process, part) = name.split_once('-').unwrap();
            (process.to_owned(), part.to_owned())
        });
        let (processes, mut parts): (_, Vec<String>) = names.unzip();
        parts.sort();
        (processes, parts)
    }

    type Answers = Vec<Option<Result<Value, ToolError>>>;

    fn all(geometry: &mut WorkerGeometry, parts: &[Value]) -> Answers {
        geometry.rebuild_parts(&parts.iter().collect::<Vec<_>>(), &|_, _| true)
    }

    /// AD-12, NF-09: a part that fails, one that kills every worker, and one
    /// that only the first worker with it dies at or runs out of memory at,
    /// come to the same with one worker and with four, in the order they were
    /// asked for.
    #[test]
    fn four_workers_give_what_one_gives() {
        let answers = |workers: usize| {
            let dir = tempfile::tempdir().unwrap();
            let seen_in = dir.path().join("seen");
            std::fs::create_dir(&seen_in).unwrap();
            let mut parts = slow_parts(24, 40, &seen_in);
            parts[5]["features"] = json!([{ "id": "plate" }, { "id": "bad" }]);
            parts[11]["features"] = json!([{ "id": "plate" }, { "id": "boom" }, { "id": "rib" }]);
            for (at, how) in [(2, "once"), (8, "short"), (17, "once"), (19, "short")] {
                let file = dir.path().join(format!("{how}-{at}"));
                parts[at][how] = Value::from(file.to_str().unwrap());
            }
            let (_supervisor, mut geometry, _) = fake_pool(workers);
            let answers = all(&mut geometry, &parts);
            (answers, seen(&seen_in))
        };
        let (one, (alone, parts)) = answers(1);
        let (four, (together, _)) = answers(4);
        assert_eq!(one, four);
        // One that fails is not tried again, one whose worker had trouble is.
        let tries = |part: &str| parts.iter().filter(|seen| *seen == part).count();
        assert_eq!(["part_1", "part_2", "part_5"].map(tries), [1, 2, 1]);
        // A worker that dies comes back as another process.
        assert!(alone.len() > 1 && together.len() > alone.len());
        for (at, answer) in four.into_iter().enumerate() {
            match (at, answer.unwrap()) {
                (5, Err(err)) => assert_eq!(err.feature.as_deref(), Some("bad")),
                (11, Err(err)) => assert_eq!(err.feature.as_deref(), Some("boom")),
                (at, Ok(built)) => assert_eq!(built["part"], format!("part_{at}")),
                (at, Err(err)) => panic!("part {at}: {err:?}"),
            }
        }
    }

    /// AD-12: a helper costs memory and the start of a kernel, so a few
    /// quick parts do without. Many parts, or slow ones, do not.
    #[test]
    fn helpers_start_only_for_many_or_slow_parts() {
        let dir = tempfile::tempdir().unwrap();
        let starts = |supervisor: &Supervisor| {
            ["geometry", "geometry-2", "geometry-3"]
                .map(|worker| supervisor.status(worker).unwrap().starts)
        };
        let (supervisor, mut geometry, _) = fake_pool(3);
        all(&mut geometry, &slow_parts(4, 20, dir.path()));
        assert_eq!(starts(&supervisor), [1, 0, 0]);
        let began = Instant::now();
        all(&mut geometry, &slow_parts(30, 50, dir.path()));
        assert_eq!(starts(&supervisor), [1, 1, 1]);
        assert!(
            began.elapsed() < Duration::from_millis(30 * 50),
            "{began:?}"
        );
        assert_eq!(seen(dir.path()).0.len(), 3);
        // Two slow ones, on helpers that do not run yet.
        let (supervisor, mut geometry, _) = fake_pool(3);
        all(&mut geometry, &slow_parts(3, 800, dir.path()));
        assert_eq!(starts(&supervisor), [1, 1, 1]);
        // One part alone has nobody beside it.
        let (supervisor, mut geometry, _) = fake_pool(3);
        all(&mut geometry, &slow_parts(1, 1200, dir.path()));
        assert_eq!(starts(&supervisor), [1, 0, 0]);
    }

    /// F-104: once a part refuses the change, no other is begun, and every
    /// part before it has its answer.
    #[test]
    fn no_part_is_begun_after_the_one_that_ends_it() {
        for workers in [1, 4] {
            let dir = tempfile::tempdir().unwrap();
            let mut parts = slow_parts(40, 30, dir.path());
            parts[12]["features"] = json!([{ "id": "bad" }]);
            let (_supervisor, mut geometry, _) = fake_pool(workers);
            let requests: Vec<&Value> = parts.iter().collect();
            // How many had begun when the answer that ends it came: under load
            // the others may be far ahead of it.
            let ended = AtomicUsize::new(0);
            let answers = geometry.rebuild_parts(&requests, &|_, err| {
                if err.is_some() {
                    ended.store(seen(dir.path()).1.len(), Ordering::Release);
                }
                err.is_none()
            });
            assert!(answers[..12].iter().all(|a| matches!(a, Some(Ok(_)))));
            assert!(matches!(&answers[12], Some(Err(_))));
            let begun = answers.iter().flatten().count();
            // Each other worker may have had its next part in hand.
            let ended = ended.into_inner();
            assert!(begun <= ended + workers, "{begun}, {ended} with {workers}");
            assert_eq!(seen(dir.path()).1.len(), begun);
        }
    }

    /// F-209: a stop ends the calls of all workers, and starts no other.
    #[test]
    fn a_stop_ends_the_rebuilds_of_every_worker() {
        let dir = tempfile::tempdir().unwrap();
        let (_supervisor, mut geometry, halt) = fake_pool(3);
        // The helpers are up.
        all(&mut geometry, &slow_parts(20, 60, dir.path()));
        let began = Instant::now();
        let stop = std::thread::spawn({
            let halt = halt.clone();
            move || {
                std::thread::sleep(Duration::from_millis(300));
                halt.hold();
            }
        });
        let answers = all(&mut geometry, &slow_parts(9, 20_000, dir.path()));
        stop.join().unwrap();
        assert!(began.elapsed() < Duration::from_secs(10));
        for answer in answers.into_iter().flatten() {
            assert_eq!(answer.unwrap_err().code, ErrorCode::LimitExceeded);
        }
    }

    #[test]
    fn a_helper_has_a_log_of_its_own_and_ends_when_it_rests() {
        let spec = worker_spec(
            PathBuf::from("py"),
            Some(PathBuf::from("logs/geometry.log")),
        );
        let helpers = pool::specs(&spec, 3);
        let of = |spec: &WorkerSpec| (spec.name.clone(), spec.log_file.clone().unwrap());
        assert_eq!(
            helpers.iter().map(of).collect::<Vec<_>>(),
            [2, 3].map(|n| (
                format!("geometry-{n}"),
                PathBuf::from(format!("logs/geometry-{n}.log"))
            ))
        );
        assert!(helpers.iter().all(|spec| spec.rest_after.is_some()));
        assert_eq!(spec.rest_after, None, "the first worker stays warm");
        assert!(pool::specs(&spec, 1).is_empty());
        assert!((1..=pool::MOST).contains(&pool::size()));
    }

    /// NF-03: a check beside a rebuild must not slow it down.
    #[test]
    fn only_the_worker_of_the_checks_gives_way() {
        let spec = worker_spec(PathBuf::from("py"), None);
        let checks = checks_spec(&spec);
        assert_eq!(checks.name, CHECKS);
        assert!(checks.gives_way);
        assert!(!spec.gives_way);
        assert!(pool::specs(&spec, 4).iter().all(|spec| !spec.gives_way));
    }
}

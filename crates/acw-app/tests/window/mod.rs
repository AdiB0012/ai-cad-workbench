//! The app's window for the tests that need the real geometry worker
//! (`workflow.rs`, `feedback.rs`, `print_fixes.rs`, `optimize.rs`,
//! `message_after_accept.rs`, `placed_parts.rs`, `build_plates.rs` and
//! `assembly_time.rs`): the app on Tauri's mock runtime with the worker and a
//! library, driven through its IPC commands as the UI drives them.

// Each of these tests is a program of its own and uses a part of this one.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use acw_app::calibration::Coupons;
use acw_app::commands::Bench;
use acw_app::geometry::{Exporter, with_app_cache, worker_spec};
use acw_app::startup::StartClock;
use acw_app::workbench::Workbench;
use acw_app::{Options, Shell};
use acw_gateway::Provider;
use acw_workers::{Supervisor, WorkerSpec};
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};

/// The app's window.
pub struct Run {
    pub app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    supervisor: Arc<Supervisor>,
    pub project: PathBuf,
}

/// The app as [`launch`] starts it, with a new project in `dir/project`.
pub fn start(dir: &Path, model: Option<Arc<dyn Provider>>) -> Run {
    start_with(dir, model, |_| {})
}

/// As [`start`], on a worker whose spec `change` changed.
pub fn start_with(
    dir: &Path,
    model: Option<Arc<dyn Provider>>,
    change: impl FnOnce(&mut WorkerSpec),
) -> Run {
    let run = launch_with(dir, model, 1, change);
    run.create_project();
    run
}

/// The app with `model` as the AI, if any, the real geometry worker, its
/// settings in `dir/config` and a library in `dir/data`.
pub fn launch(dir: &Path, model: Option<Arc<dyn Provider>>) -> Run {
    launch_with(dir, model, 1, |_| {})
}

/// As [`launch`], with `workers` that rebuild parts side by side (AD-12), of
/// a spec that `change` changed.
pub fn launch_with(
    dir: &Path,
    model: Option<Arc<dyn Provider>>,
    workers: usize,
    change: impl FnOnce(&mut WorkerSpec),
) -> Run {
    let python = std::env::var_os("ACW_PYTHON").expect("set ACW_PYTHON to the worker's Python");
    let mut shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
    shell.provider = model;
    let app = acw_app::builder(mock_builder(), shell)
        .build(mock_context(noop_assets()))
        .unwrap();
    // The mock runtime runs no setup, so the test starts what the app's
    // setup starts: the settings with the first-run guide, the worker, the
    // coupon's exporter and the library.
    let bench = app.state::<Bench>();
    if bench.start_net(app.handle(), Some(dir.join("config"))) {
        bench.start_first_run();
    }
    let app_cache = dir.join("app-cache");
    let mut spec = with_app_cache(worker_spec(PathBuf::from(python), None), &app_cache);
    // The first rebuild waits for the kernel to load.
    spec.call_limit = Duration::from_secs(180);
    change(&mut spec);
    // The app's own wiring (geometry::start).
    let (supervisor, make) = acw_app::geometry::session(spec, workers, bench.worker_halt());
    bench.set_geometry(make);
    app.state::<Coupons>()
        .set(Exporter::new(Arc::clone(&supervisor), Some(&app_cache)));
    app.state::<Bench>()
        .start_library(app.handle(), Some(dir.join("data")));
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let project = dir.join("project");
    let run = Run {
        app,
        window,
        supervisor,
        project,
    };
    run.wait_for_library();
    run
}

impl Run {
    /// A new project in the test's folder, as "New project" makes it.
    pub fn create_project(&self) {
        let folder = self.project.to_str().unwrap();
        self.invoke("project_create", json!({ "folder": folder }))
            .unwrap();
    }

    /// Calls `cmd` with `args` as the UI sends them (ui/src/lib/core/types.ts).
    pub fn invoke(&self, cmd: &str, args: Value) -> Result<Value, Value> {
        let request = InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: if cfg!(windows) {
                "http://tauri.localhost"
            } else {
                "tauri://localhost"
            }
            .parse()
            .unwrap(),
            body: InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };
        get_ipc_response(&self.window, request).map(|body| body.deserialize().unwrap())
    }

    pub fn slices(&self) -> Value {
        self.invoke("project_snapshot", json!({})).unwrap()["slices"].clone()
    }

    /// Waits until the view shows every part as it is now, and says how long
    /// that took.
    pub fn all_built(&self) -> Duration {
        let began = Instant::now();
        let bench = self.app.state::<Bench>();
        while bench.read(Workbench::view_waiting) {
            assert!(began.elapsed() < Duration::from_secs(600), "still building");
            std::thread::sleep(Duration::from_millis(5));
        }
        began.elapsed()
    }

    /// The geometry workers that run now.
    pub fn workers_running(&self) -> usize {
        let running = |name: &&str| self.supervisor.status(name).is_some_and(|it| it.running);
        self.supervisor.workers().filter(running).count()
    }

    fn wait_for_library(&self) {
        let asked = Instant::now();
        loop {
            let materials = self.slices()["materials"].clone();
            if materials["editable"] == true {
                return;
            }
            assert!(materials["error"].is_null(), "{materials}");
            assert!(asked.elapsed() < Duration::from_secs(5), "{materials}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits until `done` says so of the window's slices.
    pub fn wait_for(&self, done: impl Fn(&Value) -> bool) -> Value {
        let asked = Instant::now();
        loop {
            let slices = self.slices();
            if done(&slices) {
                return slices;
            }
            assert!(asked.elapsed() < Duration::from_secs(180), "{slices:#}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The undo history's labels.
    pub fn undo(&self) -> Value {
        self.slices()["history"]["undo"].clone()
    }

    /// `part` as the project tree shows it.
    pub fn part(&self, part: &str) -> Value {
        let parts = self.slices()["parts"].clone();
        let shown = parts.as_array().unwrap().iter().find(|p| p["id"] == part);
        shown
            .unwrap_or_else(|| panic!("no part {part}: {parts}"))
            .clone()
    }

    /// The status of `part` in the project tree (F-900).
    pub fn status(&self, part: &str) -> Value {
        self.part(part)["lifecycle"]["status"].clone()
    }

    /// The user's hand edit with `tool`, as a control or a click in the
    /// window sends it. Fails on one that is refused.
    pub fn edit(&self, tool: &str, input: Value) -> Value {
        self.change(
            "edit_call",
            json!({ "tool": tool, "input": input, "label": tool }),
        )
    }

    /// An edit command `cmd` on the model as it is shown.
    pub fn change(&self, cmd: &str, mut args: Value) -> Value {
        args["based_on"] = self.slices()["project"]["revision"].clone();
        let done = self.invoke(cmd, args.clone()).unwrap();
        assert_eq!(done["result"]["ok"], true, "{cmd} {args}: {done}");
        done["result"]["measure"].clone()
    }

    /// Exports `part` for the slicer (F-509), and answers the file.
    pub fn export_slicer(&self, part: &str) -> PathBuf {
        let exported = self
            .invoke(
                "export_call",
                json!({ "tool": "export_slicer_3mf", "input": { "part": part }, "label": "For the slicer" }),
            )
            .unwrap();
        assert_eq!(exported["ok"], true, "{exported}");
        self.project
            .join(exported["measure"]["file"].as_str().unwrap())
    }

    /// What the app does as it ends: it saves and closes the project, and
    /// stops what runs.
    pub fn close_for_good(&self) {
        let bench = self.app.state::<Bench>();
        bench.close_for_good(self.app.handle()).unwrap();
    }

    /// Closes the app and stops the geometry worker, at the end of a test.
    pub fn stop(self) {
        drop(self.app);
        tauri::async_runtime::handle().block_on(self.supervisor.shutdown());
    }
}

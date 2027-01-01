//! IPC commands the UI calls through Tauri `invoke` (docs/architecture.md,
//! "Talking to the core"). The UI mirrors every name and result shape in
//! `ui/src/lib/core/types.ts`; `ui/src/lib/core/mock.ts` answers them in
//! UI tests.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, Runtime, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use acw_agent::{Cause, Limit, MAX_IMAGE_BYTES, Mode, Outcome, RunLimits};
use acw_core::motion::Asked;
use acw_gateway::Provider;
use acw_tools::on_model::ModelSize;
use acw_tools::print_sender::PrintOf;
use acw_tools::swap::others::Others;
use acw_tools::timeline::Page;
use acw_tools::tools::add_ready_part::Language;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;

use crate::Shell;
use crate::assembly::{self, JointsMoved, LiftTravel};
use crate::chat::{AGENT_STREAM, Piece};
use crate::checker::{Checker, LAST_CHECK_WAIT};
use crate::clock;
use crate::history::Unread;
use crate::own_layouts::Offered;
use crate::pictures::LookView;
use crate::problem_report::{ReportView, Reports, SavedReport, WindowInfo};
use crate::recent::Look;
use crate::run::Chosen;
use crate::selection::Target;
use crate::settings::{LimitSettings, Panel, PanelSettings, PriceSettings, Section};
use crate::slicing::{self, Order, Workshop};
use crate::splitting::SplitMode;
use crate::startup::SmokeReport;
use crate::test_piece::TestPieceView;
use crate::turn::TurnControl;
use crate::workbench::{
    Applied, ChatTurn, EditCall, EditDraft, EditResult, Failure, MakeGeometry, NextCheck, Snapshot,
    Workbench,
};

/// The event that carries a [`crate::workbench::Patch`] to the UI.
pub const STATE_PATCH: &str = "state:patch";

/// The product name shown in the window title and the installers.
pub const PRODUCT_NAME: &str = "AI CAD Workbench";

/// What `app_info` returns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppInfo {
    /// The product name.
    pub name: &'static str,
    /// The app version, from the workspace.
    pub version: &'static str,
    /// The operating system: `windows`, `linux` or `macos`.
    pub os: &'static str,
    /// The CPU architecture, for example `x86_64`.
    pub arch: &'static str,
    /// The measured start time, once the UI has reported ready (NF-06).
    pub start_ms: Option<u64>,
}

impl AppInfo {
    /// The info for this build, with the start time measured so far.
    pub fn current(start_ms: Option<u64>) -> Self {
        Self {
            name: PRODUCT_NAME,
            version: env!("CARGO_PKG_VERSION"),
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
            start_ms,
        }
    }
}

/// Name, version and platform of the running app.
#[tauri::command]
pub fn app_info(shell: State<'_, Shell>) -> AppInfo {
    AppInfo::current(shell.clock.ready_ms())
}

/// The UI calls this once it has painted its first frame and takes input.
/// It stops the start clock and returns the start time in milliseconds. In
/// a smoke run it prints the [`SmokeReport`] and ends the app.
#[tauri::command]
pub fn ui_ready<R: Runtime>(app: AppHandle<R>, shell: State<'_, Shell>) -> u64 {
    let (start_ms, report) = shell.ready();
    if let Some(report) = report {
        print_report(&report);
        app.exit(report.exit_code());
    }
    start_ms
}

/// The workbench, shared by the commands and the autosave thread.
#[derive(Clone)]
pub struct Bench {
    workbench: Arc<Mutex<Workbench>>,
    /// The last state sent, kept apart so a snapshot never waits behind
    /// a command that reads or writes files (NF-05).
    shown: Arc<Mutex<Snapshot>>,
    /// Set while a thread builds the parts that wait for their meshes.
    viewing: Arc<AtomicBool>,
    /// Set while the app asks Claude Code whether it is signed in.
    asking_claude_code: Arc<AtomicBool>,
    /// The thread that runs the print checks beside the commands.
    checker: Checker,
    /// The thread that has the slicer work out what the parts take to print
    /// (F-510). A part that changed stops its slicer at once: starting one
    /// again costs nothing.
    slicing: Checker<Order>,
    /// Where it does so; `None` for this computer's own folders.
    workshop: Arc<Mutex<Option<Arc<Workshop>>>>,
    /// When the window last asked for something.
    touched: Arc<Mutex<Instant>>,
    /// The window's commands that wait for the workbench. The view's
    /// builder and the checks let them go first.
    queued: Arc<AtomicUsize>,
    /// The reply that streams, kept apart from the workbench so a piece
    /// never waits for a rebuild.
    reply: Arc<Mutex<Option<Streaming>>>,
    /// The AI turn under way or waiting for a click, kept apart from the
    /// workbench so a stop never waits for a tool call (F-209).
    control: Arc<Mutex<Option<Arc<TurnControl>>>>,
    /// The keychain and the file manager, kept apart from the workbench so
    /// a problem report never waits for a command that hangs (F-121).
    keychain: Arc<Mutex<Option<acw_net::Keychain>>>,
    programs: crate::outside::Programs,
    /// The programs from outside, kept apart so that their calls never wait
    /// for a rebuild (F-310).
    clients: Arc<crate::clients::Clients>,
    /// The timeline, kept apart so that reading it never waits for a
    /// rebuild (NF-05).
    timeline: crate::history::SharedTimeline,
    /// The folders of the recent projects a thread looks at now, so a drive
    /// that does not answer keeps one thread and not one for each look.
    looking: Arc<Mutex<BTreeSet<String>>>,
    /// The thread that tests a model, with a worker and a workbench of its
    /// own (F-312).
    tester: Arc<Mutex<crate::benchmark::Tester>>,
}

/// Clears the flag of an ask of Claude Code when the ask ends, even when
/// it is dropped.
struct Asking(Arc<AtomicBool>);

impl Drop for Asking {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// A reply under way (F-309).
struct Streaming {
    /// The reply's message id.
    turn: u64,
    /// The stop and clock of the reply's turn (F-209).
    control: Arc<TurnControl>,
    /// What it said so far.
    said: Arc<Mutex<String>>,
    task: tauri::async_runtime::JoinHandle<()>,
}

/// How long the background waits before it looks again whether the
/// window's commands are done.
const GIVE_WAY: Duration = Duration::from_millis(1);

/// How long the app's end waits for the reply it stopped. On Windows,
/// ending Claude Code with what it started takes up to 5 s.
const LAST_REPLY_WAIT: Duration = Duration::from_secs(6);

/// How long a turn waits for detection of its model before it goes by
/// what the app knows (F-302, NF-05).
pub const DETECT_WAIT: Duration = Duration::from_secs(2);

/// How long the user waits for the folder of a recent project before the
/// app calls it missing. A drive that is asleep needs a few seconds.
pub const FOLDER_WAIT: Duration = Duration::from_secs(5);

/// Who asks for the workbench.
#[derive(Clone, Copy, PartialEq)]
enum Turn {
    /// A command of the window, which goes first.
    Window,
    /// The view's builder or the print checks, which wait until no command
    /// of the window does.
    Background,
}

/// Clears `viewing` when the builder's thread ends, also by a panic.
struct Viewing(Arc<AtomicBool>);

impl Drop for Viewing {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Default for Bench {
    fn default() -> Self {
        let workbench = Workbench::new();
        let shown = workbench.snapshot();
        let programs = workbench.programs();
        let timeline = workbench.timeline();
        let clients = workbench.clients();
        Self {
            workbench: Arc::new(Mutex::new(workbench)),
            shown: Arc::new(Mutex::new(shown)),
            viewing: Arc::new(AtomicBool::new(false)),
            checker: Checker::default(),
            slicing: Checker::letting_outdated_run(Duration::ZERO),
            workshop: Arc::default(),
            touched: Arc::new(Mutex::new(Instant::now())),
            asking_claude_code: Arc::new(AtomicBool::new(false)),
            queued: Arc::new(AtomicUsize::new(0)),
            reply: Arc::new(Mutex::new(None)),
            control: Arc::new(Mutex::new(None)),
            keychain: Arc::new(Mutex::new(None)),
            programs,
            clients,
            timeline,
            looking: Arc::default(),
            tester: Arc::default(),
        }
    }
}

impl Bench {
    /// Sets up the keychain the providers' keys live in, and asks it on a
    /// blocking thread which providers have one (F-306). Until it answers,
    /// the window shows that as unknown.
    pub fn start_keys<R: Runtime>(&self, app: &AppHandle<R>, keychain: acw_net::Keychain) {
        *self.keychain.lock().unwrap_or_else(PoisonError::into_inner) = Some(keychain.clone());
        let bench = self.clone();
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let status = crate::keys::KeyStatus::read(&keychain);
            let _ = bench.change(&app, move |wb, _| {
                wb.set_keychain(keychain, status);
                Ok(())
            });
        });
    }

    /// Runs `op` on the keychain for `provider`, then sends the window
    /// whether the provider now has a key, or why the keychain failed
    /// (F-306). The keychain is asked outside the workbench's lock, since
    /// it may wait on the user.
    pub fn keys_change<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        provider: &str,
        op: impl FnOnce(&acw_net::Keychain, &str) -> Result<bool, acw_net::NetError>,
    ) -> Result<Applied, Failure> {
        let keychain = self.read(Workbench::keychain).ok_or_else(|| {
            Failure::new(
                "keychain_unavailable",
                "no keychain: the app has not reached it yet",
            )
        })?;
        let answer = op(&keychain, provider).map_err(|err| crate::keys::failure(&err));
        let applied = self.change(app, |wb, _| {
            wb.key_answered(provider, &answer);
            Ok(())
        })?;
        answer.map(|_| applied)
    }

    /// The keychain, to read a provider's key at the moment of use
    /// (F-306). Call it off the async runtime.
    pub fn keychain(&self) -> Option<acw_net::Keychain> {
        self.read(Workbench::keychain)
    }

    /// The programs from outside (F-310).
    pub fn clients(&self) -> Arc<crate::clients::Clients> {
        Arc::clone(&self.clients)
    }

    /// The keychain, without waiting for a command under way.
    pub fn keychain_now(&self) -> Option<acw_net::Keychain> {
        self.keychain
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The model the assistant talks to (F-300). The app connects it before
    /// the window starts, so the window's first snapshot names it; no window
    /// listens for the patch yet.
    pub fn set_provider(&self, provider: Option<Arc<dyn Provider>>) {
        let mut bench = self
            .workbench
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        bench.set_provider(provider);
        if bench.publish().is_some() {
            *self.shown.lock().unwrap_or_else(PoisonError::into_inner) = bench.snapshot();
        }
    }

    /// The app's own logs (F-121), before the window starts: its first
    /// snapshot says how the last run ended.
    pub fn set_problems(&self, problems: crate::problems::Problems) {
        let mut bench = self
            .workbench
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        bench.set_problems(problems);
        if bench.publish().is_some() {
            *self.shown.lock().unwrap_or_else(PoisonError::into_inner) = bench.snapshot();
        }
    }

    /// Opens the library database in the app-data `folder` on a blocking
    /// thread (F-502). Until it is open, the window shows the built-in
    /// materials and edits wait; if it does not open, the window says why.
    pub fn start_library<R: Runtime>(&self, app: &AppHandle<R>, folder: Option<PathBuf>) {
        let bench = self.clone();
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let opened = match &folder {
                Some(folder) => {
                    acw_store::Library::open(&folder.join(acw_store::library::FILE_NAME))
                        .map_err(Failure::from)
                }
                None => Err(Failure::new(
                    "io",
                    "the system gives the app no app-data folder",
                )),
            };
            if let Err(failure) = &opened {
                crate::report!("the library database did not open: {}", failure.detail);
            }
            let _ = bench.change(&app, move |wb, at| {
                if let Some(folder) = &folder {
                    // F-413: the user's own layouts are files beside it.
                    wb.set_layouts_folder(folder);
                }
                wb.set_library(opened);
                // F-305: the same file keeps the cost ledger.
                wb.refresh_costs(at);
                Ok(())
            });
            bench.look_for_recent(&app);
        });
    }

    /// Reads the evaluation tasks in the app's `resources` on a blocking
    /// thread, and remembers where a test of a model runs: with the worker's
    /// `python`, in the app's `cache` folder (F-312).
    pub fn start_benchmark<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        resources: PathBuf,
        python: PathBuf,
        cache: PathBuf,
    ) {
        self.tester().set_place(python, cache);
        let (bench, app) = (self.clone(), app.clone());
        tauri::async_runtime::spawn_blocking(move || {
            let installed = crate::benchmark::Installed::read(&resources);
            if let Err(failure) = &installed {
                crate::report!("no model can be tested: {}", failure.detail);
            }
            let _ = bench.change(&app, move |wb, _| {
                wb.set_benchmark_tasks(installed);
                Ok(())
            });
        });
    }

    fn tester(&self) -> MutexGuard<'_, crate::benchmark::Tester> {
        self.tester.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts the test of a model that the user's click asks for (F-312).
    /// What it tells changes the workbench in the background's turn, so it
    /// never holds up the window.
    pub fn benchmark<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        asked: &crate::benchmark::Asked,
    ) -> Result<Applied, Failure> {
        let (order, applied) = self.change_with(app, |wb, at| wb.benchmark_begin(asked, at))?;
        let (bench, handle, id) = (self.clone(), app.clone(), order.id);
        let tell = move |heard| {
            let _ = bench.change_in_turn(Turn::Background, &handle, |wb, at| {
                wb.benchmark_heard(id, heard, at);
                Ok(())
            });
        };
        let started = self.tester().start(order, tell.clone());
        if let Err(why) = started {
            tell(crate::benchmark::Heard::Over(Err(why.clone())));
            return Err(why);
        }
        Ok(applied)
    }

    /// Looks whether the folders of the recent projects still hold them, and
    /// tells the window of each that changed. It waits for none: every
    /// folder has a thread of its own, since a drive that is not there can
    /// take long to say so (NF-05, NF-06).
    pub fn look_for_recent<R: Runtime>(&self, app: &AppHandle<R>) {
        for look in self.read(Workbench::recent_looks) {
            let name = look.folder.clone();
            let new = self
                .looking
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(name.clone());
            if !new {
                continue;
            }
            let (bench, app) = (self.clone(), app.clone());
            let look = move || {
                let there = look.there();
                bench.looked(&look.folder);
                bench.recent_found(&app, &look, there);
            };
            if let Err(err) = std::thread::Builder::new()
                .name("recent project".into())
                .spawn(look)
            {
                self.looked(&name);
                crate::report!("a recent project was not looked for: no thread: {err}");
            }
        }
    }

    fn looked(&self, folder: &str) {
        self.looking
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(folder);
    }

    /// Takes in whether `look` found the project. What the window shows
    /// already sends it nothing.
    fn recent_found<R: Runtime>(&self, app: &AppHandle<R>, look: &Look, there: bool) {
        if self.read(|wb| wb.recent_differs(look, there)) {
            let _ = self.change(app, |wb, _| {
                wb.recent_found(look, there);
                Ok(())
            });
        }
    }

    /// Opens a project of the list. Whether it is there is asked off the
    /// command queue and for [`FOLDER_WAIT`] at most, so a drive that does
    /// not answer holds up nothing else (NF-05). If the user opened or
    /// closed a project meanwhile, that is what counts, and nothing opens.
    async fn open_recent<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        folder: String,
    ) -> Result<Applied, Failure> {
        let bench = self.clone();
        let (look, switches) = blocking(move || {
            bench.read(|wb| Ok::<_, Failure>((Arc::new(wb.recent_ready(&folder)?), wb.switches())))
        })
        .await??;
        let (answer, answered) = tokio::sync::oneshot::channel();
        let looking = Arc::clone(&look);
        std::thread::Builder::new()
            .name("recent project".into())
            .spawn(move || answer.send(looking.there()))
            .map_err(|err| Failure::new("io", err.to_string()))?;
        let there = tokio::time::timeout(FOLDER_WAIT, answered).await;
        let there = matches!(there, Ok(Ok(true)));
        let (bench, app) = (self.clone(), app.clone());
        blocking(move || {
            if !there {
                bench.recent_found(&app, &look, false);
            }
            bench.change(&app, |wb, at| {
                if wb.switches() != switches {
                    Ok(())
                } else if there {
                    wb.recent_open(&look.folder, at)
                } else {
                    Err(crate::recent::missing(&look.folder))
                }
            })
        })
        .await?
    }

    /// How the app finds out whether a folder holds a project, such as a
    /// test's stand-in for a drive that does not answer.
    pub fn set_has_project(&self, has_project: crate::recent::HasProject) {
        self.workbench
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .set_has_project(has_project);
    }

    /// Starts the egress guard with local-only mode as the settings in
    /// `folder` hold it, and sends the window the connection log as it
    /// grows (F-304, NF-17). Without the guard nothing can go online.
    /// Answers whether this is the app's first start: the folder holds no
    /// settings file yet.
    pub fn start_net<R: Runtime>(&self, app: &AppHandle<R>, folder: Option<PathBuf>) -> bool {
        let loaded = match &folder {
            Some(folder) => crate::settings::load(folder),
            // Without a folder the mode cannot be kept, so it starts on, as
            // for a file that cannot be read (F-304).
            None => crate::settings::Loaded {
                settings: crate::settings::AppSettings {
                    local_only: true,
                    ..crate::settings::AppSettings::default()
                },
                unreadable: Some("the system gives the app no settings folder".into()),
                first_start: false,
            },
        };
        let local_only = loaded.settings.local_only;
        let settings = loaded.settings;
        let net = match acw_net::Net::new(local_only, clock::now) {
            Ok(net) => {
                let bench = self.clone();
                let app = app.clone();
                // A connection can be asked for inside a change, so the new
                // log goes out in a change of its own, later.
                net.on_log(Box::new(move || {
                    let bench = bench.clone();
                    let app = app.clone();
                    tauri::async_runtime::spawn_blocking(move || {
                        let _ = bench.change(&app, |_, _| Ok(()));
                    });
                }));
                Some(Arc::new(net))
            }
            Err(err) => {
                crate::report!("nothing can go online in this session: {err}");
                None
            }
        };
        let mut bench = self
            .workbench
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        bench.set_net(net, folder, settings, loaded.unreadable);
        // As with the model: the window's first snapshot holds the mode.
        if bench.publish().is_some() {
            *self.shown.lock().unwrap_or_else(PoisonError::into_inner) = bench.snapshot();
        }
        loaded.first_start
    }

    /// Opens the first-run guide of an app that starts for the first time,
    /// and starts to measure the time to the first printable part (NF-18,
    /// AC-16). As with the mode, the window's first snapshot holds it.
    pub fn start_first_run(&self) {
        let mut bench = self
            .workbench
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        bench.start_first_run(clock::seconds());
        if bench.publish().is_some() {
            *self.shown.lock().unwrap_or_else(PoisonError::into_inner) = bench.snapshot();
        }
    }

    /// Connects the model the settings pick, with keys from `keychain`
    /// (F-300, F-306). Call it after [`Bench::start_net`], which reads the
    /// settings, then [`Bench::look_for_claude_code`]. As with the model a
    /// test gives, the window's first snapshot names it.
    pub fn start_models(&self, keychain: acw_net::Keychain) {
        let mut bench = self
            .workbench
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        bench.start_models(keychain);
        if bench.publish().is_some() {
            *self.shown.lock().unwrap_or_else(PoisonError::into_inner) = bench.snapshot();
        }
    }

    /// Looks for the user's Claude Code off the command queue and the main
    /// thread, and with `ask` asks it whether it is signed in, then sends
    /// the window what it found (F-313, NF-05). An ask while another runs
    /// starts no second program; the window gets the first one's answer.
    pub async fn look_for_claude_code<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        ask: bool,
    ) -> Result<Applied, Failure> {
        let asking = self.clone();
        let (local_only, workdir, find) = tauri::async_runtime::spawn_blocking(move || {
            asking.read(|wb| {
                (
                    wb.local_only(),
                    wb.claude_code_dir(),
                    wb.claude_code_finder(),
                )
            })
        })
        .await
        .map_err(|err| Failure::new("io", err.to_string()))?;
        let found = if ask {
            if self.asking_claude_code.swap(true, Ordering::AcqRel) {
                let bench = self.clone();
                let app = app.clone();
                return tauri::async_runtime::spawn_blocking(move || {
                    bench.change(&app, |_, _| Ok(()))
                })
                .await
                .map_err(|err| Failure::new("io", err.to_string()))?;
            }
            let _asking = Asking(Arc::clone(&self.asking_claude_code));
            crate::models::check_claude_code(local_only, workdir, find).await?
        } else {
            crate::models::locate_claude_code(find).await?
        };
        let bench = self.clone();
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            bench.change(&app, move |wb, _| {
                wb.claude_code_checked(found);
                Ok(())
            })
        })
        .await
        .map_err(|err| Failure::new("io", err.to_string()))?
    }

    /// Looks for the slicers on this computer off the command queue, then
    /// sends the window what it found (F-509, NF-05). Call it on a blocking
    /// thread.
    pub fn look_for_slicers<R: Runtime>(&self, app: &AppHandle<R>) -> Result<Applied, Failure> {
        self.read(Workbench::programs).look();
        self.change(app, |_, _| Ok(()))
    }

    /// The first look for slicers, on a blocking thread at the app's start.
    pub fn look_for_slicers_in_background<R: Runtime>(&self, app: &AppHandle<R>) {
        let (bench, app) = (self.clone(), app.clone());
        tauri::async_runtime::spawn_blocking(move || {
            if let Err(err) = bench.look_for_slicers(&app) {
                crate::report!("the slicers were not looked for: {}", err.detail);
            }
        });
    }

    /// Detects what `provider`'s model can do, or the model in use's
    /// without one, off the command queue, and takes in what it found
    /// (F-302). Without `again`, a model detection answered for this
    /// session is not asked again.
    pub async fn detect_capabilities<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        provider: Option<String>,
        again: bool,
    ) -> Result<(), Failure> {
        let asking = self.clone();
        let wanted = tauri::async_runtime::spawn_blocking(move || {
            asking.read(|wb| wb.detection_wanted(provider.as_deref(), again))
        })
        .await
        .map_err(|err| Failure::new("io", err.to_string()))??;
        let Some((settings, kind, net, keychain)) = wanted else {
            return Ok(());
        };
        let result = crate::models::detect(&settings, kind, net, keychain).await;
        let (bench, app) = (self.clone(), app.clone());
        tauri::async_runtime::spawn_blocking(move || {
            bench.change(&app, move |wb, _| {
                wb.capabilities_detected(&settings, kind, result);
                Ok(())
            })
        })
        .await
        .map_err(|err| Failure::new("io", err.to_string()))?
        .map(|_| ())
    }

    /// Detects, before a turn starts, what the model in use can do, unless
    /// detection answered for it this session, so the turn's first
    /// request goes by it (F-302). A local server is asked before every
    /// turn, since its context window may have changed (F-307). The turn waits [`DETECT_WAIT`] at most:
    /// a slower detection goes on in the background and the turn goes by
    /// what the app knows, so a server that does not answer holds up no
    /// message for long (NF-05). A detection that fails leaves the turn to
    /// what the app assumed.
    pub(crate) async fn detect_before_turn<R: Runtime>(&self, app: &AppHandle<R>) {
        let detecting = self.detect_in_background(app);
        let _ = tokio::time::timeout(DETECT_WAIT, detecting).await;
    }

    /// Starts the AI turn that `start` answers, once detection has said
    /// what its model can do ([`Bench::detect_before_turn`]), and streams
    /// its first reply.
    async fn start_turn<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        start: impl FnOnce(&mut Workbench, &str) -> Result<ChatTurn, Failure> + Send + 'static,
    ) -> Result<Applied, Failure> {
        self.start_step(app, |wb, at| start(wb, at).map(Some)).await
    }

    /// As [`Bench::start_turn`], for a step of a run (F-215): it may leave
    /// the user to answer first, and then nothing streams.
    async fn start_step<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        start: impl FnOnce(&mut Workbench, &str) -> Result<Option<ChatTurn>, Failure> + Send + 'static,
    ) -> Result<Applied, Failure> {
        self.detect_before_turn(app).await;
        let (bench, app) = (self.clone(), app.clone());
        tauri::async_runtime::spawn_blocking(move || {
            bench.change(&app, |wb, at| {
                // The reply's task, and the record a stop or a close looks
                // for, start while the workbench is held: a command that
                // follows the message finds them (F-309).
                if let Some(turn) = start(wb, at)? {
                    bench.stream(&app, turn);
                }
                Ok(())
            })
        })
        .await
        .map_err(|err| Failure::new("io", err.to_string()))?
    }

    /// Detects in the background what the model in use can do, as
    /// [`Bench::detect_before_turn`] does, and says why it could not in
    /// the log (F-302).
    pub fn detect_in_background<R: Runtime>(
        &self,
        app: &AppHandle<R>,
    ) -> tauri::async_runtime::JoinHandle<()> {
        let (bench, app) = (self.clone(), app.clone());
        tauri::async_runtime::spawn(async move {
            if let Err(err) = bench.detect_capabilities(&app, None, false).await {
                crate::report!("the model's capabilities were not detected: {}", err.detail);
            }
        })
    }

    /// Where the app looks for Claude Code from now on, such as a test's
    /// stand-in (F-313).
    pub fn set_claude_code_finder(&self, find: crate::models::Finder) {
        self.workbench
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .set_claude_code_finder(find);
    }

    /// The egress guard every request of the core goes through (AD-08),
    /// once [`Bench::start_net`] has started it.
    pub fn net(&self) -> Option<Arc<acw_net::Net>> {
        self.read(Workbench::net)
    }

    /// What stops the geometry worker's running call when an AI turn is
    /// stopped (F-209).
    pub fn worker_halt(&self) -> crate::turn::Halt {
        self.workbench
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .halt()
    }

    /// The geometry for projects opened from now on (F-104).
    pub fn set_geometry(&self, geometry: MakeGeometry) {
        self.workbench
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .set_geometry(geometry);
    }

    /// Runs `op` with the time now, then sends the patch it caused, also
    /// when `op` failed. One command runs at a time, and the lock is held
    /// until the patch is sent, so patches reach the UI in order. The lock
    /// is held through any rebuild the change needs (architecture, "Runtime
    /// processes"); [`Bench::snapshot`] never waits for it.
    pub fn change<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        op: impl FnOnce(&mut Workbench, &str) -> Result<(), Failure>,
    ) -> Result<Applied, Failure> {
        self.change_with(app, op).map(|((), applied)| applied)
    }

    /// As [`Bench::change`], and gives back what `op` answered.
    pub fn change_with<R: Runtime, T>(
        &self,
        app: &AppHandle<R>,
        op: impl FnOnce(&mut Workbench, &str) -> Result<T, Failure>,
    ) -> Result<(T, Applied), Failure> {
        self.change_in_turn(Turn::Window, app, op)
    }

    /// The workbench, once it is `turn`'s. The background waits while a
    /// command of the window waits, so a command waits for one part's
    /// rebuild at most (AD-16, NF-05).
    fn workbench(&self, turn: Turn) -> MutexGuard<'_, Workbench> {
        if turn == Turn::Background {
            while self.queued.load(Ordering::Acquire) > 0 {
                std::thread::sleep(GIVE_WAY);
            }
            return self
                .workbench
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
        }
        self.queued.fetch_add(1, Ordering::AcqRel);
        let bench = self
            .workbench
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.queued.fetch_sub(1, Ordering::AcqRel);
        bench
    }

    fn change_in_turn<R: Runtime, T>(
        &self,
        turn: Turn,
        app: &AppHandle<R>,
        op: impl FnOnce(&mut Workbench, &str) -> Result<T, Failure>,
    ) -> Result<(T, Applied), Failure> {
        if turn == Turn::Window {
            *self.touched.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
        }
        let mut bench = self.workbench(turn);
        let result = op(&mut bench, &clock::now());
        // While the workbench is held: once it is let go, a reply that ends
        // may start its turn's next reply, and a turn read before that
        // would stop the new reply (F-309). And before the window hears of
        // the change: the window sends Stop at once, so a turn it shows
        // must already be one a stop finds.
        self.let_go_of_replies(bench.chat_turn());
        self.follow_turn(app, &bench);
        bench.tell_program();
        self.show(app, &mut bench);
        // Only now: the write waits for the disk, and the window must not
        // wait with it (NF-05).
        if bench.save_conversation() {
            self.show(app, &mut bench);
        }
        self.checker.follow(|question| bench.still_asked(question));
        self.slicing.follow(|order| bench.still_slices(order));
        let building = bench.view_waiting();
        let checking = bench.checks_ready();
        let slicing = bench.slicing_ready();
        let revision = bench.revision();
        let unread = bench.take_unread();
        drop(bench);
        if building {
            self.build_view(app);
        }
        if checking {
            self.check(app);
        }
        if slicing {
            self.slice(app);
        }
        if let Some(unread) = unread {
            self.read_history(app, unread);
        }
        result.map(|answer| (answer, Applied { revision }))
    }

    /// Sends the window what changed since the last patch, if anything did.
    fn show<R: Runtime>(&self, app: &AppHandle<R>, bench: &mut Workbench) {
        let Some(patch) = bench.publish() else {
            return;
        };
        *self.shown.lock().unwrap_or_else(PoisonError::into_inner) = bench.snapshot();
        // A patch that does not arrive leaves a gap; the UI then asks for a
        // snapshot.
        if let Err(err) = app.emit(STATE_PATCH, &patch) {
            crate::report!("state:patch {} not sent: {err}", patch.revision);
        }
    }

    /// Reads the earlier sessions of a project just opened off the command
    /// queue: a long log must not hold up the project (F-213, NF-05). The
    /// window hears of it once they are in the timeline.
    fn read_history<R: Runtime>(&self, app: &AppHandle<R>, unread: Unread) {
        let (bench, app) = (self.clone(), app.clone());
        tauri::async_runtime::spawn_blocking(move || {
            if unread.read() {
                let _ = bench.change(&app, |_, _| Ok(()));
            }
        });
    }

    /// Build the parts that wait for their meshes on a thread of their
    /// own, a few per command, so the window's commands take turns with them
    /// in the queue (AD-16): one that waits lets no other part begin. At most
    /// one such thread runs. If it fails,
    /// the parts wait for the next change to try again.
    fn build_view<R: Runtime>(&self, app: &AppHandle<R>) {
        if self.viewing.swap(true, Ordering::AcqRel) {
            return;
        }
        let bench = self.clone();
        let app = app.clone();
        let spawned = std::thread::Builder::new()
            .name("view builder".into())
            .spawn(move || {
                let mut viewing = Viewing(Arc::clone(&bench.viewing));
                loop {
                    let waits = || bench.queued.load(Ordering::Acquire) > 0;
                    let built = bench
                        .change_in_turn(Turn::Background, &app, |wb, _| {
                            Ok(wb.build_view_until(&waits))
                        })
                        .is_ok_and(|(built, _)| built);
                    if built {
                        continue;
                    }
                    drop(viewing);
                    // A change that came in between saw this thread at work
                    // and left its parts to it.
                    let waiting = bench.read(Workbench::view_waiting);
                    if !waiting || bench.viewing.swap(true, Ordering::AcqRel) {
                        break;
                    }
                    viewing = Viewing(Arc::clone(&bench.viewing));
                }
            });
        if let Err(err) = spawned {
            self.viewing.store(false, Ordering::Release);
            crate::report!("the view's parts are not built: no thread: {err}");
        }
    }

    /// Runs the print checks that wait on a thread of their own (F-504,
    /// F-506), once every part has its meshes. The worker is asked while the
    /// workbench is free, so no command waits for a check, a chat message
    /// neither (NF-05). At most one such thread runs. If it fails, the checks
    /// wait for the next change to try again.
    fn check<R: Runtime>(&self, app: &AppHandle<R>) {
        let Some(mut working) = self.checker.start() else {
            return;
        };
        let (bench, app) = (self.clone(), app.clone());
        let spawned = std::thread::Builder::new()
            .name("print checks".into())
            .spawn(move || {
                loop {
                    while bench.check_next(&app) {}
                    drop(working);
                    // As for the view's builder: what came in between was
                    // left to this thread.
                    if !bench.read(Workbench::checks_ready) {
                        break;
                    }
                    let Some(again) = bench.checker.start() else {
                        break;
                    };
                    working = again;
                }
            });
        if let Err(err) = spawned {
            crate::report!("the parts are not checked: no thread: {err}");
        }
    }

    /// Runs one print check that waits, and says whether there was one.
    fn check_next<R: Runtime>(&self, app: &AppHandle<R>) -> bool {
        if self.checker.ended() {
            return false;
        }
        let asked = self.change_in_turn(Turn::Background, app, |wb, _| {
            Ok(match wb.next_check() {
                NextCheck::Nothing => None,
                NextCheck::Done => Some(None),
                // Noted while the workbench is held, so the next change
                // finds the check that runs.
                NextCheck::Ask(aside, question) => {
                    Some(Some((aside, self.checker.asks(*question))))
                }
            })
        });
        let Ok((Some(asked), _)) = asked else {
            return false;
        };
        let Some((aside, running)) = asked else {
            return true;
        };
        let answer = aside.ask(running.question(), &|| running.needed());
        let kept = self.change_in_turn(Turn::Background, app, |wb, _| {
            self.checker.answered();
            if let Some(answer) = answer {
                wb.check_answered(running.question(), answer);
            }
            Ok(())
        });
        kept.is_ok()
    }

    /// Has the slicer work out what the parts take to print, one after the
    /// other, on a thread of its own (F-510). No command waits for it. At
    /// most one such thread runs.
    fn slice<R: Runtime>(&self, app: &AppHandle<R>) {
        // A system that names no folder the app may write to slices nothing.
        let Some(workshop) = self.workshop(app) else {
            return;
        };
        let Some(mut working) = self.slicing.start() else {
            return;
        };
        let (bench, app) = (self.clone(), app.clone());
        let spawned = std::thread::Builder::new()
            .name("slicing".into())
            .spawn(move || {
                loop {
                    while bench.slice_next(&app, &workshop) {}
                    drop(working);
                    // As for the checks: what came in between was left to
                    // this thread.
                    if !bench.read(Workbench::slicing_ready) {
                        break;
                    }
                    let Some(again) = bench.slicing.start() else {
                        break;
                    };
                    working = again;
                }
            });
        if let Err(err) = spawned {
            crate::report!("the parts are not sliced: no thread: {err}");
        }
    }

    /// Slices one part that waits, and says whether there was one.
    fn slice_next<R: Runtime>(&self, app: &AppHandle<R>, workshop: &Workshop) -> bool {
        if self.slicing.ended() {
            return false;
        }
        // Noted while the workbench is held, so the next change finds it.
        let next = self.read(|wb| {
            wb.next_slice()
                .map(|(order, by)| (self.slicing.asks(order), by))
        });
        let Some((running, by)) = next else {
            return false;
        };
        let needed = || running.needed();
        // The user waits for a job of the print dialog.
        let quiet = if running.question().print {
            Duration::ZERO
        } else {
            workshop.quiet
        };
        let outcome = if self.is_left_alone(quiet, &needed) {
            slicing::slice(running.question(), &by, workshop, &needed)
        } else {
            None
        };
        if let Some(Err(why)) = &outcome {
            // No path and no name of the user's: see `NotSliced`.
            crate::report!(
                "a part was not sliced: {}{}",
                why.code,
                why.detail
                    .as_ref()
                    .map(|detail| format!(": {detail}"))
                    .unwrap_or_default()
            );
        }
        let kept = self.change_in_turn(Turn::Background, app, |wb, _| {
            self.slicing.answered();
            wb.sliced(running.question(), outcome);
            Ok(())
        });
        kept.is_ok()
    }

    /// Waits until the window asked for nothing for as long as `quiet`, and
    /// says whether the wait was worth it: `needed` still says yes.
    fn is_left_alone(&self, quiet: Duration, needed: &dyn Fn() -> bool) -> bool {
        while needed() {
            let touched = *self.touched.lock().unwrap_or_else(PoisonError::into_inner);
            let left = quiet.saturating_sub(touched.elapsed());
            if left.is_zero() {
                return true;
            }
            std::thread::sleep(left.min(GIVE_WAY));
        }
        false
    }

    /// Where slicers run: a test's own place, or this computer's folders.
    /// `None` when the system names no folder the app may write to.
    fn workshop<R: Runtime>(&self, app: &AppHandle<R>) -> Option<Arc<Workshop>> {
        let set = self
            .workshop
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if set.is_some() {
            return set;
        }
        Some(Arc::new(Workshop {
            places: slicer_places(app),
            cache: app.path().app_cache_dir().ok()?.join(".cache"),
            run: Arc::new(slicing::run),
            limit: slicing::LIMIT,
            quiet: slicing::QUIET,
        }))
    }

    /// Has the slicing go on at `workshop` from now on: a test's own.
    pub fn slice_at(&self, workshop: Workshop) {
        *self.workshop.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(workshop));
    }

    /// Stops a streaming reply that is no longer the conversation's turn:
    /// its project closed, or it ended. Called while the workbench is held.
    fn let_go_of_replies(&self, turn: Option<u64>) {
        let mut reply = self.reply.lock().unwrap_or_else(PoisonError::into_inner);
        if reply.as_ref().is_some_and(|r| Some(r.turn) != turn)
            && let Some(gone) = reply.take()
        {
            gone.task.abort();
        }
    }

    /// Saves and closes the open project as the app ends. It first stops the
    /// AI turn, and waits until its reply is gone: what the reply started,
    /// such as Claude Code, would go on after the app (F-309, AD-23).
    pub fn close_for_good<R: Runtime>(&self, app: &AppHandle<R>) -> Result<(), Failure> {
        let control = self
            .control
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(control) = control {
            // A call that runs in the worker ends now, so the change below
            // does not wait for a rebuild.
            control.stop(Cause::User);
        }
        self.end_clients_for_good();
        // So does the check that runs: its worker would go on after the app.
        self.checker.end();
        // And the slicer, for the same reason.
        self.slicing.end();
        // And the test of a model, which keeps the tasks that ended.
        self.tester().end();
        let mut streaming = None;
        let closed = self.change(app, |wb, _| {
            streaming = self
                .reply
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            wb.close_for_good()
        });
        if let Some(streaming) = streaming {
            streaming.task.abort();
            let gone = tauri::async_runtime::block_on(async {
                tokio::time::timeout(LAST_REPLY_WAIT, streaming.task).await
            });
            if gone.is_err() {
                crate::report!("the reply under way did not stop on exit");
            }
        }
        if !self.checker.gone(LAST_CHECK_WAIT) {
            crate::report!("the print check under way did not stop on exit");
        }
        if !self.slicing.gone(LAST_CHECK_WAIT) {
            crate::report!("the slicer under way did not stop on exit");
        }
        if !self.tester().gone(LAST_CHECK_WAIT) {
            crate::report!("the model test under way did not stop on exit");
        }
        closed.map(|_| ())
    }

    /// Keeps the record of the AI turn, and its clock, in step with the
    /// workbench after each change (F-209). A turn that runs has its clock
    /// running and a timer for its time limit; one that waits for the
    /// user's click, or has ended, has its clock stopped. Called while the
    /// workbench is held.
    fn follow_turn<R: Runtime>(&self, app: &AppHandle<R>, wb: &Workbench) {
        let now = Instant::now();
        let control = wb.turn_control();
        let before = std::mem::replace(
            &mut *self.control.lock().unwrap_or_else(PoisonError::into_inner),
            control.clone(),
        );
        if let Some(before) = before
            && !control.as_ref().is_some_and(|c| Arc::ptr_eq(c, &before))
        {
            before.pause_clock(now);
        }
        match control {
            Some(control) if wb.chat_turn().is_some() => self.run_clock(app, wb, &control, now),
            Some(control) => control.pause_clock(now),
            None => {}
        }
    }

    /// Runs the turn's clock from `now`, with a timer that stops the turn
    /// when its minutes are up. A clock that runs already keeps its timer.
    fn run_clock<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        wb: &Workbench,
        control: &Arc<TurnControl>,
        now: Instant,
    ) {
        let limit = Duration::from_secs(u64::from(wb.turn_limits().minutes) * 60);
        let Some((left, epoch)) = control.run_clock(limit, now) else {
            return;
        };
        let (bench, app, control) = (self.clone(), app.clone(), Arc::clone(control));
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(left).await;
            // A turn that paused, ended or stopped since set its own timer.
            let current = bench
                .control
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .as_ref()
                .is_some_and(|c| Arc::ptr_eq(c, &control));
            if current
                && control.current(epoch)
                && let Err(err) = bench
                    .halt(&app, Some(control), Cause::Limit(Limit::Time))
                    .await
            {
                crate::report!("the turn did not stop at its time limit: {}", err.detail);
            }
        });
    }

    /// Streams the reply of `turn` on the async runtime. Each piece goes to
    /// the window as an `agent:stream` event as it arrives; the end goes to
    /// the workbench as a change. Dropping the task stops the reply. It is
    /// called while the workbench is held, by the change that started the
    /// turn, so no command can come between the turn and its record.
    ///
    /// The request may have to wait first: for a model that is not loaded
    /// ([`ChatTurn::loads`], F-307), or for a provider that was too busy
    /// ([`ChatTurn::wait`]). A stop ends that wait as it ends a reply.
    fn stream<R: Runtime>(&self, app: &AppHandle<R>, turn: ChatTurn) {
        let said = Arc::new(Mutex::new(String::new()));
        let id = turn.id;
        let control = Arc::clone(&turn.control);
        let task = {
            let said = Arc::clone(&said);
            let bench = self.clone();
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if !turn.wait.is_zero() {
                    tokio::time::sleep(turn.wait).await;
                }
                let Some(turn) = bench.load_model(&app, turn).await else {
                    return;
                };
                let mut seq = 0;
                let mut send = |text: &str, thinking: bool, tools: Vec<String>| {
                    let piece = Piece {
                        turn: id,
                        seq,
                        text: text.to_string(),
                        thinking,
                        tools,
                    };
                    seq += 1;
                    // A piece that does not arrive leaves a gap; the window
                    // then shows the reply when it ends.
                    if let Err(err) = app.emit(AGENT_STREAM, &piece) {
                        crate::report!("agent:stream {id}/{} not sent: {err}", piece.seq);
                    }
                };
                let mut sink = |piece: acw_gateway::Piece<'_>| {
                    let (text, thinking) = match piece {
                        acw_gateway::Piece::Text(text) => (text, false),
                        acw_gateway::Piece::Thinking => ("", true),
                    };
                    said.lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push_str(text);
                    send(text, thinking, Vec::new());
                };
                let outcome = match turn.provider.chat(&turn.request, &mut sink).await {
                    Ok(reply) => Outcome::Ended(reply),
                    Err(err) => Outcome::Failed(err),
                };
                if let Outcome::Ended(reply) = &outcome {
                    let tools = acw_agent::called(reply);
                    if !tools.is_empty() {
                        send("", false, tools);
                    }
                }
                let text = said.lock().unwrap_or_else(PoisonError::into_inner).clone();
                let ended = tauri::async_runtime::spawn_blocking(move || {
                    let streamer = bench.clone();
                    let window = app.clone();
                    bench.change(&app, move |wb, at| {
                        // The reply's calls run while the workbench is held,
                        // and the next reply starts before it is let go, so
                        // no command comes between them (AD-16, F-309).
                        wb.chat_count_late(id, &turn.bill, &outcome, at);
                        if let Some(next) = wb.chat_finish(id, text, outcome, at) {
                            streamer.stream(&window, turn.then(next));
                        }
                        Ok(())
                    })
                });
                if let Err(err) = ended.await {
                    crate::report!("the reply {id} did not end: {err}");
                }
            })
        };
        let before = self
            .reply
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace(Streaming {
                turn: id,
                control,
                said,
                task,
            });
        // A conversation has one reply at a time, so an older record is
        // left over; its reply has ended. A turn's next reply replaces the
        // record of the reply before it, whose task is ending: stopping it
        // changes nothing.
        if let Some(before) = before {
            before.task.abort();
        }
    }

    /// Has the server load the model of `turn` where it says its context
    /// window only then, and fits the request to that window (F-307).
    /// Answers the turn whose reply streams next in this task. `None` when
    /// it ended here, or goes on in a task of its own.
    async fn load_model<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        mut turn: ChatTurn,
    ) -> Option<ChatTurn> {
        let Some(model) = turn.loads.take() else {
            return Some(turn);
        };
        let answer = turn.provider.load().await;
        let (bench, app, id) = (self.clone(), app.clone(), turn.id);
        let loaded = tauri::async_runtime::spawn_blocking(move || {
            bench.change_with(&app, |wb, at| {
                let request = turn.request.clone();
                let Some(next) = wb.chat_loaded(id, model, request, answer, at) else {
                    return Ok(None);
                };
                let turn = turn.then(next);
                if turn.id == id {
                    return Ok(Some(turn));
                }
                bench.stream(&app, turn);
                Ok(None)
            })
        });
        match loaded.await {
            Ok(Ok((turn, _))) => turn,
            Ok(Err(err)) => {
                crate::report!("the reply {id} did not start: {}", err.detail);
                None
            }
            Err(err) => {
                crate::report!("the reply {id} did not start: {err}");
                None
            }
        }
    }

    /// Stops the reply `turn` if it streams, and answers what it said so
    /// far. Called while the workbench is held.
    fn take_reply(&self, turn: u64) -> String {
        let mut reply = self.reply.lock().unwrap_or_else(PoisonError::into_inner);
        if reply.as_ref().is_none_or(|r| r.turn != turn) {
            return String::new();
        }
        let Some(streaming) = reply.take() else {
            return String::new();
        };
        streaming.task.abort();
        streaming
            .said
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Stops the AI turn under way, or the one that waits for a click, for
    /// the user (F-209, F-309).
    async fn stop_turn<R: Runtime>(&self, app: &AppHandle<R>) -> Result<Applied, Failure> {
        self.stop_whose(app, |_| true).await
    }

    /// Stops the turn under way if a program from outside gives its replies
    /// (F-310), as the user's Stop does.
    pub(crate) async fn stop_program<R: Runtime>(
        &self,
        app: &AppHandle<R>,
    ) -> Result<Applied, Failure> {
        self.stop_whose(app, TurnControl::is_a_programs).await
    }

    async fn stop_whose<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        stops: impl FnOnce(&TurnControl) -> bool,
    ) -> Result<Applied, Failure> {
        let control = self
            .control
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .filter(|control| stops(control));
        self.halt(app, control, Cause::User).await
    }

    /// Stops the AI turn of `control` for `cause`: the user's Stop, or its
    /// time limit (F-209, F-309). The turn's call or Verify that runs in
    /// the worker is cancelled at once, so the stop never waits for a
    /// rebuild; a reply that streams ends and keeps what it said. A turn
    /// that has ended since is left as it ended, and a later turn alone.
    async fn halt<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        control: Option<Arc<TurnControl>>,
        cause: Cause,
    ) -> Result<Applied, Failure> {
        let bench = self.clone();
        let app = app.clone();
        let Some(control) = control else {
            // No turn runs or waits: nothing to stop.
            return tauri::async_runtime::spawn_blocking(move || bench.change(&app, |_, _| Ok(())))
                .await
                .map_err(|err| Failure::new("io", err.to_string()))?;
        };
        control.stop(cause);
        let streaming = {
            let mut reply = self.reply.lock().unwrap_or_else(PoisonError::into_inner);
            if reply
                .as_ref()
                .is_some_and(|r| Arc::ptr_eq(&r.control, &control))
            {
                reply.take()
            } else {
                None
            }
        };
        let Some(streaming) = streaming else {
            // No task streams: the turn's reply has not started, or a call
            // waits for the user's click. It ends here, so the window is
            // never left with a Stop that does nothing.
            return tauri::async_runtime::spawn_blocking(move || {
                bench.change(&app, move |wb, at| {
                    if wb.turn_control().is_some_and(|c| Arc::ptr_eq(&c, &control)) {
                        wb.chat_stop_idle(cause, at);
                    }
                    Ok(())
                })
            })
            .await
            .map_err(|err| Failure::new("io", err.to_string()))?;
        };
        streaming.task.abort();
        // Once the task is gone, no piece comes after the text read below.
        let _ = streaming.task.await;
        let text = streaming
            .said
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let turn = streaming.turn;
        tauri::async_runtime::spawn_blocking(move || {
            let streamer = bench.clone();
            bench.change(&app, move |wb, at| {
                // The reply may have ended as the stop came, and its turn
                // gone on with its calls' results: the stop then ends the
                // turn's reply that streams now.
                wb.chat_stop(
                    turn,
                    text,
                    |current| streamer.take_reply(current),
                    cause,
                    at,
                );
                Ok(())
            })
        })
        .await
        .map_err(|err| Failure::new("io", err.to_string()))?
    }

    /// Everything the window shows now. It does not wait for a command
    /// under way.
    pub fn snapshot(&self) -> Snapshot {
        self.shown
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Where the parts stand with the joints moved as `asked`, from what the
    /// window was last sent (F-111). It does not wait for a command under
    /// way.
    pub fn joint_positions(&self, asked: &[Asked]) -> JointsMoved {
        self.standing(|slices| slices.positions(asked))
    }

    /// How far the part at `place` goes up and down in its loop of joints,
    /// with the others moved as `asked` (F-111). As
    /// [`Bench::joint_positions`], it does not wait.
    pub fn lift_travel(&self, asked: &[Asked], place: &str) -> Option<LiftTravel> {
        self.standing(|slices| slices.lift_travel(asked, place))
    }

    fn standing<T>(&self, look: impl FnOnce(assembly::Slices<'_>) -> T) -> T {
        let shown = self.shown.lock().unwrap_or_else(PoisonError::into_inner);
        let slices = &shown.slices;
        look(assembly::Slices {
            places: &slices.places,
            joints: &slices.joints,
            skeleton: &slices.skeleton,
            steering: &slices.steering,
        })
    }

    /// The open project's folder, as last sent to the window. It does not
    /// wait for a command under way.
    pub fn project_folder(&self) -> Option<PathBuf> {
        self.shown
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .slices
            .project
            .as_ref()
            .map(|p| PathBuf::from(&p.folder))
    }

    /// Reads the workbench without changing it. It waits for a command
    /// under way.
    pub fn read<T>(&self, op: impl FnOnce(&Workbench) -> T) -> T {
        op(&self.workbench(Turn::Window))
    }
}

/// A turn a program from outside begins (F-310): the workbench starts it, and
/// it streams as any other.
impl Bench {
    pub(crate) fn start_program<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        start: impl FnOnce(&mut Workbench, &str) -> Result<(ChatTurn, u64), Failure>,
    ) -> Result<u64, Failure> {
        self.change_with(app, |wb, at| {
            let (turn, call) = start(wb, at)?;
            self.stream(app, turn);
            Ok(call)
        })
        .map(|(call, _)| call)
    }
}

/// Runs what may wait, for the workbench or the disk, off the async runtime.
pub(crate) async fn blocking<T: Send + 'static>(
    op: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Failure> {
    tauri::async_runtime::spawn_blocking(op)
        .await
        .map_err(|err| Failure::new("io", err.to_string()))
}

/// Runs a change off the async runtime, so the UI's other commands are
/// answered while it works (NF-05).
async fn in_background<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    op: impl FnOnce(&mut Workbench, &str) -> Result<(), Failure> + Send + 'static,
) -> Result<Applied, Failure> {
    let bench = bench.inner().clone();
    tauri::async_runtime::spawn_blocking(move || bench.change(&app, op))
        .await
        .map_err(|err| Failure::new("io", err.to_string()))?
}

/// Everything the window shows, at one revision. The UI asks once at
/// start and again whenever a patch does not follow the one it holds.
#[tauri::command]
pub fn project_snapshot(bench: State<'_, Bench>) -> Snapshot {
    bench.snapshot()
}

/// Where every joint is, where the parts stand and how the wheels do once the
/// joints are moved as `asked`, the last one moved at the end (F-111, F-412).
/// It only looks: neither
/// the project nor the state of the core changes (F-902).
#[tauri::command(rename_all = "snake_case")]
pub fn joint_positions(bench: State<'_, Bench>, asked: Vec<Asked>) -> JointsMoved {
    bench.joint_positions(&asked)
}

/// How far up and down the part at `place` goes with the other joints as
/// `asked`, which joint ends its travel (F-111), and how its wheel stands on
/// the way (F-412). `None` for one that is on
/// no loop of joints. It only looks.
#[tauri::command(rename_all = "snake_case")]
pub fn lift_travel(
    bench: State<'_, Bench>,
    asked: Vec<Asked>,
    place: String,
) -> Option<LiftTravel> {
    bench.lift_travel(&asked, &place)
}

/// The system's folder picker, over the window. `title` comes from the
/// UI, in its language (NF-19). `None` when the user cancels.
#[tauri::command(rename_all = "snake_case")]
pub async fn project_pick_folder<R: Runtime>(
    window: WebviewWindow<R>,
    title: String,
) -> Result<Option<String>, Failure> {
    let picker = window.dialog().file().set_title(title).set_parent(&window);
    let picked = tauri::async_runtime::spawn_blocking(move || picker.blocking_pick_folder())
        .await
        .map_err(|err| Failure::new("io", err.to_string()))?;
    picked
        .map(|path| path.into_path().map(|p| p.display().to_string()))
        .transpose()
        .map_err(|err| Failure::new("io", err.to_string()))
}

/// Saves the fit-test coupon as a 3MF where the user picks, in the
/// system's save dialog (F-501). `title` and `filter` come from the UI,
/// in its language (NF-19). `None` when the user cancels.
#[tauri::command(rename_all = "snake_case")]
pub async fn calibration_save_coupon<R: Runtime>(
    window: WebviewWindow<R>,
    coupons: State<'_, crate::calibration::Coupons>,
    title: String,
    filter: String,
) -> Result<Option<crate::calibration::SavedCoupon>, Failure> {
    let picker = window
        .dialog()
        .file()
        .set_title(title)
        .set_parent(&window)
        .set_file_name(crate::calibration::COUPON_FILE)
        .add_filter(filter, &[crate::calibration::COUPON_FORMAT]);
    let picked = tauri::async_runtime::spawn_blocking(move || picker.blocking_save_file())
        .await
        .map_err(|err| Failure::new("io", err.to_string()))?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let target = picked
        .into_path()
        .map_err(|err| Failure::new("io", err.to_string()))?;
    coupons.save(target).await.map(Some)
}

/// The fit table a coupon report gives for a printer and a built-in
/// material, as the rules engine works it out (F-501, AD-04). It changes
/// nothing; `calibration_invalid` says why a report is refused. It waits
/// for the workbench, so it runs on a blocking thread (NF-05).
#[tauri::command(rename_all = "snake_case")]
pub async fn calibration_preview(
    bench: State<'_, Bench>,
    printer: String,
    material: String,
    report: acw_rules::fit::CouponReport,
) -> Result<crate::calibration::TableView, Failure> {
    let bench = bench.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        bench.read(|wb| wb.preview_calibration(&printer, &material, &report))
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))?
    .map(|table| crate::calibration::preview_view(&table))
}

/// Calibrates a printer and a built-in material from the user's coupon
/// report: the fits slice shows the calibrated table (F-501).
#[tauri::command(rename_all = "snake_case")]
pub async fn calibration_save<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    printer: String,
    material: String,
    report: acw_rules::fit::CouponReport,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| {
        wb.calibrate(&printer, &material, &report)
    })
    .await
}

/// Makes a project in an empty or new folder and opens it: an empty one, or
/// one that starts from a layout (F-413).
#[tauri::command(rename_all = "snake_case")]
pub async fn project_create<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    folder: String,
    layout: Option<LayoutStart>,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| {
        let folder = PathBuf::from(folder);
        match layout {
            None => wb.create(&folder, at),
            Some(start) => wb.create_from(&folder, &start.input, &start.label, at),
        }
    })
    .await
}

/// The layout a new project starts from.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayoutStart {
    /// What `start_layout@1` takes.
    pub input: acw_tools::tools::start_layout::StartLayoutInput,
    /// What the step is called in the undo history.
    pub label: String,
}

/// The layouts a new project can start from, each with a picture and what it
/// needs (F-413). It waits for the workbench, so it runs on a blocking thread
/// (NF-05).
#[tauri::command(rename_all = "snake_case")]
pub async fn layouts_offered(
    bench: State<'_, Bench>,
    language: Language,
) -> Result<Offered, Failure> {
    let bench = bench.inner().clone();
    tauri::async_runtime::spawn_blocking(move || bench.read(|wb| wb.layouts_offered(language)))
        .await
        .map_err(|err| Failure::new("io", err.to_string()))?
}

/// The system's file picker for a layout of the user's, over the window
/// (F-413). The core reads the file and keeps a copy; the window never names
/// a path (F-810). `title` and `filter` come from the UI, in its language
/// (NF-19). The answer is the layout's id, and `None` when the user cancels.
#[tauri::command(rename_all = "snake_case")]
pub async fn layout_add<R: Runtime>(
    window: WebviewWindow<R>,
    bench: State<'_, Bench>,
    title: String,
    filter: String,
) -> Result<Option<String>, Failure> {
    let bench = bench.inner().clone();
    let picker = window.dialog().file().set_title(title).set_parent(&window);
    let picker = picker.add_filter(filter, &["toml"]);
    tauri::async_runtime::spawn_blocking(move || {
        let Some(picked) = picker.blocking_pick_file() else {
            return Ok(None);
        };
        let picked = picked
            .into_path()
            .map_err(|err| Failure::new("io", err.to_string()))?;
        let text = crate::own_layouts::read(&picked)?;
        bench.read(|wb| wb.layout_add(&text)).map(Some)
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))?
}

/// Removes the user's layout file `file`, named as [`layouts_offered`] names
/// it.
#[tauri::command(rename_all = "snake_case")]
pub async fn layout_remove(bench: State<'_, Bench>, file: String) -> Result<(), Failure> {
    let bench = bench.inner().clone();
    tauri::async_runtime::spawn_blocking(move || bench.read(|wb| wb.layout_remove(&file)))
        .await
        .map_err(|err| Failure::new("io", err.to_string()))?
}

/// Opens a project; the open one is saved first.
#[tauri::command(rename_all = "snake_case")]
pub async fn project_open<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    folder: String,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| {
        wb.open(&PathBuf::from(folder), at)
    })
    .await
}

/// The user's answer to a crash recovery: restore the edits or discard
/// them (F-115).
#[tauri::command(rename_all = "snake_case")]
pub async fn project_recover<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    restore: bool,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| wb.recover(restore, at)).await
}

/// Saves and closes the open project.
#[tauri::command]
pub async fn project_close<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
) -> Result<Applied, Failure> {
    in_background(app, bench, |wb, _| wb.close()).await
}

/// Keeps the window's picture of the open project's model, a PNG in base64,
/// for the list of recent projects.
#[tauri::command(rename_all = "snake_case")]
pub async fn project_picture<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    folder: String,
    picture: String,
) -> Result<Applied, Failure> {
    let png = BASE64
        .decode(picture)
        .map_err(|err| Failure::new("bad_picture", err.to_string()))?;
    crate::recent::check_picture(&png)?;
    in_background(app, bench, move |wb, _| wb.project_picture(&folder, &png)).await
}

/// Looks again whether the recent projects are still in their folders. It
/// answers at once; the window hears of each folder that changed.
#[tauri::command]
pub async fn recent_look<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
) -> Result<(), Failure> {
    let bench = bench.inner().clone();
    blocking(move || bench.look_for_recent(&app)).await
}

/// Opens a project of the list with one click; the open one is saved first.
#[tauri::command(rename_all = "snake_case")]
pub async fn recent_open<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    folder: String,
) -> Result<Applied, Failure> {
    let bench = bench.inner().clone();
    bench.open_recent(&app, folder).await
}

/// Opens the project in `to`, where the user found the one the list has in
/// `folder`.
#[tauri::command(rename_all = "snake_case")]
pub async fn recent_moved<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    folder: String,
    to: String,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| {
        wb.recent_moved(&folder, Path::new(&to), at)
    })
    .await
}

/// Takes a project off the list. Its folder stays as it is.
#[tauri::command(rename_all = "snake_case")]
pub async fn recent_remove<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    folder: String,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.recent_remove(&folder)).await
}

/// The picture of a project on the list, a PNG in base64, or `None` while it
/// has none.
#[tauri::command(rename_all = "snake_case")]
pub async fn recent_picture(
    bench: State<'_, Bench>,
    folder: String,
) -> Result<Option<String>, Failure> {
    let bench = bench.inner().clone();
    let png = blocking(move || bench.read(|wb| wb.recent_picture(&folder))).await??;
    Ok(png.map(|png| BASE64.encode(png)))
}

/// Takes back the last step (F-205), or, with `to`, each step down to that
/// entry of the timeline. `based_on` is the model revision the UI showed; a
/// newer model refuses with `stale`.
#[tauri::command(rename_all = "snake_case")]
pub async fn edit_undo<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    based_on: u64,
    to: Option<u64>,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| match to {
        Some(entry) => wb.undo_to(entry, based_on, at),
        None => wb.undo(based_on, at),
    })
    .await
}

/// Makes the last undone step again, or, with `to`, each up to that entry
/// of the timeline.
#[tauri::command(rename_all = "snake_case")]
pub async fn edit_redo<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    based_on: u64,
    to: Option<u64>,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| match to {
        Some(entry) => wb.redo_to(entry, based_on, at),
        None => wb.redo(based_on, at),
    })
    .await
}

/// The entries of the timeline that changed since the stamp `since`, or all
/// of them (F-213). It waits for no edit and no build.
#[tauri::command(rename_all = "snake_case")]
pub async fn history_read(bench: State<'_, Bench>, since: Option<u64>) -> Result<Page, Failure> {
    let timeline = bench.timeline.clone();
    blocking(move || timeline.page(since)).await
}

/// What a hand edit answers: the view revision its change reached, as
/// [`Applied`], and the tool's result.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Edited {
    pub revision: u64,
    pub result: EditResult,
}

/// A hand edit: one call of a tool that changes the model, as the user's
/// (F-107, F-902). It goes through the tool registry and the rebuild gate,
/// lands in the action log and is one undo step. `label` names it in the
/// history, in the UI's language. A refused call answers with its error.
/// `confirmed` is the user's click on the window's confirmation dialog of
/// a `confirm` tool (F-209); left out, it is false.
#[tauri::command(rename_all = "snake_case")]
pub async fn edit_call<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    tool: String,
    input: Value,
    label: String,
    confirmed: Option<bool>,
    based_on: u64,
) -> Result<Edited, Failure> {
    let bench = bench.inner().clone();
    let confirmed = confirmed.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        bench.change_with(&app, |wb, at| {
            wb.edit(&tool, &input, &label, confirmed, based_on, at)
        })
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))?
    .map(|(result, applied)| Edited {
        revision: applied.revision,
        result,
    })
}

/// A hand edit that takes several calls, such as a shape and the extrusion
/// of it (F-107, F-902): the calls the assistant would make, as one undo
/// step. The first refused call refuses the edit.
#[tauri::command(rename_all = "snake_case")]
pub async fn edit_calls<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    calls: Vec<EditCall>,
    label: String,
    based_on: u64,
) -> Result<Edited, Failure> {
    let bench = bench.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        bench.change_with(&app, |wb, at| wb.edit_all(&calls, &label, based_on, at))
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))?
    .map(|(result, applied)| Edited {
        revision: applied.revision,
        result,
    })
}

/// What [`edit_calls`] would answer, and the change as the view shows one
/// that waits (F-205), without committing anything (architecture, "Live
/// edits").
#[tauri::command(rename_all = "snake_case")]
pub async fn edit_calls_preview<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    calls: Vec<EditCall>,
    based_on: u64,
) -> Result<EditDraft, Failure> {
    let bench = bench.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        bench.change_with(&app, |wb, at| wb.preview_all(&calls, based_on, at))
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))?
    .map(|(draft, _)| draft)
}

/// Every kind of joint for `cut` of `part`, as `calls` would split it
/// (F-803, F-507): what the joint picker shows for a cut that the user is
/// still moving. It answers as `suggest_joints` does and changes nothing.
#[tauri::command(rename_all = "snake_case")]
pub async fn split_joints<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    calls: Vec<EditCall>,
    based_on: u64,
    part: String,
    cut: String,
    comes_apart: Option<bool>,
) -> Result<EditResult, Failure> {
    let bench = bench.inner().clone();
    blocking(move || {
        bench.change_with(&app, |wb, at| {
            wb.split_joints(&calls, based_on, (&part, &cut), comes_apart, at)
        })
    })
    .await?
    .map(|(result, _)| result)
}

/// Corrects the fit table of a part's printer and material from what the
/// user reported on its prints (F-904): the library keeps the corrected
/// table and the project moves to it, in one undo step. The window sends
/// only which part: the core works the numbers out (AD-04). `label` names
/// the step in the history. A correction that is refused answers with its
/// error, and changes nothing.
#[tauri::command(rename_all = "snake_case")]
pub async fn fit_table_correct<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    part: String,
    label: String,
    based_on: u64,
) -> Result<Edited, Failure> {
    let bench = bench.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        bench.change_with(&app, |wb, at| {
            wb.correct_fit_table(&part, &label, based_on, at)
        })
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))?
    .map(|(result, applied)| Edited {
        revision: applied.revision,
        result,
    })
}

/// What [`edit_call`] would answer, without committing anything: a slider
/// shows each value of a drag this way (architecture, "Live edits").
#[tauri::command(rename_all = "snake_case")]
pub async fn edit_preview<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    tool: String,
    input: Value,
    based_on: u64,
) -> Result<EditResult, Failure> {
    let bench = bench.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        bench.change_with(&app, |wb, at| wb.preview(&tool, &input, based_on, at))
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))?
    .map(|(result, _)| result)
}

/// The tools the right-click menu may offer, with their input schemas
/// (F-120): the `propose` and `read` tools a model may call too while it
/// builds. A tool version never changes, so the answer is the same for the
/// whole run and the window asks once (AD-01). It needs no project.
#[tauri::command]
pub async fn tools_list() -> Vec<Value> {
    static TOOLS: std::sync::OnceLock<Vec<Value>> = std::sync::OnceLock::new();
    TOOLS
        .get_or_init(|| acw_tools::catalogue::menu_tools(&acw_tools::Registry::new()))
        .clone()
}

/// A read tool on the committed model, such as `measure` (F-109). It
/// takes its turn in the queue like a change (AD-16), and changes nothing.
#[tauri::command(rename_all = "snake_case")]
pub async fn read_call<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    tool: String,
    input: Value,
) -> Result<EditResult, Failure> {
    let bench = bench.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        bench.change_with(&app, |wb, at| wb.read(&tool, &input, at))
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))?
    .map(|(result, _)| result)
}

/// The sizes the view writes on the committed model beside what the user
/// picked there: `reference` names it in `part`, as the selection does
/// (ACW-151; F-109). It changes nothing.
#[tauri::command(rename_all = "snake_case")]
pub async fn model_sizes(
    bench: State<'_, Bench>,
    part: String,
    reference: Value,
) -> Result<Vec<ModelSize>, Failure> {
    let bench = bench.inner().clone();
    blocking(move || bench.read(|wb| wb.model_sizes(&part, &reference))).await
}

/// What the files of `part` come to at each export resolution (F-702): how
/// far their triangles lie from the surfaces, how many there are, and the
/// bytes of a 3MF and an STL. It writes nothing. The second geometry worker
/// makes the meshes, so no command waits for it.
#[tauri::command(rename_all = "snake_case")]
pub async fn export_sizes(
    bench: State<'_, Bench>,
    looker: State<'_, crate::imports::Looker>,
    sizes: State<'_, crate::resolution::Sizes>,
    part: String,
) -> Result<Vec<crate::resolution::ExportSize>, Failure> {
    let bench = bench.inner().clone();
    let (root, request) = blocking(move || bench.read(|wb| wb.to_size(&part))).await??;
    sizes.of(&looker, &root, &request).await
}

/// An export tool on the committed model, such as `export` (F-702): it
/// writes a file to the project's `exports/`. The answer names the file. It
/// rebuilds the part, so it runs on a blocking thread, as [`edit_call`]
/// does. `confirmed` is the user's click for a `confirm` tool, as there:
/// `open_in_slicer` starts the user's slicer with the file (F-509).
#[tauri::command(rename_all = "snake_case")]
pub async fn export_call<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    tool: String,
    input: Value,
    label: String,
    confirmed: Option<bool>,
) -> Result<EditResult, Failure> {
    let bench = bench.inner().clone();
    let confirmed = confirmed.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        bench.change_with(&app, |wb, at| {
            wb.export(&tool, &input, &label, confirmed, at)
        })
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))?
    .map(|(result, _)| result)
}

/// Shows a file of the open project's `exports/` in the system's file
/// manager. `file` is its path as the export's answer named it, from the
/// project folder (F-702).
#[tauri::command(rename_all = "snake_case")]
pub async fn export_show(bench: State<'_, Bench>, file: String) -> Result<(), Failure> {
    let bench = bench.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (folder, programs) = bench.read(|wb| (wb.project_root(), wb.programs()));
        let folder = folder.ok_or_else(|| Failure::new("no_project", "no project is open"))?;
        programs.show(&folder, &file)
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))?
}

/// Keeps an error of the window in the app's error log, for a problem
/// report (F-121): one it shows, or a bug in its own code. It answers
/// nothing, since nothing is to be done about it.
#[tauri::command(rename_all = "snake_case")]
pub fn problem_note(shell: State<'_, Shell>, text: String) {
    shell.problems.window_said(&text);
}

/// Makes a problem report and shows it to the window: nothing is saved, and
/// nothing is sent (F-121). It does not wait for a command that hangs.
#[tauri::command(rename_all = "snake_case")]
pub async fn problem_report<R: Runtime>(
    app: AppHandle<R>,
    reports: State<'_, Reports>,
    window: WindowInfo,
) -> Result<ReportView, Failure> {
    reports.prepare(&app, window).await
}

/// Saves the report the window shows as one zip file where the user picks,
/// in the system's save dialog, with the project's files if they want them
/// in it. `title` and `filter` come from the UI, in its language (NF-19).
/// `None` when the user cancels.
#[tauri::command(rename_all = "snake_case")]
pub async fn problem_report_save<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    reports: State<'_, Reports>,
    title: String,
    filter: String,
    project: bool,
) -> Result<Option<SavedReport>, Failure> {
    let picker = window
        .dialog()
        .file()
        .set_title(title)
        .set_parent(&window)
        .set_file_name(reports.file_name())
        .add_filter(filter, &["zip"]);
    tauri::async_runtime::spawn_blocking(move || {
        let Some(picked) = picker.blocking_save_file() else {
            return Ok(None);
        };
        let target = picked
            .into_path()
            .map_err(|err| Failure::new("io", err.to_string()))?;
        app.state::<Reports>().save(&target, project).map(Some)
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))?
}

/// Shows the report saved last in the system's file manager.
#[tauri::command]
pub async fn problem_report_show(
    bench: State<'_, Bench>,
    reports: State<'_, Reports>,
) -> Result<(), Failure> {
    let programs = bench.programs.clone();
    let file = reports
        .saved()
        .ok_or_else(|| Failure::new("no_report", "no report was saved in this session"))?;
    tauri::async_runtime::spawn_blocking(move || programs.show_saved(&file))
        .await
        .map_err(|err| Failure::new("io", err.to_string()))?
}

/// Closes the notice on how the last run of the app ended (F-121).
#[tauri::command(rename_all = "snake_case")]
pub async fn problem_dismiss<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
) -> Result<Applied, Failure> {
    in_background(app, bench, |wb, _| {
        wb.last_run_dismiss();
        Ok(())
    })
    .await
}

/// Selects a face, an edge or a part (F-110): `target` names what the
/// window clicked, and the core turns it into named references. With
/// `add`, it joins the selection, or leaves it when it was there.
#[tauri::command(rename_all = "snake_case")]
pub async fn selection_set<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    target: Target,
    add: bool,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.select(&target, add)).await
}

/// Selects nothing.
#[tauri::command]
pub async fn selection_clear<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
) -> Result<Applied, Failure> {
    in_background(app, bench, |wb, _| {
        wb.clear_selection();
        Ok(())
    })
    .await
}

/// Sends the user's message, with the attached images and the selection,
/// to the connected model (F-200). The answer comes once the message is in
/// the conversation; the reply streams as `agent:stream` events and ends
/// in a patch (F-309).
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_send<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    text: String,
) -> Result<Applied, Failure> {
    let start = move |wb: &mut Workbench, at: &str| wb.chat_send(&text, at);
    bench.start_turn(&app, start).await
}

/// Asks the assistant about the failed print the fixes slice is about, in the
/// words `text` (F-907). It gets what the app found; the photo goes along
/// only with `photo`, the user's click on sending it (NF-13).
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_ask_print<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    text: String,
    photo: bool,
) -> Result<Applied, Failure> {
    let start = move |wb: &mut Workbench, at: &str| wb.chat_ask_print(&text, photo, at);
    bench.start_turn(&app, start).await
}

/// Asks the assistant to repair what the last swap of a component left, in the
/// words `text` (F-405). It gets what followed and what no longer fits.
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_ask_swap<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    text: String,
) -> Result<Applied, Failure> {
    let start = move |wb: &mut Workbench, at: &str| wb.chat_ask_swap(&text, at);
    bench.start_turn(&app, start).await
}

/// Answers the model's questions, one answer each in their order; `null`
/// takes the question's default (F-203). The turn plans from them and
/// streams like a message's.
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_answer<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    answers: Vec<Option<String>>,
) -> Result<Applied, Failure> {
    let start = move |wb: &mut Workbench, at: &str| wb.chat_answer(&answers, at);
    bench.start_turn(&app, start).await
}

/// Approves the plan card of the reply `plan` and starts its build, which
/// streams like a message's turn (F-204). `edited` is the user's version
/// of the plan, as `submit_plan` takes it; the core checks it with that
/// tool's rules, or answers `plan_invalid` and starts nothing.
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_approve<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    plan: u64,
    edited: Option<Value>,
) -> Result<Applied, Failure> {
    let start = move |wb: &mut Workbench, at: &str| wb.chat_approve(plan, edited.as_ref(), at);
    bench.start_turn(&app, start).await
}

/// Asks the assistant for the plan of the reply `plan` once more, with
/// stages, since the user wants it built alone (F-215).
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_ask_stages<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    plan: u64,
) -> Result<Applied, Failure> {
    let start = move |wb: &mut Workbench, at: &str| wb.chat_ask_stages(plan, at);
    bench.start_turn(&app, start).await
}

/// Approves the plan card of the reply `plan` as a run (F-215): the assistant
/// builds its stages alone, within `limits`. `edited` is as for
/// [`chat_approve`].
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_run<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    plan: u64,
    edited: Option<Value>,
    limits: RunLimits,
) -> Result<Applied, Failure> {
    let start = move |wb: &mut Workbench, at: &str| wb.chat_run(plan, edited.as_ref(), limits, at);
    bench.start_step(&app, start).await
}

/// Answers what the stage `stage` of the run asked (F-203, F-215), one answer
/// for each question; one left out takes its default.
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_run_answer<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    stage: usize,
    answers: Vec<Option<String>>,
) -> Result<Applied, Failure> {
    let start = move |wb: &mut Workbench, at: &str| wb.chat_run_answer(stage, &answers, at);
    bench.start_step(&app, start).await
}

/// Lets what waits go on: the run (F-215), or the build that stopped before
/// its end (F-209).
#[tauri::command]
pub async fn chat_go_on<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
) -> Result<Applied, Failure> {
    bench.start_step(&app, Workbench::chat_go_on).await
}

/// Accepts the stages `stages` of the run that waits, each as an undo step
/// with its own name, and rejects the others (F-205, F-215).
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_run_accept<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    stages: Vec<Chosen>,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| wb.chat_run_accept(&stages, at)).await
}

/// Says how the assistant builds plans from now on (F-215): in one piece,
/// alone in stages, or by the plan.
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_mode<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    mode: Mode,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.set_mode(mode)).await
}

/// What an edit of a plan card comes to before its approval: which of its
/// components do not go together where the user puts them (F-407). `edited`
/// is the plan as `submit_plan` takes it; one that breaks that tool's rules
/// answers `plan_invalid`.
#[tauri::command(rename_all = "snake_case")]
pub async fn plan_try<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    edited: Value,
) -> Result<acw_tools::layout::Tried, Failure> {
    let bench = bench.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        bench.change_with(&app, |wb, _| wb.plan_try(&edited))
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))?
    .map(|(tried, _)| tried)
}

/// Starts a new conversation; the one before stays in the list (D-11).
/// `drop_unsaved` is the user's word that a conversation whose file cannot
/// be written may be lost.
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_new<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    drop_unsaved: bool,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.chat_new(drop_unsaved)).await
}

/// Shows the conversation `id` of the project's list again, to go on with
/// it (D-11). `drop_unsaved` as for a new one.
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_open<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    id: String,
    drop_unsaved: bool,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| {
        wb.chat_open(&id, drop_unsaved, at)
    })
    .await
}

/// Accepts the change the assistant's build left in the staged workspace:
/// it commits as one undo step named `label`, in the UI's language (F-204,
/// F-205).
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_accept<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    label: String,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| wb.chat_accept(&label, at)).await
}

/// Rejects the change the assistant's build left in the staged workspace:
/// nothing of it is kept (F-204, F-205).
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_reject<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
) -> Result<Applied, Failure> {
    in_background(app, bench, |wb, at| wb.chat_reject(at)).await
}

/// Says yes to the correction the assistant proposed of the check `check`
/// of its plan `plan`, or takes the yes back, while the change waits
/// (F-204, AD-18).
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_correct<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    plan: u64,
    check: String,
    yes: bool,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| {
        wb.chat_correct(plan, &check, yes, at)
    })
    .await
}

/// Accepts the project plan the reply `reply` proposed (F-901): the project
/// has it from then on, as one undo step named `label`. `plan` is the user's
/// version of it, as `set_project_plan` takes it. A plan that cannot be kept
/// answers with its error, and the card still waits.
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_proposal_accept<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    reply: u64,
    plan: Option<Value>,
    label: String,
    based_on: u64,
) -> Result<Edited, Failure> {
    let bench = bench.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        bench.change_with(&app, |wb, at| {
            wb.chat_proposal_accept(reply, plan.as_ref(), &label, based_on, at)
        })
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))?
    .map(|(result, applied)| Edited {
        revision: applied.revision,
        result,
    })
}

/// Declines the project plan the reply `reply` proposed: nothing of it is
/// kept.
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_proposal_decline<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    reply: u64,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| {
        wb.chat_proposal_decline(reply, at)
    })
    .await
}

/// Keeps the decision the assistant offered to remember (F-212): the
/// project has it from then on, as one undo step named `label`. `offer` is
/// its place among the conversation's offers. One that cannot be kept
/// answers with its error, and the card still waits.
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_offer_keep<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    offer: usize,
    label: String,
    based_on: u64,
) -> Result<Edited, Failure> {
    let bench = bench.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        bench.change_with(&app, |wb, at| {
            wb.chat_offer_keep(offer, &label, based_on, at)
        })
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))?
    .map(|(result, applied)| Edited {
        revision: applied.revision,
        result,
    })
}

/// Declines the decision the assistant offered to remember: nothing of it is
/// kept, and this conversation does not offer it again.
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_offer_decline<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    offer: usize,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| wb.chat_offer_decline(offer, at)).await
}

/// The user says that `decision`, which came with the project, is theirs
/// too: the assistant follows it from its next message on (F-212, NF-12).
#[tauri::command(rename_all = "snake_case")]
pub async fn decision_confirm<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    decision: String,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.decision_confirm(&decision)).await
}

/// Looks for the fixes of a part that does not rebuild, such as one that
/// was broken when its project opened; the fixes slice shows them as they
/// are found (F-104, F-214).
#[tauri::command(rename_all = "snake_case")]
pub async fn fix_search<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    part: String,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.fix_search(&part)).await
}

/// Looks for the fixes of what `check` finds at a part; the fixes slice
/// shows them as they are found, the first one as a preview (F-505).
#[tauri::command(rename_all = "snake_case")]
pub async fn fix_finding<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    part: String,
    check: acw_checks::Check,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| wb.fix_finding(&part, check, at)).await
}

/// Looks for the changes of a part that answer its print `record`, which went
/// wrong as the user said; the fixes slice shows them as they are found
/// (F-907).
#[tauri::command(rename_all = "snake_case")]
pub async fn fix_print<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    record: u64,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.fix_print(record)).await
}

/// Shows the fix at `index` of the fixes slice as a preview in the staged
/// workspace, in place of the one shown before (F-214, F-205).
#[tauri::command(rename_all = "snake_case")]
pub async fn fix_preview<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    index: usize,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| wb.fix_preview(index, at)).await
}

/// Drops the previewed fix: the model is in its last good state, and the
/// fixes stay on offer (F-214).
#[tauri::command(rename_all = "snake_case")]
pub async fn fix_back<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
) -> Result<Applied, Failure> {
    in_background(app, bench, |wb, at| wb.fix_back(at)).await
}

/// Accepts the previewed fix: it commits as one undo step named `label`,
/// in the UI's language (F-214, F-205).
#[tauri::command(rename_all = "snake_case")]
pub async fn fix_accept<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    label: String,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| wb.fix_accept(&label, at)).await
}

/// Keeps the last good state: the fixes slice is empty again, and a
/// previewed fix is dropped (F-214).
#[tauri::command(rename_all = "snake_case")]
pub async fn fix_dismiss<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
) -> Result<Applied, Failure> {
    in_background(app, bench, |wb, at| wb.fix_dismiss(at)).await
}

/// Looks for the best way to print a part, with every change it needs; the
/// optimize slice shows how far it is, and then the best way as a preview
/// (F-505, F-506).
#[tauri::command(rename_all = "snake_case")]
pub async fn optimize_start<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    part: String,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| wb.optimize_start(&part, at)).await
}

/// Previews the way to lie at `index` of the optimize slice in place of the
/// one shown before.
#[tauri::command(rename_all = "snake_case")]
pub async fn optimize_way<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    index: usize,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| wb.optimize_way(index, at)).await
}

/// Takes the change at `index` of the way shown into the preview, with the
/// changes it needs, or leaves it out with those that need it.
#[tauri::command(rename_all = "snake_case")]
pub async fn optimize_change<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    index: usize,
    keep: bool,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| {
        wb.optimize_change(index, keep, at)
    })
    .await
}

/// Accepts what the optimization previews: it commits as one undo step named
/// `label`, in the UI's language.
#[tauri::command(rename_all = "snake_case")]
pub async fn optimize_accept<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    label: String,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| wb.optimize_accept(&label, at)).await
}

/// Ends the optimization: its preview goes, and the model stays as it is.
#[tauri::command(rename_all = "snake_case")]
pub async fn optimize_dismiss<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
) -> Result<Applied, Failure> {
    in_background(app, bench, |wb, at| wb.optimize_dismiss(at)).await
}

/// Keeps the project's design as a version called `name` (F-114).
#[tauri::command(rename_all = "snake_case")]
pub async fn version_keep<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    name: String,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| wb.version_keep(&name, at)).await
}

/// Gives a kept version another name (F-114).
#[tauri::command(rename_all = "snake_case")]
pub async fn version_rename<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    id: String,
    name: String,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.version_rename(&id, &name)).await
}

/// Deletes a kept version, which no undo brings back: the window asked the
/// user first (F-114, F-209).
#[tauri::command(rename_all = "snake_case")]
pub async fn version_delete<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    id: String,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| wb.version_delete(&id, at)).await
}

/// Holds a kept version against the project as a preview, in place of the
/// one before (F-114, F-205).
#[tauri::command(rename_all = "snake_case")]
pub async fn version_compare<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    id: String,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| wb.version_compare(&id, at)).await
}

/// Closes the comparison: the project is as it was (F-114).
#[tauri::command(rename_all = "snake_case")]
pub async fn version_back<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
) -> Result<Applied, Failure> {
    in_background(app, bench, |wb, at| wb.version_back(at)).await
}

/// Goes back to the version of the comparison, as one undo step named
/// `label`, in the UI's language (F-114).
#[tauri::command(rename_all = "snake_case")]
pub async fn version_accept<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    label: String,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| wb.version_accept(&label, at)).await
}

/// Closes the list of what the last change of target did (F-805).
#[tauri::command(rename_all = "snake_case")]
pub async fn target_change_dismiss<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
) -> Result<Applied, Failure> {
    in_background(app, bench, |wb, _| {
        wb.target_change_dismiss();
        Ok(())
    })
    .await
}

/// Stops the AI turn under way: its reply, what it said so far staying,
/// and its tool call in the worker (F-209, F-309).
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_stop<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
) -> Result<Applied, Failure> {
    bench.inner().clone().stop_turn(&app).await
}

/// The user allows or declines the assistant's tool call that waits for
/// their click (F-209, NF-12). The turn goes on, and its next reply
/// streams like any other.
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_confirm<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    allow: bool,
) -> Result<Applied, Failure> {
    let bench = bench.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (streamer, window) = (bench.clone(), app.clone());
        bench.change(&app, move |wb, at| {
            // The turn's clock runs again while its calls run.
            if let Some(control) = wb.turn_control() {
                streamer.run_clock(&window, wb, &control, Instant::now());
            }
            if let Some(turn) = wb.chat_confirm(allow, at)? {
                streamer.stream(&window, turn);
            }
            Ok(())
        })
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))?
}

/// What [`test_piece`] answers: the view revision the choice reached, as
/// [`Applied`], and the test piece.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Tried {
    pub revision: u64,
    pub piece: Option<TestPieceView>,
}

/// Cuts the test piece round the hole, seat or joint of `choice` and shows
/// it (F-513). The slicer works its print time out from then on, until
/// `choice` is `None`: the user closed the form.
#[tauri::command(rename_all = "snake_case")]
pub async fn test_piece<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    choice: Option<crate::test_piece::Choice>,
) -> Result<Tried, Failure> {
    let bench = bench.inner().clone();
    blocking(move || {
        let (tried, applied) = bench.change_with(&app, |wb, _| wb.try_first(choice))?;
        // Drawing takes a moment, and needs the files alone.
        let piece = tried.map(|tried| match tried {
            Ok((project, piece)) => crate::test_piece::view(&project, &piece),
            Err(err) => crate::test_piece::refused(err),
        });
        Ok(Tried {
            revision: applied.revision,
            piece,
        })
    })
    .await?
}

/// Opens the print dialog for a part or a build plate, which is sliced for
/// it from then on, or closes it when `of` is `None` (F-807). It looks for
/// the slicers and Bambu Connect again first: one may have come since.
#[tauri::command(rename_all = "snake_case")]
pub async fn print_dialog<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    of: Option<PrintOf>,
) -> Result<Applied, Failure> {
    let bench = bench.inner().clone();
    blocking(move || {
        if of.is_some() {
            bench.look_for_slicers(&app)?;
        }
        Ok(bench.change_with(&app, |wb, _| wb.print(of))?.1)
    })
    .await?
}

/// The picture of the plate as the job `job` of the print dialog prints it,
/// a PNG in base64. `None` when it cannot be drawn, or when the dialog shows
/// another job by now.
#[tauri::command(rename_all = "snake_case")]
pub fn print_picture(bench: State<'_, Bench>, job: String) -> Option<String> {
    let png = bench.read(|wb| wb.print_picture(&job))?;
    Some(BASE64.encode(png))
}

/// Opens Bambu Lab's page of Bambu Connect in the user's browser, where they
/// can get it (F-807).
#[tauri::command]
pub async fn connect_page(bench: State<'_, Bench>) -> Result<(), Failure> {
    let bench = bench.inner().clone();
    blocking(move || bench.read(Workbench::programs).show_connect_page()).await?
}

/// The pictures of the build that waits for the user's Accept or Reject, as
/// the assistant gets them to look at (F-205, F-206).
#[tauri::command(rename_all = "snake_case")]
pub async fn build_pictures(bench: State<'_, Bench>) -> Result<LookView, Failure> {
    let bench = bench.inner().clone();
    blocking(move || {
        // Drawing takes a moment, and needs the files alone.
        let (project, meshes) = bench.read(Workbench::build_meshes)?;
        Ok(crate::pictures::of_build(&project, &meshes).into())
    })
    .await?
}

/// Says whether the assistant looks at pictures of what it built before it
/// says done, from the next turn on (F-206).
#[tauri::command(rename_all = "snake_case")]
pub async fn looks_set<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    on: bool,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.set_looks(on)).await
}

/// Says what the app does when a part is too big for its printer (F-804).
#[tauri::command(rename_all = "snake_case")]
pub async fn split_mode_set<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    mode: SplitMode,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.set_split_mode(mode)).await
}

/// Leaves the part the app would split as it is (F-804).
#[tauri::command(rename_all = "snake_case")]
pub async fn split_offer_dismiss<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| {
        wb.split_offer_dismiss();
        Ok(())
    })
    .await
}

/// Says whether the app has the slicer work out what each part takes to
/// print, in the background (F-510).
#[tauri::command(rename_all = "snake_case")]
pub async fn slicing_set<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    on: bool,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.set_slicing(on)).await
}

/// Has the slicer work out every part again (F-510), for a user who changed
/// something in the slicer. It looks for the slicers again first.
#[tauri::command]
pub async fn slicing_again<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
) -> Result<Applied, Failure> {
    let bench = bench.inner().clone();
    blocking(move || {
        bench.read(Workbench::programs).look();
        bench.change(&app, |wb, _| {
            wb.slice_again();
            Ok(())
        })
    })
    .await?
}

/// Keeps what a kilogram of the material `material` costs, or that nobody
/// says, and the currency of every price (F-510).
#[tauri::command(rename_all = "snake_case")]
pub async fn filament_price_set<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    material: String,
    per_kg: Option<f64>,
    currency: String,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| {
        wb.set_filament_price(&material, per_kg, currency)
    })
    .await
}

/// Keeps which sections of the project panel are folded away, and the size
/// of each panel the user resized.
#[tauri::command(rename_all = "snake_case")]
pub async fn panel_set<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    closed: BTreeSet<Section>,
    sizes: BTreeMap<Panel, u32>,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| {
        wb.set_panel(PanelSettings { closed, sizes });
        Ok(())
    })
    .await
}

/// Sets the limits of the AI turns from the next one on (F-209); the core
/// keeps them in the app's settings.
#[tauri::command(rename_all = "snake_case")]
pub async fn limits_set<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    limits: LimitSettings,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.set_limits(limits)).await
}

/// Sets what a million tokens of `provider`'s model `model` cost, in US
/// dollars, or goes back to the built-in price without `price` (F-305).
#[tauri::command(rename_all = "snake_case")]
pub async fn price_set<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    provider: String,
    model: String,
    price: Option<PriceSettings>,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| {
        wb.set_model_price(&provider, &model, price)
    })
    .await
}

/// Sets what `provider`'s replies may cost in a month, in US dollars, or no
/// budget without `usd` (F-305).
#[tauri::command(rename_all = "snake_case")]
pub async fn budget_set<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    provider: String,
    usd: Option<f64>,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.set_budget(&provider, usd)).await
}

/// Starts a test of `provider`'s model `model` with the tasks of `set`
/// (F-312). `about_usd` and `stop_at_usd` are the costs the window named on
/// the button: the core starts nothing that costs more.
#[tauri::command(rename_all = "snake_case")]
pub async fn benchmark_start<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    provider: String,
    model: String,
    set: crate::benchmark::TaskSet,
    about_usd: f64,
    stop_at_usd: Option<f64>,
) -> Result<Applied, Failure> {
    let asked = crate::benchmark::Asked {
        provider,
        model,
        set,
        about_usd,
        stop_at_usd,
    };
    let bench = bench.inner().clone();
    blocking(move || bench.benchmark(&app, &asked)).await?
}

/// Stops the test of a model: it keeps the tasks that ended (F-312).
#[tauri::command]
pub async fn benchmark_stop<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
) -> Result<Applied, Failure> {
    in_background(app, bench, |wb, _| {
        wb.benchmark_stop();
        Ok(())
    })
    .await
}

/// Removes what the test `id` of a model gave (F-312).
#[tauri::command]
pub async fn benchmark_remove<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    id: i64,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.benchmark_remove(id)).await
}

/// The system's file picker for an image, over the window. The core reads
/// the file itself, so the window never names a file for the model to
/// get (F-810). `title` and `images`, the picker's title and the name of
/// its file filter, come from the UI in its language (NF-19). Nothing
/// changes when the user cancels.
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_attach_image<R: Runtime>(
    window: WebviewWindow<R>,
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    title: String,
    images: String,
) -> Result<Applied, Failure> {
    // F-302: a model that reads no images takes none, so the picker does
    // not open for it.
    let asking = bench.inner().clone();
    let reads =
        tauri::async_runtime::spawn_blocking(move || asking.read(|wb| wb.abilities().images))
            .await
            .map_err(|err| Failure::new("io", err.to_string()))?;
    if !reads {
        let refused = acw_agent::AgentError::NoImageInput;
        return Err(Failure::new(refused.code(), refused.to_string()));
    }
    let picker = window
        .dialog()
        .file()
        .set_title(title)
        .add_filter(images, &["png", "jpg", "jpeg", "gif", "webp"])
        .set_parent(&window);
    let attached = tauri::async_runtime::spawn_blocking(move || {
        let Some(picked) = picker.blocking_pick_file() else {
            return Ok(None);
        };
        let path = picked
            .into_path()
            .map_err(|err| Failure::new("io", err.to_string()))?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        read_image(&path).map(|bytes| Some((name, bytes)))
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))?;
    let attached = attached?;
    in_background(app, bench, move |wb, _| match attached {
        Some((name, bytes)) => wb.chat_attach(&name, bytes),
        None => Ok(()),
    })
    .await
}

/// The file's bytes, or `image_too_large` without reading a file larger
/// than an image may be.
fn read_image(path: &std::path::Path) -> Result<Vec<u8>, Failure> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|err| Failure::new("io", err.to_string()))?;
    let mut bytes = Vec::new();
    file.take(MAX_IMAGE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| Failure::new("io", err.to_string()))?;
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(Failure::new(
            "image_too_large",
            format!("an image may have {MAX_IMAGE_BYTES} bytes at most"),
        ));
    }
    Ok(bytes)
}

/// Takes an image off the next message.
#[tauri::command(rename_all = "snake_case")]
pub async fn chat_detach_image<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    id: u64,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.chat_detach(id)).await
}

/// Turns local-only mode on or off, and keeps the choice in the app's
/// settings file (F-304).
#[tauri::command(rename_all = "snake_case")]
pub async fn privacy_set_local_only<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    on: bool,
) -> Result<Applied, Failure> {
    // F-310: a program from outside sends what it reads to its own model.
    let (follows, handle) = (bench.inner().clone(), app.clone());
    let set = in_background(app, bench, move |wb, _| wb.set_local_only(on)).await;
    follows.follow_clients(&handle).await?;
    set
}

/// Turns the switch for programs from outside on or off, and keeps it in the
/// app's settings file (F-310, NF-15). Off cuts off every program that is
/// connected, before this answers.
#[tauri::command(rename_all = "snake_case")]
pub async fn clients_set_on<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    on: bool,
) -> Result<Applied, Failure> {
    let (follows, handle) = (bench.inner().clone(), app.clone());
    let set = in_background(app, bench, move |wb, _| wb.set_outside_programs(on)).await;
    follows.follow_clients(&handle).await?;
    set
}

/// What the user copies to connect Claude Code or Claude Desktop.
#[tauri::command]
pub fn clients_lines() -> Result<crate::clients::Lines, Failure> {
    crate::clients::own_program().map(|program| crate::clients::lines(&program))
}

/// The server's address and its token, for a program that connects over
/// HTTP. Only the user's click asks for it: the state never holds the token
/// (NF-13).
#[tauri::command]
pub fn clients_way(bench: State<'_, Bench>) -> Result<crate::clients::Way, Failure> {
    bench
        .clients()
        .way()
        .ok_or_else(crate::clients::clients_off)
}

/// Picks the model the assistant talks to: `provider`'s adapter with
/// `model`, and `base_url` for the OpenAI-compatible one (F-300, UC-08).
/// The core keeps the choice in the app's settings file. The conversation
/// stays, so it goes on with the new model.
#[tauri::command(rename_all = "snake_case")]
pub async fn model_set<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    provider: String,
    model: String,
    base_url: Option<String>,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| {
        wb.set_model(&provider, &model, base_url.as_deref())
    })
    .await
}

/// Detects what `provider`'s model can do, or the model in use's without
/// one, and sends the window what it found (F-302). With `again`, a model
/// detection answered for this session is asked again.
#[tauri::command(rename_all = "snake_case")]
pub async fn models_detect<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    provider: Option<String>,
    again: bool,
) -> Result<Applied, Failure> {
    let bench = bench.inner().clone();
    bench.detect_capabilities(&app, provider, again).await?;
    tauri::async_runtime::spawn_blocking(move || bench.change(&app, |_, _| Ok(())))
        .await
        .map_err(|err| Failure::new("io", err.to_string()))?
}

/// Sets the capability `name` of `provider`'s model by hand, or back to
/// detection with no `value`, and keeps it in the settings (F-302).
#[tauri::command(rename_all = "snake_case")]
pub async fn model_set_capability<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    provider: String,
    name: String,
    value: Option<crate::models::CapabilityInput>,
) -> Result<Applied, Failure> {
    let value = value.map(crate::models::CapabilityInput::value);
    in_background(app, bench, move |wb, _| {
        wb.set_capability(&provider, &name, value)
    })
    .await
}

/// Looks for the user's Claude Code and asks it whether it is signed in
/// (F-313). Neither question goes online; local-only mode leaves both
/// unasked (F-304).
#[tauri::command(rename_all = "snake_case")]
pub async fn claude_code_check<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
) -> Result<Applied, Failure> {
    bench.inner().clone().look_for_claude_code(&app, true).await
}

/// Asks the OpenAI-compatible server at `base_url` which models it offers,
/// for the model menu (F-300). The answer, or why there was none, goes to
/// the window; the settings do not change.
#[tauri::command(rename_all = "snake_case")]
pub async fn models_discover<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    base_url: String,
) -> Result<Applied, Failure> {
    let bench = bench.inner().clone();
    let asking = bench.clone();
    let (net, keychain, saved) = tauri::async_runtime::spawn_blocking(move || {
        asking.read(|wb| (wb.net(), wb.model_keychain(), wb.saved_base_url()))
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))?;
    let models = crate::models::discover(&base_url, &saved, net, keychain).await;
    let base_url = crate::models::checked_base_url(&base_url).unwrap_or(base_url);
    tauri::async_runtime::spawn_blocking(move || {
        bench.change(&app, move |wb, _| {
            wb.models_found(base_url, models);
            Ok(())
        })
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))?
}

/// Saves `key` as `provider`'s API key in the OS keychain, in place of any
/// it had (F-306). The key goes to the keychain and nowhere else: the
/// window learns only that one is saved. The keychain may wait on the
/// user, so it is asked outside the command queue.
#[tauri::command(rename_all = "snake_case")]
pub async fn keys_save<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    provider: String,
    key: String,
) -> Result<Applied, Failure> {
    let secret = acw_net::Secret::take(key).map_err(|err| crate::keys::failure(&err))?;
    keys_change(app, bench, provider, move |keychain, provider| {
        keychain.save(provider, &secret).map(|()| true)
    })
    .await
}

/// Removes `provider`'s API key from the OS keychain, if it has one
/// (F-306).
#[tauri::command(rename_all = "snake_case")]
pub async fn keys_remove<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    provider: String,
) -> Result<Applied, Failure> {
    keys_change(app, bench, provider, |keychain, provider| {
        keychain.remove(provider).map(|()| false)
    })
    .await
}

/// What [`materials_add`] answers: the new material's id, and the view
/// revision that shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MaterialAdded {
    pub id: String,
    pub revision: u64,
}

/// Saves the user's values for the material `id` in the library database
/// (F-502). The core decides which values still cite a source.
#[tauri::command(rename_all = "snake_case")]
pub async fn materials_save<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    id: String,
    values: acw_rules::Values,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.material_save(&id, values)).await
}

/// Adds a copy of the material `from` under `name` (F-502).
#[tauri::command(rename_all = "snake_case")]
pub async fn materials_add<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    from: String,
    name: String,
) -> Result<MaterialAdded, Failure> {
    let bench = bench.inner().clone();
    let (id, applied) = tauri::async_runtime::spawn_blocking(move || {
        bench.change_with(&app, |wb, _| wb.material_add(&from, &name))
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))??;
    Ok(MaterialAdded {
        id,
        revision: applied.revision,
    })
}

/// Removes the user's edit of a built-in material, or a material the user
/// added (F-502). The window asks the user first.
#[tauri::command(rename_all = "snake_case")]
pub async fn materials_remove<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    id: String,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.material_remove(&id)).await
}

/// What [`components_save`] answers: the component's id, and the view
/// revision that shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ComponentSaved {
    pub id: String,
    pub revision: u64,
}

/// Saves the user's spec of the component `id` in the library database, or
/// adds a component without an id (F-402). The core decides which values
/// still cite a source. `files_url` is where the files of a new component can
/// be had, when the user filled it in from files (F-403).
#[tauri::command(rename_all = "snake_case")]
pub async fn components_save<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    id: Option<String>,
    draft: acw_rules::component::edit::Draft,
    files_url: Option<String>,
) -> Result<ComponentSaved, Failure> {
    let bench = bench.inner().clone();
    let (id, applied) = tauri::async_runtime::spawn_blocking(move || {
        bench.change_with(&app, |wb, at| {
            wb.component_save(id.as_deref(), draft, files_url.as_deref(), at)
        })
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))??;
    Ok(ComponentSaved {
        id,
        revision: applied.revision,
    })
}

/// What the component that the feature `id` of `part` places can be swapped
/// for, with the differences (F-405). It waits for the workbench, so it runs
/// on a blocking thread (NF-05).
#[tauri::command(rename_all = "snake_case")]
pub async fn component_swaps(
    bench: State<'_, Bench>,
    part: String,
    id: String,
) -> Result<Others, Failure> {
    let bench = bench.inner().clone();
    tauri::async_runtime::spawn_blocking(move || bench.read(|wb| wb.component_swaps(&part, &id)))
        .await
        .map_err(|err| Failure::new("io", err.to_string()))?
}

/// Removes the user's edit of a built-in component, or a component the user
/// added (F-402). The window asks the user first.
#[tauri::command(rename_all = "snake_case")]
pub async fn components_remove<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    id: String,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.component_remove(&id)).await
}

/// The form of a new component opened, or closed with `false`: while it is
/// open, it takes the maker's files (F-403). The files of the form before are
/// forgotten.
#[tauri::command(rename_all = "snake_case")]
pub async fn component_files_open<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    open: bool,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| {
        wb.component_files().open(open);
        Ok(())
    })
    .await
}

/// The system's file picker for a component's STEP file, its datasheet or
/// both, over the window (F-403). The core reads them, and the slice says
/// what they hold; the window never names a path (F-810). `title` and
/// `filter` come from the UI, in its language (NF-19).
#[tauri::command(rename_all = "snake_case")]
pub async fn component_files_pick<R: Runtime>(
    window: WebviewWindow<R>,
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    looker: State<'_, crate::imports::Looker>,
    title: String,
    filter: String,
) -> Result<(), Failure> {
    use crate::component_files;
    let picker = window
        .dialog()
        .file()
        .set_title(title)
        .add_filter(filter, &component_files::EXTENSIONS)
        .set_parent(&window);
    let picked = blocking(move || {
        let picked = picker.blocking_pick_files().unwrap_or_default();
        let paths = picked.into_iter().map(|path| path.into_path());
        paths
            .collect::<Result<Vec<_>, _>>()
            .map_err(|err| Failure::new("io", err.to_string()))
    })
    .await??;
    if picked.is_empty() {
        return Ok(());
    }
    component_files::take(&app, &bench, &looker, picked).await
}

/// Takes one of the files out of the form of a new component (F-403).
#[tauri::command(rename_all = "snake_case")]
pub async fn component_files_remove<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    which: crate::component_files::Which,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| {
        wb.component_files().remove(which);
        Ok(())
    })
    .await
}

/// The user says which side of the STEP file's component is mounted (F-403).
#[tauri::command(rename_all = "snake_case")]
pub async fn component_files_side<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    side: usize,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| {
        wb.component_files().choose_side(side);
        Ok(())
    })
    .await
}

/// Has the assistant read the datasheet that waits: its pages go to the
/// model's provider (F-403). The values come with the slice.
#[tauri::command]
pub async fn component_datasheet_read<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
) -> Result<Applied, Failure> {
    let revision = crate::component_files::read(&app, &bench).await?;
    Ok(Applied { revision })
}

/// Stops the assistant at the datasheet. What it found so far stays (F-309).
#[tauri::command]
pub async fn component_datasheet_stop<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| {
        wb.component_files().stop();
        Ok(())
    })
    .await
}

/// Looks again for the slicers on this computer (F-509). The slicer slice
/// shows what it found.
#[tauri::command]
pub async fn slicer_look<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
) -> Result<Applied, Failure> {
    let bench = bench.inner().clone();
    tauri::async_runtime::spawn_blocking(move || bench.look_for_slicers(&app))
        .await
        .map_err(|err| Failure::new("io", err.to_string()))?
}

/// Opens the user's parts in `slicer` from now on, one the last look found
/// (F-509). The choice is kept in the app's settings.
#[tauri::command(rename_all = "snake_case")]
pub async fn slicer_use<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    slicer: acw_print::open::SlicerApp,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| {
        wb.choose_slicer(crate::outside::SlicerChoice::App(slicer))
    })
    .await
}

/// Lets the user point at a slicer's program in the system's file picker,
/// and opens their parts in it from now on (F-509). The path never comes
/// from the window: a script there could else have the app start any
/// program. `title` and `filter` come from the UI, in its language
/// (NF-19). `None` when the user cancels.
#[tauri::command(rename_all = "snake_case")]
pub async fn slicer_pick<R: Runtime>(
    window: WebviewWindow<R>,
    bench: State<'_, Bench>,
    title: String,
    filter: String,
) -> Result<Option<Applied>, Failure> {
    let mut picker = window.dialog().file().set_title(title).set_parent(&window);
    // On Linux a program has no extension of its own.
    if cfg!(windows) {
        picker = picker.add_filter(filter, &["exe"]);
    }
    let picked = tauri::async_runtime::spawn_blocking(move || picker.blocking_pick_file())
        .await
        .map_err(|err| Failure::new("io", err.to_string()))?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let program = picked
        .into_path()
        .map_err(|err| Failure::new("io", err.to_string()))?;
    in_background(window.app_handle().clone(), bench, move |wb, _| {
        wb.choose_slicer(crate::outside::picked(&program)?)
    })
    .await
    .map(Some)
}

/// The system's file picker for a file to bring into the open project, over
/// the window: a model, a drawing with outlines for a sketch, or an image for
/// a blueprint (F-700, F-701, F-704). The core reads the file and looks at it, and the window gets
/// what the form shows; it never names a path (F-810). `title` and `filter`
/// come from the UI, in its language (NF-19). `None` when the user cancels.
///
/// The project does not change, except when the file is one it lists and
/// lacks: that one goes back to its place.
#[tauri::command(rename_all = "snake_case")]
pub async fn import_pick<R: Runtime>(
    window: WebviewWindow<R>,
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    looker: State<'_, crate::imports::Looker>,
    title: String,
    filter: String,
) -> Result<Option<crate::imports::Picked>, Failure> {
    use crate::imports;
    let root = bench
        .project_folder()
        .ok_or_else(|| Failure::new("no_project", "no project is open"))?;
    let picker = window
        .dialog()
        .file()
        .set_title(title)
        .add_filter(filter, &imports::EXTENSIONS)
        .set_parent(&window);
    let picked = blocking(move || {
        let Some(picked) = picker.blocking_pick_file() else {
            return Ok(None);
        };
        let path = picked
            .into_path()
            .map_err(|err| Failure::new("io", err.to_string()))?;
        imports::read(&path).map(Some)
    })
    .await??;
    let Some((name, bytes)) = picked else {
        return Ok(None);
    };
    let mut found = imports::take(&looker, root, name, bytes).await?;
    let (bench, file) = (bench.inner().clone(), found.file.clone());
    found.restored = blocking(move || bench.change_with(&app, |wb, _| wb.import_back(&file)))
        .await??
        .0;
    Ok(Some(found))
}

/// The system's file picker for the photo of a failed print, over the window
/// (F-907). The core turns the photo upright, makes it smaller and writes it
/// without where and when it was taken; the window gets its name in the
/// project and never a path (F-810). It waits in the project's cache until a
/// record names it. `title` and `filter` come from the UI, in its language
/// (NF-19). `None` when the user cancels.
#[tauri::command(rename_all = "snake_case")]
pub async fn print_photo<R: Runtime>(
    window: WebviewWindow<R>,
    bench: State<'_, Bench>,
    title: String,
    filter: String,
) -> Result<Option<crate::photo::Taken>, Failure> {
    let root = bench
        .project_folder()
        .ok_or_else(|| Failure::new("no_project", "no project is open"))?;
    let picker = window
        .dialog()
        .file()
        .set_title(title)
        .add_filter(filter, &crate::photo::EXTENSIONS)
        .set_parent(&window);
    blocking(move || {
        let Some(picked) = picker.blocking_pick_file() else {
            return Ok(None);
        };
        let path = picked
            .into_path()
            .map_err(|err| Failure::new("io", err.to_string()))?;
        crate::photo::take(&root, &path).map(Some)
    })
    .await?
}

/// The installed slicers and their printer presets, each with the profile
/// an import would keep, or why it cannot be imported (F-500). It changes
/// nothing. A slicer that is not installed is not in the list.
#[tauri::command(rename_all = "snake_case")]
pub async fn printers_scan<R: Runtime>(
    app: AppHandle<R>,
    slicers: State<'_, crate::printers::Slicers>,
) -> Result<Vec<crate::printers::SlicerView>, Failure> {
    let places = slicers.places(|| slicer_places(&app));
    tauri::async_runtime::spawn_blocking(move || crate::printers::scan(&places))
        .await
        .map_err(|err| Failure::new("io", err.to_string()))
}

/// The folders of the user's account the slicers keep their settings under.
fn slicer_places<R: Runtime>(app: &AppHandle<R>) -> acw_print::slicer::Places {
    acw_print::slicer::Places {
        config: app.path().config_dir().ok(),
        home: app.path().home_dir().ok(),
    }
}

/// What [`printers_import`] answers: the printer's id, and the view
/// revision that shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PrinterImported {
    pub id: String,
    pub revision: u64,
}

/// Imports the printer preset `preset` of `slicer` into the library
/// database (F-500). The core reads the preset from the slicer's files
/// again, so the window never sends a profile. A preset imported before is
/// brought up to date.
#[tauri::command(rename_all = "snake_case")]
pub async fn printers_import<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    slicers: State<'_, crate::printers::Slicers>,
    slicer: acw_print::Slicer,
    preset: String,
) -> Result<PrinterImported, Failure> {
    let bench = bench.inner().clone();
    let places = slicers.places(|| slicer_places(&app));
    let (id, applied) = tauri::async_runtime::spawn_blocking(move || {
        // The files are read before the workbench is taken, so no other
        // command waits for them (NF-05).
        let profile = crate::printers::read(&places, slicer, &preset)?;
        bench.change_with(&app, |wb, _| wb.printer_import(profile))
    })
    .await
    .map_err(|err| Failure::new("io", err.to_string()))??;
    Ok(PrinterImported {
        id,
        revision: applied.revision,
    })
}

/// Removes an imported printer and its calibrated fit tables (F-500). The
/// window asks the user first.
#[tauri::command(rename_all = "snake_case")]
pub async fn printers_remove<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    id: String,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.printer_remove(&id)).await
}

/// Makes the printer `id` the one new projects start with (F-500).
#[tauri::command(rename_all = "snake_case")]
pub async fn printers_set_default<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    id: String,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.set_default_printer(&id)).await
}

/// Opens or closes the first-run guide (spec section 7, "First run").
#[tauri::command(rename_all = "snake_case")]
pub async fn first_run_set<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    open: bool,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, _| wb.show_first_run(open)).await
}

/// Runs `op` on the keychain for `provider` on a blocking thread, then
/// sends the window what changed. `op` answers whether a key is saved.
async fn keys_change<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    provider: String,
    op: impl FnOnce(&acw_net::Keychain, &str) -> Result<bool, acw_net::NetError> + Send + 'static,
) -> Result<Applied, Failure> {
    crate::keys::known(&provider)?;
    let bench = bench.inner().clone();
    tauri::async_runtime::spawn_blocking(move || bench.keys_change(&app, &provider, op))
        .await
        .map_err(|err| Failure::new("io", err.to_string()))?
}

/// Prints one JSON line. A Windows GUI build may have no standard output;
/// the exit code still carries the result, so a failed write is ignored.
pub(crate) fn print_report(report: &SmokeReport) {
    if let Ok(line) = serde_json::to_string(report) {
        crate::report::say(&line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::atomic::AtomicU32;
    use std::time::Instant;

    use acw_tools::geometry::{Aside, Method, Question};
    use acw_tools::{ErrorCode, Geometry, ToolError};

    use crate::checks::ChecksState;
    use crate::slicing::Ended;

    /// A worker that takes `REBUILD` for each part and writes its mesh. It
    /// counts the rebuilds it finished, and panics on the first if asked.
    #[derive(Clone, Default)]
    struct Slow {
        root: PathBuf,
        /// The rebuilds it started.
        begun: Arc<AtomicU32>,
        built: Arc<AtomicU32>,
        /// How many rebuilds the test lets it finish so far, in place of
        /// `REBUILD`: what waits for the next one then waits for good.
        may_finish: Option<Arc<AtomicU32>>,
        panic_once: Arc<AtomicBool>,
        /// The second worker, if there is one.
        checks: Option<Arc<HeldChecks>>,
    }

    /// A second worker whose print checks take until `go`. It notes the part
    /// and the thickness of each it is asked for, and the ones stopped.
    #[derive(Default)]
    struct HeldChecks {
        /// The project it writes a part's file for a slicer to.
        root: Mutex<PathBuf>,
        go: AtomicBool,
        asked: Mutex<Vec<(Method, String, f64)>>,
        stopped: AtomicU32,
    }

    impl HeldChecks {
        /// The parts it was asked to check so far, each with its thickness.
        fn checked(&self) -> Vec<(String, f64)> {
            let asked = self.asked.lock().unwrap();
            let checks = asked.iter().filter(|(m, ..)| *m == Method::Check);
            checks.map(|(_, part, t)| (part.clone(), *t)).collect()
        }
    }

    impl Aside for HeldChecks {
        fn ask(
            &self,
            question: &Question,
            needed: &dyn Fn() -> bool,
        ) -> Option<Result<Value, ToolError>> {
            let thick = question.call()["features"][1]["distance_mm"].as_f64();
            self.asked.lock().unwrap().push((
                question.method(),
                question.part().to_string(),
                thick.unwrap(),
            ));
            while !self.go.load(Ordering::SeqCst) {
                if !needed() {
                    self.stopped.fetch_add(1, Ordering::SeqCst);
                    return None;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            if question.method() == Method::Query {
                return Some(Err(ToolError::new(ErrorCode::KernelFailed, "no ways")));
            }
            if question.method() == Method::Export {
                let folder = acw_store::layout::export_cache_dir(&self.root.lock().unwrap());
                std::fs::create_dir_all(&folder).unwrap();
                let name = format!("{}-{}.3mf", question.part(), thick.unwrap());
                std::fs::write(folder.join(&name), &name).unwrap();
                return Some(Ok(serde_json::json!({ "file": name })));
            }
            let none = |key: &str| serde_json::json!({ key: null, "faces": [], "unnamed": 0 });
            let count = serde_json::json!({ "count": 0, "faces": [], "unnamed": 0 });
            // Its thinnest wall is the plate's own thickness.
            let walls = serde_json::json!({ "thinnest_mm": thick, "faces": [], "unnamed": 0 });
            Some(Ok(serde_json::json!({
                "part": question.part(),
                "overhang": { "angle_deg": 0.0, "faces": [], "unnamed": 0 },
                "horizontal_hole": none("widest_mm"), "bridge": none("longest_mm"),
                "island": count, "trapped_volume": count,
                "min_wall": walls, "smallest_feature": walls,
            })))
        }
    }

    const REBUILD: Duration = Duration::from_millis(100);

    impl Geometry for Slow {
        fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
            assert!(
                !self.panic_once.swap(false, Ordering::SeqCst),
                "the geometry broke"
            );
            self.begun.fetch_add(1, Ordering::SeqCst);
            match &self.may_finish {
                Some(count) => until("the test lets no rebuild finish", || {
                    self.built.load(Ordering::SeqCst) < count.load(Ordering::SeqCst)
                }),
                None => std::thread::sleep(REBUILD),
            }
            let part = request["part"].as_str().unwrap_or_default();
            let hex: String = part.bytes().map(|b| format!("{b:02x}")).collect();
            let handle = format!("{hex:0>64}");
            std::fs::create_dir_all(acw_store::layout::mesh_dir(&self.root)).unwrap();
            std::fs::write(crate::mesh::file(&self.root, &handle), b"ACWM").unwrap();
            self.built.fetch_add(1, Ordering::SeqCst);
            let t = &request["features"][1]["distance_mm"];
            Ok(serde_json::json!({ "part": part, "bodies": { "main": {
                "volume_mm3": 300.0,
                "bbox_mm": { "min": [-10, -10, 0], "max": [10, 10, t], "size": [20, 20, t] },
                "mesh": { "handle": handle, "triangles": 12, "faces": [] } } } }))
        }

        fn aside(&self) -> Option<Arc<dyn Aside>> {
            let checks = self.checks.clone()?;
            checks.root.lock().unwrap().clone_from(&self.root);
            Some(checks)
        }
    }

    /// A project of `parts` plates, opened on `bench` with `geometry`,
    /// which starts the view's builder.
    fn opened(
        bench: &Bench,
        app: &AppHandle<tauri::test::MockRuntime>,
        dir: &Path,
        parts: &[&str],
        geometry: &Slow,
    ) {
        let folder = dir.join("plates");
        bench
            .change(app, |wb, at| {
                wb.create(&folder, at)?;
                wb.close()
            })
            .unwrap();
        for part in parts {
            let graph = serde_json::json!({
                "schema_version": 1, "part": part, "bodies": ["main"], "aliases": {},
                "features": [
                    { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
                      "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "20 mm" } }] },
                    { "type": "extrude", "id": "body", "intent": "i-1", "profile": "outline",
                      "distance": "4 mm", "operation": "new" }
                ]
            });
            std::fs::write(
                folder.join(format!("parts/{part}.feat.json")),
                graph.to_string(),
            )
            .unwrap();
        }
        // Every feature keeps the record of why it exists (F-207).
        std::fs::write(
            folder.join("intent.jsonl"),
            r#"{"schema_version":1,"id":"i-1","text":"A plate to test with","author":"user","at":"2026-12-19T00:00:00Z"}
"#,
        )
        .unwrap();
        let geometry = geometry.clone();
        bench.set_geometry(Arc::new(move |root: &Path| {
            Box::new(Slow {
                root: root.to_path_buf(),
                ..geometry.clone()
            })
        }));
        bench.change(app, |wb, at| wb.open(&folder, at)).unwrap();
    }

    /// Waits until `done`, or fails with `what` after a while.
    fn until(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(10), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits until no part waits for its meshes, or fails after a while.
    fn all_built(bench: &Bench) {
        until("the view is never built", || {
            !bench.read(Workbench::view_waiting) && !bench.viewing.load(Ordering::Acquire)
        });
    }

    /// How far each part's checks are, and its thinnest wall.
    fn checks(bench: &Bench) -> Vec<(ChecksState, Option<f64>)> {
        let rows = bench.snapshot().slices.checks;
        rows.iter()
            .map(|row| {
                let wall = |r: &&acw_checks::CheckResult| r.check == acw_checks::Check::MinWall;
                let wall = row.results.iter().find(wall);
                let wall = wall.map(|r| serde_json::to_value(r).unwrap()["value_mm"].as_f64());
                (row.state, wall.flatten())
            })
            .collect()
    }

    /// The model's revision, which an edit is based on.
    fn model(wb: &Workbench) -> u64 {
        wb.snapshot().slices.project.unwrap().revision
    }

    /// Makes `part` `thick` mm thick, as the user's edit.
    fn thicken(bench: &Bench, app: &AppHandle<tauri::test::MockRuntime>, part: &str, thick: f64) {
        let input =
            serde_json::json!({ "part": part, "id": "body", "set": { "distance_mm": thick } });
        bench
            .change(app, |wb, at| {
                let done = wb.edit("set_feature", &input, "Thicker", false, model(wb), at)?;
                assert!(done.ok, "{:?}", done.error);
                Ok(())
            })
            .unwrap();
    }

    /// The plates `parts` on a bench whose second worker holds its checks.
    fn being_checked(
        app: &AppHandle<tauri::test::MockRuntime>,
        dir: &Path,
        parts: &[&str],
        bench: &Bench,
    ) -> Arc<HeldChecks> {
        let held = Arc::new(HeldChecks::default());
        let geometry = Slow {
            checks: Some(Arc::clone(&held)),
            ..Slow::default()
        };
        opened(bench, app, dir, parts, &geometry);
        until("no check starts", || held.checked().len() == 1);
        held
    }

    /// ACW-191 (NF-05): a check that takes a minute holds up no command, and
    /// it ends for the part it was asked for.
    #[test]
    fn no_command_waits_for_a_print_check() {
        let app = tauri::test::mock_app();
        let bench = Bench::default();
        let dir = tempfile::tempdir().unwrap();
        let held = being_checked(app.handle(), dir.path(), &["a", "b"], &bench);
        let asked = Instant::now();
        for _ in 0..10 {
            bench.change(app.handle(), |_, _| Ok(())).unwrap();
        }
        assert!(asked.elapsed() < Duration::from_secs(1));
        assert_eq!(checks(&bench), [(ChecksState::Checking, None); 2]);
        assert_eq!(held.checked().len(), 1, "one check at a time");

        held.go.store(true, Ordering::SeqCst);
        until("the checks never end", || {
            !bench.read(Workbench::checks_waiting)
        });
        assert_eq!(checks(&bench), [(ChecksState::Checked, Some(4.0)); 2]);
        assert_eq!(held.checked(), [("a".into(), 4.0), ("b".into(), 4.0)]);
        // What could not be measured is asked once and no more.
        until("the thread never ends", || {
            bench.checker.gone(Duration::ZERO)
        });
        assert_eq!(held.asked.lock().unwrap().len(), 4);
        assert_eq!(held.stopped.load(Ordering::SeqCst), 0);
    }

    /// ACW-191: the checks show the part as it is, never an older version.
    #[test]
    fn a_check_of_an_older_version_stops_and_the_part_is_checked_as_it_is() {
        let app = tauri::test::mock_app();
        let bench = Bench {
            checker: Checker::letting_outdated_run(Duration::from_millis(100)),
            ..Bench::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let held = being_checked(app.handle(), dir.path(), &["a"], &bench);
        thicken(&bench, app.handle(), "a", 9.0);
        until("the new version is not checked", || {
            held.checked().len() == 2
        });
        assert_eq!(held.stopped.load(Ordering::SeqCst), 1);
        assert_eq!(checks(&bench), [(ChecksState::Checking, None)]);
        held.go.store(true, Ordering::SeqCst);
        until("the checks never end", || {
            !bench.read(Workbench::checks_waiting)
        });
        assert_eq!(checks(&bench), [(ChecksState::Checked, Some(9.0))]);
        assert_eq!(held.checked(), [("a".into(), 4.0), ("a".into(), 9.0)]);
    }

    /// A check that ends soon after an edit costs no restart of the worker:
    /// its answer is kept for the version it is about, which an undo brings
    /// back. A change of another part leaves it alone.
    #[test]
    fn an_outdated_check_may_end_and_an_undo_takes_it_back() {
        let app = tauri::test::mock_app();
        let bench = Bench::default();
        let dir = tempfile::tempdir().unwrap();
        let held = being_checked(app.handle(), dir.path(), &["a", "b"], &bench);
        thicken(&bench, app.handle(), "b", 5.0);
        thicken(&bench, app.handle(), "a", 9.0);
        held.go.store(true, Ordering::SeqCst);
        until("the checks never end", || {
            !bench.read(Workbench::checks_waiting)
        });
        let done = |wall| (ChecksState::Checked, Some(wall));
        assert_eq!(checks(&bench), [done(9.0), done(5.0)]);
        assert_eq!(held.stopped.load(Ordering::SeqCst), 0);
        let first = held.checked();
        assert_eq!(first[0], ("a".to_string(), 4.0));

        bench
            .change(app.handle(), |wb, at| wb.undo(model(wb), at))
            .unwrap();
        assert_eq!(checks(&bench), [done(4.0), done(5.0)]);
        assert_eq!(held.checked(), first, "nothing is checked twice");
    }

    #[test]
    fn a_closed_project_and_the_end_of_the_app_stop_the_check() {
        let app = tauri::test::mock_app();
        let bench = Bench {
            checker: Checker::letting_outdated_run(Duration::from_millis(50)),
            ..Bench::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let held = being_checked(app.handle(), dir.path(), &["a"], &bench);
        bench.change(app.handle(), |wb, _| wb.close()).unwrap();
        until("the check goes on", || {
            held.stopped.load(Ordering::SeqCst) == 1
        });
        assert!(bench.checker.gone(Duration::from_secs(5)));

        // The app does not wait for the check it leaves outdated.
        let bench = Bench::default();
        let dir = tempfile::tempdir().unwrap();
        let held = being_checked(app.handle(), dir.path(), &["a"], &bench);
        let ended = Instant::now();
        bench.close_for_good(app.handle()).unwrap();
        assert!(
            ended.elapsed() < Duration::from_secs(1),
            "{:?}",
            ended.elapsed()
        );
        assert_eq!(held.stopped.load(Ordering::SeqCst), 1);
        assert!(bench.checker.gone(Duration::ZERO));
        assert!(
            bench.checker.start().is_none(),
            "nothing is checked any more"
        );
    }

    /// What a stand-in slicer was given to slice, in turn: the part's file
    /// as [`HeldChecks`] wrote it. It ends a job once `go` says so.
    #[derive(Default)]
    struct HeldSlicer {
        go: AtomicBool,
        started: Mutex<Vec<String>>,
        stopped: AtomicU32,
    }

    impl HeldSlicer {
        fn started(&self) -> Vec<String> {
            self.started.lock().unwrap().clone()
        }

        fn run(&self, command: &std::process::Command, needed: &dyn Fn() -> bool) -> Ended {
            let folder = command.get_current_dir().unwrap();
            let part = std::fs::read_to_string(folder.join(acw_print::slice::PART)).unwrap();
            self.started.lock().unwrap().push(part);
            while !self.go.load(Ordering::SeqCst) {
                if !needed() {
                    self.stopped.fetch_add(1, Ordering::SeqCst);
                    return Ended::Stopped;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            let gcode = "; total estimated time: 2m 0s\n; total filament weight [g] : 5.00\n";
            std::fs::write(folder.join("out/plate_1.gcode"), gcode).unwrap();
            Ended::Itself
        }
    }

    /// The plates `parts` on a bench with a second worker, on a computer
    /// with Bambu Studio, whose presets are those made up for the tests of
    /// `acw-print`.
    fn being_sliced(
        app: &AppHandle<tauri::test::MockRuntime>,
        dir: &Path,
        parts: &[&str],
        bench: &Bench,
    ) -> Arc<HeldSlicer> {
        let program = dir.join("programs/Bambu Studio/bambu-studio.exe");
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::write(program, "").unwrap();
        let slicers = bench.read(Workbench::programs);
        let roots = acw_print::open::Roots {
            programs: vec![dir.join("programs")],
            ..Default::default()
        };
        slicers.stand_in(roots, Arc::new(|_| panic!("nothing opens a slicer")));
        slicers.look();
        let held = Arc::new(HeldSlicer::default());
        let slicer = Arc::clone(&held);
        bench.slice_at(Workshop {
            places: acw_print::slicer::Places {
                config: Some(
                    Path::new(env!("CARGO_MANIFEST_DIR")).join("../acw-print/tests/slicer"),
                ),
                home: None,
            },
            cache: dir.join("cache"),
            run: Arc::new(move |command, _, needed| slicer.run(&command, needed)),
            limit: slicing::LIMIT,
            quiet: Duration::ZERO,
        });
        let checks = HeldChecks {
            go: AtomicBool::new(true),
            ..HeldChecks::default()
        };
        let geometry = Slow {
            checks: Some(Arc::new(checks)),
            ..Slow::default()
        };
        opened(bench, app, dir, parts, &geometry);
        until("no part is sliced", || held.started().len() == 1);
        held
    }

    /// Each part's print time, in seconds.
    fn print_times(bench: &Bench) -> Vec<Option<u64>> {
        let parts = bench.snapshot().slices.slicing.parts;
        let time = |p: &slicing::PartSlicing| p.sliced.as_ref().map(|s| s.sliced.time_s);
        parts.iter().map(time).collect()
    }

    /// F-510, NF-05: a slicer that takes minutes holds up no command. It
    /// stops at once when its part changes, and goes on when another does.
    #[test]
    fn no_command_waits_for_the_slicer_and_a_changed_part_stops_it() {
        let app = tauri::test::mock_app();
        let bench = Bench::default();
        let dir = tempfile::tempdir().unwrap();
        let held = being_sliced(app.handle(), dir.path(), &["a", "b"], &bench);
        let asked = Instant::now();
        for _ in 0..10 {
            bench.change(app.handle(), |_, _| Ok(())).unwrap();
        }
        assert!(asked.elapsed() < Duration::from_secs(1));
        assert_eq!(print_times(&bench), [None, None]);

        thicken(&bench, app.handle(), "b", 5.0);
        assert_eq!(held.stopped.load(Ordering::SeqCst), 0);
        thicken(&bench, app.handle(), "a", 9.0);
        until("the old part is still sliced", || {
            held.stopped.load(Ordering::SeqCst) == 1
        });
        held.go.store(true, Ordering::SeqCst);
        until("the parts are never sliced", || {
            print_times(&bench) == [Some(120), Some(120)]
        });
        until("the thread never ends", || {
            bench.slicing.gone(Duration::ZERO)
        });
        let started = held.started();
        assert_eq!(started[0], "a-4.3mf");
        assert!(started.contains(&"a-9.3mf".to_string()), "{started:?}");
        assert!(started.contains(&"b-5.3mf".to_string()), "{started:?}");
        assert!(!started.contains(&"b-4.3mf".to_string()), "{started:?}");

        // The user changed something in the slicer.
        let again = started.len() + 2;
        bench
            .change(app.handle(), |wb, _| {
                wb.slice_again();
                Ok(())
            })
            .unwrap();
        until("nothing is sliced again", || {
            print_times(&bench) == [Some(120), Some(120)] && held.started().len() == again
        });
    }

    /// F-510: a slicer never goes on without the project or the app it
    /// works for.
    #[test]
    fn a_closed_project_and_the_end_of_the_app_stop_the_slicer() {
        let app = tauri::test::mock_app();
        let bench = Bench::default();
        let dir = tempfile::tempdir().unwrap();
        let held = being_sliced(app.handle(), dir.path(), &["a"], &bench);
        bench.change(app.handle(), |wb, _| wb.close()).unwrap();
        until("the slicer goes on", || {
            held.stopped.load(Ordering::SeqCst) == 1
        });
        assert!(bench.slicing.gone(Duration::from_secs(5)));
        assert_eq!(
            std::fs::read_dir(dir.path().join("cache")).unwrap().count(),
            0
        );

        let bench = Bench::default();
        let dir = tempfile::tempdir().unwrap();
        let held = being_sliced(app.handle(), dir.path(), &["a"], &bench);
        bench.close_for_good(app.handle()).unwrap();
        assert_eq!(held.stopped.load(Ordering::SeqCst), 1);
        assert!(bench.slicing.gone(Duration::ZERO));
        assert!(bench.slicing.start().is_none());
    }

    /// A geometry with one worker checks as part of a command, as the
    /// evaluation suite does.
    #[test]
    fn without_a_second_worker_the_checks_still_end() {
        let app = tauri::test::mock_app();
        let bench = Bench::default();
        let dir = tempfile::tempdir().unwrap();
        opened(&bench, app.handle(), dir.path(), &["a"], &Slow::default());
        until("the checks never end", || {
            !bench.read(|wb| wb.view_waiting() || wb.checks_waiting())
        });
        // The stand-in checks nothing, and says so.
        let row = bench.snapshot().slices.checks[0].clone();
        assert_eq!(row.state, ChecksState::Checked);
        assert_eq!(row.error.unwrap().code, "worker_failed");
    }

    /// The command is answered while the second part is still being built,
    /// however fast this computer is (AD-16, NF-05).
    #[test]
    fn a_command_of_the_window_waits_for_one_part_s_rebuild_at_most() {
        let app = tauri::test::mock_app();
        let bench = Bench::default();
        let dir = tempfile::tempdir().unwrap();
        let may_finish = Arc::new(AtomicU32::new(0));
        let geometry = Slow {
            may_finish: Some(Arc::clone(&may_finish)),
            ..Slow::default()
        };
        opened(
            &bench,
            app.handle(),
            dir.path(),
            &["a", "b", "c", "d"],
            &geometry,
        );
        // The builder is at work on the first part, and has the workbench.
        until("no rebuild starts", || {
            geometry.begun.load(Ordering::SeqCst) == 1
        });
        let (tx, answer) = std::sync::mpsc::channel();
        let command = {
            let (bench, app) = (bench.clone(), app.handle().clone());
            let built = Arc::clone(&geometry.built);
            std::thread::spawn(move || {
                let asked = bench.change_with(&app, |_, _| Ok(built.load(Ordering::SeqCst)));
                tx.send(asked.unwrap().0).unwrap();
            })
        };
        until("the command never waits", || {
            bench.queued.load(Ordering::Acquire) == 1
        });
        may_finish.store(1, Ordering::SeqCst);
        let built = answer
            .recv_timeout(Duration::from_secs(5))
            .expect("the command waits for another part");
        assert_eq!(built, 1, "the command went in after the first part");
        assert_eq!(geometry.built.load(Ordering::SeqCst), 1);
        command.join().unwrap();
        may_finish.store(4, Ordering::SeqCst);
        all_built(&bench);
        assert_eq!(geometry.built.load(Ordering::SeqCst), 4);
    }

    #[test]
    fn a_builder_that_fails_leaves_the_parts_to_the_next_change() {
        let app = tauri::test::mock_app();
        let bench = Bench::default();
        let dir = tempfile::tempdir().unwrap();
        let geometry = Slow::default();
        geometry.panic_once.store(true, Ordering::SeqCst);
        opened(&bench, app.handle(), dir.path(), &["a"], &geometry);
        let start = Instant::now();
        while bench.viewing.load(Ordering::Acquire) {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "the builder never ends"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(geometry.built.load(Ordering::SeqCst), 0);
        // The next change starts a builder again.
        bench.change(app.handle(), |_, _| Ok(())).unwrap();
        all_built(&bench);
        assert_eq!(geometry.built.load(Ordering::SeqCst), 1);
        let meshes = bench.snapshot().slices.meshes;
        assert_eq!(meshes[0].state, crate::workbench::MeshState::Ready);
    }

    #[test]
    fn app_info_field_names_match_the_ui() {
        // ui/src/lib/core/types.ts, AppInfo
        let value = serde_json::to_value(AppInfo::current(Some(900))).unwrap();
        let mut keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["arch", "name", "os", "start_ms", "version"]);
        assert_eq!(value["name"], PRODUCT_NAME);
        assert_eq!(value["start_ms"], 900);
    }
}

//! The desktop shell: one Tauri 2 window with the Svelte UI, IPC commands
//! and events (docs/architecture.md, "UI architecture"; spec section 8).
//!
//! The shell holds no model state of its own (AD-01). It hands requests from
//! the UI to the core and pushes the core's changes back as events.

pub mod analysis;
pub mod args;
pub mod assembly;
pub mod assembly_order;
pub mod benchmark;
pub mod bridge;
pub mod build_plates;
pub mod calibration;
pub mod chat;
pub mod chats;
pub mod checker;
pub mod checks;
pub mod clients;
pub mod clock;
pub mod collisions;
pub mod commands;
pub mod component_files;
pub mod component_note;
pub mod components;
pub mod costs;
pub mod coupon;
pub mod desk;
mod error;
pub mod evaluation;
pub mod first_run;
pub mod fit_flag;
pub mod fixes;
pub mod geometry;
pub mod history;
pub mod imports;
pub mod keys;
pub mod layouts;
pub mod lifecycle;
pub mod materials;
pub mod memory;
pub mod mesh;
pub mod models;
pub mod navigation;
pub mod on_the_way;
pub mod optimize;
pub mod orientation;
pub mod outside;
pub mod own_layouts;
pub mod photo;
pub mod pictures;
pub mod plate;
pub mod pool;
pub mod preview;
pub mod print_dialog;
pub mod printers;
pub mod prints;
pub mod privacy;
pub mod problem_report;
pub mod problems;
pub mod project_plan;
pub mod rebuild_time;
pub mod recent;
pub mod refusal;
pub mod report;
pub mod resolution;
pub mod run;
pub mod scrub;
pub mod selection;
pub mod sent;
pub mod settings;
pub mod shared;
pub mod slicing;
pub mod splitting;
pub mod startup;
pub mod target;
pub mod target_change;
pub mod test_piece;
pub mod turn;
pub mod versions;
pub mod window;
pub mod workbench;

use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use acw_gateway::Provider;
use acw_store::AutosaveClock;
use tauri::{AppHandle, Manager, RunEvent, Runtime};

pub use args::Options;
use commands::Bench;
pub use error::Error;
use problems::Problems;
use scrub::Scrub;
use startup::{EXIT_FAILED, EXIT_NOT_READY, EXIT_USAGE, SMOKE_TIMEOUT_MS, SmokeReport, StartClock};
use workbench::Workbench;

/// State the shell keeps for the lifetime of the app.
pub struct Shell {
    /// The command-line options.
    pub options: Options,
    /// The NF-06 start clock, shared with the smoke watchdog.
    pub clock: Arc<StartClock>,
    /// How long a smoke run waits for the UI before it gives up.
    pub smoke_timeout: Duration,
    /// A model the assistant talks to in place of the one the settings
    /// pick, such as a test's scripted one. `None` connects the settings'
    /// model at start (F-300).
    pub provider: Option<Arc<dyn Provider>>,
    /// The app's own logs, which a problem report is made from (F-121). A
    /// shell without them keeps nothing.
    pub problems: Problems,
}

impl std::fmt::Debug for Shell {
    // A provider may hold an API key, so only its model's name is shown
    // (NF-13).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shell")
            .field("options", &self.options)
            .field("clock", &self.clock)
            .field("smoke_timeout", &self.smoke_timeout)
            .field("model", &self.provider.as_ref().map(|p| p.model()))
            .finish()
    }
}

impl Shell {
    /// A shell with the default smoke timeout.
    pub fn new(options: Options, clock: StartClock) -> Self {
        Self {
            options,
            clock: Arc::new(clock),
            smoke_timeout: Duration::from_millis(SMOKE_TIMEOUT_MS),
            provider: None,
            problems: Problems::default(),
        }
    }

    /// The UI reported ready: stops the clock and returns the start time,
    /// and in a smoke run the report to print before the app ends.
    pub fn ready(&self) -> (u64, Option<SmokeReport>) {
        let start_ms = self.clock.mark_ready();
        let report = self.options.smoke.then(|| SmokeReport::new(start_ms));
        (start_ms, report)
    }
}

/// How often the autosave thread looks whether a save is due.
const AUTOSAVE_TICK: Duration = Duration::from_secs(1);

/// Registers the shell's commands and state on a Tauri builder. Tests pass a
/// mock builder; [`run`] passes the real one.
pub fn builder<R: Runtime>(builder: tauri::Builder<R>, shell: Shell) -> tauri::Builder<R> {
    let watchdog = shell
        .options
        .smoke
        .then(|| (Arc::clone(&shell.clock), shell.smoke_timeout));
    let bench = Bench::default();
    bench.set_provider(shell.provider.clone());
    bench.set_problems(shell.problems.clone());
    let problems = shell.problems.clone();
    let saver = bench.clone();
    let rebuilder = bench.clone();
    let meshes = bench.clone();
    let networker = bench.clone();
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(navigation::guard())
        // Meshes reach the viewport as binary buffers (AD-05). The file is
        // read on the async runtime's pool of blocking threads, off the
        // webview's thread.
        .register_asynchronous_uri_scheme_protocol(mesh::SCHEME, move |ctx, request, responder| {
            let project = meshes.project_folder();
            let path = request.uri().path().to_string();
            let origin = navigation::page(ctx.app_handle().config());
            tauri::async_runtime::spawn_blocking(move || {
                let answer = mesh::serve(project.as_deref(), &path);
                responder.respond(mesh::response(answer, &origin));
            });
        })
        .manage(shell)
        .manage(bench)
        .manage(calibration::Coupons::default())
        .manage(printers::Slicers::default())
        .manage(problem_report::Reports::default())
        .manage(imports::Looker::default())
        .manage(resolution::Sizes::default())
        .on_window_event(component_files::on_window_event)
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::ui_ready,
            commands::project_snapshot,
            commands::joint_positions,
            commands::lift_travel,
            commands::project_pick_folder,
            commands::project_create,
            commands::layouts_offered,
            commands::layout_add,
            commands::layout_remove,
            commands::project_open,
            commands::project_recover,
            commands::project_close,
            commands::project_picture,
            commands::recent_look,
            commands::recent_open,
            commands::recent_moved,
            commands::recent_remove,
            commands::recent_picture,
            commands::edit_undo,
            commands::edit_redo,
            commands::history_read,
            commands::edit_call,
            commands::edit_preview,
            commands::plan_try,
            commands::test_piece,
            commands::print_dialog,
            commands::print_picture,
            commands::connect_page,
            commands::edit_calls,
            commands::edit_calls_preview,
            commands::split_joints,
            commands::fit_table_correct,
            commands::read_call,
            commands::model_sizes,
            commands::export_sizes,
            commands::export_call,
            commands::export_show,
            commands::tools_list,
            commands::selection_set,
            commands::selection_clear,
            commands::chat_send,
            commands::chat_answer,
            commands::chat_approve,
            commands::chat_ask_print,
            commands::chat_ask_swap,
            commands::chat_ask_stages,
            commands::chat_run,
            commands::chat_run_answer,
            commands::chat_go_on,
            commands::chat_run_accept,
            commands::chat_mode,
            commands::chat_accept,
            commands::chat_reject,
            commands::chat_correct,
            commands::chat_proposal_accept,
            commands::chat_proposal_decline,
            commands::chat_offer_keep,
            commands::chat_offer_decline,
            commands::decision_confirm,
            commands::fix_search,
            commands::fix_finding,
            commands::fix_print,
            commands::fix_preview,
            commands::fix_back,
            commands::fix_accept,
            commands::optimize_start,
            commands::optimize_way,
            commands::optimize_change,
            commands::optimize_accept,
            commands::optimize_dismiss,
            commands::version_keep,
            commands::version_rename,
            commands::version_delete,
            commands::version_compare,
            commands::version_back,
            commands::version_accept,
            commands::fix_dismiss,
            commands::target_change_dismiss,
            commands::chat_stop,
            commands::chat_confirm,
            commands::build_pictures,
            commands::limits_set,
            commands::looks_set,
            commands::panel_set,
            commands::slicing_set,
            commands::split_mode_set,
            commands::split_offer_dismiss,
            commands::slicing_again,
            commands::filament_price_set,
            commands::price_set,
            commands::budget_set,
            commands::benchmark_start,
            commands::benchmark_stop,
            commands::benchmark_remove,
            commands::chat_attach_image,
            commands::chat_detach_image,
            commands::chat_new,
            commands::chat_open,
            commands::privacy_set_local_only,
            commands::clients_set_on,
            commands::clients_lines,
            commands::clients_way,
            commands::model_set,
            commands::claude_code_check,
            commands::models_discover,
            commands::models_detect,
            commands::model_set_capability,
            commands::keys_save,
            commands::keys_remove,
            commands::calibration_save_coupon,
            commands::calibration_preview,
            commands::calibration_save,
            commands::materials_save,
            commands::materials_add,
            commands::materials_remove,
            commands::components_save,
            commands::components_remove,
            commands::component_swaps,
            commands::component_files_open,
            commands::component_files_pick,
            commands::component_files_remove,
            commands::component_files_side,
            commands::component_datasheet_read,
            commands::component_datasheet_stop,
            commands::printers_scan,
            commands::printers_import,
            commands::printers_remove,
            commands::printers_set_default,
            commands::first_run_set,
            commands::slicer_look,
            commands::slicer_use,
            commands::slicer_pick,
            commands::import_pick,
            commands::print_photo,
            commands::problem_note,
            commands::problem_report,
            commands::problem_report_save,
            commands::problem_report_show,
            commands::problem_dismiss,
        ])
        .setup(move |app| {
            if let Some((clock, timeout)) = watchdog {
                let handle = app.handle().clone();
                watch_smoke_run(clock, timeout, move |code| handle.exit(code));
            }
            autosave_in_background(app.handle().clone(), saver);
            // F-304: every request goes through the guard, from the start.
            let first_start = networker.start_net(app.handle(), app.path().app_config_dir().ok());
            // Spec section 7, "First run": the first start opens the guide.
            // A smoke run has no user to guide.
            let smoke = app.state::<Shell>().options.smoke;
            if first_start && !smoke {
                networker.start_first_run();
            }
            // Where the user left it, which the settings above say.
            if smoke {
                window::open(app, None)?;
            } else {
                app.manage(window::Keeper::default());
                window::open(app, networker.read(Workbench::window_place))?;
            }
            // F-306: API keys live in the OS keychain. Which providers have
            // one is asked off the main thread: the keychain may wait.
            let keychain = acw_net::Keychain::system();
            // F-300: the model the settings pick, which reads its key at
            // the moment of use. F-313: Claude on the user's plan runs
            // through their Claude Code, wherever it is. The app looks for
            // it off the main thread (NF-05); while it is the model in use,
            // the app asks it at once whether it is signed in.
            networker.start_models(keychain.clone());
            // F-302: what the model in use can do, off the main thread.
            networker.detect_in_background(app.handle());
            let ask = networker.read(Workbench::claude_code_in_use);
            let (bench, handle) = (networker.clone(), app.handle().clone());
            tauri::async_runtime::spawn(async move {
                if let Err(err) = bench.look_for_claude_code(&handle, ask).await {
                    crate::report!("Claude Code could not be asked: {}", err.detail);
                }
            });
            networker.start_keys(app.handle(), keychain);
            // F-310: programs from outside connect only while the user's
            // switch is on.
            networker.follow_clients_in_background(app.handle());
            // F-502, F-501, F-500: the user's materials, calibrated fit
            // tables and imported printers live in the library database, in
            // the app-data folder, and so does the list of the projects
            // opened last.
            networker.start_library(app.handle(), app.path().app_data_dir().ok());
            // F-509: the slicers that can open a part.
            networker.look_for_slicers_in_background(app.handle());
            // Without the worker, parameters still change; parts do not
            // (F-104).
            match geometry::start(app.handle(), rebuilder.worker_halt(), problems) {
                Ok(started) => {
                    rebuilder.set_geometry(started.make);
                    app.state::<calibration::Coupons>().set(started.exporter);
                    let looker = app.state::<imports::Looker>();
                    looker.set(Arc::clone(&started.worker));
                    if let Ok(folder) = app.path().app_cache_dir() {
                        looker.set_folder(folder);
                    }
                    app.state::<problem_report::Reports>()
                        .set_worker(started.worker);
                }
                Err(err) => crate::report!("parts cannot be rebuilt in this session: {err}"),
            }
            // F-312: the evaluation tasks, which come with the app.
            match (app.path().resource_dir(), app.path().app_cache_dir()) {
                (Ok(resources), Ok(cache)) => {
                    let python = geometry::python(&resources, geometry::python_override());
                    networker.start_benchmark(app.handle(), resources, python, cache);
                }
                _ => crate::report!("no model can be tested: the system gives no folder for it"),
            }
            Ok(())
        })
}

/// Saves committed edits every 60 s while there are any (NF-10), and looks
/// after what else changes with time. The thread ends with the process.
fn autosave_in_background<R: Runtime>(app: AppHandle<R>, bench: Bench) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut clock = AutosaveClock::new(Instant::now());
        loop {
            std::thread::sleep(AUTOSAVE_TICK);
            if let Err(err) = autosave_if_due(&app, &bench, &mut clock, Instant::now()) {
                crate::report!("autosave failed: {}", err.detail);
            }
            if let Err(err) = follow_month(&app, &bench) {
                crate::report!("the month's costs are not added up: {}", err.detail);
            }
            if let Err(err) = window::keep_settled(&app, &bench, Instant::now()) {
                crate::report!("the window's place is not kept: {}", err.detail);
            }
        }
    })
}

/// One autosave tick: saves when `clock` says a save is due.
///
/// The 60 s start at the first tick that sees an unsaved edit, so a save
/// comes at most 60 s plus one tick after the edit. A failed save is tried
/// again 60 s later, not at every tick; until a save works, the project
/// slice shows why it failed.
fn autosave_if_due<R: Runtime>(
    app: &AppHandle<R>,
    bench: &Bench,
    clock: &mut AutosaveClock,
    now: Instant,
) -> Result<(), workbench::Failure> {
    if !bench.read(Workbench::unsaved) {
        clock.saved(now);
        return Ok(());
    }
    if !clock.due(now, true) {
        return Ok(());
    }
    clock.saved(now);
    bench.change(app, |wb, _| wb.autosave()).map(|_| ())
}

/// Adds the ledger up again once a new month begins, so an app left open
/// shows no budget of the month before (F-305).
fn follow_month<R: Runtime>(app: &AppHandle<R>, bench: &Bench) -> Result<(), workbench::Failure> {
    if !bench.read(|wb| wb.month_ended(&clock::now())) {
        return Ok(());
    }
    bench
        .change(app, |wb, at| {
            wb.refresh_costs(at);
            Ok(())
        })
        .map(|_| ())
}

/// Saves and closes the open project when the app ends, so its files hold
/// every committed edit, and stops the AI turn under way. Then it keeps
/// where the window was.
fn save_on_exit<R: Runtime>(app: &AppHandle<R>, event: &RunEvent) {
    if let RunEvent::Exit = event
        && let Some(bench) = tauri::Manager::try_state::<Bench>(app)
    {
        if let Err(err) = bench.close_for_good(app) {
            crate::report!("the project was not saved on exit: {}", err.detail);
        }
        if let Err(err) = window::keep_last(app, &bench) {
            crate::report!("the window's place is not kept: {}", err.detail);
        }
    }
}

/// Ends a smoke run whose UI never reports ready, so CI fails instead of
/// hanging: after `timeout`, if the clock has not stopped, it calls `exit`
/// with [`EXIT_NOT_READY`].
pub fn watch_smoke_run(
    clock: Arc<StartClock>,
    timeout: Duration,
    exit: impl FnOnce(i32) + Send + 'static,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        std::thread::sleep(timeout);
        if clock.ready_ms().is_none() {
            crate::report!(
                "the UI did not report ready within {} ms",
                timeout.as_millis()
            );
            exit(EXIT_NOT_READY);
        }
    })
}

/// Starts the app and returns the process exit code. `clock` was started
/// first thing in `main`; `args` are the arguments after the program name.
pub fn run<I, S>(clock: StartClock, args: I) -> i32
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    // NF-13: a panic's message passes the redaction filter too.
    report::redact_panics();
    let options = match Options::parse(args) {
        Ok(options) => options,
        Err(err) => {
            crate::report!("{err}");
            return EXIT_USAGE;
        }
    };
    if options.mcp {
        return bridge::run();
    }
    // Tauri's generated context holds an `eprintln!` of its own, for a
    // failure while it reads the bundled assets; it prints no secret.
    #[allow(clippy::disallowed_macros)]
    let context = tauri::generate_context!();
    if options.check_geometry {
        return geometry::run_check(context.package_info());
    }
    let mut shell = Shell::new(options, clock);
    // From here on the app keeps what goes wrong, a failed start included.
    // A smoke run is a check of the installer, not a use of the app.
    if !shell.options.smoke
        && let Some(folder) = problems::folder(&context.config().identifier)
    {
        shell.problems = Problems::new(&folder, Scrub::system());
        report::keep(shell.problems.clone());
        shell.problems.start_run();
    }
    let problems = shell.problems.clone();
    match builder(tauri::Builder::default(), shell).build(context) {
        Ok(app) => {
            let code = app.run_return(|handle, event| save_on_exit(handle, &event));
            // The project is saved and closed: this run ended as it should.
            problems.finish_run();
            code
        }
        Err(err) => {
            crate::report!("{}", Error::from(err));
            EXIT_FAILED
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;
    use crate::startup::{EXIT_OK, EXIT_OVER_BUDGET, WARM_START_BUDGET_MS};

    #[test]
    fn unknown_argument_exits_with_usage_before_tauri_starts() {
        assert_eq!(run(StartClock::start(), ["--smok"]), EXIT_USAGE);
    }

    #[test]
    fn ready_in_a_normal_run_has_no_report() {
        let shell = Shell::new(Options::default(), StartClock::start());
        let (start_ms, report) = shell.ready();
        assert_eq!(shell.clock.ready_ms(), Some(start_ms));
        assert_eq!(report, None);
    }

    #[test]
    fn ready_in_a_smoke_run_reports_and_picks_the_exit_code() {
        let smoke = Options {
            smoke: true,
            ..Options::default()
        };
        let fast = Shell::new(smoke, StartClock::start());
        let (_, report) = fast.ready();
        assert_eq!(report.map(|r| r.exit_code()), Some(EXIT_OK));

        let started = std::time::Instant::now() - Duration::from_millis(WARM_START_BUDGET_MS + 1);
        let slow = Shell::new(smoke, StartClock::started_at(started));
        let (_, report) = slow.ready();
        assert_eq!(report.map(|r| r.exit_code()), Some(EXIT_OVER_BUDGET));
    }

    #[test]
    fn watchdog_ends_a_run_whose_ui_never_reports() {
        let (tx, rx) = mpsc::channel();
        let clock = Arc::new(StartClock::start());
        watch_smoke_run(clock, Duration::from_millis(20), move |code| {
            tx.send(code).unwrap();
        })
        .join()
        .unwrap();
        assert_eq!(rx.try_recv(), Ok(EXIT_NOT_READY));
    }

    #[test]
    fn autosave_runs_60_s_after_the_first_unsaved_edit() {
        let app = tauri::test::mock_app();
        let handle = app.handle();
        let bench = Bench::default();
        let dir = tempfile::TempDir::new().unwrap();
        let t0 = Instant::now();
        let mut clock = AutosaveClock::new(t0);
        let at = |s: u64| t0 + Duration::from_secs(s);
        let unsaved = || bench.read(Workbench::unsaved);

        bench
            .change(handle, |wb, now| {
                wb.create(&dir.path().join("gearbox"), now)
            })
            .unwrap();
        // Nothing to save for a long while: the timer does not run down.
        autosave_if_due(handle, &bench, &mut clock, at(100)).unwrap();

        bench
            .change(handle, |wb, now| {
                assert!(wb.set_parameter("base_t", "4 mm", now));
                Ok(())
            })
            .unwrap();
        autosave_if_due(handle, &bench, &mut clock, at(101)).unwrap();
        autosave_if_due(handle, &bench, &mut clock, at(159)).unwrap();
        assert!(unsaved());
        autosave_if_due(handle, &bench, &mut clock, at(160)).unwrap();
        assert!(!unsaved());
        let shown = bench.snapshot().slices.project.unwrap();
        assert!(shown.saved);

        // A failed save shows in the project slice and is tried again
        // 60 s later, not at every tick.
        bench
            .change(handle, |wb, now| {
                assert!(wb.set_parameter("base_t", "5 mm", now));
                Ok(())
            })
            .unwrap();
        let marker = dir.path().join("gearbox").join(".acw").join("session.json");
        std::fs::remove_file(&marker).unwrap();
        std::fs::create_dir(&marker).unwrap();
        assert!(autosave_if_due(handle, &bench, &mut clock, at(220)).is_err());
        let shown = bench.snapshot().slices.project.unwrap();
        assert_eq!(shown.save_error.map(|f| f.code), Some("io"));
        std::fs::remove_dir(&marker).unwrap();
        autosave_if_due(handle, &bench, &mut clock, at(221)).unwrap();
        assert!(unsaved());
        autosave_if_due(handle, &bench, &mut clock, at(280)).unwrap();
        assert!(!unsaved());
        assert_eq!(bench.snapshot().slices.project.unwrap().save_error, None);
    }

    #[test]
    fn a_snapshot_does_not_wait_for_a_command_under_way() {
        let bench = Bench::default();
        let busy = bench.clone();
        let (started, wait) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            busy.read(|_| {
                started.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(500));
            })
        });
        wait.recv().unwrap();
        let asked = Instant::now();
        assert_eq!(bench.snapshot().revision, 0);
        // A joint's slider asks this at every step (F-111).
        assert_eq!(bench.joint_positions(&[]), Default::default());
        assert!(
            asked.elapsed() < Duration::from_millis(100),
            "{:?}",
            asked.elapsed()
        );
        worker.join().unwrap();
    }

    #[test]
    fn watchdog_stays_quiet_once_the_ui_is_ready() {
        let (tx, rx) = mpsc::channel::<i32>();
        let clock = Arc::new(StartClock::start());
        clock.mark_ready();
        watch_smoke_run(clock, Duration::from_millis(20), move |code| {
            tx.send(code).unwrap();
        })
        .join()
        .unwrap();
        assert!(rx.try_recv().is_err());
    }
}

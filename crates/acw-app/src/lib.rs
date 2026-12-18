//! The desktop shell: one Tauri 2 window with the Svelte UI, IPC commands
//! and events (docs/architecture.md, "UI architecture"; spec section 8).
//!
//! The shell holds no model state of its own (AD-01). It hands requests from
//! the UI to the core and pushes the core's changes back as events.

pub mod args;
pub mod commands;
mod error;
pub mod startup;

use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use tauri::Runtime;

pub use args::Options;
pub use error::Error;
use startup::{EXIT_FAILED, EXIT_NOT_READY, EXIT_USAGE, SMOKE_TIMEOUT_MS, SmokeReport, StartClock};

/// State the shell keeps for the lifetime of the app.
#[derive(Debug)]
pub struct Shell {
    /// The command-line options.
    pub options: Options,
    /// The NF-06 start clock, shared with the smoke watchdog.
    pub clock: Arc<StartClock>,
    /// How long a smoke run waits for the UI before it gives up.
    pub smoke_timeout: Duration,
}

impl Shell {
    /// A shell with the default smoke timeout.
    pub fn new(options: Options, clock: StartClock) -> Self {
        Self {
            options,
            clock: Arc::new(clock),
            smoke_timeout: Duration::from_millis(SMOKE_TIMEOUT_MS),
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

/// Registers the shell's commands and state on a Tauri builder. Tests pass a
/// mock builder; [`run`] passes the real one.
pub fn builder<R: Runtime>(builder: tauri::Builder<R>, shell: Shell) -> tauri::Builder<R> {
    let watchdog = shell
        .options
        .smoke
        .then(|| (Arc::clone(&shell.clock), shell.smoke_timeout));
    builder
        .manage(shell)
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::ui_ready
        ])
        .setup(move |app| {
            if let Some((clock, timeout)) = watchdog {
                let handle = app.handle().clone();
                watch_smoke_run(clock, timeout, move |code| handle.exit(code));
            }
            Ok(())
        })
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
            eprintln!(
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
    let options = match Options::parse(args) {
        Ok(options) => options,
        Err(err) => {
            eprintln!("{err}");
            return EXIT_USAGE;
        }
    };
    let shell = Shell::new(options, clock);
    match builder(tauri::Builder::default(), shell).build(tauri::generate_context!()) {
        Ok(app) => app.run_return(|_, _| {}),
        Err(err) => {
            eprintln!("{}", Error::from(err));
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
        let smoke = Options { smoke: true };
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

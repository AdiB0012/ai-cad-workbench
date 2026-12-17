//! The desktop shell: one Tauri 2 window with the Svelte UI, IPC commands
//! and events (docs/architecture.md, "UI architecture"; spec section 8).
//!
//! The shell holds no model state of its own (AD-01). It hands requests from
//! the UI to the core and pushes the core's changes back as events.

pub mod args;
pub mod commands;
mod error;
pub mod startup;

use std::time::Duration;

use tauri::{Manager, Runtime};

pub use args::Options;
pub use error::Error;
use startup::{EXIT_FAILED, EXIT_NOT_READY, EXIT_USAGE, SMOKE_TIMEOUT_MS, StartClock};

/// State the shell keeps for the lifetime of the app.
#[derive(Debug)]
pub struct Shell {
    /// The command-line options.
    pub options: Options,
    /// The NF-06 start clock.
    pub clock: StartClock,
}

/// Registers the shell's commands and state on a Tauri builder. Tests pass a
/// mock builder; [`run`] passes the real one.
pub fn builder<R: Runtime>(builder: tauri::Builder<R>, shell: Shell) -> tauri::Builder<R> {
    let smoke = shell.options.smoke;
    builder
        .manage(shell)
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::ui_ready
        ])
        .setup(move |app| {
            if smoke {
                watch_smoke_run(app.handle().clone());
            }
            Ok(())
        })
}

/// Ends a smoke run whose UI never reports ready, so CI fails instead of
/// hanging.
fn watch_smoke_run<R: Runtime>(app: tauri::AppHandle<R>) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(SMOKE_TIMEOUT_MS));
        if app.state::<Shell>().clock.ready_ms().is_none() {
            eprintln!("the UI did not report ready within {SMOKE_TIMEOUT_MS} ms");
            app.exit(EXIT_NOT_READY);
        }
    });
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
    let shell = Shell { options, clock };
    match builder(tauri::Builder::default(), shell).build(tauri::generate_context!()) {
        Ok(app) => app.run_return(|_, _| {}),
        Err(err) => {
            eprintln!("{}", Error::from(err));
            EXIT_FAILED
        }
    }
}

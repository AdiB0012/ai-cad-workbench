//! IPC commands the UI calls through Tauri `invoke` (docs/architecture.md,
//! "Talking to the core"). The UI mirrors every name and result shape in
//! `ui/src/lib/core/types.ts`; `ui/src/lib/core/mock.ts` answers them in
//! UI tests.

use std::io::Write;

use serde::Serialize;
use tauri::{AppHandle, Runtime, State};

use crate::Shell;
use crate::startup::SmokeReport;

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
    let start_ms = shell.clock.mark_ready();
    if shell.options.smoke {
        let report = SmokeReport::new(start_ms);
        print_report(&report);
        app.exit(report.exit_code());
    }
    start_ms
}

/// Prints one JSON line. A Windows GUI build may have no standard output;
/// the exit code still carries the result, so a failed write is ignored.
pub(crate) fn print_report(report: &SmokeReport) {
    if let Ok(line) = serde_json::to_string(report) {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

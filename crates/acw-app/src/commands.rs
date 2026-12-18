//! IPC commands the UI calls through Tauri `invoke` (docs/architecture.md,
//! "Talking to the core"). The UI mirrors every name and result shape in
//! `ui/src/lib/core/types.ts`; `ui/src/lib/core/mock.ts` answers them in
//! UI tests.

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Runtime, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::Shell;
use crate::clock;
use crate::startup::SmokeReport;
use crate::workbench::{Applied, EditResult, Failure, MakeGeometry, Snapshot, Workbench};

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
}

impl Default for Bench {
    fn default() -> Self {
        let workbench = Workbench::new();
        let shown = workbench.snapshot();
        Self {
            workbench: Arc::new(Mutex::new(workbench)),
            shown: Arc::new(Mutex::new(shown)),
            viewing: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl Bench {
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
        let mut bench = self
            .workbench
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let result = op(&mut bench, &clock::now());
        if let Some(patch) = bench.publish() {
            *self.shown.lock().unwrap_or_else(PoisonError::into_inner) = bench.snapshot();
            // A patch that does not arrive leaves a gap; the UI then asks
            // for a snapshot.
            if let Err(err) = app.emit(STATE_PATCH, &patch) {
                eprintln!("state:patch {} not sent: {err}", patch.revision);
            }
        }
        let waiting = bench.view_waiting();
        let revision = bench.revision();
        drop(bench);
        if waiting {
            self.build_view(app);
        }
        result.map(|answer| (answer, Applied { revision }))
    }

    /// Build the parts that wait for their meshes on a thread of their
    /// own, one part per command, so the window's commands take turns with
    /// them in the queue (AD-16). At most one such thread runs.
    fn build_view<R: Runtime>(&self, app: &AppHandle<R>) {
        if self.viewing.swap(true, Ordering::AcqRel) {
            return;
        }
        let bench = self.clone();
        let app = app.clone();
        std::thread::spawn(move || {
            loop {
                let built = bench
                    .change_with(&app, |wb, _| Ok(wb.build_view()))
                    .is_ok_and(|(built, _)| built);
                if built {
                    continue;
                }
                bench.viewing.store(false, Ordering::Release);
                // A change that came in between saw this thread at work
                // and left its parts to it.
                if !bench.read(Workbench::view_waiting)
                    || bench.viewing.swap(true, Ordering::AcqRel)
                {
                    break;
                }
            }
        });
    }

    /// Everything the window shows now. It does not wait for a command
    /// under way.
    pub fn snapshot(&self) -> Snapshot {
        self.shown
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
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
        op(&self
            .workbench
            .lock()
            .unwrap_or_else(PoisonError::into_inner))
    }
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

/// Makes a project in an empty or new folder and opens it.
#[tauri::command(rename_all = "snake_case")]
pub async fn project_create<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    folder: String,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| {
        wb.create(&PathBuf::from(folder), at)
    })
    .await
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

/// Takes back the last step (F-205). `based_on` is the model revision the
/// UI showed; a newer model refuses with `stale`.
#[tauri::command(rename_all = "snake_case")]
pub async fn edit_undo<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    based_on: u64,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| wb.undo(based_on, at)).await
}

/// Makes the last undone step again.
#[tauri::command(rename_all = "snake_case")]
pub async fn edit_redo<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    based_on: u64,
) -> Result<Applied, Failure> {
    in_background(app, bench, move |wb, at| wb.redo(based_on, at)).await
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
#[tauri::command(rename_all = "snake_case")]
pub async fn edit_call<R: Runtime>(
    app: AppHandle<R>,
    bench: State<'_, Bench>,
    tool: String,
    input: Value,
    label: String,
    based_on: u64,
) -> Result<Edited, Failure> {
    let bench = bench.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        bench.change_with(&app, |wb, at| wb.edit(&tool, &input, &label, based_on, at))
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

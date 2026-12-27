//! A problem report: one zip file with what a developer needs to find a
//! bug, which the user reads first and saves themselves (F-121). Nothing
//! here sends anything, and nothing here goes online.
//!
//! [`Reports::prepare`] collects the texts, takes out what is private
//! ([`Scrub`]) and gives them to the window. [`Reports::save`] writes those
//! very texts: what the user saw is what is in the file. The report holds:
//!
//! - `problem.txt`: the app's version, the system, the window, the geometry
//!   worker's state, a few settings and what the open project is like;
//! - `errors.txt`: the app's error log, with each crash;
//! - `calls.txt`: the outlines of the last tool calls;
//! - `geometry.txt`: the end of the geometry worker's log;
//! - `project/`, only when the user wants it: the project's own text files.
//!   Conversations and logs, caches, exports and every other kind of file
//!   stay out.
//!
//! A report is asked for when something is wrong, so it waits for nothing:
//! a command that hangs and a keychain that does not answer cost it a few
//! seconds at most, and it says what is missing for that.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io::{Cursor, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use acw_workers::{Supervisor, WorkerStatus};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager as _, Runtime};

use crate::Shell;
use crate::clock;
use crate::commands::{AppInfo, Bench, PRODUCT_NAME};
use crate::geometry::{CHECKS, WORKER};
use crate::scrub::Scrub;
use crate::workbench::{Failure, MeshState, Slices};

/// How long a report waits for the workbench, and for the keychain.
const PATIENCE: Duration = Duration::from_secs(3);
/// How much of each log goes in, from its end.
const ERRORS_LIMIT: usize = 256 * 1024;
const CALLS_LIMIT: usize = 128 * 1024;
const WORKER_LIMIT: usize = 64 * 1024;
/// How many calls go in at most.
const CALLS: usize = 200;
/// How large the project's files may be together. An issue on GitHub takes
/// 25 MB in one file.
const PROJECT_LIMIT: u64 = 20 * 1024 * 1024;

/// The folder of the project's files in the report.
const PROJECT: &str = "project";
/// The project's own files, by their ending: all of them are text, so what
/// is private can be taken out. A picture or a model from elsewhere may
/// name somebody where no filter finds it.
const PROJECT_ENDINGS: [&str; 7] = ["toml", "json", "jsonl", "lock", "py", "md", "txt"];
/// The project's folders that stay out: the conversations and logs, and
/// what the app makes again from the rest. Hidden ones stay out as well.
const LEFT_OUT: [&str; 2] = ["logs", acw_store::layout::EXPORTS];

/// What only the window knows about itself.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct WindowInfo {
    /// The language the app speaks, such as `en`.
    pub language: String,
    pub width: u32,
    pub height: u32,
    /// How many of the screen's pixels one of the window's has.
    pub scale: f64,
    /// The graphics card, as the browser engine names it.
    pub graphics: String,
}

/// One text of the report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReportFile {
    /// Its path in the zip file.
    pub name: String,
    pub text: String,
}

/// What the window shows of a report before it is saved.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReportView {
    /// The report's files, whole.
    pub files: Vec<ReportFile>,
    /// What comes along when the user wants the project in it too. `None`
    /// while none is open.
    pub project: Option<ProjectView>,
    /// Whether the saved keys were looked for word for word. When the
    /// keychain does not answer, only a key with a known shape is found.
    pub keys_checked: bool,
}

/// The project's part of a report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectView {
    pub name: String,
    /// The files, from the project folder.
    pub files: Vec<String>,
    pub bytes: u64,
    /// Files of the project that do not come along: pictures and models,
    /// and what is over the limit.
    pub left_out: Vec<String>,
}

/// What the window learns of a saved report: no path, which it chose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SavedReport {
    pub bytes: u64,
}

/// The report the window shows, until another is made. What is private is
/// out of it already, so no key stays with it.
struct Held {
    files: Vec<ReportFile>,
    /// The project's files.
    project: Vec<ReportFile>,
    /// When it was made, as RFC 3339 in UTC.
    at: String,
}

/// The report at hand, and what it is made from beside the workbench.
#[derive(Default)]
pub struct Reports {
    worker: OnceLock<Arc<Supervisor>>,
    held: Mutex<Option<Held>>,
    saved: Mutex<Option<PathBuf>>,
}

impl Reports {
    /// The geometry worker's supervisor, once it runs; a second call
    /// changes nothing.
    pub fn set_worker(&self, worker: Arc<Supervisor>) {
        let _ = self.worker.set(worker);
    }

    /// Makes a report, keeps it and gives it to the window.
    pub async fn prepare<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        window: WindowInfo,
    ) -> Result<ReportView, Failure> {
        let bench = app.state::<Bench>().inner().clone();
        // The project's files hold the last save: make that now. If the
        // workbench is busy, the save comes later and the report goes on.
        let mut notes = Vec::new();
        let project = bench.snapshot().slices.project;
        if project.is_some_and(|project| !project.saved) {
            let (bench, app) = (bench.clone(), app.clone());
            let save = tauri::async_runtime::spawn_blocking(move || {
                bench.change(&app, |wb, _| wb.autosave())
            });
            match tokio::time::timeout(PATIENCE, save).await {
                Ok(Ok(Ok(_))) => {}
                Ok(Ok(Err(err))) => {
                    notes.push(format!("saving the project failed: {}", err.detail))
                }
                Ok(Err(err)) => notes.push(format!("saving the project crashed: {err}")),
                Err(_) => notes.push(
                    "the app was busy, so the project's files are as they were last saved".into(),
                ),
            }
        }
        let keychain = bench.keychain_now();
        let ask = tauri::async_runtime::spawn_blocking(move || saved_keys(keychain.as_ref()));
        let keys = match tokio::time::timeout(PATIENCE, ask).await {
            Ok(Ok(Some(keys))) => Some(keys),
            _ => None,
        };
        let keys_checked = keys.is_some();
        let mut scrub = app.state::<Shell>().problems.scrub();
        for key in keys.iter().flatten() {
            scrub.add_secret(key.expose());
        }
        let worker = self.worker.get().cloned();
        let app = app.clone();
        let (held, view) = tauri::async_runtime::spawn_blocking(move || {
            let shell = app.state::<Shell>();
            let slices = bench.snapshot().slices;
            let facts = Facts {
                app: AppInfo::current(shell.clock.ready_ms()),
                at: clock::now(),
                system: system(),
                webview: tauri::webview_version().unwrap_or_else(|_| "unknown".into()),
                window,
                workers: worker.as_deref().map(|supervisor| {
                    [(WORKER, "part"), (CHECKS, "print check")].map(|(name, first)| {
                        let health = supervisor.health(name);
                        worker_state(supervisor.status(name), health.as_ref(), first)
                    })
                }),
                notes,
                slices: &slices,
            };
            let mut files = vec![ReportFile {
                name: "problem.txt".into(),
                text: facts.text(),
            }];
            let calls = shell.problems.calls(CALLS_LIMIT);
            let skip = calls.lines().count().saturating_sub(CALLS);
            let calls: String = calls.split_inclusive('\n').skip(skip).collect();
            for (name, text) in [
                ("errors.txt", shell.problems.errors(ERRORS_LIMIT)),
                ("calls.txt", calls),
                ("geometry.txt", shell.problems.workers(WORKER_LIMIT)),
            ] {
                if !text.is_empty() {
                    files.push(ReportFile {
                        name: name.into(),
                        text,
                    });
                }
            }
            for file in &mut files {
                file.text = scrub.text(&file.text);
            }
            let mut project = Vec::new();
            let project_view = slices.project.as_ref().map(|open| {
                let found = project_files(Path::new(&open.folder));
                project = found.read(&scrub);
                ProjectView {
                    name: open.name.clone(),
                    files: project.iter().map(|file| file.name.clone()).collect(),
                    bytes: project.iter().map(|file| file.text.len() as u64).sum(),
                    left_out: found.left_out,
                }
            });
            let view = ReportView {
                files: files.clone(),
                project: project_view,
                keys_checked,
            };
            let held = Held {
                files,
                project,
                at: facts.at,
            };
            (held, view)
        })
        .await
        .map_err(|err| Failure::new("io", err.to_string()))?;
        *lock(&self.held) = Some(held);
        Ok(view)
    }

    /// The name the save dialog offers.
    pub fn file_name(&self) -> String {
        let at = lock(&self.held).as_ref().map(|held| held.at.clone());
        let day = at.as_deref().and_then(|at| at.get(..10)).unwrap_or("new");
        format!("ai-cad-workbench-problem-{day}.zip")
    }

    /// Writes the report the window shows to `target`, which the user
    /// picked, with the project's files when they want them in it.
    pub fn save(&self, target: &Path, project: bool) -> Result<SavedReport, Failure> {
        let bytes = {
            let held = lock(&self.held);
            let held = held.as_ref().ok_or_else(|| {
                Failure::new("no_report", "the report is not made yet, or was dropped")
            })?;
            zipped(held, project)
                .map_err(|err| Failure::new("report_not_saved", err.to_string()))?
        };
        acw_store::files::write_atomic_bytes(target, &bytes)?;
        *lock(&self.saved) = Some(target.to_owned());
        Ok(SavedReport {
            bytes: bytes.len() as u64,
        })
    }

    /// Where the last report was saved.
    pub fn saved(&self) -> Option<PathBuf> {
        lock(&self.saved).clone()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The keys the user saved, or `None` when the keychain does not say.
fn saved_keys(keychain: Option<&acw_net::Keychain>) -> Option<Vec<acw_net::Secret>> {
    let keychain = keychain?;
    let mut keys = Vec::new();
    for provider in crate::keys::PROVIDERS {
        keys.extend(keychain.read(provider).ok()?);
    }
    Some(keys)
}

/// The report as a zip file.
fn zipped(held: &Held, project: bool) -> std::io::Result<Vec<u8>> {
    let mut options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    if let Some(time) = zip_time(&held.at) {
        options = options.last_modified_time(time);
    }
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for file in &held.files {
        zip.start_file(file.name.as_str(), options)?;
        zip.write_all(file.text.as_bytes())?;
    }
    for file in held.project.iter().filter(|_| project) {
        zip.start_file(format!("{PROJECT}/{}", file.name), options)?;
        zip.write_all(file.text.as_bytes())?;
    }
    Ok(zip.finish()?.into_inner())
}

/// `at`, RFC 3339 in UTC, as a zip file keeps a time.
fn zip_time(at: &str) -> Option<zip::DateTime> {
    let mut parts = at
        .split(['-', 'T', ':', 'Z'])
        .map(|part| part.parse::<u16>().ok());
    let mut next = || parts.next().flatten();
    let year = next()?;
    let mut small = || next().and_then(|n| u8::try_from(n).ok());
    zip::DateTime::from_date_and_time(year, small()?, small()?, small()?, small()?, small()?).ok()
}

/// The files of a project that go into a report.
#[derive(Debug, Default, PartialEq)]
struct Found {
    /// Each file's path from the project folder with `/`, and where it is.
    files: Vec<(String, PathBuf)>,
    bytes: u64,
    left_out: Vec<String>,
}

impl Found {
    /// The files with what is private taken out, their names too. One that
    /// went in the meantime is no reason to refuse the report.
    fn read(&self, scrub: &Scrub) -> Vec<ReportFile> {
        let mut names = BTreeSet::new();
        self.files
            .iter()
            .filter_map(|(name, path)| {
                let bytes = std::fs::read(path).ok()?;
                Some(ReportFile {
                    name: free_name(&mut names, scrub.text(name)),
                    text: scrub.text(&String::from_utf8_lossy(&bytes)),
                })
            })
            .collect()
    }
}

/// `name`, or with a number when `taken` has it: two names can be the same
/// without what is private, and a zip file takes each name once. Windows
/// knows no difference between small and capital letters.
fn free_name(taken: &mut BTreeSet<String>, name: String) -> String {
    let (start, ending) = match name.rfind('.') {
        Some(at) if !name[at..].contains('/') => name.split_at(at),
        _ => (name.as_str(), ""),
    };
    let numbered = (2..).map(|n| format!("{start} ({n}){ending}"));
    std::iter::once(name.clone())
        .chain(numbered)
        .find(|name| taken.insert(name.to_lowercase()))
        .unwrap_or(name)
}

/// Finds the project's own text files below `root`, in order. Links are
/// not followed: they may lead out of the project.
fn project_files(root: &Path) -> Found {
    let mut found = Found::default();
    let mut folders = vec![(String::new(), root.to_owned())];
    while let Some((prefix, folder)) = folders.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            // A name that is no Unicode is none of the app's files.
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = format!("{prefix}{name}");
            if name.starts_with('.') || kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                if !LEFT_OUT.contains(&path.as_str()) {
                    folders.push((format!("{path}/"), entry.path()));
                }
                continue;
            }
            let size = entry.metadata().map_or(u64::MAX, |file| file.len());
            let text = Path::new(&name)
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| PROJECT_ENDINGS.contains(&e.to_lowercase().as_str()));
            if text && found.bytes.saturating_add(size) <= PROJECT_LIMIT {
                found.bytes += size;
                found.files.push((path, entry.path()));
            } else {
                found.left_out.push(path);
            }
        }
    }
    found.files.sort();
    found.left_out.sort();
    found
}

/// The system and its version.
#[cfg(windows)]
fn system() -> String {
    let version = windows_version::OsVersion::current();
    format!(
        "Windows {}.{}.{}.{}",
        version.major,
        version.minor,
        version.build,
        windows_version::revision()
    )
}

/// The system and its version, as the distribution names it.
#[cfg(not(windows))]
fn system() -> String {
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    release
        .lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="))
        .map_or_else(
            || std::env::consts::OS.to_owned(),
            |name| name.trim_matches('"').to_owned(),
        )
}

/// A geometry worker's state in lines, with its last answer to `health`.
/// It starts with the `first` thing it is asked for.
fn worker_state(status: Option<WorkerStatus>, health: Option<&Value>, first: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let status = status.unwrap_or_default();
    let running = status.pid.filter(|_| status.running);
    lines.push(match running {
        Some(pid) => format!("running, process {pid}"),
        None if status.starts > 0 => "not running".to_owned(),
        None if status.failures_in_row > 0 => "it does not start".to_owned(),
        None => format!("not started yet: it starts with the first {first}"),
    });
    lines.push(format!(
        "starts: {}, failures in a row: {}",
        status.starts, status.failures_in_row
    ));
    if let Some(Value::Object(health)) = health {
        // Its versions still help, but the answer is not of the worker now.
        let pid = health.get("pid").and_then(Value::as_u64);
        if running.map(u64::from) != pid {
            lines.push("a worker that ended since had said:".to_owned());
        }
        for (key, value) in health {
            match value {
                Value::String(text) => lines.push(format!("{key}: {text}")),
                other => lines.push(format!("{key}: {other}")),
            }
        }
    }
    lines
}

/// What `problem.txt` is written from.
struct Facts<'a> {
    app: AppInfo,
    at: String,
    system: String,
    webview: String,
    window: WindowInfo,
    /// The state of the worker that builds the parts and of the one that
    /// runs the print checks; `None` when their supervisor did not start.
    workers: Option<[Vec<String>; 2]>,
    notes: Vec<String>,
    slices: &'a Slices,
}

impl Facts<'_> {
    /// `problem.txt`, in English: it is for the people who fix the app.
    fn text(&self) -> String {
        let mut out = String::new();
        let mut section = |title: &str, lines: Vec<String>| {
            // Writing to a string cannot fail.
            let _ = writeln!(out, "\n{title}");
            for line in lines {
                let _ = writeln!(out, "  {}", line.replace('\n', "\n    "));
            }
        };
        let build = if cfg!(debug_assertions) {
            "debug build"
        } else {
            "release build"
        };
        section(
            "App",
            vec![
                format!("{} {}, {build}", self.app.name, self.app.version),
                match self.app.start_ms {
                    Some(ms) => format!("the window was ready after {ms} ms"),
                    None => "the window never said it was ready".to_owned(),
                },
            ],
        );
        section(
            "System",
            vec![
                format!("{}, {} {}", self.system, self.app.os, self.app.arch),
                format!("browser engine {}", self.webview),
                format!("graphics: {}", self.window.graphics),
                format!(
                    "window {} x {} at scale {}, language {}",
                    self.window.width, self.window.height, self.window.scale, self.window.language
                ),
            ],
        );
        let absent = || vec!["did not start in this session".to_owned()];
        let [worker, checks] = self.workers.clone().unwrap_or_else(|| [absent(), absent()]);
        section("Geometry worker", worker);
        section("Geometry worker of the print checks", checks);
        section("Settings", self.settings());
        section("Project", self.project());
        if !self.notes.is_empty() {
            section("This report", self.notes.clone());
        }
        format!(
            "{PRODUCT_NAME}: problem report of {}\n\
             The user read this report and saved it; the app sent nothing. Keys, codes, names \
             in paths and what was written in words are taken out.\n{out}",
            self.at
        )
    }

    fn settings(&self) -> Vec<String> {
        let models = &self.slices.models;
        let model = match models.provider {
            Some("anthropic") => format!("Claude API, {}", models.anthropic.model),
            Some("claude_code") => format!(
                "Claude plan, {}, Claude Code {}",
                models.claude_code.model,
                models.claude_code.version.as_deref().unwrap_or("not asked")
            ),
            // Not its address, which may name the user's own computer.
            Some(_) => format!(
                "a server {}, {}",
                if models.openai_compatible.local {
                    "on this computer"
                } else {
                    "elsewhere"
                },
                models.openai_compatible.model
            ),
            None => "none".to_owned(),
        };
        let mut lines = vec![
            format!("model: {model}"),
            format!("local only: {}", self.slices.privacy.local_only),
            format!(
                "slicer: {}",
                self.slices.slicer.in_use.as_deref().unwrap_or("none found")
            ),
        ];
        for (what, failure) in [
            ("the model is not connected", models.error.as_ref()),
            ("the keychain", self.slices.keys.error.as_ref()),
        ] {
            if let Some(failure) = failure {
                lines.push(format!("{what}: {}: {}", failure.code, failure.detail));
            }
        }
        // Not which projects are on the list: they are none of this bug's.
        if let Some(why) = &self.slices.recent.error {
            lines.push(format!("the list of recent projects is not kept: {why}"));
        }
        lines
    }

    fn project(&self) -> Vec<String> {
        let slices = self.slices;
        if slices.recovery.is_some() {
            return vec!["a crash left edits, and the user has not decided yet".to_owned()];
        }
        let Some(project) = &slices.project else {
            return vec!["none is open".to_owned()];
        };
        let features: usize = slices.parts.iter().map(|part| part.features.len()).sum();
        let saved = if project.saved { "saved" } else { "not saved" };
        let mut lines = vec![
            format!("revision {}, {saved}", project.revision),
            format!(
                "{} parts, {features} features, {} parameters, {} places",
                slices.parts.len(),
                slices.parameters.len(),
                slices.places.len()
            ),
        ];
        if let Some(failure) = &project.save_error {
            lines.push(format!("the last save failed: {}", failure.detail));
        }
        for mesh in &slices.meshes {
            let state = match mesh.state {
                MeshState::Ready => continue,
                MeshState::Building => "is being built",
                MeshState::Failed => "does not rebuild",
            };
            lines.push(match &mesh.error {
                Some(error) => format!("{} {state}: {error}", mesh.part),
                None => format!("{} {state}", mesh.part),
            });
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::Workbench;

    fn write(root: &Path, name: &str, text: &str) {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn a_project_comes_along_without_its_conversations_and_caches() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for name in [
            "project.toml",
            "parts/plate.feat.json",
            "parts/plate.py",
            "logs/agent/2026.jsonl",
            "logs/agent/chats/1.jsonl",
            "exports/plate.3mf",
            ".cache/mesh/ab",
            ".acw/journal.jsonl",
            ".git/config",
            "notes/logs/kept.md",
            "photo.png",
            "motor.STEP",
            "references.lock",
            "references/4c13.step",
            "references/.gitattributes",
            "references/.gitignore",
        ] {
            write(root, name, "12345");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc", root.join("linked")).unwrap();
        let found = project_files(root);
        let names: Vec<&str> = found.files.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            [
                "notes/logs/kept.md",
                "parts/plate.feat.json",
                "parts/plate.py",
                "project.toml",
                // What the user noted about a file comes along, the file not:
                // its license may forbid to pass it on (F-709).
                "references.lock"
            ]
        );
        assert_eq!(found.bytes, 25);
        assert_eq!(
            found.left_out,
            ["motor.STEP", "photo.png", "references/4c13.step"]
        );
        assert_eq!(project_files(&root.join("nothing")), Found::default());
    }

    #[test]
    fn the_facts_say_what_is_open_and_what_is_wrong() {
        let mut slices = Workbench::new().snapshot().slices;
        let facts = |slices: &Slices| {
            Facts {
                app: AppInfo::current(Some(812)),
                at: "2026-12-23T10:00:00Z".into(),
                system: "Windows 10.0.26100.1".into(),
                webview: "143.0.3650.96".into(),
                window: WindowInfo {
                    language: "de".into(),
                    width: 1280,
                    height: 800,
                    scale: 1.5,
                    graphics: "AMD Radeon RX 6700 XT".into(),
                },
                workers: Some([
                    vec!["running, process 7".into()],
                    worker_state(None, None, "print check"),
                ]),
                notes: vec!["the app was busy".into()],
                slices,
            }
            .text()
        };
        let text = facts(&slices);
        for line in [
            "AI CAD Workbench: problem report of 2026-12-23T10:00:00Z\n",
            "  the window was ready after 812 ms\n",
            "\nSystem\n  Windows 10.0.26100.1, ",
            "  browser engine 143.0.3650.96\n",
            "  window 1280 x 800 at scale 1.5, language de\n",
            "\nGeometry worker\n  running, process 7\n",
            "\nGeometry worker of the print checks\n  not started yet: it starts with the first print check\n",
            "  model: none\n",
            "\nProject\n  none is open\n",
            "\nThis report\n  the app was busy\n",
        ] {
            assert!(text.contains(line), "no {line:?} in {text}");
        }
        slices.models.provider = Some("openai_compatible");
        slices.models.openai_compatible.base_url = "http://dana-pc:11434/v1".into();
        slices.models.openai_compatible.local = false;
        slices.models.openai_compatible.model = "qwen3-vl:8b".into();
        slices.recent.items.push(crate::recent::RecentItem {
            folder: "/home/dana/wing".into(),
            name: "wing".into(),
            opened_at: "2026-12-22T10:00:00Z".into(),
            opened_before: None,
            picture: None,
            missing: false,
        });
        slices.recent.error = Some("the disk is full".into());
        let text = facts(&slices);
        assert!(text.contains("model: a server elsewhere, qwen3-vl:8b\n"));
        assert!(text.contains("recent projects is not kept: the disk is full\n"));
        assert!(!text.contains("dana") && !text.contains("wing"));
    }

    #[test]
    fn the_worker_s_state_is_of_the_worker_now() {
        let status = |running, pid, starts, failures_in_row| {
            Some(WorkerStatus {
                running,
                pid,
                starts,
                failures_in_row,
            })
        };
        let health = serde_json::json!({"kernel": "ready", "pid": 7});
        let first = |status, health| worker_state(status, health, "part")[0].clone();
        assert_eq!(
            first(None, None),
            "not started yet: it starts with the first part"
        );
        assert_eq!(first(status(false, None, 0, 3), None), "it does not start");
        assert_eq!(
            worker_state(status(true, Some(7), 1, 0), Some(&health), "part"),
            [
                "running, process 7",
                "starts: 1, failures in a row: 0",
                "kernel: ready",
                "pid: 7"
            ]
        );
        let ended = "a worker that ended since had said:";
        for (now, says) in [
            (status(false, None, 1, 1), "not running"),
            (status(true, Some(8), 2, 0), "running, process 8"),
        ] {
            let lines = worker_state(now, Some(&health), "part");
            assert_eq!((lines[0].as_str(), lines[2].as_str()), (says, ended));
        }
    }

    /// Without what is private two names can be the same.
    #[test]
    fn files_whose_names_become_one_are_saved_beside_each_other() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["10", "11", "12"] {
            write(dir.path(), &format!("notes/192.168.1.{name}.txt"), name);
        }
        let project = project_files(dir.path()).read(&Scrub::default());
        let names: Vec<&str> = project.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "notes/[address].txt",
                "notes/[address] (2).txt",
                "notes/[address] (3).txt"
            ]
        );
        let held = Held {
            files: Vec::new(),
            project,
            at: "2026-12-23T10:00:00Z".into(),
        };
        assert!(zipped(&held, true).is_ok());
    }

    #[test]
    fn a_zip_keeps_the_time_of_the_report() {
        let time = zip_time("2026-12-23T18:46:18Z").unwrap();
        assert_eq!((time.year(), time.month(), time.day()), (2026, 12, 23));
        assert_eq!((time.hour(), time.minute(), time.second()), (18, 46, 18));
        assert!(zip_time("soon").is_none());
    }

    #[test]
    fn a_report_is_made_before_it_is_saved() {
        let dir = tempfile::tempdir().unwrap();
        let reports = Reports::default();
        let err = reports.save(&dir.path().join("a.zip"), true).unwrap_err();
        assert_eq!(err.code, "no_report");
        assert_eq!(reports.saved(), None);
        assert_eq!(reports.file_name(), "ai-cad-workbench-problem-new.zip");
    }
}

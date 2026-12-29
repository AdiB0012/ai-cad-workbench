//! The app's own memory of what went wrong (NF-13, F-121): the last errors,
//! an outline of the last tool calls, and whether the last run crashed. A
//! problem report is made from it, and it never leaves the computer by
//! itself.
//!
//! The files are in the app's log folder, next to `geometry.log` and
//! `geometry-checks.log` of the two geometry workers:
//!
//! - `errors.log`: what the app reports, each crash of the app and of the
//!   worker with its place in the code, and each start and end.
//! - `calls.log`: one line of JSON for each tool call: when, who, which
//!   tool, its numbers and ids, and how it went. The sentences in it, such
//!   as the reason for a part, are left out: only their length stays.
//! - `running-<process>.txt`: there while the app runs. One a dead app left
//!   behind tells the next start of the crash.
//!
//! Every line passes [`Scrub`] before it is written. Each file has a size
//! limit, with one older file beside it. Nothing here may fail the app: a
//! line that cannot be written is lost.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::Duration;

use acw_core::Source;
use acw_store::{RunMark, SizedLog};
use acw_tools::log::{redact, to_line_from};
use acw_tools::{ActionLog, Actor, Event, FileActionLog};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::clock;
use crate::history::SharedTimeline;
use crate::pool;
use crate::scrub::{Scrub, unquoted};

/// How large `errors.log` and `calls.log` grow, each with an older file of
/// the same size: some thousand lines.
const LOG_LIMIT: u64 = 256 * 1024;
/// How large the worker's log may be when the app starts.
const WORKER_LOG_LIMIT: u64 = 2 * 1024 * 1024;
/// The longest entry of a log, such as a crash with its backtrace.
const ENTRY_LIMIT: usize = 12 * 1024;
/// The longest error of the window, with its trace.
const WINDOW_LIMIT: usize = 4 * 1024;
/// The longest error message an outline keeps.
const MESSAGE_LIMIT: usize = 600;
/// The longest word an outline keeps: an id, a name or a number.
const WORD_LIMIT: usize = 80;

/// What a crash writes into the mark of the running app.
const CRASHED: &str = "crashed";

/// Where the app keeps its logs: the folder Tauri calls `app_log_dir`. The
/// log starts before Tauri does, so a failed start is in it too.
pub fn folder(identifier: &str) -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        return Some(dirs::home_dir()?.join("Library/Logs").join(identifier));
    }
    Some(dirs::data_local_dir()?.join(identifier).join("logs"))
}

/// How the run before this one ended, when it did not end as it should.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LastRun {
    /// When it started, as RFC 3339 in UTC.
    pub started: String,
    /// The app noted a crash. Without one, something else ended it: the
    /// computer went off, or the user or the system stopped it.
    pub crashed: bool,
}

/// The logs, shared by every part of the app that has something to say.
/// The default one has no folder and keeps nothing.
#[derive(Debug, Clone, Default)]
pub struct Problems(Option<Arc<Kept>>);

#[derive(Debug)]
struct Kept {
    folder: PathBuf,
    scrub: Scrub,
    errors: SizedLog,
    calls: SizedLog,
    /// The last error and how often it came again since.
    last: Mutex<(String, u32)>,
    run: Mutex<Option<RunMark>>,
    last_run: Mutex<Option<LastRun>>,
}

impl Problems {
    /// The logs in `folder`. Nothing is written before there is something
    /// to say.
    pub fn new(folder: &Path, scrub: Scrub) -> Self {
        Self(Some(Arc::new(Kept {
            folder: folder.to_owned(),
            scrub,
            errors: SizedLog::new(folder.join("errors.log"), LOG_LIMIT),
            calls: SizedLog::new(folder.join("calls.log"), LOG_LIMIT),
            last: Mutex::default(),
            run: Mutex::default(),
            last_run: Mutex::default(),
        })))
    }

    /// The app starts: marks it as running, and finds out whether the run
    /// before ended as it should.
    pub fn start_run(&self) {
        let Some(kept) = &self.0 else { return };
        for (_, log) in self.worker_logs() {
            log.make_room(0);
        }
        let now = clock::now();
        let version = env!("CARGO_PKG_VERSION");
        let left = match RunMark::start(&kept.folder, &now) {
            Ok((mark, left)) => {
                if let Some(mut run) = soon(&kept.run) {
                    *run = Some(mark);
                }
                left
            }
            Err(err) => {
                self.error(&format!("this run is not marked: {err}"));
                Vec::new()
            }
        };
        for note in &left {
            let ended = if note.contains(CRASHED) {
                "crashed"
            } else {
                "did not close normally"
            };
            let started = note.lines().next().unwrap_or_default();
            self.error(&format!(
                "the app {ended} in the run that started {started}"
            ));
            // More than one only when several windows were open: the last
            // one read stands for them, and a crash before anything else.
            if let Some(mut last) = soon(&kept.last_run) {
                let crashed = ended == "crashed";
                if crashed || last.is_none() {
                    *last = Some(LastRun {
                        started: started.to_owned(),
                        crashed,
                    });
                }
            }
        }
        self.error(&format!("AI CAD Workbench {version} started"));
    }

    /// The app ends as it should.
    pub fn finish_run(&self) {
        let Some(kept) = &self.0 else { return };
        self.error("the app closed");
        if let Some(mark) = soon(&kept.run).and_then(|mut run| run.take()) {
            mark.finish();
        }
    }

    /// How the last run ended, when it did not end as it should.
    pub fn last_run(&self) -> Option<LastRun> {
        soon(&self.0.as_ref()?.last_run)?.clone()
    }

    /// Keeps something the app reports.
    pub fn error(&self, text: &str) {
        let Some(kept) = &self.0 else { return };
        let text = kept.scrub.text(text);
        let text = cut(text.trim_end(), ENTRY_LIMIT);
        let now = clock::now();
        // One writer at a time, or a full log could be put aside twice.
        // Without the lock an entry is written all the same: this may be
        // the panic of a thread that holds it.
        let mut entry = String::new();
        let mut last = soon(&kept.last);
        if let Some(last) = &mut last {
            if last.0 == text {
                last.1 += 1;
                return;
            }
            entry.push_str(&again(&now, last.1));
            **last = (text.clone(), 0);
        }
        entry.push_str(&format!("{now} {}\n", text.replace('\n', "\n    ")));
        let _ = kept.errors.append(&entry);
        drop(last);
    }

    /// Keeps a crash of the app, or of one of its threads: what it said,
    /// with its place in the code. If the app dies of it, the next start
    /// says so.
    pub fn crash(&self, text: &str) {
        let Some(kept) = &self.0 else { return };
        self.error(text);
        if let Some(mut run) = soon(&kept.run)
            && let Some(mark) = run.as_mut()
        {
            let _ = mark.note(CRASHED);
        }
    }

    /// Keeps a failure of a worker, with the end of what it wrote: where in
    /// its code it crashed.
    pub fn worker_failed(&self, err: &acw_workers::WorkerError, said: &str) {
        let said = said.trim();
        if said.is_empty() {
            self.error(&err.to_string());
        } else {
            self.error(&format!("{err}. It wrote:\n{said}"));
        }
    }

    /// Keeps an error of the window.
    pub fn window_said(&self, text: &str) {
        self.error(&format!("window: {}", unquoted(&cut(text, WINDOW_LIMIT))));
    }

    /// Keeps the outline of a tool call or a step of a transaction.
    pub fn call(&self, event: &Event) {
        let Some(kept) = &self.0 else { return };
        let Ok(mut line) = serde_json::to_string(&outline(event, &kept.scrub)) else {
            return;
        };
        line.push('\n');
        // One writer at a time, or a full log could be put aside twice.
        let _one = soon(&kept.last);
        let _ = kept.calls.append(&line);
    }

    /// The end of the error log, at most `most` bytes.
    pub fn errors(&self, most: usize) -> String {
        let Some(kept) = &self.0 else {
            return String::new();
        };
        let mut text = kept.errors.tail(most);
        if let Some(last) = soon(&kept.last) {
            text.push_str(&again(&clock::now(), last.1));
        }
        text
    }

    /// The outlines of the last calls, at most `most` bytes.
    pub fn calls(&self, most: usize) -> String {
        self.0
            .as_ref()
            .map_or_else(String::new, |kept| kept.calls.tail(most))
    }

    /// The end of what the geometry worker wrote, then of what the worker of
    /// the print checks wrote, each at most `most` bytes. It is as they
    /// wrote it: the report takes names and paths out.
    pub fn workers(&self, most: usize) -> String {
        let mut text = String::new();
        for (whose, log) in self.worker_logs() {
            let said = log.tail(most);
            if whose.is_empty() || said.is_empty() {
                text += &said;
            } else {
                text += &format!("\n{whose}:\n{said}");
            }
        }
        text
    }

    /// What takes private things out of the logs: a report goes through it
    /// once more, with the saved keys.
    pub fn scrub(&self) -> Scrub {
        self.0
            .as_ref()
            .map_or_else(Scrub::system, |kept| kept.scrub.clone())
    }

    /// Whose log it is, with nothing said of the first worker's.
    fn worker_logs(&self) -> Vec<(String, SizedLog)> {
        let folder = self.0.as_ref().map(|kept| kept.folder.as_path());
        let log = worker_log(folder.unwrap_or(Path::new("")));
        let checks = (
            "The worker of the print checks".to_owned(),
            checks_log(&log),
        );
        let helpers = pool::helpers(pool::MOST)
            .map(|name| (format!("The worker {name}"), beside(&log, &name)));
        [(String::new(), log.clone()), checks]
            .into_iter()
            .chain(helpers)
            .map(|(whose, path)| (whose, SizedLog::new(path, WORKER_LOG_LIMIT)))
            .collect()
    }
}

/// The geometry worker's log in the app's log folder.
pub fn worker_log(folder: &Path) -> PathBuf {
    folder.join("geometry.log")
}

/// The log of the worker of the print checks, beside the geometry worker's
/// `log`.
pub fn checks_log(log: &Path) -> PathBuf {
    beside(log, "geometry-checks")
}

/// The log of the worker `name`, beside the geometry worker's `log`. In one
/// file the end of what a worker wrote before it crashed could be the
/// other's.
pub fn beside(log: &Path, name: &str) -> PathBuf {
    log.with_file_name(format!("{name}.log"))
}

/// The line that says how often the one above came again.
fn again(now: &str, times: u32) -> String {
    match times {
        0 => String::new(),
        1 => format!("{now} the same once more\n"),
        n => format!("{now} the same {n} times more\n"),
    }
}

/// The lock on `mutex`, if it comes soon: a log must never hang the app,
/// nor a panic in the thread that holds the lock.
fn soon<T>(mutex: &Mutex<T>) -> Option<MutexGuard<'_, T>> {
    for _ in 0..50 {
        match mutex.try_lock() {
            Ok(guard) => return Some(guard),
            // What it guards is a line or a mark, whole at any time.
            Err(TryLockError::Poisoned(guard)) => return Some(guard.into_inner()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(1)),
        }
    }
    None
}

/// `text`, or its first `most` bytes and a word that it goes on.
fn cut(text: &str, most: usize) -> String {
    if text.len() <= most {
        return text.to_owned();
    }
    format!("{} [cut]", &text[..text.floor_char_boundary(most)])
}

/// A project's action log, and beside it the timeline it feeds and the
/// outline of each event for a problem report.
pub struct SessionLog {
    pub file: FileActionLog,
    pub timeline: SharedTimeline,
    /// The conversation the assistant's turns come from, by its id, once it
    /// has a file (D-11).
    pub chat: Option<String>,
    /// The open workspace is an assistant's turn.
    turn: bool,
    pub problems: Problems,
}

impl SessionLog {
    pub fn new(file: FileActionLog, timeline: SharedTimeline, problems: Problems) -> Self {
        Self {
            file,
            timeline,
            chat: None,
            turn: false,
            problems,
        }
    }
}

impl ActionLog for SessionLog {
    fn record(&mut self, event: &Event) {
        if let Event::Begin { source, .. } = event {
            self.turn = matches!(source, Source::AiTurn | Source::McpClient);
        }
        let ends = matches!(
            event,
            Event::Accept { .. } | Event::AcceptStages { .. } | Event::Reject { .. }
        );
        let chat = self.chat.as_deref().filter(|_| ends && self.turn);
        // The timeline reads the line the file gets, so it tells the same
        // after a restart.
        let line = to_line_from(event, chat);
        self.file.write(&line);
        self.timeline.lock().line(&line);
        self.problems.call(event);
    }
}

/// The fields of the tools that hold what somebody wrote, in words. A test
/// goes through every tool: a new field without a pattern goes here, or
/// into [`PLAIN`] when it holds an id, a number or an expression.
const WRITTEN: [&str; 17] = [
    "answer", "builds", "decision", "default", "intent", "license", "note", "options", "proposal",
    "question", "reason", "source", "steps", "summary", "supplier", "text", "why",
];

/// The tools whose `name` is what the user calls a part, a feature, a
/// variant or an entry of the project plan (D-03, D-16, F-114), or what a
/// file of theirs is called (F-709). In every other tool it is an id,
/// which stays. One word in small letters could be either, so the tool
/// decides. A test goes through every tool for it.
const CALLED: [&str; 9] = [
    "add_ready_part",
    "change_variant",
    "create_part",
    "keep_reference",
    "mirror_part",
    "propose_project_plan",
    "set_name",
    "set_project_plan",
    "start_variant",
];

/// The other fields of the tools that take any text: ids, sizes and
/// expressions. A sentence in one of them is left out all the same.
#[cfg(test)]
const PLAIN: [&str; 11] = [
    "across",
    "component",
    "expr",
    "field",
    "item",
    "material",
    "plate",
    "printer",
    "targets",
    "value",
    "values",
];

/// What `calls.log` keeps of an event.
fn outline(event: &Event, scrub: &Scrub) -> Value {
    let mut line = Map::new();
    let mut put = |key: &str, value: Value| {
        let nothing = match &value {
            Value::Null => true,
            Value::Array(items) => items.is_empty(),
            _ => false,
        };
        if !nothing {
            line.insert(key.to_owned(), value);
        }
    };
    let step = |put: &mut dyn FnMut(&str, Value), at: &str, who: &str, did: &str| {
        put("at", at.into());
        put("who", who.into());
        put("did", did.into());
    };
    match event {
        Event::Edit {
            at,
            tool,
            input,
            result,
            revision,
            ..
        } => {
            step(&mut put, at, "user", tool);
            put("input", given(tool, input, scrub));
            put("revision", json!(revision));
            answered(&mut put, result, scrub);
        }
        Event::Read {
            at,
            tool,
            input,
            result,
        } => {
            step(&mut put, at, "user", tool);
            put("input", given(tool, input, scrub));
            answered(&mut put, result, scrub);
        }
        Event::Call {
            at,
            actor,
            tool,
            input,
            result,
            ..
        } => {
            step(&mut put, at, name_of(*actor), tool);
            put("input", given(tool, input, scrub));
            answered(&mut put, result, scrub);
        }
        Event::Begin {
            at,
            source,
            based_on,
            ..
        } => {
            step(&mut put, at, source_name(*source), "begin");
            put("revision", json!(based_on));
        }
        Event::StepBack { at, by } => step(&mut put, at, name_of(*by), "step back"),
        Event::Accept {
            at, by, revision, ..
        } => {
            step(&mut put, at, name_of(*by), "accept");
            put("revision", json!(revision));
        }
        Event::AcceptStages { at, by, stages } => {
            step(&mut put, at, name_of(*by), "accept stages");
            put("stages", stages.len().into());
            let last = stages.iter().filter_map(|stage| stage.revision).next_back();
            put("revision", json!(last));
        }
        Event::Reject { at, by } => step(&mut put, at, name_of(*by), "reject"),
        Event::Dropped { at, after } => {
            step(&mut put, at, "user", "drop unsaved edits");
            put("revision", json!(after));
        }
        Event::Undo {
            at, by, revision, ..
        } => {
            step(&mut put, at, source_name(*by), "undo");
            put("revision", json!(revision));
        }
        Event::Redo {
            at, by, revision, ..
        } => {
            step(&mut put, at, source_name(*by), "redo");
            put("revision", json!(revision));
        }
        Event::Usage {
            at,
            provider,
            model,
            input_tokens,
            output_tokens,
            ..
        } => {
            step(&mut put, at, "assistant", "reply");
            put("provider", provider.as_str().into());
            put("model", scrub.text(model).into());
            put("input_tokens", json!(input_tokens));
            put("output_tokens", json!(output_tokens));
        }
    }
    Value::Object(line)
}

fn name_of(actor: Actor) -> &'static str {
    match actor {
        Actor::User => "user",
        Actor::Agent => "assistant",
        Actor::Script => "script",
        Actor::McpClient => "mcp",
    }
}

fn source_name(source: Source) -> &'static str {
    match source {
        Source::Hand => "user",
        Source::AiTurn => "assistant",
        Source::Script => "script",
        Source::McpClient => "mcp",
        Source::Recovery => "recovery",
    }
}

/// Adds how a call went: its error with the place in the model, and the
/// codes of its warnings. The measurements stay in the project's own log.
fn answered(put: &mut dyn FnMut(&str, Value), result: &Value, scrub: &Scrub) {
    put("ok", result.get("ok").cloned().unwrap_or(Value::Null));
    if let Some(error) = result.get("error").filter(|e| e.is_object()) {
        let mut kept = Map::new();
        for key in ["code", "part", "feature", "reference", "field"] {
            if let Some(value) = error.get(key).filter(|v| !v.is_null()) {
                kept.insert(key.to_owned(), clean(Some(key), value, scrub));
            }
        }
        if let Some(message) = error.get("message").and_then(Value::as_str) {
            let message = scrub.text(&unquoted(message));
            kept.insert("message".into(), cut(&message, MESSAGE_LIMIT).into());
        }
        put("error", Value::Object(kept));
    }
    let warnings = result.get("warnings").and_then(Value::as_array);
    let codes: Vec<Value> = warnings
        .into_iter()
        .flatten()
        .filter_map(|warning| warning.get("code").cloned())
        .collect();
    put("warnings", codes.into());
}

/// The input of a call of `tool`, as [`clean`] keeps it, without what the
/// user calls a part or a feature.
fn given(tool: &str, input: &Value, scrub: &Scrub) -> Value {
    let mut kept = clean(None, input, scrub);
    if CALLED.contains(&tool.split('@').next().unwrap_or(tool)) {
        leave_out_names(&mut kept, input);
    }
    kept
}

/// Leaves out every `name` in `kept`, which was made from `input`.
fn leave_out_names(kept: &mut Value, input: &Value) {
    match (kept, input) {
        (Value::Object(kept), Value::Object(input)) => {
            for (key, value) in kept {
                match input.get(key) {
                    Some(Value::String(text)) if key == "name" => *value = left_out(text),
                    Some(input) => leave_out_names(value, input),
                    None => {}
                }
            }
        }
        (Value::Array(kept), Value::Array(input)) => {
            for (kept, input) in kept.iter_mut().zip(input) {
                leave_out_names(kept, input);
            }
        }
        _ => {}
    }
}

/// A call's input with its numbers, ids and expressions, and without its
/// secrets and what somebody wrote. `key` is the field it stands in.
fn clean(key: Option<&str>, value: &Value, scrub: &Scrub) -> Value {
    match value {
        Value::Object(fields) => {
            let mut fields = Value::Object(
                fields
                    .iter()
                    .map(|(key, value)| (key.clone(), clean(Some(key), value, scrub)))
                    .collect(),
            );
            redact(&mut fields);
            fields
        }
        Value::Array(items) => items.iter().map(|item| clean(key, item, scrub)).collect(),
        Value::String(text) => {
            let word =
                text.len() <= WORD_LIMIT && text.is_ascii() && !text.contains(char::is_whitespace);
            let written = key.is_some_and(|key| WRITTEN.contains(&key));
            if !written && (word || acw_core::expr::parse(text).is_ok()) {
                scrub.text(text).into()
            } else {
                left_out(text)
            }
        }
        other => other.clone(),
    }
}

/// What stands for a text that is left out.
fn left_out(text: &str) -> Value {
    format!("[text of {} characters]", text.chars().count()).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problems(dir: &tempfile::TempDir) -> Problems {
        let scrub = Scrub::of(Some(Path::new("/home/dana")), Some("dana"));
        Problems::new(dir.path(), scrub)
    }

    #[test]
    fn the_log_folder_is_the_one_tauri_names() {
        use tauri::Manager as _;
        let app = tauri::test::mock_app();
        assert_eq!(
            folder(&app.config().identifier),
            app.path().app_log_dir().ok()
        );
    }

    #[test]
    fn an_entry_has_its_time_and_nothing_private() {
        let dir = tempfile::tempdir().unwrap();
        let problems = problems(&dir);
        problems.error("cannot read /home/dana/F1/project.toml\nsecond line");
        let text = problems.errors(10_000);
        let (time, rest) = text.split_once(' ').unwrap();
        assert!(time.ends_with('Z') && time.len() == 20, "{text}");
        assert_eq!(rest, "cannot read [path]/project.toml\n    second line\n");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("errors.log")).unwrap(),
            text
        );
    }

    #[test]
    fn what_comes_again_and_again_takes_one_line() {
        let dir = tempfile::tempdir().unwrap();
        let problems = problems(&dir);
        for _ in 0..500 {
            problems.error("autosave failed");
        }
        assert_eq!(problems.errors(10_000).lines().count(), 2);
        problems.error("something else");
        let text = problems.errors(10_000);
        let said: Vec<&str> = text.lines().map(|l| l.split_once(' ').unwrap().1).collect();
        assert_eq!(
            said,
            [
                "autosave failed",
                "the same 499 times more",
                "something else"
            ]
        );
    }

    #[test]
    fn a_long_entry_is_cut() {
        let dir = tempfile::tempdir().unwrap();
        let problems = problems(&dir);
        problems.error(&"\u{fc}ber ".repeat(10_000));
        let text = problems.errors(100_000);
        assert!(text.len() < ENTRY_LIMIT + 100 && text.ends_with(" [cut]\n"));
    }

    /// A dropped `Problems` stands for a process that died: its mark stays.
    #[test]
    fn the_next_start_knows_how_the_last_run_ended() {
        let dir = tempfile::tempdir().unwrap();
        let first = problems(&dir);
        first.start_run();
        assert_eq!(first.last_run(), None);
        first.crash("thread 'main' panicked at crates/acw-app/src/lib.rs:1:1:\nno plate");
        drop(first);

        let second = problems(&dir);
        second.start_run();
        let last = second.last_run().unwrap();
        assert!(last.crashed && last.started.ends_with('Z'), "{last:?}");
        let log = second.errors(10_000);
        assert!(log.contains("lib.rs:1:1:\n    no plate\n"), "{log}");
        assert!(
            log.contains(" the app crashed in the run that started 2"),
            "{log}"
        );
        drop(second);

        let third = problems(&dir);
        third.start_run();
        assert!(!third.last_run().unwrap().crashed);
        third.finish_run();

        let fourth = problems(&dir);
        fourth.start_run();
        assert_eq!(fourth.last_run(), None);
    }

    /// Two at once could each put it aside, and the second would put the new
    /// file over the older one.
    #[test]
    fn writers_at_once_put_a_full_log_aside_once() {
        let dir = tempfile::tempdir().unwrap();
        let problems = Problems::new(dir.path(), Scrub::default());
        // Together more than one file holds, and less than two.
        std::thread::scope(|scope| {
            for writer in 0..8 {
                let problems = &problems;
                scope.spawn(move || {
                    for n in 0..45 {
                        problems.error(&format!("{writer}/{n} {}", "x".repeat(1000)));
                    }
                });
            }
        });
        let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();
        let kept = read("errors.old.log") + &read("errors.log");
        assert_eq!(kept.lines().count(), 8 * 45);
    }

    /// A panic in a thread that holds a lock of the log still gets its
    /// line, and nothing hangs.
    #[test]
    fn a_crash_while_the_log_is_locked_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let problems = problems(&dir);
        let kept = Arc::clone(problems.0.as_ref().unwrap());
        let _held = kept.last.lock().unwrap();
        problems.crash("while it was locked");
        assert!(problems.errors(1000).contains("while it was locked"));
    }

    #[test]
    fn without_a_folder_nothing_is_kept() {
        let problems = Problems::default();
        problems.start_run();
        problems.crash("lost");
        problems.finish_run();
        assert_eq!(problems.errors(1000), "");
    }

    fn call(tool: &str, input: Value, result: Value) -> Event {
        Event::Call {
            at: "2026-12-23T10:00:00Z".into(),
            actor: Actor::Agent,
            phase: None,
            read_outside_text: false,
            tool: tool.into(),
            input,
            confirmed: false,
            result,
        }
    }

    #[test]
    fn a_call_keeps_its_numbers_and_loses_its_sentences() {
        let dir = tempfile::tempdir().unwrap();
        let problems = problems(&dir);
        problems.call(&call(
            "add_hole@1",
            json!({
                "part": "plate", "size": "M3", "depth": "wall_t * 2 + 1 mm",
                "at": [{ "at_mm": [1.5, 2], "on": "plate/base.top" }],
                "intent": "Dana wants the motor here", "note": "secret",
                "access_code": "12345678",
            }),
            json!({
                "ok": false,
                "error": {
                    "code": "INVALID_INPUT", "field": "at[0]", "tool": "add_hole@1",
                    "message": "no face \"top\" in \"Dana's own words\", see /home/dana/a.json",
                    "fixes": [{ "label": "words" }],
                },
                "warnings": [{ "code": "THIN_WALL", "message": "words" }],
                "measure": { "volume": 1 },
            }),
        ));
        let line: Value = serde_json::from_str(&problems.calls(10_000)).unwrap();
        assert_eq!(
            line,
            json!({
                "at": "2026-12-23T10:00:00Z", "who": "assistant", "did": "add_hole@1",
                "input": {
                    "part": "plate", "size": "M3", "depth": "wall_t * 2 + 1 mm",
                    "at": [{ "at_mm": [1.5, 2], "on": "plate/base.top" }],
                    "intent": "[text of 25 characters]", "note": "[text of 6 characters]",
                    "access_code": "[redacted]",
                },
                "ok": false,
                "error": {
                    "code": "INVALID_INPUT", "field": "at[0]",
                    "message": "no face \"top\" in \"[text]\", see [path]/a.json",
                },
                "warnings": ["THIN_WALL"],
            })
        );
    }

    /// D-03: what the user calls a part stays out, and a parameter's id in.
    #[test]
    fn a_call_loses_what_a_part_is_called() {
        let dir = tempfile::tempdir().unwrap();
        let problems = problems(&dir);
        let taken = json!({ "ok": false, "error": {
            "code": "INVALID_INPUT", "field": "name", "tool": "set_name@1",
            "message": "part \"lid\" has this name already; pick another one",
        } });
        let named = json!({ "part": "motor_mount", "name": "Halterung" });
        problems.call(&call("set_name@1", named, taken));
        let set = json!({ "name": "base_t", "value": "4 mm" });
        problems.call(&call("set_parameter@1", set, json!({ "ok": true })));
        // One small word could be an id, and is a name all the same.
        for (tool, input) in [
            (
                "set_name@1",
                json!({ "part": "lid", "name": "mueller_gmbh" }),
            ),
            (
                "create_part@1",
                json!({ "part": "lid", "name": "halterung" }),
            ),
        ] {
            problems.call(&call(tool, input, json!({ "ok": true })));
        }
        let log = problems.calls(10_000);
        let lines: Vec<Value> = log
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let named = json!({ "part": "motor_mount", "name": "[text of 9 characters]" });
        assert_eq!(lines[0]["input"], named);
        for name in ["Halterung", "mueller_gmbh", "halterung"] {
            assert!(!log.contains(name), "{log}");
        }
        assert_eq!(lines[1]["input"]["name"], json!("base_t"));
    }

    /// D-17: what the user decided is theirs to tell.
    #[test]
    fn a_call_loses_the_words_of_a_decision() {
        let dir = tempfile::tempdir().unwrap();
        let problems = problems(&dir);
        let entry = json!({ "decision": "m3", "why": "Dana" });
        let list = json!({ "decisions": [entry] });
        problems.call(&call("set_decisions@1", list, json!({ "ok": true })));
        let mut offer = entry.clone();
        offer["replaces"] = json!(2);
        problems.call(&call("propose_decision@1", offer, json!({ "ok": true })));
        let log = problems.calls(10_000);
        let inputs: Vec<Value> = log
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap()["input"].clone())
            .collect();
        let gone = json!({ "decision": "[text of 2 characters]", "why": "[text of 4 characters]" });
        assert_eq!(inputs[0], json!({ "decisions": [gone] }));
        assert_eq!(inputs[1]["why"], gone["why"]);
        assert_eq!(inputs[1]["replaces"], 2);
    }

    /// D-16: a project plan keeps its ids and its order, and none of its
    /// words, however deep they stand.
    #[test]
    fn a_call_loses_the_words_of_a_project_plan() {
        let dir = tempfile::tempdir().unwrap();
        let problems = problems(&dir);
        let plan = json!({
            "items": [
                { "id": "coupon", "name": "probedruck", "task": true },
                { "id": "mount", "name": "Halterung", "needs": ["coupon"], "note": "Danas Motor" },
            ],
            "questions": [{
                "id": "motor", "question": "Welcher Motor?", "proposal": "3650",
                "blocks": ["mount"], "answer": "2212",
            }],
        });
        for tool in ["set_project_plan@1", "propose_project_plan@1"] {
            problems.call(&call(tool, plan.clone(), json!({ "ok": true })));
        }
        let log = problems.calls(10_000);
        for line in log.lines() {
            let line: Value = serde_json::from_str(line).unwrap();
            let text = |characters: u8| format!("[text of {characters} characters]");
            assert_eq!(
                line["input"],
                json!({
                    "items": [
                        { "id": "coupon", "name": text(10), "task": true },
                        { "id": "mount", "name": text(9), "needs": ["coupon"], "note": text(11) },
                    ],
                    "questions": [{
                        "id": "motor", "question": text(14), "proposal": text(4),
                        "blocks": ["mount"], "answer": text(4),
                    }],
                })
            );
        }
        assert_eq!(log.lines().count(), 2);
    }

    #[test]
    fn a_step_of_a_transaction_loses_its_label() {
        let accept = Event::Accept {
            at: "2026-12-23T10:00:00Z".into(),
            by: Actor::User,
            label: "Dana's plate".into(),
            revision: Some(4),
        };
        assert_eq!(
            outline(&accept, &Scrub::default()),
            json!({ "at": "2026-12-23T10:00:00Z", "who": "user", "did": "accept", "revision": 4 })
        );
    }

    /// Every field of every tool that takes any text is a choice somebody
    /// made: written in words, or not.
    #[test]
    fn each_free_text_of_the_tools_is_known() {
        fn fields(schema: &Value, key: &str, found: &mut std::collections::BTreeSet<String>) {
            match schema {
                Value::Object(map) => {
                    let text = match map.get("type") {
                        Some(Value::String(kind)) => kind == "string",
                        Some(Value::Array(kinds)) => kinds.contains(&json!("string")),
                        _ => false,
                    };
                    let bound = ["pattern", "enum", "const"]
                        .iter()
                        .any(|word| map.contains_key(*word));
                    if text && !bound {
                        found.insert(key.to_owned());
                    }
                    for (word, inner) in map {
                        match (word.as_str(), inner) {
                            ("properties", Value::Object(properties)) => {
                                for (name, property) in properties {
                                    fields(property, name, found);
                                }
                            }
                            ("examples" | "default", _) => {}
                            _ => fields(inner, key, found),
                        }
                    }
                }
                Value::Array(items) => items.iter().for_each(|item| fields(item, key, found)),
                _ => {}
            }
        }
        let catalogue = acw_tools::catalogue::generate(&acw_tools::Registry::new());
        let mut found = std::collections::BTreeSet::new();
        let mut called = Vec::new();
        for tool in catalogue["tools"].as_array().unwrap() {
            let id = tool["id"].as_str().unwrap();
            let input = acw_tools::catalogue::inlined_input(&catalogue, id).unwrap();
            let mut its = std::collections::BTreeSet::new();
            fields(&input, "", &mut its);
            if its.remove("name") {
                called.push(id.split('@').next().unwrap().to_owned());
            }
            found.append(&mut its);
        }
        called.sort();
        assert_eq!(called, CALLED);
        let known: std::collections::BTreeSet<String> = WRITTEN
            .iter()
            .chain(&PLAIN)
            .map(|s| (*s).to_owned())
            .collect();
        assert_eq!(found, known);
    }
}

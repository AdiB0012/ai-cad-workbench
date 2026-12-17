//! The action log: every call and every transaction step, from every
//! source, in one log (F-213, AC-05).
//!
//! Each event is enough to replay the session: a call keeps the input it
//! was given and the envelope it got, a turn keeps its begin and its end,
//! and undo and redo keep who asked for them. The file log in `logs/agent/`
//! and replay build on these events.

use acw_core::Source;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::policy::{Actor, Phase};

fn is_false(b: &bool) -> bool {
    !*b
}

/// One thing that happened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// A hand edit: one call committed at once (F-107, F-902).
    Edit {
        at: String,
        /// `name@version` when the tool was found, else as asked: a log
        /// replays only on the tool versions that wrote it.
        tool: String,
        label: String,
        input: Value,
        /// The user clicked the confirmation dialog for it.
        #[serde(default, skip_serializing_if = "is_false")]
        confirmed: bool,
        based_on: u64,
        result: Value,
        /// The revision the edit made; none when it was refused or changed
        /// nothing.
        revision: Option<u64>,
    },
    /// An AI turn, a script or an MCP session opened its workspace.
    Begin {
        at: String,
        source: Source,
        based_on: u64,
        /// The turn began after reading outside text (NF-12).
        #[serde(default, skip_serializing_if = "is_false")]
        read_outside_text: bool,
    },
    /// A call inside the open workspace.
    Call {
        at: String,
        actor: Actor,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase: Option<Phase>,
        #[serde(default, skip_serializing_if = "is_false")]
        read_outside_text: bool,
        tool: String,
        input: Value,
        #[serde(default, skip_serializing_if = "is_false")]
        confirmed: bool,
        result: Value,
    },
    /// Recovery stepped back over the last call (F-214).
    StepBack { at: String, by: Actor },
    /// The user accepted the workspace as one undo step.
    Accept {
        at: String,
        by: Actor,
        label: String,
        revision: Option<u64>,
    },
    /// The workspace was dropped.
    Reject { at: String, by: Actor },
    Undo {
        at: String,
        by: Source,
        based_on: u64,
        revision: u64,
    },
    Redo {
        at: String,
        by: Source,
        based_on: u64,
        revision: u64,
    },
}

/// Where events go. Writing the log never blocks an edit: the journal
/// keeps the edits (NF-08), the action log keeps their story.
pub trait ActionLog {
    fn record(&mut self, event: &Event);
}

/// An action log in memory, for tests and headless runs.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct MemoryLog {
    pub events: Vec<Event>,
}

impl ActionLog for MemoryLog {
    fn record(&mut self, event: &Event) {
        self.events.push(event.clone());
    }
}

/// The version of the log line format.
pub const LOG_SCHEMA_VERSION: u32 = 1;

/// Field names whose values are secrets, in any case (NF-13).
const SECRET_KEYS: [&str; 8] = [
    "api_key",
    "apikey",
    "token",
    "secret",
    "password",
    "access_code",
    "authorization",
    "private_key",
];

/// What a secret is replaced with.
pub const REDACTED: &str = "[redacted]";

fn is_secret_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    SECRET_KEYS.iter().any(|s| key.contains(s))
}

/// A string that looks like a credential, whatever its field is called:
/// a bearer token or a provider key.
fn looks_like_secret(text: &str) -> bool {
    let t = text.trim();
    t.starts_with("Bearer ")
        || t.starts_with("sk-")
        || t.starts_with("sk_")
        || t.starts_with("ghp_")
        || t.starts_with("xoxb-")
}

/// Replace every secret in a value: fields named like one, and strings
/// that look like one. Secrets never reach a log (NF-13).
pub fn redact(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                if is_secret_key(key) {
                    *item = Value::String(REDACTED.into());
                } else {
                    redact(item);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(redact),
        Value::String(text) if looks_like_secret(text) => {
            *text = REDACTED.to_string();
        }
        _ => {}
    }
}

/// An event with its secrets replaced.
pub fn redacted(event: &Event) -> Event {
    let mut event = event.clone();
    match &mut event {
        Event::Edit { input, result, .. } | Event::Call { input, result, .. } => {
            redact(input);
            redact(result);
        }
        _ => {}
    }
    event
}

#[derive(Serialize, Deserialize)]
struct LogLine {
    schema_version: u32,
    #[serde(flatten)]
    event: Event,
}

/// One JSON line for the log file.
pub fn to_line(event: &Event) -> String {
    let line = LogLine {
        schema_version: LOG_SCHEMA_VERSION,
        event: redacted(event),
    };
    let mut text = serde_json::to_string(&line).unwrap_or_default();
    text.push('\n');
    text
}

/// Read a log file's text back into events. A torn last line, from a crash
/// in the middle of a write, is left out; any other bad line is an error
/// with its line number.
pub fn from_lines(text: &str) -> Result<Vec<Event>, String> {
    let complete = match text.rfind('\n') {
        Some(end) => &text[..=end],
        None => "",
    };
    let mut events = Vec::new();
    for (i, line) in complete.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let line: LogLine =
            serde_json::from_str(line).map_err(|e| format!("line {}: {e}", i + 1))?;
        if line.schema_version != LOG_SCHEMA_VERSION {
            return Err(format!(
                "line {}: log format {} is not {LOG_SCHEMA_VERSION}",
                i + 1,
                line.schema_version
            ));
        }
        events.push(line.event);
    }
    Ok(events)
}

/// A session's log as one pretty JSON document, for export (F-213).
pub fn export(events: &[Event]) -> String {
    let events: Vec<Event> = events.iter().map(redacted).collect();
    let mut text = serde_json::to_string_pretty(&serde_json::json!({
        "schema_version": LOG_SCHEMA_VERSION,
        "events": events,
    }))
    .unwrap_or_default();
    text.push('\n');
    text
}

/// The log of one session: `logs/agent/<session>.jsonl` in the project
/// folder (architecture, "Files"). Each event is one line, with secrets
/// replaced. A write that fails is kept as `last_error` and never stops an
/// edit: the journal keeps the edits.
pub struct FileActionLog {
    path: std::path::PathBuf,
    pub last_error: Option<String>,
}

impl FileActionLog {
    /// The log for a session in a project folder. The session name keeps
    /// only letters, digits, `-` and `_`, so it is always a plain file name.
    pub fn new(project_root: &std::path::Path, session: &str) -> Self {
        let name: String = session
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let name = if name.is_empty() {
            "session".into()
        } else {
            name
        };
        Self {
            path: project_root
                .join("logs")
                .join("agent")
                .join(format!("{name}.jsonl")),
            last_error: None,
        }
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// The events written so far.
    pub fn read(&self) -> Result<Vec<Event>, String> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => from_lines(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(format!("{}: {e}", self.path.display())),
        }
    }

    fn append(&self, line: &str) -> std::io::Result<()> {
        use std::io::Write;
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        file.write_all(line.as_bytes())
    }
}

impl ActionLog for FileActionLog {
    fn record(&mut self, event: &Event) {
        if let Err(e) = self.append(&to_line(event)) {
            self.last_error = Some(format!("{}: {e}", self.path.display()));
        }
    }
}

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
use crate::project_plan::PlanAnswer;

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
    /// A read tool the user's window called, such as `measure` (F-109).
    /// It changed nothing; the log keeps it with its answer (F-213).
    Read {
        at: String,
        tool: String,
        input: Value,
        result: Value,
    },
    /// An AI turn, a script, an MCP session or a fix the user picked (F-214)
    /// opened its workspace.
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
    /// The user accepted some stages of a run, each as an undo step of its
    /// own, and the rest of the workspace was dropped (F-215).
    AcceptStages {
        at: String,
        by: Actor,
        stages: Vec<AcceptedStage>,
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
    /// The app had ended before it saved, and the project does not hold what
    /// the session before did after the revision `after`: the user kept the
    /// files as they were, or the journal was damaged (F-115).
    Dropped { at: String, after: u64 },
    /// A reply of an AI turn ended, and its provider reported the tokens
    /// it used (F-305, D-11). It is no call and changes nothing.
    Usage {
        at: String,
        /// The adapter's name, such as `anthropic`.
        provider: String,
        model: String,
        input_tokens: u64,
        /// Those of `input_tokens` the provider read from its prompt cache,
        /// and those it wrote there; left out where it used none.
        #[serde(default, skip_serializing_if = "is_zero")]
        cache_read_tokens: u64,
        #[serde(default, skip_serializing_if = "is_zero")]
        cache_write_tokens: u64,
        output_tokens: u64,
        /// `None` when the model's price was unknown.
        cost_usd: Option<f64>,
    },
}

/// One stage of [`Event::AcceptStages`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptedStage {
    pub label: String,
    /// The stage's calls: the changes the workspace had before it, and with
    /// it.
    pub from: usize,
    pub to: usize,
    /// The answers that went into the project plan with it (F-901).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<PlanAnswer>,
    pub revision: Option<u64>,
}

fn is_zero(tokens: &u64) -> bool {
    *tokens == 0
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

/// Parts of field names that mark a secret. A field name is compared in
/// lower case with `-` and `_` taken out, so `x-api-key`, `Access_Code`
/// and `accesscode` all match (NF-13).
const SECRET_KEY_PARTS: [&str; 10] = [
    "apikey",
    "token",
    "secret",
    "password",
    "passwd",
    "accesscode",
    "authorization",
    "privatekey",
    "credential",
    "cookie",
];

/// Field names that are a secret on their own.
const SECRET_KEYS: [&str; 5] = ["pw", "pwd", "pin", "key", "auth"];

/// What a secret is replaced with.
pub const REDACTED: &str = "[redacted]";

fn is_secret_key(key: &str) -> bool {
    let key: String = key
        .chars()
        .filter(|c| *c != '-' && *c != '_')
        .flat_map(char::to_lowercase)
        .collect();
    SECRET_KEYS.contains(&key.as_str()) || SECRET_KEY_PARTS.iter().any(|s| key.contains(s))
}

/// True for a word with the shape of a credential: a provider prefix and a
/// long random tail. The tail is long enough that no part id or parameter
/// name has the shape (they are at most 64 characters of a-z, 0-9 and `_`,
/// and never contain `-`), so redaction never touches the data a replay
/// needs.
fn is_credential(word: &str) -> bool {
    const PREFIXES: [(&str, usize); 7] = [
        ("sk-", 20),
        ("sk_live_", 16),
        ("sk_test_", 16),
        ("ghp_", 30),
        ("github_pat_", 30),
        ("xoxb-", 20),
        ("xoxp-", 20),
    ];
    PREFIXES.iter().any(|(prefix, tail)| {
        word.strip_prefix(prefix).is_some_and(|rest| {
            rest.len() >= *tail
                && rest
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
    })
}

/// Replace every credential-shaped word in a text, and a token-shaped word
/// after `Bearer`, in any case. The rest of the text stays, so an error message
/// that quotes a bad input keeps its meaning without the secret.
pub fn redact_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let mut after_bearer = false;
    let flush = |word: &mut String, out: &mut String, after_bearer: &mut bool| {
        if word.is_empty() {
            return;
        }
        // A period may end the sentence rather than belong to the word, and
        // one inside it joins two words, as in "key.sk-...".
        let body = word.trim_end_matches('.');
        // After "Bearer", only a token-shaped word is a secret, so "load
        // bearer plate" stays as it is.
        let token = *after_bearer && body.len() >= 16;
        if token || body.split('.').any(is_credential) {
            out.push_str(REDACTED);
            out.push_str(&word[body.len()..]);
            *after_bearer = false;
        } else {
            *after_bearer = word.eq_ignore_ascii_case("bearer");
            out.push_str(word);
        }
        word.clear();
    };
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
            word.push(c);
        } else {
            flush(&mut word, &mut out, &mut after_bearer);
            if !c.is_whitespace() {
                after_bearer = false;
            }
            out.push(c);
        }
    }
    flush(&mut word, &mut out, &mut after_bearer);
    out
}

/// Replace every secret in a value: the values of fields named like one,
/// and credential-shaped words in any string. Secrets never reach a log
/// (NF-13).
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
        Value::String(text) => {
            let clean = redact_text(text);
            if clean != *text {
                *text = clean;
            }
        }
        _ => {}
    }
}

/// True when a value holds something redaction replaced.
pub fn was_redacted(value: &Value) -> bool {
    match value {
        Value::String(text) => holds_redacted(text),
        Value::Array(items) => items.iter().any(was_redacted),
        Value::Object(map) => map.values().any(was_redacted),
        _ => false,
    }
}

/// As [`was_redacted`], for one text.
pub(crate) fn holds_redacted(text: &str) -> bool {
    text.contains(REDACTED)
}

/// An event with its secrets replaced: inputs, results, labels and answers.
pub fn redacted(event: &Event) -> Event {
    let mut event = event.clone();
    match &mut event {
        Event::Edit {
            input,
            result,
            label,
            ..
        } => {
            redact(input);
            redact(result);
            *label = redact_text(label);
        }
        Event::Call { input, result, .. } | Event::Read { input, result, .. } => {
            redact(input);
            redact(result);
        }
        Event::Accept { label, .. } => *label = redact_text(label),
        Event::AcceptStages { stages, .. } => {
            for stage in stages {
                stage.label = redact_text(&stage.label);
                for given in &mut stage.answers {
                    given.question = redact_text(&given.question);
                    given.answer = redact_text(&given.answer);
                }
            }
        }
        _ => {}
    }
    event
}

#[derive(Serialize, Deserialize)]
struct LogLine {
    schema_version: u32,
    /// The conversation an AI turn came from, by its id (D-11), on the line
    /// that ends the turn. It is about the file next to the log and nothing
    /// a replay needs, so no event holds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chat: Option<String>,
    #[serde(flatten)]
    event: Event,
}

/// One JSON line for the log file.
pub fn to_line(event: &Event) -> String {
    to_line_from(event, None)
}

/// As [`to_line`], for an event of the conversation `chat`.
pub fn to_line_from(event: &Event, chat: Option<&str>) -> String {
    let line = LogLine {
        schema_version: LOG_SCHEMA_VERSION,
        chat: chat.map(str::to_owned),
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

/// The longest session part of a log file name, before its hash.
const MAX_NAME: usize = 80;

/// A session name as a file name, without loss: letters, digits and `_`
/// stay, every other character becomes `-` and its code in hex, so two
/// names never meet in one file. A long name keeps its start and gets a
/// hash of the whole.
fn file_name(session: &str) -> String {
    let mut name = String::new();
    for c in session.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            name.push(c);
        } else {
            name.push_str(&format!("-{:x}-", u32::from(c)));
        }
    }
    if name.is_empty() {
        name.push_str("session");
    }
    if name.len() > MAX_NAME {
        // FNV-1a over the whole name: a short, stable tag, not a security
        // hash.
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in session.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        let mut cut = MAX_NAME;
        while !name.is_char_boundary(cut) {
            cut -= 1;
        }
        name = format!("{}~{hash:016x}", &name[..cut]);
    }
    name
}

/// Where a project keeps the logs of its sessions.
pub fn folder(project_root: &std::path::Path) -> std::path::PathBuf {
    project_root.join("logs").join("agent")
}

/// The log of one session: `logs/agent/<session>.jsonl` in the project
/// folder (architecture, "Files"). Each event is one line, with secrets
/// replaced. A write that fails is kept as `last_error` and never stops an
/// edit: the journal keeps the edits.
pub struct FileActionLog {
    path: std::path::PathBuf,
    /// A torn last line from a crash is cut once, before the first write.
    tail_checked: bool,
    pub last_error: Option<String>,
}

impl FileActionLog {
    /// A new log for a session. A session never writes into another
    /// session's file: if the name is taken, `-2`, `-3` and so on are added.
    pub fn create(project_root: &std::path::Path, session: &str) -> Self {
        let dir = folder(project_root);
        let base = file_name(session);
        let mut path = dir.join(format!("{base}.jsonl"));
        let mut n = 2;
        while path.exists() {
            path = dir.join(format!("{base}-{n}.jsonl"));
            n += 1;
        }
        Self {
            path,
            tail_checked: true,
            last_error: None,
        }
    }

    /// An existing log, to read or to go on writing after a restart.
    pub fn open(path: &std::path::Path) -> Self {
        Self {
            path: path.to_path_buf(),
            tail_checked: false,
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

    /// Cut a torn last line, so the next event starts a line of its own.
    fn cut_torn_tail(&self) -> std::io::Result<()> {
        let text = match std::fs::read(&self.path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        if text.is_empty() || text.ends_with(b"\n") {
            return Ok(());
        }
        let keep = text.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        let file = std::fs::OpenOptions::new().write(true).open(&self.path)?;
        file.set_len(keep as u64)
    }

    fn append(&mut self, line: &str) -> std::io::Result<()> {
        use std::io::Write;
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        if !self.tail_checked {
            self.cut_torn_tail()?;
            self.tail_checked = true;
        }
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        file.write_all(line.as_bytes())
    }

    /// Writes one line, as [`to_line`] makes it.
    pub fn write(&mut self, line: &str) {
        if let Err(e) = self.append(line) {
            self.last_error = Some(format!("{}: {e}", self.path.display()));
        }
    }
}

impl ActionLog for FileActionLog {
    fn record(&mut self, event: &Event) {
        self.write(&to_line(event));
    }
}

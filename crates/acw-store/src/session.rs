//! An open project: its lock, its write-ahead journal, autosave and crash
//! recovery (F-115, NF-08, NF-10; architecture, "Data and storage").
//!
//! - **Lock.** `.acw/lock` holds an operating-system lock while the project
//!   is open, so a second app instance cannot open it. The system drops the
//!   lock when the process ends, also after a crash.
//! - **Journal.** Every transaction is appended to
//!   `.acw/journal/journal.jsonl` and synced before it is applied
//!   ([`FileJournal`]). A crash in the middle of an append leaves a torn
//!   last line, which is dropped on the next open.
//! - **Autosave.** Writes the project files, records the revision they hold
//!   in `.acw/session.json`, then empties the journal: every 60 s and after
//!   every AI turn ([`AUTOSAVE_EVERY`]).
//! - **Recovery.** On open, journal entries newer than the saved files are
//!   edits a crash kept from the files. The app offers to restore them
//!   ([`Session::restore`]) or to drop them ([`Session::discard`]).

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use acw_core::{ChangeSet, Intent, JournalEntry, ProjectState, Transactions};
use serde::{Deserialize, Serialize};

use crate::error::{Error, io};
use crate::files::{read_text, write_atomic};
use crate::layout;
use crate::migrate::SCHEMA_VERSION;
use crate::project::{Params, Project};

/// How often autosave runs while there are unsaved edits (NF-10).
pub const AUTOSAVE_EVERY: Duration = Duration::from_secs(60);

const LOCK: &str = "lock";
const JOURNAL_DIR: &str = "journal";
const JOURNAL: &str = "journal.jsonl";
const SESSION: &str = "session.json";

/// One journal line: the entry and the format it was written in.
#[derive(Serialize, Deserialize)]
struct JournalLine {
    schema_version: u32,
    #[serde(flatten)]
    entry: JournalEntry,
}

/// One line of `intent.jsonl`.
#[derive(Serialize, Deserialize)]
struct IntentLine {
    schema_version: u32,
    id: String,
    #[serde(flatten)]
    intent: Intent,
}

/// `.acw/session.json`: the revision the project files hold.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    schema_version: u32,
    saved_revision: u64,
}

/// The write-ahead journal in `.acw/journal/`.
pub struct FileJournal {
    path: PathBuf,
}

impl FileJournal {
    fn new(root: &Path) -> Self {
        Self {
            path: root.join(layout::ACW).join(JOURNAL_DIR).join(JOURNAL),
        }
    }

    fn append_line(&self, line: &str) -> Result<(), Error> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(io(dir))?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(io(&self.path))?;
        file.write_all(line.as_bytes()).map_err(io(&self.path))?;
        file.sync_all().map_err(io(&self.path))
    }

    /// The journal's entries in order. A torn last line, from a crash in
    /// the middle of an append, is dropped and cut from the file. A broken
    /// line before it is an error: the journal is then not to be trusted.
    pub fn read(&self) -> Result<Vec<JournalEntry>, Error> {
        if !self.path.is_file() {
            return Ok(Vec::new());
        }
        let text = read_text(&self.path)?;
        let (complete, torn) = match text.rfind('\n') {
            Some(end) => (&text[..=end], &text[end + 1..]),
            None => ("", text.as_str()),
        };
        let mut entries = Vec::new();
        for (i, line) in complete.lines().enumerate() {
            let line: JournalLine = serde_json::from_str(line).map_err(|e| Error::Json {
                path: self.path.clone(),
                message: format!("line {}: {e}", i + 1),
            })?;
            if line.schema_version != SCHEMA_VERSION {
                return Err(Error::UnsupportedVersion {
                    path: self.path.clone(),
                    found: line.schema_version,
                    supported: SCHEMA_VERSION,
                });
            }
            entries.push(line.entry);
        }
        if !torn.is_empty() {
            write_atomic(&self.path, complete)?;
        }
        Ok(entries)
    }

    /// Empty the journal once its entries are in the saved files.
    fn clear(&self) -> Result<(), Error> {
        if self.path.is_file() {
            write_atomic(&self.path, "")?;
        }
        Ok(())
    }
}

impl acw_core::Journal for FileJournal {
    fn append(&mut self, entry: &JournalEntry) -> Result<(), String> {
        let line = JournalLine {
            schema_version: SCHEMA_VERSION,
            entry: entry.clone(),
        };
        let mut text = serde_json::to_string(&line).map_err(|e| e.to_string())?;
        text.push('\n');
        self.append_line(&text).map_err(|e| e.to_string())
    }
}

/// Read the project's state from its files: parameters, parts and intent
/// records.
pub fn load_state(project: &Project) -> Result<ProjectState, Error> {
    let mut change = ChangeSet::default();
    for (name, expression) in &project.params.parameters {
        change = change.set_parameter(name, expression);
    }
    for id in project.part_ids()? {
        let graph = project.read_part(&id)?;
        change = change.set_part(&id, graph);
    }
    let intents = project.root().join(layout::INTENT);
    if intents.is_file() {
        for (i, line) in read_text(&intents)?.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let line: IntentLine = serde_json::from_str(line).map_err(|e| Error::Json {
                path: intents.clone(),
                message: format!("line {}: {e}", i + 1),
            })?;
            change = change.add_intent(&line.id, line.intent);
        }
    }
    let mut state = ProjectState::new();
    state.apply(&change).map_err(|e| Error::Invalid {
        path: project.root().join(layout::PARAMS),
        message: e.to_string(),
    })?;
    Ok(state)
}

/// Write the project's state to its files. A part that is gone loses its
/// file; every other file is replaced whole.
pub fn save_state(project: &mut Project, state: &ProjectState) -> Result<(), Error> {
    let params = state.params();
    project.params = Params {
        schema_version: SCHEMA_VERSION,
        parameters: params
            .names()
            .filter_map(|n| params.source(n).map(|s| (n.to_string(), s.to_string())))
            .collect(),
    };
    project.save()?;
    let kept: Vec<&str> = state.part_ids().collect();
    for id in project.part_ids()? {
        if !kept.contains(&id.as_str()) {
            project.remove_part(&id)?;
        }
    }
    for id in &kept {
        if let Some(graph) = state.part(id) {
            project.write_part(id, graph)?;
        }
    }
    let mut text = String::new();
    for (id, intent) in state.intents() {
        let line = IntentLine {
            schema_version: SCHEMA_VERSION,
            id: id.to_string(),
            intent: intent.clone(),
        };
        let json = serde_json::to_string(&line).map_err(|e| Error::Json {
            path: project.root().join(layout::INTENT),
            message: e.to_string(),
        })?;
        text.push_str(&json);
        text.push('\n');
    }
    write_atomic(&project.root().join(layout::INTENT), &text)
}

/// When autosave is due: every [`AUTOSAVE_EVERY`] while there are unsaved
/// edits. The app also saves after every AI turn.
#[derive(Debug, Clone, Copy)]
pub struct AutosaveClock {
    every: Duration,
    last: Instant,
}

impl AutosaveClock {
    pub fn new(now: Instant) -> Self {
        Self {
            every: AUTOSAVE_EVERY,
            last: now,
        }
    }

    pub fn due(&self, now: Instant, unsaved: bool) -> bool {
        unsaved && now.duration_since(self.last) >= self.every
    }

    pub fn saved(&mut self, now: Instant) {
        self.last = now;
    }
}

/// An open project.
pub struct Session {
    project: Project,
    journal: FileJournal,
    saved_revision: u64,
    /// Held while the session lives; the system releases it with the
    /// process.
    _lock: File,
}

/// What opening a project gives: the session, the state from its files,
/// and the edits a crash kept from them.
pub struct Opened {
    pub session: Session,
    pub transactions: Transactions,
    /// Journal entries newer than the saved files. Empty after a clean
    /// exit. Otherwise the app offers to restore them (F-115).
    pub pending: Vec<JournalEntry>,
}

impl Session {
    /// Open a project: take its lock, read its files and its journal.
    pub fn open(root: &Path) -> Result<Opened, Error> {
        let project = Project::open(root)?;
        let lock_path = root.join(layout::ACW).join(LOCK);
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock_path)
            .map_err(io(&lock_path))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => {
                return Err(Error::Locked {
                    path: root.to_path_buf(),
                });
            }
            Err(fs::TryLockError::Error(e)) => return Err(io(&lock_path)(e)),
        }
        let saved_revision = read_saved(root)?;
        let journal = FileJournal::new(root);
        let pending: Vec<JournalEntry> = journal
            .read()?
            .into_iter()
            .filter(|e| e.revision > saved_revision)
            .collect();
        let state = load_state(&project)?;
        Ok(Opened {
            session: Self {
                project,
                journal,
                saved_revision,
                _lock: lock,
            },
            transactions: Transactions::new(state, saved_revision),
            pending,
        })
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    /// The journal every commit, undo and redo of this session goes to.
    pub fn journal(&mut self) -> &mut FileJournal {
        &mut self.journal
    }

    /// The revision the project files hold.
    pub fn saved_revision(&self) -> u64 {
        self.saved_revision
    }

    /// True when the state has edits the files do not hold yet.
    pub fn unsaved(&self, transactions: &Transactions) -> bool {
        transactions.revision() != self.saved_revision
    }

    /// Write the committed state to the files, record their revision, then
    /// empty the journal. A crash at any point loses nothing: until the
    /// journal is emptied, its entries are still there to replay.
    pub fn autosave(&mut self, transactions: &Transactions) -> Result<(), Error> {
        if !self.unsaved(transactions) {
            return Ok(());
        }
        save_state(&mut self.project, transactions.state())?;
        write_saved(self.project.root(), transactions.revision())?;
        self.saved_revision = transactions.revision();
        self.journal.clear()
    }

    /// Restore the edits a crash kept from the files: replay the journal
    /// over them and save the result.
    pub fn restore(
        &mut self,
        transactions: &mut Transactions,
        pending: &[JournalEntry],
    ) -> Result<(), Error> {
        let mut state = transactions.state().clone();
        let mut revision = transactions.revision();
        for entry in pending {
            state.apply(&entry.change).map_err(|e| Error::Invalid {
                path: self.journal.path.clone(),
                message: format!("revision {}: {e}", entry.revision),
            })?;
            revision = entry.revision;
        }
        *transactions = Transactions::new(state, revision);
        self.autosave(transactions)
    }

    /// Drop the edits a crash kept from the files: the files stay as they
    /// are, and the journal is emptied.
    pub fn discard(&mut self) -> Result<(), Error> {
        self.journal.clear()
    }
}

fn read_saved(root: &Path) -> Result<u64, Error> {
    let path = root.join(layout::ACW).join(SESSION);
    if !path.is_file() {
        return Ok(0);
    }
    let saved: Saved = serde_json::from_str(&read_text(&path)?).map_err(|e| Error::Json {
        path: path.clone(),
        message: e.to_string(),
    })?;
    if saved.schema_version != SCHEMA_VERSION {
        return Err(Error::UnsupportedVersion {
            path,
            found: saved.schema_version,
            supported: SCHEMA_VERSION,
        });
    }
    Ok(saved.saved_revision)
}

fn write_saved(root: &Path, revision: u64) -> Result<(), Error> {
    let path = root.join(layout::ACW).join(SESSION);
    let saved = Saved {
        schema_version: SCHEMA_VERSION,
        saved_revision: revision,
    };
    let text = crate::files::to_json(&path, &saved)?;
    write_atomic(&path, &text)
}

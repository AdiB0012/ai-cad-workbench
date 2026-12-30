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
//!   edits a crash kept from the files. Opening then gives a [`Recovery`],
//!   and the user restores the edits or drops them before any new edit
//!   can be made.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use acw_core::{ChangeSet, Intent, JournalEntry, PrintRecord, ProjectState, Transactions};
use serde::{Deserialize, Serialize};

use crate::error::{Error, io};
use crate::files::{read_text, write_atomic};
use crate::layout;
use crate::lock::Locked;
use crate::migrate::SCHEMA_VERSION;
use crate::project::{Assembly, Params, Project};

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

/// One line of `prints.jsonl` as it is written (F-903, D-15). It is read
/// by [`read_print`], since serde's `flatten` would let an unknown field
/// through and the next save would drop it.
#[derive(Serialize)]
struct PrintLine<'a> {
    schema_version: u32,
    id: u64,
    #[serde(flatten)]
    record: &'a PrintRecord,
}

/// Line `number` of `prints.jsonl` at `path`: the record's id and the
/// record. The schema version comes first, so a line a newer app wrote is
/// named as such (NF-22). An unknown field is refused, not dropped.
fn read_print(path: &Path, number: usize, line: &str) -> Result<(u64, PrintRecord), Error> {
    let bad = |message: String| Error::Json {
        path: path.to_path_buf(),
        message: format!("line {number}: {message}"),
    };
    let mut fields: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(line).map_err(|e| bad(e.to_string()))?;
    let version = fields
        .remove("schema_version")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| bad("schema_version is missing or not a whole number".into()))?;
    if version != u64::from(SCHEMA_VERSION) {
        return Err(bad(format!(
            "schema version {version} is not {SCHEMA_VERSION}, the version this app reads"
        )));
    }
    let id = fields
        .remove("id")
        .and_then(|v| v.as_u64())
        .filter(|id| acw_core::prints::is_id(*id))
        .ok_or_else(|| {
            bad(format!(
                "id is missing or not a whole number from 1 to {}",
                acw_core::prints::MAX_ID
            ))
        })?;
    let record: PrintRecord = serde_json::from_value(serde_json::Value::Object(fields))
        .map_err(|e| bad(format!("print record {id}: {e}")))?;
    if let Some(reason) = record.problem() {
        return Err(bad(format!("print record {id}: {reason}")));
    }
    Ok((id, record))
}

/// `.acw/session.json`: the revision the project files hold, and the one
/// an autosave was writing when it began.
#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Saved {
    schema_version: u32,
    saved_revision: u64,
    /// Set while an autosave writes the files. Still set on the next open
    /// means the save was cut off and the files may be half old, half new.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    saving_revision: Option<u64>,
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

    fn append_text(&self, text: &str) -> Result<(), Error> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(io(dir))?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(io(&self.path))?;
        file.write_all(text.as_bytes()).map_err(io(&self.path))?;
        file.sync_all().map_err(io(&self.path))
    }

    /// The journal's entries in order, and what was wrong with it, if
    /// anything. A torn last line, from a crash in the middle of an append,
    /// is dropped and cut from the file. Blank lines are skipped. A broken
    /// line ends the readable part: the entries before it are returned, and
    /// the damage is named so the user decides (F-115). The project always
    /// opens.
    pub fn read(&self) -> Result<(Vec<JournalEntry>, Option<String>), Error> {
        if !self.path.is_file() {
            return Ok((Vec::new(), None));
        }
        let text = read_text(&self.path)?;
        let (complete, torn) = match text.rfind('\n') {
            Some(end) => (&text[..=end], &text[end + 1..]),
            None => ("", text.as_str()),
        };
        let mut entries = Vec::new();
        let mut damage = None;
        for (i, line) in complete.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            match serde_json::from_str::<JournalLine>(line) {
                Ok(line) if line.schema_version == SCHEMA_VERSION => entries.push(line.entry),
                Ok(line) => {
                    damage = Some(format!(
                        "line {}: schema version {} is not {SCHEMA_VERSION}",
                        i + 1,
                        line.schema_version
                    ));
                    break;
                }
                Err(e) => {
                    damage = Some(format!("line {}: {e}", i + 1));
                    break;
                }
            }
        }
        if !torn.is_empty() && damage.is_none() {
            write_atomic(&self.path, complete)?;
        }
        Ok((entries, damage))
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
    /// In one write, so that the entries arrive together.
    fn append(&mut self, entries: &[JournalEntry]) -> Result<(), String> {
        let mut text = String::new();
        for entry in entries {
            let line = JournalLine {
                schema_version: SCHEMA_VERSION,
                entry: entry.clone(),
            };
            text += &serde_json::to_string(&line).map_err(|e| e.to_string())?;
            text.push('\n');
        }
        self.append_text(&text).map_err(|e| e.to_string())
    }
}

/// Read the project's state from its files: its scale and export
/// resolution, parameters, parts, targets, components, the files it brought
/// in, its blueprints, skeleton, interfaces, placed parts and plan, intent
/// records and print records.
pub fn load_state(project: &Project) -> Result<ProjectState, Error> {
    let mut change = ChangeSet::default();
    for (name, expression) in &project.params.parameters {
        change = change.set_parameter(name, expression);
    }
    for id in project.part_ids()? {
        let graph = project.read_part(&id)?;
        change = change.set_part(&id, graph);
    }
    for (name, target) in project.read_targets()? {
        change = change.set_target(&name, target);
    }
    change = change.set_default_target(project.manifest.target.as_deref());
    // Each of these files is applied by itself, so an error names it.
    let layout_of = |file: &str, change: &ChangeSet| {
        ProjectState::new()
            .apply(change)
            .map(drop)
            .map_err(|e| Error::Invalid {
                path: project.root().join(file),
                message: e.to_string(),
            })
    };
    let mut components = ChangeSet::default();
    for (id, spec) in project.read_components()? {
        components = components.set_component(&id, spec);
    }
    layout_of(layout::COMPONENTS, &components)?;
    let mut skeleton = ChangeSet::default();
    for (name, element) in project.read_skeleton()? {
        skeleton = skeleton.set_element(&name, element);
    }
    layout_of(layout::SKELETON, &skeleton)?;
    let mut interfaces = ChangeSet::default();
    for (name, interface) in project.read_interfaces()? {
        interfaces = interfaces.set_interface(&name, interface);
    }
    layout_of(layout::INTERFACES, &interfaces)?;
    let file = project.read_assembly()?;
    let mut assembly = ChangeSet::default().set_clearance(file.clearance_mm);
    for (id, placement) in file.placements {
        assembly = assembly.set_placement(&id, placement);
    }
    for (name, joint) in file.joints {
        assembly = assembly.set_joint(&name, joint);
    }
    for (name, cable) in file.cables {
        assembly = assembly.set_cable(&name, cable);
    }
    layout_of(layout::ASSEMBLY, &assembly)?;
    let plan = ChangeSet::default().set_plan(project.read_plan()?);
    layout_of(layout::PLAN, &plan)?;
    let started = ChangeSet::default().set_layout(project.read_layout()?);
    layout_of(layout::LAYOUT, &started)?;
    let mut references = ChangeSet::default();
    for (file, record) in project.read_references()? {
        references = references.set_reference(&file, record);
    }
    layout_of(layout::REFERENCES_LOCK, &references)?;
    // A blueprint is checked against its image's size.
    let mut blueprints = references.clone();
    for (id, blueprint) in project.read_blueprints()? {
        blueprints = blueprints.set_blueprint(&id, blueprint);
    }
    layout_of(layout::BLUEPRINTS, &blueprints)?;
    let decisions = ChangeSet::default().set_decisions(project.read_decisions()?);
    layout_of(layout::DECISIONS, &decisions)?;
    let prices = ChangeSet::default().set_prices(project.read_prices()?);
    layout_of(layout::PRICES, &prices)?;
    let plates = ChangeSet::default().set_plates(project.read_plates()?);
    layout_of(layout::PLATES, &plates)?;
    let variants = ChangeSet::default().set_variants(project.read_variants()?);
    layout_of(layout::VARIANTS, &variants)?;
    change = change
        .set_scale(project.manifest.scale)
        .set_export_resolution(project.manifest.export_resolution)
        .then(&components)
        .then(&blueprints)
        .then(&skeleton)
        .then(&interfaces)
        .then(&assembly)
        .then(&plan)
        .then(&started)
        .then(&decisions)
        .then(&prices)
        .then(&plates)
        .then(&variants);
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
    let prints = project.root().join(layout::PRINTS);
    if prints.is_file() {
        for (i, line) in read_text(&prints)?.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let (id, record) = read_print(&prints, i + 1, line)?;
            if change.prints.contains_key(&id) {
                return Err(Error::Json {
                    path: prints.clone(),
                    message: format!("line {}: a second print record {id}", i + 1),
                });
            }
            change = change.add_print(id, record);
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
    project.manifest.target = state.default_target().map(str::to_string);
    project.manifest.scale = state.scale();
    project.manifest.export_resolution = state.export_resolution();
    project.write_targets(
        state
            .targets()
            .map(|(name, target)| (name.to_string(), target.clone()))
            .collect(),
    )?;
    project.write_components(
        state
            .components()
            .map(|(id, spec)| (id.to_string(), spec.clone()))
            .collect(),
    )?;
    project.write_references(
        state
            .references()
            .map(|(file, record)| (file.to_string(), record.clone()))
            .collect(),
    )?;
    project.write_blueprints(
        state
            .blueprints()
            .map(|(id, blueprint)| (id.to_string(), blueprint.clone()))
            .collect(),
    )?;
    project.write_skeleton(
        state
            .skeleton()
            .map(|(name, element)| (name.to_string(), element.clone()))
            .collect(),
    )?;
    project.write_interfaces(
        state
            .interfaces()
            .map(|(name, interface)| (name.to_string(), interface.clone()))
            .collect(),
    )?;
    project.write_assembly(Assembly {
        placements: state
            .placements()
            .map(|(id, placement)| (id.to_string(), placement.clone()))
            .collect(),
        joints: state
            .joints()
            .map(|(name, joint)| (name.to_string(), joint.clone()))
            .collect(),
        cables: state
            .cables()
            .map(|(name, cable)| (name.to_string(), cable.clone()))
            .collect(),
        clearance_mm: state.clearance_mm(),
    })?;
    project.write_plan(state.plan().clone())?;
    project.write_layout(state.layout().clone())?;
    project.write_decisions(state.decisions().to_vec())?;
    project.write_prices(state.prices().clone())?;
    project.write_plates(state.plates().clone())?;
    project.write_variants(state.variants().clone())?;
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
    write_atomic(&project.root().join(layout::INTENT), &text)?;
    let path = project.root().join(layout::PRINTS);
    let mut text = String::new();
    for (id, record) in state.prints() {
        let line = PrintLine {
            schema_version: SCHEMA_VERSION,
            id,
            record,
        };
        let json = serde_json::to_string(&line).map_err(|e| Error::Json {
            path: path.clone(),
            message: e.to_string(),
        })?;
        text.push_str(&json);
        text.push('\n');
    }
    write_atomic(&path, &text)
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
    _lock: Locked,
}

/// A project open and ready for edits.
pub struct Opened {
    pub session: Session,
    pub transactions: Transactions,
}

/// What opening a project gives.
pub enum Opening {
    /// The files hold every edit: a clean exit last time.
    Ready(Box<Opened>),
    /// The last session ended in a crash. The user decides what happens to
    /// the edits the files may not hold before any new edit can be made,
    /// so nothing new can mix with them (F-115).
    Recover(Box<Recovery>),
}

/// The edits a crash kept from the files, waiting for the user.
pub struct Recovery {
    session: Session,
    state: ProjectState,
    /// Journal entries newer than the saved files, in order.
    pub pending: Vec<JournalEntry>,
    /// Set when the journal had a broken line: the entries after it are
    /// lost, and this says where.
    pub damage: Option<String>,
    /// True when an autosave was cut off: the files may be half old and
    /// half new, so only restoring makes them whole again.
    pub interrupted_save: bool,
}

impl Recovery {
    /// The project whose edits wait, as its files hold it.
    pub fn project(&self) -> &Project {
        &self.session.project
    }

    /// Whether the user may drop the pending edits and keep the files.
    pub fn can_discard(&self) -> bool {
        !self.interrupted_save
    }

    /// The revision after which the project will not hold what the last
    /// session did, when the answer leaves something out: dropping the edits
    /// leaves out all of them, and restoring those after a broken line of
    /// the journal.
    pub fn leaves_out_after(&self, restore: bool) -> Option<u64> {
        let saved = self.session.saved_revision;
        if !restore {
            return Some(saved);
        }
        self.damage.as_ref()?;
        Some(self.pending.last().map_or(saved, |entry| entry.revision))
    }

    /// Replay the pending edits over the files and save the result.
    pub fn restore(self) -> Result<Opened, Error> {
        let mut session = self.session;
        let mut state = self.state;
        let mut revision = session.saved_revision;
        for entry in &self.pending {
            state.apply(&entry.change).map_err(|e| Error::Invalid {
                path: session.journal.path.clone(),
                message: format!("revision {}: {e}", entry.revision),
            })?;
            revision = revision.max(entry.revision);
        }
        let transactions = Transactions::new(state, revision);
        session.save(&transactions)?;
        Ok(Opened {
            session,
            transactions,
        })
    }

    /// Drop the pending edits and keep the files as they are. Refused
    /// after an interrupted save, when the files are not whole.
    pub fn discard(self) -> Result<Opened, Error> {
        if !self.can_discard() {
            return Err(Error::Invalid {
                path: self.session.journal.path.clone(),
                message: "the last autosave was cut off, so the files are not whole; \
                          restore the edits instead"
                    .into(),
            });
        }
        let mut session = self.session;
        session.journal.clear()?;
        // Revisions go on from the highest one seen, so none is used twice.
        let revision = self
            .pending
            .iter()
            .map(|e| e.revision)
            .max()
            .unwrap_or(session.saved_revision)
            .max(session.saved_revision);
        write_saved(session.project.root(), revision, None)?;
        session.saved_revision = revision;
        Ok(Opened {
            session,
            transactions: Transactions::new(self.state, revision),
        })
    }
}

impl Session {
    /// Open a project: take its lock before anything is read or written,
    /// then read its files and its journal.
    pub fn open(root: &Path) -> Result<Opening, Error> {
        if !root.join(layout::PROJECT).is_file() {
            return Err(Error::NotAProject {
                path: root.to_path_buf(),
            });
        }
        let acw = root.join(layout::ACW);
        fs::create_dir_all(&acw).map_err(io(&acw))?;
        let lock_path = acw.join(LOCK);
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock_path)
            .map_err(io(&lock_path))?;
        let lock = match Locked::unless_held(lock) {
            Ok(lock) => lock,
            Err(fs::TryLockError::WouldBlock) => {
                return Err(Error::Locked {
                    path: root.to_path_buf(),
                });
            }
            Err(fs::TryLockError::Error(e)) => return Err(io(&lock_path)(e)),
        };
        // Migrations and their backups run under the lock.
        let project = Project::open(root)?;
        let saved = read_saved(root)?;
        let journal = FileJournal::new(root);
        let (entries, damage) = journal.read()?;
        let pending: Vec<JournalEntry> = entries
            .into_iter()
            .filter(|e| e.revision > saved.saved_revision)
            .collect();
        let state = load_state(&project)?;
        let interrupted_save = saved.saving_revision.is_some();
        let session = Self {
            project,
            journal,
            saved_revision: saved.saved_revision,
            _lock: lock,
        };
        if pending.is_empty() && damage.is_none() && !interrupted_save {
            return Ok(Opening::Ready(Box::new(Opened {
                transactions: Transactions::new(state, session.saved_revision),
                session,
            })));
        }
        Ok(Opening::Recover(Box::new(Recovery {
            session,
            state,
            pending,
            damage,
            interrupted_save,
        })))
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
    /// empty the journal.
    pub fn autosave(&mut self, transactions: &Transactions) -> Result<(), Error> {
        if !self.unsaved(transactions) {
            return Ok(());
        }
        self.save(transactions)
    }

    /// A crash at any point loses nothing. The marker written first says a
    /// save is under way, so a cut-off save is restored, never discarded;
    /// until the journal is emptied, its entries are there to replay.
    fn save(&mut self, transactions: &Transactions) -> Result<(), Error> {
        let root = self.project.root().to_path_buf();
        write_saved(&root, self.saved_revision, Some(transactions.revision()))?;
        save_state(&mut self.project, transactions.state())?;
        write_saved(&root, transactions.revision(), None)?;
        self.saved_revision = transactions.revision();
        self.journal.clear()
    }
}

fn read_saved(root: &Path) -> Result<Saved, Error> {
    let path = root.join(layout::ACW).join(SESSION);
    if !path.is_file() {
        return Ok(Saved {
            schema_version: SCHEMA_VERSION,
            ..Saved::default()
        });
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
    Ok(saved)
}

fn write_saved(root: &Path, revision: u64, saving: Option<u64>) -> Result<(), Error> {
    let path = root.join(layout::ACW).join(SESSION);
    let saved = Saved {
        schema_version: SCHEMA_VERSION,
        saved_revision: revision,
        saving_revision: saving,
    };
    let text = crate::files::to_json(&path, &saved)?;
    write_atomic(&path, &text)
}

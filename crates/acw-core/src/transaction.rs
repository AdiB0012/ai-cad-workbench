//! Transactions, the staged workspace, and undo and redo (F-105, F-205,
//! F-214; AD-16; architecture, "Data and storage").
//!
//! - **One writer.** The core changes its state only here. Every command
//!   says which revision it was based on; one based on an older revision is
//!   refused as stale.
//! - **One staged workspace.** An AI turn, a script or an MCP session edits
//!   a staged copy on top of the committed state. A savepoint before each
//!   tool call lets recovery step back one call instead of the whole turn
//!   (F-214). Accept commits what the workspace came to as one transaction
//!   and one undo step; reject drops it. A run of the assistant is accepted
//!   stage by stage, each as an undo step of its own (F-215).
//! - **Hand edits wait.** While a workspace is open, a hand edit, undo and
//!   redo are refused: a commit underneath would change what the preview
//!   showed.
//! - **Write ahead.** Every commit, undo and redo goes to the [`Journal`]
//!   before it is applied. If the journal refuses, nothing changes.
//! - **Undo is a transaction.** It applies the inverse of the last step,
//!   gets a revision of its own and lands in the journal; redo the same.

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::prints;
use crate::state::{ChangeSet, ProjectState};
use crate::variants::Variants;

/// Where a change came from. Hand edits, AI turns, scripts, MCP clients and
/// recovery share one undo history (AC-05).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Hand,
    AiTurn,
    Script,
    McpClient,
    /// A fix chosen in guided recovery (F-214).
    Recovery,
}

/// What a journal entry records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Commit,
    Undo,
    Redo,
}

/// One transaction as the journal stores it: replaying the entries in
/// order over the last saved files gives the state back (NF-08).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JournalEntry {
    /// The revision this entry makes.
    pub revision: u64,
    pub kind: Kind,
    pub source: Source,
    pub label: String,
    pub change: ChangeSet,
}

/// The write-ahead log. The file journal in `.acw/journal/` appends and
/// syncs the entries before it returns (F-115). It takes all of them or none:
/// one Accept can make several steps (F-215).
pub trait Journal {
    fn append(&mut self, entries: &[JournalEntry]) -> Result<(), String>;
}

/// A journal that keeps nothing, for a session without a project folder.
pub struct NoJournal;

impl Journal for NoJournal {
    fn append(&mut self, _entries: &[JournalEntry]) -> Result<(), String> {
        Ok(())
    }
}

/// One step in the undo history.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub source: Source,
    pub label: String,
    /// What the step did.
    pub forward: ChangeSet,
    /// What undoes it.
    pub inverse: ChangeSet,
}

/// A point in the workspace to step back to. It names the workspace and
/// the last edit before it, so a savepoint from another workspace, or one
/// whose edits a rollback has dropped, is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Savepoint {
    workspace: u64,
    edits: usize,
    /// The stamp of the last edit before the savepoint; 0 for none.
    last: u64,
}

/// The staged workspace: a copy of the committed state with the edits made
/// so far, each with a stamp no other edit has.
#[derive(Debug, Clone)]
struct Workspace {
    id: u64,
    source: Source,
    base: u64,
    edits: Vec<(u64, ChangeSet)>,
    state: ProjectState,
}

/// The core's state and its history.
#[derive(Debug, Clone, Default)]
pub struct Transactions {
    state: ProjectState,
    revision: u64,
    undo: Vec<Step>,
    redo: Vec<Step>,
    workspace: Option<Workspace>,
    /// Hands out workspace ids and edit stamps; never reused.
    counter: u64,
    /// Whether an undo or a redo led to the state, and no edit since.
    replayed: bool,
}

impl Transactions {
    /// Start from a loaded project at a revision.
    pub fn new(state: ProjectState, revision: u64) -> Self {
        Self {
            state,
            revision,
            ..Self::default()
        }
    }

    /// The committed state.
    pub fn state(&self) -> &ProjectState {
        &self.state
    }

    /// What the user sees: the workspace while one is open, so a preview
    /// shows the staged edits.
    pub fn view(&self) -> &ProjectState {
        self.workspace.as_ref().map_or(&self.state, |w| &w.state)
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Whether an undo or a redo led to the committed state. An edit, also one
    /// that comes to the same values, is new.
    pub fn is_replayed(&self) -> bool {
        self.replayed
    }

    /// Every set of variants an undo or a redo would bring back. A version
    /// one of them is in cannot go yet (F-114).
    pub fn variants_in_reach(&self) -> impl Iterator<Item = &Variants> {
        let back = self.undo.iter().filter_map(|s| s.inverse.variants.as_ref());
        back.chain(self.redo.iter().filter_map(|s| s.forward.variants.as_ref()))
    }

    /// The labels of the steps undo would take back, newest first.
    pub fn undo_labels(&self) -> impl Iterator<Item = &str> {
        self.undo.iter().rev().map(|s| s.label.as_str())
    }

    pub fn redo_labels(&self) -> impl Iterator<Item = &str> {
        self.redo.iter().rev().map(|s| s.label.as_str())
    }

    /// True while an AI turn, script or MCP session has a workspace open.
    pub fn is_staging(&self) -> bool {
        self.workspace.is_some()
    }

    fn check_base(&self, based_on: u64) -> Result<(), Error> {
        if based_on == self.revision {
            Ok(())
        } else {
            Err(Error::Stale {
                based_on,
                current: self.revision,
            })
        }
    }

    fn not_staging(&self) -> Result<(), Error> {
        match &self.workspace {
            Some(w) => Err(Error::Busy { source: w.source }),
            None => Ok(()),
        }
    }

    /// Whether a hand edit based on `based_on` could commit now: no
    /// workspace is open and the model is still at that revision. A preview
    /// of a hand edit asks this first, so it shows what the commit would do.
    pub fn can_edit(&self, based_on: u64) -> Result<(), Error> {
        self.not_staging()?;
        self.check_base(based_on)
    }

    /// Open the staged workspace for an AI turn, a script or an MCP session,
    /// on top of revision `based_on`.
    pub fn begin(&mut self, source: Source, based_on: u64) -> Result<(), Error> {
        self.not_staging()?;
        self.check_base(based_on)?;
        self.counter += 1;
        self.workspace = Some(Workspace {
            id: self.counter,
            source,
            base: based_on,
            edits: Vec::new(),
            state: self.state.clone(),
        });
        Ok(())
    }

    /// Apply one tool call's change set to the workspace. A refused change
    /// leaves the workspace as it was.
    pub fn stage(&mut self, change: ChangeSet) -> Result<(), Error> {
        let workspace = self.workspace.as_mut().ok_or(Error::NoWorkspace)?;
        workspace.state.apply(&change)?;
        self.counter += 1;
        workspace.edits.push((self.counter, change));
        Ok(())
    }

    /// The point to step back to before the next tool call (F-214).
    pub fn savepoint(&self) -> Result<Savepoint, Error> {
        let workspace = self.workspace.as_ref().ok_or(Error::NoWorkspace)?;
        Ok(Savepoint {
            workspace: workspace.id,
            edits: workspace.edits.len(),
            last: workspace.edits.last().map_or(0, |(stamp, _)| *stamp),
        })
    }

    /// Step the workspace back to a savepoint: the edits made after it are
    /// dropped, the ones before it kept. A savepoint from another workspace,
    /// or one past a rollback that dropped its edits, is refused.
    pub fn rollback_to(&mut self, savepoint: Savepoint) -> Result<(), Error> {
        let state = self.staged_at(savepoint)?;
        let workspace = self.workspace.as_mut().ok_or(Error::NoWorkspace)?;
        workspace.edits.truncate(savepoint.edits);
        workspace.state = state;
        Ok(())
    }

    /// The workspace as it stood at a savepoint, which the same rules hold
    /// for as for [`Transactions::rollback_to`].
    pub fn staged_at(&self, savepoint: Savepoint) -> Result<ProjectState, Error> {
        let workspace = self.workspace.as_ref().ok_or(Error::NoWorkspace)?;
        let last = match savepoint.edits {
            0 => Some(0),
            n => workspace.edits.get(n - 1).map(|(stamp, _)| *stamp),
        };
        if savepoint.workspace != workspace.id || last != Some(savepoint.last) {
            return Err(Error::UnknownSavepoint);
        }
        let mut state = self.state.clone();
        for (_, edit) in &workspace.edits[..savepoint.edits] {
            // These edits applied before, to the same state.
            state.apply(edit)?;
        }
        Ok(state)
    }

    /// Accept the workspace: what its edits came to is committed as one
    /// transaction and one undo step. A workspace that changed nothing
    /// commits nothing and returns None.
    pub fn accept(&mut self, label: &str, journal: &mut dyn Journal) -> Result<Option<u64>, Error> {
        let workspace = self.workspace.as_ref().ok_or(Error::NoWorkspace)?;
        // The workspace held the only write access, so the base still
        // holds; checked all the same.
        self.check_base(workspace.base)?;
        let change = self.state.diff(&workspace.state);
        let source = workspace.source;
        if change.is_empty() {
            self.workspace = None;
            return Ok(None);
        }
        let revision = self.commit(source, label, change, journal)?;
        self.workspace = None;
        Ok(Some(revision))
    }

    /// Accept some of the workspace: each of `steps`, a label and what it
    /// changes, is committed in order as an undo step of its own, and the
    /// rest of the workspace is dropped (F-215). All of them reach the
    /// journal or none, and a refusal leaves the workspace as it was. A step
    /// that changes nothing commits nothing and answers None.
    pub fn accept_steps(
        &mut self,
        steps: &[(String, ChangeSet)],
        journal: &mut dyn Journal,
    ) -> Result<Vec<Option<u64>>, Error> {
        let workspace = self.workspace.as_ref().ok_or(Error::NoWorkspace)?;
        self.check_base(workspace.base)?;
        let source = workspace.source;
        let mut state = self.state.clone();
        let mut revision = self.revision;
        let mut revisions = Vec::new();
        let mut entries = Vec::new();
        let mut undo = Vec::new();
        for (label, change) in steps {
            let mut after = state.clone();
            after.apply(change)?;
            let net = state.diff(&after);
            if net.is_empty() {
                revisions.push(None);
                continue;
            }
            let (step, after) = committed(&state, source, label, net)?;
            state = after;
            revision += 1;
            revisions.push(Some(revision));
            entries.push(entry_of(&step, revision));
            undo.push(step);
        }
        if !entries.is_empty() {
            journal
                .append(&entries)
                .map_err(|message| Error::Journal { message })?;
            self.state = state;
            self.revision = revision;
            self.undo.extend(undo);
            self.redo.clear();
            self.replayed = false;
        }
        self.workspace = None;
        Ok(revisions)
    }

    /// Drop the workspace and everything staged in it.
    pub fn reject(&mut self) -> Result<(), Error> {
        self.workspace.take().map(|_| ()).ok_or(Error::NoWorkspace)
    }

    /// A hand edit: committed at once as one undo step. The user's own
    /// click is the approval (F-902). Refused while a workspace is open.
    pub fn edit(
        &mut self,
        source: Source,
        label: &str,
        change: ChangeSet,
        based_on: u64,
        journal: &mut dyn Journal,
    ) -> Result<Option<u64>, Error> {
        self.can_edit(based_on)?;
        let mut after = self.state.clone();
        after.apply(&change)?;
        let net = self.state.diff(&after);
        if net.is_empty() {
            return Ok(None);
        }
        self.commit(source, label, net, journal).map(Some)
    }

    /// Journal, apply, push the undo step, clear redo.
    fn commit(
        &mut self,
        source: Source,
        label: &str,
        change: ChangeSet,
        journal: &mut dyn Journal,
    ) -> Result<u64, Error> {
        let (step, after) = committed(&self.state, source, label, change)?;
        let revision = self.revision + 1;
        journal
            .append(&[entry_of(&step, revision)])
            .map_err(|message| Error::Journal { message })?;
        self.state = after;
        self.revision = revision;
        self.undo.push(step);
        self.redo.clear();
        self.replayed = false;
        Ok(revision)
    }

    /// Take back the last step. It is a transaction of its own: it gets a
    /// revision and goes to the journal, under the source that asked for
    /// it. Like every command it names the revision it was based on.
    pub fn undo(
        &mut self,
        by: Source,
        based_on: u64,
        journal: &mut dyn Journal,
    ) -> Result<u64, Error> {
        self.not_staging()?;
        self.check_base(based_on)?;
        let step = self.undo.last().ok_or(Error::NothingToUndo)?;
        let revision = self.replay(
            Kind::Undo,
            by,
            &step.label.clone(),
            &step.inverse.clone(),
            journal,
        )?;
        if let Some(step) = self.undo.pop() {
            self.redo.push(step);
        }
        Ok(revision)
    }

    /// Make the last undone step again.
    pub fn redo(
        &mut self,
        by: Source,
        based_on: u64,
        journal: &mut dyn Journal,
    ) -> Result<u64, Error> {
        self.not_staging()?;
        self.check_base(based_on)?;
        let step = self.redo.last().ok_or(Error::NothingToRedo)?;
        let revision = self.replay(
            Kind::Redo,
            by,
            &step.label.clone(),
            &step.forward.clone(),
            journal,
        )?;
        if let Some(step) = self.redo.pop() {
            self.undo.push(step);
        }
        Ok(revision)
    }

    fn replay(
        &mut self,
        kind: Kind,
        source: Source,
        label: &str,
        change: &ChangeSet,
        journal: &mut dyn Journal,
    ) -> Result<u64, Error> {
        let mut after = self.state.clone();
        after.apply(change)?;
        let revision = self.revision + 1;
        journal
            .append(&[JournalEntry {
                revision,
                kind,
                source,
                label: label.to_string(),
                change: change.clone(),
            }])
            .map_err(|message| Error::Journal { message })?;
        self.state = after;
        self.revision = revision;
        self.replayed = true;
        Ok(revision)
    }
}

/// The undo step that committing `change` over `state` makes, and the state
/// it leads to. A print record whose part the change takes away from the
/// printed version keeps the label, as part of the same step (F-905).
fn committed(
    state: &ProjectState,
    source: Source,
    label: &str,
    change: ChangeSet,
) -> Result<(Step, ProjectState), Error> {
    let mut after = state.clone();
    let mut inverse = after.apply(&change)?;
    let causes = prints::causes(state, &after, label);
    let forward = if causes.is_empty() {
        change
    } else {
        let change = change.then(&causes);
        after = state.clone();
        inverse = after.apply(&change)?;
        change
    };
    let step = Step {
        source,
        label: label.to_string(),
        forward,
        inverse,
    };
    Ok((step, after))
}

/// The journal's entry for a commit of `step` that makes `revision`.
fn entry_of(step: &Step, revision: u64) -> JournalEntry {
    JournalEntry {
        revision,
        kind: Kind::Commit,
        source: step.source,
        label: step.label.clone(),
        change: step.forward.clone(),
    }
}

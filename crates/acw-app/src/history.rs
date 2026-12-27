//! The History tab's timeline (F-213, AC-05; architecture, "Timeline"): the
//! open project's [`Timeline`], shared by the action log that feeds it, the
//! thread that reads the earlier sessions, and the window's command.
//!
//! It is not a slice of the state: ten thousand entries would travel with
//! every change. The `history` slice carries the timeline's stamp, and the
//! window asks for what changed since the one it knows. The answer never
//! waits for the workbench, which an edit or a build holds for as long as a
//! rebuild takes (NF-05).
//!
//! `explain_value` asks the same timeline who set a value, and when (F-208).

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use acw_core::prints::PrintRecord;
use acw_tools::timeline::{KeptVersion, Page};
use acw_tools::{Asked, Past, SetBy, Story, Timeline};

/// The timeline of the open project; an empty one while none is open.
#[derive(Clone, Default)]
pub struct SharedTimeline(Arc<Mutex<Timeline>>);

impl SharedTimeline {
    pub fn lock(&self) -> MutexGuard<'_, Timeline> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What changed since the window's stamp, or all of it.
    pub fn page(&self, since: Option<u64>) -> Page {
        self.lock().page(since)
    }
}

impl Story for SharedTimeline {
    /// The log files are read once the timeline is free again: a line that
    /// comes meanwhile, or the window's list, does not wait for them.
    fn set_by(&self, asked: &Asked<'_>) -> Option<SetBy> {
        let trace = self.lock().trace(asked);
        trace.find(asked)
    }
}

/// The earlier sessions of a project just opened, still to be read.
pub struct Unread {
    /// The project's folder.
    pub project: PathBuf,
    /// The log of the open session.
    pub open: PathBuf,
    /// The print records the project held when it was opened.
    pub prints: Vec<PrintRecord>,
    /// The versions the user kept in earlier sessions (F-114).
    pub versions: Vec<KeptVersion>,
    pub timeline: SharedTimeline,
    /// Where the project's stamps start, which says whether the timeline is
    /// still this project's.
    pub from: u64,
}

impl Unread {
    /// Whether there is nothing to read, as in a new project.
    pub fn is_empty(&self) -> bool {
        self.prints.is_empty()
            && self.versions.is_empty()
            && !Past::is_there(&self.project, &self.open)
    }

    /// Reads them, which takes as long as the logs are, and puts them into
    /// the timeline. Says whether they went in: another project may have
    /// been opened meanwhile.
    pub fn read(self) -> bool {
        let past = Past::read(&self.project, &self.open, &self.prints, self.versions);
        let mut timeline = self.timeline.lock();
        let same = timeline.from() == self.from && timeline.is_reading();
        if same {
            timeline.add_past(past);
        }
        same
    }
}

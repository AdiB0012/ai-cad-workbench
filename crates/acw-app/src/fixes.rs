//! Guided recovery in the window (F-214, UC-11; architecture, "Guided
//! recovery"): what failed and where, the fixes the core found, and the one
//! the user looks at.
//!
//! The core finds the fixes ([`acw_tools::recovery`]). The workbench runs
//! the search in the background, one step per command, and opens a fix the
//! user picks as a preview in the staged workspace. The model stays in its
//! last good state until the user accepts one.

use acw_tools::{ChangeFate, Fix, FixAction, FixCall, Search, ToolError};
use serde::Serialize;

/// The failure the window shows, with its search.
pub(crate) struct Failed {
    search: Search,
    /// The refused hand edit, as the history would have named it. `None`
    /// for a part that did not rebuild when its project opened.
    change: Option<String>,
    /// The model's revision it is about.
    revision: u64,
    /// The fix whose preview the staged workspace holds.
    previewing: Option<usize>,
}

/// The `fixes` slice.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FixesView {
    /// What failed, and where.
    pub error: ToolError,
    /// The hand edit that was not made, as the history would have named
    /// it. `None` for a part that did not rebuild when its project opened:
    /// the model has no last good state then.
    pub change: Option<String>,
    /// The fixes found so far, three at most.
    pub fixes: Vec<FixView>,
    /// Whether the core still looks for more.
    pub searching: bool,
    /// The fix whose preview the viewport shows, by its place in `fixes`.
    pub previewing: Option<usize>,
}

/// One fix, as data: the window words it in the user's language (NF-19).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FixView {
    #[serde(flatten)]
    pub action: FixAction,
    /// What becomes of the refused edit; `None` without one.
    pub change: Option<ChangeFate>,
}

impl Failed {
    pub(crate) fn new(search: Search, change: Option<String>, revision: u64) -> Self {
        Self {
            search,
            change,
            revision,
            previewing: None,
        }
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn search(&mut self) -> &mut Search {
        &mut self.search
    }

    pub(crate) fn is_searching(&self) -> bool {
        self.search.is_searching()
    }

    /// The calls that make the fix at `index`, if there is one.
    pub(crate) fn calls(&self, index: usize) -> Option<Vec<FixCall>> {
        self.search
            .fixes()
            .into_iter()
            .nth(index)
            .map(|fix| fix.calls)
    }

    pub(crate) fn previewing(&self) -> Option<usize> {
        self.previewing
    }

    pub(crate) fn preview(&mut self, index: Option<usize>) {
        self.previewing = index;
    }

    pub(crate) fn view(&self) -> FixesView {
        FixesView {
            error: self.search.error().clone(),
            change: self.change.clone(),
            fixes: self.search.fixes().into_iter().map(FixView::from).collect(),
            searching: self.is_searching(),
            previewing: self.previewing,
        }
    }
}

impl From<Fix> for FixView {
    fn from(fix: Fix) -> Self {
        Self {
            action: fix.action,
            change: fix.change,
        }
    }
}

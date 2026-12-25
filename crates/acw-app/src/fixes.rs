//! Fixes in the window: what is wrong and where, the fixes the core found,
//! and the one the user looks at. For a change or a part that does not
//! rebuild this is guided recovery (F-214, UC-11; architecture, "Guided
//! recovery"); for what a print check finds, F-505 (architecture, "Fixes for
//! print findings").
//!
//! The core finds the fixes ([`acw_tools::recovery`],
//! [`acw_tools::print_fixes`]). The workbench runs the search in the
//! background, one step per command, and opens a fix the user picks as a
//! preview in the staged workspace. The model stays as it is until the user
//! accepts one.

use acw_checks::CheckResult;
use acw_tools::{ChangeFate, CommandPath, FindingSearch, Fix, FixAction, FixCall, Search};
use serde::Serialize;

use crate::refusal::Refusal;

/// What the fixes are for.
enum For {
    /// A refused hand edit, or a part that did not rebuild when its project
    /// opened (F-214).
    Failure(Box<Search>),
    /// What a print check finds (F-505).
    Finding(Box<FindingSearch>),
}

/// The failure or the finding the window shows, with its search.
pub(crate) struct Failed {
    search: For,
    /// The refused hand edit, as the history would have named it. `None`
    /// without one.
    change: Option<String>,
    /// The model's revision it is about.
    revision: u64,
    /// The fix whose preview the staged workspace holds.
    previewing: Option<usize>,
    /// When the user asked for the fixes of a finding, until the first of
    /// them shows: "Fix…" and "Apply" are then all it takes.
    opening: Option<String>,
    /// Why the preview of the first fix did not come, in the core's words.
    unopened: Option<String>,
}

/// The `fixes` slice.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FixesView {
    /// What failed, and where. `None` for a finding.
    pub error: Option<Refusal>,
    /// The finding of a print check (F-505). `None` for a failure.
    pub finding: Option<FindingView>,
    /// The hand edit that was not made, as the history would have named
    /// it. `None` for a finding, and for a part that did not rebuild when its
    /// project opened: the model has no last good state then.
    pub change: Option<String>,
    /// The fixes found so far, three at most.
    pub fixes: Vec<FixView>,
    /// Whether the core still looks for more.
    pub searching: bool,
    /// Why not every fix of a finding was tried or shown, in the core's
    /// words: the geometry worker crashed, or took too long.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped: Option<String>,
    /// The fix whose preview the viewport shows, by its place in `fixes`.
    pub previewing: Option<usize>,
}

/// What a print check found at a part.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FindingView {
    pub part: String,
    pub result: CheckResult,
}

/// One fix, as data: the window words it in the user's language (NF-19).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FixView {
    #[serde(flatten)]
    pub action: FixAction,
    /// What becomes of the refused edit; `None` without one.
    pub change: Option<ChangeFate>,
    /// What the check says after it (F-505); `None` for the fix of a
    /// failure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<CheckResult>,
}

impl Failed {
    /// A change or a part that does not rebuild.
    pub(crate) fn new(search: Search, change: Option<String>, revision: u64) -> Self {
        Self {
            search: For::Failure(Box::new(search)),
            change,
            revision,
            previewing: None,
            opening: None,
            unopened: None,
        }
    }

    /// A finding the user wants fixed since `at`.
    pub(crate) fn finding(search: FindingSearch, revision: u64, at: &str) -> Self {
        Self {
            search: For::Finding(Box::new(search)),
            change: None,
            revision,
            previewing: None,
            opening: Some(at.to_string()),
            unopened: None,
        }
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    /// The next step of the search. The time to preview a finding's first
    /// fix with, once it is there.
    pub(crate) fn step(&mut self, path: &mut CommandPath) -> Option<String> {
        match &mut self.search {
            For::Failure(search) => path.search(search),
            For::Finding(search) => path.search_finding(search),
        };
        if self.fixes().is_empty() {
            return None;
        }
        self.opening.take()
    }

    pub(crate) fn is_searching(&self) -> bool {
        match &self.search {
            For::Failure(search) => search.is_searching(),
            For::Finding(search) => search.is_searching(),
        }
    }

    fn fixes(&self) -> Vec<Fix> {
        match &self.search {
            For::Failure(search) => search.fixes(),
            For::Finding(search) => search.fixes(),
        }
    }

    /// The calls that make the fix at `index`, if there is one.
    pub(crate) fn calls(&self, index: usize) -> Option<Vec<FixCall>> {
        self.fixes().into_iter().nth(index).map(|fix| fix.calls)
    }

    pub(crate) fn previewing(&self) -> Option<usize> {
        self.previewing
    }

    /// The user picked the fix at `index` themselves, or none.
    pub(crate) fn preview(&mut self, index: Option<usize>) {
        self.previewing = index;
        self.opening = None;
        self.unopened = None;
    }

    /// The first fix was to show by itself and did not, for `reason`.
    pub(crate) fn not_opened(&mut self, reason: String) {
        self.unopened = Some(reason);
    }

    pub(crate) fn view(&self) -> FixesView {
        let (error, finding, stopped) = match &self.search {
            For::Failure(search) => (Some(search.error().clone().into()), None, None),
            For::Finding(search) => (
                None,
                Some(FindingView {
                    part: search.part().to_string(),
                    result: search.finding().clone(),
                }),
                search.stopped().map(ToString::to_string),
            ),
        };
        FixesView {
            error,
            finding,
            change: self.change.clone(),
            fixes: self.fixes().into_iter().map(FixView::from).collect(),
            searching: self.is_searching(),
            stopped: stopped.or_else(|| self.unopened.clone()),
            previewing: self.previewing,
        }
    }
}

impl From<Fix> for FixView {
    fn from(fix: Fix) -> Self {
        Self {
            action: fix.action,
            change: fix.change,
            result: fix.result,
        }
    }
}

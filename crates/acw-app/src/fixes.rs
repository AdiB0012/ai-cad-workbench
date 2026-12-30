//! Fixes in the window: what is wrong and where, the fixes the core found,
//! and the one the user looks at. For a change or a part that does not
//! rebuild this is guided recovery (F-214, UC-11; architecture, "Guided
//! recovery"); for what a print check finds, F-505 (architecture, "Fixes for
//! print findings"); for a print that went wrong, F-907 (architecture, "A
//! print that went wrong").
//!
//! The core finds the fixes ([`acw_tools::recovery`],
//! [`acw_tools::print_fixes`], [`acw_tools::print_failure`]). The workbench runs the search in the
//! background, one step per command, and opens a fix the user picks as a
//! preview in the staged workspace. The model stays as it is until the user
//! accepts one.

use std::collections::BTreeSet;

use acw_checks::CheckResult;
use acw_core::ProjectState;
use acw_core::prints::Cause;
use acw_core::rebuild::part_version;
use acw_rules::Source;
use acw_rules::orientation::Axis;
use acw_rules::print_failure::{At, Outside, Remedy};
use acw_tools::optimize::Left;
use acw_tools::print_failure::{Cure, not_the_design};
use acw_tools::{
    ChangeFate, CommandPath, FailureSearch, FindingSearch, Fix, FixAction, FixCall, Search,
};
use serde::Serialize;

use crate::prints::PhotoView;
use crate::refusal::Refusal;

/// What the fixes are for.
enum For {
    /// A refused hand edit, or a part that did not rebuild when its project
    /// opened (F-214).
    Failure(Box<Search>),
    /// What a print check finds (F-505).
    Finding(Box<FindingSearch>),
    /// A print that went wrong (F-907).
    Print(Box<FailureSearch>, OfPrint),
}

/// The failed print a search is for, as its record says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OfPrint {
    pub(crate) record: u64,
    /// When it was recorded.
    pub(crate) at: String,
    pub(crate) note: Option<String>,
    pub(crate) photo: Option<PhotoView>,
    /// The part has changed since.
    pub(crate) changed: bool,
}

impl OfPrint {
    /// The print `record` of `model` with what went wrong, or `None` where
    /// the user did not say. `missing` names the files the folder lacks.
    pub(crate) fn of(
        model: &ProjectState,
        record: u64,
        missing: &BTreeSet<String>,
    ) -> Option<(String, Cause, Self)> {
        let print = model.print(record)?;
        let failure = print.failure.as_ref()?;
        let values = model.params().evaluate();
        let now = part_version(model, &print.part, &values).ok().flatten();
        let of = Self {
            record,
            at: print.at.clone(),
            note: print.note.clone(),
            photo: PhotoView::of(print, missing),
            changed: print.is_outdated(now.as_deref()),
        };
        Some((print.part.clone(), failure.cause, of))
    }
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
    /// The print that went wrong (F-907). `None` for anything else.
    pub print: Option<FailedPrintView>,
    /// The hand edit that was not made, as the history would have named
    /// it. `None` for a finding, and for a part that did not rebuild when its
    /// project opened: the model has no last good state then.
    pub change: Option<String>,
    /// The fixes found so far: three at most, and for a print one of each
    /// kind.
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

/// A print that went wrong, and what is not the design (F-907).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FailedPrintView {
    pub part: String,
    pub record: u64,
    /// When it was recorded, in UTC.
    pub at: String,
    pub cause: Cause,
    pub note: Option<String>,
    pub photo: Option<PhotoView>,
    /// The part has changed since: the changes are tried on the part as it
    /// is now.
    pub changed: bool,
    /// The rules know a change of the design for this at all.
    pub may_be_the_design: bool,
    /// The main load the changes go by, where the failure is about one.
    pub load: Option<LoadView>,
    /// The causes outside the design, the likeliest first.
    pub outside: Vec<OutsideView>,
    /// What the changes leave alone, and why.
    pub left: Vec<Left>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct LoadView {
    pub axis: Axis,
    /// The user named it. Else it is the part's longest side, which takes
    /// the most of the load.
    pub named: bool,
}

/// A cause that no change of the design cures.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OutsideView {
    pub what: Outside,
    /// Where to look: the slicer, the printer or the filament.
    pub at: At,
    pub sources: Vec<Source>,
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
    /// Why it answers the print (F-907); `None` for anything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remedy: Option<Remedy>,
    /// The warning it brings to the part, such as a need for supports.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brings: Option<CheckResult>,
    /// Where the rule was published.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<Source>,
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

    /// A print that went wrong, whose changes the user asked for. None of
    /// them shows by itself: they are different things to do, and which one
    /// is the user's choice.
    pub(crate) fn print(search: FailureSearch, of: OfPrint, revision: u64) -> Self {
        Self {
            search: For::Print(Box::new(search), of),
            change: None,
            revision,
            previewing: None,
            opening: None,
            unopened: None,
        }
    }

    /// The search and its print, once it is done.
    pub(crate) fn of_print(&self) -> Option<(&FailureSearch, &OfPrint)> {
        match &self.search {
            For::Print(search, of) if !search.is_searching() => Some((search, of)),
            _ => None,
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
            For::Print(search, _) => path.search_print_failure(search),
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
            For::Print(search, _) => search.is_searching(),
        }
    }

    fn fixes(&self) -> Vec<Fix> {
        match &self.search {
            For::Failure(search) => search.fixes(),
            For::Finding(search) => search.fixes(),
            For::Print(search, _) => search.cures().iter().map(|c| c.fix.clone()).collect(),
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
        let mut view = FixesView {
            error: None,
            finding: None,
            print: None,
            change: self.change.clone(),
            fixes: self.fixes().into_iter().map(FixView::from).collect(),
            searching: self.is_searching(),
            stopped: None,
            previewing: self.previewing,
        };
        let stopped = match &self.search {
            For::Failure(search) => {
                view.error = Some(search.error().clone().into());
                None
            }
            For::Finding(search) => {
                view.finding = Some(FindingView {
                    part: search.part().to_string(),
                    result: search.finding().clone(),
                });
                search.stopped()
            }
            For::Print(search, of) => {
                view.fixes = search.cures().iter().cloned().map(FixView::from).collect();
                view.print = Some(FailedPrintView::of(search, of));
                search.stopped()
            }
        };
        let stopped = stopped.map(ToString::to_string);
        view.stopped = stopped.or_else(|| self.unopened.clone());
        view
    }
}

impl FailedPrintView {
    fn of(search: &FailureSearch, of: &OfPrint) -> Self {
        let outside = not_the_design(search.cause()).into_iter();
        Self {
            part: search.part().to_string(),
            record: of.record,
            at: of.at.clone(),
            cause: search.cause(),
            note: of.note.clone(),
            photo: of.photo.clone(),
            changed: of.changed,
            may_be_the_design: search.may_be_the_design(),
            load: search.load().map(|load| LoadView {
                axis: load.axis,
                named: load.named,
            }),
            outside: outside
                .map(|one| OutsideView {
                    what: one.what,
                    at: one.at,
                    sources: one.sources,
                })
                .collect(),
            left: search.left().to_vec(),
        }
    }
}

impl From<Cure> for FixView {
    fn from(cure: Cure) -> Self {
        Self {
            remedy: Some(cure.remedy),
            brings: cure.brings,
            sources: cure.sources,
            ..cure.fix.into()
        }
    }
}

impl From<Fix> for FixView {
    fn from(fix: Fix) -> Self {
        Self {
            action: fix.action,
            change: fix.change,
            result: fix.result,
            remedy: None,
            brings: None,
            sources: Vec::new(),
        }
    }
}

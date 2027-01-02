//! The checks slice: each part's print checks against its target, as the
//! issues panel shows them (F-504, F-802, D-10; architecture, "Checks and
//! targets").
//!
//! After each committed change the core reads what the rebuild gate kept,
//! so the slice never waits for the worker. Checks that are not kept wait
//! as `checking`, and the view builder runs them one part per command,
//! after the viewport's meshes (AD-16). A finding never blocks a commit
//! (AD-17).
//!
//! Each row also says how its part lies on the plate and which ways would
//! print best (F-506, [`crate::orientation`]). They are scored after the
//! part's checks, as a command of their own.

use std::collections::{BTreeMap, BTreeSet};

use acw_checks::{Check, CheckResult, NotChecked, Status};
use acw_core::pieces;
use acw_print::Catalog;
use acw_tools::acceptance::Covered;
use acw_tools::geometry::Question;
use acw_tools::{CommandPath, ErrorCode, ToolError};
use serde::Serialize;

use crate::component_note::ComponentNote;
use crate::fit_flag::{FitFlag, WaitingCorrection};
use crate::orientation::OrientationView;
use crate::target::{MadeFor, of_part};
use crate::workbench::Failure;

/// How far a part's checks have come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChecksState {
    /// Every check this version runs has its result, or `error` says why
    /// one has none.
    Checked,
    /// A check waits for the part's rebuild or for the worker.
    Checking,
    /// The part cannot be checked: `error` says why.
    Unchecked,
}

/// A finding the user answered for, and the part still gives (F-900).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AcceptedView {
    pub check: Check,
    /// Why, in the user's words.
    pub reason: Option<String>,
    /// Whether the part prints that way only with support, so the slicer
    /// must have it turned on.
    pub supports: bool,
    /// Whether it is covered since the whole part prints with supports, and
    /// not since the user accepted this warning.
    pub whole_part: bool,
}

impl From<Covered> for AcceptedView {
    fn from(covered: Covered) -> Self {
        Self {
            check: covered.check,
            reason: covered.reason,
            supports: covered.check.held_by_supports(),
            whole_part: covered.whole_part,
        }
    }
}

/// One part's checks.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PartChecksView {
    pub part: String,
    pub state: ChecksState,
    /// What the part is made for, which the checks measure against; `None`
    /// when it is made for no printer yet (F-800).
    pub made_for: Option<MadeFor>,
    /// One result for each check that ran, in the order of the check list.
    pub results: Vec<CheckResult>,
    /// The findings among `results` the user answered for: the warnings they
    /// accepted, and what supports hold when `with_supports`. Their results
    /// stay what they are: the part still prints that way.
    pub accepted: Vec<AcceptedView>,
    /// Whether the user prints the part with supports.
    pub with_supports: bool,
    /// The checks that could not run because the target lacks what they
    /// measure against, such as a line width, each with the reason.
    pub not_checked: Vec<NotChecked>,
    /// The worst of the results' statuses. One the user answered for counts
    /// as a note, since it holds nothing.
    pub worst: Option<Status>,
    /// Why a check has no result. `code` is one of `bought`, `no_target`,
    /// `target_unusable`, `in_pieces`, `not_built`, `rebuild_stopped`, `check_failed`,
    /// `worker_failed` and `orientation_lost`.
    pub error: Option<Failure>,
    /// A note, not a check: the part's fit-table numbers come from a
    /// default table or an older calibration (F-501). It holds no status.
    pub fits: Option<FitFlag>,
    /// Notes too: the features whose correction from a print does not hold
    /// at the size they have now (F-904).
    pub waiting_corrections: Vec<WaitingCorrection>,
    /// Notes too: the bought components in the part whose sizes nobody has
    /// measured, or which the library holds otherwise by now (F-402,
    /// F-414).
    pub components: Vec<ComponentNote>,
    /// How the part lies on the plate, and the ways to lay it down (F-506).
    pub orientation: OrientationView,
}

impl PartChecksView {
    /// Whether the user answered for what `check` finds.
    pub fn accepts(&self, check: Check) -> bool {
        self.accepted.iter().any(|a| a.check == check)
    }
}

/// Which model a part is checked in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Of {
    /// The committed model.
    Saved,
    /// The staged workspace, while its change waits for the user (F-205).
    Staged,
}

/// What one part's worker is asked for now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub of: Of,
    pub part: String,
    pub asks: Asks,
}

/// What the worker says of a part: its checks, or the ways to lay it on the
/// plate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asks {
    Checks,
    Orientation,
}

impl Run {
    /// The question to the worker. `None` when it has nothing to say.
    pub fn question(&self, path: &mut CommandPath) -> Option<Question> {
        match (self.asks, self.of) {
            (Asks::Checks, Of::Saved) => path.checks_question(&self.part, &Check::ALL),
            (Asks::Checks, Of::Staged) => path.staged_checks_question(&self.part, &Check::ALL),
            (Asks::Orientation, _) => path.ways_question(&self.part),
        }
    }
}

/// The checks of each part of the committed model or of the staged one, in
/// the model's order. Only the part `run` names is checked or scored now;
/// the others show what the gate kept, and wait for the rest. The ways a
/// part could lie are scored once it is committed. A part whose rebuild `failed` names, with
/// why, is not checked: like the viewport, the checks do not rebuild a
/// part that crashed the worker until it changes. Each part's flag on
/// default fits comes with it, read against the calibrations of `catalog`
/// (F-501), and so do the notes on its components (F-414).
pub fn view(
    path: &mut CommandPath,
    of: Of,
    failed: &BTreeMap<String, Failure>,
    run: Option<&Run>,
    catalog: &Catalog,
) -> Vec<PartChecksView> {
    let state = match of {
        Of::Saved => path.transactions().state(),
        Of::Staged => path.transactions().view(),
    };
    let now = |part: &str, asks: Asks| {
        run.is_some_and(|run| run.of == of && run.asks == asks && run.part == part)
    };
    let mut flags = crate::fit_flag::flags(state, catalog);
    let mut notes = crate::component_note::notes(state, catalog.components());
    // The pieces of a split part lie on the plate, not itself (F-803).
    let split = state.part_ids().filter(|id| pieces::is_split(state, id));
    let split: BTreeSet<String> = split.map(Into::into).collect();
    let bought = state.part_ids().filter(|id| state.is_bought(id));
    let bought: BTreeSet<String> = bought.map(Into::into).collect();
    let parts: Vec<(String, Option<MadeFor>, OrientationView, _)> = state
        .part_ids()
        .map(|id| {
            let lies = OrientationView::of(state, id);
            let waiting = crate::fit_flag::waiting(state, id);
            let said = (waiting, state.prints_with_supports(id));
            (id.to_string(), of_part(state, id), lies, said)
        })
        .collect();
    parts
        .into_iter()
        .map(|(part, made_for, mut orientation, said)| {
            let (waiting_corrections, with_supports) = said;
            let fits = flags.remove(&part);
            let components = notes.remove(&part).unwrap_or_default();
            let checks = match &made_for {
                _ if bought.contains(&part) => Err(Failure::new(
                    "bought",
                    format!("{part} is bought, so nobody prints it"),
                )),
                Some(_) if split.contains(&part) => Err(Failure::new(
                    "in_pieces",
                    format!("{part} is printed in pieces, and each of them is checked"),
                )),
                None => Err(Failure::new(
                    "no_target",
                    format!("{part} is made for no printer yet"),
                )),
                Some(MadeFor {
                    error: Some(why), ..
                }) => Err(Failure::new("target_unusable", why.clone())),
                Some(_) if failed.contains_key(&part) => Err(failed[&part].clone()),
                Some(_) => {
                    let run = now(&part, Asks::Checks);
                    let checks = match of {
                        Of::Saved => path.part_checks(&part, &Check::ALL, run),
                        Of::Staged => path.staged_part_checks(&part, &Check::ALL, run),
                    };
                    checks.map_err(|err| failure(&err))
                }
            };
            // A part that cannot be checked is not scored either.
            if let (Ok(checked), Of::Saved) = (&checks, of) {
                let run = now(&part, Asks::Orientation);
                orientation.score(path.part_orientations(&part, run), checked);
            }
            match checks {
                Ok(checked) => {
                    let accepted: Vec<Check> = checked.accepted.iter().map(|a| a.check).collect();
                    PartChecksView {
                        state: if checked.waiting.is_empty() {
                            ChecksState::Checked
                        } else {
                            ChecksState::Checking
                        },
                        worst: acw_checks::worst(&checked.checks.results, &accepted),
                        results: checked.checks.results,
                        accepted: checked.accepted.into_iter().map(Into::into).collect(),
                        with_supports,
                        not_checked: checked.checks.not_checked,
                        error: checked.failed.as_ref().map(check_failure),
                        part,
                        made_for,
                        fits,
                        waiting_corrections,
                        components,
                        orientation,
                    }
                }
                Err(error) => PartChecksView {
                    part,
                    state: ChecksState::Unchecked,
                    made_for,
                    results: Vec::new(),
                    accepted: Vec::new(),
                    with_supports,
                    not_checked: Vec::new(),
                    worst: None,
                    error: Some(error),
                    fits,
                    waiting_corrections,
                    components,
                    orientation,
                },
            }
        })
        .collect()
}

/// The first part of `checks` whose checks wait; when none does, the first
/// whose ways to lie on the plate are still to be scored.
pub fn waiting(of: Of, checks: &[PartChecksView]) -> Option<Run> {
    let run = |c: &PartChecksView, asks| Run {
        of,
        part: c.part.clone(),
        asks,
    };
    let checking = checks.iter().find(|c| c.state == ChecksState::Checking);
    let scoring = || checks.iter().find(|c| c.orientation.scoring);
    checking
        .map(|c| run(c, Asks::Checks))
        .or_else(|| scoring().map(|c| run(c, Asks::Orientation)))
}

/// Why a check that ran has no result. A refusal at no feature is about
/// the check, not about a rebuild.
fn check_failure(err: &ToolError) -> Failure {
    // A part nobody gave a shape yet: nothing to check, and nothing broken.
    if err.message == acw_checks::Error::NoBody.to_string() {
        return Failure::new("no_shape", err.message.clone());
    }
    // The part cannot lie on its face, so it was not checked at all (F-506).
    if err.field.as_deref() == Some("orientation") {
        return Failure::new("orientation_lost", err.message.clone());
    }
    if err.code == ErrorCode::InvalidInput && err.feature.is_none() {
        return Failure::new("check_failed", err.message.clone());
    }
    failure(err)
}

/// Why a part cannot be checked, as the window names it.
fn failure(err: &ToolError) -> Failure {
    let code = match err.code {
        ErrorCode::WorkerCrashed | ErrorCode::LimitExceeded => "worker_failed",
        ErrorCode::CheckFailed => "check_failed",
        _ => "not_built",
    };
    Failure::new(code, err.message.clone())
}

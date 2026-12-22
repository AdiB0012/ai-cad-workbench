//! The checks slice: each part's print checks against its target, as the
//! issues panel shows them (F-504, F-802, D-10; architecture, "Checks and
//! targets").
//!
//! After each committed change the core reads what the rebuild gate kept,
//! so the slice never waits for the worker. Checks that are not kept wait
//! as `checking`, and the view builder runs them one part per command,
//! after the viewport's meshes (AD-16). A finding never blocks a commit
//! (AD-17).

use std::collections::BTreeMap;

use acw_checks::{Check, CheckResult, NotChecked, Status};
use acw_print::Catalog;
use acw_tools::{CommandPath, ErrorCode, ToolError};
use serde::Serialize;

use crate::fit_flag::FitFlag;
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
    /// The checks that could not run because the target lacks what they
    /// measure against, such as a line width, each with the reason.
    pub not_checked: Vec<NotChecked>,
    /// The worst of the results' statuses.
    pub worst: Option<Status>,
    /// Why a check has no result. `code` is one of `no_target`,
    /// `target_unusable`, `not_built`, `check_failed` and `worker_failed`.
    pub error: Option<Failure>,
    /// A note, not a check: the part's fit-table numbers come from a
    /// default table or an older calibration (F-501). It holds no status.
    pub fits: Option<FitFlag>,
}

/// The checks of each part of the committed model, in the model's order.
/// Only the part `run` names is checked now; the others show what the gate
/// kept, and wait for the rest. A part whose meshes `failed` names, with
/// why, is not checked: like the viewport, the checks do not rebuild a
/// part that crashed the worker until it changes. Each part's flag on
/// default fits comes with it, read against the calibrations of `catalog`
/// (F-501).
pub fn view(
    path: &mut CommandPath,
    failed: &BTreeMap<String, String>,
    run: Option<&str>,
    catalog: &Catalog,
) -> Vec<PartChecksView> {
    let state = path.transactions().state();
    let mut flags = crate::fit_flag::flags(state, catalog);
    let parts: Vec<(String, Option<MadeFor>)> = state
        .part_ids()
        .map(|id| (id.to_string(), of_part(state, id)))
        .collect();
    parts
        .into_iter()
        .map(|(part, made_for)| {
            let fits = flags.remove(&part);
            let checks = match &made_for {
                None => Err(Failure::new(
                    "no_target",
                    format!("{part} is made for no printer yet"),
                )),
                Some(MadeFor {
                    error: Some(why), ..
                }) => Err(Failure::new("target_unusable", why.clone())),
                Some(_) if failed.contains_key(&part) => {
                    Err(Failure::new("not_built", failed[&part].clone()))
                }
                Some(_) => path
                    .part_checks(&part, &Check::ALL, run == Some(part.as_str()))
                    .map_err(|err| failure(&err)),
            };
            match checks {
                Ok(checked) => PartChecksView {
                    state: if checked.waiting.is_empty() {
                        ChecksState::Checked
                    } else {
                        ChecksState::Checking
                    },
                    worst: acw_checks::worst(&checked.checks.results),
                    results: checked.checks.results,
                    not_checked: checked.checks.not_checked,
                    error: checked.failed.as_ref().map(check_failure),
                    part,
                    made_for,
                    fits,
                },
                Err(error) => PartChecksView {
                    part,
                    state: ChecksState::Unchecked,
                    made_for,
                    results: Vec::new(),
                    not_checked: Vec::new(),
                    worst: None,
                    error: Some(error),
                    fits,
                },
            }
        })
        .collect()
}

/// The first part whose checks wait.
pub fn waiting(checks: &[PartChecksView]) -> Option<&str> {
    checks
        .iter()
        .find(|c| c.state == ChecksState::Checking)
        .map(|c| c.part.as_str())
}

/// Why a check that ran has no result. A refusal at no feature is about
/// the check, such as a part with no body to check, not about a rebuild.
fn check_failure(err: &ToolError) -> Failure {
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

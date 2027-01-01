//! A check of the plan that was wrong, not the part (F-204, AD-18).
//!
//! The model writes the plan's checks before it builds, and it may add up a
//! size wrongly or name a face of another part. A right part then fails
//! Verify, and repairing it would break it. So while it builds, the model
//! may propose another range or another face for a check that fails
//! (`correct_checks`). It never marks its own work as done that way:
//!
//! - The core measures the check as it was and as it would be. A check that
//!   holds needs no correction, and one that would not hold either is no
//!   correction of anything.
//! - The build ends as after any Verify, but without another round of
//!   repairs for that check. The plan's card shows the check as it was, as
//!   it would be, what the core measured and the model's reason.
//! - The user decides. Without their yes the check stays failed.

use acw_tools::tools::correct_checks::CorrectChecksInput;
use acw_tools::tools::submit_plan::Assertion;
use acw_tools::verify::{Check, Status, Verdict};
use serde::{Deserialize, Serialize};

use crate::{Host, Plan, PlanInput};

/// The tool that proposes corrections.
pub(crate) const CORRECT_CHECKS: &str = "correct_checks";

/// A correction of one check of the plan, as it waits on the plan's card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Correction {
    /// The check as it would be; its id is the one it corrects.
    pub check: Assertion,
    /// What was wrong with the plan's own, in the model's words.
    pub reason: String,
    /// What the core measured for `check` on the build.
    pub measured: Check,
    /// The user said yes: this check holds in place of the plan's own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub accepted: bool,
}

impl Correction {
    /// The id of the check it corrects.
    pub fn id(&self) -> &str {
        self.check.id.as_str()
    }

    fn holds(&self) -> bool {
        self.measured.status == Status::Passed
    }
}

impl Plan {
    /// The last Verify with what the user corrected: a check they said yes to
    /// stands as the core measured its correction.
    pub fn result(&self) -> Option<Verdict> {
        let mut verdict = self.verdict.clone()?;
        for check in &mut verdict.checks {
            let yes = self
                .corrections
                .iter()
                .find(|c| c.accepted && c.id() == check.id);
            if let Some(correction) = yes {
                *check = correction.measured.clone();
            }
        }
        Some(verdict)
    }
}

/// The corrections `input` proposes for `plan`, each measured on the build as
/// it is; `standing` waits already. The error says why nothing of the call
/// counts, for the model.
pub(crate) fn propose(
    input: &CorrectChecksInput,
    plan: &PlanInput,
    standing: &[Correction],
    host: &mut impl Host,
) -> Result<Vec<Correction>, String> {
    let mut checks = Vec::new();
    for correction in input.checks.iter() {
        let new = plan.corrected(correction)?;
        if standing.iter().any(|c| c.check == new) {
            return Err(format!(
                "You proposed this for {} already: the user decides on it at the end. Go on with \
                 the build, or end your reply.",
                new.id
            ));
        }
        checks.push(new);
    }
    // The plan's own first, then what they would be.
    let own = checks
        .iter()
        .filter_map(|new| plan.assertions.iter().find(|a| a.id == new.id))
        .cloned();
    let asked: Vec<Assertion> = own.chain(checks.iter().cloned()).collect();
    let mut measured = host.measure(&asked);
    if measured.len() != asked.len() {
        return Err("The checks could not be measured, so nothing was proposed.".into());
    }
    let after = measured.split_off(checks.len());
    for (now, then) in measured.iter().zip(&after) {
        let id = &now.id;
        if now.status != Status::Failed {
            return Err(format!(
                "{id} does not fail on the build as it is: there is nothing to correct."
            ));
        }
        if then.status != Status::Passed {
            return Err(format!(
                "{id} would not hold either: {}. Nothing was proposed. If the build is not \
                 complete, go on with it; else fix the part, or give the check that is right.",
                then.detail.as_deref().unwrap_or("it could not be measured")
            ));
        }
    }
    Ok(input
        .checks
        .iter()
        .zip(checks)
        .zip(after)
        .map(|((asked, check), measured)| Correction {
            check,
            reason: asked.reason.as_str().to_string(),
            measured,
            accepted: false,
        })
        .collect())
}

/// Whether `check` failed and nothing but the user's yes is missing for it:
/// one of `corrected`, the corrections as Verify measured them, holds.
pub(crate) fn waits_for_the_user(check: &Check, corrected: &[Check]) -> bool {
    check.status == Status::Failed
        && corrected
            .iter()
            .any(|c| c.id == check.id && c.status == Status::Passed)
}

/// Leaves in `corrections` those the user can decide on after `verdict`: the
/// plan's own check fails, and the correction holds. A check that a stop left
/// open failed when its correction was proposed, and was not measured since.
pub(crate) fn settle(corrections: &mut Vec<Correction>, verdict: &Verdict) {
    let stays = |c: &Check| matches!(c.status, Status::Failed | Status::Pending);
    corrections.retain(|correction| {
        let mut own = verdict.checks.iter().filter(|c| c.id == correction.id());
        correction.holds() && own.any(stays)
    });
}

/// What the model hears of the user's decisions on `corrections`, once they
/// accepted the change.
pub(crate) fn outcome(corrections: &[Correction]) -> Option<String> {
    let named = |accepted: bool| -> Option<String> {
        let ids: Vec<&str> = corrections
            .iter()
            .filter(|c| c.accepted == accepted)
            .map(Correction::id)
            .collect();
        (!ids.is_empty()).then(|| ids.join(", "))
    };
    let mut said = Vec::new();
    if let Some(ids) = named(true) {
        said.push(format!(
            "The user said yes to your correction of {ids}: it holds now."
        ));
    }
    if let Some(ids) = named(false) {
        said.push(format!(
            "The user did not say yes to your correction of {ids}: it stays failed."
        ));
    }
    (!said.is_empty()).then(|| said.join(" "))
}

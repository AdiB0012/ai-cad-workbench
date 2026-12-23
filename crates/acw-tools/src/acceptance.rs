//! The print warnings the user accepted (F-900, AD-17; Appendix A, 2.27).
//!
//! `accept_warning@1` keeps an accepted warning in the part's graph
//! (Appendix B, section 2): the check, the target and what the check had
//! found, with the user's reason. It is no geometry, so the part's version
//! stays (AD-14), and it is one undo step like any edit. No model may call
//! the tool: a model that accepts a warning would pass its own work
//! (AD-18, `never_ai`).
//!
//! What was accepted never changes by itself. Each time the checks run, the
//! gate asks which of their warnings it still covers
//! ([`acw_checks::acceptance::covers`]), so an edit that makes one worse
//! brings the warning back, and undoing the edit covers it again.

use acw_checks::acceptance::{acceptable, covers};
use acw_checks::{Check, CheckResult, Status};
use acw_core::graph::Accepted;
use acw_core::{ChangeSet, ProjectState};
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::envelope::Outcome;
use crate::error::ToolError;
use crate::geometry::Gate;
use crate::tools::accept_warning::{AcceptWarningInput, AcceptanceMeasure};

/// The graph's field.
const FIELD: &str = "accepted";

/// A warning the user accepted that a part's checks give now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Covered {
    pub check: Check,
    pub reason: Option<String>,
}

/// What the user accepted on `part` of `model`. An entry that does not
/// read covers nothing, so it is left out.
fn of(model: &ProjectState, part: &str) -> Vec<Accepted> {
    model
        .part(part)
        .and_then(|graph| graph.get(FIELD))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| Accepted::deserialize(entry).ok())
        .collect()
}

/// The warnings the user accepted on one part for one target.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Warnings(Vec<(CheckResult, Option<String>)>);

impl Warnings {
    pub(crate) fn of(model: &ProjectState, part: &str, target: &str) -> Self {
        let entries = of(model, part).into_iter();
        Self(
            entries
                .filter(|entry| entry.target == target)
                .filter_map(|entry| Some((found(&entry)?, entry.reason)))
                .collect(),
        )
    }

    /// Those among `results` that are accepted, in their order.
    pub(crate) fn covered(&self, results: &[CheckResult]) -> Vec<Covered> {
        let covered = |now: &CheckResult| {
            let (_, reason) = self.0.iter().find(|(seen, _)| covers(seen, now))?;
            Some(Covered {
                check: now.check,
                reason: reason.clone(),
            })
        };
        results.iter().filter_map(covered).collect()
    }

    /// The checks whose accepted warning says to print with supports.
    pub(crate) fn supported(&self) -> Vec<Check> {
        let checks = self.0.iter().map(|(seen, _)| seen.check);
        checks.filter(|check| check.needs_support()).collect()
    }
}

/// The check and the status an entry's `found` leaves out: the entry names
/// the check, and only a warning is accepted.
const IMPLIED: [&str; 2] = ["check", "status"];

/// The finding an entry holds, as the check gave it.
fn found(entry: &Accepted) -> Option<CheckResult> {
    let mut fields = entry.found.clone();
    let [check, status] = IMPLIED;
    fields.insert(check.into(), Value::String(entry.check.clone()));
    fields.insert(status.into(), serde_json::to_value(Status::Warn).ok()?);
    serde_json::from_value(Value::Object(fields)).ok()
}

/// What an entry keeps of `result`.
fn kept(result: &CheckResult) -> Map<String, Value> {
    let mut fields = match serde_json::to_value(result) {
        Ok(Value::Object(fields)) => fields,
        _ => Map::new(),
    };
    fields.retain(|key, _| !IMPLIED.contains(&key.as_str()));
    fields
}

/// `accept_warning@1` on `model`, the committed model the user sees. The
/// check runs on `gate` if its result is not kept, so what is accepted is
/// what the part measures now.
pub(crate) fn accept_warning(
    gate: &mut Gate,
    model: &ProjectState,
    input: &AcceptWarningInput,
) -> Result<Outcome, ToolError> {
    let (part, check) = (input.part.as_str(), input.check);
    let refused = |message: String| ToolError::invalid("check", message).in_part(part);
    let mut graph = model
        .part(part)
        .cloned()
        .ok_or_else(|| ToolError::invalid("part", format!("there is no part {part:?}")))?;
    let (target, _) = Gate::target_of(model, part)?;
    let mut entries = of(model, part);
    let before = entries.len();
    // One entry for each check and target: a new one takes the old one's
    // place.
    entries.retain(|entry| !(entry.check == check.name() && entry.target == target));
    let finding = if input.withdraws() {
        if entries.len() == before {
            return Err(refused(format!(
                "no {check} warning of {part} is accepted for its target, so there is nothing \
                 to take back"
            )));
        }
        None
    } else {
        let result = finding_of(gate, model, part, check)?;
        entries.push(Accepted {
            check: check.name().to_string(),
            target: target.clone(),
            reason: input.reason.as_ref().map(|r| r.as_str().to_string()),
            found: kept(&result),
        });
        Some(result)
    };
    let fields = graph
        .as_object_mut()
        .ok_or_else(|| ToolError::invalid("part", format!("part {part:?} is not a graph")))?;
    if entries.is_empty() {
        // Appendix B leaves the field out when it says nothing.
        fields.remove(FIELD);
    } else {
        let value = serde_json::to_value(&entries)
            .map_err(|e| ToolError::denied(format!("the entry cannot be written: {e}")))?;
        fields.insert(FIELD.into(), value);
    }
    let mut outcome = Outcome::measured(&AcceptanceMeasure {
        check,
        target,
        accepted: finding.is_some(),
        finding,
    });
    outcome.change = serde_json::to_value(ChangeSet::default().set_part(part, graph)).ok();
    outcome.affected = vec![part.to_string()];
    Ok(outcome)
}

/// The warning `check` gives on `part` now, or why there is none to accept.
fn finding_of(
    gate: &mut Gate,
    model: &ProjectState,
    part: &str,
    check: Check,
) -> Result<CheckResult, ToolError> {
    let refused = |why: String| ToolError::invalid("check", why).in_part(part);
    let checked = gate.part_checks(model, part, &[check], true)?;
    if let Some(err) = checked.failed {
        return Err(err);
    }
    if let Some(unknown) = checked.checks.not_checked.first() {
        return Err(refused(format!(
            "the {check} check did not run, so there is no warning to accept: {}",
            unknown.reason
        )));
    }
    let result = checked.checks.results.into_iter().next();
    match result {
        Some(result) if acceptable(&result) => Ok(result),
        Some(result) if result.status == Status::Fail => Err(refused(format!(
            "the {check} check fails: the part does not print as it is, so only a change of the \
             part or its target helps. Only a warning can be accepted"
        ))),
        _ => Err(refused(format!(
            "the {check} check has no warning to accept on {part}"
        ))),
    }
}

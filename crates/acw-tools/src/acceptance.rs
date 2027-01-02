//! The print warnings the user accepted, and the parts they print with
//! supports (F-900, AD-17; Appendix A, 2.28 and 2.57).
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
//!
//! `print_with_supports@1` keeps one word for a whole part: the user prints it
//! with supports. That covers every finding supports hold, whatever it
//! measures ([`Check::held_by_supports`]), also the one failure among them, a
//! place that starts in mid-air. It says how the part is printed and not what
//! somebody looked at, so it holds through later edits and for any target. No
//! model may say it either.

use acw_checks::acceptance::{acceptable, covers};
use acw_checks::{Check, CheckResult, Status};
use acw_core::graph::Accepted;
use acw_core::{ChangeSet, ProjectState, pieces};
use serde_json::{Map, Value, json};

use crate::envelope::Outcome;
use crate::error::ToolError;
use crate::geometry::Gate;
use crate::tools::accept_warning::{AcceptWarningInput, AcceptanceMeasure};
use crate::tools::print_with_supports::{PrintWithSupportsInput, SupportsMeasure};

/// The graph's field.
const FIELD: &str = "accepted";

/// The graph's field for a part that prints with supports.
const SUPPORTS: &str = "supports";

/// A finding of a part's checks that the user has answered for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Covered {
    pub check: Check,
    pub reason: Option<String>,
    /// Whether it is covered since the whole part prints with supports, and
    /// not since somebody accepted this warning.
    pub whole_part: bool,
}

/// What the user accepted on `part` of `model`. An entry that does not
/// read covers nothing, so it is left out.
fn of(model: &ProjectState, part: &str) -> Vec<Accepted> {
    let listed = model.part(part).and_then(|graph| graph.get(FIELD));
    listed.map(Accepted::those_in).unwrap_or_default()
}

/// What an entry of `check` keeps of the part it saw, with this `version`
/// and lying as `lies` says ([`acw_core::rebuild::lies`]). A check of the
/// box alone cannot say whether the outline in it changed, so its word goes
/// for that very part. The others name what they find.
fn outline(check: Check, version: &str, lies: &str) -> Option<String> {
    check
        .reads_the_box()
        .then(|| format!("{version} {lies}").trim_end().to_string())
}

/// A warning the user accepted: what they saw, their reason, and the
/// [`outline`] it was on.
#[derive(Debug, Clone, PartialEq)]
struct Seen {
    found: CheckResult,
    reason: Option<String>,
    outline: Option<String>,
}

/// What the user answered for on one part: the warnings they accepted for one
/// target, and whether they print it with supports.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Warnings {
    seen: Vec<Seen>,
    with_supports: bool,
}

impl Warnings {
    pub(crate) fn of(model: &ProjectState, part: &str, target: &str) -> Self {
        let entries = of(model, part).into_iter();
        Self {
            seen: entries
                .filter(|entry| entry.target == target)
                .filter_map(|entry| {
                    Some(Seen {
                        found: found(&entry)?,
                        reason: entry.reason,
                        outline: entry.outline,
                    })
                })
                .collect(),
            with_supports: model.prints_with_supports(part),
        }
    }

    /// Those among `results` that are covered, in their order: the results
    /// of the part with this `version`, lying as `lies` says. What the user
    /// accepted goes first, since it has their reason.
    pub(crate) fn covered(
        &self,
        results: &[CheckResult],
        version: &str,
        lies: &str,
    ) -> Vec<Covered> {
        let covered = |now: &CheckResult| {
            let outline = outline(now.check, version, lies);
            let mut seen = self.seen.iter();
            let accepted = seen.find(|seen| covers(&seen.found, now) && seen.outline == outline);
            if accepted.is_none() && !self.holds(now) {
                return None;
            }
            Some(Covered {
                check: now.check,
                reason: accepted.and_then(|seen| seen.reason.clone()),
                whole_part: accepted.is_none(),
            })
        };
        results.iter().filter_map(covered).collect()
    }

    /// Whether the supports the part prints with hold what `now` finds.
    fn holds(&self, now: &CheckResult) -> bool {
        self.with_supports
            && now.check.held_by_supports()
            && matches!(now.status, Status::Warn | Status::Fail)
    }

    /// The checks of which a covered finding says to print with supports.
    pub(crate) fn supported(&self) -> Vec<Check> {
        if self.with_supports {
            let all = Check::ALL.into_iter();
            return all.filter(|check| check.held_by_supports()).collect();
        }
        let checks = self.seen.iter().map(|seen| seen.found.check);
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
        let (result, outline) = finding_of(gate, model, part, check)?;
        entries.push(Accepted {
            check: check.name().to_string(),
            target: target.clone(),
            reason: input.reason.as_ref().map(|r| r.as_str().to_string()),
            found: kept(&result),
            outline,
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

/// `print_with_supports@1` on `model`, the committed model the user sees.
pub(crate) fn print_with_supports(
    model: &ProjectState,
    input: &PrintWithSupportsInput,
) -> Result<Outcome, ToolError> {
    let (part, supports) = (input.part.as_str(), input.supports);
    let refused = |field: &str, message: String| ToolError::invalid(field, message).in_part(part);
    let mut graph = model
        .part(part)
        .cloned()
        .ok_or_else(|| ToolError::invalid("part", format!("there is no part {part:?}")))?;
    crate::references::to_print(model, part)?;
    if !crate::references::is_made(model, part) {
        let why = format!("{part} is a component or a model to design around: nobody prints it");
        return Err(refused("part", why));
    }
    if model.prints_with_supports(part) == supports {
        let why = match supports {
            true => format!("{part} prints with supports already"),
            false => format!("nobody said that {part} prints with supports"),
        };
        return Err(refused("supports", why));
    }
    let fields = graph
        .as_object_mut()
        .ok_or_else(|| refused("part", format!("part {part:?} is not a graph")))?;
    // Only what differs from the part it follows needs a word.
    let follows =
        pieces::follows(model, part).is_some_and(|other| model.prints_with_supports(other));
    if supports == follows {
        fields.remove(SUPPORTS);
    } else {
        fields.insert(SUPPORTS.into(), json!(supports));
    }
    let change = ChangeSet::default().set_part(part, graph);
    let mut after = model.clone();
    after
        .apply(&change)
        .map_err(|err| refused("supports", err.to_string()))?;
    let parts: Vec<String> = after
        .part_ids()
        .filter(|id| model.prints_with_supports(id) != after.prints_with_supports(id))
        .map(str::to_string)
        .collect();
    let mut outcome = Outcome::measured(&SupportsMeasure {
        supports,
        parts: parts.clone(),
    });
    outcome.change = serde_json::to_value(&change).ok();
    outcome.affected = parts;
    Ok(outcome)
}

/// The warning `check` gives on `part` now, with the [`outline`] it is on,
/// or why there is none to accept.
fn finding_of(
    gate: &mut Gate,
    model: &ProjectState,
    part: &str,
    check: Check,
) -> Result<(CheckResult, Option<String>), ToolError> {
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
    let outline = outline(check, &checked.checks.version, &checked.lies);
    let result = checked.checks.results.into_iter().next();
    match result {
        Some(result) if acceptable(&result) => Ok((result, outline)),
        Some(result) if result.status == Status::Fail => Err(refused(format!(
            "the {check} check fails: the part does not print as it is, so only a change of the \
             part or its target helps. Only a warning can be accepted{}",
            if check.held_by_supports() {
                ", or the whole part printed with supports"
            } else {
                ""
            }
        ))),
        _ => Err(refused(format!(
            "the {check} check has no warning to accept on {part}"
        ))),
    }
}

//! The print checks on the gate (F-504, D-10; architecture, "Checks and
//! targets").
//!
//! A part is checked against the target it is made for, with the limits
//! that target and the rules engine give (AD-04), and the main load the
//! user named (F-506). Core checks read the
//! rebuild the gate kept; worker checks go to the geometry worker's
//! `check` and are kept by the part's version, how it lies on the plate
//! (F-506) and their limits, so an unchanged part is never checked twice. A
//! crash or a time limit is not kept, as a rebuild's is not: the next ask
//! tries again.

use std::sync::Arc;

use acw_checks::{Check, CheckResult, Kept, Limits, NotChecked, PartChecks};
use acw_core::ProjectState;
use acw_core::rebuild::Build;

use super::aside::Question;
use super::{Gate, Request, Run};
use crate::acceptance::{Covered, Warnings};
use crate::envelope::Outcome as Envelope;
use crate::error::{ErrorCode, ToolError};
use crate::target::made_for;
use crate::tools::check_printability::{CheckPrintabilityInput, Printability};

/// What a part's checks came to.
#[derive(Debug, Clone, PartialEq)]
pub struct PartChecked {
    /// The results there are, with the version and the target.
    pub checks: PartChecks,
    /// How the part lies as it was checked ([`acw_core::rebuild::lies`]).
    pub lies: String,
    /// The findings among them the user answered for: the warnings they
    /// accepted, and what supports hold on a part they print with them (F-900).
    pub accepted: Vec<Covered>,
    /// The checks that have no result yet: their rebuild or their worker
    /// call waits, as the caller asked.
    pub waiting: Vec<Check>,
    /// Why a check that was asked for has no result, such as a worker that
    /// crashed. Without `run`, a crash is reported until the part changes
    /// or [`Gate::retry_checks`] lets go of it, so a caller that runs what
    /// waits does not run it for ever.
    pub failed: Option<ToolError>,
}

/// What a part is measured against: its target, by name, and the finished
/// numbers.
struct Against {
    name: String,
    target: acw_print::Target,
    limits: Limits,
    /// What the user accepted for that target.
    accepted: Warnings,
}

/// A check's failure as the gate keeps it. One that lasts is the part's
/// own and is reported each time; a crash or a time limit is tried again
/// by the next call that runs checks.
#[derive(Debug, Clone)]
pub(crate) struct Failed {
    pub(super) err: ToolError,
    pub(super) lasting: bool,
}

impl Failed {
    pub(super) fn of(err: ToolError) -> Self {
        let lasting = !matches!(
            err.code,
            ErrorCode::WorkerCrashed | ErrorCode::LimitExceeded
        );
        Self { err, lasting }
    }
}

impl Gate {
    /// The checks among `wanted` of `part` in `state`, against the target
    /// the part is made for. With `run`, a rebuild or a worker check that
    /// is not kept is made now; without, it waits. Only checks this version
    /// runs are run, and only those that concern the part: a part whose main
    /// load nobody named has no `sharp_corner`, and one without a text no
    /// `text_size` ([`Limits::concerning`]).
    ///
    /// The error says why the part cannot be checked at all: it does not
    /// exist, its request or its rebuild fails, or it has no target that
    /// can be used.
    pub fn part_checks(
        &mut self,
        state: &ProjectState,
        part: &str,
        wanted: &[Check],
        run: bool,
    ) -> Result<PartChecked, ToolError> {
        let run = if run { Run::All } else { Run::Kept };
        let (checked, _) = self.wanted_checks(state, part, wanted, run)?;
        Ok(checked)
    }

    /// What the check of thin walls says of `part` when each has to be `mm`
    /// thick, or what the material asks where that is more (F-907).
    pub(crate) fn walls(
        &mut self,
        state: &ProjectState,
        part: &str,
        mm: f64,
    ) -> Result<CheckResult, ToolError> {
        let request = self.wanted(state, part)?;
        let mut against = Self::limits_of(state, part)?;
        let least = against.limits.min_wall_mm.clone().unwrap_or(0.0);
        against.limits.min_wall_mm = Ok(mm.max(least));
        let (checked, _) = self.checks_of(part, &request, &against, &[Check::MinWall], Run::All)?;
        if let Some(err) = checked.failed {
            return Err(err);
        }
        checked.checks.results.into_iter().next().ok_or_else(|| {
            ToolError::new(
                ErrorCode::CheckFailed,
                "the check of thin walls gave no answer",
            )
            .in_part(part)
        })
    }

    /// What the worker is to be asked for the checks among `wanted` of
    /// `part` that have no result yet, for a caller that lets go of the
    /// model meanwhile ([`super::Aside`]). A rebuild that is not kept is
    /// made now. `None` when the worker has nothing to say, also of a part
    /// that cannot be checked: [`Gate::part_checks`] says why.
    pub fn checks_question(
        &mut self,
        state: &ProjectState,
        part: &str,
        wanted: &[Check],
    ) -> Option<Question> {
        self.wanted_checks(state, part, wanted, Run::Rebuild)
            .ok()?
            .1
    }

    fn wanted_checks(
        &mut self,
        state: &ProjectState,
        part: &str,
        wanted: &[Check],
        run: Run,
    ) -> Result<(PartChecked, Option<Question>), ToolError> {
        let request = self.wanted(state, part)?;
        let against = Self::limits_of(state, part)?;
        let wanted = against.limits.concerning(&request.request, wanted);
        self.checks_of(part, &request, &against, &wanted, run)
    }

    /// The limits `part` of `state` is measured against.
    pub(crate) fn limits_now(state: &ProjectState, part: &str) -> Result<Limits, ToolError> {
        Self::limits_of(state, part).map(|against| against.limits)
    }

    /// What `part` of `state` is measured against, or why it cannot be.
    fn limits_of(state: &ProjectState, part: &str) -> Result<Against, ToolError> {
        let (name, target) = Self::target_of(state, part)?;
        let load = crate::orientation::of(state, part).and_then(|o| o.load);
        let limits = Limits::of(&target, load, rules(part)?);
        let accepted = Warnings::of(state, part, &name);
        Ok(Against {
            name,
            target,
            limits,
            accepted,
        })
    }

    /// The thinnest wall of `part` that prints on what it is made for, where
    /// that is known (F-504).
    pub(crate) fn least_wall_mm(state: &ProjectState, part: &str) -> Option<f64> {
        Self::limits_of(state, part).ok()?.limits.min_wall_mm.ok()
    }

    /// The request of `part` in `state`, or why the part cannot be checked.
    pub(super) fn wanted(&self, state: &ProjectState, part: &str) -> Result<Arc<Build>, ToolError> {
        match Self::request(state, part, &state.params().evaluate()) {
            Request::Made(request) => Ok(request),
            Request::Absent => Err(ToolError::invalid(
                "part",
                format!("there is no part {part:?}"),
            )),
            Request::Refused(err) => Err(not_built(part, err)),
        }
    }

    /// The target `part` of `state` is made for, with its name, or why the
    /// part cannot be checked against it: nobody prints one that is bought.
    pub(crate) fn target_of(
        state: &ProjectState,
        part: &str,
    ) -> Result<(String, acw_print::Target), ToolError> {
        crate::references::to_print(state, part)?;
        let (target_name, target) = made_for(state, part).ok_or_else(|| {
            ToolError::invalid(
                "part",
                format!("{part} is made for no printer yet; set its target with set_target first"),
            )
            .in_part(part)
        })?;
        let target = target.map_err(|err| {
            let err = ToolError::invalid(
                "part",
                format!("{part} cannot be checked: {err}; set its target again with set_target"),
            )
            .in_part(part);
            // NF-12: the error may quote an imported printer's name.
            if crate::target::imported_printer(state, &target_name) {
                err.quoting_outside_text()
            } else {
                err
            }
        })?;
        Ok((target_name, target))
    }

    /// [`Gate::part_checks`] on the part as `request` lays it on the plate,
    /// with the question to the worker for the checks that wait for it.
    fn checks_of(
        &mut self,
        part: &str,
        build: &Build,
        against: &Against,
        wanted: &[Check],
        run: Run,
    ) -> Result<(PartChecked, Option<Question>), ToolError> {
        let Against {
            name,
            target,
            limits,
            accepted,
        } = against;
        let request = &build.request;
        let (version, lies) = (build.version(), build.lies());
        let asked: Vec<Check> = Check::ALL
            .into_iter()
            .filter(|c| wanted.contains(c) && c.runs())
            .collect();
        // A check whose limit the target lacks does not run, and says why.
        let not_checked: Vec<NotChecked> = asked
            .iter()
            .filter_map(|&check| {
                let reason = limits.unknown(check)?;
                Some(NotChecked {
                    check,
                    reason: reason.to_string(),
                })
            })
            .collect();
        let wanted: Vec<Check> = asked
            .into_iter()
            .filter(|&c| limits.unknown(c).is_none())
            .collect();
        let key = |check: Check| Kept::key(version, &lies, check, limits);
        let mut checked = PartChecked {
            checks: PartChecks {
                part: part.to_string(),
                version: version.to_owned(),
                target: name.clone(),
                results: Vec::new(),
                not_checked,
            },
            lies: lies.clone(),
            accepted: Vec::new(),
            waiting: Vec::new(),
            failed: None,
        };
        let rebuilt = match run {
            Run::Kept => self.kept(build.key()),
            Run::Rebuild | Run::All => Some(self.rebuild(build)),
        };
        // A part that cannot lie on its face is checked no other way
        // (F-106): the user lays it down again.
        if let Some(Ok(rebuilt)) = &rebuilt
            && let Some(lost) = acw_checks::orientation::lost(rebuilt)
        {
            checked.failed = Some(super::orientation::lost_error(part, &lost));
            return Ok((checked, None));
        }
        match rebuilt {
            Some(Ok(rebuilt)) => {
                match acw_checks::core_results(target, limits, request, &rebuilt, &wanted) {
                    Ok(results) => checked.checks.results = results,
                    // A part with no body is refused as the worker refuses it
                    // for its checks. The worker would find no more, so it is
                    // not asked.
                    Err(err @ acw_checks::Error::NoBody) => {
                        checked.failed = Some(core_error(part, &err));
                        return Ok((checked, None));
                    }
                    // A rebuild result without a box keeps only the core check
                    // from running: the worker checks go on.
                    Err(err) => checked.failed = Some(core_error(part, &err)),
                }
            }
            Some(Err(err)) => {
                // A failure the gate keeps with its rebuilds comes back from
                // there. Any other, such as a crash or a kernel that did not
                // load, is kept here for each check, so a call that does not
                // run reports it rather than waiting for ever; the next call
                // that runs tries again.
                let kept_with_rebuild = super::lasting(&err);
                let err = not_built(part, err);
                if !kept_with_rebuild {
                    let failed = Failed {
                        err: err.clone(),
                        lasting: false,
                    };
                    let room = acw_checks::WORKER.len() * self.room;
                    for &check in &wanted {
                        self.checks.put(key(check), Err(failed.clone()), room);
                    }
                }
                return Err(err);
            }
            None => {
                for &check in wanted.iter().filter(|c| !c.needs_worker()) {
                    match self.checks.get(&key(check)) {
                        Some(Err(failed)) => checked.failed = Some(failed.err),
                        _ => checked.waiting.push(check),
                    }
                }
            }
        }
        // The worker checks: kept, or asked of the worker together.
        let mut missing = Vec::new();
        for &check in wanted.iter().filter(|c| c.needs_worker()) {
            match self.checks.get(&key(check)) {
                Some(Ok(result)) => checked.checks.results.push(result),
                Some(Err(failed)) if failed.lasting || run != Run::All => {
                    checked.failed = Some(failed.err);
                }
                Some(Err(_)) | None => missing.push(check),
            }
        }
        let mut question = Question::checks(part, build, limits, &missing);
        if run == Run::All {
            if let Some(asked) = question.take() {
                let answer = self.geometry.check(asked.call());
                if let Err(err) = self.answered(&asked, answer) {
                    checked.failed = Some(err);
                }
            }
            for &check in &missing {
                if let Some(Ok(result)) = self.checks.get(&key(check)) {
                    checked.checks.results.push(result);
                }
            }
        } else {
            checked.waiting.extend(missing);
        }
        let order = |check: Check| Check::ALL.iter().position(|&c| c == check);
        checked.checks.results.sort_by_key(|r| order(r.check));
        checked.accepted = accepted.covered(&checked.checks.results, version, &lies);
        checked.waiting.sort_by_key(|&c| order(c));
        Ok((checked, question))
    }

    /// Whether the user wants supports for something `part` finds as
    /// `request` lays it down, such as an overhang: they accepted that
    /// warning, or print the whole part with supports (F-900). Only the checks
    /// they answered for are asked. One that cannot run says nothing here: the panel says why.
    pub(super) fn wants_supports(
        &mut self,
        state: &ProjectState,
        part: &str,
        request: &Build,
    ) -> bool {
        let Ok(against) = Self::limits_of(state, part) else {
            return false;
        };
        let asked = against.accepted.supported();
        !asked.is_empty()
            && self
                .checks_of(part, request, &against, &asked, Run::All)
                .is_ok_and(|(checked, _)| !checked.accepted.is_empty())
    }

    /// Lets the checks of `part` in `state` run again where only the
    /// worker's trouble kept them from it: a crash, a time limit or a
    /// kernel that did not load, in the check or in the rebuild before it.
    /// Without this they wait until the part changes. A change of the
    /// part's target asks for a new look, so it calls this (F-805).
    pub fn retry_checks(&mut self, state: &ProjectState, part: &str) {
        if let Request::Made(request) = Self::request(state, part, &state.params().evaluate()) {
            let version = request.version();
            self.checks
                .forget_failures(version, |failed| !failed.lasting);
            self.ways.forget_failures(version, |failed| !failed.lasting);
            self.files
                .forget_failures(version, |failed| !failed.lasting);
        }
    }

    /// `check_printability@1` on the worker and the rules, on `input`'s
    /// part of `state` (F-504), as the part lies on the plate or as the
    /// call says (F-506).
    pub fn check_printability(
        &mut self,
        state: &ProjectState,
        input: &CheckPrintabilityInput,
    ) -> Result<Envelope, ToolError> {
        let part = input.part.as_str();
        let asked = input.checks.iter().flatten();
        if let Some((i, check)) = asked.enumerate().find(|(_, c)| !c.runs()) {
            return Err(ToolError::invalid(
                format!("checks[{i}]"),
                format!("this version does not run the {check} check yet"),
            )
            .in_part(part));
        }
        let request = self.wanted(state, part)?;
        let request = self.laid(state, part, request, input.orientation)?;
        let against = Self::limits_of(state, part)?;
        // A check asked for by name that does not concern the part says why
        // it did not run.
        let wanted = match &input.checks {
            Some(asked) => asked.clone(),
            None => against.limits.concerning(&request.request, &Check::ALL),
        };
        let (checked, _) = self.checks_of(part, &request, &against, &wanted, Run::All)?;
        if let Some(err) = checked.failed {
            return Err(err);
        }
        let measure = Printability {
            target: checked.checks.target,
            version: checked.checks.version,
            results: checked.checks.results,
            accepted: checked.accepted.into_iter().map(|a| a.check).collect(),
            not_checked: checked.checks.not_checked,
            fixes: None,
        };
        let mut outcome = Envelope::measured(&measure);
        outcome.affected = vec![part.to_string()];
        // NF-12: the reasons call an imported printer "imported printer",
        // but the target's name holds its id, which an older import took
        // from the preset's name. The mark costs a click.
        outcome.quotes_outside_text = made_for(state, part)
            .is_some_and(|(name, _)| crate::target::imported_printer(state, &name));
        Ok(outcome)
    }
}

/// The rules the checks and the scores of `part` go by.
pub(crate) fn rules(
    part: &str,
) -> Result<&'static acw_rules::printability::Printability, ToolError> {
    acw_checks::rules()
        .map_err(|err| ToolError::new(ErrorCode::CheckFailed, err.to_string()).in_part(part))
}

/// Why a part that does not rebuild cannot be checked: `INVALID_INPUT` at
/// its feature, as `check_printability@1`'s error list has no kernel
/// failure. A kernel failure at no feature is the worker's, such as a
/// kernel that did not load: `WORKER_CRASHED`, which the next call tries
/// again. A crash or a time limit stays as it is.
pub(super) fn not_built(part: &str, err: ToolError) -> ToolError {
    let mut out = err;
    out.part = Some(part.to_string());
    match (out.code, &out.feature) {
        (ErrorCode::KernelFailed, None) => out.code = ErrorCode::WorkerCrashed,
        (ErrorCode::KernelFailed | ErrorCode::RefNotFound | ErrorCode::RefAmbiguous, _) => {
            out.code = ErrorCode::InvalidInput;
            out.message = format!(
                "{part} does not rebuild, so it cannot be checked: {}",
                out.message
            );
        }
        _ => {}
    }
    out
}

/// Why a core check has no result: a part with no body is `INVALID_INPUT`,
/// as the worker's checks refuse it; a rebuild result that lacks what the
/// check reads is `CHECK_FAILED`.
pub(super) fn core_error(part: &str, err: &acw_checks::Error) -> ToolError {
    let code = match err {
        acw_checks::Error::NoBody => ErrorCode::InvalidInput,
        _ => ErrorCode::CheckFailed,
    };
    ToolError::new(code, err.to_string()).in_part(part)
}

/// A worker check's failure, in the codes `check_printability@1` lists. A
/// kernel failure at no feature is the check's own: `CHECK_FAILED`. One at
/// a feature means the part does not rebuild. A part with no body to check
/// stays `INVALID_INPUT`.
pub(super) fn check_error(part: &str, err: ToolError) -> ToolError {
    match (err.code, &err.feature) {
        (ErrorCode::KernelFailed, None) => {
            let mut out = err;
            out.code = ErrorCode::CheckFailed;
            out.part = Some(part.to_string());
            out
        }
        _ => not_built(part, err),
    }
}

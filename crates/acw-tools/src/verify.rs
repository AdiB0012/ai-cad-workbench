//! Verify: the core measures the plan's assertions on the model a turn
//! sees, the staged workspace while it is open (F-204, AD-18; Appendix A,
//! 2.8). The model never marks its own work as done: a result counts as
//! done only when code has measured it.
//!
//! - **Names resolve here, not in the plan.** A plan may name parts,
//!   features and faces its own steps will make, so `submit_plan` checks
//!   only that each assertion can be measured. A name that does not exist
//!   when Verify runs fails its assertion and says so.
//! - **Each kind is measured by code.** `size` reads the part's box from
//!   its rebuild. `hole` reads the hole feature from the graph and its
//!   holes from the rebuild: each hole the feature should make must be
//!   there, and with a bound the kernel measures the diameter of every
//!   hole's wall. `clearance` is the kernel's
//!   shortest distance between two named faces, and `axis_distance` the
//!   one from the middle of a hole, whose own width the app decides. The
//!   second face may be one of another part: the two are measured where they
//!   stand (F-111). `position` is where the middle of the part's box stands
//!   in the project, at one of its places (F-111, F-117). `fits_target`
//!   puts the part's box in the usable volume of the printer its target
//!   pins (F-802). Of a part that is printed in pieces it, and
//!   `checks_pass`, look at every piece (F-803).
//!   `checks_pass` runs the part's print checks against its target (F-504):
//!   it holds when every check passes, since a warning holds the part back
//!   from Checked too (AD-17, spec 4.9). One the user accepted holds
//!   nothing any more, and no model can accept one (F-900).
//! - **What this version cannot check is said, not passed.** Verify
//!   reports as not checked `checks_pass` on a part without a usable
//!   target, or with a check that could not run, such as a minimum wall
//!   without a line width. So it does for `fits_target` on a part without
//!   a usable target, and for a box that fits the usable volume but finds
//!   no place on the plate clear of its exclusion zones: the box cannot
//!   say whether the part's outline clears them. Each keeps a plan from
//!   being shown as done.
//! - **A key size is a slider that works.** The plan names the sizes the
//!   user can change later (F-102, F-107). Once the build is done, each one
//!   is a parameter with the planned value, something uses it, and the
//!   parts still rebuild when it moves a little one way or the other. Its
//!   check comes after the assertions, as `parameters.<name>`; an
//!   assertion's id holds no period, so the two cannot meet. A stage of a run
//!   may only set the sizes that later ones use (F-215): what nothing uses
//!   yet waits then ([`Depth::Stage`]) for the stage that does ([`sizes`]).
//! - **A component is held where its spec says.** In each part the plan's
//!   assertions name or the build changed, code checks every bought
//!   component on its own, as `components.<part>.<feature>`: the part's
//!   holes meet the component's mounting holes and let the screws in, and
//!   nothing is where the component stands (F-404; [`crate::mounting`]).
//!   The model writes no assertion for it, so it cannot leave it out.
//! - **Placed parts do not run into each other.** `no_collisions` compares
//!   one part with everything around it, or all of them (F-112). A build that
//!   places, moves or changes a placed part is compared without an assertion
//!   too, as `assembly.collisions`: what it brings about fails, and what was
//!   so before stays a note ([`crate::collisions`]). Either names the parts
//!   without a place, since nothing was compared with them. An assertion
//!   that found nothing else in place to compare with is not checked.
//! - **Placed parts can be put together.** `can_be_assembled` asks that a key
//!   reaches every screw and that every part has a way in, for all parts or
//!   for what has to do with one (F-112). What a build makes impossible
//!   without being asked is a warning, as `assembly.order`: it fails nothing,
//!   since only straight ways are looked at ([`crate::apart`]).
//! - **What moves goes free.** `moves_freely` moves the joints through their
//!   ranges and asks that no part meets another on the way (F-113). It is
//!   only held when the plan asks for it ([`crate::on_the_way`]).
//! - **After each step, only what is kept.** [`Depth::Quick`] reads the
//!   rebuilds the gate kept and asks the kernel nothing, so it is cheap
//!   enough to run after every call of a turn. What needs the kernel, and
//!   a hole feature or a place a later step makes, wait for
//!   [`Depth::Full`], when the build is done.

use std::collections::BTreeSet;
use std::sync::Arc;

use acw_checks::{Check as PrintCheck, CheckResult, Status as PrintStatus};
use acw_core::pieces;
use acw_core::{ChangeSet, ProjectState};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use acw_print::VolumeVerdict;

use crate::core_executor::{features_using, layout_using};
use crate::error::{ErrorCode, ToolError};
use crate::geometry::{Gate, all_names, part_size};
use crate::parameter::unit_of;
use crate::target::{imported_printer, made_for};
use crate::tools::ParameterUnit;
use crate::tools::measure::MeasureInput;
use crate::tools::submit_plan::{Assertion, AssertionKind, SubmitPlanInput};
use crate::types::BaseAxis;

/// Two lengths closer than this, in mm, are equal: the kernel's numbers
/// carry rounding noise far below what a print shows (NF-21).
pub const SLACK_MM: f64 = 1e-6;

/// How much Verify measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    /// Only from the rebuilds the gate kept: after each step of a turn.
    /// An assertion that needs the kernel's own measurement, or names a
    /// feature or a place not made yet, is pending.
    Quick,
    /// As [`Depth::Full`], for a stage of a run with others still to come: a
    /// key size that nothing uses yet is pending (F-215).
    Stage,
    /// Every assertion, with the kernel's measurements: once the build is
    /// done.
    Full,
}

/// Where one assertion stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Code measured it, and it holds.
    Passed,
    /// Code measured it, and it does not hold; or what it names is missing.
    Failed,
    /// The build brought about what the user should know, and nobody asked
    /// for the opposite: it is no reason to call the build wrong.
    Warned,
    /// It needs the kernel's measurement, or what it names is not built
    /// yet: both wait until the build is done ([`Depth::Quick`]). Or it is a
    /// key size that a later stage of the run has to use ([`Depth::Stage`]).
    Pending,
    /// This version cannot check it, or what it is checked against is
    /// missing, such as the part's target.
    Unchecked,
}

/// One assertion as Verify found it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Check {
    /// The assertion's id in the plan, `parameters.<name>` for a key size, or
    /// `components.<part>.<feature>` for a bought component,
    /// `assembly.collisions` for placed parts that run into each other,
    /// `assembly.spaces` for what does not fit its space, and
    /// `assembly.order` for whether the parts can be put together.
    pub id: String,
    pub status: Status,
    /// The length code measured, in mm: the extent for `size`, the
    /// diameter for `hole`, the distance for `clearance` and
    /// `axis_distance`, the coordinate for `position`. `fits_target` has
    /// none: its detail gives the excess along each axis.
    pub measured_mm: Option<f64>,
    /// Why it failed, warns, waits or was not checked, in the core's words.
    pub detail: Option<String>,
}

impl Check {
    /// The key size it is about, if it is one of those.
    pub fn size(&self) -> Option<&str> {
        self.id.strip_prefix(SIZE)
    }

    pub(crate) fn new(
        id: &str,
        status: Status,
        measured_mm: Option<f64>,
        detail: Option<String>,
    ) -> Self {
        Self {
            id: id.to_string(),
            status,
            measured_mm,
            detail,
        }
    }

    pub(crate) fn passed(id: &str, measured_mm: Option<f64>) -> Self {
        Self::new(id, Status::Passed, measured_mm, None)
    }

    pub(crate) fn failed(id: &str, measured_mm: Option<f64>, detail: impl Into<String>) -> Self {
        Self::new(id, Status::Failed, measured_mm, Some(detail.into()))
    }
}

/// The plan's assertions as Verify found them, in the plan's order, then
/// its key sizes, the components its parts hold and how its placed parts go
/// together.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    pub checks: Vec<Check>,
}

impl Check {
    /// A key size that waited for a later stage, once there is none: nothing
    /// uses it, so its slider moves nothing.
    pub fn left_unused(&mut self) {
        let Some(name) = self.size() else {
            return;
        };
        self.detail = Some(unused_for_good(&format!("nothing uses {name}")));
        self.status = Status::Warned;
    }
}

/// What a key size gets that nothing uses in the end.
fn unused_for_good(who: &str) -> String {
    format!("{who}, so changing it moves nothing")
}

impl Verdict {
    /// Every assertion was measured and holds: the result is done, also with a
    /// warning.
    pub fn passed(&self) -> bool {
        let holds = |c: &Check| matches!(c.status, Status::Passed | Status::Warned);
        !self.checks.is_empty() && self.checks.iter().all(holds)
    }

    /// Some assertion was measured and does not hold.
    pub fn failed(&self) -> bool {
        self.count(Status::Failed) > 0
    }

    pub fn count(&self, status: Status) -> usize {
        self.checks.iter().filter(|c| c.status == status).count()
    }
}

/// Measures `plan`'s assertions on `state`, a build on top of `before` while
/// one is open. With `parts`, only the assertions about those parts. Nothing
/// changes but the results the gate keeps.
pub fn verify(
    plan: &SubmitPlanInput,
    before: Option<&ProjectState>,
    state: &ProjectState,
    gate: &mut Gate,
    depth: Depth,
    parts: Option<&[String]>,
) -> Verdict {
    let (depth, unused) = match depth {
        Depth::Stage => (Depth::Full, Unused::Waits),
        depth => (depth, Unused::Fails),
    };
    // A component of the plan that a part brings along has no part of its own.
    let instead = crate::along::instead(plan, before, state);
    let of_those = |part: &str| {
        let by = instead.as_ref().map_or(part, |instead| instead.part(part));
        parts.is_none_or(|parts| parts.iter().any(|one| one == part || one == by))
    };
    let mut checks: Vec<Check> = plan
        .assertions
        .iter()
        .filter(|a| match &a.part {
            Some(part) => of_those(part.as_str()),
            None => parts.is_none(),
        })
        .map(|a| match &instead {
            Some(instead) => {
                let (a, on) = instead.of(a, state);
                check(&a, on, gate, depth)
            }
            None => check(a, state, gate, depth),
        })
        .collect();
    if depth == Depth::Full && parts.is_none() {
        let sizes = plan.key_sizes();
        checks.extend(
            sizes.map(|p| key_size(p.name.as_str(), Some(p.value.as_str()), state, gate, unused)),
        );
        let named: BTreeSet<&str> = plan
            .assertions
            .iter()
            .filter_map(|a| a.part.as_ref().map(|part| part.as_str()))
            .collect();
        checks.extend(crate::mounting::checks(&named, before, state, gate));
        checks.extend(crate::layout::checks(plan, before, state));
        let held_by = crate::layout::held_by(plan);
        checks.extend(crate::mounting::beside(
            &named, &held_by, before, state, gate,
        ));
        let asserted = |kind: AssertionKind| {
            let mut all = plan.assertions.iter();
            all.any(|a| a.kind == kind && a.part.is_none())
        };
        if !asserted(AssertionKind::NoCollisions) {
            checks.extend(crate::collisions::of_build(before, state, gate));
        }
        checks.extend(crate::spaces::of_build(before, state, gate, depth));
        if !asserted(AssertionKind::CanBeAssembled) {
            checks.extend(crate::apart::of_build(before, state, gate));
        }
    }
    Verdict { checks }
}

/// Measures `assertions` alone on `state`, one check for each, in their
/// order: what a correction of the plan's checks is held against before the
/// user sees it (F-204, AD-18).
pub fn measure(assertions: &[Assertion], state: &ProjectState, gate: &mut Gate) -> Vec<Check> {
    assertions
        .iter()
        .map(|a| check(a, state, gate, Depth::Full))
        .collect()
}

/// The checks of the key sizes of `plan` on a build that is not done: each is
/// open, since it takes rebuilds to try one.
pub fn sizes_to_try(plan: &SubmitPlanInput) -> impl Iterator<Item = Check> + '_ {
    plan.key_sizes()
        .map(|p| Check::new(&format!("{SIZE}{}", p.name), Status::Pending, None, None))
}

/// The key sizes `names` that the earlier stages of a run set for the later
/// ones (F-215): one check for each, in their order. A later stage may have
/// given one another value, so it is not held against a plan. One that nothing
/// uses is pending at [`Depth::Stage`]; else it is a warning, since it stops
/// no part from being right.
pub fn sizes(names: &[String], state: &ProjectState, gate: &mut Gate, depth: Depth) -> Vec<Check> {
    let unused = match depth {
        Depth::Quick | Depth::Stage => Unused::Waits,
        Depth::Full => Unused::Warns,
    };
    names
        .iter()
        .map(|name| key_size(name, None, state, gate, unused))
        .collect()
}

/// What the id of a key size's check starts with.
const SIZE: &str = "parameters.";

/// What it means that nothing uses a key size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unused {
    Fails,
    Waits,
    Warns,
}

/// How far Verify moves a key size, up first and then down: a twentieth of
/// it, or one for a count.
const NUDGE: f64 = 0.05;

/// Whether the parameter `name` is a size the user can change: it exists with
/// the value the plan gives it, something uses it, and the parts that use it
/// rebuild when it moves one way or the other.
fn key_size(
    name: &str,
    planned: Option<&str>,
    state: &ProjectState,
    gate: &mut Gate,
    unused: Unused,
) -> Check {
    let id = format!("{SIZE}{name}");
    let values = state.params().evaluate();
    let Some(value) = values.value(name) else {
        let detail = match values.errors.get(name) {
            Some(err) => err.to_string(),
            None => format!("there is no parameter {name}: create it with set_parameter"),
        };
        return Check::failed(&id, None, detail);
    };
    let unit = unit_of(value);
    let measured = (unit == Some(ParameterUnit::Mm)).then_some(value.value);
    if let Some(source) = planned {
        let planned =
            acw_core::expr::parse(source).and_then(|e| e.eval(&|other| values.value(other)));
        match planned {
            Ok(planned)
                if planned.dimension == value.dimension
                    && (planned.value - value.value).abs() <= SLACK_MM => {}
            Ok(_) => return Check::failed(&id, measured, format!("the plan says {source}")),
            Err(err) => return Check::failed(&id, measured, err.to_string()),
        }
    }
    let changed = state.params().dependents(name);
    let (features, left_out): (Vec<String>, Vec<String>) = features_using(state, &changed)
        .into_iter()
        .partition(|at| !suppressed(state, at));
    let stands = !layout_using(state, &changed).is_empty();
    if features.is_empty() && !stands {
        let who = if left_out.is_empty() {
            format!("nothing uses {name}")
        } else {
            format!("only the suppressed {} uses {name}", left_out.join(", "))
        };
        let (status, detail) = match unused {
            Unused::Fails => (
                Status::Failed,
                format!(
                    "{}: write the sizes of the features with it",
                    unused_for_good(&who)
                ),
            ),
            Unused::Waits => (
                Status::Pending,
                format!("{who} yet: the later stages have to"),
            ),
            Unused::Warns => (Status::Warned, unused_for_good(&who)),
        };
        return Check::new(&id, status, measured, Some(detail));
    }
    let parts: BTreeSet<&str> = features
        .iter()
        .filter_map(|f| f.split_once('/').map(|(part, _)| part))
        .collect();
    let step = match unit {
        Some(ParameterUnit::None) if value.value.fract() == 0.0 => 1.0,
        _ if value.value == 0.0 => 1.0,
        _ => value.value.abs() * NUDGE,
    };
    let suffix = match unit {
        Some(ParameterUnit::Mm) => " mm",
        Some(ParameterUnit::Deg) => " deg",
        _ => "",
    };
    let mut refused = None;
    for moved in [value.value + step, value.value - step] {
        let source = format!("{moved}{suffix}");
        let mut tried = state.clone();
        let outcome = tried
            .apply(&ChangeSet::default().set_parameter(name, &source))
            .map_err(|err| ToolError::invalid("value", err.to_string()))
            .and_then(|_| {
                parts
                    .iter()
                    .try_for_each(|part| gate.rebuilds(&tried, part))
            })
            .and_then(|()| {
                // F-119: where the parts stand moves with it too, and with an
                // interface the holes of its sides.
                if stands {
                    gate.check_places(state, &tried)?;
                    tried
                        .part_ids()
                        .filter(|part| !parts.contains(part) && Gate::reshaped(state, &tried, part))
                        .try_for_each(|part| gate.rebuilds(&tried, part))?;
                }
                Ok(())
            });
        match outcome {
            Ok(()) => return Check::passed(&id, measured),
            Err(err)
                if matches!(
                    err.code,
                    ErrorCode::WorkerCrashed | ErrorCode::LimitExceeded
                ) =>
            {
                return Check::new(
                    &id,
                    Status::Unchecked,
                    measured,
                    Some(format!(
                        "it could not be tried at {source}: {}",
                        err.message
                    )),
                );
            }
            Err(err) => refused = refused.or(Some((source, err))),
        }
    }
    let why = refused.map_or_else(String::new, |(source, err)| {
        let at = err
            .feature
            .as_ref()
            .map_or_else(String::new, |f| format!(" at {f}"));
        format!(": {source} fails{at}, {}", err.message)
    });
    Check::failed(
        &id,
        measured,
        format!(
            "the model breaks when {name} moves a little{why}; write the sizes beside it so that they follow"
        ),
    )
}

/// Whether the feature at `part/feature` is left out of its part's build.
fn suppressed(state: &ProjectState, at: &str) -> bool {
    let Some((part, id)) = at.split_once('/') else {
        return false;
    };
    let features = state.part(part).and_then(|graph| graph.get("features"));
    features
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|f| f["id"] == id && f["suppressed"] == true)
}

fn check(a: &Assertion, state: &ProjectState, gate: &mut Gate, depth: Depth) -> Check {
    let id = a.id.as_str();
    if a.kind == AssertionKind::NoCollisions {
        return crate::collisions::asserted(a, state, gate, depth);
    }
    if a.kind == AssertionKind::CanBeAssembled {
        return crate::apart::asserted(a, state, gate, depth);
    }
    if a.kind == AssertionKind::MovesFreely {
        return crate::on_the_way::asserted(a, state, gate, depth);
    }
    // submit_plan made sure every other assertion names its part.
    let Some(part) = a.part.as_ref().map(|p| p.as_str()) else {
        return Check::failed(id, None, "the assertion names no part");
    };
    if a.kind == AssertionKind::ChecksPass {
        return checks_pass(id, part, state, gate, depth);
    }
    if a.kind == AssertionKind::FitsTarget {
        return fits_target(a, part, state, gate, depth);
    }
    let result = match rebuilt(id, part, state, gate) {
        Ok(result) => result,
        Err(failed) => return failed,
    };
    match a.kind {
        AssertionKind::Size => size(a, part, &result),
        AssertionKind::Hole => hole(a, part, state, &result, gate, depth),
        AssertionKind::Position => position(a, part, state, gate, depth),
        _ => apart(a, part, state, gate, depth),
    }
}

/// Refuses a check that can never hold before anything is built for it: a
/// plan that only sets sizes makes no part (F-215), and Verify would hold its
/// stage against one that is not there. The sizes are checked by themselves.
pub(crate) fn there_to_measure(
    plan: &SubmitPlanInput,
    state: &ProjectState,
) -> Result<(), ToolError> {
    if !plan.only_sets_sizes() {
        return Ok(());
    }
    let gone = |a: &&Assertion| {
        let mut parts = a.part.iter().chain(&a.to_part).peekable();
        match parts.peek() {
            Some(_) => parts.any(|part| state.part(part.as_str()).is_none()),
            None => state.placements().next().is_none(),
        }
    };
    let of_nothing = plan.assertions.iter().filter(gone);
    let ids: Vec<&str> = of_nothing.map(|a| a.id.as_str()).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let why = format!(
        "this plan only sets sizes, so there will be nothing to measure yet for {}: leave that to \
         the stage that builds it. The app checks the sizes by itself, so `assertions` may be \
         empty here",
        ids.join(", ")
    );
    Err(ToolError::invalid("assertions", why))
}

/// Says that there is no `part`. A plan names the pieces of a part before
/// the split gives them their ids, so the ones there are come with it (F-803).
fn absent(part: &str, state: &ProjectState) -> String {
    let mut text = format!("there is no part {part:?}");
    for whole in state.part_ids() {
        let pieces = pieces::of(state, whole);
        if !pieces.is_empty() {
            text.push_str(&format!("; {whole} is in the pieces {}", pieces.join(", ")));
        }
    }
    if text.contains("is in the pieces") {
        text.push_str(": split_part with `pieces` gives them other ids");
    }
    text
}

/// What the kernel made of `part`, or the check that says why there is
/// nothing to measure.
fn rebuilt(
    id: &str,
    part: &str,
    state: &ProjectState,
    gate: &mut Gate,
) -> Result<Arc<Value>, Check> {
    match gate.rebuilt(state, part) {
        Ok(Some(result)) => Ok(result),
        Ok(None) => Err(Check::failed(id, None, absent(part, state))),
        Err(err) => Err(Check::failed(
            id,
            None,
            format!("part {part:?} does not rebuild: {}", err.message),
        )),
    }
}

/// What a check about the plate says of a part that is printed in pieces
/// (F-803): its pieces are what lies there, and the first that is not all
/// right speaks for all of them.
fn of_the_pieces(
    id: &str,
    part: &str,
    state: &ProjectState,
    mut check: impl FnMut(&str) -> Check,
) -> Check {
    let mut said = Vec::new();
    for piece in pieces::of(state, part) {
        let mut found = check(piece);
        found.detail = found.detail.map(|detail| format!("{piece}: {detail}"));
        if found.status != Status::Passed {
            return found;
        }
        said.extend(found.detail);
    }
    let said = (!said.is_empty()).then(|| said.join("; "));
    Check::new(id, Status::Passed, None, said)
}

/// The answer on a part that the user marked as bought: nobody prints it, so
/// no print check and no plate holds it up. `None` for any other part.
fn not_printed(id: &str, part: &str, state: &ProjectState) -> Option<Check> {
    let said = || Some(format!("{part} is bought, so nobody prints it"));
    (state.is_bought(part)).then(|| Check::new(id, Status::Passed, None, said()))
}

/// Whether every print check of the part passes against its target
/// (F-504). After a step it reads only the results the gate kept; once the
/// build is done it runs what is missing. A target is the user's choice
/// (F-800), so a part without a usable one is not checked, and neither is
/// a part whose checks could not all run.
fn checks_pass(id: &str, part: &str, state: &ProjectState, gate: &mut Gate, depth: Depth) -> Check {
    if pieces::is_split(state, part) {
        return of_the_pieces(id, part, state, |piece| {
            checks_pass(id, piece, state, gate, depth)
        });
    }
    if let Some(passed) = not_printed(id, part, state) {
        return passed;
    }
    let unchecked = |detail: String| Check::new(id, Status::Unchecked, None, Some(detail));
    match made_for(state, part) {
        Some((_, Ok(_))) => {}
        // NF-12: as in fits_target, a verdict quotes no outside text.
        Some((name, Err(_))) if imported_printer(state, &name) => {
            return unchecked(format!(
                "part {part:?} is made for a target whose imported printer cannot be used \
                 until the target is set again"
            ));
        }
        Some((name, Err(err))) => {
            return unchecked(format!(
                "part {part:?} is made for the target {name:?}, which cannot be used until \
                 it is set again: {err}"
            ));
        }
        None if state.part(part).is_some() => {
            return unchecked(format!(
                "part {part:?} has no manufacturing target: neither it nor the project names one"
            ));
        }
        None => return Check::failed(id, None, absent(part, state)),
    }
    let checked = match gate.part_checks(state, part, &PrintCheck::ALL, depth == Depth::Full) {
        Ok(checked) => checked,
        Err(err) => match err.code {
            ErrorCode::WorkerCrashed | ErrorCode::LimitExceeded => {
                return unchecked(format!("the print checks could not run: {}", err.message));
            }
            _ => return Check::failed(id, None, err.message.clone()),
        },
    };
    let covered = |r: &CheckResult| checked.accepted.iter().find(|a| a.check == r.check);
    let of = |held: bool| -> Vec<String> {
        let results = checked.checks.results.iter();
        results
            .filter(|r| match r.status {
                PrintStatus::Pass => false,
                PrintStatus::Note => !held,
                PrintStatus::Warn | PrintStatus::Fail => held != covered(r).is_some(),
            })
            .map(|r| {
                let mut text = finding(r);
                if let Some(covered) = covered(r) {
                    text.push_str(match covered.whole_part {
                        true => ", and the user prints the part with supports",
                        false => ", accepted by the user",
                    });
                }
                text
            })
            .collect()
    };
    let findings = of(true);
    if !findings.is_empty() {
        return Check::failed(id, None, findings.join("; "));
    }
    if !checked.waiting.is_empty() {
        let names: Vec<&str> = checked.waiting.iter().map(|c| c.name()).collect();
        return Check::new(
            id,
            Status::Pending,
            None,
            Some(format!(
                "the {} check waits for the build to be done",
                names.join(", ")
            )),
        );
    }
    if let Some(err) = checked.failed {
        return unchecked(format!("a print check could not run: {}", err.message));
    }
    if !checked.checks.not_checked.is_empty() {
        let why: Vec<String> = checked
            .checks
            .not_checked
            .iter()
            .map(|n| format!("{} is not checked: {}", n.check, n.reason))
            .collect();
        return unchecked(why.join("; "));
    }
    // A note holds nothing, and neither does a warning the user accepted
    // (F-900): the part passes, and says which there are.
    let notes = of(false);
    let said = (!notes.is_empty()).then(|| notes.join("; "));
    Check::new(id, Status::Passed, None, said)
}

/// A finding as the model reads it: the check, how it came out, what was
/// measured against its limit, and the faces it names.
fn finding(r: &CheckResult) -> String {
    let came = match r.status {
        PrintStatus::Fail => "fails",
        PrintStatus::Note => "notes",
        _ => "warns",
    };
    let mut text = format!("{} {came}", r.check);
    if let (Some(angle), Some(limit)) = (r.angle_deg, r.limit_deg) {
        text.push_str(&format!(
            ": {angle:.1} degrees from the vertical, past {limit:.1}"
        ));
    } else if let (Some(value), Some(limit)) = (r.value_mm, r.limit_mm) {
        // A wall is too thin, a hole or a bridge too wide.
        let past = if value < limit { "under" } else { "over" };
        text.push_str(&format!(": {value:.2} mm, {past} {limit:.2} mm"));
    } else if let Some(count) = r.count {
        text.push_str(&format!(": {count}"));
    }
    if let Some(faces) = r.faces.as_ref().filter(|f| !f.is_empty()) {
        let faces = crate::drawing::runs(faces.clone());
        text.push_str(&format!(", on {}", faces.join(", ")));
    }
    text
}

fn size(a: &Assertion, part: &str, result: &Value) -> Check {
    let id = a.id.as_str();
    let Some((_, bbox)) = part_size(result) else {
        return Check::failed(id, None, format!("part {part:?} has no body"));
    };
    let Some((index, axis)) = a.axis.map(along) else {
        return Check::failed(id, None, "a size assertion names its axis");
    };
    let Some(extent) = bbox["size"][index].as_f64() else {
        return Check::failed(id, None, format!("part {part:?} has no size along {axis}"));
    };
    bounded(id, extent, a, &format!("its extent along {axis}"))
}

/// The place of an axis in a point, and its name.
fn along(axis: BaseAxis) -> (usize, &'static str) {
    match axis {
        BaseAxis::X => (0, "X"),
        BaseAxis::Y => (1, "Y"),
        BaseAxis::Z => (2, "Z"),
    }
}

/// Where the middle of the part's box stands in the project, along the
/// assertion's axis (F-111, F-117). The middle is one point of the part
/// however the part is turned, which a side of the box around it is not.
/// The place follows from the kept rebuild, so this needs no kernel. After
/// a step, a place a later step makes is not there yet.
fn position(
    a: &Assertion,
    part: &str,
    state: &ProjectState,
    gate: &mut Gate,
    depth: Depth,
) -> Check {
    let id = a.id.as_str();
    let Some((index, axis)) = a.axis.map(along) else {
        return Check::failed(id, None, "a position assertion names its axis");
    };
    let place = match place_of(a, part, state) {
        Ok(place) => place,
        // The same words after every step: the model reads a check again when
        // it changed, and another place of the part changes nothing here.
        Err(_) if depth == Depth::Quick => {
            let why = "its place is not made yet".to_string();
            return Check::new(id, Status::Pending, None, Some(why));
        }
        Err(why) => return Check::failed(id, None, why),
    };
    let (min, max) = match gate.stands_at(state, place) {
        Ok((pose, Some((min, max)))) => pose.box_of(min, max),
        Ok((_, None)) => return Check::failed(id, None, format!("part {part:?} has no body")),
        Err(err) => {
            return Check::failed(
                id,
                None,
                format!("where {place} stands is not known: {}", err.message),
            );
        }
    };
    let middle = (min[index] + max[index]) / 2.0;
    let mut check = bounded(
        id,
        middle,
        a,
        &format!("the middle of {place} along {axis}"),
    );
    // A plan that took a side of the part for its middle reads so here.
    if let Some(detail) = &mut check.detail {
        detail.push_str(&format!(
            ". Its box reaches from {} to {} mm there",
            round(min[index]),
            round(max[index])
        ));
    }
    check
}

/// The place a position assertion is about: the one it names, and without a
/// name the one `place_part` gives the part then, or the only one the part
/// has. Never another place than the one named (F-106).
fn place_of<'a>(
    a: &'a Assertion,
    part: &'a str,
    state: &'a ProjectState,
) -> Result<&'a str, String> {
    let places: Vec<&str> = state
        .placements()
        .filter(|(_, placement)| placement.part == part)
        .map(|(place, _)| place)
        .collect();
    let name = a.place.as_ref().map_or(part, |place| place.as_str());
    if places.contains(&name) {
        return Ok(name);
    }
    if let (None, [only]) = (&a.place, places.as_slice()) {
        return Ok(only);
    }
    let stands = if places.is_empty() {
        "nowhere in the project yet".to_string()
    } else {
        let more = places.len().saturating_sub(MAX_PLACES);
        let named = places[..places.len() - more].join(", ");
        if more > 0 {
            format!("at {named} and {more} more")
        } else {
            format!("at {named}")
        }
    };
    let wrong = match state.placement(name) {
        Some(other) => format!("{name:?} is a place of {}", other.part),
        None => format!("there is no place {name:?}"),
    };
    Err(format!("{wrong}: {part} stands {stands}"))
}

/// The most places of a part a message names.
const MAX_PLACES: usize = 6;

/// Whether the part's box, as the part lies on the plate, fits the usable
/// volume of its target's printer (F-802, F-506). It reads the box of the
/// kept rebuild, so it needs no kernel and holds after each step as after
/// the build. A part without a usable target is not checked: a target is
/// the user's choice (F-800), not something the model fixes by building.
fn fits_target(
    a: &Assertion,
    part: &str,
    state: &ProjectState,
    gate: &mut Gate,
    depth: Depth,
) -> Check {
    let id = a.id.as_str();
    if pieces::is_split(state, part) {
        return of_the_pieces(id, part, state, |piece| {
            fits_target(a, piece, state, gate, depth)
        });
    }
    if let Some(passed) = not_printed(id, part, state) {
        return passed;
    }
    let result = match rebuilt(id, part, state, gate) {
        Ok(result) => result,
        Err(failed) => return failed,
    };
    let unchecked = |detail: String| Check::new(id, Status::Unchecked, None, Some(detail));
    let target = match made_for(state, part) {
        Some((_, Ok(target))) => target,
        // NF-12: an imported printer's name and plates came from a
        // slicer's file, and the error may quote them. A verdict comes from
        // the core and quotes no outside text, so it leaves the error out.
        Some((name, Err(_))) if imported_printer(state, &name) => {
            return unchecked(format!(
                "part {part:?} is made for a target whose imported printer cannot be used \
                 until the target is set again"
            ));
        }
        Some((name, Err(err))) => {
            return unchecked(format!(
                "part {part:?} is made for the target {name:?}, which cannot be used until \
                 it is set again: {err}"
            ));
        }
        None => {
            return unchecked(format!(
                "part {part:?} has no manufacturing target: neither it nor the project names one"
            ));
        }
    };
    // What the plan has it printed in is set by a step of the build (F-800).
    let set = target.material.id.as_str();
    if let Some(planned) = a.material.as_deref()
        && planned != set
    {
        let status = match depth {
            Depth::Quick => Status::Pending,
            Depth::Stage | Depth::Full => Status::Failed,
        };
        let detail = format!("it is set to {set}, and the plan says {planned}: set_target sets it");
        return Check::new(id, status, None, Some(detail));
    }
    let lying = match acw_checks::orientation::Lying::of(&result) {
        Ok(lying) => lying,
        // How the part lies is the user's choice too, and the check of the
        // part says so as well (F-506).
        Err(err @ acw_checks::Error::Lost(_)) => {
            return unchecked(format!("part {part:?}: {err}"));
        }
        Err(_) => return Check::failed(id, None, format!("part {part:?} has no body")),
    };
    let fit = lying.fit(&target.printer.usable);
    // NF-12: the name of a printer imported from a slicer came from the
    // slicer's file, so the verdict calls it the imported printer.
    let printer = target.printer.label();
    let problem = || fit.problem().map(|p| format!("on the {printer}, {p}"));
    match fit.verdict {
        // A part that fits only once turned says so.
        VolumeVerdict::Fits => Check::new(id, Status::Passed, None, fit.note()),
        VolumeVerdict::TooBig => Check::new(id, Status::Failed, None, problem()),
        VolumeVerdict::Zones => Check::new(id, Status::Unchecked, None, problem()),
    }
}

fn hole(
    a: &Assertion,
    part: &str,
    state: &ProjectState,
    result: &Value,
    gate: &mut Gate,
    depth: Depth,
) -> Check {
    let id = a.id.as_str();
    let Some(feature) = a.feature.as_ref().map(|f| f.as_str()) else {
        return Check::failed(id, None, "a hole assertion names its feature");
    };
    let found = state
        .part(part)
        .and_then(|graph| graph["features"].as_array())
        .and_then(|features| features.iter().find(|f| f["id"] == feature));
    let Some(found) = found else {
        // After a step, a feature a later step makes is not there yet.
        if depth == Depth::Quick {
            return Check::new(
                id,
                Status::Pending,
                None,
                Some(format!("feature {feature:?} is not built yet")),
            );
        }
        return Check::failed(
            id,
            None,
            format!("part {part:?} has no feature {feature:?}"),
        );
    };
    if found["suppressed"] == true {
        return Check::failed(id, None, format!("feature {feature:?} is suppressed"));
    }
    // The holes the feature makes, by point, each with its wall's name.
    let names = final_names(result);
    let Some(holes) = holes_of(state, part, found, &names) else {
        return Check::failed(
            id,
            None,
            format!(
                "feature {feature:?} is of type {} and makes no holes: a hole is an add_hole \
                 feature, an extrude that cuts circles, or the hole end of a pin",
                found["type"].as_str().unwrap_or("unknown")
            ),
        );
    };
    // An extrude cuts plain holes, and a pin's hole has a kind of its own;
    // neither has a size.
    let (kind, size) = match found["type"].as_str() {
        Some("hole") => (found["kind"].as_str(), found["size"].as_str()),
        Some("extrude") => (Some("plain"), None),
        _ => (Some("pin"), None),
    };
    if let Some(want) = a.hole_kind {
        let want = serde_json::to_value(want).unwrap_or_default();
        let want = want.as_str().unwrap_or_default();
        if kind != Some(want) {
            return Check::failed(
                id,
                None,
                format!(
                    "feature {feature:?} makes {} holes, and the plan says {want}",
                    kind.unwrap_or("unknown")
                ),
            );
        }
    }
    if let Some(want) = &a.size
        && size != Some(want.as_str())
    {
        return Check::failed(
            id,
            None,
            format!(
                "feature {feature:?} has size {}, and the plan says {}",
                size.unwrap_or("none"),
                want.as_str()
            ),
        );
    }
    // The holes the assertion is about: the one at its point, or every
    // hole of the feature. Each must be built: its wall is in the part.
    let walls: Vec<String> = match &a.point {
        Some(point) => holes
            .iter()
            .filter(|(p, _)| p == point.as_str())
            .map(|(_, wall)| wall.clone())
            .collect(),
        None => holes.iter().map(|(_, wall)| wall.clone()).collect(),
    };
    let missing = match &a.point {
        Some(point) if walls.is_empty() => Some(point.as_str()),
        _ => holes
            .iter()
            .find(|(_, wall)| walls.contains(wall) && !names.contains(wall))
            .map(|(p, _)| p.as_str()),
    };
    if let Some(point) = missing {
        return Check::failed(
            id,
            None,
            format!("feature {feature:?} made no hole at point {point:?}"),
        );
    }
    if walls.is_empty() {
        return Check::failed(id, None, format!("feature {feature:?} made no hole"));
    }
    if a.min_mm.is_none() && a.max_mm.is_none() {
        return Check::passed(id, None);
    }
    if depth == Depth::Quick {
        return Check::new(
            id,
            Status::Pending,
            None,
            Some("the diameter is measured when the build is done".into()),
        );
    }
    // Each hole is measured: circles cut by one extrude may differ. The
    // first hole out of bounds fails the check.
    let mut diameters = Vec::new();
    for wall in &walls {
        let measure = json!({ "what": "radius", "refs": [{ "face": wall, "expect": "all" }] });
        let diameter = match gate.query(state, part, measure) {
            Ok(found) => match found["radius_mm"].as_f64() {
                Some(radius) => 2.0 * radius,
                None => {
                    return Check::failed(
                        id,
                        None,
                        format!("the kernel gave no radius for {wall}"),
                    );
                }
            },
            Err(err) => {
                return Check::failed(
                    id,
                    None,
                    format!("{wall} could not be measured: {}", err.message),
                );
            }
        };
        let check = bounded(id, diameter, a, &format!("the diameter of {wall}"));
        if check.status == Status::Failed {
            return check;
        }
        diameters.push(diameter);
    }
    let (low, high) = diameters
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), d| {
            (lo.min(*d), hi.max(*d))
        });
    if high - low <= SLACK_MM {
        Check::passed(id, Some(low))
    } else {
        Check::new(
            id,
            Status::Passed,
            None,
            Some(format!(
                "the diameters of its holes run from {} to {} mm",
                round(low),
                round(high)
            )),
        )
    }
}

/// How far the face the assertion measures to is from the one it measures
/// from: the shortest distance between the two for a `clearance`, or from
/// the middle of a hole for an `axis_distance`.
fn apart(a: &Assertion, part: &str, state: &ProjectState, gate: &mut Gate, depth: Depth) -> Check {
    let id = a.id.as_str();
    let (Some(from), Some(to)) = (&a.reference, &a.to) else {
        return Check::failed(id, None, "the assertion names two faces");
    };
    if depth == Depth::Quick {
        return Check::new(
            id,
            Status::Pending,
            None,
            Some("the distance is measured when the build is done".into()),
        );
    }
    let (from, to) = (from.as_str(), to.as_str());
    let other = a.to_part.as_ref().map_or(part, |other| other.as_str());
    let of_other = if other == part {
        String::new()
    } else {
        format!(" of {other}")
    };
    let what = match a.kind {
        AssertionKind::AxisDistance => format!("the distance from the middle of {from} to {to}"),
        _ => format!("the distance from {from} to {to}"),
    };
    let what = format!("{what}{of_other}");
    let refs = json!([
        { "face": named(state, part, from), "expect": "all" },
        { "face": named(state, other, to), "expect": "all" },
    ]);
    let quantity = match a.kind {
        AssertionKind::AxisDistance => "axis_distance",
        _ => "distance",
    };
    let measured = if other == part {
        gate.query(state, part, json!({ "what": quantity, "refs": refs }))
            .map(|found| found["distance_mm"].as_f64())
    } else {
        between(state, gate, [part, other], quantity, &refs)
    };
    match measured {
        Ok(Some(distance)) => bounded(id, distance, a, &what),
        Ok(None) => Check::failed(id, None, "the kernel gave no distance"),
        Err(err) => {
            let mut why = format!("{what} could not be measured: {}", err.message);
            if err.code == ErrorCode::RefNotFound {
                for (face, of) in [(from, part), (to, other)] {
                    if let Some(hint) = elsewhere(state, gate, of, face) {
                        why.push_str(". ");
                        why.push_str(&hint);
                    }
                }
            }
            Check::failed(id, None, why)
        }
    }
}

/// The face name behind `face` of `part`: an alias points at one, and the
/// worker knows only face names.
fn named(state: &ProjectState, part: &str, face: &str) -> String {
    state
        .part(part)
        .and_then(|graph| graph["aliases"].as_object())
        .and_then(|aliases| aliases.get(face))
        .and_then(Value::as_str)
        .unwrap_or(face)
        .to_string()
}

/// The most ways two parts that stand in several places are measured
/// against each other: four wheels against the parts of four corners, twice.
const MAX_PAIRS: usize = 32;

/// `quantity` from the first reference, a face of the first part, to the
/// second, a face of the second, with both parts where they stand (F-111). A
/// part may stand in several places: then it is the smallest of all, since a
/// gap is where the two come closest.
fn between(
    state: &ProjectState,
    gate: &mut Gate,
    parts: [&str; 2],
    quantity: &str,
    refs: &Value,
) -> Result<Option<f64>, ToolError> {
    if state.part(parts[1]).is_none() {
        return Err(ToolError::invalid(
            "to_part",
            format!("there is no part {:?}", parts[1]),
        ));
    }
    let mut places: [Vec<&str>; 2] = [Vec::new(), Vec::new()];
    for (part, places) in parts.iter().zip(&mut places) {
        places.extend(
            state
                .placements()
                .filter(|(_, placement)| placement.part == *part)
                .map(|(place, _)| place),
        );
        if places.is_empty() {
            return Err(ToolError::invalid(
                "to_part",
                format!("{part} does not stand in the project yet: place it with place_part"),
            ));
        }
    }
    let [from, to] = places;
    if from.len() * to.len() > MAX_PAIRS {
        return Err(ToolError::invalid(
            "to_part",
            format!(
                "the two parts stand in {} and {} places, and a check measures {MAX_PAIRS} pairs \
                 of places at most",
                from.len(),
                to.len()
            ),
        ));
    }
    let mut smallest: Option<f64> = None;
    for (place, to_place) in from.iter().flat_map(|a| to.iter().map(move |b| (a, b))) {
        let input: MeasureInput = serde_json::from_value(json!({
            "part": parts[0], "what": quantity, "refs": refs,
            "place": place, "to_part": parts[1], "to_place": to_place,
        }))
        .map_err(|err| ToolError::invalid("refs", err.to_string()))?;
        let measured = gate.measure_part(state, &input)?;
        if let Some(distance) = measured.measure.get("distance_mm").and_then(Value::as_f64) {
            smallest = Some(smallest.map_or(distance, |least| least.min(distance)));
        }
    }
    Ok(smallest)
}

/// The most parts a hint names.
const MAX_HINTS: usize = 3;

/// Where else in the project `face` is a face of, when `part` has none of
/// that name: the plan then forgot to say which part it means.
fn elsewhere(state: &ProjectState, gate: &mut Gate, part: &str, face: &str) -> Option<String> {
    let mut has = |id: &str| {
        let name = named(state, id, face);
        gate.rebuilt(state, id)
            .ok()
            .flatten()
            .is_some_and(|result| {
                final_names(&result).contains(&name) || all_names(&result).contains(&name)
            })
    };
    if has(part) {
        return None;
    }
    let others: Vec<String> = state
        .part_ids()
        .filter(|id| *id != part && has(id))
        .take(MAX_HINTS)
        .map(str::to_string)
        .collect();
    (!others.is_empty()).then(|| {
        format!(
            "{part} has no face {face}, but {} has: a face of another part goes in `to`, and \
             that part in `to_part`",
            others.join(", ")
        )
    })
}

/// The holes `feature` makes, as (point id, wall name): an add_hole
/// feature's or a pin's hole end's `<id>[<point>].wall` for each of its
/// points, or an extrude cut's `<id>.side[<circle>]` for each circle of its
/// profile (Appendix B, 5.1). Whether each was built is for the caller to
/// see in the part's names. Points that come from elsewhere, such as an
/// interface, are known only by the names the rebuild carries. `None` for a
/// feature that makes no holes. A plain hole may also be an extrude that
/// cuts circles.
fn holes_of(
    state: &ProjectState,
    part: &str,
    feature: &Value,
    names: &[String],
) -> Option<Vec<(String, String)>> {
    let id = feature["id"].as_str()?;
    let sketch = |sid: &str| {
        state
            .part(part)?
            .get("features")?
            .as_array()?
            .iter()
            .find(|f| f["id"] == sid && f["type"] == "sketch")
            .cloned()
    };
    let entities = |sketch: &Value, kind: &str| -> Vec<String> {
        sketch["entities"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|e| e.get(kind).is_some())
            .filter_map(|e| e["id"].as_str().map(str::to_string))
            .collect()
    };
    let kind = feature["type"].as_str()?;
    let pin_hole = matches!(kind, "pin" | "alignment_pin") && feature["end"] == "hole";
    match kind {
        _ if kind == "hole" || pin_hole => {
            let points: Vec<String> = match &feature["at"] {
                Value::Array(points) => points
                    .iter()
                    .filter_map(|p| p["id"].as_str().map(str::to_string))
                    .collect(),
                Value::Object(at) if at.get("sketch").is_some_and(Value::is_string) => {
                    let sid = at["sketch"].as_str().unwrap_or_default();
                    entities(&sketch(sid)?, "point")
                }
                _ => {
                    let prefix = format!("{id}[");
                    names
                        .iter()
                        .filter_map(|name| {
                            let point = name.strip_prefix(&prefix)?.strip_suffix("].wall")?;
                            Some(point.to_string())
                        })
                        .collect()
                }
            };
            Some(
                points
                    .into_iter()
                    .map(|p| {
                        let wall = format!("{id}[{p}].wall");
                        (p, wall)
                    })
                    .collect(),
            )
        }
        "extrude" if feature["operation"] == "cut" => {
            let circles = entities(&sketch(feature["profile"].as_str()?)?, "circle");
            if circles.is_empty() {
                return None;
            }
            Some(
                circles
                    .into_iter()
                    .map(|c| {
                        let wall = format!("{id}.side[{c}]");
                        (c, wall)
                    })
                    .collect(),
            )
        }
        _ => None,
    }
}

/// Whether `measured` lies within the assertion's bounds, give or take
/// [`SLACK_MM`].
fn bounded(id: &str, measured: f64, a: &Assertion, what: &str) -> Check {
    let low = a.min_mm.is_some_and(|min| measured < min - SLACK_MM);
    let high = a.max_mm.is_some_and(|max| measured > max + SLACK_MM);
    if !low && !high {
        return Check::passed(id, Some(measured));
    }
    let wanted = match (a.min_mm, a.max_mm) {
        (Some(min), Some(max)) => format!("{min} to {max} mm"),
        (Some(min), None) => format!("at least {min} mm"),
        (None, Some(max)) => format!("at most {max} mm"),
        (None, None) => String::new(),
    };
    Check::failed(
        id,
        Some(measured),
        format!("{what} is {} mm; the plan wants {wanted}", round(measured)),
    )
}

/// A length as people read it: to the thousandth of a millimetre.
pub(crate) fn round(mm: f64) -> String {
    let text = format!("{mm:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".into()
    } else {
        text.into()
    }
}

/// The face names the part has at the end of its rebuild: what its bodies
/// carry. A result without the bodies' names falls back to the names each
/// feature made.
fn final_names(result: &Value) -> Vec<String> {
    let bodies = result["bodies"].as_object();
    let carried: Option<Vec<String>> = bodies.and_then(|bodies| {
        let mut names = std::collections::BTreeSet::new();
        let mut any = false;
        for body in bodies.values() {
            let Some(counts) = body["names"].as_object() else {
                continue;
            };
            any = true;
            for (name, count) in counts {
                if count.as_u64().is_none_or(|n| n > 0) {
                    names.insert(name.clone());
                }
            }
        }
        any.then(|| names.into_iter().collect())
    });
    carried.unwrap_or_else(|| {
        let mut names = all_names(result);
        names.sort();
        names
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_read_to_the_thousandth() {
        assert_eq!(round(240.0), "240");
        assert_eq!(round(3.25), "3.25");
        assert_eq!(round(0.0001), "0");
        assert_eq!(round(-0.0001), "0");
        assert_eq!(round(39.99999), "40");
    }

    #[test]
    fn a_verdict_is_done_only_when_every_check_passed() {
        let verdict = |statuses: &[Status]| Verdict {
            checks: statuses
                .iter()
                .map(|s| Check::new("a", *s, None, None))
                .collect(),
        };
        assert!(verdict(&[Status::Passed, Status::Passed]).passed());
        assert!(!verdict(&[]).passed());
        assert!(verdict(&[Status::Passed, Status::Warned]).passed());
        assert!(!verdict(&[Status::Passed, Status::Warned]).failed());
        assert!(!verdict(&[Status::Passed, Status::Unchecked]).passed());
        assert!(!verdict(&[Status::Passed, Status::Unchecked]).failed());
        assert!(!verdict(&[Status::Pending]).passed());
        assert!(verdict(&[Status::Passed, Status::Failed]).failed());
    }
}

//! `correct_checks@1`: another range or another face for checks of the plan
//! that failed although the part is right (F-204, AD-18). The user decides
//! on each.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::submit_plan::{Assertion, AssertionKind, SubmitPlanInput};
use crate::types::*;

/// The most checks one call corrects.
pub const MAX_CORRECTIONS: usize = 8;

/// The two ways to measure how far one face is from another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum DistanceKind {
    Clearance,
    AxisDistance,
}

impl From<DistanceKind> for AssertionKind {
    fn from(kind: DistanceKind) -> Self {
        match kind {
            DistanceKind::Clearance => Self::Clearance,
            DistanceKind::AxisDistance => Self::AxisDistance,
        }
    }
}

// A correction of one check. The model says what it is to be instead and
// why; what the part measures comes from the core alone (AD-18).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct CorrectedCheck {
    /// The check's id. What you leave out stays as planned.
    pub id: Id,
    /// The new range whole: a bound left out is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_mm: Option<f64>,
    /// axis_distance measures a clearance from the hole's middle instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<DistanceKind>,
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<FaceName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<FaceName>,
    // The part `to` is of, when another: as in the plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_part: Option<Id>,
    /// What was wrong with the check, for the user.
    pub reason: Text<10, 300>,
}

impl CorrectedCheck {
    /// The assertion `old` with the correction in it, or why there is
    /// nothing to correct. Whether it still follows the plan's rules is for
    /// [`SubmitPlanInput::corrected`].
    fn on(&self, old: &Assertion) -> Result<Assertion, String> {
        let id = old.id.as_str();
        if matches!(
            old.kind,
            AssertionKind::NoCollisions | AssertionKind::MovesFreely
        ) {
            return Err(format!(
                "{id} is a {} check, and what collides does so whatever the plan says: move the \
                 parts, or change them",
                old.kind.name()
            ));
        }
        if old.kind == AssertionKind::CanBeAssembled {
            return Err(format!(
                "{id} is a can_be_assembled check, and what cannot be put in cannot whatever the \
                 plan says: move the parts, or change them"
            ));
        }
        if !old.kind.is_measured_in_mm() {
            return Err(format!(
                "{id} is a {} check: it has no range and no face to correct, so fix the part. \
                 Only the user can accept what a print check finds (F-900)",
                old.kind.name()
            ));
        }
        let mut new = old.clone();
        if self.min_mm.is_some() || self.max_mm.is_some() {
            (new.min_mm, new.max_mm) = (self.min_mm, self.max_mm);
        }
        if let Some(kind) = self.kind {
            if !old.kind.is_between_faces() {
                return Err(format!(
                    "{id} is a {} check, and only a clearance becomes an axis_distance",
                    old.kind.name()
                ));
            }
            new.kind = kind.into();
        }
        if let Some(face) = &self.reference {
            new.reference = Some(face.clone());
        }
        if let Some(face) = &self.to {
            new.to = Some(face.clone());
        }
        if let Some(part) = &self.to_part {
            // The check's own part is no other one.
            new.to_part = (Some(part) != old.part.as_ref()).then(|| part.clone());
        }
        if new == *old {
            return Err(format!(
                "this is {id} as the plan has it: give the range or the face it should have had"
            ));
        }
        Ok(new)
    }
}

impl SubmitPlanInput {
    /// The assertion the correction makes of the plan's own, held to the
    /// same rules as the plan was. A check can be corrected and never
    /// dropped: the plan keeps every id.
    pub fn corrected(&self, correction: &CorrectedCheck) -> Result<Assertion, String> {
        let id = correction.id.as_str();
        let mut plan = self.clone();
        let Some(check) = plan.assertions.iter_mut().find(|a| a.id == correction.id) else {
            let ids: Vec<&str> = self.assertions.iter().map(|a| a.id.as_str()).collect();
            return Err(format!(
                "the plan has no check {id:?} of its own to correct; its checks are {}",
                ids.join(", ")
            ));
        };
        let new = correction.on(check)?;
        *check = new.clone();
        plan.validate()
            .map_err(|problem| format!("{id} cannot become that: {}", problem.message))?;
        Ok(new)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CorrectChecksInput {
    pub checks: List<CorrectedCheck, 1, MAX_CORRECTIONS>,
}

impl Validate for CorrectChecksInput {
    fn validate(&self) -> Result<(), Problem> {
        let mut seen = std::collections::BTreeSet::new();
        for (i, check) in self.checks.iter().enumerate() {
            if !seen.insert(check.id.as_str()) {
                return Err(Problem::new(
                    format!("checks[{i}].id"),
                    format!("the check {:?} is corrected twice", check.id.as_str()),
                ));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChecksProposed {
    /// The checks whose correction holds on the build and waits for the user
    pub proposed: Vec<Id>,
}

pub struct CorrectChecks;

impl Tool for CorrectChecks {
    const SPEC: ToolSpec = ToolSpec {
        name: "correct_checks",
        version: 1,
        group: Group::Project,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "Another range or face for a check of the plan that fails though the part is right (F-204, AD-18). It has to hold on the build as it is, and the user decides.",
        requirements: &["F-204"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = CorrectChecksInput;
    type Measure = ChecksProposed;

    fn example() -> Example {
        Example {
            input: json!({
                "checks": [
                    {
                        "id": "length",
                        "min_mm": 80.9,
                        "max_mm": 81.1,
                        "reason": "I left out the eyes at both ends: 4.5 + 70 + 6.5 mm is 81 mm"
                    }
                ]
            }),
            measure: json!({ "proposed": ["length"] }),
            warnings: vec![],
        }
    }
}

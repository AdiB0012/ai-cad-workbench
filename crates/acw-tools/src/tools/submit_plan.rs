//! `submit_plan@1`: the plan card, with the assertions the core checks in Verify (F-204, AD-18).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

/// What an assertion checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum AssertionKind {
    Size,
    Hole,
    Clearance,
    ChecksPass,
    FitsTarget,
}

/// One thing the result must show, as data the core measures; the model
/// never marks its own work as done (AD-18).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Assertion {
    pub id: Id,
    pub kind: AssertionKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<Id>,
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<FaceName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<BaseAxis>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hole_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
}

impl Assertion {
    /// An assertion Verify can measure, so it can fail (AD-18): every kind
    /// names its part, and each kind the fields it is checked by.
    fn measurable(&self) -> Result<(), (&'static str, &'static str)> {
        if self.part.is_none() {
            return Err(("part", "an assertion names the part it is about"));
        }
        let bound = self.min_mm.is_some() || self.max_mm.is_some();
        let hole_fields = self.hole_kind.is_some() || self.size.is_some();
        match self.kind {
            AssertionKind::Size => {
                if self.axis.is_none() {
                    return Err(("axis", "a size assertion names the axis it measures"));
                }
                if !bound {
                    return Err(("", "a size assertion needs min_mm, max_mm or both"));
                }
                if hole_fields {
                    return Err(("", "hole_kind and size belong to a hole assertion"));
                }
            }
            AssertionKind::Hole => {
                if self.reference.is_none() {
                    return Err(("ref", "a hole assertion names the hole's face"));
                }
                if !hole_fields && !bound {
                    return Err((
                        "",
                        "a hole assertion needs hole_kind, size, min_mm or max_mm",
                    ));
                }
            }
            AssertionKind::Clearance => {
                if self.reference.is_none() {
                    return Err(("ref", "a clearance assertion names the face it is from"));
                }
                if self.min_mm.is_none() {
                    return Err(("min_mm", "a clearance assertion needs min_mm"));
                }
                if hole_fields {
                    return Err(("", "hole_kind and size belong to a hole assertion"));
                }
            }
            AssertionKind::ChecksPass | AssertionKind::FitsTarget => {
                if bound || hole_fields || self.axis.is_some() || self.reference.is_some() {
                    return Err((
                        "",
                        "this assertion is about the whole part and takes no measurement fields",
                    ));
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SubmitPlanInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<Text<0, 500>>,
    pub steps: List<Text<3, ANY>, 1, ANY>,
    pub assertions: List<Assertion, 1, ANY>,
}

impl Validate for SubmitPlanInput {
    fn validate(&self) -> Result<(), Problem> {
        let mut seen = std::collections::BTreeSet::new();
        for (i, a) in self.assertions.iter().enumerate() {
            if !seen.insert(a.id.as_str()) {
                return Err(Problem::new(
                    format!("assertions[{i}].id"),
                    format!("the assertion id {:?} is used twice", a.id.as_str()),
                ));
            }
            if let (Some(min), Some(max)) = (a.min_mm, a.max_mm)
                && min > max
            {
                return Err(Problem::new(
                    format!("assertions[{i}].min_mm"),
                    format!("min_mm {min} is above max_mm {max}"),
                ));
            }
            a.measurable().map_err(|(field, message)| {
                let at = format!("assertions[{i}]");
                let field = if field.is_empty() {
                    at
                } else {
                    format!("{at}.{field}")
                };
                Problem::new(field, message)
            })?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanSubmitted {
    /// The plan card's id
    pub plan: String,
}

pub struct SubmitPlan;

impl Tool for SubmitPlan {
    const SPEC: ToolSpec = ToolSpec {
        name: "submit_plan",
        version: 1,
        group: Group::Project,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "Plan phase: the plan card with parts, key dimensions, components and the assertions that prove success, as data the core evaluates in Verify (F-204, AD-18). The turn waits for the user's approval.",
        requirements: &["F-204"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::RefNotFound,
            ErrorCode::RefAmbiguous,
        ],
    };
    type Input = SubmitPlanInput;
    type Measure = PlanSubmitted;

    fn example() -> Example {
        Example {
            input: json!({
                "summary": "A chassis floor with servo rails",
                "steps": [
                    "Outline and floor",
                    "Rails and inserts"
                ],
                "assertions": [
                    {
                        "id": "length",
                        "kind": "size",
                        "part": "chassis",
                        "axis": "X",
                        "min_mm": 239.9,
                        "max_mm": 240.1
                    },
                    {
                        "id": "fits",
                        "kind": "fits_target",
                        "part": "chassis"
                    }
                ]
            }),
            measure: json!({
                "plan": "plan-0003"
            }),
            warnings: vec![],
        }
    }
}

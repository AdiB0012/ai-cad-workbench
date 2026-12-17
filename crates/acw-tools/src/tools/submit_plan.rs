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

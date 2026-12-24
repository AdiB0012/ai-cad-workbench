//! `set_clearance@1`: the air the user wants between any two placed parts
//! (F-112).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};

/// The widest clearance the project takes (mm). Past it, everything on the
/// bed is too close to everything else.
pub const WIDEST_MM: f64 = 100.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetClearanceInput {
    /// Parts nearer to each other than this are a finding of the collision
    /// check. Left out: only parts that overlap are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0, "maximum" = 100))]
    pub clearance_mm: Option<f64>,
}

impl Validate for SetClearanceInput {
    fn validate(&self) -> Result<(), Problem> {
        match self.clearance_mm {
            Some(mm) if !(mm > 0.0 && mm <= WIDEST_MM) => Err(Problem::new(
                "clearance_mm",
                format!("a clearance is above 0 and at most {WIDEST_MM} mm; leave it out for none"),
            )),
            _ => Ok(()),
        }
    }
}

/// What `set_clearance@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClearanceMeasure {
    /// The clearance now; none when only overlaps count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clearance_mm: Option<f64>,
}

pub struct SetClearance;

impl Tool for SetClearance {
    const SPEC: ToolSpec = ToolSpec {
        name: "set_clearance",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::NeverAi,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "The user sets how much air the project wants between any two placed parts, or that only an overlap counts.",
        requirements: &["F-112"],
        errors: &[ErrorCode::InvalidInput, ErrorCode::Denied],
    };
    type Input = SetClearanceInput;
    type Measure = ClearanceMeasure;

    fn example() -> Example {
        Example {
            input: json!({ "clearance_mm": 0.5 }),
            measure: json!({ "clearance_mm": 0.5 }),
            warnings: vec![],
        }
    }
}

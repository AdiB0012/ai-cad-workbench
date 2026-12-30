//! `nudge_part@1`: a part that stands on the skeleton goes a little further,
//! as when the battery is pushed to and fro for the car's balance (F-406).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::set_skeleton::PLACING_ERRORS;
use crate::types::Id;

/// The longest way in one go (mm): ten times the bed of a large printer.
pub const FURTHEST_MM: f64 = 3000.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NudgePartInput {
    /// Where the part stands.
    pub place: Id,
    /// How far, along the project's X, Y and Z.
    pub by_mm: [f64; 3],
}

impl Validate for NudgePartInput {
    fn validate(&self) -> Result<(), Problem> {
        for (i, mm) in self.by_mm.iter().enumerate() {
            if mm.is_nan() || mm.abs() > FURTHEST_MM {
                return Err(Problem::new(
                    format!("by_mm[{i}]"),
                    format!("a part goes at most {FURTHEST_MM} mm at a time"),
                ));
            }
        }
        if self.by_mm == [0.0; 3] {
            return Err(Problem::new("by_mm", "say how far the part goes"));
        }
        Ok(())
    }
}

/// What `nudge_part@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NudgeMeasure {
    pub place: String,
    pub part: String,
    /// How far it now is from what it stands on, as the project keeps it.
    pub offset: [String; 3],
}

pub struct NudgePart;

impl Tool for NudgePart {
    const SPEC: ToolSpec = ToolSpec {
        name: "nudge_part",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::NeverAi,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "The user pushes a part that stands on the skeleton along the project's axes. What its place follows, it still follows.",
        requirements: &["F-406", "F-119"],
        errors: &PLACING_ERRORS,
    };
    type Input = NudgePartInput;
    type Measure = NudgeMeasure;

    fn example() -> Example {
        Example {
            input: json!({ "place": "battery", "by_mm": [10.0, 0.0, 0.0] }),
            measure: json!({
                "place": "battery",
                "part": "battery",
                "offset": ["wheelbase / 3 + 10 mm", "0 mm", "2 mm"]
            }),
            warnings: vec![],
        }
    }
}

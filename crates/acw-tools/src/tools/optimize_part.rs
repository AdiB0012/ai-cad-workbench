//! `optimize_part@1`: lay a part down the best way and make every print fix
//! it still needs, as one change (F-505, F-506).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::check_printability::{CheckResult, PrintCheck};
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OptimizePartInput {
    pub part: Id,
}

impl Validate for OptimizePartInput {}

/// What `optimize_part@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Optimized {
    /// It prints well as it is, so nothing changed.
    pub already_good: bool,
    /// How it scored; left out when it could not lie as it was laid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Scores>,
    pub after: Scores,
    pub changes: Vec<OptimizedChange>,
    /// What stays as it is, and why, such as a size other parts depend on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_alone: Vec<String>,
    /// What the print checks still find.
    pub findings: Vec<CheckResult>,
}

/// How a part prints one way.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Scores {
    /// The face on the plate, or the direction of the model that points up.
    pub lies: String,
    /// 0 to 100, as score_orientations gives it.
    pub score: f64,
    pub support_mm3: f64,
}

/// One change that was made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct OptimizedChange {
    /// What it does, in one sentence.
    pub label: String,
    /// The check whose finding it is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<PrintCheck>,
}

pub struct OptimizePart;

impl Tool for OptimizePart {
    const SPEC: ToolSpec = ToolSpec {
        name: "optimize_part",
        version: 1,
        group: Group::Manufacturing,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Worker, Runs::Rules, Runs::Core],
        fit_critical: false,
        summary: "Optimize a finished part for printing: lay it the best way, then make every print fix it still needs (F-505, F-506).",
        requirements: &["F-505", "F-506"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::KernelFailed,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::CheckFailed,
        ],
    };
    type Input = OptimizePartInput;
    type Measure = Optimized;

    fn example() -> Example {
        Example {
            input: json!({ "part": "pump_holder" }),
            measure: json!({
                "already_good": false,
                "before": { "lies": "+Z", "score": 78.4, "support_mm3": 512.0 },
                "after": { "lies": "foot.end", "score": 91.2, "support_mm3": 0.0 },
                "changes": [
                    { "label": "Give bore a teardrop top", "check": "horizontal_hole" },
                    { "label": "Give the 4 edges the part stands on a chamfer of 0.4 mm" }
                ],
                "left_alone": [
                    "rib_sketch's width stays 0.6 mm: cover depends on wall too"
                ],
                "findings": []
            }),
            warnings: vec![],
        }
    }
}

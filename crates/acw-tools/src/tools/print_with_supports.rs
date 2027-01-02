//! `print_with_supports@1`: the user says that they print a part with
//! supports, or takes that back (F-900).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrintWithSupportsInput {
    pub part: Id,
    /// false takes it back, so what supports would hold counts as open again.
    pub supports: bool,
}

impl Validate for PrintWithSupportsInput {}

/// What `print_with_supports@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SupportsMeasure {
    pub supports: bool,
    /// The parts it is said of now: the part, and what follows it, such as
    /// its mirror image.
    pub parts: Vec<String>,
}

pub struct PrintWithSupports;

impl Tool for PrintWithSupports {
    const SPEC: ToolSpec = ToolSpec {
        name: "print_with_supports",
        version: 1,
        group: Group::Manufacturing,
        effect: Effect::Propose,
        risk: Risk::NeverAi,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "The user prints a part with supports, so what supports hold no longer holds it back: overhangs, bridges, holes on their side and places that start in mid-air. Or takes that back. Every other finding stays.",
        requirements: &["F-900", "F-504"],
        errors: &[ErrorCode::InvalidInput, ErrorCode::Denied],
    };
    type Input = PrintWithSupportsInput;
    type Measure = SupportsMeasure;

    fn example() -> Example {
        Example {
            input: json!({ "part": "wing_bracket", "supports": true }),
            measure: json!({ "supports": true, "parts": ["wing_bracket"] }),
            warnings: vec![],
        }
    }
}

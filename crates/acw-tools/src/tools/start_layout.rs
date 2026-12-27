//! `start_layout@1`: start an empty project from a proven layout (F-413).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_ready_part::Language;
use crate::types::Id;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartLayoutInput {
    /// Such as f1_pan_car.
    pub layout: Id,
    /// The language of its texts. Default: en.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<Language>,
}

impl Validate for StartLayoutInput {}

/// What the project holds now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayoutMeasure {
    pub layout: String,
    pub parameter_count: usize,
    /// Of the skeleton
    pub element_count: usize,
    pub slot_count: usize,
    pub interface_count: usize,
    pub rule_count: usize,
    /// The parts of its plan, none of which exists yet
    pub part_count: usize,
    pub open_question_count: usize,
}

pub struct StartLayout;

impl Tool for StartLayout {
    const SPEC: ToolSpec = ToolSpec {
        name: "start_layout",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        // The user picks what a new project starts from.
        risk: Risk::NeverAi,
        executor: &[Runs::Core, Runs::Rules],
        fit_critical: false,
        summary: "The user starts an empty project from a proven layout: its sizes, its skeleton, the slots for bought components, the interfaces, the rules and the open questions.",
        requirements: &["F-413", "F-411"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = StartLayoutInput;
    type Measure = LayoutMeasure;

    fn example() -> Example {
        Example {
            input: json!({ "layout": "f1_pan_car", "language": "en" }),
            measure: json!({
                "layout": "f1_pan_car",
                "parameter_count": 30,
                "element_count": 11,
                "slot_count": 5,
                "interface_count": 6,
                "rule_count": 8,
                "part_count": 13,
                "open_question_count": 8
            }),
            warnings: vec![],
        }
    }
}

//! `add_boolean@1`: add, cut or intersect a helper body into a body
//! (F-101; Appendix B, 4.3).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::types::*;

/// How the helper body meets the feature's body. A boolean never makes a
/// body, so it has no `new`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum BooleanOperation {
    Add,
    Cut,
    Intersect,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddBooleanInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    /// The body that changes. Default main.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    pub operation: BooleanOperation,
    /// The helper body, such as a cutter. The boolean uses it up.
    pub tool: Id,
}

impl Validate for AddBooleanInput {
    fn validate(&self) -> Result<(), Problem> {
        let body = self.body.as_ref().map_or("main", Id::as_str);
        if self.tool.as_str() == body {
            return Err(Problem::new(
                "tool",
                format!("{body:?} cannot be its own tool; the tool is another body"),
            ));
        }
        Ok(())
    }
}

pub struct AddBoolean;

impl Tool for AddBoolean {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_boolean",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Add, cut or intersect a helper body into a body; the helper body is used up.",
        requirements: &["F-101"],
        errors: &FEATURE_ERRORS,
    };
    type Input = AddBooleanInput;
    type Measure = FeatureMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "id": "wire_channel",
                "intent": "The wire channel is cut with the cutter body",
                "operation": "cut",
                "tool": "cutter"
            }),
            measure: json!({
                "volume_mm3": 61730.0,
                "volume_change_mm3": -120.0,
                "bbox_mm": {
                    "min": [-120.0, -50.0, 0.0],
                    "max": [120.0, 50.0, 11.0],
                    "size": [240.0, 100.0, 11.0]
                },
                "faces_made": []
            }),
            warnings: vec![],
        }
    }
}

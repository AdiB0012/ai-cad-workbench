//! `create_part@1`: add an empty part (F-100).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreatePartInput {
    /// The new part's id. It names its file, parts/<part>.feat.json.
    pub part: Id,
    /// What the user calls it, when its id does not read so, such as in
    /// another language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<DisplayName>,
}

impl Validate for CreatePartInput {}

/// What `create_part@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PartMeasure {
    pub part: String,
}

pub struct CreatePart;

impl Tool for CreatePart {
    const SPEC: ToolSpec = ToolSpec {
        name: "create_part",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "Add an empty part file. Its own manufacturing target, if it needs one, comes from set_target.",
        requirements: &["F-100", "D-03"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
        ],
    };
    type Input = CreatePartInput;
    type Measure = PartMeasure;

    fn example() -> Example {
        Example {
            input: json!({ "part": "motor_mount" }),
            measure: json!({ "part": "motor_mount" }),
            warnings: vec![],
        }
    }
}

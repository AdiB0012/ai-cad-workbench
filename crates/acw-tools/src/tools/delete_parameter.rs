//! `delete_parameter@1`: remove a parameter nothing uses (F-102, F-107).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::Id;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteParameterInput {
    pub name: Id,
}

impl Validate for DeleteParameterInput {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeletedParameter {
    pub name: String,
    /// The expression it held.
    pub value: String,
}

pub struct DeleteParameter;

impl Tool for DeleteParameter {
    const SPEC: ToolSpec = ToolSpec {
        name: "delete_parameter",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "Remove a parameter that nothing uses.",
        requirements: &["F-102", "F-107"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = DeleteParameterInput;
    type Measure = DeletedParameter;

    fn example() -> Example {
        Example {
            input: json!({ "name": "floor_t" }),
            measure: json!({ "name": "floor_t", "value": "3 mm" }),
            warnings: vec![],
        }
    }
}

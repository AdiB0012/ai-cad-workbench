//! `rename_parameter@1`: give a parameter another name (F-102, F-107).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::Id;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenameParameterInput {
    pub name: Id,
    /// The new name.
    pub to: Id,
}

impl Validate for RenameParameterInput {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenamedParameter {
    pub name: String,
    pub was: String,
    /// The features that use the parameter, as `part/feature`.
    pub used_by: Vec<String>,
    /// The other parameters whose expressions use it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<String>,
    /// The skeleton's elements that use it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub elements: Vec<String>,
    /// The interfaces that use it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interfaces: Vec<String>,
    /// The places whose offset or turn uses it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub places: Vec<String>,
    /// The moving joints that go as far as it says.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joints: Vec<String>,
    /// The rules of the project's layout that use it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<String>,
    /// The slots of the project's layout whose offset or turn uses it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<String>,
}

pub struct RenameParameter;

impl Tool for RenameParameter {
    const SPEC: ToolSpec = ToolSpec {
        name: "rename_parameter",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "Rename a parameter everywhere it is used.",
        requirements: &["F-102", "F-107", "F-117"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = RenameParameterInput;
    type Measure = RenamedParameter;

    fn example() -> Example {
        Example {
            input: json!({ "name": "floor_t", "to": "floor_thickness" }),
            measure: json!({
                "name": "floor_thickness",
                "was": "floor_t",
                "used_by": ["chassis/floor"]
            }),
            warnings: vec![],
        }
    }
}

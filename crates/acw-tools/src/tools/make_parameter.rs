//! `make_parameter@1`: turn a number of a feature into a parameter (F-102,
//! F-107).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::ParameterUnit;
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::types::{Id, Intent};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MakeParameterInput {
    pub part: Id,
    /// The feature that holds the number.
    pub id: Id,
    /// Where the number stands, such as distance_mm or
    /// entities[right].line.from_mm[0].
    #[schemars(length(min = 1))]
    pub field: String,
    pub name: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<Intent>,
}

impl Validate for MakeParameterInput {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MadeParameter {
    pub value_resolved: f64,
    pub unit: ParameterUnit,
    /// The feature that uses it, as `part/feature`.
    pub used_by: Vec<String>,
    /// The numbers of the feature that follow the parameter now.
    pub fields: Vec<String>,
}

pub struct MakeParameter;

impl Tool for MakeParameter {
    const SPEC: ToolSpec = ToolSpec {
        name: "make_parameter",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Turn a number of a feature into a named parameter. Its numbers in line follow; nothing moves.",
        requirements: &["F-102", "F-107"],
        errors: &FEATURE_ERRORS,
    };
    type Input = MakeParameterInput;
    type Measure = MadeParameter;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "id": "floor",
                "field": "distance_mm",
                "name": "floor_t"
            }),
            measure: json!({
                "value_resolved": 3.0,
                "unit": "mm",
                "used_by": ["chassis/floor"],
                "fields": ["distance_mm"]
            }),
            warnings: vec![],
        }
    }
}

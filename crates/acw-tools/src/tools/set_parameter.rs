//! `set_parameter@1`: create or change a named parameter (F-102).

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, de};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::{Id, Intent};

pub struct SetParameter;

/// An expression with units, as the user or the model wrote it. Whether it
/// parses and its units fit is the core's to say (`acw-core`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Expression(String);

impl Expression {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for Expression {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        // Appendix A asks for at least one character; the core's parser
        // says whether the text is an expression (acw-core).
        if text.is_empty() {
            return Err(de::Error::custom("the value is empty"));
        }
        Ok(Self(text))
    }
}

impl JsonSchema for Expression {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        "expression".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "minLength": 1,
            "description": "An expression with units, such as \"3 mm\" or \"wheelbase / 2\""
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetParameterInput {
    pub name: Id,
    pub value: Expression,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<Intent>,
}

impl Validate for SetParameterInput {}

/// The unit a parameter resolves to: a length, an angle or a plain number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(inline)]
pub enum ParameterUnit {
    #[serde(rename = "mm")]
    Mm,
    #[serde(rename = "deg")]
    Deg,
    #[serde(rename = "1")]
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ParameterMeasure {
    pub value_resolved: f64,
    pub unit: ParameterUnit,
    /// The features that use the parameter, as `part/feature`.
    pub used_by: Vec<String>,
    /// The elements of the skeleton that use it (F-117); left out when none
    /// does. The parts they move are in the result's `moves`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub elements: Vec<String>,
    /// The interfaces that use it (F-118); left out when none does.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interfaces: Vec<String>,
    /// The places whose offset or turn uses it; left out when none does.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub places: Vec<String>,
    /// The moving joints that go as far as it says; left out when none does.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joints: Vec<String>,
}

/// The name of the tool.
pub(crate) const NAME: &str = "set_parameter";

impl Tool for SetParameter {
    const SPEC: ToolSpec = ToolSpec {
        name: NAME,
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "Create or change a named parameter with units, as a value or an expression. Everything that uses it follows.",
        requirements: &["F-102", "F-107", "F-119"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::RefNotFound,
            ErrorCode::RefAmbiguous,
            ErrorCode::KernelFailed,
            ErrorCode::WorkerCrashed,
        ],
    };
    type Input = SetParameterInput;
    type Measure = ParameterMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "name": "floor_t",
                "value": "3 mm",
                "intent": "Floor thickness for a stiff pan"
            }),
            measure: json!({ "value_resolved": 3.0, "unit": "mm", "used_by": ["chassis/floor"] }),
            warnings: vec![],
        }
    }
}

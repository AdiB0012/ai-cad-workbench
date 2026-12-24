//! `set_name@1`: say what a part or a feature is called (D-03, F-107;
//! Appendix B, 4.1).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::{DisplayName, Id};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetNameInput {
    pub part: Id,
    /// The feature to name. Leave it out to name the part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Id>,
    /// Leave it out to go back to the name the id reads as.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<DisplayName>,
}

impl Validate for SetNameInput {}

/// What `set_name@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NameMeasure {
    /// What it is called now.
    pub name: String,
    /// What it was called before.
    pub was: String,
}

pub struct SetName;

impl Tool for SetName {
    const SPEC: ToolSpec = ToolSpec {
        name: "set_name",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "Say what a part or a feature is called. Its id and its shape stay.",
        requirements: &["D-03", "F-107"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = SetNameInput;
    type Measure = NameMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "id": "strap_holes",
                "name": "Holes for the battery strap"
            }),
            measure: json!({
                "name": "Holes for the battery strap",
                "was": "Strap holes"
            }),
            warnings: vec![],
        }
    }
}

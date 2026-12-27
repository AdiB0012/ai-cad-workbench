//! `change_variant@1`: give a variant another name, or take it off the list
//! (F-114).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::{DisplayName, Id};

/// One of `name` and `remove`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangeVariantInput {
    pub variant: Id,
    /// What it is called from now on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<DisplayName>,
    /// Takes it off the list. Its versions stay. The open one cannot go.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub remove: bool,
}

impl Validate for ChangeVariantInput {
    fn validate(&self) -> Result<(), Problem> {
        if self.name.is_some() == self.remove {
            return Err(Problem::new("name", "give a name, or remove the variant"));
        }
        Ok(())
    }
}

/// What `change_variant@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangedVariant {
    /// What it is called now; none when it is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// What it was called before.
    pub was: String,
}

pub struct ChangeVariant;

impl Tool for ChangeVariant {
    const SPEC: ToolSpec = ToolSpec {
        name: "change_variant",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        risk: Risk::NeverAi,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "The user gives a variant another name, or takes it off the list. No design changes, and the variant's versions stay.",
        requirements: &["F-114"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = ChangeVariantInput;
    type Measure = ChangedVariant;

    fn example() -> Example {
        Example {
            input: json!({ "variant": "short_nose", "name": "Short nose, 2 mm wall" }),
            measure: json!({ "name": "Short nose, 2 mm wall", "was": "Short nose" }),
            warnings: vec![],
        }
    }
}

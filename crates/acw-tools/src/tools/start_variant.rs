//! `start_variant@1`: another idea for the same project, from a kept version
//! (F-114).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::open_version::version_id;
use crate::types::DisplayName;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartVariantInput {
    pub name: DisplayName,
    /// The version it starts from. Left out: the project as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex(pattern = "^[0-9][0-9TZ-]*$"), length(max = 40))]
    pub from: Option<String>,
}

impl Validate for StartVariantInput {
    fn validate(&self) -> Result<(), Problem> {
        self.from
            .as_deref()
            .map_or(Ok(()), |from| version_id("from", from))
    }
}

/// What `start_variant@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartedVariant {
    /// The new variant's id. It is open now.
    pub variant: String,
    /// The version it starts from.
    pub from: String,
    /// The version that holds the design that was open before.
    pub kept: String,
}

pub struct StartVariant;

impl Tool for StartVariant {
    const SPEC: ToolSpec = ToolSpec {
        name: "start_variant",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        risk: Risk::NeverAi,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "The user starts a variant from a kept version and opens it. The design that was open before stays in a version of its own.",
        requirements: &["F-114"],
        errors: &[ErrorCode::InvalidInput, ErrorCode::Denied],
    };
    type Input = StartVariantInput;
    type Measure = StartedVariant;

    fn example() -> Example {
        Example {
            input: json!({ "name": "Short nose", "from": "2026-12-27T17-20-11Z" }),
            measure: json!({
                "variant": "short_nose",
                "from": "2026-12-27T17-20-11Z",
                "kept": "2026-12-27T18-02-45Z"
            }),
            warnings: vec![],
        }
    }
}

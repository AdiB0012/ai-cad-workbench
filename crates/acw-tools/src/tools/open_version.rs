//! `open_version@1`: go back to a kept version (F-114, F-209).

use acw_core::variants::is_version_id;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenVersionInput {
    /// The version's id: the time it was kept.
    #[schemars(regex(pattern = "^[0-9][0-9TZ-]*$"), length(max = 40))]
    pub version: String,
}

/// Says at `field` that `version` is no version's id.
pub(crate) fn version_id(field: &str, version: &str) -> Result<(), Problem> {
    if is_version_id(version) {
        return Ok(());
    }
    Err(Problem::new(
        field,
        "a version's id is the time it was kept, such as 2026-12-27T17-20-11Z",
    ))
}

impl Validate for OpenVersionInput {
    fn validate(&self) -> Result<(), Problem> {
        version_id("version", &self.version)
    }
}

/// What `open_version@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenedVersion {
    /// The version the project's design comes from now.
    pub version: String,
}

pub struct OpenVersion;

impl Tool for OpenVersion {
    const SPEC: ToolSpec = ToolSpec {
        name: "open_version",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        // Which design counts is the user's choice.
        risk: Risk::NeverAi,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "The user goes back to a kept version: the project's design becomes the one it holds, as a new step. Prints, prices, decisions and the plan stay.",
        requirements: &["F-114", "F-209"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = OpenVersionInput;
    type Measure = OpenedVersion;

    fn example() -> Example {
        Example {
            input: json!({ "version": "2026-12-27T17-20-11Z" }),
            measure: json!({ "version": "2026-12-27T17-20-11Z" }),
            warnings: vec![],
        }
    }
}

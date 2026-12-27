//! `open_variant@1`: change over to another variant, or to the original
//! (F-114).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::Id;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenVariantInput {
    /// Left out: the original, which the project began with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<Id>,
}

impl Validate for OpenVariantInput {}

/// What `open_variant@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenedVariant {
    /// The variant that is open now; none for the original.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    /// The version it was in.
    pub version: String,
    /// The version that holds the design that was open before.
    pub kept: String,
}

pub struct OpenVariant;

impl Tool for OpenVariant {
    const SPEC: ToolSpec = ToolSpec {
        name: "open_variant",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        risk: Risk::NeverAi,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "The user changes over to another variant, or to the original. The design that was open before stays in a version of its own.",
        requirements: &["F-114"],
        errors: &[ErrorCode::InvalidInput, ErrorCode::Denied],
    };
    type Input = OpenVariantInput;
    type Measure = OpenedVariant;

    fn example() -> Example {
        Example {
            input: json!({ "variant": "short_nose" }),
            measure: json!({
                "variant": "short_nose",
                "version": "2026-12-27T17-20-11Z",
                "kept": "2026-12-27T18-02-45Z"
            }),
            warnings: vec![],
        }
    }
}

//! `delete_part@1`: remove a part (F-209).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeletePartInput {
    /// The part to remove, with its file parts/<part>.feat.json.
    pub part: Id,
    /// Why it goes (F-207).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<Intent>,
}

impl Validate for DeletePartInput {}

/// What `delete_part@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeletedPartMeasure {
    pub part: String,
    /// The ids of the features the part held, in their order.
    pub features_removed: Vec<String>,
    /// The places the part stood at, which go with it; left out when it
    /// stood at none (F-111).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub places_removed: Vec<String>,
    /// The moving joints of these places, which go too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joints_removed: Vec<String>,
    /// The pieces it was printed in, and the pins and keys between them
    /// (F-803).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pieces_removed: Vec<String>,
}

pub struct DeletePart;

impl Tool for DeletePart {
    const SPEC: ToolSpec = ToolSpec {
        name: "delete_part",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        risk: Risk::Confirm,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "Remove a part, with its places, moving joints and pieces.",
        requirements: &["F-209"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::Denied,
            ErrorCode::LimitExceeded,
        ],
    };
    type Input = DeletePartInput;
    type Measure = DeletedPartMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "servo_tray_old",
                "intent": "The new servo tray replaces it"
            }),
            measure: json!({
                "part": "servo_tray_old",
                "features_removed": ["outline", "tray", "tray_round"]
            }),
            warnings: vec![],
        }
    }
}

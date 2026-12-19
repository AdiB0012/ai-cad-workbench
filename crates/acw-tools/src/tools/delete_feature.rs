//! `delete_feature@1`: remove a feature (F-107).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteFeatureInput {
    pub part: Id,
    /// The feature to remove.
    pub id: Id,
    /// Why it goes, in one sentence. The core keeps it beside the feature's
    /// own intent record (F-207).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<Intent>,
}

impl Validate for DeleteFeatureInput {}

pub struct DeleteFeature;

impl Tool for DeleteFeature {
    const SPEC: ToolSpec = ToolSpec {
        name: "delete_feature",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Remove a feature. References to its names fail loudly and start guided recovery.",
        requirements: &["F-107"],
        errors: &FEATURE_ERRORS,
    };
    type Input = DeleteFeatureInput;
    type Measure = FeatureMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "id": "rail_round",
                "intent": "Sharp rail edges hold the servo tray better"
            }),
            measure: json!({
                "volume_mm3": 61850.86,
                "volume_change_mm3": 0.86,
                "bbox_mm": {
                    "min": [-120.0, -50.0, 0.0],
                    "max": [120.0, 50.0, 11.0],
                    "size": [240.0, 100.0, 11.0]
                },
                "faces_made": []
            }),
            warnings: vec![json!({
                "code": "ALIAS_REMOVED",
                "part": "chassis",
                "feature": "rail_round",
                "reference": "rail_round.face[rail]",
                "message": "the alias \"rail_edge\" pointed at rail_round.face[rail], which rail_round made"
            })],
        }
    }
}

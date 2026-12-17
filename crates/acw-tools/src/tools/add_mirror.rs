//! `add_mirror@1`: mirror features across a plane (F-101; Appendix B, 4.9).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddMirrorInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    /// The features to mirror.
    pub features: List<Id, 1, ANY>,
    pub plane: PlaneRef,
}

impl Validate for AddMirrorInput {
    fn validate(&self) -> Result<(), Problem> {
        crate::tools::distinct_features(&self.id, self.features.iter())
    }
}

pub struct AddMirror;

impl Tool for AddMirror {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_mirror",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Mirror earlier features across a plane. The copy's names are f[1]/<name>.",
        requirements: &["F-101"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::RefNotFound,
            ErrorCode::RefAmbiguous,
            ErrorCode::KernelFailed,
        ],
    };
    type Input = AddMirrorInput;
    type Measure = FeatureMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "id": "rails_mirror",
                "intent": "Left rail mirrors the right one",
                "features": [
                    "rail"
                ],
                "plane": {
                    "plane": "XZ"
                }
            }),
            measure: json!({
                "volume_mm3": 65050.0,
                "volume_change_mm3": 3200.0,
                "bbox_mm": {
                    "min": [
                        -120.0,
                        -50.0,
                        0.0
                    ],
                    "max": [
                        120.0,
                        50.0,
                        3.0
                    ],
                    "size": [
                        240.0,
                        100.0,
                        3.0
                    ]
                },
                "faces_made": [
                    "rails_mirror[1]/rail.end",
                    "rails_mirror[1]/rail.side[r_out]"
                ]
            }),
            warnings: vec![],
        }
    }
}

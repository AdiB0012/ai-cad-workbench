//! `add_chamfer@1`: bevel named edges by one or two distances (F-101, F-106).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddChamferInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    pub edges: List<NamedEdgeRef, 1, ANY>,
    pub distance_mm: PositiveLength,
    /// The second distance of an uneven chamfer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance2_mm: Option<PositiveLength>,
}

impl Validate for AddChamferInput {
    fn validate(&self) -> Result<(), Problem> {
        crate::tools::add_fillet::unique_edge_ids(self.edges.iter())
    }
}

pub struct AddChamfer;

impl Tool for AddChamfer {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_chamfer",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Bevel edges named by their two faces, by one or two distances. On FDM parts a chamfer often replaces an overhanging fillet (F-505).",
        requirements: &["F-101", "F-106"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::RefNotFound,
            ErrorCode::RefAmbiguous,
            ErrorCode::KernelFailed,
        ],
    };
    type Input = AddChamferInput;
    type Measure = FeatureMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "id": "insert_chamfer",
                "intent": "Lead-in for the front heat insert",
                "edges": [
                    {
                        "id": "front",
                        "edge": [
                            "rail.end",
                            "servo_inserts[front].wall"
                        ]
                    }
                ],
                "distance_mm": 0.4
            }),
            measure: json!({
                "volume_mm3": 61845.0,
                "volume_change_mm3": -5.0,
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
                    "insert_chamfer.face",
                    "insert_chamfer.face[front]"
                ]
            }),
            warnings: vec![],
        }
    }
}

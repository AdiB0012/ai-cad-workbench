//! `add_extrude@1`: extrude a sketch's closed loops (F-101; Appendix B,
//! 4.3).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::{FeatureMeasure, Id, Intent, Operation, PositiveLength};

pub struct AddExtrude;

/// Which way the extrusion runs from the sketch plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Direction {
    Normal,
    Reverse,
    /// Half the distance each way.
    Symmetric,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddExtrudeInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    /// The sketch whose closed loops are extruded.
    pub profile: Id,
    /// The total length, also for a symmetric extrusion.
    pub distance_mm: PositiveLength,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    pub operation: Operation,
}

impl Validate for AddExtrudeInput {}

impl Tool for AddExtrude {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_extrude",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Extrude a sketch's closed loops: a new body, or add, cut or intersect. distance_mm is the total length (Appendix B, 4.3).",
        requirements: &["F-101"],
        errors: &FEATURE_ERRORS,
    };
    type Input = AddExtrudeInput;
    type Measure = FeatureMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "id": "rail",
                "intent": "Servo rail, right side",
                "profile": "rail_sketch",
                "distance_mm": { "expr": "rail_h" },
                "operation": "add"
            }),
            measure: json!({
                "volume_mm3": 61850.0,
                "volume_change_mm3": 3200.0,
                "bbox_mm": {
                    "min": [-120.0, -50.0, 0.0],
                    "max": [120.0, 50.0, 11.0],
                    "size": [240.0, 100.0, 11.0]
                },
                "faces_made": [
                    "rail.start", "rail.end", "rail.side[r_in]",
                    "rail.side[r_front]", "rail.side[r_out]", "rail.side[r_rear]"
                ]
            }),
            warnings: vec![],
        }
    }
}

/// The errors of a tool that adds or changes a feature.
pub(crate) const FEATURE_ERRORS: [ErrorCode; 6] = [
    ErrorCode::InvalidInput,
    ErrorCode::LimitExceeded,
    ErrorCode::WorkerCrashed,
    ErrorCode::RefNotFound,
    ErrorCode::RefAmbiguous,
    ErrorCode::KernelFailed,
];

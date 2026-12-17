//! `add_revolve@1`: revolve a sketch's closed loops about an axis (F-101; Appendix B, 4.4).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddRevolveInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    pub profile: Id,
    pub axis: AxisRef,
    /// 360 when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle_deg: Option<PositiveAngle>,
    pub operation: Operation,
}

impl Validate for AddRevolveInput {}

pub struct AddRevolve;

impl Tool for AddRevolve {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_revolve",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Revolve a sketch's closed loops about an axis with a sense (Appendix B, 5.2).",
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
    type Input = AddRevolveInput;
    type Measure = FeatureMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "hub",
                "id": "body",
                "intent": "Wheel hub body",
                "profile": "hub_profile",
                "axis": {
                    "axis": "Z"
                },
                "angle_deg": 360,
                "operation": "new"
            }),
            measure: json!({
                "volume_mm3": 9420.0,
                "volume_change_mm3": 9420.0,
                "bbox_mm": {
                    "min": [
                        -17.0,
                        -17.0,
                        0.0
                    ],
                    "max": [
                        17.0,
                        17.0,
                        20.0
                    ],
                    "size": [
                        34.0,
                        34.0,
                        20.0
                    ]
                },
                "faces_made": [
                    "body.side[p_outer]",
                    "body.side[p_top]",
                    "body.side[p_bore]",
                    "body.side[p_bottom]"
                ]
            }),
            warnings: vec![],
        }
    }
}

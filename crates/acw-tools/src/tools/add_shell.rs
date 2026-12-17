//! `add_shell@1`: hollow a body, leaving named faces open (F-101, F-504).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

/// Which side of the faces the wall grows on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum ShellDirection {
    Inward,
    Outward,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddShellInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    /// The faces left open.
    pub open: List<FaceRef, 1, ANY>,
    pub thickness_mm: PositiveLength,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<ShellDirection>,
}

impl Validate for AddShellInput {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShellMeasure {
    /// Volume of the part's body after the change
    pub volume_mm3: f64,
    pub volume_change_mm3: f64,
    pub bbox_mm: BBox,
    /// Names the feature made (Appendix B, 5.1)
    pub faces_made: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_wall_mm: Option<f64>,
}

pub struct AddShell;

impl Tool for AddShell {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_shell",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Hollow a body to a wall thickness, opening the named faces. Inner faces are named after the outer faces they offset.",
        requirements: &["F-101", "F-504"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::RefNotFound,
            ErrorCode::RefAmbiguous,
            ErrorCode::KernelFailed,
        ],
    };
    type Input = AddShellInput;
    type Measure = ShellMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "box",
                "id": "hollow",
                "intent": "Electronics box, open at the top",
                "open": [
                    {
                        "face": "body.end"
                    }
                ],
                "thickness_mm": 2.0
            }),
            measure: json!({
                "volume_mm3": 15400.0,
                "volume_change_mm3": -48600.0,
                "bbox_mm": {
                    "min": [
                        0.0,
                        0.0,
                        0.0
                    ],
                    "max": [
                        40.0,
                        40.0,
                        40.0
                    ],
                    "size": [
                        40.0,
                        40.0,
                        40.0
                    ]
                },
                "faces_made": [
                    "hollow.inner[body.start]",
                    "hollow.inner[body.side[a]]"
                ],
                "min_wall_mm": 2.0
            }),
            warnings: vec![],
        }
    }
}

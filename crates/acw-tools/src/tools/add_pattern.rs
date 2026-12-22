//! `add_pattern@1`: repeat features in a line or around an axis (F-101; Appendix B, 4.8).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

/// Copies in a line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Linear {
    pub direction: AxisRef,
    /// How many instances, the original included.
    pub count: Count,
    pub spacing_mm: PositiveLength,
}

/// Copies around an axis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Polar {
    pub axis: AxisRef,
    /// How many instances, the original included.
    pub count: Count,
    /// The angle the instances span; 360 when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle_deg: Option<PositiveAngle>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform = one_layout)]
pub struct AddPatternInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    /// The features to repeat.
    pub features: List<Id, 1, ANY>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linear: Option<Linear>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polar: Option<Polar>,
}

/// Exactly one of linear and polar, in the schema as in [`Validate`].
fn one_layout(schema: &mut schemars::Schema) {
    schema.insert(
        "oneOf".into(),
        json!([{ "required": ["linear"] }, { "required": ["polar"] }]),
    );
}

impl Validate for AddPatternInput {
    fn validate(&self) -> Result<(), Problem> {
        crate::tools::distinct_features(&self.id, self.features.iter())?;
        match (&self.linear, &self.polar) {
            (Some(_), None) | (None, Some(_)) => Ok(()),
            (Some(_), Some(_)) => Err(Problem::new("polar", "give linear or polar, not both")),
            (None, None) => Err(Problem::new("", "give linear or polar")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PatternMeasure {
    /// Volume of the part's body after the change
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_mm3: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_change_mm3: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox_mm: Option<BBox>,
    /// Names the feature made (Appendix B, 5.1)
    pub faces_made: Vec<String>,
    /// The copies made, the original not counted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copies: Option<u32>,
}

pub struct AddPattern;

impl Tool for AddPattern {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_pattern",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Repeat earlier features along a direction or around an axis. Copy i is named f[i]/<name> (Appendix B, 4.3).",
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
    type Input = AddPatternInput;
    type Measure = PatternMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "id": "vents",
                "intent": "Cooling vents along the battery bay",
                "features": [
                    "vent"
                ],
                "linear": {
                    "direction": {
                        "axis": "X"
                    },
                    "count": 4,
                    "spacing_mm": 12
                }
            }),
            measure: json!({
                "volume_mm3": 61780.0,
                "volume_change_mm3": -70.0,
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
                    "vents[1]/vent[a].wall",
                    "vents[2]/vent[a].wall",
                    "vents[3]/vent[a].wall"
                ],
                "copies": 3
            }),
            warnings: vec![],
        }
    }
}

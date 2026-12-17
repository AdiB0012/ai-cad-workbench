//! `mass_properties@1`: volume, mass for the part's material and infill, centre of mass and inertia (F-600).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MassPropertiesInput {
    pub part: Id,
    /// Default: the target's profile
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub infill_pct: Option<Percent>,
}

impl Validate for MassPropertiesInput {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MassMeasure {
    pub volume_mm3: f64,
    pub mass_g: f64,
    pub centre_of_mass_mm: [f64; 3],
    /// Ixx, Iyy, Izz, Ixy, Ixz, Iyz about the centre of mass.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inertia_g_mm2: Option<[f64; 6]>,
    /// Where the density came from, such as default:PETG.
    pub material_source: String,
}

pub struct MassProperties;

impl Tool for MassProperties {
    const SPEC: ToolSpec = ToolSpec {
        name: "mass_properties",
        version: 1,
        group: Group::Analysis,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Worker, Runs::Rules],
        fit_critical: false,
        summary: "Volume, mass for the part's material and infill, centre of mass and inertia (F-600). Density comes from the material in targets.lock.",
        requirements: &["F-600", "F-502"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
        ],
    };
    type Input = MassPropertiesInput;
    type Measure = MassMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis"
            }),
            measure: json!({
                "volume_mm3": 61850.0,
                "mass_g": 52.4,
                "centre_of_mass_mm": [
                    -8.1,
                    0.0,
                    1.9
                ],
                "inertia_g_mm2": [
                    44100.0,
                    251000.0,
                    293000.0,
                    0.0,
                    0.0,
                    0.0
                ],
                "material_source": "default:PETG"
            }),
            warnings: vec![],
        }
    }
}

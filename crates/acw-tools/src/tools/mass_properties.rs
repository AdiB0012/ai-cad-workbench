//! `mass_properties@1`: the volume, and an estimate of the mass, centre of
//! mass and inertia for the part's material, walls and infill (F-600). The
//! estimate is in [`crate::mass`]; the gate's worker gives the bodies.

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
    /// The volume of the part's bodies, solid. Standard parts are not in it.
    pub volume_mm3: f64,
    /// The estimated mass of the printed part.
    pub mass_g: f64,
    pub centre_of_mass_mm: [f64; 3],
    /// Ixx, Iyy, Izz, Ixy, Ixz, Iyz about the centre of mass.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inertia_g_mm2: Option<[f64; 6]>,
    /// Where the density came from, such as default:petg, or edited:petg
    /// for a density the user entered.
    pub material_source: String,
    /// The perimeters of each wall the estimate assumed.
    pub wall_loops: u32,
    /// The width of each perimeter the estimate assumed.
    pub line_width_mm: f64,
    /// The infill the estimate assumed.
    pub infill_pct: f64,
}

impl From<crate::mass::Weight> for MassMeasure {
    fn from(w: crate::mass::Weight) -> Self {
        Self {
            volume_mm3: w.volume_mm3,
            mass_g: w.mass_g,
            centre_of_mass_mm: w.centre_of_mass_mm,
            inertia_g_mm2: Some(w.inertia_g_mm2),
            material_source: w.material_source,
            wall_loops: w.wall_loops,
            line_width_mm: w.line_width_mm,
            infill_pct: w.infill_pct,
        }
    }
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
        summary: "Volume, and an estimate of mass, centre of mass and inertia for the part's material, walls and infill (F-600). Density comes from the material in targets.lock.",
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
                "material_source": "default:petg",
                "wall_loops": 2,
                "line_width_mm": 0.42,
                "infill_pct": 15.0
            }),
            warnings: vec![],
        }
    }
}

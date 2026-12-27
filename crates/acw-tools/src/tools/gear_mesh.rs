//! `gear_mesh@1`: the centre distance of a gear pair, and the slot a range
//! of pinions needs (F-410).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::{Id, Intent};

/// The most backlash a call can ask for, in mm. The rules engine has the
/// real limit, by the size of the teeth.
const MOST_BACKLASH_MM: f64 = 10.0;

/// An add_gear feature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct GearAt {
    pub part: Id,
    pub id: Id,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct TeethRange {
    #[schemars(range(min = 1))]
    pub from: u32,
    pub to: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GearMeshInput {
    /// What the parameters start with, such as drive.
    pub name: Id,
    pub pinion: GearAt,
    pub gear: GearAt,
    /// The pinions the motor's slot has to take, from the fewest teeth to
    /// the most.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinion_teeth: Option<TeethRange>,
    /// Play between the teeth. Default: from the pitch and the fit table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0))]
    pub backlash_mm: Option<f64>,
    /// The direction from the pinion to the gear. Default: 0, the x axis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toward_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<Intent>,
}

impl Validate for GearMeshInput {
    fn validate(&self) -> Result<(), Problem> {
        if let Some(mm) = self.backlash_mm
            && !(0.0..=MOST_BACKLASH_MM).contains(&mm)
        {
            return Err(Problem::new(
                "backlash_mm",
                format!("{mm} mm is no backlash: it is 0 or more, and a fraction of a tooth"),
            ));
        }
        if let Some(deg) = self.toward_deg
            && !deg.is_finite()
        {
            return Err(Problem::new("toward_deg", format!("{deg} is not an angle")));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MeshMeasure {
    /// Between the two axes, with the backlash
    pub centre_mm: f64,
    /// The standard distance, where full teeth touch: module times the sum
    /// of the teeth, over two
    pub nominal_mm: f64,
    /// The play between the teeth at the pitch circle
    pub backlash_mm: f64,
    /// Turns of the pinion for one of the gear
    pub ratio: f64,
    /// How many pairs of teeth touch at once, on average: 1.2 or more runs
    /// evenly
    pub contact_ratio: f64,
    /// From the smallest pinion without play to the largest with twice the
    /// play
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot_length_mm: Option<f64>,
    /// The parameters it wrote
    pub parameters: Vec<String>,
}

pub struct GearMesh;

impl Tool for GearMesh {
    const SPEC: ToolSpec = ToolSpec {
        name: "gear_mesh",
        version: 1,
        group: Group::Manufacturing,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Rules],
        fit_critical: true,
        summary: "How far apart the axes of two add_gear gears stand so they run free (F-410). Writes parameters that follow the teeth of both: <name>_centre, the distance to place them at; <name>_turn, the second gear's turn_deg; with pinion_teeth also <name>_centre_min and <name>_centre_max, between which the motor's slots let it slide. Use these, never a distance of your own.",
        requirements: &["F-410", "F-102"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = GearMeshInput;
    type Measure = MeshMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "name": "drive",
                "pinion": { "part": "motor_mount", "id": "pinion" },
                "gear": { "part": "spur", "id": "gear" },
                "pinion_teeth": { "from": 18, "to": 22 }
            }),
            measure: json!({
                "centre_mm": 26.592333,
                "nominal_mm": 26.458333,
                "backlash_mm": 0.1,
                "ratio": 4.0,
                "contact_ratio": 1.445,
                "slot_length_mm": 1.321,
                "parameters": [
                    "drive_centre", "drive_pinion_teeth", "drive_gear_teeth",
                    "drive_centre_min", "drive_centre_max", "drive_turn"
                ]
            }),
            warnings: vec![],
        }
    }
}

//! `add_gear@1`: a spur gear, printed or bought (F-410). The call names the
//! pitch and the teeth. The tooth form and the bore come from the rules
//! engine (AD-04).

use schemars::{JsonSchema, Schema};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::tools::add_pin::FitClass;
use crate::types::{Angle, BBox, Count, Id, Intent, Length, PlaneRef, Point, PositiveLength};

pub struct AddGear;

/// How a printed gear meets the body: a gear cuts nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum GearOperation {
    New,
    Add,
}

/// The hole for the shaft.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct GearBore {
    /// The shaft's own diameter.
    pub diameter_mm: PositiveLength,
    /// Of a printed gear. Default: sliding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<FitClass>,
    /// For a shaft with a flat: from the flat to the far side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub across_flat_mm: Option<PositiveLength>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform = gear_rules)]
pub struct AddGearInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    /// Its first face lies here, and it stands out along the normal.
    pub on: PlaneRef,
    /// Its axis. Default: the frame's origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_mm: Option<Point>,
    pub teeth: Count,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module_mm: Option<PositiveLength>,
    /// Teeth per inch, such as 48 for 48P. Give this or module_mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diametral_pitch: Option<Count>,
    /// Default: 20.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressure_angle_deg: Option<Angle>,
    /// Along the axis.
    pub width_mm: PositiveLength,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bore: Option<GearBore>,
    /// Default: new for the first solid of the body, else add.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<GearOperation>,
    /// A metal gear you buy: a reference, without body, operation and fit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bought: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_deg: Option<Angle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_mm: Option<Length>,
    /// Into the plane instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverse: Option<bool>,
    /// Thins the teeth. Leave it out: gear_mesh makes the play with the
    /// centre distance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backlash_mm: Option<PositiveLength>,
}

/// The rule across fields, in the schema as in [`Validate`].
fn gear_rules(schema: &mut Schema) {
    schema.insert(
        "oneOf".into(),
        json!([{ "required": ["module_mm"] }, { "required": ["diametral_pitch"] }]),
    );
}

impl Validate for AddGearInput {
    fn validate(&self) -> Result<(), Problem> {
        match (&self.module_mm, &self.diametral_pitch) {
            (Some(_), Some(_)) => Err(Problem::new(
                "module_mm",
                "a gear takes module_mm or diametral_pitch, not both",
            )),
            (None, None) => Err(Problem::new(
                "module_mm",
                "a gear needs its pitch: module_mm, or diametral_pitch such as 48",
            )),
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GearMeasure {
    /// Volume of the part's body after the change; none for a bought gear
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_mm3: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_change_mm3: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox_mm: Option<BBox>,
    /// Names the feature made (Appendix B, 5.1)
    pub faces_made: Vec<String>,
    /// The pitch as a module
    pub module_mm: f64,
    /// The circle on which it meets another gear, whose diameter is module
    /// times teeth
    pub pitch_d_mm: f64,
    /// Over the tips of the teeth
    pub tip_d_mm: f64,
    /// Over the ground between the teeth
    pub root_d_mm: f64,
    /// The bore built: the shaft and the fit, or a bought gear's own
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bore_d_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub across_flat_mm: Option<f64>,
    /// Where the bore came from, such as default:bambu-lab-p1s/petg; input
    /// for a bought gear, and for one without a bore
    pub fit_source: String,
}

impl Tool for AddGear {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_gear",
        version: 1,
        group: Group::Manufacturing,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Rules, Runs::Worker],
        fit_critical: true,
        summary: "A spur gear from its pitch and teeth (F-410): printed, or bought:true for a metal one such as a motor's pinion, a reference like a standard part. Give the shaft's own diameter; the app adds the fit. Two gears that run together go through gear_mesh.",
        requirements: &["F-410", "F-101", "F-501"],
        errors: &FEATURE_ERRORS,
    };
    type Input = AddGearInput;
    type Measure = GearMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "spur",
                "id": "gear",
                "intent": "The spur gear on the rear axle, 48 pitch like the motor's pinion",
                "on": { "plane": "XY" },
                "teeth": 80,
                "diametral_pitch": 48,
                "width_mm": 6,
                "bore": { "diameter_mm": 5, "across_flat_mm": 4.5 },
                "operation": "new"
            }),
            measure: json!({
                "volume_mm3": 8290.2,
                "volume_change_mm3": 8290.2,
                "bbox_mm": {
                    "min": [-21.696, -21.696, 0.0],
                    "max": [21.696, 21.696, 6.0],
                    "size": [43.392, 43.392, 6.0]
                },
                "faces_made": ["gear.start", "gear.end", "gear.teeth", "gear.bore", "gear.flat"],
                "module_mm": 0.529167,
                "pitch_d_mm": 42.333333,
                "tip_d_mm": 43.391667,
                "root_d_mm": 41.010417,
                "bore_d_mm": 5.2,
                "across_flat_mm": 4.7,
                "fit_source": "default:bambu-lab-p1s/petg"
            }),
            warnings: vec![json!({ "code": "FIT_UNCALIBRATED", "part": "spur" })],
        }
    }
}

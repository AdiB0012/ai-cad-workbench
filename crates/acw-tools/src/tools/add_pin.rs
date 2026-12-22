//! `add_pin@1`: pin joints (F-503). A pin joint has two ends, each a call
//! of its own on its own part: the pins, standing out of a face, and the
//! holes they go into. Both ends take the pin's diameter and length and the
//! fit class. The pins are built as the call gives them; the rules engine
//! sizes the holes from the part's fit table in `targets.lock` (AD-04,
//! AD-13). The model never gives a hole's diameter.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::tools::add_hole::{HoleAt, distinct_points};
use crate::types::{BBox, FaceRef, Id, Intent, PositiveLength};

pub struct AddPin;

/// Which end of the joint the call builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum PinEnd {
    /// The pins, standing out of the face.
    Pin,
    /// The holes the pins go into, cut into the face.
    Hole,
}

/// How a joint fits: the fit table's clearance its female end takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum FitClass {
    /// Goes in with force and holds.
    Press,
    /// Moves by hand with no play.
    Sliding,
    /// Drops in and rattles.
    Loose,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddPinInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    /// The face the pins stand on, or the holes start from.
    pub on: FaceRef,
    pub at: HoleAt,
    pub end: PinEnd,
    /// The pin's diameter, the same for both ends; the rules engine makes
    /// the hole wider by the fit. An alignment pin takes a dowel pin size:
    /// 2, 2.5, 3, 4, 5, 6, 8, 10, 12, 16 or 20 mm.
    pub diameter_mm: PositiveLength,
    /// How far the pin stands out of its face, the same for both ends; the
    /// rules engine makes the hole deeper by the fit.
    pub length_mm: PositiveLength,
    pub fit: FitClass,
}

impl Validate for AddPinInput {
    fn validate(&self) -> Result<(), Problem> {
        match &self.at {
            HoleAt::Points(points) => distinct_points(points),
            HoleAt::Sketch { .. } => Ok(()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PinMeasure {
    /// Volume of the part's body after the change
    pub volume_mm3: f64,
    pub volume_change_mm3: f64,
    pub bbox_mm: BBox,
    /// Names the feature made (Appendix B, 5.1)
    pub faces_made: Vec<String>,
    /// The diameter built: the pin's own, or its hole's from the fit table
    pub d_mm: f64,
    /// How far the pin stands out, or how deep its hole goes
    pub length_mm: f64,
    /// An alignment pin's chamfer at the pin's tip or the hole's mouth
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chamfer_mm: Option<f64>,
    /// Where the numbers came from: input for the pins, whose numbers the
    /// call gives, or the fit table for the holes, such as
    /// default:bambu-lab-p1s/petg
    pub fit_source: String,
    /// The ids of the points the pins or holes are at
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pins: Option<Vec<String>>,
}

impl Tool for AddPin {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_pin",
        version: 1,
        group: Group::Manufacturing,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Rules, Runs::Worker],
        fit_critical: true,
        summary: "Pin joints by size and fit class (F-503). Each end is a call on its own part, with the same diameter, length and fit: end pin builds the pins as given; end hole cuts the holes they go into, which the rules engine makes wider and deeper by the fit from the part's fit table in targets.lock (AD-04, AD-13).",
        requirements: &["F-503", "F-501", "F-101"],
        errors: &FEATURE_ERRORS,
    };
    type Input = AddPinInput;
    type Measure = PinMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "id": "lid_pin_holes",
                "intent": "Holes for the battery lid's 3 mm hinge pins",
                "on": { "face": "rail.end" },
                "at": [{ "id": "hinge", "at_mm": [45, -34] }],
                "end": "hole",
                "diameter_mm": 3,
                "length_mm": 5,
                "fit": "sliding"
            }),
            measure: json!({
                "volume_mm3": 61799.5,
                "volume_change_mm3": -50.5,
                "bbox_mm": {
                    "min": [-120.0, -50.0, 0.0],
                    "max": [120.0, 50.0, 3.0],
                    "size": [240.0, 100.0, 3.0]
                },
                "faces_made": ["lid_pin_holes[hinge].wall", "lid_pin_holes[hinge].floor"],
                "d_mm": 3.5,
                "length_mm": 5.25,
                "fit_source": "default:bambu-lab-p1s/petg",
                "pins": ["hinge"]
            }),
            warnings: vec![json!({ "code": "FIT_UNCALIBRATED", "part": "chassis" })],
        }
    }
}

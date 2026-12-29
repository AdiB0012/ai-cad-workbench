//! `add_joint@1`: a joint between two pieces where they meet (F-507). One
//! call builds both sides, so the two ends always match and one undo takes
//! the whole joint back. The rules engine sizes it for the cut, and takes
//! every clearance from the fit tables of the two parts (AD-04, AD-13).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::tools::add_hole::Size;
use crate::tools::add_pin::FitClass;
use crate::tools::suggest_joints::{Glue, JointKind, NeedsSupport, Piece};
use crate::types::{Id, Intent};

pub struct AddJoint;

/// The most joints a call may ask for.
const MOST: u32 = 12;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddJointInput {
    /// The joint's id; its features' ids start with it.
    pub id: Id,
    pub intent: Intent,
    /// The piece with the tails or tabs.
    pub a: Piece,
    /// The piece they go into.
    pub b: Piece,
    pub kind: JointKind,
    /// sliding when left out
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<FitClass>,
    /// The screw of a flange; M3 when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screw: Option<Size>,
    /// How many pins, lugs, tabs, fingers, tails or keys; left out, the
    /// app chooses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 12))]
    pub count: Option<u32>,
    /// true: on the other side of the plate, or open to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flip: Option<bool>,
}

impl Validate for AddJointInput {
    fn validate(&self) -> Result<(), Problem> {
        takes(self.kind, self.screw.as_ref(), self.count)
    }
}

/// Whether a joint of this kind takes that screw and that many places.
pub(crate) fn takes(
    kind: JointKind,
    screw: Option<&Size>,
    count: Option<u32>,
) -> Result<(), Problem> {
    if screw.is_some() && kind != JointKind::ScrewFlange {
        return Err(Problem::new("screw", "only a screw_flange takes a screw"));
    }
    let Some(count) = count else {
        return Ok(());
    };
    if matches!(
        kind,
        JointKind::Lap | JointKind::Scarf | JointKind::VGuide | JointKind::TongueGroove
    ) {
        return Err(Problem::new(
            "count",
            "this joint runs along the whole seam, so it takes no count",
        ));
    }
    if !(1..=MOST).contains(&count) {
        return Err(Problem::new(
            "count",
            format!("a joint has 1 to {MOST} places, not {count}"),
        ));
    }
    Ok(())
}

/// The features a joint added to one part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct JointFeatures {
    pub part: String,
    pub features: Vec<String>,
}

/// What a joint takes besides the two pieces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Hardware {
    /// A socket head screw, such as M3x10.
    Screw,
    /// A heat insert, such as M3x5.7.
    HeatInsert,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Bought {
    pub what: Hardware,
    pub size: String,
    pub count: u32,
}

/// A part of its own that the joint needs, such as a bow-tie key or a pin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Printed {
    pub part: String,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JointMeasure {
    pub kind: JointKind,
    /// How many pins, lugs, tabs or keys were placed.
    pub count: u32,
    /// The faces lie on each other where the pieces are drawn. Otherwise the
    /// joint lays them on each other, their middles together.
    pub in_place: bool,
    /// How much longer piece a got past the cut.
    pub adds_mm: f64,
    /// How much longer piece b got, when its lugs carry the cones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adds_b_mm: Option<f64>,
    /// The pieces that need support for it.
    pub needs_support: Vec<NeedsSupport>,
    pub glue: Glue,
    /// What was added to each part.
    pub added: Vec<JointFeatures>,
    /// Screws and heat inserts to buy.
    pub buy: Vec<Bought>,
    /// Parts of their own to print for it.
    pub print: Vec<Printed>,
    /// Where the clearances came from, such as default:bambu-lab-p1s/petg.
    pub fit_sources: Vec<String>,
}

impl Tool for AddJoint {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_joint",
        version: 1,
        group: Group::Manufacturing,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Worker, Runs::Rules, Runs::Worker],
        fit_critical: true,
        summary: "Joins two pieces where they meet, such as the halves of a split part (F-507): one call builds both sides. The app places and sizes the joint, with its clearance. Ask suggest_joints first which kinds fit.",
        requirements: &["F-507", "F-503", "F-501"],
        errors: &FEATURE_ERRORS,
    };
    type Input = AddJointInput;
    type Measure = JointMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "id": "seam",
                "intent": "Holds the two halves of the floor together",
                "a": { "part": "floor_front", "face": "cut.end" },
                "b": { "part": "floor_rear", "face": "cut.start" },
                "kind": "screw_flange"
            }),
            measure: json!({
                "kind": "screw_flange",
                "count": 3,
                "in_place": true,
                "adds_mm": 2.0,
                "needs_support": [],
                "glue": "none",
                "added": [
                    {
                        "part": "floor_front",
                        "features": ["seam_head_lugs", "seam_screw_holes", "seam_cones"]
                    },
                    {
                        "part": "floor_rear",
                        "features": ["seam_insert_lugs", "seam_inserts", "seam_cone_holes"]
                    }
                ],
                "buy": [
                    { "what": "screw", "size": "M3x10", "count": 3 },
                    { "what": "heat_insert", "size": "M3x5.7", "count": 3 }
                ],
                "print": [],
                "fit_sources": ["default:bambu-lab-p1s/petg"]
            }),
            warnings: vec![json!({
                "code": "FIT_UNCALIBRATED",
                "part": "floor_front",
                "feature": "seam_screw_holes"
            })],
        }
    }
}

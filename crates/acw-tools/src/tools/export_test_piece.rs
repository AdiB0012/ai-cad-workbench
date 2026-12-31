//! `export_test_piece@1`: a small block round one hole, seat or joint as a
//! 3MF for a slicer, to try its fit before the whole part is printed (F-513,
//! F-509; Appendix A, 2.43).
//!
//! As `export_slicer_3mf@1` it is a standard 3MF: the user picks the
//! printer, the filament and the settings in the slicer.

use acw_core::test_piece::Side;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::test_piece::Asked;
use crate::tools::export_slicer_3mf::SlicerSettings;
use crate::types::*;

/// The warning that the other side of the joint is not on the plate, since
/// it is made for another printer or material.
pub const LEFT_OUT: &str = "OTHER_SIDE_LEFT_OUT";

/// A hole, a seat or one side of a joint: a feature of a part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SideRef {
    pub part: Id,
    pub feature: Id,
}

impl SideRef {
    /// The feature `feature` of `part`. `None` when one of them is no id.
    pub fn new(part: &str, feature: &str) -> Option<Self> {
        Some(Self {
            part: Id::try_from(part).ok()?,
            feature: Id::try_from(feature).ok()?,
        })
    }
}

/// The hole, seat or joint of a call, as the model names it.
pub(crate) fn asked(part: &Id, feature: &Id, point: Option<&Id>, with: Option<&SideRef>) -> Asked {
    Asked {
        side: Side::new(part.as_str(), feature.as_str()),
        point: point.map(|point| point.as_str().to_string()),
        with: with.map(|side| Side::new(side.part.as_str(), side.feature.as_str())),
    }
}

/// A side of a joint is not its own other side.
pub(crate) fn differs(part: &Id, feature: &Id, with: Option<&SideRef>) -> Result<(), Problem> {
    match with {
        Some(with) if with.part == *part && with.feature == *feature => Err(Problem::new(
            "with",
            "it is the feature itself; name the other side of the joint",
        )),
        _ => Ok(()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportTestPieceInput {
    pub part: Id,
    /// The hole, the seat or one side of the joint. The other side goes onto
    /// the same plate.
    pub feature: Id,
    /// Which place of the feature, for one with several. Default: its first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<Id>,
    /// The other side of the joint, where several could be it. Default: the
    /// one add_joint made with it, else one of the same size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with: Option<SideRef>,
    /// Opens the file in the user's slicer too, as open_in_slicer does.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub open: bool,
}

impl ExportTestPieceInput {
    pub fn asked(&self) -> Asked {
        asked(
            &self.part,
            &self.feature,
            self.point.as_ref(),
            self.with.as_ref(),
        )
    }
}

impl Validate for ExportTestPieceInput {
    fn validate(&self) -> Result<(), Problem> {
        differs(&self.part, &self.feature, self.with.as_ref())
    }
}

/// A block on the plate, or the loose pin or key that goes with it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TestPieceBlock {
    pub part: String,
    /// What it is cut round. Left out for a pin or a key, which prints
    /// whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<String>,
    /// Along X, Y and Z as it lies.
    pub size_mm: [f64; 3],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportedTestPiece {
    /// The slicer the file was opened in. Left out when the call did not ask
    /// for it, and with a SLICER_NOT_OPENED warning when none started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slicer: Option<String>,
    /// What lies on the plate.
    pub blocks: Vec<TestPieceBlock>,
    /// What the print is reported on: the holes, seats and pockets on it.
    pub tries: Vec<SideRef>,
    /// The file, from the project folder.
    pub file: String,
    /// The first digits of the hash of what lies on the plate.
    pub version: String,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triangles: Option<u64>,
    /// Of all blocks together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_mm3: Option<f64>,
    /// The name of the target it is made for (F-800).
    pub target: String,
    /// Printer, nozzle, material and plate: what to pick in the slicer.
    pub made_for: String,
    /// The settings to pick in the slicer. Left out when the target pins none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<SlicerSettings>,
    /// true when a block hangs over: turn supports on in the slicer. Left
    /// out otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supports: Option<bool>,
    /// With `supports`: the threshold angle to set there. What leaves small
    /// overhangs or bridges out, or allows supports on the plate alone, goes
    /// off too, or some places stay without supports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub support_angle_deg: Option<u32>,
}

pub struct ExportTestPiece;

impl Tool for ExportTestPiece {
    const SPEC: ToolSpec = ToolSpec {
        name: "export_test_piece",
        version: 1,
        group: Group::Export,
        effect: Effect::Io,
        // Only who prints it can say how it fits (F-904).
        risk: Risk::NeverAi,
        executor: &[Runs::Worker, Runs::Core, Runs::Program],
        fit_critical: false,
        summary: "A 3MF for a slicer in exports/ with a small block round one hole, seat or joint, as it prints in the part, to try the fit first (F-513).",
        requirements: &["F-513", "F-509", "F-800"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::CheckFailed,
        ],
    };
    type Input = ExportTestPieceInput;
    type Measure = ExportedTestPiece;

    fn example() -> Example {
        Example {
            input: json!({ "part": "upright", "feature": "axle_bearing" }),
            measure: json!({
                "blocks": [
                    { "part": "upright", "feature": "axle_bearing", "size_mm": [32.1, 32.1, 10.0] }
                ],
                "tries": [{ "part": "upright", "feature": "axle_bearing" }],
                "file": "exports/test-upright-axle_bearing-5d20c1ab-print.3mf",
                "version": "5d20c1ab",
                "bytes": 61180,
                "triangles": 2140,
                "volume_mm3": 7280.4,
                "target": "p1s_pla",
                "made_for": "Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate",
                "settings": {
                    "layer_height_mm": 0.2,
                    "line_width_mm": 0.42,
                    "wall_count": 2,
                    "top_layer_count": 5,
                    "bottom_layer_count": 3,
                    "sparse_infill_pct": 15.0
                }
            }),
            warnings: vec![],
        }
    }
}

//! `export_plate@1`: one 3MF for a slicer with every piece of a build plate
//! where the app shows it (F-511, F-509; Appendix A, 2.39).
//!
//! As `export_slicer_3mf@1` it is a standard 3MF: the user picks the
//! printer, the filament and the settings in the slicer.

use acw_core::plates;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::export_slicer_3mf::SlicerSettings;

/// The warning on a plate whose pieces lie nearer to each other than a
/// slicer puts them.
pub const TOO_NEAR: &str = "PIECES_TOO_NEAR";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportPlateInput {
    #[schemars(range(min = 1, max = 99))]
    pub plate: u32,
    /// Opens the file in the user's slicer too, as open_in_slicer does.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub open: bool,
}

impl Validate for ExportPlateInput {
    fn validate(&self) -> Result<(), Problem> {
        if self.plate == 0 || self.plate as usize > plates::MAX_PLATES {
            return Err(Problem::new(
                "plate",
                format!("1 to {}", plates::MAX_PLATES),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportedPlate {
    /// The slicer the file was opened in. Left out when the call did not ask
    /// for it, and with a SLICER_NOT_OPENED warning when none started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slicer: Option<String>,
    pub plate: u32,
    pub piece_count: usize,
    /// The file, from the project folder.
    pub file: String,
    /// The plate's version: the first digits of the hash of what lies on it
    /// and where.
    pub version: String,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triangles: Option<u64>,
    /// Of all pieces together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_mm3: Option<f64>,
    /// The name of the target the plate is made for (F-800).
    pub target: String,
    /// Printer, nozzle, material and plate: what to pick in the slicer.
    pub made_for: String,
    /// The settings to pick in the slicer. Left out when the target pins none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<SlicerSettings>,
    /// true when a piece hangs over: turn supports on in the slicer. Left
    /// out otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supports: Option<bool>,
    /// With `supports`: the threshold angle to set there. What leaves small
    /// overhangs or bridges out, or allows supports on the plate alone, goes
    /// off too, or some places stay without supports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub support_angle_deg: Option<u32>,
    /// How far the slicer moves all pieces as one when it opens the file, to
    /// the right along X and to the back along Y: it puts them in the middle
    /// of the plate. Left out when they lie there already.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slicer_move_mm: Option<[f64; 2]>,
}

pub struct ExportPlate;

impl Tool for ExportPlate {
    const SPEC: ToolSpec = ToolSpec {
        name: "export_plate",
        version: 1,
        group: Group::Export,
        effect: Effect::Io,
        // The user prints, so the user says what lies on a plate (F-810).
        risk: Risk::NeverAi,
        executor: &[Runs::Worker, Runs::Core, Runs::Program],
        fit_critical: false,
        summary: "A 3MF for a slicer in exports/ with every piece of a build plate where it lies, opened in the slicer when asked (F-511).",
        requirements: &["F-511", "F-509", "F-800"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::CheckFailed,
        ],
    };
    type Input = ExportPlateInput;
    type Measure = ExportedPlate;

    fn example() -> Example {
        Example {
            input: json!({ "plate": 1 }),
            measure: json!({
                "plate": 1,
                "piece_count": 5,
                "file": "exports/plate-1-7c1e2f90-print.3mf",
                "version": "7c1e2f90",
                "bytes": 184220,
                "triangles": 21900,
                "volume_mm3": 61240.0,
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

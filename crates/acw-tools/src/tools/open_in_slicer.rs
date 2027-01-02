//! `open_in_slicer@1`: a part, opened in the user's slicer on its target's plate (F-509, spec section 4.8).
//!
//! It writes the file `export_slicer_3mf` writes and starts the slicer with
//! it. The file of a version that has one already is the same file, unless
//! it was changed since, such as by a slicer the user saved in: then the
//! part gets a fresh one beside it (Appendix A, 2.10). The slicer runs as a
//! program of its own (NF-25), and nothing prints by it (F-810).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::envelope::{Outcome, Warning};
use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::slicer::SlicerOpener;
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::export_slicer_3mf::{ExportSlicer3mfInput, SlicerSettings};
use crate::types::*;

/// The warning on a file that was written, but not opened.
pub const NOT_OPENED: &str = "SLICER_NOT_OPENED";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenInSlicerInput {
    pub part: Id,
}

impl Validate for OpenInSlicerInput {}

impl OpenInSlicerInput {
    /// The export whose file is opened.
    pub fn export(&self) -> ExportSlicer3mfInput {
        ExportSlicer3mfInput {
            part: self.part.clone(),
            orientation: None,
        }
    }
}

/// What `export_slicer_3mf` answers about the file, and where it was opened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenedInSlicer {
    /// The slicer the file was opened in. Left out, with a SLICER_NOT_OPENED warning that says why, when the file was written but no slicer started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slicer: Option<String>,
    /// The file, from the project folder.
    pub file: String,
    /// The part's version: the first digits of its geometry hash (AD-14).
    pub version: String,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triangles: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_mm3: Option<f64>,
    /// The name of the target the file is made for (F-800).
    pub target: String,
    /// Printer, nozzle, material and plate: what to pick in the slicer.
    pub made_for: String,
    /// The settings to pick in the slicer. Left out when the target pins none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<SlicerSettings>,
    /// true when the user accepted a warning that needs it, such as an
    /// overhang, or prints the part with supports and it has a place for
    /// them: turn supports on in the slicer (F-900). Left out otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supports: Option<bool>,
    /// With `supports`: the threshold angle to set there. What leaves small
    /// overhangs or bridges out, or allows supports on the plate alone, goes
    /// off too, or some places stay without supports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub support_angle_deg: Option<u32>,
    /// How far the slicer moves the part when it opens the file, to the right
    /// along X and to the back along Y: it puts it in the middle of the
    /// plate. Left out when it lies there already.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slicer_move_mm: Option<[f64; 2]>,
    /// How far the part is turned about Z in the file, counter-clockwise from
    /// above, since it fits the plate only like that. Left out when it is not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_deg: Option<u16>,
}

/// Opens the file `exported` names in `slicer`, and says so in the answer.
/// The file stays whatever becomes of the slicer: it counts for the part's
/// status, and the user can open it by hand. So a slicer that does not
/// start is a warning, not a failure of the call; of `part`, unless the file
/// holds a whole build plate.
pub fn open(mut exported: Outcome, part: Option<&str>, slicer: &dyn SlicerOpener) -> Outcome {
    let file = exported
        .measure
        .get("file")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match slicer.open(file) {
        Ok(name) => {
            exported.measure.insert("slicer".to_owned(), json!(name));
        }
        Err(why) => {
            let mut warning = Warning::new(NOT_OPENED).saying(format!(
                "the file is written, but no slicer opened it: {why}"
            ));
            warning.part = part.map(str::to_owned);
            exported.warnings.push(warning);
        }
    }
    exported
}

pub struct OpenInSlicer;

impl Tool for OpenInSlicer {
    const SPEC: ToolSpec = ToolSpec {
        name: "open_in_slicer",
        version: 1,
        group: Group::Export,
        effect: Effect::Io,
        risk: Risk::Confirm,
        executor: &[Runs::Worker, Runs::Core, Runs::Program],
        fit_critical: false,
        summary: "Opens a part in the user's slicer, as export_slicer_3mf writes it (F-509).",
        requirements: &["F-509", "section 4.8", "F-800"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::CheckFailed,
        ],
    };
    type Input = OpenInSlicerInput;
    type Measure = OpenedInSlicer;

    fn example() -> Example {
        Example {
            input: json!({ "part": "motor_mount" }),
            measure: json!({
                "slicer": "Bambu Studio",
                "file": "exports/motor_mount-3f9a2c1e-print.3mf",
                "version": "3f9a2c1e",
                "bytes": 96211,
                "triangles": 4380,
                "volume_mm3": 18420.5,
                "target": "bambu_lab_p1s_0_4_stainless_steel_textured_pei_pla",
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

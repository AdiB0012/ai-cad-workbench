//! `export_slicer_3mf@1`: a 3MF for a slicer: the part oriented and placed on its target's plate, with the target and the suggested settings in the file (F-509).
//!
//! The file is a standard 3MF. A slicer applies a printer, a filament, a
//! plate type and print settings only from its own project files, so the
//! file records them and the answer lists them; the user picks them in the
//! slicer (Appendix A, 2.11).

use acw_print::Target;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::check_printability::Orientation;
use crate::types::*;

/// What ends the file's name, after the part and its version:
/// `<part>-<version>-print.3mf`. It keeps the file apart from the plain
/// 3MF of the same version (`export@1`).
pub const SUFFIX: &str = "print";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportSlicer3mfInput {
    pub part: Id,
    /// Default: as_modeled. best is refused until orientations are scored (F-506).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orientation: Option<Orientation>,
}

impl Validate for ExportSlicer3mfInput {}

/// The print settings the target suggests for its nozzle, as the
/// printer's slicer sets them by default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SlicerSettings {
    pub layer_height_mm: f64,
    pub line_width_mm: f64,
    /// Perimeters around each layer.
    pub wall_count: u32,
    /// Solid layers at the top and at the bottom.
    pub top_layer_count: u32,
    pub bottom_layer_count: u32,
    pub sparse_infill_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportedForSlicer {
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
}

/// The suggested settings of `target`, for its own nozzle. `None` when its
/// pinned profile has none, such as a target pinned before printer
/// profiles carried them; `set_target` with `refresh` takes them from the
/// library.
pub fn settings(_target: &Target) -> Option<SlicerSettings> {
    // PENDING ACW-51: Target::print_defaults() for the target's nozzle.
    None
}

/// The point of the plate the part is centred on: the middle of the
/// printer's printable area, in the plate coordinates its slicer uses.
pub fn plate_center_mm(target: &Target) -> [f64; 2] {
    let usable = &target.printer.usable;
    [usable.x_mm / 2.0, usable.y_mm / 2.0]
}

/// The worker's `print` field for `part` at `version`, its whole geometry
/// hash, made for the target `name` (architecture, "Worker API"). The
/// metadata records the target and the settings, each value as text.
pub fn layout(
    part: &str,
    version: &str,
    name: &str,
    target: &Target,
    settings: Option<&SlicerSettings>,
) -> Value {
    let mut metadata = Map::new();
    let mut put = |key: &str, value: String| {
        metadata.insert(key.to_owned(), Value::String(value));
    };
    put("part", part.to_owned());
    put("version", version.to_owned());
    put("orientation", "as_modeled".to_owned());
    put("target", name.to_owned());
    put("made_for", target.made_for());
    put("printer", target.printer.id.clone());
    put("printer_name", target.printer.name.clone());
    put("nozzle_mm", target.nozzle.diameter_mm.to_string());
    // The name the target and set_target use, such as `hardened_steel`.
    if let Ok(Value::String(material)) = serde_json::to_value(target.nozzle.material) {
        put("nozzle_material", material);
    }
    put("plate", target.plate.clone());
    if let Some(plate) = target.printer.plate(&target.plate) {
        put("plate_name", plate.name.clone());
    }
    put("material", target.material.id.clone());
    put("material_name", target.material.name.clone());
    put("filament", target.material.based_on.clone());
    if let Some(s) = settings {
        put("layer_height_mm", s.layer_height_mm.to_string());
        put("line_width_mm", s.line_width_mm.to_string());
        put("wall_count", s.wall_count.to_string());
        put("top_layer_count", s.top_layer_count.to_string());
        put("bottom_layer_count", s.bottom_layer_count.to_string());
        put("sparse_infill_pct", s.sparse_infill_pct.to_string());
    }
    json!({ "plate_center_mm": plate_center_mm(target), "metadata": metadata })
}

pub struct ExportSlicer3mf;

impl Tool for ExportSlicer3mf {
    const SPEC: ToolSpec = ToolSpec {
        name: "export_slicer_3mf",
        version: 1,
        group: Group::Export,
        effect: Effect::Io,
        risk: Risk::Safe,
        executor: &[Runs::Worker, Runs::Core],
        fit_critical: false,
        summary: "A 3MF for OrcaSlicer, Bambu Studio or PrusaSlicer in exports/: the part as modeled, on the middle of its target's plate, with the target and the suggested settings in the file and the answer (F-509). The user picks them in the slicer.",
        requirements: &["F-509", "F-800"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::CheckFailed,
        ],
    };
    type Input = ExportSlicer3mfInput;
    type Measure = ExportedForSlicer;

    fn example() -> Example {
        Example {
            input: json!({ "part": "motor_mount" }),
            measure: json!({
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

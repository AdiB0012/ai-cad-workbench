//! `export_slicer_3mf@1`: a 3MF for a slicer: the part oriented and placed on its target's plate, with the target and the suggested settings in the file (F-509).
//!
//! The file is a standard 3MF. A slicer applies a printer, a filament, a
//! plate type and print settings only from its own project files, so the
//! file records them and the answer lists them; the user picks them in the
//! slicer (Appendix A, 2.14).

use acw_checks::orientation;
use acw_print::packing::{Lying, Piece};
use acw_print::{Target, VolumeVerdict};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::envelope::Warning;
use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::check_printability::Orientation;
use crate::types::*;

/// What ends the file's name, after the part and its version:
/// `<part>-<version>-print.3mf`. It keeps the file apart from the plain
/// 3MF of the same version (`export@1`). A part that was turned has
/// [`super::export::laid_tag`] before it.
pub const SUFFIX: &str = "print";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportSlicer3mfInput {
    pub part: Id,
    /// Default: as laid down, or as modeled.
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

/// The warning on what lies in the way once the slicer moved it to the middle
/// of the plate.
pub const MOVED_INTO_THE_WAY: &str = "MOVED_INTO_THE_WAY";

/// The [`MOVED_INTO_THE_WAY`] warning on `part`, of which `called` says which
/// piece it is.
pub fn moved_into_the_way(part: &str, called: &str) -> Warning {
    Warning::new(MOVED_INTO_THE_WAY)
        .in_part(part)
        .saying(format!(
            "the slicer moves everything to the middle of the plate, where {called} lies on a \
             place the printer cannot reach; move it back there before slicing"
        ))
}

/// The threshold angle to set in the slicer for a file that prints with
/// `supports`.
pub fn support_angle_deg(supports: Option<bool>) -> Option<u32> {
    supports
        .filter(|supports| *supports)
        .and_then(|_| acw_checks::support_angle_deg())
}

/// The suggested settings of `target`, for its own nozzle. `None` when its
/// pinned profile has none, such as a target pinned before printer
/// profiles carried them; `set_target` with `refresh` takes them from the
/// library.
pub fn settings(target: &Target) -> Option<SlicerSettings> {
    target.print_defaults().map(|d| SlicerSettings {
        layer_height_mm: d.layer_height_mm,
        line_width_mm: d.line_width_mm,
        wall_count: d.wall_loops,
        top_layer_count: d.top_shell_layers,
        bottom_layer_count: d.bottom_shell_layers,
        sparse_infill_pct: d.sparse_infill_pct,
    })
}

/// Where the part goes on the plate, and why it may not print there.
#[derive(Debug, Clone, PartialEq)]
pub struct Placement {
    /// The point of the plate the middle of the part's box sits over,
    /// counted from the front-left corner of the printable area.
    pub plate_center_mm: [f64; 2],
    /// How far it is turned about Z, counter-clockwise from above: 0 unless it
    /// fits only like that.
    pub turn_deg: u16,
    /// How far a slicer moves it from there ([`acw_print::Usable::slicer_move`]).
    pub slicer_move_mm: Option<[f64; 2]>,
    /// Why the part does not fit the plate as it lies, in English, for a
    /// `DOES_NOT_FIT` warning. The file is written all the same: the user
    /// may scale or split the part in the slicer (AD-17).
    pub problem: Option<String>,
}

/// Where a part that lies as `lying` goes on the plate of `target` (F-509,
/// F-802), turned about Z where it fits only like that. The middle of the bed
/// when the part lies there clear of every exclusion zone, else the free place
/// nearest it ([`acw_print::Usable::spot_on_plate`]). A part with no such
/// place, or too tall, goes on the middle with the reason. A part whose box
/// is not known, such as one without a body, goes on the middle: the
/// worker then refuses what it cannot export.
pub fn placement(target: &Target, lying: Option<&orientation::Lying>) -> Placement {
    let usable = &target.printer.usable;
    let middle = usable.middle_mm();
    let Some(lying) = lying else {
        return Placement {
            plate_center_mm: middle,
            turn_deg: 0,
            slicer_move_mm: None,
            problem: None,
        };
    };
    let fit = lying.fit(usable);
    let turned = lying.outline().turned(fit.turn_deg);
    let piece = Piece::of(&turned, false);
    let spot = if usable.clears_the_middle(&piece) {
        Some(middle)
    } else {
        usable.spot_on_plate(turned.size_mm[0], turned.size_mm[1])
    };
    let problem = if spot.is_some() && fit.verdict != VolumeVerdict::TooBig {
        None
    } else {
        let why = fit
            .problem()
            .unwrap_or_else(|| "it finds no place on the plate".to_owned());
        // NF-12: an imported printer's name came from a slicer's file.
        Some(format!("on the {}, {why}", target.printer.label()))
    };
    let center_mm = spot.unwrap_or(middle);
    Placement {
        plate_center_mm: center_mm,
        turn_deg: fit.turn_deg,
        slicer_move_mm: usable.slicer_move(&[Lying { piece, center_mm }]),
        problem,
    }
}

/// The worker's `print` field for `part`, which the user knows as `called`,
/// at `version`, its whole geometry hash, made for the target `name`
/// (architecture, "Worker API"). The metadata records the target, the
/// settings and how the part lies, each value as text: `as_modeled`, `face:`
/// and the face on the plate, or `up:` and the direction that points up.
pub fn layout(
    part: &str,
    called: &str,
    version: &str,
    name: &str,
    target: &Target,
    placed: &Placement,
    lies: &str,
) -> Value {
    let lies = if lies.is_empty() { "as_modeled" } else { lies };
    let mut metadata = made_for(name, target);
    for (key, value) in [
        ("part", part),
        // The slicer lists the part by it.
        ("name", called),
        ("version", version),
        ("orientation", lies),
    ] {
        metadata.insert(key.to_owned(), Value::String(value.to_owned()));
    }
    let center = target.printer.usable.in_slicer(placed.plate_center_mm);
    let mut print = json!({ "plate_center_mm": center, "metadata": metadata });
    if placed.turn_deg != 0 {
        print["turn_deg"] = json!(placed.turn_deg);
    }
    print
}

/// What the metadata of a file for a slicer says of the target `name` it is
/// made for, and of the settings to pick, each value as text.
pub fn made_for(name: &str, target: &Target) -> Map<String, Value> {
    let mut metadata = Map::new();
    let mut put = |key: &str, value: String| {
        metadata.insert(key.to_owned(), Value::String(value));
    };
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
    if let Some(s) = settings(target) {
        put("layer_height_mm", s.layer_height_mm.to_string());
        put("line_width_mm", s.line_width_mm.to_string());
        put("wall_count", s.wall_count.to_string());
        put("top_layer_count", s.top_layer_count.to_string());
        put("bottom_layer_count", s.bottom_layer_count.to_string());
        put("sparse_infill_pct", s.sparse_infill_pct.to_string());
    }
    metadata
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
        summary: "A 3MF for a slicer in exports/: the part as it lies on its plate (F-509). The answer lists the settings to pick.",
        requirements: &["F-509", "F-800", "F-506"],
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

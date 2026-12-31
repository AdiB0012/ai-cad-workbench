//! `export@1`: write a part as STEP, STL or 3MF (F-702), a flat face's outline as DXF or SVG, or a part or the whole assembly as glTF (F-703); the file name carries the version hash, so no version overwrites another (F-209).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Format {
    Step,
    Stl,
    #[serde(rename = "3mf")]
    ThreeMf,
    Dxf,
    Svg,
    Glb,
}

impl Format {
    /// The file's extension, which is also the worker's name for the
    /// format.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Step => "step",
            Self::Stl => "stl",
            Self::ThreeMf => "3mf",
            Self::Dxf => "dxf",
            Self::Svg => "svg",
            Self::Glb => "glb",
        }
    }

    /// Whether the file holds the outline of a flat face, not a solid
    /// (F-703).
    pub fn is_outline(self) -> bool {
        matches!(self, Self::Dxf | Self::Svg)
    }
}

/// How many hex digits of a part's version an export carries, in the
/// file's name and in its answer (Appendix A, 2.10). Two versions that share
/// them still get two files: no export replaces a file that differs.
pub const VERSION_DIGITS: usize = 8;

/// What a file's name says, after the version, of a part that was turned
/// before it was written (F-506): nothing as modeled, else `-laid` and four
/// hex digits that stand for how the part lies, `lies` as
/// [`acw_core::rebuild::lies`] gives it. So a file of the part as it lies
/// now is told from one of the same version laid another way.
pub fn laid_tag(lies: &str) -> String {
    if lies.is_empty() {
        return String::new();
    }
    // FNV-1a, 32 bits: a short, stable name, not a security hash.
    let mut hash: u32 = 0x811c_9dc5;
    for byte in lies.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    format!("-laid{:04x}", (hash >> 16) ^ (hash & 0xffff))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportInput {
    // The summary says what a file without it holds, and `face` too: a
    // description here is read by the model with every request (F-307).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<Id>,
    pub format: Format,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<FaceName>,
    /// Default: as_modeled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orientation: Option<crate::tools::check_printability::Orientation>,
}

impl Validate for ExportInput {
    fn validate(&self) -> Result<(), Problem> {
        if self.part.is_none() && self.format != Format::Glb {
            return Err(Problem::new(
                "part",
                "name the part; only a glb holds the whole assembly",
            ));
        }
        match (self.format.is_outline(), &self.face) {
            (true, None) => {
                return Err(Problem::new(
                    "face",
                    "a dxf and an svg hold the outline of one flat face: name it",
                ));
            }
            (false, Some(_)) => {
                return Err(Problem::new("face", "only a dxf or an svg is of one face"));
            }
            _ => {}
        }
        if self.orientation.is_some() && (self.format.is_outline() || self.format == Format::Glb) {
            return Err(Problem::new(
                "orientation",
                "only a step, a stl or a 3mf is turned",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Exported {
    /// The file, from the project folder.
    pub file: String,
    /// The part's version: the first digits of its geometry hash (AD-14).
    /// That of a whole assembly stands for each part in it and its place.
    pub version: String,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triangles: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_mm3: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<Outline>,
}

/// What a DXF or an SVG shows (F-703).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Outline {
    /// Its width and its height.
    pub size_mm: [f64; 2],
    /// The closed lines inside its border.
    pub holes: u32,
    /// How thick the part is, when it is the same all the way through.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness_mm: Option<f64>,
}

/// The warning on the outline of a part that is not the same all the way
/// through: whoever cuts it from a sheet gets another part.
pub const NOT_A_PLATE: &str = "NOT_A_PLATE";

/// The warning on a glTF of the whole assembly that leaves a part out.
pub const NOT_PLACED: &str = "NOT_PLACED";

pub struct Export;

impl Tool for Export {
    const SPEC: ToolSpec = ToolSpec {
        name: "export",
        version: 1,
        group: Group::Export,
        effect: Effect::Io,
        risk: Risk::Safe,
        executor: &[Runs::Worker],
        fit_critical: false,
        summary: "Writes a part to exports/ (F-702): as DXF or SVG the outline of its flat `face`, as glb without `part` all placed parts (F-703).",
        requirements: &["F-702", "F-703", "F-509", "F-506"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::RefNotFound,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::CheckFailed,
        ],
    };
    type Input = ExportInput;
    type Measure = Exported;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "format": "3mf"
            }),
            measure: json!({
                "file": "exports/chassis-3f9a2c1e.3mf",
                "version": "3f9a2c1e",
                "bytes": 482113,
                "triangles": 21840,
                "volume_mm3": 61740.0
            }),
            warnings: vec![],
        }
    }
}

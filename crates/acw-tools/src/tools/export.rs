//! `export@1`: write a part as STEP, STL or 3MF; the file name carries the version hash, so no version overwrites another (F-702, F-209).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

/// The file format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Format {
    Step,
    Stl,
    #[serde(rename = "3mf")]
    ThreeMf,
}

impl Format {
    /// The file's extension, which is also the worker's name for the
    /// format.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Step => "step",
            Self::Stl => "stl",
            Self::ThreeMf => "3mf",
        }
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
    pub part: Id,
    pub format: Format,
    /// Default: as_modeled. best: as set_orientation laid the part down, or
    /// while it is not, the way score_orientations puts first (F-506).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orientation: Option<crate::tools::check_printability::Orientation>,
}

impl Validate for ExportInput {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Exported {
    /// The file, from the project folder.
    pub file: String,
    /// The part's version: the first digits of its geometry hash (AD-14).
    pub version: String,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triangles: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_mm3: Option<f64>,
}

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
        summary: "Write a part as STEP, STL or 3MF to exports/ (F-702). The file name carries the part's version hash, so an export never overwrites another version (AD-14, F-209).",
        requirements: &["F-702", "F-509", "F-506"],
        errors: &[
            ErrorCode::InvalidInput,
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

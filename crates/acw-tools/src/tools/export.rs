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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportInput {
    pub part: Id,
    pub format: Format,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orientation: Option<crate::tools::check_printability::Orientation>,
}

impl Validate for ExportInput {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Exported {
    /// The file, from the project folder.
    pub file: String,
    /// The part's version: its geometry hash (AD-14).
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
        requirements: &["F-702", "F-509"],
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

//! `set_export_resolution@1`: how closely the triangles of the project's 3MF
//! and STL files follow the true surfaces (F-702).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};

/// Fine keeps within 0.01 mm of the surface, standard within 0.05 mm and
/// coarse within 0.1 mm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum ExportResolution {
    Fine,
    Standard,
    Coarse,
}

impl From<ExportResolution> for acw_core::Resolution {
    fn from(resolution: ExportResolution) -> Self {
        match resolution {
            ExportResolution::Fine => Self::Fine,
            ExportResolution::Standard => Self::Standard,
            ExportResolution::Coarse => Self::Coarse,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetExportResolutionInput {
    pub resolution: ExportResolution,
}

impl Validate for SetExportResolutionInput {}

/// What `set_export_resolution@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResolutionMeasure {
    pub resolution: ExportResolution,
    /// The farthest a triangle may lie from the true surface.
    pub max_error_mm: f64,
}

pub struct SetExportResolution;

impl Tool for SetExportResolution {
    const SPEC: ToolSpec = ToolSpec {
        name: "set_export_resolution",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        // How much a hole may shrink for a smaller file is the user's
        // choice (AD-04).
        risk: Risk::NeverAi,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "The user sets how closely the triangles of the project's 3MF and STL files follow the true surfaces. STEP is exact, and no part's version changes.",
        requirements: &["F-702", "NF-09"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = SetExportResolutionInput;
    type Measure = ResolutionMeasure;

    fn example() -> Example {
        Example {
            input: json!({ "resolution": "standard" }),
            measure: json!({ "resolution": "standard", "max_error_mm": 0.05 }),
            warnings: vec![],
        }
    }
}

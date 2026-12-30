//! `add_import@1`: a STEP, STL, 3MF or OBJ file in a part, to design around or
//! after (F-700, F-701, F-704, F-103; Appendix A, 2.37; Appendix B, 4.3).
//!
//! An import is a reference like a bought component: it stands beside the
//! part's bodies, and is in no volume, no check and no export.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::tools::keep_reference::EXAMPLE_MODEL;
use crate::tools::set_orientation::Upward;
use crate::types::{Angle, BBox, Id, Intent, Length, PlaneRef, Point};

/// What one unit of an STL or OBJ file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum FileUnit {
    Mm,
    Cm,
    M,
    Inch,
}

/// What of the file lies at the point it is placed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum FileOrigin {
    /// The file's own origin.
    File,
    /// The middle of its underside.
    Base,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddImportInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    /// A STEP, STL, 3MF or OBJ file the project holds (keep_reference).
    #[schemars(extend("pattern" = r"^[0-9a-f]{64}\.(step|stl|3mf|obj)$"))]
    pub file: String,
    /// What one unit of an STL or OBJ file is. Default: mm. A STEP or 3MF
    /// file says it itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<FileUnit>,
    /// It is as large as the real thing, so the project's scale makes it
    /// smaller. Default: it is as large as it is meant to be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_size: Option<bool>,
    /// It stands out of this plane.
    pub on: PlaneRef,
    /// The axis of the file that points out of the plane. Default: +Z.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up: Option<Upward>,
    /// What of it lies at at_mm. Default: the file's own origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<FileOrigin>,
    /// Where it stands in the plane's frame. Default: the origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_mm: Option<Point>,
    /// About the plane's normal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_deg: Option<Angle>,
    /// Along the plane's outward normal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_mm: Option<Length>,
    /// It goes in where it stood out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverse: Option<bool>,
}

impl Validate for AddImportInput {
    fn validate(&self) -> Result<(), Problem> {
        use acw_core::reference::Format;
        match Format::of(&self.file) {
            Some(format) if format.is_model() => {
                if self.unit.is_none() || format.takes_unit() {
                    return Ok(());
                }
                Err(Problem::new(
                    "unit",
                    "a STEP or 3MF file says itself what its unit is; leave unit out",
                ))
            }
            Some(format) if format.is_drawing() => Err(Problem::new(
                "file",
                "an SVG or DXF file is a drawing; add_drawing makes a sketch of it",
            )),
            _ => Err(Problem::new(
                "file",
                "an import is a STEP, STL, 3MF or OBJ file of the project, by its name in \
                 references/",
            )),
        }
    }
}

/// What `add_import@1` reports: the file as it stands in the part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportMeasure {
    pub bbox_mm: BBox,
    /// None of a file of triangles that is no closed body
    pub solid_count: u32,
    pub face_count: u32,
}

pub struct AddImport;

impl Tool for AddImport {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_import",
        version: 1,
        group: Group::Component,
        effect: Effect::Propose,
        risk: Risk::NeverAi,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "The user puts a STEP, STL, 3MF or OBJ file of the project into a part, to design around. It is a reference: in no volume, check or export, and it cuts nothing.",
        requirements: &["F-700", "F-701", "F-704", "F-103"],
        errors: &FEATURE_ERRORS,
    };
    type Input = AddImportInput;
    type Measure = ImportMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "motor_mount",
                "id": "motor",
                "intent": "The maker's model of the motor this mount holds",
                "file": EXAMPLE_MODEL,
                "on": { "face": "plate.end" },
                "up": "+Y",
                "origin": "base",
                "at_mm": [0, 25]
            }),
            measure: json!({
                "bbox_mm": {
                    "min": [-18.5, 6.5, 5.5],
                    "max": [18.5, 43.5, 73.9],
                    "size": [37.0, 37.0, 68.4]
                },
                "solid_count": 1,
                "face_count": 64
            }),
            warnings: vec![],
        }
    }
}

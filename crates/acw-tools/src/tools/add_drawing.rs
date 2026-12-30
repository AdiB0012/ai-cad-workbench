//! `add_drawing@1`: the outlines of an SVG or DXF file as a sketch (F-701;
//! Appendix A, 2.56; Appendix B, "Drawings").
//!
//! The geometry worker reads the file, and the sketch keeps what it found. An
//! `add_extrude` of the sketch then engraves a logo or makes a plate.

use acw_core::reference::Format;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::types::{Angle, Id, Intent, Point, PositiveLength, SketchOn};

/// A drawing in the examples: the SHA-256 of nothing anybody has.
const EXAMPLE_DRAWING: &str =
    "5feceb66ffc86f38d952786c6d696c79c2dbc239dd4e91b46729d73a27fb57e9.svg";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddDrawingInput {
    pub part: Id,
    /// The sketch.
    pub id: Id,
    pub intent: Intent,
    /// The body it draws on. Default: main.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    /// An SVG or DXF file the project holds (keep_reference).
    #[schemars(extend("pattern" = r"^[0-9a-f]{64}\.(svg|dxf)$"))]
    pub file: String,
    pub on: SketchOn,
    /// How wide the outlines are together, before they are turned. The height
    /// follows.
    pub width_mm: PositiveLength,
    /// Where their middle lies. Default: the origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centre_mm: Option<Point>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle_deg: Option<Angle>,
    /// Whether an outline that goes round all others, such as the edge of a
    /// sheet, is one of them. Default: true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<bool>,
}

impl Validate for AddDrawingInput {
    fn validate(&self) -> Result<(), Problem> {
        if Format::of(&self.file).is_some_and(Format::is_drawing) {
            return Ok(());
        }
        Err(Problem::new(
            "file",
            "a drawing is an SVG or DXF file of the project, by its name in references/",
        ))
    }
}

/// What `add_drawing@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DrawingMeasure {
    /// How wide and how high the outlines are before they are turned
    pub size_mm: [f64; 2],
    pub outline_count: usize,
    pub curve_count: usize,
    /// How many things of the file no sketch can use, such as open lines
    pub left_out_count: u64,
}

pub struct AddDrawing;

impl Tool for AddDrawing {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_drawing",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::NeverAi,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "The user brings the outlines of an SVG or DXF file into a part as a sketch, as wide as they say. add_extrude engraves it, raises it or makes a plate of it.",
        requirements: &["F-701", "F-101"],
        errors: &FEATURE_ERRORS,
    };
    type Input = AddDrawingInput;
    type Measure = DrawingMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "lid",
                "id": "logo",
                "intent": "The club's logo on the lid",
                "file": EXAMPLE_DRAWING,
                "on": { "face": "plate.end" },
                "width_mm": 42,
                "centre_mm": [0, 12]
            }),
            measure: json!({
                "size_mm": [42.0, 18.3],
                "outline_count": 9,
                "curve_count": 164,
                "left_out_count": 1
            }),
            warnings: vec![],
        }
    }
}

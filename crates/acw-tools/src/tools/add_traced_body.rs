//! `add_traced_body@1`: a smooth body along the lines the user traced on
//! blueprints (F-101, F-700). What the tool adds is a sketch for each section,
//! a loft through them that follows the lines and, with a wall, a shell. So
//! the body is an ordinary one, and it follows a line that is drawn anew.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_body_over::Opening;
use crate::types::*;

// How square a section is: an oval, one with fuller corners, or nearly a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Roundness {
    Round,
    Soft,
    Boxy,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Station {
    /// What is there, such as front_of_cockpit.
    pub id: Id,
    pub at_mm: f64,
    /// Default: the body's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<Roundness>,
}

// The lengths are numbers and no expressions: they say where on the traced
// lines, which are numbers too.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddTracedBodyInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    /// Default: all in the part that no body follows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<List<Id, 2, 5>>,
    /// Where the shape changes, along the body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sections: Option<List<Station, 1, 20>>,
    /// Default: that of the traced front view, or else soft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<Roundness>,
    /// Default: with the lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_mm: Option<f64>,
    /// Z of a flat underside, in place of a traced one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flat_at_mm: Option<f64>,
    /// Default: solid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_mm: Option<PositiveLength>,
    /// Of a hollow body. Default: under, or else end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<List<Opening, 1, 3>>,
}

impl Validate for AddTracedBodyInput {
    fn validate(&self) -> Result<(), Problem> {
        if let (Some(from), Some(to)) = (self.from_mm, self.to_mm)
            && from >= to
        {
            return Err(Problem::new(
                "to_mm",
                format!("the body ends at {to} mm, which is not past its start at {from} mm"),
            ));
        }
        let lines = self.lines.as_ref().map_or(&[][..], |lines| &lines.0);
        if let Some(i) = (1..lines.len()).find(|&i| lines[..i].contains(&lines[i])) {
            return Err(Problem::new(
                format!("lines[{i}]"),
                format!("{:?} is listed twice", lines[i].as_str()),
            ));
        }
        let sections = self.sections.as_ref().map_or(&[][..], |all| &all.0);
        let twice = |i: &usize| sections[..*i].iter().any(|s| s.id == sections[*i].id);
        if let Some(i) = (1..sections.len()).find(twice) {
            return Err(Problem::new(
                format!("sections[{i}].id"),
                format!("two sections have the id {:?}", sections[i].id.as_str()),
            ));
        }
        crate::tools::add_body_over::openings(
            self.open.as_ref(),
            self.wall_mm.is_some(),
            self.flat_at_mm.is_some(),
        )
    }
}

/// How near a body stays to a line it follows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LineKept {
    /// The sketch with the line
    pub line: Id,
    /// The largest distance between the body and the line
    pub off_mm: f64,
    /// Where that is, along the body
    pub at_mm: f64,
}

/// A section as the lines give it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StationMeasure {
    /// Its sketch
    pub sketch: Id,
    pub at_mm: f64,
    pub width_mm: f64,
    pub height_mm: f64,
}

/// What `add_traced_body@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TracedBodyMeasure {
    /// Volume of the part's body after the change
    pub volume_mm3: f64,
    pub volume_change_mm3: f64,
    pub bbox_mm: BBox,
    /// Names the features made (Appendix B, 5.1)
    pub faces_made: Vec<String>,
    /// How near the body stays to each line
    pub lines: Vec<LineKept>,
    /// The new body
    pub body: Id,
    /// The way it runs
    pub along: BaseAxis,
    pub from_mm: f64,
    pub to_mm: f64,
    /// How much shorter the body is than the lines, or than asked for: where
    /// they lie too close together for a body
    pub left_out_mm: f64,
    pub sections: Vec<StationMeasure>,
}

pub struct AddTracedBody;

impl Tool for AddTracedBody {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_traced_body",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "A smooth body along the lines the user traced on blueprints (get_model_summary lists them), hollow with wall_mm. Name the sections; the lines give their sizes.",
        requirements: &["F-101", "F-700", "F-504"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::RefNotFound,
            ErrorCode::RefAmbiguous,
            ErrorCode::KernelFailed,
        ],
    };
    type Input = AddTracedBodyInput;
    type Measure = TracedBodyMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "nose",
                "id": "skin",
                "intent": "The nose, along the lines the user traced",
                "sections": [
                    { "id": "tip", "at_mm": 4, "shape": "round" },
                    { "id": "front_of_cockpit", "at_mm": 180, "shape": "boxy" }
                ],
                "wall_mm": 1.2
            }),
            measure: json!({
                "volume_mm3": 32480.0,
                "volume_change_mm3": 32480.0,
                "bbox_mm": {
                    "min": [4.0, -55.0, 7.0],
                    "max": [200.0, 55.0, 63.0],
                    "size": [196.0, 110.0, 56.0]
                },
                "faces_made": [
                    "skin.end", "skin.side[skin]", "skin.start",
                    "skin_hollow.inner[skin.side[skin]]", "skin_hollow.inner[skin.start]"
                ],
                "lines": [
                    { "line": "upper_edge", "off_mm": 0.02, "at_mm": 9.4 },
                    { "line": "lower_edge", "off_mm": 0.01, "at_mm": 6.1 },
                    { "line": "left_side", "off_mm": 0.02, "at_mm": 7.8 }
                ],
                "body": "main",
                "along": "X",
                "from_mm": 4.0,
                "to_mm": 200.0,
                "left_out_mm": 4.0,
                "sections": [
                    { "sketch": "skin_tip", "at_mm": 4.0, "width_mm": 24.6, "height_mm": 12.1 },
                    {
                        "sketch": "skin_front_of_cockpit", "at_mm": 180.0,
                        "width_mm": 99.8, "height_mm": 51.7
                    },
                    { "sketch": "skin_end", "at_mm": 200.0, "width_mm": 110.0, "height_mm": 53.0 }
                ]
            }),
            warnings: vec![],
        }
    }
}

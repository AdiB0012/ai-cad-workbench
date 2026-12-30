//! `add_body_over@1`: a smooth body of one's own over a model the user brought
//! in (F-704, F-101). The model is only measured. What the tool adds is a
//! sketch for each section, a loft through them and, with a wall, a shell, so
//! the body is an ordinary one and stays when the import goes.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

// What a hollow body leaves open: its low or its high end along the axis, or
// its flat underside.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Opening {
    Start,
    End,
    Under,
}

// The lengths are numbers and no expressions: the model is looked at once, and
// a parameter could not move the sections later.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddBodyOverInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    /// The import in this part.
    pub over: Id,
    /// Default: its longest side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub along: Option<BaseAxis>,
    /// Where the body starts, along it. Default: with the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_mm: Option<f64>,
    /// From section to section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every_mm: Option<f64>,
    /// Finer gaps, fins and arms are smoothed away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail_mm: Option<f64>,
    /// Z of a flat underside. Default: round all about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flat_at_mm: Option<f64>,
    /// Keep them above a flat underside. Default: straight down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undercuts: Option<bool>,
    /// Default: true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mirrored: Option<bool>,
    /// Default: solid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_mm: Option<PositiveLength>,
    /// Of a hollow body. Default: under, or else end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<List<Opening, 1, 3>>,
}

impl Validate for AddBodyOverInput {
    fn validate(&self) -> Result<(), Problem> {
        for (field, value) in [("every_mm", self.every_mm), ("detail_mm", self.detail_mm)] {
            if let Some(value) = value
                && value <= 0.0
            {
                return Err(Problem::new(field, format!("{value} mm must be above 0")));
            }
        }
        if let (Some(from), Some(to)) = (self.from_mm, self.to_mm)
            && from >= to
        {
            return Err(Problem::new(
                "to_mm",
                format!("the body ends at {to} mm, which is not past its start at {from} mm"),
            ));
        }
        let flat = self.flat_at_mm.is_some();
        if flat && self.along == Some(BaseAxis::Z) {
            return Err(Problem::new(
                "flat_at_mm",
                "a body along Z has no underside of its own; leave flat_at_mm out",
            ));
        }
        if self.undercuts == Some(true) && !flat {
            return Err(Problem::new(
                "undercuts",
                "only a body with a flat underside (flat_at_mm) fills undercuts",
            ));
        }
        openings(self.open.as_ref(), self.wall_mm.is_some(), flat)
    }
}

/// What the openings of a body need: a wall, and a flat underside for one
/// below.
pub(crate) fn openings(
    open: Option<&List<Opening, 1, 3>>,
    hollow: bool,
    flat: bool,
) -> Result<(), Problem> {
    let Some(open) = open else {
        return Ok(());
    };
    if !hollow {
        return Err(Problem::new(
            "open",
            "only a hollow body has openings; give wall_mm as well",
        ));
    }
    let open = &open.0;
    if open.contains(&Opening::Under) && !flat {
        return Err(Problem::new(
            "open",
            "only a flat underside opens; give its height as flat_at_mm",
        ));
    }
    if (1..open.len()).any(|i| open[..i].contains(&open[i])) {
        return Err(Problem::new("open", "an opening is listed twice"));
    }
    Ok(())
}

/// What `add_body_over@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BodyOverMeasure {
    /// Volume of the part's body after the change
    pub volume_mm3: f64,
    pub volume_change_mm3: f64,
    pub bbox_mm: BBox,
    /// Names the features made (Appendix B, 5.1)
    pub faces_made: Vec<String>,
    /// How far the smooth sides stray from the calm shape the sections draw.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stray_mm: Option<f64>,
    /// The two sections it happens between
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stray_between: Option<[Id; 2]>,
    /// The new body
    pub body: Id,
    /// How many sections it has. The sketch of the first is <id>_1.
    pub section_count: usize,
    /// The way the sections follow each other
    pub along: BaseAxis,
    pub from_mm: f64,
    pub to_mm: f64,
    pub every_mm: f64,
    /// How much shorter the body is than asked for, or than the model: where
    /// nothing as thick as detail_mm hangs together with it
    pub left_out_mm: f64,
    pub detail_mm: f64,
    /// How far the outside lies from the model without its fine parts, mostly
    pub off_mm: f64,
    /// and at most
    pub most_off_mm: f64,
    /// Where that is, along the axis
    pub most_off_at_mm: f64,
}

pub struct AddBodyOver;

impl Tool for AddBodyOver {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_body_over",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker, Runs::Worker],
        fit_critical: false,
        summary: "A smooth body of our own over a model the user brought in, hollow with wall_mm: sketches, a loft and a shell. The model is only measured (F-704).",
        requirements: &["F-704", "F-101", "F-504"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::RefNotFound,
            ErrorCode::RefAmbiguous,
            ErrorCode::KernelFailed,
        ],
    };
    type Input = AddBodyOverInput;
    type Measure = BodyOverMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "cover",
                "id": "skin",
                "intent": "The outside of the cover, after the model the user brought in",
                "over": "reference",
                "flat_at_mm": 12,
                "wall_mm": 1.6,
                "open": ["under"]
            }),
            measure: json!({
                "volume_mm3": 48210.0,
                "volume_change_mm3": 48210.0,
                "bbox_mm": {
                    "min": [-120.0, -42.5, 12.0],
                    "max": [120.0, 42.5, 61.2],
                    "size": [240.0, 85.0, 49.2]
                },
                "faces_made": [
                    "skin.end", "skin.side[skin]", "skin.side[under]", "skin.start",
                    "skin_hollow.inner[skin.end]", "skin_hollow.inner[skin.side[skin]]",
                    "skin_hollow.inner[skin.start]"
                ],
                "stray_mm": 0.12,
                "stray_between": ["skin_3", "skin_4"],
                "body": "main",
                "section_count": 21,
                "along": "X",
                "from_mm": -120.0,
                "to_mm": 120.0,
                "every_mm": 12.0,
                "left_out_mm": 0.0,
                "detail_mm": 4.8,
                "off_mm": 0.21,
                "most_off_mm": 1.9,
                "most_off_at_mm": -84.0
            }),
            warnings: vec![],
        }
    }
}

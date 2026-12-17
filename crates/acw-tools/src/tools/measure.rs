//! `measure@1`: exact measurements of named faces, edges or a whole part, from the kernel (F-109).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

/// What to measure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Quantity {
    Bbox,
    Distance,
    Angle,
    Radius,
    Area,
    Thickness,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MeasureInput {
    pub part: Id,
    pub what: Quantity,
    /// The faces or edges to measure; none for the whole part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refs: Option<List<FaceOrEdge, 0, 2>>,
}

impl Validate for MeasureInput {
    /// A distance or an angle lies between two references and a radius
    /// belongs to one; the box, area and thickness are of one reference or,
    /// with none, of the whole part.
    fn validate(&self) -> Result<(), Problem> {
        let count = self.refs.as_ref().map_or(0, List::len);
        let (allowed, needs): (&[usize], &str) = match self.what {
            Quantity::Distance | Quantity::Angle => (&[2], "two references"),
            Quantity::Radius => (&[1], "one reference"),
            Quantity::Bbox | Quantity::Area | Quantity::Thickness => {
                (&[0, 1], "one reference, or none for the whole part")
            }
        };
        if allowed.contains(&count) {
            Ok(())
        } else {
            Err(Problem::new(
                "refs",
                format!("this measurement takes {needs}, not {count}"),
            ))
        }
    }
}

/// One measurement, in the field its quantity names.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Measurement {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox_mm: Option<BBox>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area_mm2: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness_mm: Option<f64>,
}

pub struct Measure;

impl Tool for Measure {
    const SPEC: ToolSpec = ToolSpec {
        name: "measure",
        version: 1,
        group: Group::Query,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Worker],
        fit_critical: false,
        summary: "Exact measurements of named faces, edges or a whole part from the kernel, never from the mesh (F-109): size, distance, angle, radius, area.",
        requirements: &["F-109", "F-201"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::RefNotFound,
            ErrorCode::RefAmbiguous,
        ],
    };
    type Input = MeasureInput;
    type Measure = Measurement;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "what": "distance",
                "refs": [
                    {
                        "face": "floor.start"
                    },
                    {
                        "face": "floor.end"
                    }
                ]
            }),
            measure: json!({
                "distance_mm": 3.0
            }),
            warnings: vec![],
        }
    }
}

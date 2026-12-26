//! `measure@1`: exact measurements of named faces and edges, of a whole
//! part, or between two parts, from the kernel (F-109).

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
pub enum Quantity {
    Bbox,
    Distance,
    Angle,
    Radius,
    Area,
    Thickness,
    Length,
    Diameter,
    AxisDistance,
}

impl Quantity {
    /// Whether it lies between two references, which may be of two parts.
    pub fn is_between(self) -> bool {
        matches!(self, Self::Distance | Self::Angle | Self::AxisDistance)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MeasureInput {
    pub part: Id,
    pub what: Quantity,
    /// Faces or edges; none for the whole part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refs: Option<List<FaceOrEdge, 0, 2>>,
    /// Where the part stands. Default: as modeled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Id>,
    /// The second reference's part, when another. No refs: the gap between
    /// the two.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_part: Option<Id>,
    /// Its place, or another place of the same part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_place: Option<Id>,
}

impl MeasureInput {
    /// Whether the call is about two parts, or two places of one.
    pub fn is_of_two(&self) -> bool {
        self.to_part.is_some() || self.to_place.is_some()
    }

    /// The part the second reference is of.
    pub fn second_part(&self) -> &Id {
        self.to_part.as_ref().unwrap_or(&self.part)
    }

    /// What [`Validate`] asks, with `count` references: a line of a cut is
    /// one too (`measure_cut@1`).
    ///
    /// A distance or an angle lies between two references; a radius, a
    /// diameter and a length belong to one; the box, area and thickness are
    /// of one reference or, with none, of the whole part. Between two parts
    /// a distance without references is the gap between them.
    pub(super) fn validate_count(&self, count: usize) -> Result<(), Problem> {
        let other = if self.to_part.is_some() {
            "to_part"
        } else {
            "to_place"
        };
        if self.is_of_two() && !self.what.is_between() {
            return Err(Problem::new(
                other,
                "only a distance, an angle or an axis_distance is measured to another part",
            ));
        }
        let (allowed, needs): (&[usize], &str) = match self.what {
            Quantity::Distance if self.is_of_two() => (
                &[0, 2],
                "two references, or none for the gap between the parts",
            ),
            Quantity::Distance | Quantity::Angle | Quantity::AxisDistance => {
                (&[2], "two references")
            }
            Quantity::Radius | Quantity::Length | Quantity::Diameter => (&[1], "one reference"),
            Quantity::Bbox | Quantity::Area | Quantity::Thickness => {
                (&[0, 1], "one reference, or none for the whole part")
            }
        };
        if !allowed.contains(&count) {
            return Err(Problem::new(
                "refs",
                format!("this measurement takes {needs}, not {count}"),
            ));
        }
        if count == 0
            && self.is_of_two()
            && self.second_part() == &self.part
            && self.to_place == self.place
        {
            return Err(Problem::new(
                other,
                "there is no gap from a part to itself: name another part or another place",
            ));
        }
        Ok(())
    }
}

impl Validate for MeasureInput {
    fn validate(&self) -> Result<(), Problem> {
        self.validate_count(self.refs.as_ref().map_or(0, List::len))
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
    /// Of an edge, or of the pin whose diameter was asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diameter_mm: Option<f64>,
    /// How deep the hole whose diameter was asked for goes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_mm: Option<f64>,
    /// An axis_distance along X, Y and Z.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub along_mm: Option<[f64; 3]>,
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
        summary: "Exact measurements of faces and edges, a part or two parts (F-109). diameter also gives a hole's depth or a pin's length; axis_distance is between two holes' centres, or from one to a side.",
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
                "part": "motor_mount",
                "what": "axis_distance",
                "refs": [
                    {
                        "face": "motor_screws[a].wall"
                    },
                    {
                        "face": "motor_screws[b].wall"
                    }
                ]
            }),
            measure: json!({
                "distance_mm": 16.0,
                "along_mm": [16.0, 0.0, 0.0]
            }),
            warnings: vec![],
        }
    }
}

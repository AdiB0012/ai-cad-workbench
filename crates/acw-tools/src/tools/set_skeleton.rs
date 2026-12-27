//! `set_skeleton@1`: create, change or remove a named plane, axis, point or
//! space of the project's skeleton (F-117, F-407).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

/// An axis along X, Y or Z through a point of the project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct AxisThrough {
    pub axis: BaseAxis,
    /// A point the axis runs through: x, y and z in the project.
    pub through_mm: [Length; 3],
}

/// A box in the project between its smallest and its largest corner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct SpaceBetween {
    /// Smallest x, y and z.
    pub from_mm: [Length; 3],
    /// Largest.
    pub to_mm: [Length; 3],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetSkeletonInput {
    /// The element's name, such as front_axle. An element of this name is
    /// replaced.
    pub name: Id,
    /// Make it a plane: XY looks up (+Z), XZ looks along -Y and YZ along
    /// +X. offset_mm moves it the way it looks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plane: Option<OffsetPlane>,
    /// Make it an axis, such as an axle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<AxisThrough>,
    /// Make it a point: x, y and z in the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_mm: Option<[Length; 3]>,
    /// Make it a space, such as the room for a battery. What stands on it
    /// stands on the middle of its floor and has to fit in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<SpaceBetween>,
    /// Why it is there, in one sentence (F-207).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<Intent>,
}

impl Validate for SetSkeletonInput {
    fn validate(&self) -> Result<(), Problem> {
        let kinds = [
            self.plane.is_some(),
            self.axis.is_some(),
            self.point_mm.is_some(),
            self.space.is_some(),
        ];
        if kinds.iter().filter(|given| **given).count() > 1 {
            return Err(Problem::new(
                "name",
                "an element is one of plane, axis, point_mm and space; leave all of them out to \
                 remove it",
            ));
        }
        Ok(())
    }
}

/// The kind of a skeleton element.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum ElementKind {
    Plane,
    Axis,
    Point,
    Space,
}

/// What `set_skeleton@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ElementMeasure {
    pub name: String,
    /// What it is now; none once it is removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ElementKind>,
    /// A point of it in the project, with every expression resolved: the
    /// middle of a space's floor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_mm: Option<[f64; 3]>,
    /// The way a plane looks or an axis runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction_unit: Option<[f64; 3]>,
    /// How long a space is along X, Y and Z.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_mm: Option<[f64; 3]>,
    /// The places on it. Those that moved are in the result's `moves`.
    pub places: Vec<String>,
    /// The interfaces on it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interfaces: Vec<String>,
}

pub struct SetSkeleton;

impl Tool for SetSkeleton {
    const SPEC: ToolSpec = ToolSpec {
        name: "set_skeleton",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "Create or change a named plane, axis, point or space of the project's skeleton, or remove it when no kind is given (F-117). Its values may be expressions of parameters, such as wheelbase / 2. Parts stand on it with place_part, and move with it.",
        requirements: &["F-117", "F-119", "F-407", "F-411"],
        errors: &PLACING_ERRORS,
    };
    type Input = SetSkeletonInput;
    type Measure = ElementMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "name": "front_axle",
                "axis": {
                    "axis": "Y",
                    "through_mm": [{ "expr": "wheelbase / 2" }, 0, { "expr": "axle_h" }]
                },
                "intent": "The front wheels turn about it"
            }),
            measure: json!({
                "name": "front_axle",
                "kind": "axis",
                "point_mm": [215.0, 0.0, 30.0],
                "direction_unit": [0.0, 1.0, 0.0],
                "places": ["wheel_fl", "wheel_fr"]
            }),
            warnings: vec![],
        }
    }
}

/// What a call that places parts can fail with: a face that holds one
/// comes from the part's rebuild.
pub(crate) const PLACING_ERRORS: [ErrorCode; 6] = [
    ErrorCode::InvalidInput,
    ErrorCode::LimitExceeded,
    ErrorCode::WorkerCrashed,
    ErrorCode::RefNotFound,
    ErrorCode::RefAmbiguous,
    ErrorCode::KernelFailed,
];

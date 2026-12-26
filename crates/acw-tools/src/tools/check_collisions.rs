//! `check_collisions@1`: which placed parts run into each other, or come
//! nearer than a clearance (F-112).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::set_clearance::WIDEST_MM;
use crate::types::*;

/// How many entries each list of an answer has at most. Its count says how
/// many there are.
pub const LISTED: usize = 20;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckCollisionsInput {
    /// Only these, against all the rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub places: Option<List<Id, 1, ANY>>,
    /// Default: the project's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("minimum" = 0, "maximum" = 100))]
    pub clearance_mm: Option<f64>,
}

impl Validate for CheckCollisionsInput {
    fn validate(&self) -> Result<(), Problem> {
        match self.clearance_mm {
            Some(mm) if !(0.0..=WIDEST_MM).contains(&mm) => Err(Problem::new(
                "clearance_mm",
                format!("a clearance is from 0 to {WIDEST_MM} mm"),
            )),
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum CollisionKind {
    Overlap,
    /// Apart, but nearer than the clearance.
    TooClose,
}

/// One of the two things that meet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CollisionSide {
    pub place: String,
    pub part: String,
    /// The bought part in it that meets the other, such as a screw; left out
    /// for the printed part itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// Its faces there, the one with the most to do with it first.
    pub faces: Vec<String>,
}

/// Two things that do not go together. With one place on both sides, it is a
/// bought part in the way of the part it is in, or of another one there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CollisionFinding {
    pub kind: CollisionKind,
    pub a: CollisionSide,
    pub b: CollisionSide,
    /// Where, in the project's space: the middle of the gap, or of the
    /// overlap's largest piece.
    pub at_mm: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_mm3: Option<f64>,
    /// Length, width and height of that piece, the longest first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_mm: Option<[f64; 3]>,
    /// How deep the one is in the other there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deep_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_mm: Option<f64>,
}

/// Places that could not be compared, with the reason.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlacesNotCompared {
    pub places: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CollisionsMeasure {
    /// The clearance the parts were checked with; without one, only
    /// overlaps are findings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clearance_mm: Option<f64>,
    /// The overlaps, the largest first, then the gaps, the smallest first.
    pub findings: Vec<CollisionFinding>,
    /// The first 20 are listed.
    pub finding_count: u32,
    /// The pairs of places whose parts touch. That is no finding: a wheel
    /// sits on its axle.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub touching: Vec<[String; 2]>,
    pub touching_count: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_compared: Vec<PlacesNotCompared>,
    pub not_compared_count: u32,
    /// The parts without a place. Nothing was compared with them, so they
    /// are not free of collisions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_placed: Vec<String>,
    pub not_placed_count: u32,
}

pub struct CheckCollisions;

impl Tool for CheckCollisions {
    const SPEC: ToolSpec = ToolSpec {
        name: "check_collisions",
        version: 1,
        group: Group::Analysis,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Worker, Runs::Rules],
        fit_critical: false,
        summary: "Which placed parts overlap, or are nearer than the clearance (F-112).",
        requirements: &["F-112"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
        ],
    };
    type Input = CheckCollisionsInput;
    type Measure = CollisionsMeasure;

    fn example() -> Example {
        Example {
            input: json!({ "places": ["wheel_fl", "wheel_fr"], "clearance_mm": 0.5 }),
            measure: json!({
                "clearance_mm": 0.5,
                "findings": [
                    {
                        "kind": "overlap",
                        "a": { "place": "chassis", "part": "chassis", "faces": ["floor.side[n]"] },
                        "b": { "place": "wheel_fl", "part": "wheel", "faces": ["rim.start"] },
                        "at_mm": [215.0, 79.5, 30.0],
                        "volume_mm3": 412.6,
                        "size_mm": [57.4, 8.0, 1.0],
                        "deep_mm": 1.0
                    },
                    {
                        "kind": "too_close",
                        "a": { "place": "chassis", "part": "chassis", "item": "screws[a]",
                               "faces": ["screws[a].head"] },
                        "b": { "place": "wheel_fr", "part": "wheel", "faces": ["rim.start"] },
                        "at_mm": [215.0, -79.85, 30.0],
                        "gap_mm": 0.3
                    }
                ],
                "finding_count": 2,
                "touching": [["chassis", "motor_mount"]],
                "touching_count": 1,
                "not_compared_count": 0,
                "not_placed": ["nose"],
                "not_placed_count": 1
            }),
            warnings: vec![json!({
                "code": "PARTS_NOT_PLACED",
                "message": "nose has no place yet, so nothing was compared with it: whether it \
                            runs into another part is not known"
            })],
        }
    }
}

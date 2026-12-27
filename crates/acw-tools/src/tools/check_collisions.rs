//! `check_collisions@1`: which placed parts run into each other, or come
//! nearer than a clearance, and which cannot be put in where they stand
//! (F-112).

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

/// What cannot be put in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum StuckKind {
    /// No key reaches this screw, or it cannot come out.
    Screw,
    /// The soldering iron does not reach this heat insert.
    Insert,
    /// This bought part has no straight way into its part.
    Bought,
    /// This part has no straight way into the assembly.
    Part,
}

/// A part at a place, or a bought part in it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Thing {
    pub place: String,
    pub part: String,
    /// The bought part, such as a screw; left out for the part itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
}

/// Something that cannot be put in where it stands, also with everything
/// that comes off before it out of the way.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StuckFinding {
    pub kind: StuckKind,
    /// One that its own part is in the way of is so at every place of the
    /// part, and named at the first.
    pub what: Thing,
    /// What is in its way, the nearest first for a tool.
    pub by: Vec<Thing>,
    /// How far the key or the soldering iron gets, and how much room it
    /// needs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs_mm: Option<f64>,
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
    /// What no key, no soldering iron and no straight way reaches. A screw
    /// under a part that comes off first is not among them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stuck: Vec<StuckFinding>,
    pub stuck_count: u32,
    /// Places where nobody could look at that, besides those under
    /// `not_compared`: something may be stuck there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_looked_at: Vec<PlacesNotCompared>,
    pub not_looked_at_count: u32,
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
        summary: "Which placed parts overlap, are too close, or cannot be assembled, such as a \
                  screw no key reaches (F-112).",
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
                "not_placed_count": 1,
                "stuck": [
                    {
                        "kind": "screw",
                        "what": { "place": "chassis", "part": "chassis", "item": "screws[a]" },
                        "by": [{ "place": "wheel_fr", "part": "wheel" }],
                        "free_mm": 12.4,
                        "needs_mm": 52.0
                    }
                ],
                "stuck_count": 1,
                "not_looked_at_count": 0
            }),
            warnings: vec![json!({
                "code": "PARTS_NOT_PLACED",
                "message": "nose has no place yet, so nothing was compared with it: whether it \
                            runs into another part is not known"
            })],
        }
    }
}

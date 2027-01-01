//! `check_collisions@1`: which placed parts run into each other, or come
//! nearer than a clearance, and which cannot be put in where they stand
//! (F-112), and what they meet while the joints move (F-113).

use acw_rules::component::ZoneKind;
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
    /// Default: the project's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("minimum" = 0, "maximum" = 100))]
    pub clearance_mm: Option<f64>,
    /// Also while the joints move.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub moving: bool,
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
    /// `b` lies in the room that `a`, a component, keeps free.
    KeepOut,
    /// Apart, but nearer than the clearance.
    TooClose,
}

/// What a component keeps room free for (F-402).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum KeptFor {
    Cooling,
    Cables,
    Connector,
    Moving,
}

impl From<ZoneKind> for KeptFor {
    fn from(zone: ZoneKind) -> Self {
        match zone {
            ZoneKind::Cooling => Self::Cooling,
            ZoneKind::Cables => Self::Cables,
            ZoneKind::Connector => Self::Connector,
            ZoneKind::Moving => Self::Moving,
        }
    }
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
    /// What the keep-out zone is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<KeptFor>,
    /// A component that is too long for what is free there: its length, and
    /// what there is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_mm: Option<f64>,
    /// A component that only stands wrong: how far to move it along the
    /// project's X, Y and Z.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub move_mm: Option<[f64; 3]>,
}

/// A part that does not fit the space it stands in (F-407).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoRoomFinding {
    pub place: String,
    pub part: String,
    pub space: String,
    /// The thing itself fits, and only the room it keeps free for this does
    /// not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<KeptFor>,
    /// Where it is longer than the space, the worst first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub too_long: Vec<TooLong>,
    /// How far to move it, when it is not too long.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub move_mm: Option<[f64; 3]>,
    /// One that is too long fits after a quarter turn about Z.
    pub fits_turned: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TooLong {
    pub axis: BaseAxis,
    pub needs_mm: f64,
    pub has_mm: f64,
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

/// What two parts do while a joint goes through its range, or two together,
/// such as the steering and a wheel that goes up and down (F-113).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OnTheWayFinding {
    pub a: CollisionSide,
    pub b: CollisionSide,
    /// Where they first touch, or the middle of the gap, with the joints
    /// where `moved` has them.
    pub at_mm: [f64; 3],
    /// How near they come. Left out for two that run into each other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_mm: Option<f64>,
    /// Where the joints are then. Every other one is in its place.
    pub moved: Vec<MovedTo>,
}

/// A joint at a position, or a part of a linkage that is lifted.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MovedTo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joint: Option<String>,
    /// Degrees, or millimetres for one that slides. A ball: how far it tilts,
    /// to which side, and how far it spins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// Along Z of the project; below 0 it goes down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up_mm: Option<f64>,
}

/// What the parts meet while the joints move.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OnTheWayMeasure {
    /// How many joints, and wheels that go up and down, were moved. With 0,
    /// an empty list does not say that the parts clear each other.
    pub moving_count: u32,
    /// The two that run into each other soonest first, then those that come
    /// nearer than the clearance.
    pub findings: Vec<OnTheWayFinding>,
    /// The first 20 are listed.
    pub finding_count: u32,
    /// The smallest gap of all that a joint brings nearer to each other
    /// without a collision, when it is a small one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nearest: Option<OnTheWayFinding>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_compared: Vec<PlacesNotCompared>,
    pub not_compared_count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CollisionsMeasure {
    /// The clearance the parts were checked with; without one, only
    /// overlaps are findings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clearance_mm: Option<f64>,
    /// The overlaps, the largest first, then what lies in a keep-out zone,
    /// then the gaps, the smallest first.
    pub findings: Vec<CollisionFinding>,
    /// The first 20 are listed.
    pub finding_count: u32,
    /// The pairs of places whose parts touch. That is no finding: a wheel
    /// sits on its axle.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub touching: Vec<[String; 2]>,
    pub touching_count: u32,
    /// What does not fit the space it stands in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub no_room: Vec<NoRoomFinding>,
    pub no_room_count: u32,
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
    /// With `moving`: what the parts meet while each joint goes through its
    /// range, and two together where both move the same parts. What the
    /// other lists say is so where the parts stand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_the_way: Option<OnTheWayMeasure>,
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
        summary: "Which placed parts collide, are too close, do not fit their space or cannot be assembled (F-112).",
        requirements: &["F-112", "F-113", "F-404", "F-407"],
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
            input: json!({
                "places": ["wheel_fl", "wheel_fr"], "clearance_mm": 0.5, "moving": true
            }),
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
                "no_room": [{
                    "place": "battery", "part": "battery", "space": "battery_bay",
                    "too_long": [{ "axis": "X", "needs_mm": 139.0, "has_mm": 120.0 }],
                    "fits_turned": false
                }],
                "no_room_count": 1,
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
                "not_looked_at_count": 0,
                "on_the_way": {
                    "moving_count": 2,
                    "findings": [{
                        "a": { "place": "chassis", "part": "chassis", "faces": ["floor.side[s]"] },
                        "b": { "place": "wheel_fr", "part": "wheel", "faces": ["rim.side[c]"] },
                        "at_mm": [186.4, -74.0, 12.5],
                        "moved": [
                            { "place": "wheel_fr", "up_mm": 6.0 },
                            { "joint": "steer", "position": [8.533] }
                        ]
                    }],
                    "finding_count": 1,
                    "not_compared_count": 0
                }
            }),
            warnings: vec![json!({
                "code": "PARTS_NOT_PLACED",
                "message": "nose has no place yet, so nothing was compared with it: whether it \
                            runs into another part is not known"
            })],
        }
    }
}

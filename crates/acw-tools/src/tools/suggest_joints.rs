//! `suggest_joints@1`: the joints that can connect two pieces where they
//! meet, and the one to take (F-507). It changes nothing; `add_joint@1`
//! builds the joint the user picks.

use acw_rules::split::kind;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::{FaceName, Id};

/// A piece, by its flat face that meets the other piece: a part, or the body
/// of a part that the face lies on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Piece {
    pub part: Id,
    /// Its flat face at the cut.
    pub face: FaceName,
}

/// A kind of joint between two printed pieces.
// The kinds' own comments are no doc comments, so the model's tool list
// holds the names alone and stays short. Appendix A, 2.23 describes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum JointKind {
    // Lugs beside the wall with screws, heat inserts and cones.
    ScrewFlange,
    // Loose pins in holes on both sides of the cut, glued.
    Pins,
    // Strips behind the seam, glued: for thin bodywork.
    GlueTabs,
    // Half the thickness of each piece over the other, glued.
    Lap,
    // A flat slant over the other piece, glued.
    Scarf,
    // Straight fingers through a plate, glued.
    Finger,
    // Rounded heads through a plate; lifts out sideways.
    Puzzle,
    // Printed keys in slots on both sides of the seam.
    BowTie,
    // Tails that slide in across the plate.
    Dovetail,
    // A dovetail with a stop and a ridge that clicks in.
    SlideCatch,
    // A V along the seam that lines the pieces up and holds nothing.
    VGuide,
    // A tongue in a groove; prints badly, so better avoided.
    TongueGroove,
}

impl JointKind {
    /// The kind as the rules engine has it.
    pub fn rule(self) -> kind::Kind {
        match self {
            Self::ScrewFlange => kind::Kind::ScrewFlange,
            Self::Pins => kind::Kind::Pins,
            Self::GlueTabs => kind::Kind::GlueTabs,
            Self::Lap => kind::Kind::Lap,
            Self::Scarf => kind::Kind::Scarf,
            Self::Finger => kind::Kind::Finger,
            Self::Puzzle => kind::Kind::Puzzle,
            Self::BowTie => kind::Kind::BowTie,
            Self::Dovetail => kind::Kind::Dovetail,
            Self::SlideCatch => kind::Kind::SlideCatch,
            Self::VGuide => kind::Kind::VGuide,
            Self::TongueGroove => kind::Kind::TongueGroove,
        }
    }
}

impl From<kind::Kind> for JointKind {
    fn from(rule: kind::Kind) -> Self {
        match rule {
            kind::Kind::ScrewFlange => Self::ScrewFlange,
            kind::Kind::Pins => Self::Pins,
            kind::Kind::GlueTabs => Self::GlueTabs,
            kind::Kind::Lap => Self::Lap,
            kind::Kind::Scarf => Self::Scarf,
            kind::Kind::Finger => Self::Finger,
            kind::Kind::Puzzle => Self::Puzzle,
            kind::Kind::BowTie => Self::BowTie,
            kind::Kind::Dovetail => Self::Dovetail,
            kind::Kind::SlideCatch => Self::SlideCatch,
            kind::Kind::VGuide => Self::VGuide,
            kind::Kind::TongueGroove => Self::TongueGroove,
        }
    }
}

/// Whether a joint needs glue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Glue {
    /// It holds by itself.
    None,
    /// It stays together, and is weak until it is glued.
    ForStrength,
    /// It does not hold without glue.
    Needed,
}

impl From<kind::Glue> for Glue {
    fn from(rule: kind::Glue) -> Self {
        match rule {
            kind::Glue::None => Self::None,
            kind::Glue::ForStrength => Self::ForStrength,
            kind::Glue::Needed => Self::Needed,
        }
    }
}

/// Why a joint cannot be built on this cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum WhyNot {
    /// The cut is thinner than `least_mm`.
    TooThin,
    /// The cut is thicker than `most_mm`.
    TooThick,
    /// The cut is no straight strip of even thickness.
    NotAStrip,
    /// No place along the seam is long, wide or free enough.
    NoRoom,
    /// The pieces are too short behind the cut.
    NoDepth,
    /// A screwdriver does not reach the screws.
    NoAccess,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SuggestJointsInput {
    /// The piece with the tails or tabs.
    pub a: Piece,
    /// The piece they go into.
    pub b: Piece,
    /// true: must come apart again. false: may be glued.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comes_apart: Option<bool>,
}

// Whether the faces lie on two pieces only the model can tell: they may be
// two bodies of one part.
impl Validate for SuggestJointsInput {}

/// One of the two pieces, by its place in the call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Side {
    A,
    B,
}

/// Why a piece needs support for a joint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum SupportWhy {
    /// It reaches under the piece, which would stand on supports.
    Below,
    /// Part of it stands out over nothing.
    Over,
    /// Its holes lie on their side and are too wide.
    WideHole,
    /// No room for an end that slopes at 45 degrees.
    NoSlope,
}

/// A piece that needs support for a joint as it lies on the plate now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct NeedsSupport {
    pub piece: Side,
    pub why: SupportWhy,
    /// Laid on the plate the other way up, it needs none.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub turn_over: bool,
}

/// One kind of joint on this cut.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct JointOption {
    pub kind: JointKind,
    /// Whether it can be built here.
    pub fits: bool,
    /// The one to take. None is recommended when none fits.
    pub recommended: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why_not: Option<WhyNot>,
    /// The thinnest cut it takes, when this one is too thin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub least_mm: Option<f64>,
    /// The thickest cut it takes, when this one is too thick.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most_mm: Option<f64>,
    /// 1 weak to 3 strong, against the other kinds: no load.
    pub strength: u8,
    /// Whether the pieces come apart again, unless they are glued.
    pub comes_apart: bool,
    pub glue: Glue,
    /// Whether it takes screws and heat inserts.
    pub screws: bool,
    /// Published practice asks to avoid it on printed parts.
    pub avoid: bool,
    /// How many pins, lugs, tabs or keys it would get.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    /// How much longer piece a gets past the cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adds_mm: Option<f64>,
    /// How much longer piece b gets, when its lugs carry the cones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adds_b_mm: Option<f64>,
    /// The pieces that need support for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs_support: Option<Vec<NeedsSupport>>,
    /// The same with `flip`, for a kind that has another side here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs_support_flipped: Option<Vec<NeedsSupport>>,
    /// A flange with a larger screw than this needs support in the holes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widest_screw: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Suggested {
    /// How thick the material is across the seam: the most of a strip, the
    /// average of any other cut.
    pub thickness_mm: f64,
    /// How long the seam is.
    pub length_mm: f64,
    /// The faces lie on each other where the pieces are drawn. Otherwise the
    /// joint lays them on each other, their middles together.
    pub in_place: bool,
    /// Every kind, those that do not fit too.
    pub joints: Vec<JointOption>,
}

pub struct SuggestJoints;

impl Tool for SuggestJoints {
    const SPEC: ToolSpec = ToolSpec {
        name: "suggest_joints",
        version: 1,
        group: Group::Manufacturing,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Worker, Runs::Rules],
        fit_critical: true,
        summary: "The joints that fit where two pieces meet (F-507), with their strength and what they need. One is recommended.",
        requirements: &["F-507", "F-503"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::RefNotFound,
            ErrorCode::RefAmbiguous,
        ],
    };
    type Input = SuggestJointsInput;
    type Measure = Suggested;

    fn example() -> Example {
        Example {
            input: json!({
                "a": { "part": "floor_front", "face": "cut.end" },
                "b": { "part": "floor_rear", "face": "cut.start" },
                "comes_apart": true
            }),
            measure: json!({
                "thickness_mm": 4.0,
                "length_mm": 180.0,
                "in_place": true,
                "joints": [
                    {
                        "kind": "screw_flange", "fits": true, "recommended": true,
                        "strength": 3, "comes_apart": true, "glue": "none", "screws": true,
                        "avoid": false, "count": 3, "adds_mm": 2.0, "needs_support": [],
                        "needs_support_flipped": [
                            { "piece": "a", "why": "below" },
                            { "piece": "b", "why": "below" }
                        ], "widest_screw": "M4"
                    },
                    {
                        "kind": "lap", "fits": true, "recommended": false,
                        "strength": 3, "comes_apart": false, "glue": "needed", "screws": false,
                        "avoid": false, "count": 1, "adds_mm": 12.0, "needs_support": [
                            { "piece": "a", "why": "over", "turn_over": true }
                        ],
                        "needs_support_flipped": [{ "piece": "b", "why": "over" }]
                    },
                    {
                        "kind": "v_guide", "fits": false, "recommended": false,
                        "why_not": "too_thin", "least_mm": 8.0,
                        "strength": 1, "comes_apart": true, "glue": "none", "screws": false,
                        "avoid": false
                    }
                ]
            }),
            warnings: vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_names_every_kind_as_the_rules_engine_does() {
        for rule in kind::Kind::ALL {
            let kind = JointKind::from(rule);
            assert_eq!(kind.rule(), rule);
            assert_eq!(serde_json::to_value(kind).unwrap(), rule.name());
        }
    }
}

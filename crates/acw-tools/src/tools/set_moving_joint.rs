//! `set_moving_joint@1`: what turns, slides or swings between two placed
//! parts, and how far (F-111).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::set_skeleton::PLACING_ERRORS;
use crate::types::*;

// How the part can move.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum MotionKind {
    Fixed,
    Revolute,
    Slider,
    Ball,
}

/// One of: a face or axis of its part, a skeleton element, an interface.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct MotionAt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<FaceName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<BaseAxis>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skeleton: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interface: Option<Id>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetMovingJointInput {
    /// Such as steer_fl. A joint of this name is replaced.
    pub name: Id,
    /// revolute turns about an axis, slider goes along one, ball swings about
    /// a point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<MotionKind>,
    /// The place that moves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moves: Option<Id>,
    /// The place it hangs on. Default: the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<MotionAt>,
    /// The same spot on the part of `on`: the two are brought together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_at: Option<MotionAt>,
    /// Such as [-30, 30]. Default: all the way round.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range_deg: Option<[Angle; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range_mm: Option<[Length; 2]>,
    /// How far a ball goes to any side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tilt_deg: Option<Angle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<Intent>,
}

impl Validate for SetMovingJointInput {
    fn validate(&self) -> Result<(), Problem> {
        let wrong = |field: &str, message: &str| Err(Problem::new(field, message));
        for (field, at) in [("at", &self.at), ("on_at", &self.on_at)] {
            let Some(at) = at else { continue };
            let given = [
                at.face.is_some(),
                at.axis.is_some(),
                at.skeleton.is_some(),
                at.interface.is_some(),
            ];
            if given.iter().filter(|given| **given).count() != 1 {
                return wrong(field, "give one of face, axis, skeleton and interface");
            }
            if field == "on_at" && self.on.is_none() && (at.face.is_some() || at.axis.is_some()) {
                return wrong(
                    "on",
                    "on_at names a face or an axis of the part it hangs on",
                );
            }
        }
        let sizes = [
            ("range_deg", self.range_deg.is_some()),
            ("range_mm", self.range_mm.is_some()),
            ("tilt_deg", self.tilt_deg.is_some()),
        ];
        let Some(kind) = self.kind else {
            let given = [
                ("moves", self.moves.is_some()),
                ("on", self.on.is_some()),
                ("at", self.at.is_some()),
                ("on_at", self.on_at.is_some()),
            ];
            let given = given.into_iter().chain(sizes).find(|(_, given)| *given);
            return match given {
                None => Ok(()),
                Some((field, _)) => Err(Problem::new(
                    "kind",
                    format!(
                        "{field} says something of a joint without its kind: fixed, revolute, \
                         slider or ball; leave all but the name out to remove the joint"
                    ),
                )),
            };
        };
        if self.moves.is_none() {
            return wrong("moves", "name the place that moves");
        }
        let (its_own, needed) = match kind {
            MotionKind::Fixed => ("", false),
            MotionKind::Revolute => ("range_deg", false),
            MotionKind::Slider => ("range_mm", true),
            MotionKind::Ball => ("tilt_deg", true),
        };
        for (field, given) in sizes {
            if given && field != its_own {
                let message = match kind {
                    MotionKind::Fixed => "a fixed joint does not move, so it has no range",
                    MotionKind::Revolute => "a revolute joint has range_deg, or no range",
                    MotionKind::Slider => "a slider has range_mm",
                    MotionKind::Ball => "a ball has tilt_deg",
                };
                return wrong(field, message);
            }
            if needed && !given && field == its_own {
                return wrong(field, "say how far it goes");
            }
        }
        if kind == MotionKind::Fixed && self.on_at.is_some() {
            return wrong("on_at", "a fixed joint has no on_at");
        }
        match (kind, &self.at) {
            (MotionKind::Fixed, Some(_)) => wrong("at", "a fixed joint has no at"),
            (MotionKind::Fixed, None) | (_, Some(_)) => Ok(()),
            (_, None) => wrong(
                "at",
                "name where it turns, slides or swings, such as {\"face\": \"king_pin.wall\"}",
            ),
        }
    }
}

/// What `set_moving_joint@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MotionMeasure {
    pub name: String,
    /// What it is now; none once it is removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<MotionKind>,
    /// A point of the axis in the project, or the point a ball swings about,
    /// while every part stands in its place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_mm: Option<[f64; 3]>,
    /// The axis there. It turns counter-clockwise seen from its tip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction_unit: Option<[f64; 3]>,
    /// Its lowest and highest position, for a ball its tilt; none for a
    /// revolute joint that turns all the way round.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range_deg: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range_mm: Option<[f64; 2]>,
    /// The places that go along, beside the one it moves.
    pub carries: Vec<String>,
    /// The joints it closes a loop with: whoever moves one moves them all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub in_loop_with: Vec<String>,
    /// How far it goes in that loop, which can be less than its range.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub travel_deg: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub travel_mm: Option<[f64; 2]>,
    /// What stops it at either end of the travel: another joint at its own
    /// end, or "reach" when the parts reach no further. None where its own
    /// range ends first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub travel_ends_at: Option<[Option<String>; 2]>,
}

pub struct SetMovingJoint;

impl Tool for SetMovingJoint {
    const SPEC: ToolSpec = ToolSpec {
        name: "set_moving_joint",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Let a placed part turn, slide or swing on another one or the project (F-111). Position 0 is where place_part puts it. Joints may close a loop. The name alone removes one.",
        requirements: &["F-111", "F-106", "F-119"],
        errors: &PLACING_ERRORS,
    };
    type Input = SetMovingJointInput;
    type Measure = MotionMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "name": "steer_fl",
                "kind": "revolute",
                "moves": "upright_fl",
                "at": { "face": "king_pin.wall" },
                "range_deg": [{ "expr": "-steer_max" }, { "expr": "steer_max" }],
                "intent": "The front left wheel steers about its king pin"
            }),
            measure: json!({
                "name": "steer_fl",
                "kind": "revolute",
                "point_mm": [215.0, 62.0, 30.0],
                "direction_unit": [0.0, 0.0, 1.0],
                "range_deg": [-30.0, 30.0],
                "carries": ["wheel_fl"]
            }),
            warnings: vec![],
        }
    }
}

//! `set_steering@1`: the lengths of a car's steering, from its wheelbase,
//! its king pins and the wanted lock (F-412).

use acw_rules::steering::{LOCKS_DEG, MOST_TURN_DEG, SHARES, TopView};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

/// The most a wheel or its king pin leans, either way: the caster of a buggy.
const MOST_LEAN_DEG: f64 = 30.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetSteeringInput {
    /// Such as steering. Alone, it removes that steering.
    pub name: Id,
    /// The left and the right one, of the skeleton.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kingpins: Option<[Id; 2]>,
    /// The skeleton's rear axle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rear: Option<Id>,
    /// The skeleton's axis a rack slides along, across the car; or an upright
    /// one a rocker turns about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Id>,
    /// How far the inner wheel turns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock_deg: Option<Angle>,
    /// The part that is the servo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub servo: Option<Id>,
    /// How far it turns each way. Default: 45, or what it can.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_deg: Option<f64>,
    /// For a rack: as long as the wishbones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rod_mm: Option<PositiveLength>,
    /// For a rack, only when the horn is bought.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub horn_mm: Option<PositiveLength>,
    /// Between the two holes of a rocker. Default: 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apart_mm: Option<Length>,
    /// Default: 100.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ackermann_pct: Option<f64>,
    /// Below 0: the top leans in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camber_deg: Option<Angle>,
    /// Above 0: the front points in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toe_deg: Option<Angle>,
    /// How far the king pins lean back at the top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caster_deg: Option<Angle>,
    /// How far they lean in there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kingpin_deg: Option<Angle>,
    /// The skeleton's elements at the height of an upright's lower and upper
    /// ball joint, such as the hinges. Leaning king pins need them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balls: Option<[Id; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<Intent>,
}

impl SetSteeringInput {
    /// Whether the call gives nothing but the name, and so removes it.
    pub fn removes(&self) -> bool {
        let given = [
            self.kingpins.is_some(),
            self.rear.is_some(),
            self.at.is_some(),
            self.lock_deg.is_some(),
            self.servo.is_some(),
            self.turn_deg.is_some(),
            self.rod_mm.is_some(),
            self.horn_mm.is_some(),
            self.apart_mm.is_some(),
            self.ackermann_pct.is_some(),
            self.balls.is_some(),
        ];
        !given.contains(&true) && self.angles().iter().all(|(_, angle)| angle.is_none())
    }

    /// How the wheels and their king pins stand, each by its field.
    pub fn angles(&self) -> [(&'static str, Option<&Angle>); 4] {
        [
            ("camber_deg", self.camber_deg.as_ref()),
            ("toe_deg", self.toe_deg.as_ref()),
            ("caster_deg", self.caster_deg.as_ref()),
            ("kingpin_deg", self.kingpin_deg.as_ref()),
        ]
    }
}

impl Validate for SetSteeringInput {
    fn validate(&self) -> Result<(), Problem> {
        if self.removes() {
            return Ok(());
        }
        for (field, given, what) in [
            ("kingpins", self.kingpins.is_some(), "the two king pins"),
            ("rear", self.rear.is_some(), "the rear axle"),
            ("at", self.at.is_some(), "what the rack or the rocker is at"),
            ("lock_deg", self.lock_deg.is_some(), "the wanted lock"),
        ] {
            if !given {
                return Err(Problem::new(field, format!("name {what}")));
            }
        }
        if let Some([left, right]) = &self.kingpins
            && left == right
        {
            return Err(Problem::new(
                "kingpins",
                "name two: the left and the right one",
            ));
        }
        if self.servo.is_none() && self.turn_deg.is_none() {
            return Err(Problem::new(
                "servo",
                "name the servo, or say with turn_deg how far it turns each way",
            ));
        }
        if let Some(deg) = self.turn_deg
            && !(deg > 0.0 && deg <= MOST_TURN_DEG)
        {
            return Err(Problem::new(
                "turn_deg",
                format!("{deg} is not above 0 and at most {MOST_TURN_DEG} degrees each way"),
            ));
        }
        if let Some(deg) = self.lock_deg.as_ref().and_then(Angle::number)
            && !(LOCKS_DEG.0..=LOCKS_DEG.1).contains(&deg)
        {
            return Err(Problem::new(
                "lock_deg",
                format!("{deg} is not {} to {} degrees", LOCKS_DEG.0, LOCKS_DEG.1),
            ));
        }
        let (least, most) = (SHARES.0 * 100.0, SHARES.1 * 100.0);
        if let Some(pct) = self.ackermann_pct
            && !(least..=most).contains(&pct)
        {
            return Err(Problem::new(
                "ackermann_pct",
                format!("{pct} is not {least} to {most}"),
            ));
        }
        for (field, angle) in self.angles() {
            if let Some(deg) = angle.and_then(Angle::number)
                && deg.abs() > MOST_LEAN_DEG
            {
                return Err(Problem::new(
                    field,
                    format!("{deg} is more than {MOST_LEAN_DEG} degrees either way"),
                ));
            }
        }
        let leans = self.caster_deg.is_some() || self.kingpin_deg.is_some();
        if leans && self.balls.is_none() {
            return Err(Problem::new(
                "balls",
                "name what is at the height of the lower and the upper ball joint: a king pin \
                 that leans goes through both",
            ));
        }
        Ok(())
    }
}

/// What moves the rods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum SteeringDrive {
    Rack,
    Rocker,
}

/// What `set_steering@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SteeringMeasure {
    /// What moves the rods; none once the steering is removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drive: Option<SteeringDrive>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock_deg: Option<f64>,
    /// How far the outer wheel turns when the inner one is at full lock
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outer_deg: Option<f64>,
    /// The most the outer wheel is off on the way there
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off_deg: Option<f64>,
    /// From the king pin to the hinge of the rod
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arm_mm: Option<f64>,
    /// How far the arms lean inward from the car's length
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arm_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rod_mm: Option<f64>,
    /// Between the two joints of a rack
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rack_mm: Option<f64>,
    /// How far a rack slides each way
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub travel_mm: Option<f64>,
    /// The horn that moves a rack, or how far from its axis a rocker's holes
    /// are
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub horn_mm: Option<f64>,
    /// How far the servo turns each way
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_deg: Option<f64>,
    /// The parameters it wrote
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<String>,
    /// The points it wrote into the skeleton
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<String>,
    /// At full lock to the left, seen from above
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<serde_json::Value>")]
    pub top_view: Option<TopView>,
}

pub struct SetSteering;

impl Tool for SetSteering {
    const SPEC: ToolSpec = ToolSpec {
        name: "set_steering",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Rules],
        fit_critical: true,
        summary: "Work out a car's steering from its lock and servo (F-412). Writes what the parts use: <name>_arm and <name>_angle, how long the uprights' arms are and lean in; <name>_rod; <name>_rack or a rocker's <name>_horn; and the points <name>_arm_left, <name>_rod_left and _right.",
        requirements: &["F-412", "F-102", "F-117"],
        errors: &[ErrorCode::InvalidInput, ErrorCode::RefNotFound],
    };
    type Input = SetSteeringInput;
    type Measure = SteeringMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "name": "steering",
                "kingpins": ["kingpin_left", "kingpin_right"],
                "rear": "rear_axle",
                "at": "steering_line",
                "lock_deg": 30,
                "servo": "servo",
                "rod_mm": { "expr": "wishbone_l" }
            }),
            measure: json!({
                "drive": "rack",
                "lock_deg": 30.0,
                "outer_deg": 23.6715,
                "off_deg": 0.31,
                "arm_mm": 38.2,
                "arm_deg": 15.3452,
                "rod_mm": 56.0,
                "rack_mm": 75.9,
                "travel_mm": 15.6,
                "horn_mm": 22.1,
                "turn_deg": 45.0,
                "parameters": [
                    "steering_ackermann", "steering_angle", "steering_arm", "steering_horn",
                    "steering_lock", "steering_outer", "steering_rack", "steering_rod",
                    "steering_travel", "steering_turn"
                ],
                "points": [
                    "steering_arm_left", "steering_arm_right", "steering_rod_left",
                    "steering_rod_right"
                ]
            }),
            warnings: vec![],
        }
    }
}

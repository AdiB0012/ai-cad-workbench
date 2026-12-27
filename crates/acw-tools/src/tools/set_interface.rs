//! `set_interface@1`: define, change or remove what two parts share where
//! they meet (F-118, D-14).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_hole::{HolePoint, Size, distinct_points};
use crate::tools::add_pin::FitClass;
use crate::tools::place_part::OnSkeleton;
use crate::tools::set_skeleton::PLACING_ERRORS;
use crate::types::*;

// What joins the two sides at each hole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum JointKind {
    Screws,
    Pins,
}

// What holds a screw in the attached part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Into {
    HeatInsert,
    Tapped,
    CaptiveNut,
    Clearance,
}

/// Screws, by size, go through the base into the attached part. Pins, by
/// diameter_mm, length_mm and fit, stand on the attached part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Joint {
    pub kind: JointKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Size>,
    /// What holds the screws; heat_insert in a new joint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub into: Option<Into>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diameter_mm: Option<PositiveLength>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_mm: Option<PositiveLength>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<FitClass>,
}

// A rectangle by length and width, or a circle by d.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Outline {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_mm: Option<PositiveLength>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_mm: Option<PositiveLength>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius_mm: Option<PositiveLength>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub d_mm: Option<PositiveLength>,
}

impl Outline {
    /// `{}` takes the outline away.
    pub fn is_none(&self) -> bool {
        let Self {
            length_mm,
            width_mm,
            corner_radius_mm,
            d_mm,
        } = self;
        [length_mm, width_mm, corner_radius_mm, d_mm]
            .iter()
            .all(|given| given.is_none())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetInterfaceInput {
    pub name: Id,
    /// The plane of the skeleton where the parts meet. The attached part is
    /// on the side it looks to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<OnSkeleton>,
    /// Its middle, in the plane's frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_mm: Option<Point>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_deg: Option<Angle>,
    /// The whole pattern, from the middle. [] takes it away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holes: Option<Vec<HolePoint>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joint: Option<Joint>,
    /// A rectangle or, by d_mm, a circle around the middle. {} takes it away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<Outline>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<Intent>,
}

impl SetInterfaceInput {
    /// Whether the call says nothing of the interface but its name.
    pub fn removes(&self) -> bool {
        self.on.is_none()
            && self.at_mm.is_none()
            && self.turn_deg.is_none()
            && self.holes.is_none()
            && self.joint.is_none()
            && self.outline.is_none()
    }
}

impl Joint {
    fn check(&self) -> Result<(), Problem> {
        let screws = [("size", self.size.is_some()), ("into", self.into.is_some())];
        let pins = [
            ("diameter_mm", self.diameter_mm.is_some()),
            ("length_mm", self.length_mm.is_some()),
            ("fit", self.fit.is_some()),
        ];
        let given = |fields: &[(&'static str, bool)], given| {
            let field = fields.iter().find(|field| field.1 == given);
            field.map(|field| field.0)
        };
        // A screw's `into` has a default, so only its size is asked for.
        let (missing, other, takes) = match self.kind {
            JointKind::Screws => (
                given(&screws[..1], false),
                given(&pins, true),
                "screws take size and into",
            ),
            JointKind::Pins => (
                given(&pins, false),
                given(&screws, true),
                "pins take diameter_mm, length_mm and fit",
            ),
        };
        if let Some(field) = missing {
            return Err(Problem::new(
                format!("joint.{field}"),
                format!("{field} is missing: {takes}"),
            ));
        }
        match other {
            Some(field) => Err(Problem::new(format!("joint.{field}"), takes)),
            None => Ok(()),
        }
    }
}

impl Outline {
    fn check(&self) -> Result<(), Problem> {
        let rect = [
            self.length_mm.is_some(),
            self.width_mm.is_some(),
            self.corner_radius_mm.is_some(),
        ];
        match (self.d_mm.is_some(), rect) {
            (false, [false, false, false] | [true, true, _]) | (true, [false, false, false]) => {
                Ok(())
            }
            _ => Err(Problem::new(
                "outline",
                "an outline is a rectangle, with length_mm, width_mm and a corner_radius_mm if \
                 it is round, or a circle with d_mm",
            )),
        }
    }
}

impl Validate for SetInterfaceInput {
    fn validate(&self) -> Result<(), Problem> {
        if self.removes() && self.intent.is_some() {
            return Err(Problem::new(
                "name",
                "intent says why the interface is there, but nothing says what it is; to remove \
                 it, give its name alone",
            ));
        }
        if let Some(holes) = self.holes.as_deref().filter(|holes| !holes.is_empty()) {
            distinct_points(holes)
                .map_err(|p| Problem::new(p.field.replacen("at", "holes", 1), p.message))?;
        }
        self.joint.as_ref().map_or(Ok(()), Joint::check)?;
        self.outline.as_ref().map_or(Ok(()), Outline::check)
    }
}

/// What `set_interface@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InterfaceMeasure {
    pub name: String,
    /// Where its middle lies in the project; none once it is removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_mm: Option<[f64; 3]>,
    /// The way it looks, to the side of the attached part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction_unit: Option<[f64; 3]>,
    /// The features that take a side of it or draw its outline, as
    /// part/feature: they follow it.
    pub used_by: Vec<String>,
    /// The places on it.
    pub places: Vec<String>,
}

pub struct SetInterface;

impl Tool for SetInterface {
    const SPEC: ToolSpec = ToolSpec {
        name: "set_interface",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: true,
        summary: "What two parts share where they meet, defined once (F-118): holes, joint and outline, on a plane of the skeleton. A change reaches both parts. What a call leaves out stays; the name alone removes it.",
        requirements: &["F-118", "F-119"],
        errors: &PLACING_ERRORS,
    };
    type Input = SetInterfaceInput;
    type Measure = InterfaceMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "name": "motor_mount",
                "on": { "skeleton": "deck" },
                "at_mm": [{ "expr": "20 mm - wheelbase / 2" }, 0],
                "holes": [
                    { "id": "a", "at_mm": [-15, 10] },
                    { "id": "b", "at_mm": [15, 10] },
                    { "id": "c", "at_mm": [15, -10] },
                    { "id": "d", "at_mm": [-15, -10] }
                ],
                "joint": { "kind": "screws", "size": "M3", "into": "heat_insert" },
                "outline": { "length_mm": 40, "width_mm": 30, "corner_radius_mm": 3 },
                "intent": "Four screws from below hold the motor mount on the deck"
            }),
            measure: json!({
                "name": "motor_mount",
                "origin_mm": [-195.0, 0.0, 40.0],
                "direction_unit": [0.0, 0.0, 1.0],
                "used_by": ["chassis/motor_mount_holes", "mount/deck_inserts"],
                "places": ["mount"]
            }),
            warnings: vec![],
        }
    }
}

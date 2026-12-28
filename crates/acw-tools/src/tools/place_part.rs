//! `place_part@1`: put a part in its place on the skeleton, move it, or
//! take it out of the assembly (F-111, F-117).

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::borrow::Cow;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_component::{ComponentId, ComponentMade};
use crate::tools::set_skeleton::PLACING_ERRORS;
use crate::types::*;

// An axis of the part, through its origin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct ByAxis {
    pub axis: BaseAxis,
}

// A face of the part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct ByFace {
    pub face: FaceName,
}

/// What of the part is held: a face or an axis of its own.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Anchor {
    Axis(ByAxis),
    Face(ByFace),
}

/// An anchor as written, before its form is chosen. Reading it through
/// serde keeps the path of every inner field.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAnchor {
    axis: Option<BaseAxis>,
    face: Option<FaceName>,
}

impl<'de> Deserialize<'de> for Anchor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawAnchor::deserialize(deserializer)?;
        match (raw.axis, raw.face) {
            (Some(axis), None) => Ok(Self::Axis(ByAxis { axis })),
            (None, Some(face)) => Ok(Self::Face(ByFace { face })),
            _ => Err(de::Error::custom(
                "an anchor is {\"face\": \"<face name>\"} or {\"axis\": \"X\" | \"Y\" | \"Z\"}; \
                 leave it out to hold the part by its origin",
            )),
        }
    }
}

impl JsonSchema for Anchor {
    fn schema_name() -> Cow<'static, str> {
        "anchor".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let axis = generator.subschema_for::<ByAxis>();
        let face = generator.subschema_for::<ByFace>();
        json_schema!({ "oneOf": [face, axis] })
    }
}

// An element of the skeleton, by name (Appendix B, 5.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct OnSkeleton {
    pub skeleton: Id,
}

// An interface, by name (F-118).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct OnInterface {
    pub interface: Id,
}

/// What a part stands on.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum On {
    Skeleton(OnSkeleton),
    Interface(OnInterface),
}

/// As written, before its form is chosen, as for [`RawAnchor`].
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOn {
    skeleton: Option<Id>,
    interface: Option<Id>,
}

impl<'de> Deserialize<'de> for On {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawOn::deserialize(deserializer)?;
        match (raw.skeleton, raw.interface) {
            (Some(skeleton), None) => Ok(Self::Skeleton(OnSkeleton { skeleton })),
            (None, Some(interface)) => Ok(Self::Interface(OnInterface { interface })),
            _ => Err(de::Error::custom(
                "a part stands on {\"skeleton\": \"<element>\"} or on \
                 {\"interface\": \"<interface>\"}",
            )),
        }
    }
}

impl JsonSchema for On {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        "place_on".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let skeleton = generator.subschema_for::<OnSkeleton>();
        let interface = generator.subschema_for::<OnInterface>();
        json_schema!({ "oneOf": [skeleton, interface] })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlacePartInput {
    pub part: Id,
    /// The place's name, such as wheel_fl, for a part in several places.
    /// Default: the part's id. A place of this name is replaced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Id>,
    /// Make the part this bought component alone, to build around: add_hole
    /// in another part drills for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<ComponentId>,
    /// Of a shock, eye to eye. Default: the longest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_mm: Option<PositiveLength>,
    /// What the part stands on. Left out, the part leaves this place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<On>,
    /// What of the part goes there: a flat face, a round face by its axis,
    /// or an axis of the part. Default: the part's origin. The part turns
    /// the shortest way: a flat face against a plane, all else along the
    /// element.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<Anchor>,
    /// From there along the project's X, Y and Z, or the interface's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_mm: Option<[Length; 3]>,
    /// About its anchor: about the project's X, then Y, then Z, or the
    /// interface's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_deg: Option<[Angle; 3]>,
    /// Turns the anchor the other way round, such as for a right wheel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flip: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<Intent>,
}

impl PlacePartInput {
    /// The place's name: the part's id when the call gives none.
    pub fn place(&self) -> &str {
        self.place.as_ref().unwrap_or(&self.part).as_str()
    }
}

impl Validate for PlacePartInput {
    fn validate(&self) -> Result<(), Problem> {
        let given = [
            ("component", self.component.is_some()),
            ("length_mm", self.length_mm.is_some()),
            ("anchor", self.anchor.is_some()),
            ("offset_mm", self.offset_mm.is_some()),
            ("turn_deg", self.turn_deg.is_some()),
            ("flip", self.flip.is_some()),
        ];
        if self.on.is_none()
            && let Some((field, _)) = given.into_iter().find(|(_, given)| *given)
        {
            return Err(Problem::new(
                "on",
                format!(
                    "{field} says what stands there or how, but on, what it stands on, is \
                     missing; give on, or leave everything but the part and the place out to remove it"
                ),
            ));
        }
        if self.length_mm.is_some() && self.component.is_none() {
            return Err(Problem::new(
                "length_mm",
                "length_mm is how long the bought component is that stands there; name it in \
                 component",
            ));
        }
        // Where its holes lie in another part has to follow without a rebuild.
        if self.component.is_some() && matches!(self.anchor, Some(Anchor::Face(_))) {
            return Err(Problem::new(
                "anchor.face",
                "a component stands by its origin, the middle of its mounting face, or by an \
                 axis through it; leave anchor out and move it with offset_mm",
            ));
        }
        Ok(())
    }
}

/// What `place_part@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlaceMeasure {
    pub place: String,
    pub part: String,
    /// Where the part's origin stands in the project; none once the part is
    /// out of this place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_mm: Option<[f64; 3]>,
    /// The box around the part's box where it stands, in the project: the
    /// part's own box unless it is turned by other than right angles. None
    /// for a part without a body, unless it is a component.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox_mm: Option<BBox>,
    /// The component the call put there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<ComponentMade>,
}

pub struct PlacePart;

impl Tool for PlacePart {
    const SPEC: ToolSpec = ToolSpec {
        name: "place_part",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Put a part in its place in the project, on an element of the skeleton or an interface, or take it out (F-111). A part may stand in several places, such as one wheel at four corners.",
        requirements: &["F-111", "F-117", "F-119", "F-404", "F-407"],
        errors: &PLACING_ERRORS,
    };
    type Input = PlacePartInput;
    type Measure = PlaceMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "wheel",
                "place": "wheel_fl",
                "on": { "skeleton": "front_axle" },
                "anchor": { "face": "bore.wall" },
                "offset_mm": [0, { "expr": "track / 2" }, 0],
                "intent": "The front left wheel"
            }),
            measure: json!({
                "place": "wheel_fl",
                "part": "wheel",
                "origin_mm": [215.0, 80.0, 30.0],
                "bbox_mm": {
                    "min": [185.0, 80.0, 0.0],
                    "max": [245.0, 105.0, 60.0],
                    "size": [60.0, 25.0, 60.0]
                }
            }),
            warnings: vec![],
        }
    }
}

//! `add_standard_part@1`: screws, nuts, heat inserts, ball bearings and
//! shafts from the built-in generators (F-401; Appendix B, 4.3). The model
//! names the kind and the size; the dimensions come from the rules engine's
//! tables of standard parts (AD-04).
//!
//! A standard part is a reference beside the part's bodies. Its faces have
//! names, so a clearance or a seat can be measured against them, but it is
//! in no volume, no check and no export.

use std::borrow::Cow;
use std::fmt;

use acw_core::graph::{StandardKind, StandardStyle};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::value::{MapAccessDeserializer, SeqAccessDeserializer};
use serde::de::{MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, de};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::tools::add_hole::{HolePoint, Size, distinct_points};
use crate::types::{Id, Intent, Length, PlaneRef, PositiveLength};

pub struct AddStandardPart;

/// The kinds of standard part the app generates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum PartKind {
    Screw,
    Nut,
    HeatInsert,
    Bearing,
    Shaft,
}

impl PartKind {
    fn takes_length(self) -> bool {
        matches!(self, Self::Screw | Self::Shaft)
    }

    /// The kind as the feature graph holds it.
    pub fn in_graph(self) -> StandardKind {
        match self {
            Self::Screw => StandardKind::Screw,
            Self::Nut => StandardKind::Nut,
            Self::HeatInsert => StandardKind::HeatInsert,
            Self::Bearing => StandardKind::Bearing,
            Self::Shaft => StandardKind::Shaft,
        }
    }
}

/// A screw's head, or a nut's height.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum PartStyle {
    SocketHead,
    ButtonHead,
    Countersunk,
    Hex,
    Thin,
}

impl PartStyle {
    fn of_screw(self) -> bool {
        matches!(
            self,
            Self::SocketHead | Self::ButtonHead | Self::Countersunk
        )
    }

    /// The style as the feature graph holds it.
    pub fn in_graph(self) -> StandardStyle {
        match self {
            Self::SocketHead => StandardStyle::SocketHead,
            Self::ButtonHead => StandardStyle::ButtonHead,
            Self::Countersunk => StandardStyle::Countersunk,
            Self::Hex => StandardStyle::Hex,
            Self::Thin => StandardStyle::Thin,
        }
    }
}

/// Where the parts stand: a list of points, the points of a sketch, or the
/// centres of an earlier feature's holes.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum PartAt {
    Points(Vec<HolePoint>),
    Sketch { sketch: Id },
    Hole { hole: Id },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Feature {
    sketch: Option<Id>,
    hole: Option<Id>,
}

/// Reads `at` in place, so an error deep inside keeps its full path, such
/// as `at[1].at_mm[0]`.
struct PartAtVisitor;

const AT: &str = "a list of {\"id\", \"at_mm\"} points, {\"sketch\": \"<sketch id>\"} or \
                  {\"hole\": \"<hole feature id>\"}";

impl<'de> Visitor<'de> for PartAtVisitor {
    type Value = PartAt;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(AT)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<PartAt, A::Error> {
        Vec::<HolePoint>::deserialize(SeqAccessDeserializer::new(seq)).map(PartAt::Points)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<PartAt, A::Error> {
        let at = Feature::deserialize(MapAccessDeserializer::new(map))?;
        match (at.sketch, at.hole) {
            (Some(sketch), None) => Ok(PartAt::Sketch { sketch }),
            (None, Some(hole)) => Ok(PartAt::Hole { hole }),
            _ => Err(de::Error::custom(format!("at is one of: {AT}"))),
        }
    }
}

impl<'de> Deserialize<'de> for PartAt {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(PartAtVisitor)
    }
}

impl JsonSchema for PartAt {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        "part_at".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let point = generator.subschema_for::<HolePoint>();
        let id = generator.subschema_for::<Id>();
        json_schema!({
            "oneOf": [
                { "type": "array", "minItems": 1, "items": point },
                {
                    "type": "object",
                    "required": ["sketch"],
                    "additionalProperties": false,
                    "properties": { "sketch": id }
                },
                {
                    "type": "object",
                    "required": ["hole"],
                    "additionalProperties": false,
                    "properties": { "hole": id }
                }
            ]
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform = part_rules)]
pub struct AddStandardPartInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    /// The plane the parts stand on, seen from outside. A socket or button
    /// head rests on it with the shank going in; a countersunk head, a heat
    /// insert and a shaft go in flush with it; a nut and a bearing stand
    /// on it.
    pub on: PlaneRef,
    /// Points in the plane's frame, a sketch's points, or the centres of an
    /// earlier add_hole feature's holes.
    pub at: PartAt,
    pub kind: PartKind,
    /// Such as M3 for a screw, 608 for a bearing or 8 for a shaft. A size
    /// there is no table for is refused with the sizes there are.
    pub size: Size,
    /// A screw's head, socket_head by default, or a nut's height, hex by
    /// default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<PartStyle>,
    /// Only for a screw and a shaft, which need it. A screw comes in the
    /// lengths it is sold in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_mm: Option<PositiveLength>,
    /// How far to move the parts along the plane's outward normal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_mm: Option<Length>,
    /// Turn the parts round, so that what stood out of the plane goes in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverse: Option<bool>,
}

/// The rules across fields, in the schema as in [`Validate`].
fn part_rules(schema: &mut Schema) {
    schema.insert(
        "allOf".into(),
        json!([
            {
                "if": { "properties": { "kind": { "enum": ["screw", "shaft"] } } },
                "then": { "required": ["length_mm"] },
                "else": { "not": { "required": ["length_mm"] } }
            },
            {
                "if": { "properties": { "kind": { "const": "screw" } } },
                "then": { "properties": { "style": {
                    "enum": ["socket_head", "button_head", "countersunk"]
                } } }
            },
            {
                "if": { "properties": { "kind": { "const": "nut" } } },
                "then": { "properties": { "style": { "enum": ["hex", "thin"] } } }
            },
            {
                "if": { "properties": { "kind": { "enum": ["heat_insert", "bearing", "shaft"] } } },
                "then": { "not": { "required": ["style"] } }
            }
        ]),
    );
}

impl Validate for AddStandardPartInput {
    fn validate(&self) -> Result<(), Problem> {
        if self.kind.takes_length() && self.length_mm.is_none() {
            return Err(Problem::new(
                "length_mm",
                "a screw and a shaft need length_mm",
            ));
        }
        if !self.kind.takes_length() && self.length_mm.is_some() {
            return Err(Problem::new(
                "length_mm",
                "this kind has the length its size gives; leave length_mm out",
            ));
        }
        let wrong = match (self.kind, self.style) {
            (_, None) => None,
            (PartKind::Screw, Some(style)) => {
                (!style.of_screw()).then_some("a screw is socket_head, button_head or countersunk")
            }
            (PartKind::Nut, Some(style)) => style.of_screw().then_some("a nut is hex or thin"),
            _ => Some("only a screw and a nut have a style; leave style out"),
        };
        if let Some(message) = wrong {
            return Err(Problem::new("style", message));
        }
        match &self.at {
            PartAt::Points(points) => distinct_points(points),
            PartAt::Sketch { .. } | PartAt::Hole { .. } => Ok(()),
        }
    }
}

/// The dimensions the part is built with, as its table gives them. Each
/// kind has its own.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Nominal {
    /// The thread's or the shaft's diameter
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub d_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_mm: Option<f64>,
    /// A countersunk head's is where the cone would end in a sharp edge
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_d_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_h_mm: Option<f64>,
    /// The hexagon key's size
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hex_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hex_depth_mm: Option<f64>,
    /// A nut's width across flats
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flats_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bore_d_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outer_d_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chamfer_mm: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StandardPartMeasure {
    /// The size's name in the tables, such as M3x5.7 for a heat insert
    /// asked for as M3
    pub size: String,
    /// The standard the dimensions come from, such as ISO 4762, or a heat
    /// insert's maker
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard: Option<String>,
    pub nominal: Nominal,
    /// Names the feature made (Appendix B, 5.1)
    pub faces_made: Vec<String>,
}

impl Tool for AddStandardPart {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_standard_part",
        version: 1,
        group: Group::Component,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Rules, Runs::Worker],
        fit_critical: false,
        summary: "Screws, nuts, heat inserts, ball bearings and shafts from the built-in generators, at points, a sketch's points or earlier holes (F-401). They are references: measure clearances and seats against their faces f[<point>].<role>. They are in no volume, no check and no export, and they cut no hole.",
        requirements: &["F-401"],
        errors: &FEATURE_ERRORS,
    };
    type Input = AddStandardPartInput;
    type Measure = StandardPartMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "id": "servo_screws",
                "intent": "The screws that hold the servo tray, to check their heads clear the rail",
                "on": { "face": "tray.end" },
                "at": [
                    { "id": "rear", "at_mm": [30, -34] },
                    { "id": "front", "at_mm": [60, -34] }
                ],
                "kind": "screw",
                "size": "M3",
                "length_mm": 8
            }),
            measure: json!({
                "size": "M3",
                "standard": "ISO 4762",
                "nominal": {
                    "d_mm": 3.0,
                    "length_mm": 8.0,
                    "head_d_mm": 5.5,
                    "head_h_mm": 3.0,
                    "hex_mm": 2.5,
                    "hex_depth_mm": 1.3
                },
                "faces_made": [
                    "servo_screws[front].bottom", "servo_screws[front].head",
                    "servo_screws[front].shank", "servo_screws[front].socket",
                    "servo_screws[front].top", "servo_screws[front].under",
                    "servo_screws[rear].bottom", "servo_screws[rear].head",
                    "servo_screws[rear].shank", "servo_screws[rear].socket",
                    "servo_screws[rear].top", "servo_screws[rear].under"
                ]
            }),
            warnings: vec![],
        }
    }
}

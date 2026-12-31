//! `add_hole@1`: holes by kind (F-503). The model names the kind and size;
//! the rules engine takes the diameter, and for most kinds the depth, from
//! the part's fit table in `targets.lock` (AD-04, AD-13). This tool is
//! fit-critical: it takes no diameter except for a plain hole.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::value::{MapAccessDeserializer, SeqAccessDeserializer};
use serde::de::{MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, de};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::types::{BBox, FaceRef, Id, Intent, Point, PositiveLength, Roof, Value, ValueVisitor};

pub struct AddHole;

/// Every kind but `plain` gets its numbers from the fit table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum HoleKind {
    Plain,
    Clearance,
    HeatInsert,
    Tapped,
    CaptiveNut,
    BearingSeat,
}

impl HoleKind {
    /// Kinds whose depth comes from the fit table too, so the call takes
    /// none.
    pub fn depth_from_table(self) -> bool {
        matches!(
            self,
            Self::HeatInsert | Self::Tapped | Self::CaptiveNut | Self::BearingSeat
        )
    }

    /// Kinds that may have a roof (F-505): what they take does not hold on
    /// to the round wall all the way round.
    pub fn takes_roof(self) -> bool {
        matches!(self, Self::Plain | Self::Clearance | Self::CaptiveNut)
    }

    /// Kinds that a sacrificial bridge can close (F-505): an insert and a
    /// tapped hole take their part right from the face.
    pub fn takes_bridge(self) -> bool {
        !matches!(self, Self::HeatInsert | Self::Tapped)
    }
}

/// A point in the plane's frame. Its id names the faces made there
/// (Appendix B, 5.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct HolePoint {
    pub id: Id,
    pub at_mm: Point,
}

/// Where the holes go: a list of points, the points of a sketch, or those
/// of a component the part holds (F-404).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum HoleAt {
    Points(Vec<HolePoint>),
    Sketch { sketch: Id },
    Component { component: Id, item: MountItem },
}

// What a component is mounted by (Appendix B, 5.3): its mounting holes as
// its spec places them, the axis of its shaft, its middle while nobody knows
// the shaft, or one eye of a shock, whose two ends hang on two parts. The
// field `at` says so.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(inline)]
pub enum MountItem {
    #[default]
    #[serde(rename = "mount.holes")]
    Holes,
    #[serde(rename = "shaft")]
    Shaft,
    #[serde(rename = "middle")]
    Middle,
    #[serde(rename = "m1")]
    First,
    #[serde(rename = "m2")]
    Second,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Placed {
    sketch: Option<Id>,
    component: Option<Id>,
    item: Option<MountItem>,
}

/// Reads `at` in place, so an error deep inside keeps its full path, such
/// as `at[1].at_mm[0]`.
struct HoleAtVisitor;

const AT: &str = "a list of {\"id\", \"at_mm\"} points, {\"sketch\": \"<sketch id>\"} or \
                  {\"component\": \"<add_component feature id>\"}";

impl<'de> Visitor<'de> for HoleAtVisitor {
    type Value = HoleAt;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(AT)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<HoleAt, A::Error> {
        Vec::<HolePoint>::deserialize(SeqAccessDeserializer::new(seq)).map(HoleAt::Points)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<HoleAt, A::Error> {
        let at = Placed::deserialize(MapAccessDeserializer::new(map))?;
        match (at.sketch, at.component, at.item) {
            (Some(sketch), None, None) => Ok(HoleAt::Sketch { sketch }),
            (None, Some(component), item) => Ok(HoleAt::Component {
                component,
                item: item.unwrap_or_default(),
            }),
            _ => Err(de::Error::custom(format!("at is one of: {AT}"))),
        }
    }
}

impl<'de> Deserialize<'de> for HoleAt {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(HoleAtVisitor)
    }
}

impl JsonSchema for HoleAt {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        "hole_at".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let id = generator.subschema_for::<Id>();
        let item = generator.subschema_for::<MountItem>();
        let mut forms = points_forms(generator);
        forms.push(json!({
            "type": "object",
            "required": ["component"],
            "additionalProperties": false,
            "properties": { "component": id, "item": item }
        }));
        json_schema!({ "oneOf": forms })
    }
}

/// The two forms that name points of the part itself: a list, and a sketch.
fn points_forms(generator: &mut SchemaGenerator) -> Vec<serde_json::Value> {
    let point = generator.subschema_for::<HolePoint>();
    let id = generator.subschema_for::<Id>();
    vec![
        json!({ "type": "array", "minItems": 1, "items": point }),
        json!({
            "type": "object",
            "required": ["sketch"],
            "additionalProperties": false,
            "properties": { "sketch": id }
        }),
    ]
}

/// Where a joint's ends go: a list of points, or the points of a sketch.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum PointsAt {
    Points(Vec<HolePoint>),
    Sketch { sketch: Id },
}

impl<'de> Deserialize<'de> for PointsAt {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match HoleAt::deserialize(deserializer)? {
            HoleAt::Points(points) => Ok(Self::Points(points)),
            HoleAt::Sketch { sketch } => Ok(Self::Sketch { sketch }),
            HoleAt::Component { .. } => Err(de::Error::custom(
                "only add_hole takes a component's points",
            )),
        }
    }
}

impl JsonSchema for PointsAt {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        "points_at".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let forms = points_forms(generator);
        json_schema!({ "oneOf": forms })
    }
}

/// A size of a screw, a bearing or another standard part, such as `M3` or
/// `623`. The rules engine knows which sizes exist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Size(String);

impl Size {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn is_size(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | 'x' | '-'))
}

impl<'de> Deserialize<'de> for Size {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        if is_size(&text) {
            Ok(Self(text))
        } else {
            Err(de::Error::custom(format!(
                "{text:?} is not a size: a screw or bearing size such as M3 or 623"
            )))
        }
    }
}

impl JsonSchema for Size {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        "size".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "pattern": "^[A-Za-z0-9][A-Za-z0-9.x-]*$",
            "description": "A screw or bearing size, such as M3 or 623"
        })
    }
}

/// How deep a hole or a cut goes.
#[derive(Debug, Clone, PartialEq)]
pub enum Depth {
    /// Through the whole body.
    Through,
    Length(PositiveLength),
}

impl Serialize for Depth {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Through => serializer.serialize_str("through"),
            Self::Length(length) => length.serialize(serializer),
        }
    }
}

/// Reads `"through"`, a number or an expression.
struct DepthVisitor;

impl DepthVisitor {
    fn length<E: de::Error>(value: Value) -> Result<Depth, E> {
        PositiveLength::checked(value)
            .map(Depth::Length)
            .map_err(E::custom)
    }
}

impl<'de> Visitor<'de> for DepthVisitor {
    type Value = Depth;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("\"through\", a number of millimetres, or {\"expr\": \"...\"}")
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Depth, E> {
        if v == "through" {
            Ok(Depth::Through)
        } else {
            // F-201: a small model that reads how it is written sends that.
            let says = match acw_core::expr::parse(v) {
                Ok(_) => json!({ "expr": v }).to_string(),
                Err(_) => r#"{"expr":"plate_t + 2 mm"}"#.to_string(),
            };
            Err(E::custom(format!(
                "expected \"through\", a number, or an expression as {says}, not {v:?}"
            )))
        }
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Depth, E> {
        Self::length(ValueVisitor.visit_f64(v)?)
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Depth, E> {
        Self::length(ValueVisitor.visit_i64(v)?)
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Depth, E> {
        Self::length(ValueVisitor.visit_u64(v)?)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Depth, A::Error> {
        Self::length(ValueVisitor.visit_map(map)?)
    }
}

impl<'de> Deserialize<'de> for Depth {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(DepthVisitor)
    }
}

impl JsonSchema for Depth {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        "hole_depth".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let length = generator.subschema_for::<PositiveLength>();
        json_schema!({ "oneOf": [{ "const": "through" }, length] })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform = hole_rules)]
pub struct AddHoleInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    /// The face the holes start from.
    pub on: FaceRef,
    /// Points in the face's frame, a sketch's points, or an add_component
    /// feature's mount.holes, the default, or its shaft.
    pub at: HoleAt,
    pub kind: HoleKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Size>,
    /// Only for a plain hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diameter_mm: Option<PositiveLength>,
    /// Only for plain and clearance holes; the others take it from the fit
    /// table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_mm: Option<Depth>,
    /// Only for plain, clearance and captive_nut holes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roof: Option<Roof>,
    /// Prints without support: a layer to drill out closes the narrower hole
    /// over a counterbore or nut; a seat's shoulder is built in steps.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bridge: bool,
}

/// The rules across fields, in the schema as in [`Validate`].
fn hole_rules(schema: &mut Schema) {
    schema.insert(
        "allOf".into(),
        json!([
            {
                "if": { "properties": { "kind": { "const": "plain" } } },
                "then": { "required": ["diameter_mm"], "not": { "required": ["size"] } },
                "else": { "required": ["size"], "not": { "required": ["diameter_mm"] } }
            },
            {
                "if": { "properties": { "kind": {
                    "enum": ["heat_insert", "tapped", "captive_nut", "bearing_seat"]
                } } },
                "then": { "not": { "required": ["depth_mm"] } }
            },
            {
                "if": { "properties": { "kind": {
                    "enum": ["heat_insert", "tapped", "bearing_seat"]
                } } },
                "then": { "not": { "required": ["roof"] } }
            },
            {
                "if": { "properties": { "kind": { "enum": ["heat_insert", "tapped"] } } },
                "then": { "properties": { "bridge": { "const": false } } }
            }
        ]),
    );
}

impl Validate for AddHoleInput {
    fn validate(&self) -> Result<(), Problem> {
        // F-503, AD-04: the model never picks a fit-critical number.
        if self.kind == HoleKind::Plain {
            if self.size.is_some() {
                return Err(Problem::new(
                    "size",
                    "a plain hole takes diameter_mm, not a size",
                ));
            }
            if self.diameter_mm.is_none() {
                return Err(Problem::new(
                    "diameter_mm",
                    "a plain hole needs diameter_mm",
                ));
            }
        } else {
            if self.diameter_mm.is_some() {
                return Err(Problem::new(
                    "diameter_mm",
                    "only a plain hole takes a diameter; the rules engine takes this one from \
                     the fit table, so give the size instead",
                ));
            }
            if self.size.is_none() {
                return Err(Problem::new(
                    "size",
                    match self.kind {
                        HoleKind::BearingSeat => "a bearing's seat needs a size, such as 608",
                        _ => "this kind of hole needs a size, such as M3",
                    },
                ));
            }
        }
        if self.kind.depth_from_table() && self.depth_mm.is_some() {
            return Err(Problem::new(
                "depth_mm",
                "the rules engine takes this kind's depth from the fit table; leave depth_mm out",
            ));
        }
        // F-505: what sits in the hole decides which shapes it can have.
        if self.roof.is_some() && !self.kind.takes_roof() {
            return Err(Problem::new(
                "roof",
                "only a plain, a clearance and a captive_nut hole take a roof: an insert, a \
                 thread and a bearing hold on to a round wall",
            ));
        }
        if self.bridge && !self.kind.takes_bridge() {
            return Err(Problem::new(
                "bridge",
                "an insert and a thread start right at the face, so no layer can close their hole",
            ));
        }
        match &self.at {
            HoleAt::Points(points) => distinct_points(points),
            HoleAt::Sketch { .. } | HoleAt::Component { .. } => Ok(()),
        }
    }
}

/// The points a call lists in `at`: at least one, each with an id of its
/// own, since the ids name the faces.
pub(crate) fn distinct_points(points: &[HolePoint]) -> Result<(), Problem> {
    if points.is_empty() {
        return Err(Problem::new("at", "at names at least one point"));
    }
    let mut seen = BTreeSet::new();
    for (i, point) in points.iter().enumerate() {
        if !seen.insert(point.id.as_str()) {
            return Err(Problem::new(
                format!("at[{i}].id"),
                format!("the point id {:?} is used twice", point.id.as_str()),
            ));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HoleMeasure {
    /// Volume of the part's body after the change
    pub volume_mm3: f64,
    pub volume_change_mm3: f64,
    pub bbox_mm: BBox,
    /// Names the feature made (Appendix B, 5.1)
    pub faces_made: Vec<String>,
    /// The diameter drilled: a plain hole's own, or the rules engine's
    /// from the fit table
    pub hole_d_mm: f64,
    /// How deep a blind hole goes; none for a through hole
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hole_depth_mm: Option<f64>,
    /// A captive nut's pocket: across its flats
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nut_flats_mm: Option<f64>,
    /// A captive nut's pocket: how deep it goes
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nut_depth_mm: Option<f64>,
    /// A bearing seat's opening through its shoulder
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening_d_mm: Option<f64>,
    /// How thick the layer is that closes a hole with a bridge, or each step
    /// of a bearing seat's shoulder
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge_mm: Option<f64>,
    /// Where the numbers came from, such as default:bambu-lab-p1s/petg; input
    /// for a plain hole, whose diameter the call gives
    pub fit_source: String,
    /// The ids of the points the holes are drilled at
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holes: Option<Vec<String>>,
}

impl Tool for AddHole {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_hole",
        version: 1,
        group: Group::Manufacturing,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Rules, Runs::Worker],
        fit_critical: true,
        summary: "Holes by kind (F-503). The rules engine takes the diameter from the part's fit table, and for inserts, tapped holes, captive nuts and bearing seats the depth too. Only a plain hole takes a diameter.",
        requirements: &["F-503", "F-501", "F-101", "F-505"],
        errors: &FEATURE_ERRORS,
    };
    type Input = AddHoleInput;
    type Measure = HoleMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "id": "servo_inserts",
                "intent": "M3 heat inserts for the servo tray screws",
                "on": { "face": "rail.end" },
                "at": [
                    { "id": "rear", "at_mm": [30, -34] },
                    { "id": "front", "at_mm": [60, -34] }
                ],
                "kind": "heat_insert",
                "size": "M3"
            }),
            measure: json!({
                "volume_mm3": 61645.9,
                "volume_change_mm3": -204.1,
                "bbox_mm": {
                    "min": [-120.0, -50.0, 0.0],
                    "max": [120.0, 50.0, 3.0],
                    "size": [240.0, 100.0, 3.0]
                },
                "faces_made": [
                    "servo_inserts[rear].wall", "servo_inserts[rear].floor",
                    "servo_inserts[front].wall", "servo_inserts[front].floor"
                ],
                "hole_d_mm": 4.404,
                "hole_depth_mm": 6.7,
                "fit_source": "default:bambu-lab-p1s/petg",
                "holes": ["rear", "front"]
            }),
            warnings: vec![json!({ "code": "FIT_UNCALIBRATED", "part": "chassis" })],
        }
    }
}

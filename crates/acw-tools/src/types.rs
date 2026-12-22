//! Input types every tool shares: the `$defs` of Appendix A, section 2.1.
//!
//! Each type checks its own rules when it is read, so a call that names a
//! bad value fails before dispatch with `INVALID_INPUT` and the field's path
//! (F-201). Each type also writes its own JSON Schema under the Appendix A
//! name, such as `positive_length_mm`, so the generated schemas and the
//! Rust checks say the same thing.

use std::borrow::Cow;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::{self, Deserializer, MapAccess, Visitor};
use serde::{Deserialize, Serialize, Serializer};

/// True for an id: a lower-case letter, then a-z, 0-9 or `_` (Appendix B,
/// section 3).
pub fn is_id(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// A part, feature, body, sketch or parameter id.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct Id(String);

impl Id {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<&str> for Id {
    type Error = String;
    fn try_from(text: &str) -> Result<Self, String> {
        if is_id(text) {
            Ok(Self(text.to_string()))
        } else {
            Err(format!(
                "{text:?} is not an id: a lower-case letter, then a-z, 0-9 or _"
            ))
        }
    }
}

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Id::try_from(text.as_str()).map_err(de::Error::custom)
    }
}

impl JsonSchema for Id {
    fn schema_name() -> Cow<'static, str> {
        "id".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "pattern": "^[a-z][a-z0-9_]*$" })
    }
}

/// A number in a field's unit, or an expression with units that the core
/// resolves, such as `{"expr": "rail_h"}` (F-102). The field's name carries
/// the unit: a `6` in `distance_mm` is 6 mm.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Number(f64),
    Expr(String),
}

impl Serialize for Value {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            // A whole number writes as an integer, so a count reads back as
            // one (Appendix B) and the action log keeps the call's form.
            Self::Number(n) if n.fract() == 0.0 && n.abs() < 9.0e15 => {
                serializer.serialize_i64(*n as i64)
            }
            Self::Number(n) => serializer.serialize_f64(*n),
            Self::Expr(expr) => {
                use serde::ser::SerializeMap;
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("expr", expr)?;
                map.end()
            }
        }
    }
}

/// Reads a number or `{"expr": "..."}`, and nothing else.
pub(crate) struct ValueVisitor;

impl<'de> Visitor<'de> for ValueVisitor {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a number, or {\"expr\": \"...\"} with an expression with units")
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Value, E> {
        Ok(Value::Number(v))
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Value, E> {
        // JSON integers are exact in f64 up to 2^53; larger ones are no
        // length or angle.
        Ok(Value::Number(v as f64))
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Value, E> {
        Ok(Value::Number(v as f64))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut expr: Option<String> = None;
        while let Some(key) = map.next_key::<String>()? {
            if key != "expr" {
                return Err(de::Error::custom(format!(
                    "unknown field `{key}`: an expression is {{\"expr\": \"...\"}}"
                )));
            }
            if expr.is_some() {
                return Err(de::Error::custom("duplicate field `expr`"));
            }
            expr = Some(map.next_value()?);
        }
        // Appendix A asks for at least one character; whether the text is
        // an expression is the core's to say when it resolves it.
        match expr {
            Some(text) if !text.is_empty() => Ok(Value::Expr(text)),
            Some(_) => Err(de::Error::custom("the expression is empty")),
            None => Err(de::Error::custom("missing field `expr`")),
        }
    }
}

fn expr_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "required": ["expr"],
        "additionalProperties": false,
        "properties": { "expr": { "type": "string", "minLength": 1 } }
    })
}

/// Defines a number-or-expression type with a bound on its numbers.
macro_rules! quantity {
    (
        $(#[$doc:meta])*
        $name:ident, $schema_name:literal, $description:literal,
        number_schema: $number_schema:tt,
        check: |$n:ident| $check:expr, $problem:literal
    ) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Serialize)]
        #[serde(transparent)]
        pub struct $name(pub Value);

        impl $name {
            /// The number, when the value is not an expression.
            pub fn number(&self) -> Option<f64> {
                match self.0 {
                    Value::Number(n) => Some(n),
                    Value::Expr(_) => None,
                }
            }
        }

        impl $name {
            /// Check a value read elsewhere against this type's bound.
            pub fn checked(value: Value) -> Result<Self, String> {
                if let Value::Number($n) = value {
                    if !$check {
                        return Err(format!($problem, $n));
                    }
                }
                Ok(Self(value))
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let value = deserializer.deserialize_any(ValueVisitor)?;
                Self::checked(value).map_err(de::Error::custom)
            }
        }

        impl JsonSchema for $name {
            fn schema_name() -> Cow<'static, str> {
                $schema_name.into()
            }
            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                json_schema!({
                    "description": $description,
                    "oneOf": [$number_schema, expr_schema()]
                })
            }
        }
    };
}

quantity!(
    /// A length in millimetres, or an expression (NF-21).
    Length, "length_mm",
    "A length: a number in millimetres, or an expression with units (F-102).",
    number_schema: { "type": "number" },
    check: |n| n.is_finite(), "{} is not a length"
);

quantity!(
    /// A length above zero: a radius, distance, thickness, spacing, diameter
    /// or depth (Appendix A, 2.1). The core checks an expression's value
    /// against the same bound.
    PositiveLength, "positive_length_mm",
    "A length greater than zero: a number in millimetres, or an expression with units. The core checks an expression's value against the same bound.",
    number_schema: { "type": "number", "exclusiveMinimum": 0 },
    check: |n| n.is_finite() && n > 0.0, "{} mm must be above 0"
);

quantity!(
    /// An angle in degrees, or an expression.
    Angle, "angle_deg",
    "An angle: a number in degrees, or an expression with units.",
    number_schema: { "type": "number" },
    check: |n| n.is_finite(), "{} is not an angle"
);

quantity!(
    /// An angle above 0 and at most 360 degrees: a revolve or a polar
    /// pattern.
    PositiveAngle, "positive_angle_deg",
    "An angle above 0 and at most 360 degrees, or an expression with units.",
    number_schema: { "type": "number", "exclusiveMinimum": 0, "maximum": 360 },
    check: |n| n > 0.0 && n <= 360.0, "{} degrees must be above 0 and at most 360"
);

quantity!(
    /// A count of 1 or more, or an expression.
    Count, "count",
    "A count of 1 or more, or an expression.",
    number_schema: { "type": "integer", "minimum": 1 },
    check: |n| n >= 1.0 && n.fract() == 0.0,
    "{} is not a count: a whole number of 1 or more"
);

/// A 2D point in a sketch's plane, in millimetres.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Point(pub [Length; 2]);

impl JsonSchema for Point {
    fn schema_name() -> Cow<'static, str> {
        "point_mm".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let item = generator.subschema_for::<Length>();
        json_schema!({ "type": "array", "items": item, "minItems": 2, "maxItems": 2 })
    }
}

/// True for a face name or alias (Appendix B, section 5.1): an id, then
/// optionally `[instance]`, then `.` or `/` and the rest of the name.
pub fn is_face_name(text: &str) -> bool {
    let head_len = text
        .char_indices()
        .find(|&(i, c)| !(c.is_ascii_lowercase() || (i > 0 && (c.is_ascii_digit() || c == '_'))))
        .map_or(text.len(), |(i, _)| i);
    if head_len == 0 {
        return false;
    }
    let mut rest = &text[head_len..];
    if rest.is_empty() {
        return true;
    }
    if let Some(after) = rest.strip_prefix('[') {
        let Some(close) = after.find(']') else {
            return false;
        };
        let inside = &after[..close];
        if inside.is_empty()
            || !inside
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        {
            return false;
        }
        rest = &after[close + 1..];
    }
    let Some(tail) = rest.strip_prefix('.').or_else(|| rest.strip_prefix('/')) else {
        return false;
    };
    !tail.is_empty() && !tail.chars().any(char::is_whitespace)
}

/// A face name or alias, such as `rail.end` or `servo_inserts[rear].wall`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct FaceName(String);

impl FaceName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for FaceName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        if is_face_name(&text) {
            Ok(Self(text))
        } else {
            Err(de::Error::custom(format!(
                "{text:?} is not a face name: a feature id, an optional [instance], \
                 then . or / and the face, such as rail.end (F-106)"
            )))
        }
    }
}

impl JsonSchema for FaceName {
    fn schema_name() -> Cow<'static, str> {
        "face_name".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "A face name or alias (Appendix B, section 5.1).",
            "type": "string",
            "pattern": "^[a-z][a-z0-9_]*((\\[[a-z0-9_]+\\])?[./]\\S+)?$"
        })
    }
}

/// How many faces a reference must resolve to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Expect {
    /// Exactly one, or the call fails with `REF_AMBIGUOUS`.
    One,
    /// Every face the name resolves to.
    All,
}

/// A face, by name (F-106).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "face_ref")]
pub struct FaceRef {
    pub face: FaceName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<Expect>,
}

/// One of the three base planes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(inline)]
pub enum BasePlane {
    #[serde(rename = "XY")]
    Xy,
    #[serde(rename = "XZ")]
    Xz,
    #[serde(rename = "YZ")]
    Yz,
}

/// A base plane with an optional offset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct OffsetPlane {
    pub plane: BasePlane,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_mm: Option<Length>,
}

/// A plane: a base plane with an optional offset, or a planar face.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum PlaneRef {
    Plane(OffsetPlane),
    Face(FaceRef),
}

/// A plane reference as written, before its form is chosen. Reading it
/// through serde keeps the path of every inner field.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPlane {
    plane: Option<BasePlane>,
    offset_mm: Option<Length>,
    face: Option<FaceName>,
    expect: Option<Expect>,
}

impl<'de> Deserialize<'de> for PlaneRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawPlane::deserialize(deserializer)?;
        match (raw.plane, raw.face) {
            (Some(plane), None) if raw.expect.is_none() => Ok(Self::Plane(OffsetPlane {
                plane,
                offset_mm: raw.offset_mm,
            })),
            (None, Some(face)) if raw.offset_mm.is_none() => Ok(Self::Face(FaceRef {
                face,
                expect: raw.expect,
            })),
            _ => Err(de::Error::custom(
                "a plane is {\"plane\": \"XY\" | \"XZ\" | \"YZ\", \"offset_mm\"?} or \
                 {\"face\": \"<face name>\", \"expect\"?}",
            )),
        }
    }
}

impl JsonSchema for PlaneRef {
    fn schema_name() -> Cow<'static, str> {
        "plane_ref".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let plane = generator.subschema_for::<OffsetPlane>();
        let face = generator.subschema_for::<FaceRef>();
        json_schema!({ "oneOf": [plane, face] })
    }
}

/// Text of `MIN` to `MAX` characters. `MAX` of `usize::MAX` means no limit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Text<const MIN: usize, const MAX: usize>(String);

impl<const MIN: usize, const MAX: usize> Text<MIN, MAX> {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de, const MIN: usize, const MAX: usize> Deserialize<'de> for Text<MIN, MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let chars = text.chars().count();
        if chars < MIN {
            return Err(de::Error::custom(format!(
                "the text needs at least {MIN} characters, not {chars}"
            )));
        }
        if chars > MAX {
            return Err(de::Error::custom(format!(
                "the text may have at most {MAX} characters, not {chars}"
            )));
        }
        Ok(Self(text))
    }
}

impl<const MIN: usize, const MAX: usize> JsonSchema for Text<MIN, MAX> {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        format!("text_{MIN}_{MAX}").into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        let mut schema = json_schema!({ "type": "string" });
        if MIN > 0 {
            schema.insert("minLength".into(), MIN.into());
        }
        if MAX != usize::MAX {
            schema.insert("maxLength".into(), MAX.into());
        }
        schema
    }
}

/// A list of `MIN` to `MAX` items. `MAX` of `usize::MAX` means no limit.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(transparent)]
pub struct List<T, const MIN: usize, const MAX: usize>(pub Vec<T>);

impl<T, const MIN: usize, const MAX: usize> List<T, MIN, MAX> {
    pub fn iter(&self) -> std::slice::Iter<'_, T> {
        self.0.iter()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<'de, T: Deserialize<'de>, const MIN: usize, const MAX: usize> Deserialize<'de>
    for List<T, MIN, MAX>
{
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let items = Vec::<T>::deserialize(deserializer)?;
        if items.len() < MIN {
            return Err(de::Error::custom(format!(
                "the list needs at least {MIN} item(s), not {}",
                items.len()
            )));
        }
        if items.len() > MAX {
            return Err(de::Error::custom(format!(
                "the list may have at most {MAX} item(s), not {}",
                items.len()
            )));
        }
        Ok(Self(items))
    }
}

impl<T: JsonSchema, const MIN: usize, const MAX: usize> JsonSchema for List<T, MIN, MAX> {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        format!("list_{}_{MIN}_{MAX}", T::schema_name()).into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let item = generator.subschema_for::<T>();
        let mut schema = json_schema!({ "type": "array", "items": item });
        if MIN > 0 {
            schema.insert("minItems".into(), MIN.into());
        }
        if MAX != usize::MAX {
            schema.insert("maxItems".into(), MAX.into());
        }
        schema
    }
}

/// A list with no upper bound.
pub const ANY: usize = usize::MAX;

/// A percentage from 0 to 100.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Percent(pub f64);

impl<'de> Deserialize<'de> for Percent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = f64::deserialize(deserializer)?;
        if (0.0..=100.0).contains(&value) {
            Ok(Self(value))
        } else {
            Err(de::Error::custom(format!(
                "{value} is not a percentage from 0 to 100"
            )))
        }
    }
}

impl JsonSchema for Percent {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        "percent".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "number", "minimum": 0, "maximum": 100 })
    }
}

/// An edge, named by the two faces that meet there (Appendix B, 5.2).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(transparent)]
pub struct EdgePair(pub [FaceName; 2]);

impl<'de> Deserialize<'de> for EdgePair {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let faces = <[FaceName; 2]>::deserialize(deserializer)?;
        // Appendix B, 5.1: an edge is where two faces meet.
        if faces[0] == faces[1] {
            return Err(de::Error::custom(format!(
                "an edge lies between two different faces, not {:?} twice",
                faces[0].as_str()
            )));
        }
        Ok(Self(faces))
    }
}

impl JsonSchema for EdgePair {
    fn schema_name() -> Cow<'static, str> {
        "edge_pair".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let face = generator.subschema_for::<FaceName>();
        json_schema!({ "type": "array", "items": face, "minItems": 2, "maxItems": 2 })
    }
}

/// An edge with an id of its own, so a fillet or chamfer names the faces
/// it makes on that edge (Appendix B, 5.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "named_edge_ref")]
pub struct NamedEdgeRef {
    pub id: Id,
    pub edge: EdgePair,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<Expect>,
}

/// An edge, by its two faces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct EdgeRef {
    pub edge: EdgePair,
}

/// A face or an edge, by name.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum FaceOrEdge {
    Face(FaceRef),
    Edge(EdgeRef),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFaceOrEdge {
    face: Option<FaceName>,
    expect: Option<Expect>,
    edge: Option<EdgePair>,
}

impl<'de> Deserialize<'de> for FaceOrEdge {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawFaceOrEdge::deserialize(deserializer)?;
        match (raw.face, raw.edge) {
            (Some(face), None) => Ok(Self::Face(FaceRef {
                face,
                expect: raw.expect,
            })),
            (None, Some(edge)) if raw.expect.is_none() => Ok(Self::Edge(EdgeRef { edge })),
            _ => Err(de::Error::custom(
                "a reference is {\"face\": \"<face name>\"} or \
                 {\"edge\": [\"<face>\", \"<face>\"]}",
            )),
        }
    }
}

impl JsonSchema for FaceOrEdge {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        "face_or_edge".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let face = generator.subschema_for::<FaceRef>();
        let edge = generator.subschema_for::<EdgeRef>();
        json_schema!({ "oneOf": [face, edge] })
    }
}

/// One of the three base axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(inline)]
pub enum BaseAxis {
    X,
    Y,
    Z,
}

/// True for `sketch.line`: a sketch id and a line id.
pub fn is_sketch_line(text: &str) -> bool {
    text.split_once('.')
        .is_some_and(|(sketch, line)| is_id(sketch) && is_id(line))
}

/// A line of a sketch, as `sketch.line`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct SketchLine(String);

impl<'de> Deserialize<'de> for SketchLine {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        if is_sketch_line(&text) {
            Ok(Self(text))
        } else {
            Err(de::Error::custom(format!(
                "{text:?} is not a sketch line: a sketch id, a dot and a line id"
            )))
        }
    }
}

impl JsonSchema for SketchLine {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        "sketch_line".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "pattern": "^[a-z][a-z0-9_]*\\.[a-z][a-z0-9_]*$" })
    }
}

/// A base axis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct OnAxis {
    pub axis: BaseAxis,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverse: Option<bool>,
}

/// An axis along an edge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct OnEdge {
    pub edge: EdgePair,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverse: Option<bool>,
}

/// An axis along a sketch line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct OnSketchLine {
    pub sketch_line: SketchLine,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverse: Option<bool>,
}

/// An axis or a direction: a base axis, an edge or a sketch line, each
/// optionally reversed (Appendix B, section 5.2).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum AxisRef {
    Axis(OnAxis),
    Edge(OnEdge),
    SketchLine(OnSketchLine),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAxis {
    axis: Option<BaseAxis>,
    edge: Option<EdgePair>,
    sketch_line: Option<SketchLine>,
    reverse: Option<bool>,
}

impl<'de> Deserialize<'de> for AxisRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawAxis::deserialize(deserializer)?;
        let reverse = raw.reverse;
        match (raw.axis, raw.edge, raw.sketch_line) {
            (Some(axis), None, None) => Ok(Self::Axis(OnAxis { axis, reverse })),
            (None, Some(edge), None) => Ok(Self::Edge(OnEdge { edge, reverse })),
            (None, None, Some(sketch_line)) => Ok(Self::SketchLine(OnSketchLine {
                sketch_line,
                reverse,
            })),
            _ => Err(de::Error::custom(
                "an axis is exactly one of {\"axis\": \"X\" | \"Y\" | \"Z\"}, \
                 {\"edge\": [...]} or {\"sketch_line\": \"sketch.line\"}",
            )),
        }
    }
}

impl JsonSchema for AxisRef {
    fn schema_name() -> Cow<'static, str> {
        "axis_ref".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let axis = generator.subschema_for::<OnAxis>();
        let edge = generator.subschema_for::<OnEdge>();
        let line = generator.subschema_for::<OnSketchLine>();
        json_schema!({ "oneOf": [axis, edge, line] })
    }
}

/// A straight line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Line {
    pub from_mm: Point,
    pub to_mm: Point,
}

/// An arc through three points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Arc {
    pub from_mm: Point,
    pub through_mm: Point,
    pub to_mm: Point,
}

/// A circle by its centre and diameter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Circle {
    pub centre_mm: Point,
    pub d_mm: PositiveLength,
}

/// A point, such as a hole centre.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct SketchPoint {
    pub at_mm: Point,
}

/// The geometry of a sketch entity: exactly one of these.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Line(Line),
    Arc(Arc),
    Circle(Circle),
    Point(SketchPoint),
}

/// A sketch entity: an id that names the faces made from it, and exactly
/// one shape (Appendix B, section 4.2).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entity {
    pub id: Id,
    #[serde(flatten)]
    pub shape: Shape,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEntity {
    id: Id,
    line: Option<Line>,
    arc: Option<Arc>,
    circle: Option<Circle>,
    point: Option<SketchPoint>,
}

impl<'de> Deserialize<'de> for Entity {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawEntity::deserialize(deserializer)?;
        let shapes = [
            raw.line.map(Shape::Line),
            raw.arc.map(Shape::Arc),
            raw.circle.map(Shape::Circle),
            raw.point.map(Shape::Point),
        ];
        let mut found = shapes.into_iter().flatten();
        match (found.next(), found.next()) {
            (Some(shape), None) => Ok(Self { id: raw.id, shape }),
            _ => Err(de::Error::custom(
                "an entity has an id and exactly one of line, arc, circle or point",
            )),
        }
    }
}

impl JsonSchema for Entity {
    fn schema_name() -> Cow<'static, str> {
        "entity".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let id = generator.subschema_for::<Id>();
        let line = generator.subschema_for::<Line>();
        let arc = generator.subschema_for::<Arc>();
        let circle = generator.subschema_for::<Circle>();
        let point = generator.subschema_for::<SketchPoint>();
        json_schema!({
            "type": "object",
            "required": ["id"],
            "minProperties": 2,
            "maxProperties": 2,
            "additionalProperties": false,
            "properties": { "id": id, "line": line, "arc": arc, "circle": circle, "point": point }
        })
    }
}

/// Why a feature exists, in one sentence. The core stores it in
/// `intent.jsonl` (F-207).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Intent(String);

impl Intent {
    pub const MIN_CHARS: usize = 3;
    pub const MAX_CHARS: usize = 300;

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for Intent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let chars = text.chars().count();
        if !(Self::MIN_CHARS..=Self::MAX_CHARS).contains(&chars) {
            return Err(de::Error::custom(format!(
                "the intent is one sentence of {} to {} characters, not {chars}",
                Self::MIN_CHARS,
                Self::MAX_CHARS
            )));
        }
        Ok(Self(text))
    }
}

impl JsonSchema for Intent {
    fn schema_name() -> Cow<'static, str> {
        "intent".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "Why the feature exists, in one sentence. The core stores it in intent.jsonl (F-207).",
            "type": "string",
            "minLength": 3,
            "maxLength": 300
        })
    }
}

/// How a new solid meets the body (Appendix B, section 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "operation")]
pub enum Operation {
    New,
    Add,
    Cut,
    Intersect,
}

/// An axis-aligned bounding box in millimetres.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "bbox_mm")]
pub struct BBox {
    pub min: [f64; 3],
    pub max: [f64; 3],
    pub size: [f64; 3],
}

/// What every feature tool reports (Appendix A, 2.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct FeatureMeasure {
    /// Volume of the part's body after the change
    pub volume_mm3: f64,
    pub volume_change_mm3: f64,
    pub bbox_mm: BBox,
    /// Names the feature made (Appendix B, 5.1)
    pub faces_made: Vec<String>,
}

/// What a tool reports that also works in a part of standard parts alone
/// (F-401). Such a part has no body, so only the names are there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct EditMeasure {
    /// Volume of the part's body after the change
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_mm3: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_change_mm3: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox_mm: Option<BBox>,
    /// Names the feature made (Appendix B, 5.1)
    pub faces_made: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read<T: for<'de> Deserialize<'de>>(value: serde_json::Value) -> Result<T, String> {
        serde_json::from_value(value).map_err(|e| e.to_string())
    }

    #[test]
    fn ids() {
        assert!(is_id("rail") && is_id("m3_insert") && is_id("a1"));
        for bad in ["", "Rail", "1a", "_a", "a-b", "a.b", "a b"] {
            assert!(!is_id(bad), "{bad:?}");
        }
    }

    #[test]
    fn lengths_take_numbers_and_expressions_and_keep_their_bounds() {
        assert_eq!(read::<Length>(json!(-2)).unwrap().number(), Some(-2.0));
        assert_eq!(
            read::<PositiveLength>(json!(6)).unwrap().number(),
            Some(6.0)
        );
        assert_eq!(
            read::<PositiveLength>(json!({"expr": "rail_h"})).unwrap(),
            PositiveLength(Value::Expr("rail_h".into()))
        );
        assert!(
            read::<PositiveLength>(json!(0))
                .unwrap_err()
                .contains("must be above 0")
        );
        assert!(read::<PositiveLength>(json!(-1.5)).is_err());
        assert!(read::<PositiveLength>(json!("6 mm")).is_err());
        assert!(read::<PositiveLength>(json!({"expr": ""})).is_err());
        assert!(read::<PositiveLength>(json!({"expr": "a", "unit": "mm"})).is_err());
        assert!(read::<PositiveLength>(json!({})).is_err());
    }

    #[test]
    fn angles_and_counts_keep_their_bounds() {
        assert!(read::<PositiveAngle>(json!(360)).is_ok());
        assert!(read::<PositiveAngle>(json!(360.5)).is_err());
        assert!(read::<PositiveAngle>(json!(0)).is_err());
        assert!(read::<Angle>(json!(-90)).is_ok());
        assert!(read::<Count>(json!(3)).is_ok());
        assert!(read::<Count>(json!(3.0)).is_ok());
        assert!(read::<Count>(json!(2.5)).is_err());
        assert!(read::<Count>(json!(0)).is_err());
        assert!(read::<Count>(json!({"expr": "n"})).is_ok());
    }

    #[test]
    fn face_names_follow_appendix_b() {
        for good in [
            "rail",
            "rail.end",
            "rail.side[r_in]",
            "servo_inserts[rear].wall",
            "chassis/floor_top",
        ] {
            assert!(is_face_name(good), "{good:?}");
        }
        for bad in [
            "",
            "Rail.end",
            "rail.",
            "rail end",
            "rail[].end",
            "rail[a",
            "rail[A].end",
            "rail:end",
            "rail.end now",
            "1rail.end",
        ] {
            assert!(!is_face_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn plane_refs_name_their_two_forms() {
        assert!(matches!(
            read::<PlaneRef>(json!({"plane": "XY", "offset_mm": 4})).unwrap(),
            PlaneRef::Plane(_)
        ));
        assert!(matches!(
            read::<PlaneRef>(json!({"face": "rail.end"})).unwrap(),
            PlaneRef::Face(_)
        ));
        let err = read::<PlaneRef>(json!({"axis": "X"})).unwrap_err();
        assert!(err.contains("unknown field `axis`"), "{err}");
        let err = read::<PlaneRef>(json!({})).unwrap_err();
        assert!(err.contains("a plane is"), "{err}");
        assert!(read::<PlaneRef>(json!({"face": "a.b", "offset_mm": 2})).is_err());
        assert!(read::<PlaneRef>(json!({"plane": "XY", "expect": "one"})).is_err());
        assert!(read::<PlaneRef>(json!({"plane": "XY", "face": "a.b"})).is_err());
    }

    #[test]
    fn text_and_lists_keep_their_bounds() {
        assert!(read::<Text<3, 5>>(json!("abc")).is_ok());
        assert!(
            read::<Text<3, 5>>(json!("ab"))
                .unwrap_err()
                .contains("at least 3")
        );
        assert!(
            read::<Text<3, 5>>(json!("abcdef"))
                .unwrap_err()
                .contains("at most 5")
        );
        assert!(read::<List<u32, 1, 2>>(json!([1])).is_ok());
        assert!(
            read::<List<u32, 1, 2>>(json!([]))
                .unwrap_err()
                .contains("at least 1")
        );
        assert!(
            read::<List<u32, 1, 2>>(json!([1, 2, 3]))
                .unwrap_err()
                .contains("at most 2")
        );
        assert!(read::<Percent>(json!(55.5)).is_ok());
        assert!(read::<Percent>(json!(100.5)).is_err());
    }

    #[test]
    fn entities_have_an_id_and_one_shape() {
        let circle = read::<Entity>(json!({"id": "c", "circle": {"centre_mm": [0, 0], "d_mm": 3}}));
        assert!(matches!(circle.unwrap().shape, Shape::Circle(_)));
        let err = read::<Entity>(json!({"id": "c"})).unwrap_err();
        assert!(
            err.contains("exactly one of line, arc, circle or point"),
            "{err}"
        );
        let err = read::<Entity>(json!({"id": "c", "spline": {}})).unwrap_err();
        assert!(err.contains("unknown field `spline`"), "{err}");
        let err = read::<Entity>(json!({"circle": {"centre_mm": [0, 0], "d_mm": 3}})).unwrap_err();
        assert!(err.contains("missing field `id`"), "{err}");
        // The inner path is the registry's to name (tests/registry.rs).
        let err = read::<Entity>(json!({"id": "c", "line": {"from_mm": [0, 0], "to_mm": [1]}}))
            .unwrap_err();
        assert!(err.contains("expected an array of length 2"), "{err}");
        // An entity writes itself back in the same form.
        let input = json!({"id": "l", "line": {"from_mm": [0, 0.5], "to_mm": [1, {"expr": "w"}]}});
        let entity: Entity = serde_json::from_value(input.clone()).unwrap();
        assert_eq!(serde_json::to_value(&entity).unwrap(), input);
    }

    #[test]
    fn axes_name_their_three_forms() {
        assert!(matches!(
            read::<AxisRef>(json!({"axis": "Z"})).unwrap(),
            AxisRef::Axis(_)
        ));
        assert!(matches!(
            read::<AxisRef>(json!({"edge": ["a.b", "c.d"], "reverse": true})).unwrap(),
            AxisRef::Edge(_)
        ));
        assert!(matches!(
            read::<AxisRef>(json!({"sketch_line": "s.l"})).unwrap(),
            AxisRef::SketchLine(_)
        ));
        let err = read::<AxisRef>(json!({"plane": "XY"})).unwrap_err();
        assert!(err.contains("unknown field `plane`"), "{err}");
        let err = read::<AxisRef>(json!({"axis": "X", "sketch_line": "s.l"})).unwrap_err();
        assert!(err.contains("an axis is exactly one of"), "{err}");
        assert!(read::<AxisRef>(json!({"sketch_line": "s"})).is_err());
        assert!(
            is_sketch_line("rail_sketch.r_in")
                && !is_sketch_line("rail_sketch.")
                && !is_sketch_line("a.b.c")
        );
    }

    #[test]
    fn intents_are_one_sentence() {
        assert!(read::<Intent>(json!("Servo rail, right side")).is_ok());
        assert!(read::<Intent>(json!("ok")).is_err());
        assert!(read::<Intent>(json!("x".repeat(301))).is_err());
    }
}

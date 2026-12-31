//! Input types every tool shares: the `$defs` of Appendix A, section 2.1.
//!
//! Each type checks its own rules when it is read, so a call that names a
//! bad value fails before dispatch with `INVALID_INPUT` and the field's path
//! (F-201). Each type also writes its own JSON Schema under the Appendix A
//! name, such as `positive_length_mm`, so the generated schemas and the
//! Rust checks say the same thing.

use std::borrow::Cow;
use std::fmt;

use acw_core::{Why, display};
use acw_rules::airfoil::Naca4;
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

/// What the user reads instead of an id (D-03): one line of plain text,
/// kept with single spaces between its words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct DisplayName(String);

impl DisplayName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for DisplayName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        display::tidy(&text).map(Self).map_err(de::Error::custom)
    }
}

impl JsonSchema for DisplayName {
    fn schema_name() -> Cow<'static, str> {
        "display_name".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "minLength": 1, "maxLength": display::MAX_NAME_CHARS })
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

// The descriptions of these shared types go into every tool that takes one,
// so a word here costs the model's window a hundred times (F-307).
quantity!(
    /// A length in millimetres, or an expression (NF-21).
    Length, "length_mm",
    "Millimetres, or an expression with units.",
    number_schema: { "type": "number" },
    check: |n| n.is_finite(), "{} is not a length"
);

quantity!(
    /// A length above zero: a radius, distance, thickness, spacing, diameter
    /// or depth (Appendix A, 2.1). The core checks an expression's value
    /// against the same bound.
    PositiveLength, "positive_length_mm",
    "Millimetres above zero, or an expression with units.",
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

quantity!(
    /// How many sides a regular polygon has: 3 to 100, or an expression.
    Sides, "sides",
    "3 to 100, or an expression.",
    number_schema: { "type": "integer", "minimum": 3, "maximum": 100 },
    check: |n| (3.0..=100.0).contains(&n) && n.fract() == 0.0,
    "{} is not a number of sides: a whole number from 3 to 100"
);

/// The reason of a `problem` with a typed value, for the window to say in
/// the user's language (NF-19). An input's type says it to serde, which
/// passes on nothing but text: so this reads back what the types above and
/// serde's own derive say, and no other message.
pub(crate) fn why(problem: &str) -> Option<Why> {
    // A single word that is typed for a quantity can only be a name.
    let no_parameter = |name: &str| Why::NoParameter {
        name: name.to_string(),
    };
    if let Some(rest) = problem.strip_prefix("invalid type: string \"") {
        let (name, rest) = rest.split_once('"')?;
        let quantity = rest.starts_with(", expected a number, or {\"expr\"");
        return quantity.then(|| no_parameter(name));
    }
    // As the depth of a hole or a cut says it.
    if problem.starts_with("expected \"through\", a number, or an expression as ") {
        let (_, name) = problem.rsplit_once(", not ")?;
        return Some(no_parameter(name.trim_matches('"')));
    }
    if problem.starts_with('"') && problem.contains("\" is no profile: ") {
        return Some(Why::NotAProfile);
    }
    if let Some(rest) = problem.strip_prefix("unknown variant `") {
        let (_, expected) = rest.split_once("`, expected ")?;
        let choices = expected.split('`').skip(1).step_by(2);
        return Some(Why::NotAChoice {
            choices: choices.map(str::to_string).collect(),
        });
    }
    let (value, rest) = problem.split_once(' ')?;
    let value = value.to_string();
    match rest {
        "mm must be above 0" => Some(Why::NotAboveZero { value }),
        "degrees must be above 0 and at most 360" => Some(Why::NotATurn { value }),
        "is not a count: a whole number of 1 or more" => Some(Why::NotACount { value }),
        "is not a number of sides: a whole number from 3 to 100" => Some(Why::NotSides {
            least: 3,
            most: 100,
        }),
        _ => None,
    }
}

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
            "description": "A face name or alias.",
            "type": "string",
            "pattern": "^[a-z][a-z0-9_]*((\\[[a-z0-9_]+\\])?[./]\\S+)?$"
        })
    }
}

/// How many faces the name must stand for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Expect {
    /// Exactly one, or the call fails.
    One,
    /// All of them.
    All,
}

/// A face, by name (F-106).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    deny_unknown_fields,
    expecting = "an object with a face's name, such as {\"face\": \"base.end\"}"
)]
#[schemars(rename = "face_ref")]
pub struct FaceRef {
    pub face: FaceName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<Expect>,
}

// One of the three base planes: its values say it, so a schema does not.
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

// A turn of a sketch's plane about a line in it: the field that takes it says
// what it is for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Tilt {
    pub about: BaseAxis,
    /// Right-handed: XY about Y leans toward +X.
    pub angle_deg: Angle,
    /// Where it crosses the plane's other axis. Default 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hinge_mm: Option<Length>,
}

// A base plane a sketch lies on. Its fields say it, as those of a plane_ref.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct SketchPlane {
    pub plane: BasePlane,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_mm: Option<Length>,
    /// Turns the plane about an axis in it, as a door on its hinge: each
    /// section of a bend.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tilt: Option<Tilt>,
}

/// The plane of a sketch: a base plane with an optional offset, which may be
/// tilted, or a planar face.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum SketchOn {
    Plane(SketchPlane),
    Face(FaceRef),
}

/// A sketch's plane as written, before its form is chosen.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSketchOn {
    plane: Option<BasePlane>,
    offset_mm: Option<Length>,
    tilt: Option<Tilt>,
    face: Option<FaceName>,
    expect: Option<Expect>,
}

impl<'de> Deserialize<'de> for SketchOn {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawSketchOn::deserialize(deserializer)?;
        match (raw.plane, raw.face) {
            (Some(plane), None) if raw.expect.is_none() => Ok(Self::Plane(SketchPlane {
                plane,
                offset_mm: raw.offset_mm,
                tilt: raw.tilt,
            })),
            (None, Some(face)) if raw.offset_mm.is_none() && raw.tilt.is_none() => {
                Ok(Self::Face(FaceRef {
                    face,
                    expect: raw.expect,
                }))
            }
            _ => Err(de::Error::custom(
                "a sketch's plane is {\"plane\": \"XY\" | \"XZ\" | \"YZ\", \"offset_mm\"?, \"tilt\"?} \
                 or {\"face\": \"<face name>\", \"expect\"?}",
            )),
        }
    }
}

impl JsonSchema for SketchOn {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        "sketch_on".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let plane = generator.subschema_for::<SketchPlane>();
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
    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, T> {
        self.0.iter_mut()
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

/// An edge, with an id that names the faces made on it (Appendix B, 5.1).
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

// No doc comment: X, Y and Z say it all, and every schema would repeat it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(inline)]
pub enum BaseAxis {
    X,
    Y,
    Z,
}

/// True for `sketch.line`, a sketch id and a line id, and for
/// `sketch.shape.side`, a straight side of a shape.
pub fn is_sketch_line(text: &str) -> bool {
    (2..=3).contains(&text.split('.').count()) && text.split('.').all(is_id)
}

/// A line of a sketch, as `sketch.line`, or a straight side of a shape, as
/// `sketch.shape.side`.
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
                "{text:?} is not a sketch line: a sketch id, a dot and a line id, \
                 or a shape id, a dot and its side"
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
        json_schema!({ "type": "string", "pattern": "^[a-z][a-z0-9_]*(\\.[a-z][a-z0-9_]*){1,2}$" })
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roof: Option<Roof>,
}

/// flat: a teardrop cut off level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum RoofShape {
    Teardrop,
    Flat,
}

/// Lets a hole print on its side without support. Its size stays.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Roof {
    pub shape: RoofShape,
    /// The way up as it prints, from the frame's first axis.
    pub toward_deg: Angle,
}

/// Such as a hole centre.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct SketchPoint {
    pub at_mm: Point,
}

/// Its sides are south, east, north and west, as on a map with the length
/// running east; a round corner is south_east.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Rect {
    pub centre_mm: Point,
    /// Along the first axis, turned by angle_deg.
    pub length_mm: PositiveLength,
    pub width_mm: PositiveLength,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius_mm: Option<PositiveLength>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle_deg: Option<Angle>,
}

/// A straight slot with round ends, given in exactly one of two ways.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Slot {
    #[serde(flatten)]
    pub run: SlotRun,
    pub width_mm: PositiveLength,
}

/// Where a slot runs.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum SlotRun {
    /// Around its middle, along the sketch's first axis turned by the angle.
    Around {
        centre_mm: Point,
        between_centres_mm: PositiveLength,
        #[serde(skip_serializing_if = "Option::is_none")]
        angle_deg: Option<Angle>,
    },
    /// From the centre of one round end to that of the other.
    Between { from_mm: Point, to_mm: Point },
}

/// A slot or bar with round ends. Between two things that may move, give its
/// ends' centres, from_mm and to_mm. Sides as a rect's: the round ends are
/// west, at from_mm, and east.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline, transform = one_run)]
struct RawSlot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from_mm: Option<Point>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    to_mm: Option<Point>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    centre_mm: Option<Point>,
    /// How far a screw in it moves, along the first axis turned by angle_deg.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    between_centres_mm: Option<PositiveLength>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    angle_deg: Option<Angle>,
    width_mm: PositiveLength,
}

/// Exactly one way, in the schema as in [`Slot`]'s reading.
fn one_run(schema: &mut Schema) {
    schema.insert(
        "oneOf".into(),
        serde_json::json!([
            { "required": ["from_mm", "to_mm"],
              "properties": { "centre_mm": false, "between_centres_mm": false,
                              "angle_deg": false } },
            { "required": ["centre_mm", "between_centres_mm"],
              "properties": { "from_mm": false, "to_mm": false } }
        ]),
    );
}

impl<'de> Deserialize<'de> for Slot {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawSlot::deserialize(deserializer)?;
        let run = match (
            raw.from_mm,
            raw.to_mm,
            raw.centre_mm,
            raw.between_centres_mm,
        ) {
            (Some(from_mm), Some(to_mm), None, None) if raw.angle_deg.is_none() => {
                SlotRun::Between { from_mm, to_mm }
            }
            (None, None, Some(centre_mm), Some(between_centres_mm)) => SlotRun::Around {
                centre_mm,
                between_centres_mm,
                angle_deg: raw.angle_deg,
            },
            _ => {
                return Err(de::Error::custom(
                    "a slot takes from_mm and to_mm, or centre_mm and between_centres_mm with \
                     angle_deg if it is turned, never both",
                ));
            }
        };
        Ok(Self {
            run,
            width_mm: raw.width_mm,
        })
    }
}

/// A regular polygon, by exactly one of its widths.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Polygon {
    pub centre_mm: Point,
    pub sides: Sides,
    #[serde(flatten)]
    pub across: Across,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle_deg: Option<Angle>,
}

/// The width that sizes a polygon.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum Across {
    /// The diameter of the circle that touches every side.
    #[serde(rename = "across_flats_mm")]
    Flats(PositiveLength),
    /// The diameter of the circle through its corners.
    #[serde(rename = "across_corners_mm")]
    Corners(PositiveLength),
}

/// Regular. Its sides are s1, s2, ... counter-clockwise from its first corner.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline, transform = one_width)]
struct RawPolygon {
    centre_mm: Point,
    sides: Sides,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    across_flats_mm: Option<PositiveLength>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    across_corners_mm: Option<PositiveLength>,
    /// Of its first corner, from the first axis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    angle_deg: Option<Angle>,
}

/// Exactly one width, in the schema as in [`Polygon`]'s reading.
fn one_width(schema: &mut Schema) {
    schema.insert(
        "oneOf".into(),
        serde_json::json!([
            { "required": ["across_flats_mm"] },
            { "required": ["across_corners_mm"] }
        ]),
    );
}

impl<'de> Deserialize<'de> for Polygon {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawPolygon::deserialize(deserializer)?;
        let across = match (raw.across_flats_mm, raw.across_corners_mm) {
            (Some(flats), None) => Across::Flats(flats),
            (None, Some(corners)) => Across::Corners(corners),
            _ => {
                return Err(de::Error::custom(
                    "a polygon takes exactly one of across_flats_mm and across_corners_mm",
                ));
            }
        };
        Ok(Self {
            centre_mm: raw.centre_mm,
            sides: raw.sides,
            across,
            angle_deg: raw.angle_deg,
        })
    }
}

/// Smooth, through points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Spline {
    pub points_mm: List<Point, 2, 100>,
    /// Back to its first point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed: Option<bool>,
    /// The end that carries on the line or arc it meets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smooth: Option<Smooth>,
    /// The way it runs there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_angle_deg: Option<Angle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_angle_deg: Option<Angle>,
}

// No doc comment: the field that takes it says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Smooth {
    Start,
    End,
    Both,
}

/// The number of a NACA four-digit profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Naca(String);

impl Naca {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for Naca {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        match Naca4::of(&text) {
            Ok(_) => Ok(Self(text)),
            Err(why) => Err(de::Error::custom(format!("{text:?} is no profile: {why}"))),
        }
    }
}

impl JsonSchema for Naca {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        "naca".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "pattern": "^[0-9]{4}$" })
    }
}

/// By its NACA number, such as 6412. Its sides are upper, lower and trailing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Wing {
    pub naca: Naca,
    pub leading_edge_mm: Point,
    pub chord_mm: PositiveLength,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle_deg: Option<Angle>,
    /// Upside down, for downforce.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flipped: Option<bool>,
    /// Default: the thinnest that prints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trailing_edge_mm: Option<PositiveLength>,
}

/// Outlines the user brought in from a file: only to edit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Drawing {
    pub centre_mm: Point,
    pub width_mm: PositiveLength,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle_deg: Option<Angle>,
}

/// The geometry of a sketch entity: exactly one of these.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Line(Line),
    Arc(Arc),
    Circle(Circle),
    Point(SketchPoint),
    Rect(Rect),
    Slot(Slot),
    Polygon(Polygon),
    Spline(Spline),
    Wing(Wing),
    Drawing(Drawing),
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
    rect: Option<Rect>,
    slot: Option<Slot>,
    polygon: Option<Polygon>,
    spline: Option<Spline>,
    wing: Option<Wing>,
    drawing: Option<Drawing>,
}

impl<'de> Deserialize<'de> for Entity {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawEntity::deserialize(deserializer)?;
        let shapes = [
            raw.line.map(Shape::Line),
            raw.arc.map(Shape::Arc),
            raw.circle.map(Shape::Circle),
            raw.point.map(Shape::Point),
            raw.rect.map(Shape::Rect),
            raw.slot.map(Shape::Slot),
            raw.polygon.map(Shape::Polygon),
            raw.spline.map(Shape::Spline),
            raw.wing.map(Shape::Wing),
            raw.drawing.map(Shape::Drawing),
        ];
        let mut found = shapes.into_iter().flatten();
        match (found.next(), found.next()) {
            (Some(shape), None) => Ok(Self { id: raw.id, shape }),
            _ => Err(de::Error::custom(
                "an entity has an id and exactly one of line, arc, circle, point, rect, slot, \
                 polygon, spline, wing or drawing",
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
        let rect = generator.subschema_for::<Rect>();
        let slot = generator.subschema_for::<RawSlot>();
        let polygon = generator.subschema_for::<RawPolygon>();
        let spline = generator.subschema_for::<Spline>();
        let wing = generator.subschema_for::<Wing>();
        let drawing = generator.subschema_for::<Drawing>();
        json_schema!({
            "type": "object",
            "required": ["id"],
            "minProperties": 2,
            "maxProperties": 2,
            "additionalProperties": false,
            "properties": {
                "id": id, "line": line, "arc": arc, "circle": circle, "point": point,
                "rect": rect, "slot": slot, "polygon": polygon, "spline": spline, "wing": wing,
                "drawing": drawing
            }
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
            "description": "Why it exists, in one sentence.",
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
    use crate::tools::add_hole::Depth;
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

    /// The window words these reasons, so each type's own text has to read
    /// back (NF-19).
    #[test]
    fn a_refused_number_or_word_says_why_as_data() {
        fn refused<T: for<'de> Deserialize<'de> + std::fmt::Debug>(
            value: serde_json::Value,
        ) -> Option<Why> {
            why(&read::<T>(value).unwrap_err())
        }
        let value = |v: &str| v.to_string();
        assert_eq!(
            refused::<PositiveLength>(json!(-0.5)),
            Some(Why::NotAboveZero {
                value: value("-0.5")
            })
        );
        assert_eq!(
            refused::<PositiveAngle>(json!(361)),
            Some(Why::NotATurn {
                value: value("361")
            })
        );
        assert_eq!(
            refused::<Count>(json!(2.5)),
            Some(Why::NotACount {
                value: value("2.5")
            })
        );
        assert_eq!(
            refused::<Sides>(json!(2)),
            Some(Why::NotSides {
                least: 3,
                most: 100
            })
        );
        assert_eq!(refused::<Naca>(json!("23012")), Some(Why::NotAProfile));
        for word in [
            refused::<Length>(json!("wall")),
            refused::<PositiveLength>(json!("wall")),
        ] {
            assert_eq!(
                word,
                Some(Why::NoParameter {
                    name: value("wall")
                })
            );
        }
        assert_eq!(
            refused::<Operation>(json!("glue")),
            Some(Why::NotAChoice {
                choices: ["new", "add", "cut", "intersect"].map(value).to_vec()
            })
        );
        assert_eq!(
            refused::<Depth>(json!("wall")),
            Some(Why::NoParameter {
                name: value("wall")
            })
        );
        // Everything else keeps the core's own words.
        assert_eq!(refused::<PositiveLength>(json!({"expr": ""})), None);
        assert_eq!(refused::<FaceName>(json!("Top")), None);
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

    /// ACW-269: a small local model wrote the bare name again and again. The
    /// refusal shows its own text as an expression is written.
    #[test]
    fn a_refused_depth_shows_how_an_expression_is_written() {
        for (text, shown) in [
            ("plate_thickness", r#"{"expr":"plate_thickness"}"#),
            ("plate_t / 2", r#"{"expr":"plate_t / 2"}"#),
            ("all the way", r#"{"expr":"plate_t + 2 mm"}"#),
        ] {
            let says = read::<Depth>(json!(text)).unwrap_err();
            assert!(says.contains(shown), "{says}");
        }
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
            err.contains(
                "exactly one of line, arc, circle, point, rect, slot, polygon, spline, wing or \
                 drawing"
            ),
            "{err}"
        );
        let err = read::<Entity>(json!({"id": "c", "ellipse": {}})).unwrap_err();
        assert!(err.contains("unknown field `ellipse`"), "{err}");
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
    fn shapes_take_their_sizes_and_write_themselves_back() {
        for input in [
            json!({"id": "r", "rect": {"centre_mm": [0, 0], "length_mm": 60, "width_mm": 40}}),
            json!({"id": "r", "rect": {"centre_mm": [0, 0], "length_mm": {"expr": "l"},
                   "width_mm": 40, "corner_radius_mm": 5, "angle_deg": -30}}),
            json!({"id": "s", "slot": {"centre_mm": [0, 0], "between_centres_mm": 8,
                   "width_mm": 3.4}}),
            json!({"id": "s", "slot": {"centre_mm": [0, 0], "between_centres_mm": 8,
                   "width_mm": 3.4, "angle_deg": 90}}),
            json!({"id": "s", "slot": {"from_mm": [0, 25], "to_mm": [{"expr": "reach"}, 0],
                   "width_mm": 6}}),
            json!({"id": "p", "polygon": {"centre_mm": [0, 0], "sides": 6,
                   "across_flats_mm": 5.5}}),
            json!({"id": "p", "polygon": {"centre_mm": [0, 0], "sides": {"expr": "n"},
                   "across_corners_mm": 8, "angle_deg": 30}}),
        ] {
            let entity: Entity = serde_json::from_value(input.clone()).unwrap();
            assert_eq!(serde_json::to_value(&entity).unwrap(), input);
        }
        let polygon = |patch: serde_json::Value| {
            let mut polygon = json!({"centre_mm": [0, 0], "sides": 6});
            for (key, value) in patch.as_object().unwrap() {
                polygon[key] = value.clone();
            }
            read::<Entity>(json!({"id": "p", "polygon": polygon})).unwrap_err()
        };
        for patch in [
            json!({}),
            json!({"across_flats_mm": 4, "across_corners_mm": 4}),
        ] {
            let err = polygon(patch);
            assert!(err.contains("exactly one of across_flats_mm"), "{err}");
        }
        for sides in [2, 101] {
            let err = polygon(json!({"across_flats_mm": 4, "sides": sides}));
            assert!(err.contains("from 3 to 100"), "{err}");
        }
        for slot in [
            json!({"width_mm": 6}),
            json!({"from_mm": [0, 0], "width_mm": 6}),
            json!({"centre_mm": [0, 0], "to_mm": [9, 0], "width_mm": 6}),
            json!({"from_mm": [0, 0], "to_mm": [9, 0], "width_mm": 6, "angle_deg": 5}),
            json!({"from_mm": [0, 0], "to_mm": [9, 0], "width_mm": 6, "between_centres_mm": 9}),
        ] {
            let err = read::<Entity>(json!({"id": "s", "slot": slot})).unwrap_err();
            assert!(err.contains("a slot takes from_mm and to_mm, or"), "{err}");
        }
        let err = read::<Entity>(json!({"id": "r", "rect": {"centre_mm": [0, 0],
            "length_mm": 60, "width_mm": 40, "corner_radius_mm": 0}}));
        assert!(err.unwrap_err().contains("must be above 0"));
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
                && is_sketch_line("rail_sketch.plate.south")
                && !is_sketch_line("a.b.")
                && !is_sketch_line("a.b.c.d")
        );
    }

    #[test]
    fn intents_are_one_sentence() {
        assert!(read::<Intent>(json!("Servo rail, right side")).is_ok());
        assert!(read::<Intent>(json!("ok")).is_err());
        assert!(read::<Intent>(json!("x".repeat(301))).is_err());
    }
}

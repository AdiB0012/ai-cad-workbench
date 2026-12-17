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
    check: |n| n >= 1.0 && n.fract() == 0.0 && n <= u32::MAX as f64,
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

impl<'de> Deserialize<'de> for PlaneRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let map = serde_json::Map::deserialize(deserializer)?;
        let value = serde_json::Value::Object(map);
        let has = |key: &str| value.get(key).is_some();
        let result = if has("plane") {
            serde_json::from_value(value).map(Self::Plane)
        } else if has("face") {
            serde_json::from_value(value).map(Self::Face)
        } else {
            return Err(de::Error::custom(
                "a plane is {\"plane\": \"XY\" | \"XZ\" | \"YZ\"} or {\"face\": \"<face name>\"}",
            ));
        };
        result.map_err(de::Error::custom)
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
        assert!(err.contains("a plane is"), "{err}");
        assert!(read::<PlaneRef>(json!({"plane": "XY", "face": "a.b"})).is_err());
    }

    #[test]
    fn intents_are_one_sentence() {
        assert!(read::<Intent>(json!("Servo rail, right side")).is_ok());
        assert!(read::<Intent>(json!("ok")).is_err());
        assert!(read::<Intent>(json!("x".repeat(301))).is_err());
    }
}

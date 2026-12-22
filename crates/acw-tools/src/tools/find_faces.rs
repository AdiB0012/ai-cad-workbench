//! `find_faces@1`: the names of faces that match a description; the agent picks references from them, never by index (F-106).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

/// A face's surface type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Surface {
    Plane,
    Cylinder,
    Cone,
    Sphere,
    Torus,
    Other,
}

/// A face's outward normal, along a base axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(inline)]
pub enum Normal {
    #[serde(rename = "+X")]
    PlusX,
    #[serde(rename = "-X")]
    MinusX,
    #[serde(rename = "+Y")]
    PlusY,
    #[serde(rename = "-Y")]
    MinusY,
    #[serde(rename = "+Z")]
    PlusZ,
    #[serde(rename = "-Z")]
    MinusZ,
}

/// A face role from Appendix B, section 4.3, such as end, side, wall or
/// floor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Role(String);

impl Role {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for Role {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let mut chars = text.chars();
        let ok = chars.next().is_some_and(|c| c.is_ascii_lowercase())
            && chars.all(|c| c.is_ascii_lowercase() || c == '_');
        if ok {
            Ok(Self(text))
        } else {
            Err(serde::de::Error::custom(format!(
                "{text:?} is not a role: lower-case letters and _, such as end or wall"
            )))
        }
    }
}

impl JsonSchema for Role {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "role".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "pattern": "^[a-z][a-z_]*$",
            "description": "A role from Appendix B, section 4.3, such as end, side, wall or floor"
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindFacesInput {
    pub part: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<Surface>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal: Option<Normal>,
    /// Faces near this point of the part, in millimetres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub near_mm: Option<[Length; 3]>,
}

impl Validate for FindFacesInput {}

/// A face that matched.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FoundFace {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<String>>,
    pub surface: String,
    pub area_mm2: f64,
    /// Outward unit normal of a planar face
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_unit: Option<[f64; 3]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FoundFaces {
    pub faces: Vec<FoundFace>,
}

pub struct FindFaces;

impl Tool for FindFaces {
    const SPEC: ToolSpec = ToolSpec {
        name: "find_faces",
        version: 1,
        group: Group::Query,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Names of the faces that match a description: by feature, role, surface type, normal or position. The agent picks references from the answer, never by index (F-106). A standard part's faces are listed only when feature names the add_standard_part feature, or the pattern or mirror that copied it.",
        requirements: &["F-106", "F-110"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
        ],
    };
    type Input = FindFacesInput;
    type Measure = FoundFaces;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "surface": "plane",
                "normal": "+Z"
            }),
            measure: json!({
                "faces": [
                    {
                        "name": "floor.end",
                        "aliases": [
                            "top"
                        ],
                        "surface": "plane",
                        "area_mm2": 22450.0,
                        "normal_unit": [
                            0,
                            0,
                            1
                        ]
                    },
                    {
                        "name": "rail.end",
                        "aliases": [],
                        "surface": "plane",
                        "area_mm2": 400.0,
                        "normal_unit": [
                            0,
                            0,
                            1
                        ]
                    }
                ]
            }),
            warnings: vec![],
        }
    }
}

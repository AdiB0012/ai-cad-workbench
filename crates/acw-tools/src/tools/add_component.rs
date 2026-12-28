//! `add_component@1`: a bought component in a part, to design around
//! (F-404, F-407; Appendix A, 2.31; Appendix B, 4.3). The model names it;
//! every size comes from its spec (AD-04).
//!
//! A component is a reference like a standard part: it stands beside the
//! part's bodies at its real size, and is in no volume, no check and no
//! export.

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, de};
use serde_json::json;

use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::types::{Angle, Id, Intent, Length, PlaneRef, Point, PositiveLength};

/// A component's id in the library, such as `hitec-hs-422`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct ComponentId(String);

impl ComponentId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Words of a-z and 0-9 joined by single hyphens.
fn is_component_id(text: &str) -> bool {
    text.split('-').all(|word| {
        !word.is_empty()
            && word
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    })
}

impl<'de> Deserialize<'de> for ComponentId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        if is_component_id(&text) {
            Ok(Self(text))
        } else {
            Err(de::Error::custom(format!(
                "{text:?} is not a component's id: find_components gives the ids"
            )))
        }
    }
}

impl JsonSchema for ComponentId {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        "component_id".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "description": "An id from find_components"
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddComponentInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    pub component: ComponentId,
    /// Its mounting face lies on it. It stands out of the plane; a boss and
    /// a motor's shaft go in.
    pub on: PlaneRef,
    /// Its middle in the plane's frame. Default: the origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_mm: Option<Point>,
    /// About the plane's normal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_deg: Option<Angle>,
    /// Along the plane's outward normal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_mm: Option<Length>,
    /// Of a shock, eye to eye. Default: the longest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_mm: Option<PositiveLength>,
    /// Its body goes in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverse: Option<bool>,
}

impl Validate for AddComponentInput {}

/// Mounting holes that take the same screw.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MountHoles {
    pub ids: Vec<String>,
    /// The screw, such as M3
    pub thread: String,
    /// A threaded hole: how deep a screw may go into the component
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_mm: Option<f64>,
    /// A plain hole through the component: how wide it is
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diameter_mm: Option<f64>,
}

/// What the project knows of a component that a call put in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ComponentMade {
    pub name: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<MountHoles>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shaft_d_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boss_d_mm: Option<f64>,
    /// How a shock, a ball joint or a drive shaft goes from one end to the
    /// other
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends: Option<String>,
    /// The hex a wheel is turned by, across its flats
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hex_mm: Option<f64>,
    /// The bearings it turns in, one on each side
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bearings: Option<String>,
    /// The room it needs free around it, in its own directions: it stands on
    /// its mounting face, along +Z
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keeps_free: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ComponentMeasure {
    pub name: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<MountHoles>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shaft_d_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boss_d_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hex_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bearings: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keeps_free: Vec<String>,
    /// Names the feature made (Appendix B, 5.1)
    pub faces_made: Vec<String>,
}

pub struct AddComponent;

impl Tool for AddComponent {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_component",
        version: 1,
        group: Group::Component,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Rules, Runs::Worker],
        fit_critical: false,
        summary: "A bought component at its real size, to design around (F-404, F-407). It is a reference: in no volume, check or export, and it cuts nothing. add_hole at its feature drills its mounting holes.",
        requirements: &["F-404", "F-407", "F-402"],
        errors: &FEATURE_ERRORS,
    };
    type Input = AddComponentInput;
    type Measure = ComponentMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "motor_mount",
                "id": "motor",
                "intent": "The motor this mount holds",
                "component": "hobbywing-quicrun-3652sl-g2",
                "on": { "face": "plate.end" },
                "at_mm": [0, 25],
                "turn_deg": 30
            }),
            measure: json!({
                "name": "Hobbywing QuicRun 3652SL G2 4000KV",
                "body": "36 mm round, 52 mm long",
                "holes": [{
                    "ids": ["m1", "m2", "m3", "m4", "m5", "m6"], "thread": "M3", "depth_mm": 5.5
                }],
                "shaft_d_mm": 3.175,
                "faces_made": [
                    "motor.face[shaft]", "motor.outer", "motor.seat", "motor.side[shaft.flat]",
                    "motor.side[shaft]", "motor.top", "motor[m1].floor", "motor[m1].wall",
                    "motor[m2].floor", "motor[m2].wall", "motor[m3].floor", "motor[m3].wall",
                    "motor[m4].floor", "motor[m4].wall", "motor[m5].floor", "motor[m5].wall",
                    "motor[m6].floor", "motor[m6].wall"
                ]
            }),
            warnings: vec![json!({
                "code": "COMPONENT_UNMEASURED", "part": "motor_mount", "feature": "motor"
            })],
        }
    }
}

//! `add_ready_part@1`: a ready-made part to start from, such as a servo
//! mount or a wheel (ACW-150; Appendix A, 2.37). One call makes the whole
//! part from the app's own tools, so one undo takes it back, and what it
//! makes is a part like any other: every feature and every size of it can be
//! changed.
//!
//! The model names the ready-made part and answers its short form. The app
//! works out every other number: a component's sizes come from the library
//! and a fit from the fit table (AD-04).

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::types::{DisplayName, Id, Length, Value};

pub struct AddReadyPart;

// A value of the form: a word, such as M3 or a component's id, or a length.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
#[schemars(inline)]
pub enum ReadyValue {
    Word(String),
    #[schemars(with = "Length")]
    Quantity(#[serde(deserialize_with = "quantity")] Value),
}

fn quantity<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Value, D::Error> {
    deserializer.deserialize_any(crate::types::ValueVisitor)
}

// The language of the reasons the part's features and sizes keep.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Language {
    #[default]
    En,
    De,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddReadyPartInput {
    /// Its id in find_ready_parts.
    pub ready_part: Id,
    /// The new part's id. A length field becomes the parameter part_field.
    pub part: Id,
    /// What the user calls it, where its id does not say so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<DisplayName>,
    /// Answers by field; one left out keeps its default.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, ReadyValue>,
    /// Of the reasons it writes: the user's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<Language>,
}

impl Validate for AddReadyPartInput {}

// One part the call made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct MadePart {
    pub part: String,
    pub features: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadyPartMeasure {
    pub parts: Vec<MadePart>,
    /// What each field of the form came to.
    pub values: BTreeMap<String, String>,
    /// The parameters it made, with their values.
    pub parameters: BTreeMap<String, String>,
    /// Fields whose size the component library does not know, so the
    /// default was taken: the user has to measure them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub measure_first: Vec<String>,
}

impl Tool for AddReadyPart {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_ready_part",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Rules, Runs::Worker],
        fit_critical: true,
        summary: "A whole part from one of the app's ready-made ones (F-100), with parameters, to change as any other.",
        requirements: &["F-100", "F-101", "F-102", "F-404", "F-503"],
        errors: &FEATURE_ERRORS,
    };
    type Input = AddReadyPartInput;
    type Measure = ReadyPartMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "ready_part": "bearing_block",
                "part": "rear_axle_block",
                "values": { "bearing": "625", "axis_h": 20 }
            }),
            measure: json!({
                "parts": [{
                    "part": "rear_axle_block",
                    "features": ["block_outline", "block", "foot_outline", "foot", "seat", "screws"]
                }],
                "values": {
                    "bearing": "625", "screw": "M3", "axis_h": "20 mm", "wall": "3 mm"
                },
                "parameters": {
                    "rear_axle_block_axis_h": "20 mm",
                    "rear_axle_block_wall": "3 mm"
                }
            }),
            warnings: vec![json!({
                "code": "FIT_UNCALIBRATED",
                "part": "rear_axle_block",
                "feature": "seat"
            })],
        }
    }
}

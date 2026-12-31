//! `find_ready_parts@1`: the ready-made parts and what each asks (ACW-150;
//! Appendix A, 2.38). The model reads here which fields a part takes and
//! what they may be, so it never guesses a value the form refuses. The
//! window reads its form here too, with the values typed so far: what a
//! field may be can depend on the others.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_ready_part::{MadePart, ReadyValue};
use crate::types::Id;

pub struct FindReadyParts;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindReadyPartsInput {
    /// Left out, all are listed without their fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ready_part: Option<Id>,
    /// Answers so far, by field: a range can follow them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, ReadyValue>,
}

impl Validate for FindReadyPartsInput {}

// One field of a ready-made part's form.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct ReadyField {
    pub id: String,
    pub about: String,
    /// What it holds now: its default, unless `values` answers it.
    pub value: String,
    /// The same as a number, for a length.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_mm: Option<f64>,
    /// And for an angle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_deg: Option<f64>,
    /// The words it takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// The least and the most of a length.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range_mm: Option<[f64; 2]>,
    /// And of an angle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range_deg: Option<[f64; 2]>,
    /// A sensible step within the range.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_deg: Option<f64>,
    /// The component library, another part or a steering gives it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub known: bool,
    /// The app cannot know it: ask the user to measure.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub measure_first: bool,
}

// A bought component that a ready-made part holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct ReadyComponent {
    pub component: String,
    /// Where it lies from the part's origin, with the values so far.
    pub at_mm: [f64; 3],
    pub turn_deg: [f64; 3],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct ReadyPart {
    pub id: String,
    pub about: String,
    /// For a part that brings the component it is made for along: that no
    /// other one goes beside it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub brings: Vec<ReadyComponent>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<ReadyField>,
    /// The parts and features it makes, as a part with this id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub makes: Vec<MadePart>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadyPartList {
    pub ready_parts: Vec<ReadyPart>,
}

impl Tool for FindReadyParts {
    const SPEC: ToolSpec = ToolSpec {
        name: "find_ready_parts",
        version: 1,
        group: Group::Query,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "Ready-made parts (F-100): motor or servo mount, bearing block, wheel, tyre, wishbone, uprights, rocker, differential housing, battery tray, electronics box, body post. Look here before you plan one, and name it in the plan. With ready_part, its fields: ask only for measure_first.",
        requirements: &["F-100"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = FindReadyPartsInput;
    type Measure = ReadyPartList;

    fn example() -> Example {
        Example {
            input: json!({ "ready_part": "bearing_block" }),
            measure: json!({
                "ready_parts": [{
                    "id": "bearing_block",
                    "about": "Holds a ball bearing upright over a plate, with two screws beside it",
                    "fields": [
                        {
                            "id": "bearing",
                            "about": "The ball bearing it holds",
                            "value": "625",
                            "options": ["625", "608"]
                        },
                        {
                            "id": "wall",
                            "about": "The wall round the bearing",
                            "value": "3 mm",
                            "value_mm": 3.0,
                            "range_mm": [2.4, 8.0],
                            "step_mm": 0.2
                        }
                    ],
                    "makes": [{
                        "part": "bearing_block",
                        "features": ["block_outline", "block", "foot_outline", "foot", "seat", "screws"]
                    }]
                }]
            }),
            warnings: vec![],
        }
    }
}

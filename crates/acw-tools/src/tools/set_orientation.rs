//! `set_orientation@1`: how a part lies on the plate when it prints (F-506).

use schemars::{JsonSchema, Schema};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::types::*;

/// The direction of the model that points up when the part prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(inline)]
pub enum Upward {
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

impl From<Upward> for acw_rules::orientation::Up {
    fn from(up: Upward) -> Self {
        match up {
            Upward::PlusX => Self::PlusX,
            Upward::MinusX => Self::MinusX,
            Upward::PlusY => Self::PlusY,
            Upward::MinusY => Self::MinusY,
            Upward::PlusZ => Self::PlusZ,
            Upward::MinusZ => Self::MinusZ,
        }
    }
}

/// The axis of the model a part is mainly loaded along.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(inline)]
pub enum MainLoad {
    X,
    Y,
    Z,
    /// The part's own shape says it: its long side.
    #[serde(rename = "auto")]
    Auto,
}

impl From<MainLoad> for Option<acw_rules::orientation::Axis> {
    fn from(load: MainLoad) -> Self {
        use acw_rules::orientation::Axis;
        match load {
            MainLoad::X => Some(Axis::X),
            MainLoad::Y => Some(Axis::Y),
            MainLoad::Z => Some(Axis::Z),
            MainLoad::Auto => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform = orientation_rules)]
pub struct SetOrientationInput {
    pub part: Id,
    /// The flat face to lay on the plate. Nothing of the part may reach
    /// past it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<FaceName>,
    /// Instead of a face: the direction of the model to point up. +Z is
    /// the part as modeled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up: Option<Upward>,
    /// The axis of the model the part is mainly loaded along, for the
    /// scores of score_orientations and the check of sharp corners. auto,
    /// as at the start: the longer a side of the part, the more load along
    /// it, and no corner check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<MainLoad>,
}

/// The rules across fields, in the schema as in [`Validate`].
fn orientation_rules(schema: &mut Schema) {
    // The part, and at least one thing to change.
    schema.insert("minProperties".into(), json!(2));
    schema.insert(
        "allOf".into(),
        json!([{
            "if": { "required": ["face"] },
            "then": { "not": { "required": ["up"] } }
        }]),
    );
}

impl Validate for SetOrientationInput {
    fn validate(&self) -> Result<(), Problem> {
        match (&self.face, self.up, self.load) {
            (Some(_), Some(_), _) => Err(Problem::new(
                "up",
                "a part lies on a face or with a direction up, not both",
            )),
            (None, None, None) => Err(Problem::new(
                "face",
                "name the face to lay on the plate, the direction to point up, or the main load",
            )),
            _ => Ok(()),
        }
    }
}

/// What `set_orientation@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OrientationMeasure {
    /// The face that lies on the plate, or the direction of the model that
    /// points up: +Z is as modeled.
    pub lies: String,
    /// The same before the call.
    pub was: String,
    /// The axis named as the main load; none while the part's shape says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<String>,
}

pub struct SetOrientation;

impl Tool for SetOrientation {
    const SPEC: ToolSpec = ToolSpec {
        name: "set_orientation",
        version: 1,
        group: Group::Manufacturing,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Lay a part on the plate for printing: on a flat face, or with a direction of the model up (F-506). It turns the finished part, not the model: the print checks, the fit in the printer and export_slicer_3mf use it. score_orientations says which way is best.",
        requirements: &["F-506"],
        errors: &FEATURE_ERRORS,
    };
    type Input = SetOrientationInput;
    type Measure = OrientationMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "front_wing",
                "face": "wing.end"
            }),
            measure: json!({
                "lies": "wing.end",
                "was": "+Z"
            }),
            warnings: vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_direction_is_the_rules_engine_s_own() {
        for up in acw_rules::orientation::Up::ALL {
            let ours: Upward = serde_json::from_value(json!(up.name())).unwrap();
            assert_eq!(acw_rules::orientation::Up::from(ours), up);
        }
    }
}

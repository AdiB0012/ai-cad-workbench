//! `set_scale@1`: how large the project is beside the real thing, and what
//! follows that (F-103).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::ParameterUnit;
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::types::Id;

/// What `one_to` may be: 100:1 to 1:1000.
pub const ONE_TO: std::ops::RangeInclusive<f64> = 0.01..=1000.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetScaleInput {
    /// 7 for 1:7.
    #[schemars(range(min = 0.01, max = 1000.0))]
    pub one_to: f64,
    /// Parameters with a plain length to follow it from now on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub follow: Vec<Id>,
}

impl Validate for SetScaleInput {
    fn validate(&self) -> Result<(), Problem> {
        if ONE_TO.contains(&self.one_to) {
            Ok(())
        } else {
            Err(Problem::new("one_to", "a project is 100:1 to 1:1000"))
        }
    }
}

/// A parameter that a new scale changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScaledParameter {
    pub name: String,
    pub was: f64,
    pub now: f64,
    pub unit: ParameterUnit,
}

/// What `set_scale@1` reports: what the scale makes larger or smaller. A list
/// without anything in it is left out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScaleMeasure {
    pub one_to: f64,
    pub was_one_to: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<ScaledParameter>,
    /// The features that change, as `part/feature`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub used_by: Vec<String>,
    /// The elements of the skeleton that change (F-117). The parts they move
    /// are in the result's `moves`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub elements: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interfaces: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub places: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joints: Vec<String>,
    /// The files and images that are as large as the real thing.
    pub import_count: usize,
    pub blueprint_count: usize,
    /// The vehicle's own measures that stay as they are, since they hold a
    /// plain length (F-411). `follow` takes them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stays: Vec<String>,
}

pub struct SetScale;

impl Tool for SetScale {
    const SPEC: ToolSpec = ToolSpec {
        name: "set_scale",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Set the project's scale (F-103). Expressions know it as `scale`: a size of the real thing is `3400 mm / scale`. No wall, hole or bought part uses it.",
        requirements: &["F-103", "F-411"],
        errors: &FEATURE_ERRORS,
    };
    type Input = SetScaleInput;
    type Measure = ScaleMeasure;

    fn example() -> Example {
        Example {
            input: json!({ "one_to": 8, "follow": ["wheelbase"] }),
            measure: json!({
                "one_to": 8.0,
                "was_one_to": 7.0,
                "parameters": [
                    { "name": "wheelbase", "was": 486.0, "now": 425.25, "unit": "mm" }
                ],
                "elements": ["front_axle", "rear_axle"],
                "import_count": 1,
                "blueprint_count": 2,
                "stays": ["front_track", "rear_track"]
            }),
            warnings: vec![],
        }
    }
}

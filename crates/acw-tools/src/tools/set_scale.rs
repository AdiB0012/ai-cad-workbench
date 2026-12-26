//! `set_scale@1`: how large the project is beside the real thing (F-103).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;

/// What `one_to` may be: 100:1 to 1:1000.
pub const ONE_TO: std::ops::RangeInclusive<f64> = 0.01..=1000.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetScaleInput {
    /// 7 for a project of 1:7, and 1 for one as large as the real thing.
    #[schemars(range(min = 0.01, max = 1000.0))]
    pub one_to: f64,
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

/// What `set_scale@1` reports: what the scale makes larger or smaller.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScaleMeasure {
    pub one_to: f64,
    /// The files and images that are as large as the real thing.
    pub import_count: usize,
    pub blueprint_count: usize,
}

pub struct SetScale;

impl Tool for SetScale {
    const SPEC: ToolSpec = ToolSpec {
        name: "set_scale",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        risk: Risk::NeverAi,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "The user sets the project's scale beside the real thing, such as 1:7. It applies to imports and blueprints at full size, never to parameters, fits or bought components.",
        requirements: &["F-103"],
        errors: &FEATURE_ERRORS,
    };
    type Input = SetScaleInput;
    type Measure = ScaleMeasure;

    fn example() -> Example {
        Example {
            input: json!({ "one_to": 7 }),
            measure: json!({ "one_to": 7.0, "import_count": 0, "blueprint_count": 2 }),
            warnings: vec![],
        }
    }
}

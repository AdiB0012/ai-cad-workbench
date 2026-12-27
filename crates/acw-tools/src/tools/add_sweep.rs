//! `add_sweep@1`: sweep a sketch along a path sketch (F-101; Appendix B,
//! 4.3).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddSweepInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    /// The sketch whose closed loops are swept.
    pub profile: Id,
    /// The sketch of open, joined lines, arcs and splines the profile moves along.
    pub path: Id,
    pub operation: Operation,
}

impl Validate for AddSweepInput {
    fn validate(&self) -> Result<(), Problem> {
        if self.path == self.profile {
            return Err(Problem::new(
                "path",
                "the path is another sketch than the profile",
            ));
        }
        Ok(())
    }
}

pub struct AddSweep;

impl Tool for AddSweep {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_sweep",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Sweep a sketch along a path sketch.",
        requirements: &["F-101"],
        errors: &FEATURE_ERRORS,
    };
    type Input = AddSweepInput;
    type Measure = FeatureMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "id": "wire_guide",
                "intent": "A wire guide runs along the left rail",
                "profile": "guide_profile",
                "path": "guide_path",
                "operation": "add"
            }),
            measure: json!({
                "volume_mm3": 62290.0,
                "volume_change_mm3": 440.0,
                "bbox_mm": {
                    "min": [-120.0, -50.0, 0.0],
                    "max": [120.0, 50.0, 11.0],
                    "size": [240.0, 100.0, 11.0]
                },
                "faces_made": ["wire_guide.end", "wire_guide.side[g_ring]", "wire_guide.start"]
            }),
            warnings: vec![],
        }
    }
}

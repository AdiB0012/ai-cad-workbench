//! `get_model_summary@1`: the compact summary the agent works from (F-307).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::Id;

pub struct GetModelSummary;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Detail {
    /// Parts and status.
    Outline,
    /// Feature trees and parameters.
    Features,
    /// Also the inputs of each feature, as set_feature takes them.
    Inputs,
    /// Also every face name.
    Names,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetModelSummaryInput {
    /// Only this part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<Id>,
    // Each of its values says what it gives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<Detail>,
    /// Only the inputs of this feature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<Id>,
}

impl GetModelSummaryInput {
    /// The detail the call asks for: a call that names a feature reads its
    /// inputs.
    pub fn level(&self) -> Detail {
        match (self.detail, &self.feature) {
            (Some(detail), _) => detail,
            (None, Some(_)) => Detail::Inputs,
            (None, None) => Detail::Features,
        }
    }
}

impl Validate for GetModelSummaryInput {
    fn validate(&self) -> Result<(), Problem> {
        if self.feature.is_none() {
            return Ok(());
        }
        if self.part.is_none() {
            return Err(Problem::new("part", "name the part the feature is in"));
        }
        if self.level() != Detail::Inputs {
            return Err(Problem::new(
                "detail",
                "a call that names a feature reads its inputs: leave detail out",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModelSummary {
    /// Each part. `traced` names the lines the user traced on blueprints, each
    /// with its edge and where it runs (F-101). `made_for` is there for a part with a target of its own,
    /// `orientation` for one that was laid on the plate (F-506). `inputs`
    /// holds each feature's type and inputs by its id, at that detail.
    pub parts: Vec<Map<String, Value>>,
    /// What the project's parts are made for: printer, nozzle, material and
    /// plate (F-800). None while the project has no target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_for: Option<String>,
    /// The project's scale (F-103), such as `1:7`, where `scale` is 7 in an
    /// expression. None for a project as large as the real thing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<String>,
    pub parameters: Map<String, Value>,
    /// The project's skeleton (F-117): each element by name, in one line
    /// with its values as written. None while there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skeleton: Option<Map<String, Value>>,
    /// Where the parts stand (F-111): each place by name, in one line. A
    /// part without one is not placed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub places: Option<Map<String, Value>>,
    /// What the parts share where they meet (F-118): each interface by name,
    /// in one line with the parts that take a side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interfaces: Option<Map<String, Value>>,
    /// What moves between the places (F-111): each moving joint by name, in
    /// one line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joints: Option<Map<String, Value>>,
    /// The project plan (F-901): its entries, in their order, and its
    /// questions. An entry whose part is not among `parts` does not exist
    /// yet. `outline` has the entries' ids alone. None while there is no
    /// plan, and in a summary of one part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Map<String, Value>>,
    /// The layout the project started from (F-413): `slots` for bought
    /// components, each with where it stands and the `component` in it or the
    /// one `proposed`, and the `rules` to keep. `outline` has the slots' names
    /// alone. None in a summary of one part, and in a project without a layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<Map<String, Value>>,
    pub warnings: Vec<Map<String, Value>>,
    /// Names the user has selected (F-110)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<Vec<String>>,
}

impl Tool for GetModelSummary {
    const SPEC: ToolSpec = ToolSpec {
        name: "get_model_summary",
        version: 1,
        group: Group::Query,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "The model as it is now (F-307).",
        requirements: &["F-307", "F-103", "F-110", "F-117", "F-413", "F-901"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = GetModelSummaryInput;
    type Measure = ModelSummary;

    fn example() -> Example {
        Example {
            input: json!({ "part": "chassis", "detail": "features" }),
            measure: json!({
                "parts": [{ "part": "chassis", "status": "modeled", "features": ["outline", "floor"] }],
                "made_for": "Bambu Lab P1S · 0.4 mm nozzle · PETG · Bambu Textured PEI Plate",
                "scale": "1:7",
                "parameters": { "floor_t": "3 mm" },
                "skeleton": { "ground": "plane XY" },
                "places": { "chassis": "chassis by floor.start on ground, offset 0 mm, 0 mm, ride_height" },
                "warnings": [],
                "selection": ["floor.end"]
            }),
            warnings: vec![],
        }
    }
}

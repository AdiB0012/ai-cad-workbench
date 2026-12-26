//! `set_decisions@1`: the user's word on what the project remembers (F-212,
//! D-17). What the user adds, edits and removes by hand, and the offer of
//! the assistant they click, all come here: the call gives the whole list as
//! it is to be.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

/// The most characters of a decision and of its reason, and the most
/// decisions, as `decisions.json` takes them.
pub const TEXT: usize = acw_core::decisions::MAX_TEXT_CHARS;
pub const DECISIONS: usize = acw_core::decisions::MAX_DECISIONS;

/// Something decided for the whole project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct DecisionEntry {
    /// What was decided, in one line.
    pub decision: Text<1, TEXT>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<Text<1, TEXT>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetDecisionsInput {
    /// Every decision, oldest first. One that is worded as before keeps its
    /// date, and every other gets the time of the call.
    pub decisions: List<DecisionEntry, 0, DECISIONS>,
}

impl Validate for SetDecisionsInput {}

/// What the project remembers now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecisionsMeasure {
    pub decision_count: usize,
}

pub struct SetDecisions;

impl Tool for SetDecisions {
    const SPEC: ToolSpec = ToolSpec {
        name: "set_decisions",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        // Only the user decides: a model offers with `propose_decision`, and
        // nothing is kept before the click (F-212).
        risk: Risk::NeverAi,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "Sets what the user decided for the whole project. The user's edit, or the offer of the assistant they clicked.",
        requirements: &["F-212", "D-17"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = SetDecisionsInput;
    type Measure = DecisionsMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "decisions": [
                    { "decision": "Always M3 screws in heat inserts", "why": "One key for the whole car" },
                    { "decision": "Everything prints in PLA" }
                ]
            }),
            measure: json!({ "decision_count": 2 }),
            warnings: vec![],
        }
    }
}

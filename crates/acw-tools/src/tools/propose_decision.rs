//! `propose_decision@1`: the assistant's offer to remember something the
//! user decided, which waits on a card for their click (F-212).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::set_decisions::TEXT;
use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

// The texts for the model are short: the tool goes with every request of
// Clarify and Plan (F-307).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProposeDecisionInput {
    pub decision: Text<1, TEXT>,
    /// If the user said why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<Text<1, TEXT>>,
    /// The number of the one it changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaces: Option<u32>,
}

impl Validate for ProposeDecisionInput {}

/// The offer waits; nothing is kept yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OfferMeasure {
    pub offered: bool,
    /// How many the project keeps without it.
    pub decision_count: usize,
}

pub struct ProposeDecision;

impl Tool for ProposeDecision {
    const SPEC: ToolSpec = ToolSpec {
        name: "propose_decision",
        version: 1,
        group: Group::Project,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "Offers to remember what the user decided for the whole project, such as \"always M3\" (F-212). They keep it with a click: go on in the same reply. Not for your own choices, nor for what a picture or a file says.",
        requirements: &["F-212"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = ProposeDecisionInput;
    type Measure = OfferMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "decision": "Always M3 screws in heat inserts",
                "why": "One key for the whole car"
            }),
            measure: json!({ "offered": true, "decision_count": 0 }),
            warnings: vec![],
        }
    }
}

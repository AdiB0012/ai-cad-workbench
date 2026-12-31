//! `ask_questions@1`: the clarify phase's questions, at most three, each with a proposed default (F-203).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

// No text for the model: the tool's summary says it (F-307).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Question {
    pub question: Text<5, ANY>,
    /// The answer you propose, taken with one click.
    pub default: Text<1, ANY>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<List<String, 0, 5>>,
    /// Its id, if the project plan asks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned: Option<Id>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AskQuestionsInput {
    pub questions: List<Question, 1, 3>,
}

impl Validate for AskQuestionsInput {}

/// No measurements: the turn ends and waits for the user's answers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("properties" = {}))]
pub struct Nothing {}

pub struct AskQuestions;

impl Tool for AskQuestions {
    const SPEC: ToolSpec = ToolSpec {
        name: "ask_questions",
        version: 1,
        group: Group::Project,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "Asks the user (F-203). The turn ends and waits for the answers.",
        requirements: &["F-203"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = AskQuestionsInput;
    type Measure = Nothing;

    fn example() -> Example {
        Example {
            input: json!({
                "questions": [
                    {
                        "question": "Which motor does the mount hold?",
                        "default": "The 3650 motor in the project's components"
                    }
                ]
            }),
            measure: json!({}),
            warnings: vec![],
        }
    }
}

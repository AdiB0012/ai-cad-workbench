//! `propose_project_plan@1`: the assistant's proposal for the project plan,
//! which waits on a card for the user (F-901, UC-10).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::set_project_plan::{ITEMS, ProjectPlanMeasure, QUESTIONS, TEXT};
use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

// The texts for the model are short: the tool goes with every request of
// Clarify and Plan (F-307).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct ProposedItem {
    /// The id to build the part with.
    pub id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<DisplayName>,
    /// No part, but something to do, such as a test print.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<bool>,
    /// Entries that come first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<List<Id, 0, ITEMS>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<Text<1, TEXT>>,
    /// Puts it behind this entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<Id>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct ProposedQuestion {
    pub id: Id,
    pub question: Text<1, TEXT>,
    /// The answer you propose.
    pub proposal: Text<1, TEXT>,
    /// Entries that wait for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocks: Option<List<Id, 0, ITEMS>>,
    /// The user's answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<Text<1, TEXT>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProposeProjectPlanInput {
    /// In the order to work in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<List<ProposedItem, 0, ITEMS>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub questions: Option<List<ProposedQuestion, 0, QUESTIONS>>,
    /// Entries to drop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remove: Option<List<Id, 0, ITEMS>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remove_questions: Option<List<Id, 0, QUESTIONS>>,
}

impl Validate for ProposeProjectPlanInput {
    fn validate(&self) -> Result<(), Problem> {
        let nothing = self.items.as_ref().is_none_or(List::is_empty)
            && self.questions.as_ref().is_none_or(List::is_empty)
            && self.remove.as_ref().is_none_or(List::is_empty)
            && self.remove_questions.as_ref().is_none_or(List::is_empty);
        if nothing {
            return Err(Problem::new(
                "items",
                "a proposal names at least one entry or question",
            ));
        }
        Ok(())
    }
}

pub struct ProposeProjectPlan;

impl Tool for ProposeProjectPlan {
    const SPEC: ToolSpec = ToolSpec {
        name: "propose_project_plan",
        version: 1,
        group: Group::Project,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "Proposes the plan of a whole project (F-901), or a change to it: what you leave out stays as it is. Give the parts to print and the tasks, and each open point as a question with your answer. The turn ends and waits for the user.",
        requirements: &["F-901", "UC-10"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = ProposeProjectPlanInput;
    type Measure = ProjectPlanMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "items": [
                    { "id": "chassis_floor", "note": "Two pieces: longer than the printer" },
                    { "id": "motor_mount", "needs": ["chassis_floor"] }
                ],
                "questions": [{
                    "id": "motor",
                    "question": "Which motor drives the rear axle?",
                    "proposal": "A 3650 brushless motor",
                    "blocks": ["motor_mount"]
                }]
            }),
            measure: json!({ "part_count": 2, "task_count": 0, "open_question_count": 1 }),
            warnings: vec![],
        }
    }
}

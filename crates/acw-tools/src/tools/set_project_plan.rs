//! `set_project_plan@1`: the user's word on the project plan (F-901, D-16).
//! What the user edits by hand, and the plan card they accept, both come
//! here: the call gives the whole plan as it is to be.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

/// The most characters of a note, a question or an answer, as `plan.json`
/// takes them.
pub const TEXT: usize = acw_core::project_plan::MAX_TEXT_CHARS;
/// The most entries and questions of a plan.
pub const ITEMS: usize = acw_core::project_plan::MAX_ITEMS;
pub const QUESTIONS: usize = acw_core::project_plan::MAX_QUESTIONS;

/// A part to build, or a task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct PlanItem {
    /// The id of the part, also while it does not exist yet. A task has one
    /// of its own.
    pub id: Id,
    /// Left out: the id's words. A part that exists has its own name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<DisplayName>,
    /// It is a task, such as a test print, and not a part.
    #[serde(default, skip_serializing_if = "is_false")]
    pub task: bool,
    /// The entries it needs first.
    #[serde(default, skip_serializing_if = "none_listed")]
    pub needs: Option<List<Id, 0, ITEMS>>,
    /// What to know when it is built.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<Text<1, TEXT>>,
    /// The task is done. A part's status comes from the model instead.
    #[serde(default, skip_serializing_if = "is_false")]
    pub done: bool,
}

/// An open question of the build, with the answer proposed for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct PlanQuestion {
    pub id: Id,
    pub question: Text<1, TEXT>,
    pub proposal: Text<1, TEXT>,
    /// The entries that wait for the answer.
    #[serde(default, skip_serializing_if = "none_listed")]
    pub blocks: Option<List<Id, 0, ITEMS>>,
    /// The user's answer. Left out: the question is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<Text<1, TEXT>>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn none_listed(list: &Option<List<Id, 0, ITEMS>>) -> bool {
    list.as_ref().is_none_or(List::is_empty)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetProjectPlanInput {
    /// Every entry, in the order to work in.
    pub items: List<PlanItem, 0, ITEMS>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub questions: Option<List<PlanQuestion, 0, QUESTIONS>>,
}

impl Validate for SetProjectPlanInput {}

/// What a project plan holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectPlanMeasure {
    pub part_count: usize,
    pub task_count: usize,
    pub open_question_count: usize,
}

pub struct SetProjectPlan;

impl Tool for SetProjectPlan {
    const SPEC: ToolSpec = ToolSpec {
        name: "set_project_plan",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        // The plan is the user's: a model proposes one with
        // `propose_project_plan`, and nothing changes until the user accepts
        // it (F-901).
        risk: Risk::NeverAi,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "Sets the project plan: parts, tasks, their order and open questions. The user's edit, or the plan card they accepted.",
        requirements: &["F-901", "D-16"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = SetProjectPlanInput;
    type Measure = ProjectPlanMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "items": [
                    { "id": "fit_coupon", "name": "Print the fit coupon", "task": true, "done": true },
                    { "id": "chassis_floor", "note": "Two pieces: longer than the printer" },
                    { "id": "motor_mount", "needs": ["chassis_floor", "fit_coupon"] }
                ],
                "questions": [{
                    "id": "motor",
                    "question": "Which motor drives the rear axle?",
                    "proposal": "A 3650 brushless motor",
                    "blocks": ["motor_mount"]
                }]
            }),
            measure: json!({ "part_count": 2, "task_count": 1, "open_question_count": 1 }),
            warnings: vec![],
        }
    }
}

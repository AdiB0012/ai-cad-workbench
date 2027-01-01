//! The project plan as the window shows it (F-901, F-906): each entry with
//! what it is called and where it stands, the open questions, and what to
//! work on next.
//!
//! The rules are in [`acw_core::project_plan`]. A part's status is the one
//! the project tree shows (F-900), read for every patch and never kept in
//! the plan (AD-14).

use acw_core::display;
use acw_core::lifecycle::Status;
use acw_core::project_plan::{self as rules, PartAt, ProjectPlan, Standing};
use serde::Serialize;
use serde_json::{Value, json};

use crate::workbench::PartView;

/// The plan slice. Empty while the project has no plan.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ProjectPlanView {
    /// The entries, in the order to work in.
    pub items: Vec<ItemView>,
    pub questions: Vec<QuestionView>,
    /// The entries to work on now, the first one first: nothing blocks
    /// them, and they are not finished. Empty when all is done, or when
    /// what is left waits for an answer or for the app.
    pub next: Vec<String>,
    /// The parts of the project that the plan does not name, in the
    /// model's order.
    pub unplanned: Vec<String>,
}

/// An entry of the plan: a part, there or not, or a task.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ItemView {
    pub id: String,
    /// What it is called: a part of the project by its own name (D-03).
    pub name: String,
    /// The name the plan holds, as `set_project_plan` takes it back.
    pub planned_name: Option<String>,
    pub task: bool,
    pub needs: Vec<String>,
    pub note: Option<String>,
    /// The user ticked the task off.
    pub done: bool,
    /// The part's status, Planned while it does not exist. `None` for a
    /// task.
    pub status: Option<Status>,
    /// The part exists in the project.
    pub exists: bool,
    /// Nothing is left to do.
    pub finished: bool,
    /// The entries it waits for.
    pub waits_for: Vec<String>,
    /// The open questions it waits for.
    pub asks: Vec<String>,
}

/// A question of the plan, open while it has no answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QuestionView {
    pub id: String,
    pub question: String,
    pub proposal: String,
    pub blocks: Vec<String>,
    pub answer: Option<String>,
}

/// The slice for `plan`, with the project's `parts` as the window shows
/// them.
pub fn view(plan: &ProjectPlan, parts: &[PartView]) -> ProjectPlanView {
    let part = |id: &str| parts.iter().find(|part| part.id == id);
    let standing = rules::standing(plan, |id| {
        part(id).map(|part| PartAt {
            status: part.lifecycle.status,
            busy: part.lifecycle.is_busy(),
            to_try_on: part.prints.iter().any(|p| p.asks && !p.outdated),
            bought: part.not_printed,
        })
    });
    ProjectPlanView {
        next: rules::next(&standing)
            .into_iter()
            .map(str::to_string)
            .collect(),
        items: standing
            .iter()
            .map(|at| item(at, part(&at.item.id)))
            .collect(),
        questions: plan
            .questions
            .iter()
            .map(|question| QuestionView {
                id: question.id.clone(),
                question: question.question.clone(),
                proposal: question.proposal.clone(),
                blocks: question.blocks.clone(),
                answer: question.answer.clone(),
            })
            .collect(),
        unplanned: if plan.is_empty() {
            Vec::new()
        } else {
            parts
                .iter()
                .filter(|part| {
                    // A piece belongs to the part that was split (F-803).
                    let bought = part.bought || part.not_printed;
                    let own = part.piece.is_none() && !part.is_reference() && !bought;
                    own && plan.part(&part.id).is_none()
                })
                .map(|part| part.id.clone())
                .collect()
        },
    }
}

fn item(at: &Standing<'_>, part: Option<&PartView>) -> ItemView {
    let item = at.item;
    // A task never names a part, whatever its id is.
    let part = part.filter(|_| !item.task);
    let ids = |list: &[&str]| list.iter().map(|id| id.to_string()).collect();
    ItemView {
        id: item.id.clone(),
        name: match (part, &item.name) {
            (Some(part), _) => part.name.clone(),
            (None, Some(name)) => name.clone(),
            (None, None) => display::from_id(&item.id),
        },
        planned_name: item.name.clone(),
        task: item.task,
        needs: item.needs.clone(),
        note: item.note.clone(),
        done: item.done,
        status: at.part.map(|part| part.status),
        exists: part.is_some(),
        finished: at.finished,
        waits_for: ids(&at.waits_for),
        asks: ids(&at.asks),
    }
}

/// Takes the sentences out of the plan in a model summary: the notes, and
/// what the questions and answers say. The message that starts a turn holds
/// none of them (F-307, NF-12): they are long, and in a project from
/// elsewhere the user did not write them. A tool result has them:
/// `get_model_summary`. A question says whether it is open instead.
pub fn without_texts(plan: &mut Value) {
    let list = |plan: &mut Value, key: &str| match plan.get_mut(key) {
        Some(Value::Array(list)) => std::mem::take(list),
        _ => Vec::new(),
    };
    let mut items = list(plan, "items");
    for item in items.iter_mut().filter_map(Value::as_object_mut) {
        item.remove("note");
    }
    let mut questions = list(plan, "questions");
    for question in questions.iter_mut().filter_map(Value::as_object_mut) {
        question.insert("open".into(), json!(!question.contains_key("answer")));
        question.retain(|key, _| ["id", "blocks", "open"].contains(&key.as_str()));
    }
    *plan = json!({ "items": items });
    if !questions.is_empty() {
        plan["questions"] = json!(questions);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acw_core::lifecycle::{Blocker, Lifecycle, NextStep, Outcome};

    use crate::workbench::FeatureView;

    fn part(id: &str, name: &str, status: Status, blockers: Vec<Blocker>) -> PartView {
        PartView {
            id: id.into(),
            name: name.into(),
            made_for: None,
            weight: None,
            lifecycle: Lifecycle {
                status,
                failures: 0,
                warnings: 0,
                accepted: 0,
                failed: false,
                outdated: false,
                next: NextStep {
                    step: None,
                    blockers,
                },
            },
            aliases: Default::default(),
            features: Default::default(),
            prints: Vec::new(),
            fits_off: Vec::new(),
            bought: false,
            not_printed: false,
            follows: None,
            piece: None,
            printed_as: Vec::new(),
            cuts: Vec::new(),
            cuts_picked: false,
        }
    }

    fn car() -> ProjectPlan {
        serde_json::from_value(json!({
            "items": [
                { "id": "coupon", "name": "Print the coupon", "task": true },
                { "id": "floor", "name": "Old name", "note": "Two pieces" },
                { "id": "motor_mount", "needs": ["floor"] },
                { "id": "wing", "needs": ["motor_mount"] }
            ],
            "questions": [{
                "id": "motor", "question": "Which motor?", "proposal": "A 3650",
                "blocks": ["motor_mount"]
            }]
        }))
        .unwrap()
    }

    #[test]
    fn an_entry_shows_its_part_as_the_project_has_it() {
        let parts = [
            part("floor", "Chassis floor", Status::Checked, vec![]),
            part("fan", "Fan", Status::Modeled, vec![]),
        ];
        let view = view(&car(), &parts);
        let named: Vec<_> = view
            .items
            .iter()
            .map(|item| (item.name.as_str(), item.status, item.exists))
            .collect();
        assert_eq!(
            named,
            [
                ("Print the coupon", None, false),
                ("Chassis floor", Some(Status::Checked), true),
                ("Motor mount", Some(Status::Planned), false),
                ("Wing", Some(Status::Planned), false),
            ]
        );
        assert_eq!(view.items[1].planned_name.as_deref(), Some("Old name"));
        assert_eq!(view.items[2].asks, ["motor"]);
        assert!(view.items[2].waits_for.is_empty());
        assert_eq!(view.items[3].waits_for, ["motor_mount"]);
        assert_eq!(view.next, ["coupon", "floor"]);
        assert_eq!(view.unplanned, ["fan"]);
    }

    #[test]
    fn a_part_the_app_works_on_is_not_the_next_one() {
        let unchecked = || Blocker::Unchecked {
            check: "overhang".into(),
        };
        let next = |blockers| {
            let parts = [part("floor", "Floor", Status::Modeled, blockers)];
            view(&car(), &parts).next
        };
        assert_eq!(next(vec![Blocker::Building, unchecked()]), ["coupon"]);
        assert_eq!(next(vec![unchecked()]), ["coupon"]);
        let finding = Blocker::Finding {
            check: "overhang".into(),
            outcome: Outcome::Warn,
        };
        assert_eq!(next(vec![finding, unchecked()]), ["coupon", "floor"]);
        assert_eq!(next(vec![Blocker::NoTarget]), ["coupon", "floor"]);
    }

    #[test]
    fn a_project_without_a_plan_shows_none() {
        let parts = [part("floor", "Floor", Status::Modeled, vec![])];
        assert_eq!(
            view(&ProjectPlan::default(), &parts),
            ProjectPlanView::default()
        );
    }

    #[test]
    fn the_first_message_of_a_turn_gets_the_plan_without_its_sentences() {
        let mut plan = json!(car());
        plan["questions"][0]["answer"] = json!("A 2845");
        let scale = json!({ "id": "scale", "question": "?", "proposal": "1:7" });
        plan["questions"].as_array_mut().unwrap().push(scale);
        without_texts(&mut plan);
        assert_eq!(
            plan,
            json!({
                "items": [
                    { "id": "coupon", "name": "Print the coupon", "task": true },
                    { "id": "floor", "name": "Old name" },
                    { "id": "motor_mount", "needs": ["floor"] },
                    { "id": "wing", "needs": ["motor_mount"] }
                ],
                "questions": [
                    { "id": "motor", "blocks": ["motor_mount"], "open": false },
                    { "id": "scale", "open": true }
                ]
            })
        );
        // The outline names the entries only.
        let mut outline = json!({ "items": ["coupon", "floor"] });
        without_texts(&mut outline);
        assert_eq!(outline, json!({ "items": ["coupon", "floor"] }));
    }

    #[test]
    fn a_task_with_the_id_of_a_part_is_still_a_task() {
        let plan = serde_json::from_value(json!({
            "items": [{ "id": "floor", "name": "Sand the floor", "task": true, "done": true }]
        }))
        .unwrap();
        let view = view(
            &plan,
            &[part("floor", "Chassis floor", Status::Modeled, vec![])],
        );
        let task = &view.items[0];
        assert_eq!((task.name.as_str(), task.exists), ("Sand the floor", false));
        assert!(task.finished && task.status.is_none());
        assert_eq!(view.unplanned, ["floor"]);
    }

    /// A file to design around is no part of what the user builds (F-704).
    #[test]
    fn a_part_that_only_holds_a_file_is_not_missing_from_the_plan() {
        let mut motor = part("motor", "Motor", Status::Planned, vec![]);
        motor.features = vec![FeatureView {
            id: "file".into(),
            name: "File".into(),
            kind: "import".into(),
            suppressed: false,
            inputs: Value::Null,
            settable: true,
            sizes: Vec::new(),
            worked: Vec::new(),
            intent: None,
            gist: None,
        }]
        .into();
        let fan = part("fan", "Fan", Status::Planned, vec![]);
        assert_eq!(view(&car(), &[motor, fan]).unplanned, ["fan"]);
    }
}

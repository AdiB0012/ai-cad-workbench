//! The two tools of the project plan (F-901; architecture, "Project plan").
//!
//! `propose_project_plan@1` changes nothing: it checks what the assistant
//! proposes against the plan there is, and the proposal waits on a card.
//! `set_project_plan@1` is the user's word: a hand edit, or the card they
//! accepted. It takes the whole plan, so what the user saw is what is kept.
//!
//! A proposal names only what it adds or changes ([`merged`]). So the
//! assistant cannot drop an entry by forgetting it, and never touches what
//! only the user says: that a task is done.
//!
//! The third way into the plan is an answer the user gave to a run: it goes in
//! with the stage that was built with it ([`answer_in`]).

use acw_core::project_plan::{Item, ProjectPlan, Question};
use acw_core::{ChangeSet, ProjectState, display};
use serde::{Deserialize, Serialize};

use crate::envelope::Outcome;
use crate::error::ToolError;
use crate::tools::propose_project_plan::{ProposeProjectPlanInput, ProposedItem, ProposedQuestion};
use crate::tools::set_project_plan::{
    PlanItem, PlanQuestion, ProjectPlanMeasure, SetProjectPlanInput,
};
use crate::types::{Id, List};

/// `set_project_plan@1`.
pub fn set(input: &SetProjectPlanInput) -> Result<Outcome, ToolError> {
    let plan = plan_of(input);
    if let Some(problem) = plan.problem() {
        return Err(ToolError::invalid("items", problem));
    }
    let mut outcome = Outcome::measured(&measure(&plan));
    outcome.change = serde_json::to_value(ChangeSet::default().set_plan(plan)).ok();
    Ok(outcome)
}

/// `propose_project_plan@1`: whether the plan could be kept with it.
pub fn propose(
    input: &ProposeProjectPlanInput,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    // An entry and a question can have the same id, so each has a list of its
    // own to be dropped by.
    let there = model.plan();
    for (n, id) in ids(input.remove.as_ref()).iter().enumerate() {
        if there.item(id).is_none() {
            return Err(ToolError::invalid(
                format!("remove[{n}]"),
                format!("there is no entry {id:?} in the plan; questions go in remove_questions"),
            ));
        }
    }
    for (n, id) in ids(input.remove_questions.as_ref()).iter().enumerate() {
        if !there.questions.iter().any(|question| question.id == *id) {
            return Err(ToolError::invalid(
                format!("remove_questions[{n}]"),
                format!("there is no question {id:?} in the plan"),
            ));
        }
    }
    let plan = merged(there, input);
    for (n, item) in input.items.iter().flat_map(List::iter).enumerate() {
        if let Some(after) = &item.after
            && plan.item(after.as_str()).is_none()
        {
            return Err(ToolError::invalid(
                format!("items[{n}].after"),
                format!("there is no entry {:?} in the plan", after.as_str()),
            ));
        }
    }
    if let Some(problem) = plan.problem() {
        return Err(ToolError::invalid("items", problem));
    }
    if plan == *there {
        return Err(ToolError::invalid(
            "items",
            "the project plan is like this already",
        ));
    }
    Ok(Outcome::measured(&measure(&plan)))
}

fn measure(plan: &ProjectPlan) -> ProjectPlanMeasure {
    let task_count = plan.items.iter().filter(|item| item.task).count();
    ProjectPlanMeasure {
        part_count: plan.items.len() - task_count,
        task_count,
        open_question_count: plan
            .questions
            .iter()
            .filter(|question| question.answer.is_none())
            .count(),
    }
}

fn ids<const MAX: usize>(list: Option<&List<Id, 0, MAX>>) -> Vec<String> {
    list.into_iter()
        .flat_map(List::iter)
        .map(|id| id.as_str().to_string())
        .collect()
}

/// The plan a `set_project_plan` call gives.
pub fn plan_of(input: &SetProjectPlanInput) -> ProjectPlan {
    let item = |item: &PlanItem| Item {
        id: item.id.as_str().into(),
        name: item.name.as_ref().map(|name| name.as_str().into()),
        task: item.task,
        needs: ids(item.needs.as_ref()),
        note: item.note.as_ref().map(|note| note.as_str().into()),
        done: item.done,
    };
    let question = |question: &PlanQuestion| Question {
        id: question.id.as_str().into(),
        question: question.question.as_str().into(),
        proposal: question.proposal.as_str().into(),
        blocks: ids(question.blocks.as_ref()),
        answer: question.answer.as_ref().map(|text| text.as_str().into()),
    };
    ProjectPlan {
        items: input.items.iter().map(item).collect(),
        questions: input
            .questions
            .iter()
            .flat_map(List::iter)
            .map(question)
            .collect(),
    }
}

/// `plan` as it is once the user accepts what `input` proposes. An entry it
/// does not name stays as it is, and of one it names, every field it leaves
/// out. A new entry goes behind the one it names, or else to the end.
///
/// The plan may have changed since the proposal was made: a place that is
/// gone counts as the end, and [`ProjectPlan::problem`] says what else no
/// longer fits.
pub fn merged(plan: &ProjectPlan, input: &ProposeProjectPlanInput) -> ProjectPlan {
    let mut plan = plan.clone();
    let gone = ids(input.remove.as_ref());
    if !gone.is_empty() {
        plan.items.retain(|item| !gone.contains(&item.id));
        plan.prune();
    }
    let gone = ids(input.remove_questions.as_ref());
    plan.questions
        .retain(|question| !gone.contains(&question.id));
    for proposed in input.items.iter().flat_map(List::iter) {
        propose_item(&mut plan.items, proposed);
    }
    place(&mut plan.items, input);
    for proposed in input.questions.iter().flat_map(List::iter) {
        propose_question(&mut plan.questions, proposed);
    }
    plan
}

fn propose_item(items: &mut Vec<Item>, proposed: &ProposedItem) {
    let id = proposed.id.as_str();
    let was = items.iter().position(|item| item.id == id);
    let mut item = was.map(|at| items[at].clone()).unwrap_or_default();
    item.id = id.into();
    if let Some(name) = &proposed.name {
        item.name = Some(name.as_str().into());
    }
    if let Some(task) = proposed.task {
        item.task = task;
        // A part has a status of its own.
        item.done &= task;
    }
    if proposed.needs.is_some() {
        item.needs = ids(proposed.needs.as_ref());
    }
    if let Some(note) = &proposed.note {
        item.note = Some(note.as_str().into());
    }
    match was {
        Some(at) => items[at] = item,
        None => items.push(item),
    }
}

/// Puts each entry `input` gives a place behind the one it names, which the
/// same proposal may add further down. Several behind one entry stand in the
/// order of the call. An entry stays where it is when the one it names is
/// gone, or is itself, or stands behind it.
fn place(items: &mut Vec<Item>, input: &ProposeProjectPlanInput) {
    let named: Vec<(&str, &str)> = input
        .items
        .iter()
        .flat_map(List::iter)
        .filter_map(|item| Some((item.id.as_str(), item.after.as_ref()?.as_str())))
        .filter(|(_, after)| items.iter().any(|item| item.id == *after))
        .collect();
    let behind = |id: &str| named.iter().rev().find(|(it, _)| *it == id).map(|at| at.1);
    // Whether the way from an entry to the one it goes behind, and on from
    // there, comes back to it.
    let circles = |id: &str| {
        let mut at = behind(id);
        for _ in 0..named.len() {
            if at.is_none_or(|at| at == id) {
                break;
            }
            at = at.and_then(behind);
        }
        at == Some(id)
    };
    let moves: Vec<(String, String)> = named
        .iter()
        .filter(|(id, after)| behind(id) == Some(after) && !circles(id))
        .map(|(id, after)| (id.to_string(), after.to_string()))
        .collect();
    let (mut moved, stay): (Vec<Item>, Vec<Item>) = std::mem::take(items)
        .into_iter()
        .partition(|item| moves.iter().any(|(id, _)| *id == item.id));
    // What still has to be written, the next one last.
    let mut waiting: Vec<Item> = stay.into_iter().rev().collect();
    while let Some(item) = waiting.pop() {
        for (id, _) in moves.iter().rev().filter(|(_, after)| *after == item.id) {
            if let Some(at) = moved.iter().position(|item| item.id == *id) {
                waiting.push(moved.remove(at));
            }
        }
        items.push(item);
    }
}

fn propose_question(questions: &mut Vec<Question>, proposed: &ProposedQuestion) {
    let id = proposed.id.as_str();
    let was = questions.iter().position(|question| question.id == id);
    let mut question = was.map(|at| questions[at].clone()).unwrap_or_default();
    // An answer belongs to the question it was given to.
    if question.question != proposed.question.as_str() {
        question.answer = None;
    }
    question.id = id.into();
    question.question = proposed.question.as_str().into();
    question.proposal = proposed.proposal.as_str().into();
    if proposed.blocks.is_some() {
        question.blocks = ids(proposed.blocks.as_ref());
    }
    if let Some(answer) = &proposed.answer {
        question.answer = Some(answer.as_str().into());
    }
    match was {
        Some(at) => questions[at] = question,
        None => questions.push(question),
    }
}

/// The user's answer to a question of the project plan, given to a run (F-215).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanAnswer {
    /// The question's id in the plan.
    pub id: String,
    /// Its words when it was answered: the answer belongs to no others.
    pub question: String,
    pub answer: String,
}

/// Puts the `answers` that each of `steps` was built with into the project
/// plan, in that step's own change (F-901). The steps follow one another from
/// the model `before`.
///
/// A plan changes as a whole, so a later step that changes it for its own
/// reasons would take back what an earlier one answered: it gets those answers
/// too. A question that is gone, or worded anew, stays as it is.
pub(crate) fn answer_in<'a>(
    steps: &mut [(String, ChangeSet)],
    answers: impl Iterator<Item = &'a [PlanAnswer]>,
    before: &ProjectState,
) {
    let mut plan = before.plan().clone();
    let mut given: Vec<&PlanAnswer> = Vec::new();
    for ((_, change), its) in steps.iter_mut().zip(answers) {
        given.extend(its);
        let mut after = change.plan.clone().unwrap_or_else(|| plan.clone());
        for one in &given {
            let mut asked = after.questions.iter_mut();
            if let Some(asked) = asked.find(|q| q.id == one.id && q.question == one.question) {
                asked.answer = Some(one.answer.clone());
            }
        }
        if after != plan {
            change.plan = Some(after.clone());
        }
        plan = after;
    }
}

/// The plan's name for a new part `id` that is given none: the plan said
/// what it is called before it was built. `None` when that is what the id
/// says anyway, or another part has the name by now.
pub fn name_for(model: &ProjectState, id: &str) -> Option<String> {
    let name = model.plan().part(id)?.name.clone()?;
    let says_more = name != display::from_id(id);
    (says_more && display::taken(model, id, &name).is_none()).then_some(name)
}

/// The plan once the part `id` is deleted: its entry stays, Planned again,
/// under the name the part had. `None` when that changes nothing.
pub fn without_part(model: &ProjectState, id: &str) -> Option<ProjectPlan> {
    let called = model.part(id).and_then(display::given);
    let mut plan = model.plan().clone();
    let entry = plan
        .items
        .iter_mut()
        .find(|item| item.id == id && !item.task)?;
    if entry.name == called {
        return None;
    }
    entry.name = called;
    Some(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn plan(value: Value) -> ProjectPlan {
        serde_json::from_value(value).unwrap()
    }

    fn proposal(value: Value) -> ProposeProjectPlanInput {
        serde_json::from_value(value).unwrap()
    }

    fn car() -> ProjectPlan {
        plan(json!({
            "items": [
                {"id": "coupon", "task": true, "done": true},
                {"id": "floor", "note": "3 mm thick"},
                {"id": "wing", "name": "Front wing", "needs": ["floor"]}
            ],
            "questions": [
                {"id": "motor", "question": "Which motor?", "proposal": "A 3650",
                 "blocks": ["wing"], "answer": "The 3652"}
            ]
        }))
    }

    fn order(plan: &ProjectPlan) -> Vec<&str> {
        plan.items.iter().map(|item| item.id.as_str()).collect()
    }

    #[test]
    fn a_proposal_changes_only_what_it_names() {
        let after = merged(
            &car(),
            &proposal(json!({
                "items": [
                    {"id": "wing", "note": "In two halves"},
                    {"id": "motor_mount", "needs": ["floor"], "after": "floor"},
                    {"id": "coupon", "name": "Print the coupon"}
                ],
                "questions": [{"id": "battery", "question": "Which battery?", "proposal": "2S"}]
            })),
        );
        assert_eq!(order(&after), ["coupon", "floor", "motor_mount", "wing"]);
        let wing = after.item("wing").unwrap();
        assert_eq!(wing.name.as_deref(), Some("Front wing"));
        assert_eq!(wing.needs, ["floor"]);
        assert_eq!(wing.note.as_deref(), Some("In two halves"));
        // What the user ticked off and answered stays.
        assert!(after.item("coupon").unwrap().done);
        assert_eq!(after.questions[0].answer.as_deref(), Some("The 3652"));
        assert_eq!(after.questions[1].id, "battery");
        assert_eq!(after.problem(), None);
    }

    #[test]
    fn a_removed_entry_takes_its_references_with_it() {
        let gone = json!({"remove": ["floor"], "remove_questions": ["motor"]});
        let after = merged(&car(), &proposal(gone));
        assert_eq!(order(&after), ["coupon", "wing"]);
        assert!(after.item("wing").unwrap().needs.is_empty());
        assert!(after.questions.is_empty());
    }

    /// A part and the question about it may well have the same id.
    #[test]
    fn a_question_goes_without_the_entry_that_has_its_id() {
        let mut both = car();
        both.questions[0].id = "wing".into();
        let without = |gone: Value| merged(&both, &proposal(gone));
        let after = without(json!({"remove_questions": ["wing"]}));
        assert_eq!(order(&after), ["coupon", "floor", "wing"]);
        assert!(after.questions.is_empty());
        let after = without(json!({"remove": ["wing"]}));
        assert_eq!(order(&after), ["coupon", "floor"]);
        assert_eq!(after.questions.len(), 1);
    }

    #[test]
    fn an_entry_moves_behind_the_one_it_names() {
        let moved = |id: &str, after: &str| {
            let input = proposal(json!({"items": [{"id": id, "after": after}]}));
            merged(&car(), &input)
        };
        assert_eq!(
            order(&moved("coupon", "floor")),
            ["floor", "coupon", "wing"]
        );
        assert_eq!(order(&moved("wing", "coupon")), ["coupon", "wing", "floor"]);
        // Behind itself, or behind one that is gone, it stays.
        assert_eq!(moved("wing", "wing"), car());
        assert_eq!(moved("floor", "gone"), car());
        assert_eq!(order(&moved("new", "gone")).last(), Some(&"new"));
        // Behind one that the same call adds further down, and several
        // behind one in the order of the call.
        let input = json!({"items": [
            {"id": "nose", "after": "deck"}, {"id": "deck", "after": "floor"}, {"id": "halo"},
            {"id": "tail", "after": "deck"}
        ]});
        assert_eq!(
            order(&merged(&car(), &proposal(input))),
            ["coupon", "floor", "deck", "nose", "tail", "wing", "halo"]
        );
        // Two that name each other stay, and nothing gets lost.
        let input = json!({"items": [
            {"id": "wing", "after": "floor"}, {"id": "floor", "after": "wing"},
            {"id": "coupon", "after": "wing"}
        ]});
        assert_eq!(
            order(&merged(&car(), &proposal(input))),
            ["floor", "wing", "coupon"]
        );
    }

    #[test]
    fn a_question_worded_anew_is_open_again() {
        let after = |question: &str, answer: Option<&str>| {
            let mut asked = json!({"id": "motor", "question": question, "proposal": "B"});
            if let Some(answer) = answer {
                asked["answer"] = json!(answer);
            }
            merged(&car(), &proposal(json!({"questions": [asked]}))).questions[0].clone()
        };
        assert_eq!(
            after("Which motor?", None).answer.as_deref(),
            Some("The 3652")
        );
        assert_eq!(after("One motor or two?", None).answer, None);
        assert_eq!(
            after("One motor or two?", Some("One")).answer.as_deref(),
            Some("One")
        );
        assert_eq!(after("One motor or two?", None).blocks, ["wing"]);
    }

    #[test]
    fn an_entry_that_becomes_a_part_is_not_ticked_off() {
        let after = merged(
            &car(),
            &proposal(json!({"items": [{"id": "coupon", "task": false}]})),
        );
        assert!(!after.item("coupon").unwrap().done);
        assert_eq!(after.problem(), None);
    }

    #[test]
    fn a_proposal_that_does_not_fit_the_plan_says_why() {
        let mut model = ProjectState::new();
        model.apply(&ChangeSet::default().set_plan(car())).unwrap();
        let said = |value: Value| propose(&proposal(value), &model).unwrap_err().to_string();
        assert!(said(json!({"items": [{"id": "nose", "needs": ["floo"]}]})).contains("\"floo\""));
        assert!(said(json!({"items": [{"id": "floor", "needs": ["wing"]}]})).contains("circle"));
        assert!(said(json!({"items": [{"id": "nose", "after": "deck"}]})).contains("\"deck\""));
        assert!(said(json!({"items": [{"id": "floor"}]})).contains("already"));
        assert!(said(json!({"remove": ["motor"]})).contains("remove_questions"));
        assert!(said(json!({"remove_questions": ["floor"]})).contains("no question"));
        let good = propose(&proposal(json!({"items": [{"id": "nose"}]})), &model).unwrap();
        assert_eq!(good.change, None);
        assert_eq!(good.measure["part_count"], 3);
        assert_eq!(good.measure["task_count"], 1);
        assert_eq!(good.measure["open_question_count"], 0);
    }

    #[test]
    fn an_answer_stays_when_a_later_step_changes_the_plan_for_its_own_reasons() {
        let mut open = car();
        open.questions[0].answer = None;
        let mut model = ProjectState::new();
        let first = ChangeSet::default().set_plan(open.clone());
        model.apply(&first).unwrap();
        // The second step took the plan as it was before any answer.
        let mut renamed = open.clone();
        renamed.items[1].name = Some("Floor plate".into());
        let step = |change: ChangeSet| (String::new(), change);
        let steps = || {
            [
                step(ChangeSet::default()),
                step(ChangeSet::default().set_plan(renamed.clone())),
                step(ChangeSet::default()),
            ]
        };
        let given = |question: &str| PlanAnswer {
            id: "motor".into(),
            question: question.into(),
            answer: "The 3652".into(),
        };
        let mut all = steps();
        let answers = [given("Which motor?")];
        answer_in(
            &mut all,
            [&answers[..], &[], &answers[..]].into_iter(),
            &model,
        );
        let plans = all.each_ref().map(|(_, change)| change.plan.as_ref());
        let answered = |plan: Option<&ProjectPlan>| plan?.questions[0].answer.clone();
        assert_eq!(answered(plans[0]).as_deref(), Some("The 3652"));
        assert_eq!(plans[0].unwrap().items, open.items);
        assert_eq!(answered(plans[1]).as_deref(), Some("The 3652"));
        assert_eq!(plans[1].unwrap().items, renamed.items);
        // It was answered already, so there is nothing left to change.
        assert_eq!(plans[2], None);

        // The question was worded anew, or is gone.
        for (other, id) in [("One motor or two?", "motor"), ("Which motor?", "battery")] {
            let mut all = steps();
            let answers = [PlanAnswer {
                id: id.into(),
                ..given(other)
            }];
            answer_in(&mut all, [&answers[..]].into_iter(), &model);
            assert_eq!(all, steps());
        }
    }

    #[test]
    fn what_the_user_sets_is_what_the_plan_holds() {
        let input = |plan: &ProjectPlan| -> SetProjectPlanInput {
            serde_json::from_value(serde_json::to_value(plan).unwrap()).unwrap()
        };
        assert_eq!(plan_of(&input(&car())), car());
        let outcome = set(&input(&car())).unwrap();
        let change: ChangeSet = serde_json::from_value(outcome.change.unwrap()).unwrap();
        assert_eq!(change, ChangeSet::default().set_plan(car()));
        let mut wrong = car();
        wrong.items[1].done = true;
        assert!(set(&input(&wrong)).unwrap_err().message.contains("status"));
    }
}

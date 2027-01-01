//! The project plan: what a whole build needs, before it exists (F-901,
//! D-16; architecture, "Project plan").
//!
//! A plan is an ordered list of parts and tasks, what each needs first, and
//! the open questions with the answers proposed for them. An entry for a
//! part has the part's id, so the two belong together as soon as the part
//! exists, whoever makes it, and still do after an undo or once the part is
//! deleted. An entry for a task, such as a test print, has nothing in the
//! model and is ticked off by the user.
//!
//! No status is kept. A part's is its lifecycle status (F-900), and one that
//! does not exist yet is Planned (AD-14). [`standing`] works out where each
//! entry stands and what holds it, and [`next`] what to work on.
//!
//! [`ProjectPlan`] is the plan as `plan.json` holds it. A change of it
//! replaces it whole, so undo brings back exactly the plan before.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::display;
use crate::lifecycle::Status;
use crate::names::{is_identifier, part_id_problem};

/// The schema version of `plan.json` this module reads and writes.
pub const SCHEMA_VERSION: u32 = 1;

/// The most entries a plan has. A car takes about 30.
pub const MAX_ITEMS: usize = 200;

/// The most questions a plan has.
pub const MAX_QUESTIONS: usize = 50;

/// The most characters of a note, a question or an answer.
pub const MAX_TEXT_CHARS: usize = 500;

/// The project plan as `plan.json` holds it, in the order to work in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectPlan {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<Item>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<Question>,
}

/// A part to build, or a task.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// The id of the part it stands for, also before the part exists. A
    /// task has one of its own.
    pub id: String,
    /// What it is called, while the part that has the id does not say.
    /// Without one it is called after its id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// It is a task, not a part.
    #[serde(default, skip_serializing_if = "is_false")]
    pub task: bool,
    /// The entries it needs first, by their ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
    /// What to know when it is built.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The user ticked the task off. A part has a status in its place.
    #[serde(default, skip_serializing_if = "is_false")]
    pub done: bool,
}

/// A question the build has to answer, with the answer proposed for it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    pub id: String,
    pub question: String,
    /// The answer proposed for it.
    pub proposal: String,
    /// The entries that wait for the answer, by their ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<String>,
    /// The user's answer. The question is open without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl ProjectPlan {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.questions.is_empty()
    }

    /// The entry `id`.
    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|item| item.id == id)
    }

    /// The entry of the part `id`: a task with the same id has nothing to do
    /// with it.
    pub fn part(&self, id: &str) -> Option<&Item> {
        self.item(id).filter(|item| !item.task)
    }

    /// Drops every reference to an entry the plan does not have, as after
    /// one was removed.
    pub fn prune(&mut self) {
        let ids: BTreeSet<String> = self.items.iter().map(|item| item.id.clone()).collect();
        for item in &mut self.items {
            item.needs.retain(|id| ids.contains(id));
        }
        for question in &mut self.questions {
            question.blocks.retain(|id| ids.contains(id));
        }
    }

    /// What is wrong with the plan, in a sentence, or `None` when it can be
    /// kept.
    pub fn problem(&self) -> Option<String> {
        if self.items.len() > MAX_ITEMS {
            return Some(format!(
                "it has {} entries, and at most {MAX_ITEMS} fit",
                self.items.len()
            ));
        }
        if self.questions.len() > MAX_QUESTIONS {
            return Some(format!(
                "it has {} questions, and at most {MAX_QUESTIONS} fit",
                self.questions.len()
            ));
        }
        let mut ids = BTreeSet::new();
        for item in &self.items {
            let id = &item.id;
            let bad = if item.task {
                (!is_identifier(id)).then_some("an id is a lower-case letter, then a-z, 0-9 or _")
            } else {
                part_id_problem(id)
            };
            if let Some(reason) = bad {
                return Some(format!("entry {id:?}: {reason}"));
            }
            if !ids.insert(id.as_str()) {
                return Some(format!("two entries have the id {id:?}"));
            }
            if let Some(name) = &item.name {
                match display::tidy(name) {
                    Ok(tidy) if tidy == *name => {}
                    Ok(tidy) => return Some(format!("entry {id:?}: write its name as {tidy:?}")),
                    Err(reason) => return Some(format!("entry {id:?}: {reason}")),
                }
            }
            if let Some(reason) = item.note.as_deref().and_then(text_problem) {
                return Some(format!("the note of {id:?} {reason}"));
            }
            if item.done && !item.task {
                return Some(format!(
                    "{id:?} is a part: its status comes from the model, so it cannot be ticked off"
                ));
            }
        }
        for item in &self.items {
            if let Some(reason) = references_problem(&item.needs, &ids) {
                return Some(format!("what {:?} needs {reason}", item.id));
            }
        }
        if let Some(path) = self.cycle() {
            return Some(format!(
                "its entries need each other in a circle: {}",
                path.join(" needs ")
            ));
        }
        let mut asked = BTreeSet::new();
        for question in &self.questions {
            let id = &question.id;
            if !is_identifier(id) {
                return Some(format!(
                    "question {id:?}: an id is a lower-case letter, then a-z, 0-9 or _"
                ));
            }
            if !asked.insert(id.as_str()) {
                return Some(format!("two questions have the id {id:?}"));
            }
            let texts = [
                ("the text of question", Some(&question.question)),
                ("the proposal for question", Some(&question.proposal)),
                ("the answer to question", question.answer.as_ref()),
            ];
            for (what, text) in texts {
                if let Some(reason) = text.and_then(|text| text_problem(text)) {
                    return Some(format!("{what} {id:?} {reason}"));
                }
            }
            if let Some(reason) = references_problem(&question.blocks, &ids) {
                return Some(format!("what question {id:?} blocks {reason}"));
            }
        }
        None
    }

    /// Entries that need each other in a circle, the first one again at the
    /// end. Every name is known and none is there twice.
    fn cycle(&self) -> Option<Vec<&str>> {
        let needs: BTreeMap<&str, &[String]> = self
            .items
            .iter()
            .map(|item| (item.id.as_str(), item.needs.as_slice()))
            .collect();
        // An entry whose needs lead to no circle, once it was looked at.
        let mut clear: BTreeSet<&str> = BTreeSet::new();
        for start in &self.items {
            // The way from `start`, with how many needs of each were tried.
            let mut way: Vec<(&str, usize)> = vec![(start.id.as_str(), 0)];
            while let Some((id, tried)) = way.last_mut() {
                let (at, next) = (*id, needs.get(*id).and_then(|needs| needs.get(*tried)));
                *tried += 1;
                match next {
                    None => {
                        clear.insert(at);
                        way.pop();
                    }
                    Some(next) if clear.contains(next.as_str()) => {}
                    Some(next) => {
                        if let Some(from) = way.iter().position(|(id, _)| id == next) {
                            let circle = way[from..].iter().map(|(id, _)| *id);
                            return Some(circle.chain([next.as_str()]).collect());
                        }
                        way.push((next.as_str(), 0));
                    }
                }
            }
        }
        None
    }
}

/// What is wrong with a text of the plan.
fn text_problem(text: &str) -> Option<String> {
    let chars = text.chars().count();
    if text.trim().is_empty() {
        return Some("is empty".into());
    }
    (chars > MAX_TEXT_CHARS)
        .then(|| format!("has {chars} characters, and at most {MAX_TEXT_CHARS} fit"))
}

/// What is wrong with a list of entries another one names.
fn references_problem(named: &[String], ids: &BTreeSet<&str>) -> Option<String> {
    let mut seen = BTreeSet::new();
    named.iter().find_map(|id| {
        if !ids.contains(id.as_str()) {
            Some(format!("names {id:?}, which is not in the plan"))
        } else if !seen.insert(id) {
            Some(format!("names {id:?} twice"))
        } else {
            None
        }
    })
}

/// Where a part of the plan stands in the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartAt {
    /// Its lifecycle status (F-900).
    pub status: Status,
    /// The app still works out how it stands: it rebuilds, or its checks
    /// run. There is nothing to do on it until that is known.
    pub busy: bool,
    /// The user can say how its print fits: one of the part as it is, on the
    /// printer and in the material it is made for (F-904).
    pub to_try_on: bool,
    /// The user buys it (F-404), so nothing is left to do once it has its
    /// shape.
    pub bought: bool,
}

impl PartAt {
    /// A part that does not exist yet.
    pub const PLANNED: Self = Self {
        status: Status::Planned,
        busy: false,
        to_try_on: false,
        bought: false,
    };
}

/// Where an entry of the plan stands: worked out each time, never kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Standing<'p> {
    pub item: &'p Item,
    /// Where its part stands. `None` for a task.
    pub part: Option<PartAt>,
    /// Nothing is left to do: the part's fit is confirmed, or the task is
    /// ticked off.
    pub finished: bool,
    /// The entries it still waits for: a part it needs that has no shape
    /// yet, or a task that is not done.
    pub waits_for: Vec<&'p str>,
    /// The open questions it waits for.
    pub asks: Vec<&'p str>,
}

impl Standing<'_> {
    /// Something has to come first.
    pub fn is_blocked(&self) -> bool {
        !(self.waits_for.is_empty() && self.asks.is_empty())
    }

    /// The part has a shape.
    fn is_modeled(&self) -> bool {
        self.part.is_some_and(|at| at.status > Status::Planned)
    }
}

/// Where each entry of `plan` stands, in its order. `at` says where a part
/// of the model stands, and `None` for one that does not exist.
///
/// What an entry needs, and a question that blocks it, hold it only until
/// it has a shape: a part that is modeled already was built all the same.
pub fn standing<'p>(
    plan: &'p ProjectPlan,
    at: impl Fn(&str) -> Option<PartAt>,
) -> Vec<Standing<'p>> {
    let mut all: Vec<Standing<'p>> = plan
        .items
        .iter()
        .map(|item| {
            let part = (!item.task).then(|| at(&item.id).unwrap_or(PartAt::PLANNED));
            Standing {
                item,
                part,
                finished: match part {
                    Some(at) if at.bought => at.status >= Status::Modeled,
                    Some(at) => at.status == Status::FitConfirmed,
                    None => item.done,
                },
                waits_for: Vec::new(),
                asks: Vec::new(),
            }
        })
        .collect();
    // What another entry can build on: a shape, or a task that is done.
    let there: BTreeSet<&str> = all
        .iter()
        .filter(|entry| entry.finished || entry.is_modeled())
        .map(|entry| entry.item.id.as_str())
        .collect();
    for entry in &mut all {
        if there.contains(entry.item.id.as_str()) {
            continue;
        }
        entry.waits_for = entry
            .item
            .needs
            .iter()
            .map(String::as_str)
            .filter(|id| !there.contains(id))
            .collect();
        entry.asks = plan
            .questions
            .iter()
            .filter(|q| q.answer.is_none() && q.blocks.contains(&entry.item.id))
            .map(|q| q.id.as_str())
            .collect();
    }
    all
}

/// What to work on, the first thing first. An entry that waits for another
/// one or for an answer is left out, and so is one the app is still busy
/// with.
///
/// A printed part the user can try on, and whose fit is not confirmed, comes
/// first: saying how it fits takes a minute, and the answer can change the
/// fits of the parts after it (F-904). Only one does, so that several prints
/// do not crowd out the work. Then parts without a shape or with a finding,
/// and tasks, come in the plan's order. Parts that only have to be exported,
/// printed or tried on follow in theirs: a print takes hours, and the next
/// part need not wait for it. So does a part whose print is on another
/// printer or in another material: only a new print shows how it fits.
pub fn next<'p>(standing: &[Standing<'p>]) -> Vec<&'p str> {
    let ready = |entry: &&Standing<'p>| {
        !entry.finished && !entry.is_blocked() && !entry.part.is_some_and(|at| at.busy)
    };
    let to_print = |entry: &&Standing<'p>| entry.part.is_some_and(|at| at.status > Status::Modeled);
    let to_report = |entry: &&Standing<'p>| {
        entry
            .part
            .is_some_and(|at| at.status == Status::Printed && at.to_try_on)
    };
    let (mut later, first): (Vec<_>, Vec<_>) = standing.iter().filter(ready).partition(to_print);
    let report = later.iter().position(to_report).map(|at| later.remove(at));
    report
        .into_iter()
        .chain(first)
        .chain(later)
        .map(|entry| entry.item.id.as_str())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn plan(value: Value) -> ProjectPlan {
        serde_json::from_value(value).unwrap()
    }

    /// A car: a floor, a motor mount on it that waits for an answer, a wing,
    /// and a test print that comes first.
    fn car() -> ProjectPlan {
        plan(json!({
            "items": [
                {"id": "coupon", "name": "Print the fit coupon", "task": true},
                {"id": "floor", "note": "3 mm thick"},
                {"id": "motor_mount", "needs": ["floor", "coupon"]},
                {"id": "wing", "name": "Front wing", "needs": ["floor"]}
            ],
            "questions": [
                {"id": "motor", "question": "Which motor?", "proposal": "A 3650",
                 "blocks": ["motor_mount"]}
            ]
        }))
    }

    /// The parts `at` names, with their status.
    fn parts(at: &[(&'static str, Status)]) -> impl Fn(&str) -> Option<PartAt> {
        let at: BTreeMap<&str, Status> = at.iter().copied().collect();
        move |id| {
            at.get(id).map(|status| PartAt {
                status: *status,
                busy: false,
                to_try_on: *status == Status::Printed,
                bought: false,
            })
        }
    }

    fn next_of(plan: &ProjectPlan, at: impl Fn(&str) -> Option<PartAt>) -> Vec<String> {
        next(&standing(plan, at))
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn a_plan_is_written_without_what_it_leaves_open() {
        let text = serde_json::to_value(car()).unwrap();
        assert_eq!(
            text["items"][1],
            json!({"id": "floor", "note": "3 mm thick"})
        );
        assert_eq!(plan(text), car());
        assert_eq!(car().problem(), None);
        assert_eq!(ProjectPlan::default().problem(), None);
        // A field the app does not know is refused, not dropped.
        let status = json!({"items": [{"id": "floor", "status": "printed"}]});
        assert!(serde_json::from_value::<ProjectPlan>(status).is_err());
    }

    #[test]
    fn a_plan_that_cannot_be_kept_says_why() {
        let cases = [
            (json!({"items": [{"id": "Floor"}]}), "entry \"Floor\""),
            (json!({"items": [{"id": "nul"}]}), "entry \"nul\""),
            (
                json!({"items": [{"id": "a"}, {"id": "a", "task": true}]}),
                "the id \"a\"",
            ),
            (
                json!({"items": [{"id": "a", "name": " two  words"}]}),
                "\"two words\"",
            ),
            (
                json!({"items": [{"id": "a", "name": ""}]}),
                "at least one character",
            ),
            (
                json!({"items": [{"id": "a", "note": " "}]}),
                "note of \"a\" is empty",
            ),
            (
                json!({"items": [{"id": "a", "done": true}]}),
                "cannot be ticked off",
            ),
            (
                json!({"items": [{"id": "a", "needs": ["b"]}]}),
                "not in the plan",
            ),
            (
                json!({"items": [{"id": "a", "needs": ["b", "b"]}, {"id": "b"}]}),
                "\"b\" twice",
            ),
            (json!({"items": [{"id": "a", "needs": ["a"]}]}), "a needs a"),
            (
                json!({"items": [
                    {"id": "z", "needs": ["a"]}, {"id": "a", "needs": ["b"]},
                    {"id": "b", "needs": ["c"]}, {"id": "c", "needs": ["a"]}
                ]}),
                "circle: a needs b needs c needs a",
            ),
            (
                json!({"questions": [{"id": "q", "question": "?", "proposal": "x", "blocks": ["a"]}]}),
                "question \"q\" blocks names \"a\"",
            ),
            (
                json!({"questions": [{"id": "q", "question": "?", "proposal": ""}]}),
                "the proposal for question \"q\" is empty",
            ),
            (
                json!({"questions": [
                    {"id": "q", "question": "?", "proposal": "x"},
                    {"id": "q", "question": "?", "proposal": "x"}
                ]}),
                "two questions",
            ),
            (
                json!({"items": [{"id": "a", "note": "x".repeat(MAX_TEXT_CHARS + 1)}]}),
                "at most 500 fit",
            ),
        ];
        for (value, says) in cases {
            let problem = plan(value.clone()).problem().unwrap_or_default();
            assert!(problem.contains(says), "{value}: {problem:?}");
        }
        let many = (0..=MAX_ITEMS).map(|n| json!({"id": format!("p{n}")}));
        let many = plan(json!({"items": many.collect::<Vec<_>>()}));
        assert!(many.problem().unwrap().contains("201 entries"));
    }

    #[test]
    fn needs_that_meet_again_are_no_circle() {
        let diamond = plan(json!({"items": [
            {"id": "top", "needs": ["left", "right"]},
            {"id": "left", "needs": ["base"]},
            {"id": "right", "needs": ["base"]},
            {"id": "base"}
        ]}));
        assert_eq!(diamond.problem(), None);
        // A long chain takes no deep recursion.
        let chain = (0..MAX_ITEMS).map(|n| match n {
            0 => json!({"id": "p0"}),
            n => json!({"id": format!("p{n}"), "needs": [format!("p{}", n - 1)]}),
        });
        let chain = plan(json!({"items": chain.collect::<Vec<_>>()}));
        assert_eq!(chain.problem(), None);
    }

    #[test]
    fn an_entry_that_goes_leaves_no_reference_behind() {
        let mut plan = car();
        plan.items
            .retain(|item| item.id != "floor" && item.id != "motor_mount");
        assert!(plan.problem().is_some());
        plan.prune();
        assert_eq!(plan.problem(), None);
        assert!(plan.item("wing").unwrap().needs.is_empty());
        assert!(plan.questions[0].blocks.is_empty());
    }

    #[test]
    fn a_status_comes_from_the_model_and_a_missing_part_is_planned() {
        let plan = car();
        let at = parts(&[("floor", Status::Modeled), ("coupon", Status::Printed)]);
        let all = standing(&plan, at);
        let status: Vec<Option<Status>> = all.iter().map(|e| e.part.map(|p| p.status)).collect();
        // A task has none, also where a part has its id.
        assert_eq!(
            status,
            [
                None,
                Some(Status::Modeled),
                Some(Status::Planned),
                Some(Status::Planned)
            ]
        );
        assert_eq!(all[2].waits_for, ["coupon"]);
        assert_eq!(all[2].asks, ["motor"]);
        assert!(all[2].is_blocked() && !all[3].is_blocked());
        assert_eq!(plan.part("coupon"), None);
        assert!(plan.part("floor").is_some());
    }

    #[test]
    fn the_next_entry_is_the_first_one_nothing_holds() {
        let mut plan = car();
        let none = parts(&[]);
        assert_eq!(next_of(&plan, &none), ["coupon", "floor"]);
        plan.items[0].done = true;
        assert_eq!(next_of(&plan, &none), ["floor"]);
        // The mount still waits for the answer.
        let floor = parts(&[("floor", Status::Modeled)]);
        assert_eq!(next_of(&plan, &floor), ["floor", "wing"]);
        plan.questions[0].answer = Some("The 3650".into());
        assert_eq!(next_of(&plan, &floor), ["floor", "motor_mount", "wing"]);
    }

    #[test]
    fn a_bought_part_is_finished_once_it_has_its_shape() {
        let mut plan = car();
        plan.items[0].done = true;
        let at = |status| {
            move |id: &str| {
                (id == "floor").then_some(PartAt {
                    status,
                    bought: true,
                    ..PartAt::PLANNED
                })
            }
        };
        assert_eq!(next_of(&plan, at(Status::Planned)), ["floor"]);
        assert_eq!(next_of(&plan, at(Status::Modeled)), ["wing"]);
        assert!(standing(&plan, at(Status::Modeled))[1].finished);
    }

    #[test]
    fn a_part_that_waits_for_its_print_does_not_hold_up_the_next() {
        let mut plan = car();
        plan.items[0].done = true;
        plan.questions.clear();
        let at = parts(&[("floor", Status::PrintReady)]);
        assert_eq!(next_of(&plan, at), ["motor_mount", "wing", "floor"]);
        let at = parts(&[
            ("floor", Status::Printed),
            ("motor_mount", Status::FitConfirmed),
            ("wing", Status::Checked),
        ]);
        assert_eq!(next_of(&plan, at), ["floor", "wing"]);
    }

    #[test]
    fn one_print_nobody_reported_on_comes_before_the_work() {
        let mut plan = car();
        plan.items[0].done = true;
        plan.questions.clear();
        let at = parts(&[("floor", Status::Modeled), ("wing", Status::Printed)]);
        assert_eq!(next_of(&plan, at), ["wing", "floor", "motor_mount"]);
        // Several do not crowd out the part to be built.
        let at = parts(&[("floor", Status::Printed), ("wing", Status::Printed)]);
        assert_eq!(next_of(&plan, at), ["floor", "motor_mount", "wing"]);
    }

    #[test]
    fn a_print_for_another_printer_or_material_does_not_come_before_the_work() {
        let mut plan = car();
        plan.items[0].done = true;
        plan.questions.clear();
        // The floor has to be printed again, and the wing can be tried on.
        let at = |wing: Status| {
            move |id: &str| match id {
                "floor" => Some(PartAt {
                    status: Status::Printed,
                    busy: false,
                    to_try_on: false,
                    bought: false,
                }),
                _ => parts(&[("wing", wing)])(id),
            }
        };
        assert_eq!(
            next_of(&plan, at(Status::Modeled)),
            ["motor_mount", "wing", "floor"]
        );
        assert_eq!(
            next_of(&plan, at(Status::Printed)),
            ["wing", "motor_mount", "floor"]
        );
    }

    #[test]
    fn a_part_the_app_is_busy_with_is_nobodys_next_step() {
        let mut plan = car();
        plan.items[0].done = true;
        let at = |id: &str| {
            (id == "floor").then_some(PartAt {
                status: Status::Modeled,
                busy: true,
                to_try_on: false,
                bought: false,
            })
        };
        // What it needs is there all the same.
        assert_eq!(next_of(&plan, at), ["wing"]);
    }

    #[test]
    fn a_part_that_has_a_shape_waits_for_nothing() {
        let plan = car();
        let at = parts(&[("motor_mount", Status::Modeled)]);
        let all = standing(&plan, at);
        assert!(!all[2].is_blocked());
    }
}

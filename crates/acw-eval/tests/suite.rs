//! The suite in `eval/` is what the spec and the ticket ask for (spec
//! section 10, ACW-74). No worker and no model: reading the files is
//! enough. `eval_tasks.rs` runs them.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use acw_agent::language::{self, Language};
use acw_eval::task::{Check, Group, Questions, Suite};

fn suite() -> Suite {
    Suite::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval")).unwrap()
}

#[test]
fn the_suite_has_the_20_tasks_of_r1_eight_groups_beside_them_and_the_car_apart() {
    let suite = suite();
    let tasks = |group: Group| suite.tasks.iter().filter(|t| t.group == group).count();
    for group in [Group::Simple, Group::Fits, Group::PrintFix] {
        assert!(tasks(group) >= 5, "{} has {}", group.name(), tasks(group));
    }
    // AC-01 and AC-02 name the 20-task suite.
    let counted = suite.tasks.iter().filter(|t| t.group.counts()).count();
    assert_eq!(counted, 20);
    assert_eq!(tasks(Group::Parametric), 2);
    assert_eq!(tasks(Group::Shapes), 4);
    assert_eq!(tasks(Group::Assembly), 2);
    assert_eq!(tasks(Group::Pictures), 1);
    assert_eq!(tasks(Group::Measuring), 1);
    assert_eq!(tasks(Group::Components), 1);
    assert_eq!(tasks(Group::Planning), 1);
    assert_eq!(tasks(Group::Exports), 1);
    // The car's tasks are a second set: a run takes them only by name.
    assert_eq!(tasks(Group::Car), 10);
    assert_eq!(suite.tasks.len(), 43);
    let run = |groups: &[Group]| suite.of_groups(groups).len();
    assert_eq!(run(&[]), 33);
    assert_eq!(run(&[Group::Car]), 10);
    assert_eq!(run(&Group::ALL), 43);
}

/// ACW-111: each part of the car is built and changed twice, and measured
/// where a box and a volume say too little.
#[test]
fn every_part_of_the_car_is_changed_twice_and_cut_open() {
    let suite = suite();
    for task in suite.of_groups(&[Group::Car]) {
        assert_eq!(task.rounds.len(), 3, "{}", task.id);
        for (n, round) in task.rounds.iter().enumerate() {
            let has = |of: fn(&Check) -> bool| round.checks.iter().any(of);
            // Verify's print checks, or the places of parts put together.
            assert!(
                has(|c| matches!(c, Check::ChecksPass { .. } | Check::Placed { .. })),
                "{}, round {}",
                task.id,
                n + 1
            );
        }
        assert!(
            task.rounds
                .iter()
                .flat_map(|r| &r.checks)
                .any(|c| matches!(c, Check::Section { .. })),
            "{}",
            task.id
        );
    }
}

/// The first part of the guide is measured as the guide asks for it
/// (NF-18): the text of the message, with a number for each `{size}`.
#[test]
fn the_first_mount_is_the_one_the_guide_asks_for() {
    let suite = suite();
    let task = suite.tasks.iter().find(|t| t.id == "first-mount").unwrap();
    let texts = suite.root.join("../ui/src/lib/i18n/en.json");
    let texts: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(texts).unwrap()).unwrap();
    let request = texts["firstRun.request"].as_str().unwrap();
    let mut said = task.rounds[0].say.as_str();
    for (n, piece) in request.split('{').enumerate() {
        let text = if n == 0 {
            piece
        } else {
            said = said.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
            piece.split_once('}').unwrap().1
        };
        said = said
            .strip_prefix(text)
            .unwrap_or_else(|| panic!("the task says {said:?} where the guide says {text:?}"));
    }
    assert_eq!(said, "");
}

/// "References intact after one follow-up change": each task goes on from a
/// part that is there, in a second round or in the project it starts from.
#[test]
fn every_task_goes_on_from_a_part_that_is_there() {
    for task in suite().tasks {
        assert!(
            task.rounds.len() > 1 || task.setup.is_some(),
            "{} has neither a follow-up nor a setup",
            task.id
        );
    }
}

/// The user of the suite writes English, and the runner has to know it to
/// tell an answer in another language (ACW-209). None of the reference
/// replies is taken for one.
#[test]
fn the_runner_knows_the_language_of_every_task() {
    let suite = suite();
    for task in &suite.tasks {
        for reply in suite.reference(&task.id).unwrap().replies {
            assert!(
                !language::is_another(&reply.text, Language::English),
                "{}: {}",
                task.id,
                reply.text
            );
        }
        for (n, round) in task.rounds.iter().enumerate() {
            let known = task.rounds[..=n]
                .iter()
                .rev()
                .find_map(|r| language::likely(&r.say));
            assert_eq!(
                known,
                Some(Language::English),
                "{}, round {}: {}",
                task.id,
                n + 1,
                round.say
            );
        }
    }
}

/// What the tickets behind the assistant left to this suite.
#[test]
fn the_suite_covers_what_other_tickets_left_to_it() {
    let suite = suite();
    let rounds = || suite.tasks.iter().flat_map(|t| &t.rounds);
    // F-110: "make this face 2 mm thicker" with a face picked.
    assert!(rounds().any(|r| r.select.is_some()));
    // F-203: missing or conflicting sizes bring questions, a complete
    // request brings none, and one task leaves every default.
    let asked: Vec<_> = rounds()
        .filter(|r| r.questions == Questions::Asked)
        .collect();
    assert!(asked.len() >= 2);
    assert!(asked.iter().any(|r| r.answers.is_empty()));
    assert!(rounds().any(|r| r.questions == Questions::None));
    // F-204: the user edits the plan card.
    assert!(rounds().any(|r| r.edit_plan.is_some()));
    // F-509: the user asks for the finished part in their slicer.
    assert!(rounds().any(|r| r.opens_slicer));
    // F-506: a part is laid on the plate the way that prints best.
    assert!(
        suite
            .tasks
            .iter()
            .any(|t| t.covers.iter().any(|id| id == "F-506"))
    );
    // F-101: a slot is measured, and round corners change (ACW-93).
    let slots = |r: &&acw_eval::task::Round| {
        let slot = |c: &Check| matches!(c, Check::Slot { .. });
        r.checks.iter().any(slot)
    };
    assert!(rounds().filter(slots).count() >= 4);
    // F-904: a hole is corrected from the user's report on a print.
    assert!(rounds().flat_map(|r| &r.checks).any(|c| matches!(
        c,
        Check::Hole { corrected_mm, .. } if *corrected_mm != 0.0
    )));
    // F-206: one task has a mistake that only a picture shows, which its
    // reference makes and repairs.
    let looks = suite.tasks.iter().filter(|t| {
        let replies = suite.reference(&t.id).unwrap().replies;
        replies.iter().any(|r| r.looks)
    });
    let ids: Vec<&str> = looks.map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["sensor-bracket"]);
    // F-702, F-509: a part that is there, as a file and in the slicer, for
    // one plain sentence and without a plan (ACW-210).
    let plain = |r: &&acw_eval::task::Round| r.changes_nothing;
    let exported = |c: &Check| matches!(c, Check::Exported { .. });
    let files = rounds().filter(|r| r.checks.iter().any(exported));
    assert_eq!(files.filter(plain).count(), 2);
    assert!(rounds().filter(plain).any(|r| r.opens_slicer));
    // F-112: an answer about collisions names the part that has no place,
    // and a plan does not ask for what the project is made for (ACW-221).
    let said = |c: &Check| matches!(c, Check::Answer { .. });
    let answers = rounds().filter(|r| r.checks.iter().any(said));
    assert_eq!(answers.filter(plain).count(), 1);
    assert!(rounds().any(|r| r.plans_project && !r.settled.is_empty()));
    // F-901: the plan of a whole project, proposed and then changed.
    assert_eq!(rounds().filter(|r| r.plans_project).count(), 2);
    // F-102: a key size is a parameter, and changing it changes what
    // belongs to it.
    assert!(
        rounds()
            .flat_map(|r| &r.checks)
            .any(|c| matches!(c, Check::Parameter { .. }))
    );
}

/// Every kind of hole of F-503 is measured against the fit table.
#[test]
fn every_kind_of_hole_is_in_the_suite() {
    let suite = suite();
    let mut kinds: Vec<&str> = suite
        .tasks
        .iter()
        .flat_map(|t| &t.rounds)
        .flat_map(|r| &r.checks)
        .filter_map(|c| match c {
            Check::Hole { hole_kind, .. } => Some(hole_kind.name()),
            _ => None,
        })
        .collect();
    kinds.sort_unstable();
    kinds.dedup();
    assert_eq!(
        kinds,
        [
            "bearing_seat",
            "captive_nut",
            "clearance",
            "heat_insert",
            "plain",
            "tapped"
        ]
    );
}

/// A file that no task names is a leftover, or a task that lost its name.
#[test]
fn every_reference_and_setup_belongs_to_a_task() {
    let suite = suite();
    let stems = |folder: &str| {
        let mut found: Vec<String> = std::fs::read_dir(suite.root.join(folder))
            .unwrap()
            .map(|e| {
                let path = e.unwrap().path();
                path.file_stem().unwrap().to_str().unwrap().to_string()
            })
            .collect();
        found.sort();
        found
    };
    let mut ids: Vec<String> = suite.tasks.iter().map(|t| t.id.clone()).collect();
    ids.sort();
    assert_eq!(stems("reference"), ids);
    let mut setups: Vec<String> = suite.tasks.iter().filter_map(|t| t.setup.clone()).collect();
    setups.sort();
    setups.dedup();
    assert_eq!(stems("setup"), setups);
}

/// F-307: a build in a small window has the tools its plan names. A
/// reference shows a model at work, so its plans name what their builds call.
/// A repair after a look at the pictures comes unplanned (F-206): the tools
/// that repair are always there.
#[test]
fn each_plan_of_a_reference_names_the_tools_its_build_calls() {
    let suite = suite();
    let registry = acw_tools::Registry::new();
    for task in &suite.tasks {
        let mut planned: Option<Vec<String>> = None;
        for call in suite
            .reference(&task.id)
            .unwrap()
            .replies
            .iter()
            .filter(|r| !r.looks)
            .flat_map(|r| &r.calls)
        {
            if call.tool == "submit_plan" {
                let tools = call.input["tools"].as_array().unwrap_or_else(|| {
                    panic!("{}: a plan names no tools", task.id);
                });
                planned = Some(tools.iter().map(|t| t.as_str().unwrap().into()).collect());
            } else if planned.is_none()
                && registry.find(&call.tool).unwrap().spec.group == acw_tools::spec::Group::Export
            {
                // An export of a part as it is needs no plan (F-702).
            } else if registry.find(&call.tool).unwrap().spec.effect
                != acw_tools::spec::Effect::Read
            {
                assert!(
                    planned
                        .as_ref()
                        .is_some_and(|tools| tools.contains(&call.tool)),
                    "{}: the plan does not name {}",
                    task.id,
                    call.tool
                );
            }
        }
    }
}

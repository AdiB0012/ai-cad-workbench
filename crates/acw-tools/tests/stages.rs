//! ACW-239 (F-215): the stages of a run in one workspace. The user keeps some
//! and leaves others out, and what rests on a stage goes with it.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used)]

use std::ops::Range;

use acw_core::project_plan::ProjectPlan;
use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, ProjectState, Transactions};
use acw_tools::log::{from_lines, redacted, to_line};
use acw_tools::project_plan::PlanAnswer;
use acw_tools::ties::Kind;
use acw_tools::timeline::{Entry, Reach};
use acw_tools::{
    Actor, CommandPath, Context, CoreExecutor, Event, Geometry, MemoryLog, Phase, Registry,
    ReplayPolicy, Request, Sinks, Stage, Timeline, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-29T10:00:00Z";

/// A stand-in for the worker: it takes every part and makes no shape.
struct Kernel;

impl Geometry for Kernel {
    fn rebuild_part(&mut self, _: &Value) -> Result<Value, ToolError> {
        Ok(json!({ "references": [], "bodies": { "main": { "names": {} } } }))
    }
}

/// A run under way, with the calls of each stage so far.
struct Run {
    path: CommandPath,
    log: MemoryLog,
    stages: Vec<Range<usize>>,
}

fn start() -> CommandPath {
    start_from(ProjectState::new())
}

fn start_from(model: ProjectState) -> CommandPath {
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Kernel),
        Transactions::new(model, 7),
    )
}

impl Run {
    fn begin() -> Self {
        Self::begin_from(ProjectState::new())
    }

    fn begin_from(model: ProjectState) -> Self {
        let mut run = Self {
            path: start_from(model),
            log: MemoryLog::default(),
            stages: Vec::new(),
        };
        let agent = Context::agent(Phase::Act);
        run.path.begin(&agent, 7, AT, &mut run.log).unwrap();
        run
    }

    fn stage(&mut self, calls: &[(&str, Value)]) {
        let from = self.path.changes();
        for (tool, input) in calls {
            let request = Request {
                tool,
                input,
                confirmation: None,
                at: AT,
            };
            let agent = Context::agent(Phase::Act);
            let answer = self.path.call(&agent, request, &mut self.log);
            assert!(answer.ok, "{tool} {input}: {:?}", answer.error);
        }
        self.stages.push(from..self.path.changes());
    }

    /// A part of one slab, as thick as `t`.
    fn slab(&mut self, part: &str, t: &str) {
        self.stage(&slab(part, t));
    }

    /// The stages each one rests on, with the first thing it takes from it.
    fn ties(&self) -> Vec<Vec<(usize, Kind, String)>> {
        let staged = self.path.stages(&self.stages).unwrap();
        staged
            .iter()
            .map(|stage| {
                let ties = stage.rests_on.iter();
                ties.map(|(at, things)| (*at, things[0].kind, things[0].name.clone()))
                    .collect()
            })
            .collect()
    }

    fn keep(&mut self, which: &[usize]) -> Result<Vec<Option<u64>>, ToolError> {
        self.keep_with(which, |_| Vec::new())
    }

    /// As [`Run::keep`], with the answers each stage was built with.
    fn keep_with(
        &mut self,
        which: &[usize],
        answers: impl Fn(usize) -> Vec<PlanAnswer>,
    ) -> Result<Vec<Option<u64>>, ToolError> {
        let stages: Vec<Stage> = which
            .iter()
            .map(|at| Stage {
                label: format!("Stage {at}"),
                calls: self.stages[*at].clone(),
                answers: answers(*at),
            })
            .collect();
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut self.log,
        };
        self.path
            .accept_stages(&Context::user(), &stages, AT, &mut sinks)
    }

    fn parts(&self) -> Vec<&str> {
        self.path.transactions().state().part_ids().collect()
    }
}

fn slab(part: &str, t: &str) -> Vec<(&'static str, Value)> {
    let outline = json!([{ "id": "plate", "rect": { "centre_mm": [0, 0], "length_mm": 40, "width_mm": 20 } }]);
    vec![
        ("create_part", json!({ "part": part })),
        (
            "add_sketch",
            json!({ "part": part, "id": "outline", "on": { "plane": "XY" }, "entities": outline,
                    "intent": "Its outline" }),
        ),
        (
            "add_extrude",
            json!({ "part": part, "id": "body", "profile": "outline", "operation": "new",
                    "distance_mm": { "expr": t }, "intent": "Its body" }),
        ),
    ]
}

fn parameter(name: &str, value: &str) -> (&'static str, Value) {
    (
        "set_parameter",
        json!({ "name": name, "value": value, "intent": "A shared size" }),
    )
}

/// The shared sizes first, then parts that use one, another, or none.
fn cart() -> Run {
    let mut run = Run::begin();
    run.stage(&[
        parameter("wall", "3 mm"),
        parameter("axle_d", "5 mm"),
        (
            "set_skeleton",
            json!({ "name": "deck", "plane": { "plane": "XY", "offset_mm": { "expr": "axle_d * 4" } },
                    "intent": "Where the deck lies" }),
        ),
    ]);
    run.slab("deck_plate", "wall");
    run.slab("lid", "2 mm");
    run.stage(&[(
        "place_part",
        json!({ "part": "lid", "on": { "skeleton": "deck" }, "intent": "On the deck" }),
    )]);
    run
}

#[test]
fn a_stage_rests_on_the_ones_whose_things_it_uses() {
    let run = cart();
    assert_eq!(
        run.ties(),
        [
            vec![],
            vec![(0, Kind::Parameter, "wall".to_string())],
            // It uses nothing of the others.
            vec![],
            vec![
                // The plane it stands on, whose height follows a size.
                (0, Kind::Parameter, "axle_d".to_string()),
                (2, Kind::Part, "lid".to_string()),
            ],
        ]
    );
}

/// A mirrored part follows its original, and its place the original's (ACW-147).
#[test]
fn a_mirrored_part_rests_on_its_original_and_the_place_of_it() {
    let mut run = Run::begin();
    let mut pod = slab("pod", "3 mm");
    pod.push((
        "set_skeleton",
        json!({ "name": "side", "plane": { "plane": "XZ", "offset_mm": 45 },
                "intent": "Where the pod stands" }),
    ));
    run.stage(&pod);
    run.stage(&[(
        "place_part",
        json!({ "part": "pod", "on": { "skeleton": "side" }, "intent": "At the side" }),
    )]);
    run.stage(&[(
        "mirror_part",
        json!({ "part": "pod_right", "of": "pod", "intent": "The other side" }),
    )]);
    assert_eq!(
        run.ties()[2],
        [
            (0, Kind::Part, "pod".to_string()),
            (1, Kind::Place, "pod".to_string())
        ]
    );
    assert!(run.keep(&[1, 2]).is_err());
    assert_eq!(run.keep(&[0, 1, 2]).unwrap(), [Some(8), Some(9), Some(10)]);
}

#[test]
fn a_stage_that_changes_a_size_ties_what_follows_from_it() {
    let mut run = Run::begin();
    run.stage(&[parameter("wall", "3 mm"), parameter("rib", "wall / 2")]);
    run.stage(&[parameter("wall", "4 mm")]);
    // It names `rib` alone, whose size follows `wall`.
    run.slab("bracket", "rib");
    let ties = run.ties();
    assert_eq!(ties[1], [(0, Kind::Parameter, "wall".to_string())]);
    assert_eq!(
        ties[2],
        [
            (0, Kind::Parameter, "rib".to_string()),
            (1, Kind::Parameter, "wall".to_string())
        ]
    );
}

#[test]
fn each_stage_the_user_keeps_is_an_undo_step_and_the_rest_is_gone() {
    let mut run = cart();
    assert_eq!(run.keep(&[0, 1]).unwrap(), [Some(8), Some(9)]);
    assert_eq!(run.parts(), ["deck_plate"]);
    let tx = run.path.transactions();
    assert!(!tx.is_staging());
    assert_eq!(tx.undo_labels().collect::<Vec<_>>(), ["Stage 1", "Stage 0"]);
    assert_eq!(tx.state().params().source("wall"), Some("3 mm"));

    // One in the middle can go when nothing rests on it.
    let mut run = cart();
    assert_eq!(run.keep(&[0, 2, 3]).unwrap(), [Some(8), Some(9), Some(10)]);
    assert_eq!(run.parts(), ["lid"]);
    let state = run.path.transactions().state();
    assert_eq!(state.placements().count(), 1);
}

#[test]
fn what_does_not_build_without_a_stage_left_out_is_not_kept() {
    let mut run = cart();
    let staged = run.path.transactions().view().clone();
    // The plate is as thick as a size that only the first stage made.
    let refused = run.keep(&[1]).unwrap_err();
    assert!(refused.message.contains("wall"), "{}", refused.message);
    let tx = run.path.transactions();
    assert_eq!((tx.revision(), tx.view()), (7, &staged));
    assert!(tx.is_staging());
    // The user chooses again.
    assert_eq!(run.keep(&[0, 1]).unwrap(), [Some(8), Some(9)]);
}

#[test]
fn a_size_that_follows_one_left_out_is_not_kept() {
    // No part uses it yet, so no rebuild would tell.
    let mut run = Run::begin();
    run.stage(&[parameter("wall", "3 mm")]);
    run.stage(&[parameter("floor", "2 mm")]);
    run.stage(&[parameter("rib", "wall / 2")]);
    let refused = run.keep(&[1, 2]).unwrap_err();
    assert!(refused.message.contains("wall"), "{}", refused.message);
    assert_eq!(run.keep(&[0, 2]).unwrap(), [Some(8), Some(9)]);
}

/// The ties are worked out from the stages before: in another order, they
/// would be missing or wrong.
#[test]
fn stages_out_of_order_are_refused() {
    let mut run = cart();
    for which in [vec![1, 0], vec![0, 0]] {
        let refused = run.keep(&which).unwrap_err();
        assert!(refused.message.contains("order"), "{}", refused.message);
    }
    assert!(run.path.transactions().is_staging());
    let ranges = [run.stages[1].clone(), run.stages[0].clone()];
    assert!(run.path.stages(&ranges).is_err());
}

#[test]
fn only_the_user_keeps_a_stage() {
    let mut run = cart();
    let stage = Stage {
        label: "Mine".into(),
        calls: run.stages[0].clone(),
        answers: Vec::new(),
    };
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut run.log,
    };
    for ctx in [Context::agent(Phase::Act), Context::mcp_client()] {
        let stages = std::slice::from_ref(&stage);
        let refused = run.path.accept_stages(&ctx, stages, AT, &mut sinks);
        assert!(refused.is_err(), "{ctx:?}");
    }
    assert!(run.path.transactions().is_staging());
}

#[test]
fn a_replay_keeps_the_same_stages() {
    let mut run = cart();
    run.keep(&[0, 2]).unwrap();
    let mut replayed = start();
    let mut again = MemoryLog::default();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut again,
    };
    replayed
        .replay(&run.log.events, ReplayPolicy::default(), &mut sinks)
        .unwrap();
    assert_eq!(
        replayed.transactions().state(),
        run.path.transactions().state()
    );
    assert_eq!(again.events, run.log.events);

    // A log that says otherwise is not repeated.
    let mut events = run.log.events.clone();
    let Some(Event::AcceptStages { stages, .. }) = events.last_mut() else {
        panic!("{:?}", events.last());
    };
    stages[1].revision = None;
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    let diverged = start().replay(&events, ReplayPolicy::default(), &mut sinks);
    assert!(diverged.is_err());
}

/// A project whose plan has two parts and a question that holds up both.
fn asking() -> ProjectState {
    let plan: ProjectPlan = serde_json::from_value(json!({
        "items": [{ "id": "deck_plate" }, { "id": "lid" }],
        "questions": [{ "id": "feet", "question": "How many feet?", "proposal": "Four",
                        "blocks": ["deck_plate", "lid"] }]
    }))
    .unwrap();
    let mut model = ProjectState::new();
    model.apply(&ChangeSet::default().set_plan(plan)).unwrap();
    model
}

fn answer(text: &str) -> Vec<PlanAnswer> {
    vec![PlanAnswer {
        id: "feet".into(),
        question: "How many feet?".into(),
        answer: text.into(),
    }]
}

/// What the plan has as its answer.
fn answered(path: &CommandPath) -> Option<&str> {
    let plan = path.transactions().state().plan();
    plan.questions[0].answer.as_deref()
}

/// ACW-250: the answer a stage was built with goes into the project plan in
/// the stage's own undo step, and only with a stage that stays (F-901).
#[test]
fn an_answer_goes_into_the_plan_with_the_stage_that_was_built_with_it() {
    let two = || {
        let mut run = Run::begin_from(asking());
        run.slab("deck_plate", "3 mm");
        run.slab("lid", "2 mm");
        run
    };
    let mut run = two();
    // Nothing goes in before the user's word.
    assert_eq!(answered(&run.path), None);
    let kept = run.keep_with(&[0, 1], |_| answer("Three"));
    assert_eq!(kept.unwrap(), [Some(8), Some(9)]);
    assert_eq!(answered(&run.path), Some("Three"));
    let undo = |run: &mut Run, based_on| {
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut run.log,
        };
        run.path
            .undo(Actor::User, based_on, AT, &mut sinks)
            .unwrap();
    };
    // The first one that stays brought it, so it goes with that one.
    undo(&mut run, 9);
    assert_eq!(run.parts(), ["deck_plate"]);
    assert_eq!(answered(&run.path), Some("Three"));
    undo(&mut run, 10);
    assert!(run.parts().is_empty());
    assert_eq!(run.path.transactions().state(), &asking());

    // The stage that asked is left out: the other one has the answer too.
    let mut run = two();
    run.keep_with(&[1], |_| answer("Three")).unwrap();
    assert_eq!(answered(&run.path), Some("Three"));
    undo(&mut run, 8);
    assert_eq!(run.path.transactions().state(), &asking());

    // Only the stage that is left out was built with it.
    let mut run = two();
    let its = |at| if at == 0 { answer("Three") } else { Vec::new() };
    run.keep_with(&[1], its).unwrap();
    assert_eq!(answered(&run.path), None);
}

/// A plan holds no answer that long (F-901), and nothing is kept by half.
#[test]
fn an_answer_the_plan_cannot_hold_keeps_no_stage() {
    let mut run = Run::begin_from(asking());
    run.slab("lid", "2 mm");
    let refused = run.keep_with(&[0], |_| answer(&"x".repeat(501)));
    assert!(refused.unwrap_err().message.contains("501"));
    assert!(run.path.transactions().is_staging());
    assert!(run.parts().is_empty());
}

#[test]
fn a_replay_gives_the_plan_the_same_answers() {
    let mut run = Run::begin_from(asking());
    run.slab("deck_plate", "3 mm");
    run.keep_with(&[0], |_| answer("Three")).unwrap();
    let lines: String = run.log.events.iter().map(to_line).collect();
    let events = from_lines(&lines).unwrap();
    assert_eq!(events, run.log.events);
    let replay = |events: &[Event]| {
        let mut path = start_from(asking());
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        };
        let done = path.replay(events, ReplayPolicy::default(), &mut sinks);
        done.map(|()| path)
    };
    assert_eq!(answered(&replay(&events).unwrap()), Some("Three"));

    // NF-13: a secret stays out of the log, so the replay says why it stops.
    let mut run = Run::begin_from(asking());
    run.slab("deck_plate", "3 mm");
    let secret = "sk-ant-api03-AAAAAAAAAAAAAAAAAAAA";
    run.keep_with(&[0], |_| answer(secret)).unwrap();
    let lines: String = run.log.events.iter().map(to_line).collect();
    assert!(!lines.contains(secret), "{lines}");
    let Err(stopped) = replay(&from_lines(&lines).unwrap()) else {
        panic!("the answer is not the one the user gave");
    };
    assert!(stopped.message.contains("secret"), "{}", stopped.message);
}

#[test]
fn the_history_shows_a_step_for_each_stage_that_was_kept() {
    let mut run = cart();
    run.keep(&[0, 2]).unwrap();
    let mut timeline = Timeline::new(0);
    for event in &run.log.events {
        timeline.line(&to_line(event));
    }
    let entries: Vec<Entry> = timeline.page(None).entries;
    let shown: Vec<(&str, Option<Reach>, Vec<&str>)> = entries
        .iter()
        .map(|entry| {
            let parts = entry.parts.iter().map(|part| part.part.as_str()).collect();
            (entry.label.as_str(), entry.step, parts)
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("Stage 0", Some(Reach::Undo), vec![]),
            ("Stage 2", Some(Reach::Undo), vec!["lid"])
        ]
    );
    assert_eq!(entries[0].parameters, ["wall", "axle_d"]);
}

/// NF-13: a stage is named after what the user asked for.
#[test]
fn a_secret_in_a_stages_label_stays_out_of_the_log() {
    let mut run = cart();
    run.keep(&[0]).unwrap();
    let mut event = run.log.events.pop().unwrap();
    if let Event::AcceptStages { stages, .. } = &mut event {
        stages[0].label = "Key sk-ant-api03-AAAAAAAAAAAAAAAAAAAA".into();
    }
    let line = format!("{:?}", redacted(&event));
    assert!(!line.contains("sk-ant"), "{line}");
}

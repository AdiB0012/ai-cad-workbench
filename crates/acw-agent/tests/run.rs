//! Runs of several stages (F-215, AD-27, ACW-239), with scripted replies: the
//! assistant works through an approved plan alone, and the user reviews what
//! it built.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ops::Range;

use acw_agent::run::{Asked, Failure, Pause, RunLimits, RunState, StageState};
use acw_agent::saved::{Gone, Origin, Unfinished};
use acw_agent::{
    AgentError, Answered, Assertion, Cause, Check, Confirm, Conversation, Depth, Finished, Host,
    Limit, Limits, Look, Mode, Outcome, Phase, PlanInput, PlanState, Question, Status, Summary,
    Verdict, Waiting,
};
use acw_gateway::{
    Abilities, ChatRequest, GatewayError, Part, Price, Reply, Stop, ToolCall, Usage,
};
use acw_tools::Context;
use serde_json::{Value, json};

/// The staged workspace of a run: what each call made, in order.
#[derive(Default)]
struct Bench {
    staged: Vec<String>,
    /// The parts whose checks fail.
    bad: Vec<&'static str>,
    /// The sizes that cannot be changed once something uses them.
    stuck: Vec<&'static str>,
    stop: Option<Cause>,
    /// The calls that ran with the user's click.
    clicked: Vec<String>,
    /// The parts each summary showed.
    summaries: Vec<Vec<String>>,
    /// The mark every look and every question about changes went by.
    since: std::cell::RefCell<Vec<usize>>,
    /// The calls each look was about.
    looked: Vec<Vec<Range<usize>>>,
}

impl Host for Bench {
    fn run(&mut self, _: &Context, call: &ToolCall, confirmed: bool) -> Option<Answered> {
        if confirmed {
            self.clicked.push(call.name.clone());
        }
        let mut envelope = json!({ "ok": true, "measure": {}, "warnings": [], "affected": [] });
        if let Some(part) = call.input["part"].as_str() {
            self.staged.push(part.to_string());
            // A feature written with a size uses it.
            if let Some(size) = call.input["size"].as_str() {
                self.staged.push(format!("uses {size}"));
            }
            envelope["affected"] = json!([part]);
            envelope["change"] = json!({ "ops": [] });
        }
        Some(Answered::plain(envelope))
    }

    fn verify(&mut self, plan: &PlanInput, depth: Depth, _: Option<&[String]>) -> Verdict {
        let status = |a: &Assertion| {
            let part = a.part.as_ref().map_or("", |part| part.as_str());
            match depth {
                Depth::Quick => Status::Pending,
                _ if self.bad.contains(&part) => Status::Failed,
                _ if self.staged.iter().any(|made| made == part) => Status::Passed,
                _ => Status::Failed,
            }
        };
        let asserted = plan
            .assertions
            .iter()
            .map(|a| check(a.id.as_str(), status(a)));
        let mut checks: Vec<Check> = asserted.collect();
        if depth != Depth::Quick {
            let sizes = plan.key_sizes();
            let unused = match depth {
                Depth::Stage => Status::Pending,
                _ => Status::Failed,
            };
            checks.extend(sizes.map(|p| self.size(p.name.as_str(), unused)));
        }
        Verdict { checks }
    }

    fn sizes(&mut self, names: &[String], depth: Depth) -> Vec<Check> {
        let unused = match depth {
            Depth::Full => Status::Warned,
            _ => Status::Pending,
        };
        names.iter().map(|name| self.size(name, unused)).collect()
    }

    fn measure(&mut self, _: &[Assertion]) -> Vec<Check> {
        Vec::new()
    }

    fn confirm(&mut self, _: &Context, call: &ToolCall) -> Option<Confirm> {
        ["delete_part", "set_target"]
            .contains(&call.name.as_str())
            .then_some(Confirm::Risky)
    }

    fn is_approved(&self, plan: &PlanInput, call: &ToolCall) -> bool {
        let field = |name: &str| call.input[name].as_str();
        call.name == "set_target"
            && field("part").is_some_and(|part| plan.material_of(part) == field("material"))
    }

    fn stopped(&self) -> Option<Cause> {
        self.stop
    }

    fn look(&mut self, pieces: &[Range<usize>]) -> Option<Look> {
        let last = pieces.last().map_or(0, |calls| calls.start);
        self.since.borrow_mut().push(last);
        self.looked.push(pieces.to_vec());
        None
    }

    fn mark(&self) -> usize {
        self.staged.len()
    }

    fn back_to(&mut self, _: &Context, mark: usize) -> bool {
        self.staged.truncate(mark);
        true
    }

    fn changed(&self, since: usize) -> bool {
        self.since.borrow_mut().push(since);
        self.staged.len() > since
    }

    fn summary(&mut self) -> Option<Summary> {
        self.summaries.push(self.staged.clone());
        Some(Summary {
            features: json!({ "parts": self.staged }),
            ..Summary::default()
        })
    }
}

impl Bench {
    /// As the core's Verify: a size that nothing uses is `unused`.
    fn size(&self, name: &str, unused: Status) -> Check {
        let uses = format!("uses {name}");
        let status = if !self.staged.contains(&uses) {
            unused
        } else if self.stuck.contains(&name) {
            Status::Failed
        } else {
            Status::Passed
        };
        let mut check = check(&format!("parameters.{name}"), status);
        check.detail =
            (status == Status::Pending).then(|| format!("nothing uses {name} yet: a later stage"));
        check
    }
}

fn check(id: &str, status: Status) -> Check {
    Check {
        id: id.into(),
        status,
        measured_mm: None,
        detail: None,
    }
}

const USAGE: Usage = Usage {
    input_tokens: 1_000,
    output_tokens: 100,
    cache_read_tokens: 0,
    cache_write_tokens: 0,
};

fn replying(calls: &[(&str, Value)]) -> Outcome {
    let content = calls.iter().enumerate().map(|(n, (name, input))| {
        Part::ToolCall(ToolCall {
            id: format!("call-{n}"),
            name: (*name).into(),
            input: input.clone(),
        })
    });
    Outcome::Ended(Reply {
        stop: if calls.is_empty() {
            Stop::End
        } else {
            Stop::ToolUse
        },
        usage: USAGE,
        content: content.collect(),
        thought: false,
    })
}

fn assertion(part: &str) -> Value {
    json!({ "id": format!("{part}_long"), "kind": "size", "part": part, "axis": "X", "min_mm": 1 })
}

/// A trailer: what its parts share, then three parts. The bed stands on the
/// frame, and the hitch by itself.
fn trailer() -> Value {
    json!({
        "steps": ["The sizes and the axle", "The frame", "The bed", "The hitch"],
        "stages": [
            { "id": "layout", "builds": "The axle and the sizes", "parts": ["axle"],
              "call_count": 8 },
            { "id": "frame", "builds": "The frame", "parts": ["frame"], "needs": ["layout"],
              "call_count": 12 },
            { "id": "bed", "builds": "The bed on the frame", "parts": ["bed"],
              "needs": ["layout", "frame"], "call_count": 10 },
            { "id": "hitch", "builds": "The hitch", "parts": ["hitch"], "needs": ["layout"],
              "call_count": 10 }
        ],
        "assertions": [assertion("frame"), assertion("bed"), assertion("hitch")]
    })
}

fn stage_plan(part: &str) -> Value {
    json!({ "steps": [format!("Make the {part}")], "assertions": [assertion(part)] })
}

/// The conversation of one test, with its script.
struct Script {
    chat: Conversation,
    host: Bench,
    /// The reply under way, with its request.
    next: Option<(u64, ChatRequest)>,
}

const LIMITS: RunLimits = RunLimits {
    minutes: 60,
    cost_usd: 8.0,
};

impl Script {
    /// The plan `plan` waits for approval.
    fn planned(plan: &Value) -> Self {
        let mut chat = Conversation::starting_at(1);
        chat.set_price(Some(Price {
            input_usd_per_mtok: 10.0,
            output_usd_per_mtok: 0.0,
            cache_read_usd_per_mtok: 10.0,
            cache_write_usd_per_mtok: 10.0,
            long_prompt: None,
        }));
        let next = chat.send("Build me a trailer.", vec![]).unwrap();
        let mut script = Self {
            chat,
            host: Bench::default(),
            next: Some(next),
        };
        script.says(&[("submit_plan", plan.clone())]);
        assert_eq!(script.chat.waiting(), Some(Waiting::Approval));
        script
    }

    /// The plan of the trailer, approved as a run.
    fn trailer() -> Self {
        let mut script = Self::planned(&trailer());
        script.approve(LIMITS, &[]);
        script
    }

    fn approve(&mut self, limits: RunLimits, asked: &[Asked]) {
        let plan = self.chat.plans()[0].reply;
        self.next = self
            .chat
            .approve_run(plan, None, limits, asked, vec![], &mut self.host)
            .unwrap();
    }

    fn ends(&mut self, outcome: Outcome) -> &mut Self {
        let (id, _) = self.next.take().expect("a reply is under way");
        self.next = match self.chat.finish(id, String::new(), outcome, &mut self.host) {
            Finished::Next { id, request } => Some((id, request)),
            Finished::Idle => None,
            other => panic!("{other:?}"),
        };
        self
    }

    /// The model's next reply makes `calls`.
    fn says(&mut self, calls: &[(&str, Value)]) -> &mut Self {
        self.ends(replying(calls))
    }

    /// The model plans a stage and builds `part` in it.
    fn builds(&mut self, part: &str) -> &mut Self {
        self.says(&[("submit_plan", stage_plan(part))]);
        self.says(&[("create_part", json!({ "part": part }))]);
        self.says(&[])
    }

    fn states(&self) -> Vec<StageState> {
        let run = self.chat.runs().last().unwrap();
        run.stages.iter().map(|stage| stage.state).collect()
    }

    /// The texts of the request under way, the model's calls left out.
    fn asked(&self) -> String {
        let (_, request) = self.next.as_ref().unwrap();
        let parts = request.messages.iter().flat_map(|m| &m.parts);
        let texts = parts.filter_map(|part| match part {
            Part::Text(text) => Some(text.as_str()),
            _ => None,
        });
        texts.collect::<Vec<_>>().join("\n")
    }

    /// Whether the request under way offers questions to the user.
    fn may_ask(&self) -> bool {
        let (_, request) = self.next.as_ref().unwrap();
        request
            .tools
            .iter()
            .any(|tool| tool.name == "ask_questions")
    }
}

use StageState::{Accepted, Asked as Asking, Built, Failed, LeftOut, Paused, Rejected, Working};

/// F-215: one approval, then the stages follow one another without a click,
/// each on top of the ones before it. The user then decides on each.
#[test]
fn an_approved_plan_builds_its_stages_one_after_the_other() {
    let mut run = Script::trailer();
    assert_eq!(run.states()[..2], [Working, StageState::Waiting]);
    assert_eq!(run.chat.phase(), Phase::Clarify);
    let first = run.asked();
    assert!(first.contains("Build me a trailer."), "{first}");
    assert!(first.contains("Stage 1 of 4, layout: The axle and the sizes"));
    assert!(first.contains("Still to come, and not yours to build now: frame, bed, hitch."));

    run.builds("axle");
    assert_eq!(run.states()[..2], [Built, Working]);
    let second = run.asked();
    assert!(
        second.contains("Stage 2 of 4, frame: The frame"),
        "{second}"
    );
    assert!(
        second.contains("{\"parts\":[\"axle\"]}"),
        "the model as it is now: {second}"
    );
    assert!(
        !second.contains("Stage 1 of 4"),
        "nothing of the stage before: {second}"
    );

    run.builds("frame").builds("bed").builds("hitch");
    assert!(run.next.is_none());
    assert_eq!(run.chat.waiting(), Some(Waiting::Run));
    assert_eq!(run.states(), [Built; 4]);
    let waits = run.chat.run_waiting().unwrap();
    assert_eq!(waits.pause, None);
    let calls: Vec<_> = waits.stages.iter().map(|s| s.calls.clone()).collect();
    assert_eq!(calls, [0..1, 1..2, 2..3, 3..4]);
    assert!(waits.verdict.as_ref().unwrap().passed(), "the whole plan");
    assert_eq!(waits.tokens, 4 * 3 * 1_100);
    assert_eq!(run.host.summaries.len(), 4, "one for each stage");
    // Each stage looks at its own changes alone, and is asked for them.
    assert_eq!(*run.host.since.borrow(), [0, 0, 1, 1, 2, 2, 3, 3]);

    // The change waits, so a message does too.
    assert_eq!(
        run.chat.send("And?", vec![]),
        Err(AgentError::ReviewWaiting)
    );
    run.chat.decide_run(&[0, 1, 3]).unwrap();
    assert_eq!(run.states(), [Accepted, Accepted, Rejected, Accepted]);
    let cards: Vec<_> = run.chat.plans().iter().map(|p| p.state).collect();
    assert_eq!(
        cards,
        [
            PlanState::Accepted,
            PlanState::Accepted,
            PlanState::Accepted,
            PlanState::Rejected,
            PlanState::Accepted
        ]
    );
    assert_eq!(run.chat.waiting(), None);

    // Afterwards the model reads what came of it, and not the four stages.
    run.next = Some(run.chat.send("Thanks. Now paint it.", vec![]).unwrap());
    let later = run.asked();
    assert!(
        later.contains("3. bed built, and the user rejected it"),
        "{later}"
    );
    assert!(!later.contains("[A note of the app]"), "{later}");
    let (_, request) = run.next.as_ref().unwrap();
    assert_eq!(
        request.messages.len(),
        3,
        "the request, the plan, the message"
    );
}

/// The plan of a stage that sets `sizes` beside the part it makes.
fn plan_with_sizes(part: &str, sizes: &[&str]) -> Value {
    let mut plan = stage_plan(part);
    let sizes = sizes
        .iter()
        .map(|name| json!({ "name": name, "value": "40 mm" }));
    plan["parameters"] = sizes.collect();
    plan
}

/// How the key size `name` stands on the card of the stage `n`.
fn size_on(run: &Script, n: usize, name: &str) -> Option<Status> {
    let plan = run.chat.runs().last().unwrap().stages[n].plan;
    let card = run.chat.plans().iter().find(|p| Some(p.reply) == plan);
    let id = format!("parameters.{name}");
    let checks = &card.unwrap().verdict.as_ref().unwrap().checks;
    checks.iter().find(|c| c.id == id).map(|c| c.status)
}

/// F-215, F-102: a stage may set the sizes that only later ones use. They
/// wait, the stage that uses one is measured with it, and what nothing uses
/// in the end is a warning that stops no stage.
#[test]
fn the_sizes_of_a_stage_wait_for_the_later_ones() {
    let mut run = Script::trailer();
    let sizes = ["frame_length", "bed_width", "spare"];
    run.says(&[("submit_plan", plan_with_sizes("axle", &sizes))]);
    run.says(&[("create_part", json!({ "part": "axle" }))]);
    run.says(&[]);
    assert_eq!(run.states()[..2], [Built, Working], "no repair, no stop");
    assert!(run.chat.runs()[0].stages[0].sound);
    for size in sizes {
        assert_eq!(size_on(&run, 0, size), Some(Status::Pending), "{size}");
    }
    let note = run.asked();
    assert!(
        note.contains("nothing uses yet: bed_width, frame_length, spare."),
        "{note}"
    );

    // The frame is the first to use its length, and has the answer as well.
    run.says(&[("submit_plan", stage_plan("frame"))]);
    let frame = json!({ "part": "frame", "size": "frame_length" });
    run.says(&[("create_part", frame)]);
    run.says(&[]);
    assert_eq!(size_on(&run, 0, "frame_length"), Some(Status::Passed));
    assert_eq!(size_on(&run, 1, "frame_length"), Some(Status::Passed));
    assert_eq!(size_on(&run, 1, "spare"), None, "not its own");
    assert!(run.asked().contains("nothing uses yet: bed_width, spare."));

    // A bed that cannot follow its width hears of it while it can mend it.
    run.host.stuck = vec!["bed_width"];
    run.says(&[("submit_plan", stage_plan("bed"))]);
    run.says(&[("create_part", json!({ "part": "bed", "size": "bed_width" }))]);
    run.says(&[]);
    assert_eq!(run.states()[2], Working);
    assert!(run.asked().contains("parameters.bed_width: failed"));
    run.host.stuck.clear();
    run.says(&[("create_part", json!({ "part": "bed" }))]);
    run.says(&[]);

    run.builds("hitch");
    assert_eq!(run.states(), [Built; 4]);
    assert_eq!(size_on(&run, 0, "bed_width"), Some(Status::Passed));
    assert_eq!(size_on(&run, 0, "spare"), Some(Status::Warned));
    let stages = &run.chat.runs()[0].stages;
    assert!(stages.iter().all(|stage| stage.sound));
}

/// A size that cannot be changed is the failure of the stage that is the first
/// to use it. The stages that do not need that one go on.
#[test]
fn a_size_that_stays_stuck_fails_one_stage() {
    let mut run = Script::trailer();
    run.says(&[("submit_plan", plan_with_sizes("axle", &["bed_width"]))]);
    run.says(&[("create_part", json!({ "part": "axle" }))]);
    run.says(&[]);
    run.host.stuck = vec!["bed_width"];
    run.says(&[("submit_plan", stage_plan("frame"))]);
    let frame = json!({ "part": "frame", "size": "bed_width" });
    run.says(&[("create_part", frame)]);
    // It tries as often as it may, and leaves it.
    while run.states()[1] == Working {
        run.says(&[]);
    }
    assert_eq!(run.states()[1], Built);
    assert_eq!(size_on(&run, 0, "bed_width"), Some(Status::Warned));
    assert_eq!(size_on(&run, 1, "bed_width"), Some(Status::Failed));

    // The bed stands on the frame, and the hitch does not.
    run.builds("hitch");
    assert_eq!(run.states()[2..], [LeftOut, Built]);
    assert_eq!(size_on(&run, 3, "bed_width"), None);
    let stages = &run.chat.runs()[0].stages;
    assert!(stages[0].sound && !stages[1].sound && stages[3].sound);
}

/// A run that is decided before its last stage has no later one either: what
/// waited for it says so.
#[test]
fn no_size_waits_after_a_run_is_decided() {
    let mut run = Script::trailer();
    run.says(&[("submit_plan", plan_with_sizes("axle", &["bed_width"]))]);
    run.says(&[("create_part", json!({ "part": "axle" }))]);
    run.says(&[]);
    run.says(&[("submit_plan", stage_plan("frame"))]);
    run.ends(Outcome::Stopped(Cause::User));
    assert_eq!(size_on(&run, 0, "bed_width"), Some(Status::Pending));
    run.chat.decide_run(&[0]).unwrap();
    assert_eq!(size_on(&run, 0, "bed_width"), Some(Status::Warned));
    let plan = run.chat.runs()[0].stages[0].plan;
    let card = run.chat.plans().iter().find(|p| Some(p.reply) == plan);
    let checks = &card.unwrap().verdict.as_ref().unwrap().checks;
    let said = checks
        .iter()
        .find_map(|c| c.size().and(c.detail.as_deref()));
    assert_eq!(
        said,
        Some("nothing uses bed_width, so changing it moves nothing")
    );
}

/// F-102: nothing comes after the last stage, so a size it sets itself and
/// does not use fails there.
#[test]
fn the_last_stage_leaves_no_size_to_a_later_one() {
    let mut run = Script::trailer();
    run.builds("axle").builds("frame").builds("bed");
    run.says(&[("submit_plan", plan_with_sizes("hitch", &["ball"]))]);
    run.says(&[("create_part", json!({ "part": "hitch" }))]);
    run.says(&[]);
    assert_eq!(run.states()[3], Working);
    let text = run.asked();
    assert!(text.contains("parameters.ball: failed"), "{text}");
}

/// NF-12, F-209: a stage's plan is approved by the app, and the model hears
/// that it was not the user. A call that asks for a click still waits for it.
#[test]
fn a_stage_has_no_more_rights_than_a_request() {
    let mut run = Script::trailer();
    run.says(&[("submit_plan", stage_plan("axle"))]);
    assert_eq!(run.chat.phase(), Phase::Act);
    let text = run.asked();
    assert!(
        text.contains("The app approved your plan as it is."),
        "{text}"
    );
    run.says(&[("delete_part", json!({ "part": "old" }))]);
    assert_eq!(run.chat.waiting(), Some(Waiting::Confirmation));
    assert!(run.host.staged.is_empty());
    assert_eq!(run.states()[0], Working);
    // Declined: the stage goes on.
    let finished = run.chat.confirm(false, &mut run.host).unwrap();
    let Finished::Next { id, request } = finished else {
        panic!("{finished:?}");
    };
    run.next = Some((id, request));
    run.says(&[("create_part", json!({ "part": "axle" }))]);
    run.says(&[]);
    assert_eq!(run.states()[..2], [Built, Working]);
}

/// A plan with what the part `part` is printed in.
fn printed_in(mut plan: Value, part: &str, material: &str) -> Value {
    let id = format!("{part}_material");
    let fits = json!({ "id": id, "kind": "fits_target", "part": part, "material": material });
    plan["assertions"].as_array_mut().unwrap().push(fits);
    plan
}

/// F-209, F-215: a material that the plan the user approved names is set
/// without a click in every stage. One that only a stage's own plan names
/// waits for it: the app approved that one. So does every one of a run that
/// somebody else approved (NF-12).
#[test]
fn a_material_of_the_approved_plan_needs_no_click() {
    let set = |part: &str, material: &str| {
        let input = json!({ "part": part, "material": material });
        vec![("set_target", input)]
    };
    let mut run = Script::planned(&printed_in(trailer(), "frame", "asa"));
    run.approve(LIMITS, &[]);
    run.builds("axle");
    let of_the_stage = printed_in(stage_plan("frame"), "axle", "petg");
    run.says(&[("submit_plan", of_the_stage)]);
    run.says(&set("frame", "asa"));
    assert_eq!(run.chat.waiting(), None);
    assert_eq!(run.host.clicked, ["set_target"], "as if the user clicked");
    run.says(&set("axle", "petg"));
    assert_eq!(run.chat.waiting(), Some(Waiting::Confirmation));

    for origin in [Origin::Elsewhere, Origin::Unknown] {
        let mut run = Script::planned(&printed_in(trailer(), "frame", "asa"));
        run.approve(LIMITS, &[]);
        run.chat.set_origin(origin);
        run.builds("axle");
        run.says(&[("submit_plan", stage_plan("frame"))]);
        run.says(&set("frame", "asa"));
        assert_eq!(run.chat.waiting(), Some(Waiting::Confirmation));
    }
}

/// The same for a plan that is built in one go, and for what the user changed
/// in it before they approved it.
#[test]
fn the_plan_counts_as_the_user_approved_it() {
    let plan = printed_in(stage_plan("frame"), "frame", "asa");
    let edited = printed_in(stage_plan("frame"), "frame", "petg");
    for (version, waits) in [(None, None), (Some(edited), Some(Waiting::Confirmation))] {
        let mut build = Script::planned(&plan);
        let reply = build.chat.plans()[0].reply;
        let version = version.map(|plan| serde_json::from_value(plan).unwrap());
        build.next = Some(build.chat.approve(reply, version, vec![]).unwrap());
        build.says(&[("set_target", json!({ "part": "frame", "material": "asa" }))]);
        assert_eq!(build.chat.waiting(), waits);
    }
}

/// A stage that asks waits, with those that need it. The others go on, and
/// the answer can come at any time.
#[test]
fn a_question_waits_and_the_rest_goes_on() {
    let question = json!({ "questions": [
        { "question": "How long is the frame?", "default": "200 mm", "options": ["300 mm"] }
    ] });
    let mut run = Script::trailer();
    run.builds("axle");
    run.says(&[("ask_questions", question.clone())]);
    // The bed needs the frame, so the hitch comes next.
    assert_eq!(run.states(), [Built, Asking, StageState::Waiting, Working]);
    assert!(run.asked().contains("Stage 4 of 4, hitch"));
    run.builds("hitch");
    assert_eq!(run.chat.waiting(), Some(Waiting::Run));
    let waits = run.chat.run_waiting().unwrap();
    assert!(!waits.can_go_on(), "the answer comes first");
    assert_eq!(
        waits.stages[1].questions[0].question,
        "How long is the frame?"
    );
    assert_eq!(waits.verdict, None, "a plan with a stage still to come");

    assert_eq!(
        run.chat.answer_stage(2, &[None], &mut run.host),
        Err(AgentError::NoQuestions)
    );
    run.next = run
        .chat
        .answer_stage(1, &[Some("300 mm".into())], &mut run.host)
        .unwrap();
    assert_eq!(run.states(), [Built, Working, StageState::Waiting, Built]);
    assert_eq!(run.chat.phase(), Phase::Plan);
    let text = run.asked();
    assert!(text.contains("How long is the frame?\n   300 mm"), "{text}");
    run.builds("frame").builds("bed");
    assert_eq!(run.states(), [Built; 4]);
    let waits = run.chat.run_waiting().unwrap();
    assert!(waits.verdict.is_some());
    let order: Vec<usize> = waits.pieces_in_order().iter().map(|(n, _)| *n).collect();
    assert_eq!(order, [0, 3, 1, 2], "the hitch came first");

    // While another stage works, the answer only takes its place in the row.
    let mut run = Script::trailer();
    run.builds("axle");
    run.says(&[("ask_questions", question)]);
    let started = run.chat.answer_stage(1, &[None], &mut run.host).unwrap();
    assert_eq!(started, None);
    run.builds("hitch");
    assert!(run.asked().contains("Stage 2 of 4, frame"));
}

/// A question the project plan has open keeps the stage of its part from
/// starting, at no cost (F-901).
#[test]
fn an_open_question_of_the_project_plan_puts_a_stage_aside() {
    let mut run = Script::planned(&trailer());
    run.approve(LIMITS, &[wheels(&[0])]);
    // Every other stage needs the first.
    assert!(run.next.is_none());
    assert_eq!(run.states()[..2], [Asking, StageState::Waiting]);
    assert_eq!(run.chat.waiting(), Some(Waiting::Run));
    assert_eq!(run.chat.run_waiting().unwrap().tokens, 0);
    run.next = run.chat.answer_stage(0, &[None], &mut run.host).unwrap();
    assert!(
        run.asked()
            .contains("Which wheels?\n   60 mm (your default)")
    );
}

/// The open question of the project plan about the wheels, which the stages at
/// `stages` wait for.
fn wheels(stages: &[usize]) -> Asked {
    Asked {
        stages: stages.to_vec(),
        question: Question {
            question: "Which wheels?".into(),
            default: "60 mm".into(),
            options: Vec::new(),
            planned: Some("wheels".into()),
        },
        answer: None,
    }
}

/// What the stage `n` was built with, as it goes into the project plan.
fn answers_of(run: &Script, n: usize) -> Vec<(String, String)> {
    let answers = run.chat.runs()[0].planned_answers(n);
    answers
        .map(|(id, given)| (id.to_string(), given.answer.clone()))
        .collect()
}

/// A question that holds up parts of two stages is asked once, holds both,
/// and both are built with the answer (F-901).
#[test]
fn a_question_of_the_project_plan_holds_every_stage_it_is_about() {
    let mut run = Script::planned(&trailer());
    run.approve(LIMITS, &[wheels(&[1, 3])]);
    run.builds("axle");
    // The hitch needs nothing of the frame, but its answer is not there.
    assert!(run.next.is_none());
    assert_eq!(run.states()[1], Asking);
    assert_eq!(run.states()[2..], [StageState::Waiting; 2]);
    let waits = run.chat.run_waiting().unwrap();
    assert!(!waits.can_go_on());
    assert!(waits.stages[3].questions.is_empty());
    assert!(waits.verdict.is_none());
    assert!(answers_of(&run, 1).is_empty());

    let given = [Some(" 70 mm ".to_string())];
    run.next = run.chat.answer_stage(1, &given, &mut run.host).unwrap();
    let answer = "Which wheels?\n   70 mm";
    assert!(run.asked().contains(answer), "{}", run.asked());
    // The plan's question takes none of the stage's own round (F-203).
    assert!(run.may_ask());
    run.builds("frame");
    assert!(!run.asked().contains(answer), "{}", run.asked());
    run.builds("bed");
    assert!(run.asked().contains("Stage 4 of 4, hitch"));
    assert!(run.asked().contains(answer), "{}", run.asked());
    assert!(run.may_ask());
    run.builds("hitch");
    assert_eq!(run.states(), [Built; 4]);
    for n in [1, 3] {
        assert_eq!(answers_of(&run, n), [("wheels".into(), "70 mm".into())]);
    }
    for n in [0, 2] {
        assert!(answers_of(&run, n).is_empty());
    }
}

/// When the stage that asks for all is left out, another one that waits for
/// the answer asks: otherwise nobody would, and the run could not go on.
#[test]
fn a_question_passes_on_when_the_stage_that_asks_it_is_left_out() {
    let mut run = Script::planned(&trailer());
    run.approve(LIMITS, &[wheels(&[2, 3])]);
    run.builds("axle");
    assert_eq!(run.states()[2..], [Asking, StageState::Waiting]);
    run.host.bad = vec!["frame"];
    run.builds("frame").says(&[]).says(&[]);
    assert_eq!(run.states(), [Built, Built, LeftOut, Asking]);
    assert_eq!(run.chat.waiting(), Some(Waiting::Run));
    run.next = run.chat.answer_stage(3, &[None], &mut run.host).unwrap();
    run.builds("hitch");
    assert_eq!(run.states(), [Built, Built, LeftOut, Built]);
    assert_eq!(answers_of(&run, 3), [("wheels".into(), "60 mm".into())]);
}

/// A question the model asks is none of the project plan, so its answer goes
/// nowhere but into the stage.
#[test]
fn what_the_model_asks_is_not_for_the_project_plan() {
    let mut run = Script::planned(&trailer());
    run.approve(LIMITS, &[wheels(&[0])]);
    run.next = run.chat.answer_stage(0, &[None], &mut run.host).unwrap();
    run.builds("axle");
    let question = json!({ "questions": [
        { "question": "How long is it?", "default": "300 mm", "options": [] }
    ] });
    run.says(&[("ask_questions", question)]);
    assert_eq!(run.states()[1], Asking);
    run.builds("hitch");
    run.next = run.chat.answer_stage(1, &[None], &mut run.host).unwrap();
    assert!(!run.may_ask(), "it asked once (F-203)");
    run.builds("frame");
    assert_eq!(run.chat.runs()[0].stages[1].answers.len(), 1);
    assert!(answers_of(&run, 1).is_empty());
    assert_eq!(answers_of(&run, 0).len(), 1);
}

/// The model's reply reaches its token limit.
fn cut_off() -> Outcome {
    Outcome::Ended(Reply {
        stop: Stop::MaxTokens,
        usage: USAGE,
        content: Vec::new(),
        thought: false,
    })
}

/// A stage the model has no plan for is over, and those that need it are left
/// out. One whose checks fail stays for the user, and nothing is built on it.
#[test]
fn a_stage_that_fails_takes_only_what_needs_it() {
    let mut run = Script::trailer();
    run.builds("axle");
    // A stage that only talks has no plan.
    run.says(&[]);
    assert_eq!(run.states(), [Built, Failed, LeftOut, Working]);
    let stages = &run.chat.run().unwrap().stages;
    assert_eq!(stages[1].failure, Some(Failure::NoPlan));
    let text = run.asked();
    assert!(
        text.contains("Not there, since it could not be built: frame, bed."),
        "{text}"
    );

    let mut run = Script::trailer();
    run.builds("axle");
    run.host.bad = vec!["frame"];
    run.builds("frame").says(&[]).says(&[]);
    assert_eq!(run.states(), [Built, Built, LeftOut, Working]);
    let stages = &run.chat.run().unwrap().stages;
    assert!(stages[0].sound && !stages[1].sound);
    run.builds("hitch");
    // What it built waits all the same.
    let built: Vec<usize> = run.chat.run_waiting().unwrap().built().collect();
    assert_eq!(built, [0, 1, 3]);
}

/// F-209, ACW-277: a stage that stops before its end keeps what it built and
/// waits for the user, and so do the stages that need it. The others are
/// built meanwhile, and the stage goes on after them.
#[test]
fn a_stage_that_stops_waits_with_what_it_built_and_goes_on() {
    let mut run = Script::trailer();
    run.builds("axle");
    run.says(&[("submit_plan", stage_plan("frame"))]);
    run.says(&[("create_part", json!({ "part": "frame" }))]);
    run.ends(cut_off());
    assert_eq!(run.host.staged, ["axle", "frame"], "nothing is taken back");
    assert_eq!(run.states(), [Built, Paused, StageState::Waiting, Working]);
    let stages = &run.chat.run().unwrap().stages;
    assert_eq!(stages[1].failure, Some(Failure::CutOff));
    let text = run.asked();
    assert!(
        text.contains("Begun, and waiting for the user: frame. Leave their parts as they are."),
        "{text}"
    );
    run.builds("hitch");

    // No click is needed for the rest, and none of the limits is passed
    // without one.
    assert!(run.next.is_none());
    let waits = run.chat.run_waiting().expect("it waits");
    assert_eq!((waits.pause, waits.can_go_on()), (None, true));
    assert_eq!(waits.verdict, None, "the whole is not there to measure");
    assert_eq!(waits.built().collect::<Vec<_>>(), [0, 1, 3]);
    let card = |run: &Script| {
        let plan = run.chat.runs()[0].stages[1].plan;
        let card = run.chat.plans().iter().find(|p| Some(p.reply) == plan);
        card.unwrap().clone()
    };
    assert_eq!(card(&run).pause, Some(Pause::CutOff));
    assert!(
        card(&run).verdict.unwrap().passed(),
        "as far as it is built"
    );

    // It goes on with its own words in view and none of the other stage's.
    run.next = run.chat.go_on(&mut run.host).unwrap();
    assert_eq!(run.states(), [Built, Working, StageState::Waiting, Built]);
    let text = run.asked();
    for said in [
        "Stage 2 of 4, frame",
        "The user lets the build of this plan go on:\n{\"steps\":[\"Make the frame\"]",
        "What you built before is still there",
        "your reply was cut off at its token limit",
        "{\"parts\":[\"axle\",\"frame\",\"hitch\"]}",
    ] {
        assert!(text.contains(said), "{said}: {text}");
    }
    assert!(!text.contains("Stage 4 of 4, hitch"), "{text}");
    assert_eq!(card(&run).pause, None);
    run.says(&[("add_hole", json!({ "part": "frame" }))]);
    run.says(&[]);
    // F-206: it looks at what it built before the hitch too.
    assert_eq!(run.host.looked.last().unwrap(), &[1..2, 3..4]);
    assert_eq!(run.states(), [Built, Built, Working, Built]);
    assert_eq!(run.chat.run().unwrap().stages[1].failure, None);
    run.builds("bed");
    assert_eq!(run.states(), [Built; 4]);
    let waits = run.chat.run_waiting().unwrap();
    assert!(waits.verdict.as_ref().unwrap().passed(), "the whole plan");
    assert_eq!(
        waits.pieces_in_order(),
        [(0, 0..1), (1, 1..2), (3, 2..3), (1, 3..4), (2, 4..5)],
        "the frame is there twice"
    );
}

/// What a stage built until it stopped can be kept or rejected as it is. It
/// does not read as done.
#[test]
fn what_a_stopped_stage_built_is_kept_or_rejected() {
    let waits = || {
        let mut run = Script::trailer();
        run.builds("axle");
        run.says(&[("submit_plan", stage_plan("frame"))]);
        run.says(&[("create_part", json!({ "part": "frame" }))]);
        run.ends(cut_off());
        run.builds("hitch");
        run
    };
    let mut run = waits();
    run.chat.decide_run(&[0, 1, 3]).unwrap();
    assert_eq!(run.states(), [Accepted, Accepted, LeftOut, Accepted]);
    assert_eq!(run.chat.runs()[0].stages[1].failure, Some(Failure::CutOff));
    run.next = Some(run.chat.send("And now?", vec![]).unwrap());
    let text = run.asked();
    assert!(
        text.contains("2. frame begun, and the user kept what was built of it"),
        "{text}"
    );

    let mut run = waits();
    run.chat.decide_run(&[0]).unwrap();
    assert_eq!(run.states(), [Accepted, Rejected, LeftOut, Rejected]);
}

/// A stage that stops before it built anything waits as well, and starts anew
/// with the reason.
#[test]
fn a_stage_that_stops_in_its_plan_starts_anew() {
    let mut run = Script::trailer();
    run.builds("axle");
    run.ends(cut_off());
    assert_eq!(run.states(), [Built, Paused, StageState::Waiting, Working]);
    run.builds("hitch");
    let waits = run.chat.run_waiting().unwrap();
    assert_eq!(waits.built().collect::<Vec<_>>(), [0, 3], "nothing to keep");
    assert!(waits.can_go_on());
    let mut ended = Script {
        chat: run.chat.clone(),
        host: Bench::default(),
        next: None,
    };
    ended.chat.decide_run(&[0, 3]).unwrap();
    assert_eq!(ended.states(), [Accepted, Failed, LeftOut, Accepted]);

    run.next = run.chat.go_on(&mut run.host).unwrap();
    let text = run.asked();
    assert!(text.contains("Stage 2 of 4, frame"), "{text}");
    assert!(
        text.contains("You tried this stage before, and nothing was built. It had stopped because"),
        "{text}"
    );
    run.builds("frame").builds("bed");
    assert_eq!(run.states(), [Built; 4]);
}

/// F-307: a model with a smaller window may not hold what the stage has to
/// read to go on. It waits as before, with the reason.
#[test]
fn a_stage_that_cannot_go_on_waits_as_before() {
    let mut run = Script::trailer();
    run.builds("axle");
    let mut long = stage_plan("frame");
    long["steps"] = json!(["A frame, and more of it. ".repeat(3_000)]);
    run.says(&[("submit_plan", long)]);
    run.says(&[("create_part", json!({ "part": "frame" }))]);
    run.ends(cut_off());
    run.builds("hitch");
    run.chat.set_abilities(Abilities {
        context_tokens: Some(20_000),
        ..Abilities::default()
    });
    assert_eq!(run.chat.go_on(&mut run.host), Ok(None));
    assert_eq!(run.states()[1], Paused);
    assert_eq!(run.host.staged, ["axle", "frame", "hitch"]);
    let plan = run.chat.runs()[0].stages[1].plan;
    let card = run.chat.plans().iter().find(|p| Some(p.reply) == plan);
    let Some(Pause::Limit(reached)) = card.unwrap().pause else {
        panic!("{card:?}");
    };
    assert_eq!(reached.limit, Limit::Window);
    assert!(run.chat.run_waiting().unwrap().can_go_on());
}

/// F-209: Stop ends the run at once. What was finished stays, and so does what
/// the stage under way had built: "Go on" goes on with it.
#[test]
fn a_stop_keeps_the_finished_stages() {
    let mut run = Script::trailer();
    run.builds("axle");
    run.says(&[("submit_plan", stage_plan("frame"))]);
    run.says(&[("create_part", json!({ "part": "frame" }))]);
    run.ends(Outcome::Stopped(Cause::User));
    assert!(run.next.is_none());
    assert_eq!(run.chat.waiting(), Some(Waiting::Run));
    assert_eq!(run.host.staged, ["axle", "frame"]);
    assert_eq!(run.states()[..2], [Built, Paused]);
    let waits = run.chat.run_waiting().unwrap();
    assert_eq!(
        (waits.pause, waits.can_go_on()),
        (Some(Pause::Stopped), true)
    );
    assert_eq!(waits.stages[1].failure, Some(Failure::Stopped));
    run.next = run.chat.go_on(&mut run.host).unwrap();
    assert!(run.asked().contains("the user stopped it"));
    run.says(&[]);
    assert_eq!(run.states()[..3], [Built, Built, Working]);
    let calls = &run.chat.run().unwrap().stages[1].calls;
    assert_eq!(*calls, 1..2, "in one piece: nothing came between");

    // A provider that fails stops the run the same way.
    let error = GatewayError::Provider {
        status: 401,
        message: "no key".into(),
    };
    run.ends(Outcome::Failed(error));
    let waits = run.chat.run_waiting().unwrap();
    assert_eq!(
        (waits.pause, waits.can_go_on()),
        (Some(Pause::Failed), true)
    );
    // The user may end it here: the rest was never built.
    run.chat.decide_run(&[0, 1]).unwrap();
    assert_eq!(run.states(), [Accepted, Accepted, LeftOut, LeftOut]);
    assert_eq!(run.chat.runs()[0].state, RunState::Decided);
}

/// F-209: a run stops at the cost the user allowed for all of it, and "Go on"
/// gives it as much again. A request's own limit only ends its stage.
#[test]
fn a_run_stops_at_its_own_cost() {
    // A reply costs 1 cent, and a stage takes three.
    let mut run = Script::planned(&trailer());
    let limits = RunLimits {
        minutes: 60,
        cost_usd: 0.049,
    };
    run.approve(limits, &[]);
    run.builds("axle");
    run.says(&[("submit_plan", stage_plan("frame"))]);
    let near: Vec<Limit> = run.chat.nearing().iter().map(|r| r.limit).collect();
    assert_eq!(near, [Limit::RunCost], "80 % of it");
    run.says(&[("create_part", json!({ "part": "frame" }))]);
    let waits = run.chat.run_waiting().unwrap();
    let Some(Pause::Limit(reached)) = waits.pause else {
        panic!("{:?}", waits.pause);
    };
    assert_eq!((reached.limit, reached.allowed), (Limit::RunCost, 0.049));
    assert_eq!(run.host.staged, ["axle", "frame"]);
    run.next = run.chat.go_on(&mut run.host).unwrap();
    // It had used 5 cents by then.
    let run_now = run.chat.run().unwrap();
    assert!((run_now.limits.cost_usd - 0.099).abs() < 1e-9);
    run.says(&[]);
    assert_eq!(run.states()[..3], [Built, Built, Working]);

    let mut run = Script::planned(&trailer());
    run.chat.set_limits(Limits {
        cost_usd: 0.02,
        ..Limits::DEFAULT
    });
    run.approve(LIMITS, &[]);
    run.builds("axle");
    assert_eq!(run.states()[0], Built);
    run.says(&[("submit_plan", stage_plan("frame"))]);
    let make = ("create_part", json!({ "part": "frame" }));
    run.says(std::slice::from_ref(&make)).says(&[make]);
    assert_eq!(run.states()[..3], [Built, Paused, StageState::Waiting]);
    let stages = &run.chat.run().unwrap().stages;
    assert_eq!(stages[1].failure, Some(Failure::Limit));
}

/// The sum the user allowed is looked at before each request, also where one
/// stage ends and where its plan is there: no other limit of a turn is.
#[test]
fn a_run_past_its_cost_starts_nothing_more() {
    let limit = |run: &Script| match run.chat.run_waiting().expect("it waits").pause {
        Some(Pause::Limit(reached)) => reached.limit,
        other => panic!("{other:?}"),
    };
    let allow = |cost_usd| RunLimits {
        minutes: 60,
        cost_usd,
    };
    // A stage takes three replies of 1 cent, and the third ends it.
    let mut run = Script::planned(&trailer());
    run.approve(allow(0.025), &[]);
    run.builds("axle");
    assert!(run.next.is_none());
    assert_eq!(limit(&run), Limit::RunCost);
    assert_eq!(run.states()[..2], [Built, StageState::Waiting]);

    // The next one gets as far as its plan, and starts anew from there.
    let mut run = Script::planned(&trailer());
    run.approve(allow(0.035), &[]);
    run.builds("axle");
    run.says(&[("submit_plan", stage_plan("frame"))]);
    assert!(run.next.is_none());
    assert_eq!(limit(&run), Limit::RunCost);
    assert_eq!(run.states()[..2], [Built, StageState::Waiting]);
    assert_eq!(run.host.staged, ["axle"]);
    let own = run.chat.plans().last().unwrap();
    assert_eq!(own.state, PlanState::SetAside);
    run.next = run.chat.go_on(&mut run.host).unwrap();
    assert!(run.asked().contains("Stage 2 of 4, frame"));
    run.builds("frame");
    assert_eq!(run.states()[1], Built);

    let mut run = Script::planned(&trailer());
    run.chat.set_budget(Some(acw_agent::Budget {
        allowed_usd: 1.0,
        used_usd: 0.975,
    }));
    run.approve(LIMITS, &[]);
    run.builds("axle");
    assert_eq!(limit(&run), Limit::Budget);
    assert_eq!(run.states()[..2], [Built, StageState::Waiting]);
}

/// Only "Go on" starts a run again that was stopped or is at a limit. An
/// answer is kept for then, and gives the run no more to spend.
#[test]
fn an_answer_starts_no_run_that_was_stopped() {
    let question = json!({ "questions": [
        { "question": "How long is the frame?", "default": "200 mm", "options": [] }
    ] });
    let mut run = Script::planned(&trailer());
    let limits = RunLimits {
        minutes: 60,
        cost_usd: 0.045,
    };
    run.approve(limits, &[]);
    run.builds("axle");
    run.says(&[("ask_questions", question)]);
    run.says(&[("submit_plan", stage_plan("hitch"))]);
    assert!(matches!(
        run.chat.run_waiting().unwrap().pause,
        Some(Pause::Limit(_))
    ));
    let started = run
        .chat
        .answer_stage(1, &[Some("300 mm".into())], &mut run.host);
    assert_eq!(started, Ok(None));
    let waits = run.chat.run_waiting().expect("it still waits");
    assert!(matches!(waits.pause, Some(Pause::Limit(_))));
    assert!((waits.limits.cost_usd - 0.045).abs() < 1e-9);
    assert_eq!(waits.stages[1].state, StageState::Waiting);

    run.next = run.chat.go_on(&mut run.host).unwrap();
    assert!(run.asked().contains("How long is the frame?\n   300 mm"));
    run.ends(Outcome::Stopped(Cause::User));
    assert_eq!(run.chat.run_waiting().unwrap().pause, Some(Pause::Stopped));
}

/// F-307: a stage whose plan leaves no room to build it in the model's window
/// is over. The run goes on, with all that is built.
#[test]
fn a_stage_that_does_not_fit_the_window_fails_alone() {
    let mut run = Script::planned(&trailer());
    run.chat.set_abilities(Abilities {
        context_tokens: Some(64_000),
        ..Abilities::default()
    });
    run.approve(LIMITS, &[]);
    run.builds("axle");
    let mut long = stage_plan("frame");
    long["steps"] = json!(["A frame, and more of it. ".repeat(12_000)]);
    run.says(&[("submit_plan", long)]);
    assert_eq!(run.states(), [Built, Failed, LeftOut, Working]);
    let stages = &run.chat.run().unwrap().stages;
    assert_eq!(stages[1].failure, Some(Failure::Limit));
    let own = run.chat.plans().last().unwrap();
    assert_eq!(own.state, PlanState::Stopped);
    assert!(run.asked().contains("Stage 4 of 4, hitch"));
    run.builds("hitch");
    assert_eq!(run.chat.waiting(), Some(Waiting::Run));
    assert_eq!(run.host.staged, ["axle", "hitch"]);
}

/// The run has one clock, which its stages share: its minutes hold in place of
/// those of a request, and the finished stages stay.
#[test]
fn a_run_stops_when_its_minutes_are_up() {
    let mut run = Script::trailer();
    assert_eq!(run.chat.turn_limits().minutes, LIMITS.minutes);
    run.builds("axle");
    run.says(&[("submit_plan", stage_plan("frame"))]);
    assert_eq!(run.chat.turn_limits().minutes, LIMITS.minutes);
    run.ends(Outcome::Stopped(Cause::Limit(Limit::Time)));
    let pause = run.chat.run_waiting().unwrap().pause;
    let Some(Pause::Limit(reached)) = pause else {
        panic!("{pause:?}");
    };
    assert_eq!((reached.limit, reached.allowed), (Limit::Time, 60.0));
    assert_eq!(run.states()[..2], [Built, StageState::Waiting]);
    run.next = run.chat.go_on(&mut run.host).unwrap();
    assert_eq!(run.chat.turn_limits().minutes, LIMITS.minutes);
    // An ordinary request afterwards has its own again.
    run.ends(Outcome::Stopped(Cause::User));
    run.chat.decide_run(&[]).unwrap();
    run.chat.send("Hello.", vec![]).unwrap();
    assert_eq!(run.chat.turn_limits(), Limits::DEFAULT);
}

/// F-305: the budget of the month counts every stage of a run.
#[test]
fn the_months_budget_holds_over_all_stages() {
    let mut run = Script::planned(&trailer());
    run.chat.set_budget(Some(acw_agent::Budget {
        allowed_usd: 1.0,
        used_usd: 0.955,
    }));
    run.approve(LIMITS, &[]);
    run.builds("axle");
    run.says(&[("submit_plan", stage_plan("frame"))]);
    run.says(&[("create_part", json!({ "part": "frame" }))]);
    let pause = run.chat.run_waiting().unwrap().pause;
    let Some(Pause::Limit(reached)) = pause else {
        panic!("{pause:?}");
    };
    assert_eq!(reached.limit, Limit::Budget);
    assert_eq!(run.host.staged, ["axle", "frame"]);
    assert_eq!(run.states()[1], Paused);
}

/// The stages the plan offers, and who gets them: a run needs a large window
/// and the user's leave, and a stage has none of its own.
#[test]
fn stages_are_offered_where_a_run_can_be() {
    let fields = |mode: Mode, tokens: Option<u32>| {
        let mut chat = Conversation::starting_at(1);
        chat.set_mode(mode);
        chat.set_abilities(Abilities {
            context_tokens: tokens,
            ..Abilities::default()
        });
        let (_, request) = chat.send("A trailer.", vec![]).unwrap();
        let plan = request.tools.iter().find(|t| t.name == "submit_plan");
        let stages = !plan.unwrap().input_schema["properties"]["stages"].is_null();
        let asks = format!("{:?}", request.messages).contains("give the plan stages");
        (stages, asks, chat.can_run())
    };
    assert_eq!(fields(Mode::Auto, None), (true, false, true));
    assert_eq!(fields(Mode::Agent, Some(200_000)), (true, true, true));
    assert_eq!(fields(Mode::Assistant, None), (false, false, true));
    assert_eq!(fields(Mode::Agent, Some(32_768)), (false, false, false));

    let mut run = Script::trailer();
    let (_, request) = run.next.as_ref().unwrap();
    let names: Vec<&str> = request.tools.iter().map(|t| t.name.as_str()).collect();
    assert!(names.contains(&"submit_plan") && names.contains(&"ask_questions"));
    assert!(!names.contains(&"propose_project_plan") && !names.contains(&"propose_decision"));
    let plan = request
        .tools
        .iter()
        .find(|t| t.name == "submit_plan")
        .unwrap();
    assert!(plan.input_schema["properties"]["stages"].is_null());

    // A small window runs nothing, whatever the plan says.
    run.chat.decide_run(&[]).unwrap_err();
    let mut small = Script::planned(&trailer());
    small.chat.set_abilities(Abilities {
        context_tokens: Some(32_768),
        ..Abilities::default()
    });
    let plan = small.chat.plans()[0].reply;
    let refused = small
        .chat
        .approve_run(plan, None, LIMITS, &[], vec![], &mut small.host);
    assert_eq!(refused, Err(AgentError::NoRun));
    assert_eq!(
        small.chat.waiting(),
        Some(Waiting::Approval),
        "nothing changed"
    );
}

/// The user wants a plan built alone that has no stages: the model gives it
/// some, and the new card waits for their approval.
#[test]
fn a_plan_without_stages_gets_them_on_request() {
    let mut run = Script::planned(&stage_plan("axle"));
    let plan = run.chat.plans()[0].reply;
    let refused = run
        .chat
        .approve_run(plan, None, LIMITS, &[], vec![], &mut run.host);
    assert_eq!(refused, Err(AgentError::NoStages));
    run.next = Some(run.chat.ask_for_stages(plan).unwrap());
    assert_eq!(run.chat.phase(), Phase::Plan);
    let text = run.asked();
    assert!(
        text.contains("Submit the plan again with its stages."),
        "{text}"
    );
    assert!(!text.contains("give the plan stages"), "said once: {text}");
    run.says(&[("submit_plan", trailer())]);
    let states: Vec<_> = run.chat.plans().iter().map(|p| p.state).collect();
    assert_eq!(states, [PlanState::SetAside, PlanState::Proposed]);
    assert_eq!(run.chat.mode(), Mode::Auto, "the switch stays where it was");
    let plan = run.chat.plans()[1].reply;
    run.next = run
        .chat
        .approve_run(plan, None, LIMITS, &[], vec![], &mut run.host)
        .unwrap();
    // The stage reads the user's own request, though a note came between.
    assert!(run.asked().contains("Build me a trailer."));
}

/// A long run makes no request longer: each stage is asked with the request,
/// the plan and its own note (F-307).
#[test]
fn a_later_stage_costs_no_more_than_the_first() {
    let stages: Vec<Value> = (0..12)
        .map(|n| json!({ "id": format!("part_{n}"), "builds": "One part", "call_count": 5 }))
        .collect();
    let mut plan = trailer();
    plan["stages"] = json!(stages);
    let mut run = Script::planned(&plan);
    run.approve(LIMITS, &[]);
    let mut sizes = Vec::new();
    for n in 0..12 {
        let (_, request) = run.next.as_ref().unwrap();
        sizes.push(acw_agent::context::request_tokens(request));
        run.builds(&format!("part_{n}"));
    }
    let grew = sizes[11].saturating_sub(sizes[0]);
    assert!(grew < 150, "{sizes:?}");
}

/// D-11: the file keeps a run. One that had not ended is lost when nobody kept
/// what it built.
#[test]
fn a_run_comes_back_from_the_file() {
    let now = "2026-12-29T12:00:00Z";
    let mut run = Script::trailer();
    run.builds("axle");
    let file = run.chat.unsaved_step(now).unwrap();
    let mut read = Conversation::restore(&file, 100).unwrap();
    assert_eq!(read.waiting(), None);
    let lost = read.runs().last().unwrap();
    assert_eq!(lost.state, RunState::Lost);
    assert_eq!(lost.stages[0].builds, "The axle and the sizes");
    assert_eq!(lost.stages[2].needs, [0, 1]);
    assert_eq!(lost.stages[0].plan, Some(read.plans()[1].reply));
    assert_eq!(read.plans()[0].state, PlanState::Lost);
    let (_, request) = read.send("Again, please.", vec![]).unwrap();
    let text = format!("{:?}", request.messages);
    assert!(
        text.contains("the project was closed before the user accepted it"),
        "{text}"
    );
    assert!(!text.contains("A note of the app"), "{text}");

    run.builds("frame").builds("bed").builds("hitch");
    run.chat.decide_run(&[0, 1]).unwrap();
    let file = format!("{file}{}", {
        run.chat.save_again();
        run.chat.unsaved_step(now).unwrap()
    });
    let read = Conversation::restore(&file, 100).unwrap();
    let kept = &read.runs()[0];
    assert_eq!(kept.state, RunState::Decided);
    assert_eq!(kept.stages[1].state, Accepted);
    assert_eq!(kept.verdict, run.chat.runs()[0].verdict);
    assert!(!read.is_unsaved(), "nothing was under way");
}

const NOW: &str = "2026-12-31T12:00:00Z";

impl Script {
    /// The conversation as another session reads it, and what that is asked to
    /// stage again. The workspace of this one is there for it, if `kept`.
    fn after_restart(&self, kept: Result<(), Gone>) -> (Self, Option<Unfinished>) {
        let mut chat = self.chat.clone();
        chat.save_again();
        let file = chat.unsaved_step(NOW).unwrap();
        let (mut asked, mut staged) = (None, self.host.staged.clone());
        let mut chat = Conversation::restore_with(&file, 100, |unfinished| {
            asked = Some(unfinished);
            staged.truncate(unfinished.calls);
            kept
        })
        .unwrap();
        chat.set_limits(self.chat.limits());
        let host = Bench {
            staged,
            ..Bench::default()
        };
        let next = None;
        (Self { chat, host, next }, asked)
    }

    fn card_states(&self) -> Vec<PlanState> {
        self.chat.plans().iter().map(|card| card.state).collect()
    }
}

/// ACW-251: a run whose stages are staged again waits for the user as if it
/// had been stopped. The stage under way starts anew, and the run ends as it
/// would have.
#[test]
fn a_run_goes_on_after_a_restart() {
    let mut run = Script::trailer();
    run.builds("axle").builds("frame");
    run.says(&[("submit_plan", stage_plan("bed"))]);
    run.says(&[("create_part", json!({ "part": "bed" }))]);
    assert_eq!(run.host.staged, ["axle", "frame", "bed"]);
    let its_card = run.chat.plans()[0].reply;

    let (mut again, asked) = run.after_restart(Ok(()));
    // What the third stage has made so far is nobody's.
    let unfinished = Unfinished {
        run: its_card,
        calls: 2,
    };
    assert_eq!(asked, Some(unfinished));
    assert_eq!(run.chat.unfinished(), asked);
    assert_eq!(again.chat.unfinished(), asked);
    let waits = again.chat.run_waiting().expect("it waits");
    assert_eq!(waits.state, RunState::Waiting);
    assert_eq!(waits.pause, Some(Pause::Closed));
    assert!(waits.can_go_on());
    assert_eq!(waits.stages[1].calls, 1..2);
    assert_eq!(
        again.states(),
        [Built, Built, StageState::Waiting, StageState::Waiting]
    );
    assert_eq!(
        again.card_states(),
        [
            PlanState::Running,
            PlanState::Review,
            PlanState::Review,
            PlanState::Lost
        ]
    );
    // The reply that was cut off is its stage's, not one of the conversation.
    let last = again.chat.entries().last().unwrap();
    assert_eq!(last.state, acw_agent::State::Interrupted);
    assert_eq!(last.stage.map(|of| of.stage), Some(2));

    // The user takes what is there.
    let (mut taken, _) = run.after_restart(Ok(()));
    taken.chat.decide_run(&[0, 1]).unwrap();
    assert_eq!(taken.states(), [Accepted, Accepted, LeftOut, LeftOut]);
    assert_eq!(taken.chat.unfinished(), None);

    // Or lets it go on.
    again.next = again.chat.go_on(&mut again.host).unwrap();
    let text = again.asked();
    assert!(text.contains("Stage 3 of 4, bed"), "{text}");
    assert!(text.contains("Build me a trailer."), "{text}");
    again.builds("bed").builds("hitch");
    assert_eq!(again.states(), [Built; 4]);
    assert_eq!(again.host.staged, ["axle", "frame", "bed", "hitch"]);
    assert!(again.chat.run_waiting().unwrap().verdict.is_some());
}

/// ACW-277: a stage that stopped comes back with what it built, also when the
/// app closed while it went on.
#[test]
fn a_stopped_stage_goes_on_after_a_restart() {
    let mut run = Script::trailer();
    run.builds("axle");
    run.says(&[("submit_plan", stage_plan("frame"))]);
    run.says(&[("create_part", json!({ "part": "frame" }))]);
    run.ends(cut_off());
    run.builds("hitch");
    let (mut again, asked) = run.after_restart(Ok(()));
    assert_eq!(asked.map(|u| u.calls), Some(3));
    assert_eq!(again.states(), run.states());
    let (ours, theirs) = (run.chat.run_waiting(), again.chat.run_waiting());
    assert_eq!(
        theirs.unwrap().pieces_in_order(),
        ours.unwrap().pieces_in_order()
    );
    assert_eq!(again.card_states()[2], PlanState::Review);
    assert_eq!(again.chat.plans()[2].pause, Some(Pause::CutOff));

    again.next = again.chat.go_on(&mut again.host).unwrap();
    assert!(again.asked().contains("Stage 2 of 4, frame"));
    again.says(&[("add_hole", json!({ "part": "frame" }))]);
    assert_eq!(again.chat.unfinished().unwrap().calls, 3);
    let (mut third, asked) = again.after_restart(Ok(()));
    assert_eq!(asked.map(|u| u.calls), Some(3), "the hole is nobody's");
    assert_eq!(third.states(), [Built, Paused, StageState::Waiting, Built]);
    let stage = &third.chat.run_waiting().unwrap().stages[1];
    assert_eq!(stage.failure, Some(Failure::Stopped));
    let card = &third.chat.plans()[2];
    assert_eq!(
        (card.state, card.pause),
        (PlanState::Review, Some(Pause::Closed))
    );
    assert!(card.verdict.is_some(), "as it stood before it went on");
    third.next = third.chat.go_on(&mut third.host).unwrap();
    third.says(&[("add_hole", json!({ "part": "frame" }))]);
    third.says(&[]);
    third.builds("bed");
    assert_eq!(third.states(), [Built; 4]);
}

/// A run that waited comes back as it waited: at its limit, for an answer, or
/// for the user's word alone.
#[test]
fn a_run_that_waited_waits_the_same_after_a_restart() {
    let mut run = Script::planned(&trailer());
    let limits = RunLimits {
        minutes: 60,
        cost_usd: 0.025,
    };
    run.approve(limits, &[]);
    run.builds("axle");
    let (again, _) = run.after_restart(Ok(()));
    let limit = run.chat.run_waiting().unwrap();
    assert!(matches!(limit.pause, Some(Pause::Limit(_))));
    assert_eq!(again.chat.run_waiting().unwrap().pause, limit.pause);

    // The answer starts the stage at once, as before, and goes into the
    // project plan with it (F-901).
    let mut run = Script::planned(&trailer());
    run.approve(LIMITS, &[wheels(&[1, 3])]);
    run.builds("axle");
    let (mut again, _) = run.after_restart(Ok(()));
    let ours = run.chat.run_waiting().unwrap();
    let theirs = again.chat.run_waiting().unwrap();
    assert_eq!((theirs.pause, &theirs.asked), (None, &ours.asked));
    let answer = [Some("70 mm".to_string())];
    again.next = again
        .chat
        .answer_stage(1, &answer, &mut again.host)
        .unwrap();
    again.builds("frame").builds("bed").builds("hitch");
    assert_eq!(answers_of(&again, 3), [("wheels".into(), "70 mm".into())]);

    let (done, _) = again.after_restart(Ok(()));
    let (ours, theirs) = (again.chat.run_waiting(), done.chat.run_waiting());
    let (ours, theirs) = (ours.unwrap(), theirs.unwrap());
    assert_eq!((theirs.pause, &theirs.verdict), (None, &ours.verdict));
    assert_eq!(theirs.pieces_in_order(), ours.pieces_in_order());
    assert_eq!(answers_of(&done, 3), answers_of(&again, 3));
    assert_eq!(done.card_states(), again.card_states());
}

/// A call that waited for a click did not run (F-209), and its stage starts
/// anew.
#[test]
fn a_click_that_never_came_leaves_the_stage_to_start_anew() {
    let mut run = Script::trailer();
    run.builds("axle");
    run.says(&[("submit_plan", stage_plan("frame"))]);
    run.says(&[("delete_part", json!({ "part": "old" }))]);
    assert_eq!(run.chat.waiting(), Some(Waiting::Confirmation));
    let (mut again, _) = run.after_restart(Ok(()));
    assert_eq!(again.chat.waiting(), Some(Waiting::Run));
    assert_eq!(again.states()[..2], [Built, StageState::Waiting]);
    again.next = again.chat.go_on(&mut again.host).unwrap();
    again.builds("frame");
    assert_eq!(again.states()[1], Built);
}

/// The project holds another model than the one the stages were built on. The
/// run is out of the way at once, and lost only when the conversation goes on
/// without it.
#[test]
fn a_run_on_another_model_is_lost_once_the_conversation_goes_on() {
    let mut run = Script::trailer();
    run.builds("axle");
    let (mut again, _) = run.after_restart(Err(Gone::Outdated));
    let state = |script: &Script| script.chat.runs()[0].state;
    assert_eq!(state(&again), RunState::Outdated);
    assert_eq!(
        (again.chat.waiting(), again.chat.unfinished()),
        (None, None)
    );
    assert_eq!(again.card_states(), [PlanState::Lost; 2]);
    again.next = Some(again.chat.send("Again, please.", vec![]).unwrap());
    let text = again.asked();
    assert!(text.contains("the project was closed before"), "{text}");
    let step = again.chat.unsaved_step(NOW).unwrap();
    assert!(!step.contains("outdated"), "{step}");
    again.chat.step_saved();
    assert_eq!(state(&again), RunState::Lost);
}

/// NF-12: a project from somebody else says what a run may take. "Go on" lets
/// it take no more than this user's own limits do.
#[test]
fn a_run_from_elsewhere_goes_by_the_limits_of_this_user() {
    let mut run = Script::planned(&trailer());
    run.chat.set_limits(Limits {
        minutes: 5,
        cost_usd: 1.0,
        ..Limits::DEFAULT
    });
    let most = RunLimits {
        minutes: 24 * 60,
        cost_usd: 900.0,
    };
    run.approve(most, &[]);
    run.builds("axle");
    let after = |origin: Origin| {
        let (mut again, _) = run.after_restart(Ok(()));
        again.chat.set_origin(origin);
        again.chat.go_on(&mut again.host).unwrap();
        again.chat.run().unwrap().limits
    };
    assert_eq!(after(Origin::Own), most);
    for origin in [Origin::Elsewhere, Origin::Unknown] {
        let limits = after(origin);
        assert_eq!(limits.minutes, 20, "four stages of five minutes");
        // The first stage took 3 cents.
        assert!((limits.cost_usd - 4.03).abs() < 1e-9, "{limits:?}");
    }
}

/// A file somebody changed by hand: a run that does not hold together makes
/// the conversation unreadable, and nothing else.
#[test]
fn a_run_that_does_not_hold_together_is_refused() {
    let mut run = Script::planned(&trailer());
    run.approve(LIMITS, &[wheels(&[1, 3])]);
    let file = run.chat.unsaved_step(NOW).unwrap();
    let read = |file: &str| Conversation::restore_with(file, 1, |_| Ok(()));
    read(&file).unwrap();
    for (from, to) in [
        (r#""stages":[1,3]"#, r#""stages":[1,4]"#),
        (r#""minutes":60"#, r#""minutes":0"#),
    ] {
        assert!(file.contains(from), "{file}");
        assert!(read(&file.replace(from, to)).is_err(), "{to}");
    }
}

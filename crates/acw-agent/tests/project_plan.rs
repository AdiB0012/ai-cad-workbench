//! The project plan the assistant proposes (F-901, UC-10): it waits on a
//! card, and nothing of it is kept until the user accepts it.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use acw_agent::{
    AgentError, Answered, Assertion, Cause, Check, Confirm, Conversation, Depth, Finished, Host,
    Look, Outcome, Phase, PlanInput, ProposalState, Ran, Verdict, Waiting,
};
use acw_gateway::{ChatRequest, Part, Reply, Stop, ToolCall, Usage};
use acw_tools::{Context, Registry};
use serde_json::{Value, json};

const AT: &str = "2026-12-24T12:00:00Z";

/// Answers every call the registry takes, until `stopped`.
#[derive(Default)]
struct App {
    stopped: bool,
}

impl Host for App {
    fn run(&mut self, ctx: &Context, call: &ToolCall, _: bool) -> Option<Answered> {
        let envelope = match Registry::new().check(ctx, &call.name, &call.input) {
            Ok(_) => json!({ "ok": true, "measure": {}, "warnings": [], "affected": [] }),
            Err(err) => json!({ "ok": false, "error": { "message": err.to_string() } }),
        };
        Some(Answered::plain(envelope))
    }
    fn verify(&mut self, _: &PlanInput, _: Depth, _: Option<&[String]>) -> Verdict {
        Verdict { checks: vec![] }
    }
    fn measure(&mut self, _: &[Assertion]) -> Vec<Check> {
        Vec::new()
    }

    fn confirm(&mut self, _: &Context, _: &ToolCall) -> Option<Confirm> {
        None
    }
    fn stopped(&self) -> Option<Cause> {
        self.stopped.then_some(Cause::User)
    }
    fn look(&mut self, _: &[std::ops::Range<usize>]) -> Option<Look> {
        None
    }
    fn mark(&self) -> usize {
        0
    }
    fn back_to(&mut self, _: &Context, _: usize) -> bool {
        true
    }

    fn changed(&self, _: usize) -> bool {
        true
    }
}

fn calling(calls: &[(&str, Value)]) -> Outcome {
    let content = calls.iter().enumerate().map(|(n, (name, input))| {
        Part::ToolCall(ToolCall {
            id: format!("call-{n}"),
            name: (*name).into(),
            input: input.clone(),
        })
    });
    Outcome::Ended(Reply {
        stop: Stop::ToolUse,
        usage: Usage::default(),
        content: content.collect(),
        thought: false,
    })
}

fn car() -> Value {
    json!({
        "items": [
            { "id": "floor", "name": "Chassis floor" },
            { "id": "motor_mount", "needs": ["floor"] }
        ],
        "questions": [{
            "id": "motor", "question": "Which motor?", "proposal": "A 3650",
            "blocks": ["motor_mount"]
        }]
    })
}

fn questions() -> Value {
    json!({ "questions": [{ "question": "How long?", "default": "600 mm" }] })
}

fn plan() -> Value {
    json!({
        "steps": ["A plate"],
        "assertions": [{ "id": "a", "kind": "size", "part": "p", "axis": "Z", "min_mm": 1.0 }]
    })
}

/// A conversation whose reply made `calls`, and that reply's id.
fn after(calls: &[(&str, Value)], app: &mut App) -> (Conversation, u64) {
    let mut chat = Conversation::starting_at(1);
    let (id, _) = chat
        .send("A 1:7 F1 car with a rear motor.", vec![])
        .unwrap();
    let ended = chat.finish(id, String::new(), calling(calls), app);
    assert_eq!(ended, Finished::Idle);
    (chat, id)
}

fn proposed() -> (Conversation, u64) {
    after(&[("propose_project_plan", car())], &mut App::default())
}

/// What the request says to the model as the user's, but tool results.
fn said(request: &ChatRequest) -> String {
    let texts = request.messages.iter().flat_map(|m| &m.parts);
    let texts = texts.filter_map(|part| match part {
        Part::Text(text) => Some(text.as_str()),
        _ => None,
    });
    texts.collect::<Vec<_>>().join("\n")
}

#[test]
fn a_proposed_project_plan_waits_for_the_user() {
    let (chat, reply) = proposed();
    assert_eq!(chat.waiting(), Some(Waiting::ProjectPlan));
    let proposal = chat.proposal_waiting().unwrap();
    assert_eq!((proposal.reply, proposal.edited), (reply, false));
    assert_eq!(serde_json::to_value(&proposal.input).unwrap(), car());
    // It is no plan to build, and asks no questions of the clarify phase.
    assert!(chat.plans().is_empty() && chat.questions().is_none());
}

#[test]
fn the_model_hears_what_became_of_its_proposal() {
    let next = |mut chat: Conversation| {
        let (_, request) = chat.send("Go on.", vec![]).unwrap();
        assert_eq!(chat.phase(), Phase::Clarify);
        (said(&request), chat.proposals()[0].state)
    };
    let (mut chat, reply) = proposed();
    chat.accept_proposal(reply, false).unwrap();
    assert_eq!(chat.waiting(), None);
    let (text, state) = next(chat);
    assert!(text.contains("The user accepted this project plan."));
    assert_eq!(state, ProposalState::Accepted);

    let (mut chat, reply) = proposed();
    chat.accept_proposal(reply, true).unwrap();
    assert!(next(chat).0.contains("Their version counts"));

    let (mut chat, reply) = proposed();
    chat.decline_proposal(reply).unwrap();
    let (text, state) = next(chat);
    assert!(text.contains("declined this project plan"));
    assert_eq!(state, ProposalState::Declined);

    // A message instead of a decision: the user wants something else.
    let (text, state) = next(proposed().0);
    assert!(text.contains("has not accepted this project plan"));
    assert_eq!(state, ProposalState::SetAside);
}

#[test]
fn a_proposal_is_decided_once_and_by_its_own_card() {
    let (mut chat, reply) = proposed();
    let wrong = chat.accept_proposal(reply + 1, false);
    assert_eq!(wrong, Err(AgentError::NoPlan));
    chat.decline_proposal(reply).unwrap();
    assert_eq!(chat.accept_proposal(reply, false), Err(AgentError::NoPlan));
    assert_eq!(chat.proposals()[0].state, ProposalState::Declined);
}

#[test]
fn a_reply_shows_the_user_one_thing_to_answer() {
    let propose = ("propose_project_plan", car());
    let not_run = |chat: &Conversation, at: usize| match &chat.entries()[1].calls[at].ran {
        Ran::NotRun(why) => why.clone(),
        Ran::Answered(envelope) => panic!("it ran: {envelope}"),
    };
    for (tool, input) in [
        ("ask_questions", questions()),
        ("submit_plan", plan()),
        propose.clone(),
    ] {
        let (chat, _) = after(&[propose.clone(), (tool, input)], &mut App::default());
        assert_eq!(chat.waiting(), Some(Waiting::ProjectPlan), "{tool}");
        assert!(not_run(&chat, 1).contains("You proposed a project plan"));
        assert!(chat.plans().is_empty());
    }
    for (tool, input, waits) in [
        ("ask_questions", questions(), Waiting::Answers),
        ("submit_plan", plan(), Waiting::Approval),
    ] {
        let (chat, _) = after(&[(tool, input), propose.clone()], &mut App::default());
        assert_eq!(chat.waiting(), Some(waits), "{tool}");
        assert!(not_run(&chat, 1).contains("once they answered"));
        assert!(chat.proposals().is_empty());
    }
}

#[test]
fn a_stopped_turn_and_a_refused_call_leave_no_card() {
    let mut app = App { stopped: true };
    let (chat, _) = after(&[("propose_project_plan", car())], &mut app);
    assert!(chat.proposals().is_empty() && chat.waiting().is_none());

    let mut chat = Conversation::starting_at(1);
    let (id, _) = chat.send("Plan it.", vec![]).unwrap();
    let nothing = calling(&[("propose_project_plan", json!({}))]);
    let next = chat.finish(id, String::new(), nothing, &mut App::default());
    // The model hears why, and goes on.
    assert!(matches!(next, Finished::Next { .. }));
    assert!(chat.proposals().is_empty());
}

#[test]
fn a_proposal_still_waits_once_the_app_was_closed() {
    let (mut chat, reply) = proposed();
    let mut file = chat.unsaved_step(AT).unwrap();
    chat.step_saved();
    let mut back = Conversation::restore(&file, 40).unwrap();
    assert_eq!(back.waiting(), Some(Waiting::ProjectPlan));
    let waiting = back.proposal_waiting().unwrap().clone();
    assert_eq!(waiting.input, chat.proposals()[0].input);
    back.accept_proposal(waiting.reply, true).unwrap();
    // What the user decided is one more line of the file.
    chat.accept_proposal(reply, true).unwrap();
    file.push_str(&chat.unsaved_step(AT).unwrap());
    let back = Conversation::restore(&file, 1).unwrap();
    assert_eq!(back.proposals(), chat.proposals());
    assert_eq!(back.waiting(), None);
}

//! ACW-213 (F-209, F-302, F-307, F-309): a reply that failed is asked for
//! again where that may help, and a turn fits a context window that the app
//! learns only after the turn started.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use acw_agent::{
    AgentError, Answered, Assertion, Cause, Check, Confirm, Conversation, Depth, Entry, Finished,
    Host, Limit, Limits, Look, Outcome, PlanInput, PlanState, Retry, State, Verdict, Waiting,
};
use acw_gateway::{
    Abilities, ChatRequest, GatewayError, Part, Price, Reply, Role, Stop, ToolCall, Usage,
};
use acw_tools::Context;
use serde_json::{Value, json};

/// Answers every call `ok`, with `size` bytes of result.
#[derive(Default)]
struct App {
    size: usize,
    stopped: Option<Cause>,
}

impl Host for App {
    fn run(&mut self, _: &Context, _: &ToolCall, _: bool) -> Option<Answered> {
        Some(Answered::plain(json!({
            "ok": true, "measure": { "data": "x".repeat(self.size) }, "warnings": [],
            "affected": ["plate"], "change": { "ops": [] }
        })))
    }
    fn verify(&mut self, _: &PlanInput, _: Depth, _: Option<&[String]>) -> Verdict {
        Verdict { checks: Vec::new() }
    }
    fn measure(&mut self, _: &[Assertion]) -> Vec<Check> {
        Vec::new()
    }
    fn confirm(&mut self, _: &Context, _: &ToolCall) -> Option<Confirm> {
        None
    }
    fn stopped(&self) -> Option<Cause> {
        self.stopped
    }
    fn look(&mut self, _: usize) -> Option<Look> {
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
        stop: if calls.is_empty() {
            Stop::End
        } else {
            Stop::ToolUse
        },
        usage: Usage::default(),
        content: content.collect(),
        thought: false,
    })
}

fn reading() -> Outcome {
    calling(&[("get_model_summary", json!({}))])
}

const WHY: &str = "invalid character ':' after array element";

/// A broken call in a reply its provider counts as `tokens`.
fn bad_call(tokens: u64) -> GatewayError {
    GatewayError::BadCall {
        why: WHY.into(),
        usage: Usage {
            output_tokens: tokens,
            ..Usage::default()
        },
    }
}

fn broken() -> Outcome {
    Outcome::Failed(bad_call(0))
}

fn failed(status: u16) -> Outcome {
    Outcome::Failed(GatewayError::Provider {
        status,
        message: "overloaded".into(),
    })
}

fn unreachable() -> Outcome {
    Outcome::Failed(GatewayError::Network("the connection was reset".into()))
}

fn too_long(window: Option<u32>) -> Outcome {
    Outcome::Failed(GatewayError::TooLong {
        message: "the prompt is longer than the context length".into(),
        window,
    })
}

/// A conversation with a model whose window has `tokens`, where known.
fn chat(tokens: Option<u32>) -> Conversation {
    let mut chat = Conversation::starting_at(1);
    chat.set_abilities(Abilities {
        context_tokens: tokens,
        ..Abilities::default()
    });
    chat
}

/// The next try after `outcome` of the reply `id`, with its wait.
fn again(chat: &mut Conversation, id: u64, outcome: Outcome) -> (u64, ChatRequest, u64) {
    match chat.finish(id, "Let me".into(), outcome, &mut App::default()) {
        Finished::Again { id, request, wait } => (id, request, wait.as_secs()),
        other => panic!("{other:?}"),
    }
}

/// The reply after the reply `id`, which ended with `outcome`.
fn next(chat: &mut Conversation, id: u64, outcome: Outcome) -> (u64, ChatRequest) {
    match chat.finish(id, String::new(), outcome, &mut App::default()) {
        Finished::Next { id, request } => (id, request),
        other => panic!("{other:?}"),
    }
}

/// How often `request` says that a tool call could not be read.
fn notes(request: &ChatRequest) -> usize {
    let said = format!("{:?}", request.messages);
    said.matches("its tool call could not be read").count()
}

fn entry(chat: &Conversation, id: u64) -> &Entry {
    chat.entries().iter().find(|e| e.id == id).unwrap()
}

#[test]
fn a_broken_tool_call_is_asked_for_again_and_the_model_hears_why() {
    let mut chat = chat(None);
    let (id, first) = chat.send("A plate of 60 x 40 mm.", vec![]).unwrap();
    let (second, request, wait) = again(&mut chat, id, broken());
    assert_eq!(wait, 0, "nothing has to pass");
    // The window shows the reply that was lost, and which try follows.
    let lost = entry(&chat, id);
    assert_eq!((lost.state, lost.text.as_str()), (State::Retried, "Let me"));
    let retry = Retry {
        number: 1,
        of: 3,
        wait_s: 0,
    };
    assert_eq!(lost.retry, Some(retry));
    assert_eq!(lost.error, Some(bad_call(0)));
    assert_eq!(chat.turn(), Some(second));

    // The request grew by the note alone: what the reply said before its
    // call is not in it, and the roles still take turns.
    let parts = &request.messages.last().unwrap().parts;
    let Some(Part::Text(note)) = parts.last() else {
        panic!("{parts:?}");
    };
    assert!(note.contains(WHY) && note.contains("valid JSON"), "{note}");
    assert_eq!(request.messages.len(), 1);
    assert_eq!(parts[..parts.len() - 1], first.messages[0].parts[..]);
    assert!(!format!("{:?}", request.messages).contains("Let me"));

    // Within the turn the request only grows at its end, so the note stays.
    let (third, after) = next(&mut chat, second, reading());
    assert_eq!(after.messages[0], request.messages[0]);
    assert_eq!(notes(&after), 1);
    let roles: Vec<Role> = after.messages.iter().map(|m| m.role).collect();
    assert_eq!(roles, [Role::User, Role::Assistant, Role::User]);

    // A later message has no use for it.
    let ended = chat.finish(third, "Done.".into(), calling(&[]), &mut App::default());
    assert_eq!(ended, Finished::Idle);
    let (_, later) = chat.send("Thinner.", vec![]).unwrap();
    assert_eq!(notes(&later), 0);
}

#[test]
fn the_failure_stands_after_the_last_try_and_a_good_reply_starts_the_count_again() {
    let mut chat = chat(None);
    let (id, _) = chat.send("A plate.", vec![]).unwrap();
    let (id, ..) = again(&mut chat, id, broken());
    let (id, ..) = again(&mut chat, id, broken());
    let (mut id, _) = next(&mut chat, id, reading());
    for number in 1..=3 {
        let (tried, _, _) = again(&mut chat, id, broken());
        assert_eq!(entry(&chat, id).retry.unwrap().number, number);
        id = tried;
    }
    let ended = chat.finish(id, String::new(), broken(), &mut App::default());
    assert_eq!(ended, Finished::Idle);
    let last = entry(&chat, id);
    assert_eq!((last.state, last.retry), (State::Failed, None));
    assert_eq!(last.error, Some(bad_call(0)));
    assert_eq!(chat.turn(), None);
    // The user can go on.
    chat.send("Try again.", vec![]).unwrap();
}

#[test]
fn a_provider_that_is_busy_gets_the_same_request_again_after_a_wait() {
    let mut chat = chat(None);
    let (mut id, first) = chat.send("A plate.", vec![]).unwrap();
    for seconds in [10, 30, 60] {
        let (tried, request, wait) = again(&mut chat, id, failed(529));
        assert_eq!(wait, seconds);
        assert_eq!(request, first, "the model hears nothing of it");
        id = tried;
    }
    let ended = chat.finish(id, String::new(), failed(529), &mut App::default());
    assert_eq!(ended, Finished::Idle);
    assert_eq!(entry(&chat, id).state, State::Failed);
}

#[test]
fn a_server_that_is_not_there_is_told_at_once_but_not_in_the_middle_of_a_turn() {
    let mut chat = chat(None);
    let (id, _) = chat.send("A plate.", vec![]).unwrap();
    let ended = chat.finish(id, String::new(), unreachable(), &mut App::default());
    assert_eq!(ended, Finished::Idle);
    assert_eq!(entry(&chat, id).state, State::Failed);

    let (id, _) = chat.send("A plate.", vec![]).unwrap();
    let (id, _) = next(&mut chat, id, reading());
    assert_eq!(again(&mut chat, id, unreachable()).2, 10);
}

#[test]
fn a_provider_that_tries_again_by_itself_is_not_asked_once_more() {
    let mut chat = chat(None);
    chat.set_tries_again(true);
    let (id, _) = chat.send("A plate.", vec![]).unwrap();
    // A turn keeps the provider it started on.
    chat.set_tries_again(false);
    let ended = chat.finish(id, String::new(), failed(529), &mut App::default());
    assert_eq!(ended, Finished::Idle);
}

#[test]
fn a_stop_ends_the_wait_and_a_stopped_turn_asks_for_nothing() {
    let mut conversation = chat(None);
    let (id, _) = conversation.send("A plate.", vec![]).unwrap();
    let (tried, ..) = again(&mut conversation, id, failed(529));
    let stopped = Outcome::Stopped(Cause::User);
    let ended = conversation.finish(tried, String::new(), stopped, &mut App::default());
    assert_eq!(ended, Finished::Idle);
    assert_eq!(entry(&conversation, tried).state, State::Stopped);
    assert_eq!(entry(&conversation, id).state, State::Retried);

    // The stop came as the reply failed.
    let mut conversation = chat(None);
    let (id, _) = conversation.send("A plate.", vec![]).unwrap();
    let mut app = App {
        stopped: Some(Cause::User),
        ..App::default()
    };
    let ended = conversation.finish(id, String::new(), broken(), &mut app);
    assert_eq!(ended, Finished::Idle);
}

#[test]
fn a_build_goes_on_after_a_broken_call() {
    let mut chat = chat(None);
    let (id, _) = chat.send("A plate.", vec![]).unwrap();
    let plan = json!({
        "steps": ["A plate"],
        "assertions": [{ "id": "t", "kind": "size", "part": "plate", "axis": "Z", "min_mm": 4 }]
    });
    let ended = chat.finish(
        id,
        String::new(),
        calling(&[("submit_plan", plan)]),
        &mut App::default(),
    );
    assert_eq!(ended, Finished::Idle);
    let (act, _) = chat.approve(id, None, vec![]).unwrap();
    let made = calling(&[("create_part", json!({ "id": "plate" }))]);
    let (id, _) = next(&mut chat, act, made);
    let (id, request, _) = again(&mut chat, id, broken());
    assert_eq!(chat.plans()[0].state, PlanState::Building);
    // The note follows the results of the call that worked.
    let last = &request.messages.last().unwrap().parts;
    assert!(matches!(last[..], [Part::ToolResult(_), .., Part::Text(_)]));
    let ended = chat.finish(id, "Done.".into(), calling(&[]), &mut App::default());
    assert_eq!(ended, Finished::Idle);
    assert_eq!(chat.waiting(), Some(Waiting::Review));

    // Without a try left, the build keeps nothing, as before.
    chat.reject().unwrap();
}

/// F-209, F-305: the provider bills a reply that is lost to a broken call,
/// so it counts towards the turn's limits, and a turn at one asks no more.
#[test]
fn a_lost_reply_that_is_billed_counts_towards_the_limits() {
    let mut chat = chat(None);
    chat.set_price(Some(Price::flat(2.0, 10.0)));
    chat.set_limits(Limits {
        cost_usd: 0.03,
        ..Limits::DEFAULT
    });
    let (id, _) = chat.send("A plate.", vec![]).unwrap();
    // 0.02 US dollars each.
    let billed = || Outcome::Failed(bad_call(2_000));
    let (id, _, _) = again(&mut chat, id, billed());
    let ended = chat.finish(id, String::new(), billed(), &mut App::default());
    assert_eq!(ended, Finished::Idle);
    let last = entry(&chat, id);
    assert_eq!((last.state, last.retry), (State::Limit, None));
    let reached = last.limit.unwrap();
    assert_eq!(reached.limit, Limit::Cost);
    assert!((reached.used - 0.04).abs() < 1e-9, "{reached:?}");
}

/// What the app says of a message that the window of 4,096 tokens cannot
/// hold, when it knows the window.
fn refused() -> (u64, u64) {
    let mut chat = chat(Some(4_096));
    match chat.send("A plate.", vec![]).unwrap_err() {
        AgentError::ContextTooSmall { window, needed } => (window, needed),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_window_learned_after_the_message_sizes_the_turn_as_if_it_was_known() {
    let mut known = chat(Some(16_384));
    let (_, sized) = known.send("A plate.", vec![]).unwrap();
    let mut late = chat(None);
    let (id, unsized_) = late.send("A plate.", vec![]).unwrap();
    assert!(sized.max_tokens < unsized_.max_tokens);
    let finished = late.sized(id, 16_384, &mut App::default());
    assert_eq!(finished, Finished::Next { id, request: sized });
    assert_eq!(late.turn(), Some(id));
    assert_eq!(
        late.sized(id + 1, 8_192, &mut App::default()),
        Finished::Stale
    );
}

#[test]
fn a_window_too_small_for_the_first_message_ends_the_turn_with_both_sizes() {
    let (window, needed) = refused();
    assert!(needed > window);
    let mut late = chat(None);
    let (id, _) = late.send("A plate.", vec![]).unwrap();
    assert_eq!(late.sized(id, 4_096, &mut App::default()), Finished::Idle);
    let last = entry(&late, id);
    assert_eq!((last.state, &last.error), (State::Limit, &None));
    let reached = last.limit.unwrap();
    assert_eq!(reached.limit, Limit::Window);
    assert_eq!((reached.allowed, reached.used), (4_096.0, needed as f64));
    assert_eq!(late.turn(), None);

    // With a larger window the next message goes, and says what became of
    // the first.
    late.set_abilities(Abilities {
        context_tokens: Some(32_768),
        ..Abilities::default()
    });
    let (_, request) = late.send("A plate.", vec![]).unwrap();
    let said = format!("{:?}", request.messages);
    assert!(said.contains("got no reply"), "{said}");
}

fn plan() -> Value {
    json!({
        "steps": ["A plate"],
        "assertions": [{ "id": "t", "kind": "size", "part": "plate", "axis": "Z", "min_mm": 4 }]
    })
}

/// A conversation whose last reply made the call `name`, which waits for
/// the user, and that reply.
fn waiting_on(name: &str, input: Value) -> (Conversation, u64) {
    let mut chat = chat(None);
    let (id, _) = chat.send("A plate.", vec![]).unwrap();
    let asked = calling(&[(name, input)]);
    let ended = chat.finish(id, String::new(), asked, &mut App::default());
    assert_eq!(ended, Finished::Idle);
    (chat, id)
}

/// The user started Ollama again with a larger window.
fn enlarge(chat: &mut Conversation) {
    chat.set_abilities(Abilities {
        context_tokens: Some(32_768),
        ..Abilities::default()
    });
}

/// F-307: Ollama drops an idle model, so its window may be known only once
/// the turn has started. A plan the user approved waits again then, as when
/// the app knew the window before.
#[test]
fn a_plan_whose_approval_the_window_cannot_hold_waits_again() {
    let mut edited = plan();
    edited["steps"] = json!(["A thicker plate"]);
    let edited: PlanInput = serde_json::from_value(edited).unwrap();
    for edit in [None, Some(edited.clone())] {
        let (mut chat, card) = waiting_on("submit_plan", plan());
        let (id, _) = chat.approve(card, edit.clone(), vec![]).unwrap();
        assert_eq!(chat.sized(id, 4_096, &mut App::default()), Finished::Idle);
        assert_eq!(entry(&chat, id).limit.unwrap().limit, Limit::Window);
        assert_eq!(chat.waiting(), Some(Waiting::Approval));
        let back = &chat.plans()[0];
        assert_eq!((back.state, back.ended), (PlanState::Proposed, None));

        // The file says so too, for a project that is opened again.
        let text = chat.unsaved_step("2026-12-25T20:00:00Z").unwrap();
        let opened = Conversation::restore(&text, 1).unwrap();
        assert_eq!(opened.waiting(), Some(Waiting::Approval));

        // Approved once more, it builds, and goes to the model once.
        enlarge(&mut chat);
        let (_, request) = chat.approve(card, None, vec![]).unwrap();
        assert_eq!(chat.plans()[0].state, PlanState::Building);
        let built = edit
            .clone()
            .unwrap_or_else(|| chat.plans()[0].proposed.clone());
        assert_eq!(chat.plans()[0].approved.as_ref(), Some(&built));
        let said = format!("{:?}", request.messages);
        assert_eq!(
            said.matches("approved your plan").count()
                + said.matches("edited your plan and approved").count(),
            1,
            "{said}"
        );
        assert!(said.contains("They clicked again below"), "{said}");
    }
}

#[test]
fn answers_and_a_plan_that_a_message_set_aside_wait_again_too() {
    let questions = json!({ "questions": [
        { "question": "How thick?", "default": "4 mm" }
    ] });
    let (mut chat, _) = waiting_on("ask_questions", questions);
    let (id, _) = chat.answer(&[Some("6 mm".into())], vec![]).unwrap();
    assert_eq!(chat.sized(id, 4_096, &mut App::default()), Finished::Idle);
    assert_eq!(chat.waiting(), Some(Waiting::Answers));
    assert!(chat.questions().is_some());
    enlarge(&mut chat);
    let mut other = chat.clone();
    let (_, request) = chat.answer(&[Some("8 mm".into())], vec![]).unwrap();
    let said = format!("{:?}", request.messages);
    assert!(said.contains("8 mm") && !said.contains("6 mm"), "{said}");
    // A message in place of the answers: the ones given still hold.
    let (_, request) = other.send("Go on.", vec![]).unwrap();
    assert!(format!("{:?}", request.messages).contains("6 mm"));

    let (mut chat, card) = waiting_on("submit_plan", plan());
    let (id, _) = chat.send("With a hole.", vec![]).unwrap();
    assert_eq!(chat.plans()[0].state, PlanState::SetAside);
    assert_eq!(chat.sized(id, 4_096, &mut App::default()), Finished::Idle);
    assert_eq!(chat.waiting(), Some(Waiting::Approval));
    enlarge(&mut chat);
    assert!(chat.approve(card, None, vec![]).is_ok());
}

#[test]
fn a_request_over_a_window_nobody_knew_is_cut_to_it_and_asked_again() {
    // LM Studio loads the model with the first request, so its window is
    // known only once it refuses one.
    let mut late = chat(None);
    let (id, _) = late.send("A plate.", vec![]).unwrap();
    let (tried, request, wait) = again(&mut late, id, too_long(Some(16_384)));
    assert_eq!(wait, 0);
    let mut known = chat(Some(16_384));
    let (_, sized) = known.send("A plate.", vec![]).unwrap();
    assert_eq!(request, sized);

    // The same window again: another try would change nothing.
    let ended = late.finish(
        tried,
        String::new(),
        too_long(Some(16_384)),
        &mut App::default(),
    );
    assert_eq!(ended, Finished::Idle);
    assert_eq!(entry(&late, tried).state, State::Failed);

    // A server that names no window.
    let mut silent = chat(None);
    let (id, _) = silent.send("A plate.", vec![]).unwrap();
    let ended = silent.finish(id, String::new(), too_long(None), &mut App::default());
    assert_eq!(ended, Finished::Idle);

    // One whose window cannot hold the message at all.
    let mut small = chat(None);
    let (id, _) = small.send("A plate.", vec![]).unwrap();
    let ended = small.finish(
        id,
        String::new(),
        too_long(Some(4_096)),
        &mut App::default(),
    );
    assert_eq!(ended, Finished::Idle);
    let last = entry(&small, id);
    assert_eq!((last.state, last.retry), (State::Limit, None));
    assert_eq!(last.limit.unwrap().limit, Limit::Window);
}

#[test]
fn a_server_that_shrinks_its_window_costs_a_turn_its_oldest_results_only() {
    // Ollama started again with a smaller window in the middle of a turn.
    let mut chat = chat(Some(32_768));
    let mut app = App {
        size: 6_000,
        ..App::default()
    };
    let (mut id, _) = chat.send("Look at every part.", vec![]).unwrap();
    for _ in 0..6 {
        match chat.finish(id, String::new(), reading(), &mut app) {
            Finished::Next { id: next, .. } => id = next,
            other => panic!("{other:?}"),
        }
    }
    let shrunk = chat.finish(id, String::new(), too_long(Some(16_384)), &mut app);
    let Finished::Again { id, request, wait } = shrunk else {
        panic!("{shrunk:?}");
    };
    assert_eq!(wait, Duration::ZERO);
    let used = acw_agent::context::request_tokens(&request) + u64::from(request.max_tokens);
    assert!(used <= 16_384, "{used}");
    let said = format!("{:?}", request.messages);
    assert!(said.contains("Its result is left out"));
    assert!(said.contains(&"x".repeat(6_000)), "the last result stays");
    assert_eq!(chat.turn(), Some(id));
}

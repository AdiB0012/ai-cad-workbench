//! The project's memory in the conversation (F-212, NF-12): every turn
//! starts with what the user decided, and the assistant's offers to remember
//! more wait for a click without holding the turn up.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use acw_agent::saved::Origin;
use acw_agent::{
    AgentError, Answered, Assertion, Cause, Check, Confirm, Conversation, Decided, Depth, Finished,
    Host, Look, Memory, OfferState, Outcome, PlanInput, Ran, Summary, Verdict, Waiting,
};
use acw_core::{ChangeSet, Decision, ProjectState};
use acw_gateway::{Abilities, ChatRequest, Part, Reply, Stop, ToolCall, Usage};
use acw_tools::{Context, Registry};
use serde_json::{Value, json};

const AT: &str = "2026-12-26T12:00:00Z";

const M3: &str = "Always M3 screws in heat inserts";

/// Answers every call the registry takes, until `stopped`. A tool whose name
/// says `find_faces` quotes outside text.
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
        Some(Answered {
            envelope,
            quotes_outside_text: call.name == "find_faces",
        })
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

fn offering(decision: &str) -> (&'static str, Value) {
    ("propose_decision", json!({ "decision": decision }))
}

fn plan() -> Value {
    json!({
        "steps": ["A plate"],
        "assertions": [{ "id": "a", "kind": "size", "part": "p", "axis": "Z", "min_mm": 1.0 }]
    })
}

fn questions() -> Value {
    json!({ "questions": [{ "question": "How long?", "default": "60 mm" }] })
}

/// A summary with `decided`, numbered as their places say.
fn knowing(decided: &[(u32, &str, Option<&str>)], unconfirmed: usize) -> Summary {
    let decided = decided.iter().map(|(number, decision, why)| Decided {
        number: *number,
        decision: (*decision).into(),
        why: why.map(str::to_string),
    });
    let model = json!({ "parts": [], "parameters": {}, "warnings": [] });
    Summary {
        features: model.clone(),
        outline: model,
        made_for: None,
        memory: Memory {
            decided: decided.collect(),
            unconfirmed,
        },
    }
}

/// Sends `text` and answers it with `calls`: what comes next.
fn turn(chat: &mut Conversation, text: &str, calls: &[(&str, Value)]) -> Finished {
    let (id, _) = chat.send(text, vec![]).unwrap();
    chat.finish(id, String::new(), calling(calls), &mut App::default())
}

fn end(chat: &mut Conversation, next: Finished) {
    let Finished::Next { id, .. } = next else {
        panic!("the turn goes on");
    };
    let done = chat.finish(id, String::new(), calling(&[]), &mut App::default());
    assert_eq!(done, Finished::Idle);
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

fn not_run(chat: &Conversation) -> String {
    let calls = chat.entries().iter().flat_map(|entry| &entry.calls);
    match &calls.last().unwrap().ran {
        Ran::NotRun(why) => why.clone(),
        Ran::Answered(envelope) => panic!("it ran: {envelope}"),
    }
}

/// The offer waits on a card, and the turn goes on as if it were not there.
#[test]
fn an_offer_holds_nothing_up() {
    let mut chat = Conversation::starting_at(1);
    let next = turn(&mut chat, "For this project, always M3.", &[offering(M3)]);
    let Finished::Next { ref request, .. } = next else {
        panic!("the turn goes on");
    };
    assert!(request.tools.iter().any(|t| t.name == "propose_decision"));
    assert_eq!(chat.waiting(), None);
    let offer = chat.offer_waiting(0).unwrap();
    assert_eq!((offer.decision.as_str(), offer.outside), (M3, false));
    assert_eq!((offer.reply, offer.state), (2, OfferState::Offered));
    end(&mut chat, next);
    // It still waits after other messages.
    let next = turn(&mut chat, "How heavy is the plate?", &[]);
    assert_eq!(next, Finished::Idle);
    assert!(chat.offer_waiting(0).is_some());

    // Beside questions or a plan, the turn ends with those.
    for (call, waits) in [
        (("ask_questions", questions()), Waiting::Answers),
        (("submit_plan", plan()), Waiting::Approval),
    ] {
        for calls in [[offering(M3), call.clone()], [call.clone(), offering(M3)]] {
            let mut chat = Conversation::starting_at(1);
            assert_eq!(
                turn(&mut chat, "Always M3. A mount.", &calls),
                Finished::Idle
            );
            assert_eq!(chat.waiting(), Some(waits));
            assert_eq!(chat.offers().len(), 1);
        }
    }
}

#[test]
fn the_user_decides_once_on_each_offer() {
    let mut chat = Conversation::starting_at(1);
    let next = turn(
        &mut chat,
        "Always M3, and PLA only.",
        &[offering(M3), offering("PLA only")],
    );
    end(&mut chat, next);
    chat.keep_offer(1).unwrap();
    chat.decline_offer(0).unwrap();
    let states: Vec<OfferState> = chat.offers().iter().map(|o| o.state).collect();
    assert_eq!(states, [OfferState::Declined, OfferState::Kept]);
    for at in [0, 1, 2] {
        assert_eq!(chat.keep_offer(at), Err(AgentError::NoOffer));
        assert_eq!(chat.decline_offer(at), Err(AgentError::NoOffer));
        assert!(chat.offer_waiting(at).is_none());
    }
}

/// An assistant that offers the same thing with every message is a nuisance.
#[test]
fn an_offer_is_made_once() {
    let mut chat = Conversation::starting_at(1);
    let calls = [offering(M3), offering("always M3 screws in heat inserts.")];
    let next = turn(&mut chat, "Always M3.", &calls);
    end(&mut chat, next);
    assert_eq!(chat.offers().len(), 1);
    assert!(not_run(&chat).contains("its card waits"));
    chat.decline_offer(0).unwrap();
    let next = turn(&mut chat, "Another plate.", &[offering(M3)]);
    end(&mut chat, next);
    assert!(not_run(&chat).contains("said no"));
    assert_eq!(chat.offers().len(), 1);

    // One the user kept and took out again may come back.
    let mut chat = Conversation::starting_at(1);
    let next = turn(&mut chat, "Always M3.", &[offering(M3)]);
    end(&mut chat, next);
    chat.keep_offer(0).unwrap();
    let next = turn(&mut chat, "M3 after all.", &[offering(M3)]);
    end(&mut chat, next);
    assert_eq!(chat.offers().len(), 2);
}

/// What the user has decided is not offered again. One in the same words that
/// came with the project is not theirs, so the user's own word gets a card
/// (NF-12).
#[test]
fn an_offer_of_what_the_user_decided_already_is_refused() {
    let replacing = |decision: &str, why: &str| {
        let input = json!({ "decision": decision, "why": why, "replaces": 2 });
        ("propose_decision", input)
    };
    let offers = |decided: &[(u32, &str, Option<&str>)], call: (&str, Value)| {
        let mut chat = Conversation::starting_at(1);
        chat.set_summary(Some(knowing(decided, 1)));
        let next = turn(&mut chat, "Always M3.", &[call]);
        end(&mut chat, next);
        if chat.offers().is_empty() {
            assert!(not_run(&chat).contains("keeps this decision"));
        }
        chat.offers().len()
    };
    let own = [(2, M3, Some("One key")), (3, "PLA only", None)];
    assert_eq!(
        offers(&own, offering("always M3 screws in heat inserts.")),
        0
    );
    assert_eq!(offers(&own, replacing(M3, "One key")), 0);
    assert_eq!(offers(&own, replacing("PLA only", "One key")), 0);
    // A new reason for the one it replaces is worth an offer.
    assert_eq!(offers(&own, replacing(M3, "I have a box of them")), 1);
    // The one that came with the project is counted, and may say just this.
    assert_eq!(offers(&[], offering(M3)), 1);
}

/// A new conversation knows what the user decided, in every phase, on a
/// model that only talks, and in a window too small for the summary.
#[test]
fn every_turn_starts_with_what_the_user_decided() {
    let decided = [(1, M3, Some("one key")), (3, "PLA only", None)];
    let expected = "The user decided for the whole project:\n\
                    1. Always M3 screws in heat inserts (why: one key)\n\
                    3. PLA only\n\
                    Follow this, and ask nothing it answers.";
    let mut chat = Conversation::starting_at(1);
    chat.set_summary(Some(knowing(&decided, 1)));
    let (id, request) = chat.send("A mount.", vec![]).unwrap();
    let text = said(&request);
    assert!(text.starts_with(expected), "{text}");
    assert!(text.contains("[Not counted: 1 that came with the project"));
    let asked = calling(&[("ask_questions", questions())]);
    chat.finish(id, String::new(), asked, &mut App::default());
    let (id, request) = chat.answer(&[None], vec![]).unwrap();
    // Only the newest message has them: an entry that goes is gone.
    assert_eq!(said(&request).matches(expected).count(), 1);
    let planned = calling(&[("submit_plan", plan())]);
    chat.finish(id, String::new(), planned, &mut App::default());
    let (_, request) = chat.approve(id, None, vec![]).unwrap();
    assert_eq!(said(&request).matches(expected).count(), 1);

    for tools in [true, false] {
        let mut chat = Conversation::starting_at(1);
        chat.set_abilities(Abilities {
            tools,
            context_tokens: Some(12_288),
            ..Abilities::default()
        });
        let mut large = knowing(&decided, 0);
        large.features = json!({ "parts": ["x".repeat(60_000)] });
        large.outline = large.features.clone();
        chat.set_summary(Some(large));
        let (_, request) = chat.send("A mount.", vec![]).unwrap();
        let text = said(&request);
        assert!(text.starts_with(expected), "{text}");
        assert!(text.contains("summary of the model is left out"));
    }
}

/// NF-12: what a picture or a file says must not turn into the user's word.
#[test]
fn an_offer_after_outside_text_is_marked() {
    let mut chat = Conversation::starting_at(1);
    // Read in the same reply, or in a turn before.
    let next = turn(
        &mut chat,
        "What is on the plate?",
        &[
            offering("Before"),
            ("find_faces", json!({ "part": "p" })),
            offering("After"),
        ],
    );
    end(&mut chat, next);
    let next = turn(&mut chat, "Go on.", &[offering("Later")]);
    end(&mut chat, next);
    let marks: Vec<bool> = chat.offers().iter().map(|o| o.outside).collect();
    assert_eq!(marks, [false, true, true]);

    // A conversation somebody else wrote is outside text as a whole.
    let mut chat = Conversation::starting_at(1);
    chat.set_origin(Origin::Elsewhere);
    let next = turn(&mut chat, "Go on.", &[offering(M3)]);
    end(&mut chat, next);
    assert!(chat.offers()[0].outside);
}

/// The model knows a decision by the number the turn's message gives it.
#[test]
fn an_offer_names_the_decision_it_changes() {
    let mut chat = Conversation::starting_at(1);
    chat.set_summary(Some(knowing(&[(2, M3, None)], 1)));
    let changing = |number: u32| {
        let input = json!({ "decision": "Always M4", "why": "I have a box", "replaces": number });
        ("propose_decision", input)
    };
    // The first one nobody confirmed, and the model does not know it.
    let next = turn(&mut chat, "M4 from now on.", &[changing(1)]);
    end(&mut chat, next);
    assert!(not_run(&chat).contains("no decision 1"));
    let next = turn(&mut chat, "M4 from now on.", &[changing(2)]);
    end(&mut chat, next);
    let offer = &chat.offers()[0];
    assert_eq!(offer.replaces.as_deref(), Some(M3));
    assert_eq!(offer.why.as_deref(), Some("I have a box"));
}

#[test]
fn a_stopped_reply_offers_nothing() {
    let mut chat = Conversation::starting_at(1);
    let (id, _) = chat.send("Always M3.", vec![]).unwrap();
    let mut app = App { stopped: true };
    let ended = chat.finish(id, String::new(), calling(&[offering(M3)]), &mut app);
    assert_eq!(ended, Finished::Idle);
    assert!(chat.offers().is_empty());
}

/// D-11: the cards come back with the conversation, as the user left them.
#[test]
fn the_offers_come_back_with_the_conversation() {
    let mut chat = Conversation::starting_at(1);
    let mut file = String::new();
    let mut save = |chat: &mut Conversation| {
        file.push_str(&chat.unsaved_step(AT).unwrap());
        chat.step_saved();
        assert!(chat.unsaved_step(AT).is_none());
        file.clone()
    };
    let calls = [
        offering(M3),
        offering("PLA only"),
        offering("Walls of 2 mm"),
    ];
    let next = turn(&mut chat, "Always so.", &calls);
    end(&mut chat, next);
    save(&mut chat);
    chat.keep_offer(0).unwrap();
    save(&mut chat);
    chat.decline_offer(2).unwrap();
    let text = save(&mut chat);
    let back = Conversation::restore(&text, 101).unwrap();
    let states: Vec<OfferState> = back.offers().iter().map(|o| o.state).collect();
    use OfferState::{Declined, Kept, Offered};
    assert_eq!(states, [Kept, Offered, Declined]);
    assert_eq!(back.offers()[1].decision, "PLA only");
    assert_eq!(back.offers()[1].reply, 102);
    // The whole conversation again, after its file was lost.
    chat.save_again();
    let whole = Conversation::restore(&chat.unsaved_step(AT).unwrap(), 101).unwrap();
    assert_eq!(whole.offers(), back.offers());
    // A file that lacks one names its place.
    let broken = text.replace("\"at\":1,", "\"at\":7,");
    let err = Conversation::restore(&broken, 101).unwrap_err();
    assert!(err.to_string().contains("offer 1 is missing"), "{err}");
}

/// The input an offer makes is one the project's tools take.
#[test]
fn an_offer_is_worded_as_the_project_keeps_it() {
    let mut chat = Conversation::starting_at(1);
    let next = turn(&mut chat, "M3.", &[offering("  Always\n M3 ")]);
    end(&mut chat, next);
    let offer = &chat.offers()[0];
    assert_eq!(offer.decision, "Always M3");
    let kept = Decision {
        decision: offer.decision.clone(),
        ..Decision::default()
    };
    let change = ChangeSet::default().set_decisions(vec![kept]);
    assert!(ProjectState::new().apply(&change).is_ok());
}

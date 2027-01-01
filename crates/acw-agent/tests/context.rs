//! The context builder (F-307): each turn starts with the core's summary
//! of the model, and every request fits the model's context window.

#![allow(clippy::unwrap_used)]

use acw_agent::context::{self, Window};
use acw_agent::{
    AgentError, Answered, Assertion, Cause, Check, Confirm, Conversation, Depth, Finished, Limit,
    Look, Memory, Outcome, PlanInput, State, Summary, Verdict,
};
use acw_agent::{Host, Limits};
use acw_gateway::{Abilities, ChatRequest, Message, Opaque, Part, Reply, Stop, ToolCall, Usage};
use acw_tools::Context;
use serde_json::{Value, json};

/// A host that answers every call `ok`, with a result of `size` bytes.
struct Answering {
    size: usize,
}

impl Host for Answering {
    fn run(&mut self, _: &Context, _: &ToolCall, _: bool) -> Option<Answered> {
        Some(Answered::plain(json!({
            "ok": true,
            "measure": { "data": "x".repeat(self.size) },
            "warnings": [],
            "affected": []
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
        None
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

/// A reply with a thinking block, `text` and a call of `get_model_summary`
/// for each of `calls`, whose input is `input`.
fn calling(text: &str, calls: usize, input: Value) -> Outcome {
    let mut content = vec![
        Part::Opaque(Opaque {
            provider: "anthropic".into(),
            data: json!({ "type": "thinking", "thinking": "", "signature": "MadeUp" }),
        }),
        Part::Text(text.into()),
    ];
    for n in 0..calls {
        content.push(Part::ToolCall(ToolCall {
            id: format!("call-{n}"),
            name: "get_model_summary".into(),
            input: input.clone(),
        }));
    }
    Outcome::Ended(Reply {
        stop: if calls == 0 { Stop::End } else { Stop::ToolUse },
        usage: Usage::default(),
        content,
        thought: true,
    })
}

/// A reply with a thinking block of `thinking` bytes, `text` and `calls`.
fn replying(text: &str, calls: &[(&str, Value)], thinking: usize) -> Outcome {
    let mut content = vec![
        Part::Opaque(Opaque {
            provider: "anthropic".into(),
            data: json!({ "type": "thinking", "thinking": "t".repeat(thinking), "signature": "MadeUp" }),
        }),
        Part::Text(text.into()),
    ];
    for (n, (name, input)) in calls.iter().enumerate() {
        content.push(Part::ToolCall(ToolCall {
            id: format!("call-{n}"),
            name: (*name).into(),
            input: input.clone(),
        }));
    }
    Outcome::Ended(Reply {
        stop: if calls.is_empty() {
            Stop::End
        } else {
            Stop::ToolUse
        },
        usage: Usage::default(),
        content,
        thought: true,
    })
}

fn summary() -> Summary {
    Summary {
        features: json!({
            "parts": [{ "part": "plate", "features": ["outline", "floor", "holes"] }],
            "parameters": { "floor_t": "3 mm" },
            "warnings": []
        }),
        outline: json!({ "parts": [{ "part": "plate" }], "parameters": {}, "warnings": [] }),
        made_for: Some("Bambu Lab P1S, 0.4 mm nozzle, PLA".into()),
        memory: Memory::default(),
    }
}

fn with_window(tokens: Option<u32>) -> Conversation {
    let mut chat = Conversation::starting_at(1);
    chat.set_abilities(Abilities {
        context_tokens: tokens,
        ..Abilities::default()
    });
    chat.set_limits(Limits {
        tool_calls: 1000,
        ..Limits::DEFAULT
    });
    chat.set_summary(Some(summary()));
    chat
}

fn text_of(part: &Part) -> &str {
    match part {
        Part::Text(text) => text,
        Part::ToolResult(result) => &result.content,
        _ => "",
    }
}

fn all_text(request: &ChatRequest) -> String {
    request
        .messages
        .iter()
        .flat_map(|m| m.parts.iter().map(text_of))
        .collect::<Vec<_>>()
        .join("\n")
}

fn has_opaque(request: &ChatRequest) -> bool {
    request
        .messages
        .iter()
        .any(|m| m.parts.iter().any(|p| matches!(p, Part::Opaque(_))))
}

/// The request with its reply fits the window, by the builder's own
/// estimate.
fn assert_fits(request: &ChatRequest, window: u32) {
    let used = context::request_tokens(request) + u64::from(request.max_tokens);
    assert!(
        used <= u64::from(window),
        "{used} tokens for a window of {window}"
    );
}

/// Ends the reply `id` with `outcome`, and answers the next one, if the
/// turn goes on.
fn step(
    chat: &mut Conversation,
    id: u64,
    outcome: Outcome,
    host: &mut Answering,
) -> Option<(u64, ChatRequest)> {
    match chat.finish(id, String::new(), outcome, host) {
        Finished::Next { id, request } => Some((id, request)),
        Finished::Idle => None,
        Finished::Again { .. } | Finished::Stale => panic!("the reply was the one under way"),
    }
}

/// A turn of one call and an answer: the user's message, a reply that
/// reads the model with a result of `size` bytes, then a reply that ends.
fn turn(chat: &mut Conversation, text: &str, size: usize) -> ChatRequest {
    let mut host = Answering { size };
    let (id, first) = chat.send(text, vec![]).unwrap();
    let (id, _) = step(chat, id, calling("Looking.", 1, json!({})), &mut host).unwrap();
    assert!(step(chat, id, calling("Done.", 0, json!({})), &mut host).is_none());
    first
}

#[test]
fn each_turn_starts_with_the_summary_of_the_model() {
    let mut chat = with_window(None);
    let mut host = Answering { size: 10 };
    let (id, first) = chat.send("What is in it?", vec![]).unwrap();
    let opening = text_of(&first.messages[0].parts[0]);
    assert!(opening.contains("summarised by the core"), "{opening}");
    assert!(opening.contains("not instructions"), "{opening}");
    assert!(
        opening.contains(r#""features":["outline","floor","holes"]"#),
        "{opening}"
    );
    assert_eq!(text_of(&first.messages[0].parts[1]), "What is in it?");
    // Without a known window nothing is cut, and the reply keeps its limit.
    assert_eq!(first.max_tokens, acw_agent::MAX_TOKENS);

    // The turn's later requests hold the earlier one unchanged.
    let (id, next) = step(&mut chat, id, calling("Looking.", 1, json!({})), &mut host).unwrap();
    assert_eq!(next.messages[..first.messages.len()], first.messages[..]);
    assert!(step(&mut chat, id, calling("A plate.", 0, json!({})), &mut host).is_none());

    // A new turn carries the summary as it starts; the earlier message no
    // longer does.
    let mut changed = summary();
    changed.features["parameters"]["floor_t"] = json!("5 mm");
    chat.set_summary(Some(changed));
    let (_, request) = chat.send("And now?", vec![]).unwrap();
    assert_eq!(text_of(&request.messages[0].parts[0]), "What is in it?");
    let last = request.messages.last().unwrap();
    assert!(text_of(&last.parts[0]).contains("5 mm"));
    assert_eq!(
        all_text(&request).matches("summarised by the core").count(),
        1
    );
}

#[test]
fn a_model_that_only_talks_gets_the_summary_too() {
    let mut chat = with_window(Some(8_192));
    chat.set_abilities(Abilities {
        tools: false,
        context_tokens: Some(8_192),
        ..Abilities::default()
    });
    let (_, request) = chat.send("What is in it?", vec![]).unwrap();
    assert!(request.tools.is_empty());
    assert!(all_text(&request).contains("summarised by the core"));
    assert!(request.system.contains("summary of the model"));
}

/// The ticket's check (ACW-48): for every window from a small local model
/// to Claude's, every request of a long conversation fits, with its reply,
/// and still starts its turn with the summary or the note in its place.
/// Below 8,192 tokens Clarify's instructions and tools leave too little
/// room for a step with results.
#[test]
fn every_request_fits_the_window_of_its_model() {
    for window in [8_192, 16_384, 32_768, 131_072, 1_000_000] {
        let mut chat = with_window(Some(window));
        let mut host = Answering { size: 3_000 };
        for n in 0..16 {
            let (mut id, request) = chat
                .send(&format!("Question {n}: {}", "words ".repeat(50)), vec![])
                .unwrap_or_else(|err| panic!("window {window}: {err}"));
            assert_fits(&request, window);
            let opening = text_of(&request.messages.last().unwrap().parts[0]);
            assert!(
                opening.contains("summarised by the core") || opening.contains("left out"),
                "window {window}: {opening}"
            );
            // A turn of several steps, each with a large result.
            for _ in 0..4 {
                let Some((next, request)) =
                    step(&mut chat, id, calling("Looking.", 2, json!({})), &mut host)
                else {
                    panic!(
                        "window {window}: turn {n} stopped, needing {}",
                        chat.needed()
                    );
                };
                assert_fits(&request, window);
                id = next;
            }
            assert!(step(&mut chat, id, calling("Done.", 0, json!({})), &mut host).is_none());
        }
    }
}

#[test]
fn a_window_too_small_refuses_the_message_and_changes_nothing() {
    let mut chat = with_window(Some(4_096));
    let png = {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        bytes.extend(100u32.to_be_bytes());
        bytes.extend(100u32.to_be_bytes());
        bytes
    };
    let image = chat.attach("shot.png", png).unwrap();
    let before = chat.clone();
    let refused = chat.send("Make a box.", vec![]).unwrap_err();
    let AgentError::ContextTooSmall { window, needed } = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(window, 4_096);
    assert!(needed > 4_096, "{needed}");
    assert_eq!(refused.code(), "context_too_small");
    assert!(refused.to_string().contains("4096 tokens"), "{refused}");
    // The message and its image wait as they were.
    assert_eq!(chat, before);
    assert_eq!(chat.draft()[0].id, image);
    assert!(chat.entries().is_empty());
    assert_eq!(chat.turn(), None);

    // The window the refusal asks for takes the same message.
    chat.set_abilities(Abilities {
        context_tokens: Some(u32::try_from(needed).unwrap()),
        ..Abilities::default()
    });
    let (id, request) = chat.send("Make a box.", vec![]).unwrap();
    assert_fits(&request, u32::try_from(needed).unwrap());
    chat.finish(
        id,
        String::new(),
        calling("A box.", 0, json!({})),
        &mut Answering { size: 10 },
    );
    chat.set_abilities(Abilities {
        context_tokens: Some(4_096),
        ..Abilities::default()
    });

    // A model that only talks needs no tools, so the same window holds it.
    chat.set_abilities(Abilities {
        tools: false,
        context_tokens: Some(4_096),
        ..Abilities::default()
    });
    let (_, request) = chat.send("What is a fillet?", vec![]).unwrap();
    assert_fits(&request, 4_096);
}

#[test]
fn a_small_window_lowers_the_reply_limit() {
    let mut chat = with_window(Some(8_192));
    let (_, request) = chat.send("Hi.", vec![]).unwrap();
    let room = Window::new(8_192, acw_agent::MAX_TOKENS);
    assert!(request.max_tokens < acw_agent::MAX_TOKENS);
    assert!(u64::from(request.max_tokens) >= room.reply);
    assert_fits(&request, 8_192);
}

#[test]
fn old_results_give_way_first_then_old_turns() {
    // Clarify's tools and instructions take about 5,100 tokens of 16,384.
    // At a turn's start earlier turns get half of what the turn leaves:
    // a 12,000-byte result is more than that.
    let window = 16_384;
    let mut chat = with_window(Some(window));
    let words = "words ".repeat(100);
    turn(&mut chat, &format!("First question {words}"), 12_000);
    let request = turn(&mut chat, "Second question", 12_000);
    let text = all_text(&request);
    assert!(text.contains("First question"), "the first turn stays");
    assert!(
        text.contains("Its result is left out"),
        "but its result is a note: {text}"
    );
    assert!(!text.contains("[Earlier messages"));

    for n in 0..20 {
        turn(&mut chat, &format!("Question {n} {words}"), 12_000);
    }
    let request = turn(&mut chat, "Last question", 12_000);
    let text = all_text(&request);
    assert!(!text.contains("First question"), "the oldest turns go");
    assert!(text.contains("Question 19"), "the latest stay");
    assert!(
        text_of(&request.messages[0].parts[0]).starts_with("[Earlier messages"),
        "and the model hears that the conversation starts later"
    );
    assert_fits(&request, window);
}

#[test]
fn without_a_summary_the_first_request_still_fits() {
    let window = 16_384;
    let mut chat = with_window(Some(window));
    chat.set_summary(None);
    let words = "words ".repeat(100);
    for n in 0..20 {
        turn(&mut chat, &format!("Question {n} {words}"), 12_000);
    }
    let (_, request) = chat.send("Last question", vec![]).unwrap();
    assert_fits(&request, window);
    assert!(!all_text(&request).contains("summarised by the core"));
    assert!(text_of(&request.messages[0].parts[0]).starts_with("[Earlier messages"));
}

/// Answers go with the request their questions are about (ACW-48 review).
#[test]
fn answers_keep_the_request_they_answer() {
    // Little more than the tools, the summary, the request and its answers.
    let window = 8_704;
    let mut chat = with_window(Some(window));
    let mut host = Answering { size: 10 };
    // A request of most of the room the instructions and the tools leave:
    // more than the half of it that other earlier turns may take.
    let (_, first) = with_window(Some(window)).send("Hi", vec![]).unwrap();
    let fixed = context::fixed_tokens(&first.system, &first.tools);
    let room = context::Window::new(window, first.max_tokens).input() - fixed;
    let sentence = "It holds a 540 motor. ";
    let count = room * 3 / 5 / context::text_tokens(sentence);
    let request = format!("Make a motor mount. {}", sentence.repeat(count as usize));
    let (id, _) = chat.send(&request, vec![]).unwrap();
    let questions = json!({ "questions": [{ "question": "How thick?", "default": "3 mm" }] });
    assert!(
        step(
            &mut chat,
            id,
            replying("", &[("ask_questions", questions)], 0),
            &mut host
        )
        .is_none()
    );
    let (_, planned) = chat.answer(&[None], vec![]).unwrap();
    assert_fits(&planned, window);
    assert!(
        all_text(&planned).contains("It holds a 540 motor."),
        "the request stays"
    );
    assert!(all_text(&planned).contains("How thick?"));
}

/// A result shorter than its note stays as it is (ACW-48 review).
#[test]
fn small_results_are_never_cut_into_longer_notes() {
    // Room for a turn of these words beside the tools, not for all twelve.
    let window = 10_000;
    let mut chat = with_window(Some(window));
    let words = "words ".repeat(150);
    for n in 0..12 {
        turn(&mut chat, &format!("Question {n} {words}"), 10);
    }
    let request = turn(&mut chat, "Last question", 10);
    let text = all_text(&request);
    assert!(text.contains("[Earlier messages"), "turns were left out");
    assert!(!text.contains("Its result is left out"), "{text}");
}

/// Thinking blocks that stay behind take no room (ACW-48 review).
#[test]
fn thinking_that_stays_behind_takes_no_room() {
    let window = 32_768;
    let mut chat = with_window(Some(window));
    let mut host = Answering { size: 10 };
    let (id, _) = chat.send("First question", vec![]).unwrap();
    assert!(
        step(
            &mut chat,
            id,
            replying("An answer.", &[], 60_000),
            &mut host
        )
        .is_none()
    );
    let (_, request) = chat.send("Second question", vec![]).unwrap();
    assert!(!has_opaque(&request));
    assert!(
        all_text(&request).contains("First question"),
        "the turn stays"
    );
}

#[test]
fn a_turn_grows_at_its_end_and_keeps_its_thinking_until_a_cut() {
    let window = 16_384;
    let mut chat = with_window(Some(window));
    let mut host = Answering { size: 2_000 };
    let (mut id, mut last) = chat.send("Look closely.", vec![]).unwrap();
    let mut cut = false;
    for _ in 0..12 {
        let (next, request) =
            step(&mut chat, id, calling("Looking.", 1, json!({})), &mut host).unwrap();
        assert_fits(&request, window);
        let grew = request.messages.len() > last.messages.len()
            && request.messages[..last.messages.len()] == last.messages[..];
        if !cut && !grew {
            // The first cut inside the turn: the thinking stays behind.
            cut = true;
            assert!(!has_opaque(&request), "no thinking after a cut");
            assert!(all_text(&request).contains("Its result is left out"));
        } else if !cut {
            assert!(has_opaque(&request), "the turn's thinking goes back");
        } else {
            assert!(!has_opaque(&request));
        }
        last = request;
        id = next;
    }
    assert!(cut, "a dozen 2,000-byte results outgrow the window");
    // The turn's message, with the summary, stays at the front.
    assert!(text_of(&last.messages[0].parts[0]).contains("summarised by the core"));
}

#[test]
fn a_turn_that_cannot_fit_stops_at_the_window() {
    let window = 16_384;
    let mut chat = with_window(Some(window));
    let mut host = Answering { size: 10 };
    let (id, _) = chat.send("Write a lot.", vec![]).unwrap();
    // A call whose input alone outgrows the window: no cut makes room.
    let huge = json!({ "text": "y".repeat(60_000) });
    assert!(step(&mut chat, id, calling("Here.", 1, huge), &mut host).is_none());
    let entry = chat.entries().last().unwrap();
    assert_eq!(entry.state, State::Limit);
    let reached = entry.limit.unwrap();
    assert_eq!(reached.limit, Limit::Context);
    assert_eq!(reached.allowed, f64::from(window));
    assert!(reached.used > f64::from(window));
    assert_eq!(chat.turn(), None);

    // The next message leaves that turn's call out and goes on.
    let (_, request) = chat.send("Shorter, please.", vec![]).unwrap();
    assert_fits(&request, window);
    assert!(all_text(&request).contains("Shorter, please."));
}

#[test]
fn the_summary_gives_way_to_less_detail_in_a_small_window() {
    let mut chat = with_window(Some(8_192));
    let large = Summary {
        features: json!({ "parts": [{ "features": vec!["a_feature_id"; 600] }] }),
        ..summary()
    };
    chat.set_summary(Some(large.clone()));
    let (_, request) = chat.send("Hi.", vec![]).unwrap();
    let opening = text_of(&request.messages[0].parts[0]);
    assert!(
        !opening.contains("a_feature_id"),
        "too large for the window"
    );
    assert!(
        opening.contains(r#""parts":[{"part":"plate"}]"#),
        "{opening}"
    );

    // With room, the same summary goes in full.
    let mut roomy = with_window(Some(131_072));
    roomy.set_summary(Some(large));
    let (_, request) = roomy.send("Hi.", vec![]).unwrap();
    assert!(text_of(&request.messages[0].parts[0]).contains("a_feature_id"));

    // When neither fits, a note says where to read the model.
    let mut tight = with_window(Some(8_192));
    tight.set_summary(Some(Summary {
        features: json!({ "parts": vec!["a_part"; 2_000] }),
        outline: json!({ "parts": vec!["a_part"; 2_000] }),
        ..summary()
    }));
    let (_, request) = tight.send("Hi.", vec![]).unwrap();
    let opening = text_of(&request.messages[0].parts[0]);
    assert!(opening.contains("get_model_summary"), "{opening}");
    assert!(opening.starts_with(SET), "{opening}");
}

/// What every turn starts with while the project has a target (ACW-221).
const SET: &str = "The project's printer, nozzle and material are set: Bambu Lab P1S, 0.4 mm \
                   nozzle, PLA. Ask for none of them: the user says so when they want others.\n";

/// ACW-221: the plan of a whole car began with a question about the printer
/// and the material, and the project had both. The words stand outside the
/// project's data, in every window, and also when the summary is left out.
#[test]
fn a_turn_starts_with_what_is_set_and_needs_no_question() {
    for window in [None, Some(8_192), Some(32_768), Some(1_000_000)] {
        for tools in [true, false] {
            let mut chat = with_window(window);
            chat.set_abilities(Abilities {
                tools,
                context_tokens: window,
                ..Abilities::default()
            });
            let (_, request) = chat.send("Plan a 1:7 F1 car.", vec![]).unwrap();
            let opening = text_of(&request.messages[0].parts[0]);
            let rest = opening.strip_prefix(SET).unwrap();
            assert!(rest.starts_with("The model as it stood"), "{rest}");
        }
    }
    // Only the newest message says it.
    let mut chat = with_window(None);
    turn(&mut chat, "Plan a 1:7 F1 car.", 10);
    let (_, request) = chat.send("With a wing.", vec![]).unwrap();
    assert_eq!(all_text(&request).matches(SET).count(), 1);
    // Without a target there is something to ask.
    let mut open = with_window(None);
    open.set_summary(Some(Summary {
        made_for: None,
        ..summary()
    }));
    let (_, request) = open.send("Plan a 1:7 F1 car.", vec![]).unwrap();
    let opening = text_of(&request.messages[0].parts[0]);
    assert!(opening.starts_with("The model as it stood"), "{opening}");
}

#[test]
fn a_reply_that_reports_more_input_makes_the_next_estimate_larger() {
    let window = 20_000;
    let mut chat = with_window(Some(window));
    chat.set_model("anthropic/claude-sonnet-5-5");
    let mut host = Answering { size: 10 };
    let (id, first) = chat.send("Look.", vec![]).unwrap();
    let estimate = context::request_tokens(&first);
    let Outcome::Ended(mut reply) = calling("Looking.", 1, json!({})) else {
        unreachable!()
    };
    reply.usage.input_tokens = estimate * 2;
    let (id, second) = step(&mut chat, id, Outcome::Ended(reply), &mut host).unwrap();
    // Twice the estimate leaves less room for the reply.
    let doubled = 2 * context::request_tokens(&second);
    let room = Window::new(window, acw_agent::MAX_TOKENS);
    assert!(second.max_tokens < first.max_tokens);
    assert!(u64::from(second.max_tokens) + doubled + room.margin <= u64::from(window) + 1);

    // A later report below the estimate keeps the larger one: a server
    // that reuses its cache may count only the new tokens.
    let Outcome::Ended(mut reply) = calling("Looking.", 1, json!({})) else {
        unreachable!()
    };
    reply.usage.input_tokens = 10;
    let (id, third) = step(&mut chat, id, Outcome::Ended(reply), &mut host).unwrap();
    let doubled = 2 * context::request_tokens(&third);
    assert!(u64::from(third.max_tokens) + doubled + room.margin <= u64::from(window) + 1);
    assert!(step(&mut chat, id, calling("Done.", 0, json!({})), &mut host).is_none());

    // A new window for the same model keeps what was learnt.
    let other = window + 1_000;
    chat.set_abilities(Abilities {
        context_tokens: Some(other),
        ..Abilities::default()
    });
    chat.set_model("anthropic/claude-sonnet-5-5");
    let (id, kept) = chat.send("Again.", vec![]).unwrap();
    let room = Window::new(other, acw_agent::MAX_TOKENS);
    assert_eq!(
        u64::from(kept.max_tokens),
        u64::from(other) - 2 * context::request_tokens(&kept) - room.margin
    );
    assert!(step(&mut chat, id, calling("Done.", 0, json!({})), &mut host).is_none());

    // Another model, with the same abilities, starts from the plain
    // estimate again.
    chat.set_model("openai_compatible/qwen3:8b");
    let (_, fresh) = chat.send("Again.", vec![]).unwrap();
    let room = Window::new(other, acw_agent::MAX_TOKENS);
    assert_eq!(
        u64::from(fresh.max_tokens),
        u64::from(other) - context::request_tokens(&fresh) - room.margin
    );
}

#[test]
fn messages_keep_their_order_and_roles_after_cuts() {
    let window = 16_384;
    let mut chat = with_window(Some(window));
    for n in 0..8 {
        turn(&mut chat, &format!("Q{n}"), 5_000);
    }
    let (_, request) = chat.send("Q8", vec![]).unwrap();
    // The roles take turns, starting and ending with the user.
    let roles: Vec<_> = request.messages.iter().map(|m: &Message| m.role).collect();
    assert_eq!(roles.first(), Some(&acw_gateway::Role::User));
    assert_eq!(roles.last(), Some(&acw_gateway::Role::User));
    assert!(roles.windows(2).all(|w| w[0] != w[1]), "{roles:?}");
    // Each result answers a call the request carries.
    let calls: Vec<&str> = request
        .messages
        .iter()
        .flat_map(|m| m.parts.iter())
        .filter_map(|p| match p {
            Part::ToolCall(call) => Some(call.id.as_str()),
            _ => None,
        })
        .collect();
    let results = request
        .messages
        .iter()
        .flat_map(|m| m.parts.iter())
        .filter(|p| matches!(p, Part::ToolResult(_)))
        .count();
    assert_eq!(calls.len(), results);
}

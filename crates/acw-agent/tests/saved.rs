//! The conversation in its file (D-11, NF-08, NF-12, NF-13): what is
//! written, and what comes back after the app closed.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use acw_agent::saved::{CHAT_SCHEMA_VERSION, Origin, head};
use acw_agent::{
    Answered, Assertion, Cause, Check, Confirm, Conversation, Depth, Finished, Host, Look, Outcome,
    PlanInput, PlanState, Ran, State, Status, USE_TOOL, Verdict, Waiting,
};
use acw_gateway::{Abilities, Usage};
use acw_gateway::{ChatRequest, GatewayError, Opaque, Part, Price, Reply, Role, Stop, ToolCall};
use acw_tools::Context;
use serde_json::{Value, json};

const AT: &str = "2026-12-23T12:00:00Z";

/// Runs every call: a tool whose name says `import` quotes outside text,
/// and `export` waits for the user's click.
struct App {
    full: Verdict,
    /// The build leaves the model as it is.
    unchanged: bool,
}

impl Default for App {
    fn default() -> Self {
        Self {
            full: verdict(Status::Passed),
            unchanged: false,
        }
    }
}

impl Host for App {
    fn run(&mut self, _: &Context, call: &ToolCall, _: bool) -> Option<Answered> {
        Some(Answered {
            envelope: json!({ "ok": true, "measure": { "diameter_mm": 4.4 }, "warnings": [],
                "affected": ["plate"], "change": { "ops": [] } }),
            quotes_outside_text: call.name.contains("import"),
        })
    }
    fn verify(&mut self, _: &PlanInput, _: Depth, _: Option<&[String]>) -> Verdict {
        self.full.clone()
    }
    fn measure(&mut self, _: &[Assertion]) -> Vec<Check> {
        Vec::new()
    }

    fn confirm(&mut self, _: &Context, call: &ToolCall) -> Option<Confirm> {
        (call.name == "export").then_some(Confirm::AfterOutsideText)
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
        !self.unchanged
    }
}

fn verdict(status: Status) -> Verdict {
    Verdict {
        checks: vec![Check {
            id: "thick".into(),
            status,
            measured_mm: Some(4.0),
            detail: Some("the plan wants 3.95 to 4.05 mm".into()),
        }],
    }
}

/// A reply that said `text` and made `calls`, with a thinking block first.
fn replied(text: &str, calls: &[(&str, Value)]) -> Outcome {
    let mut content = vec![Part::Opaque(Opaque {
        provider: "anthropic".into(),
        data: json!({ "type": "thinking", "thinking": "hidden thoughts" }),
    })];
    if !text.is_empty() {
        content.push(Part::Text(text.into()));
    }
    for (n, (name, input)) in calls.iter().enumerate() {
        content.push(Part::ToolCall(ToolCall {
            id: format!("call-{}", n + 1),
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
        usage: Usage {
            input_tokens: 1_000,
            output_tokens: 100,
            ..Usage::default()
        },
        content,
        thought: true,
    })
}

fn plan() -> Value {
    json!({
        "summary": "A plate with one hole",
        "steps": ["A 10 mm square, 4 mm thick"],
        "assertions": [{ "id": "thick", "kind": "size", "part": "plate", "axis": "Z",
            "min_mm": 3.95, "max_mm": 4.05 }]
    })
}

/// A conversation and its file, written after each step as the app does.
struct Saving {
    chat: Conversation,
    file: String,
    /// Its builds leave the model as it is.
    unchanged: bool,
}

impl Saving {
    fn new() -> Self {
        let mut chat = Conversation::starting_at(1);
        chat.set_model("anthropic/claude-sonnet-5-5");
        chat.set_price(Some(Price::flat(3.0, 15.0)));
        Self {
            chat,
            file: String::new(),
            unchanged: false,
        }
    }

    fn save(&mut self) {
        if let Some(line) = self.chat.unsaved_step(AT) {
            assert!(line.ends_with('\n') && line.matches('\n').count() == 1);
            self.file.push_str(&line);
            self.chat.step_saved();
        }
        assert!(!self.chat.is_unsaved());
    }

    fn send(&mut self, text: &str) -> u64 {
        let (reply, _) = self.chat.send(text, vec![]).unwrap();
        self.save();
        reply
    }

    fn finish(&mut self, reply: u64, text: &str, calls: &[(&str, Value)]) -> Option<u64> {
        let finished = self.chat.finish(
            reply,
            text.into(),
            replied(text, calls),
            &mut App {
                unchanged: self.unchanged,
                ..App::default()
            },
        );
        self.save();
        match finished {
            Finished::Next { id, .. } => Some(id),
            _ => None,
        }
    }

    /// The conversation after the app closed here and opened again.
    fn reopened(&self) -> Conversation {
        Conversation::restore(&self.file, 100).unwrap()
    }
}

/// What the model would get with the next message.
fn next_request(chat: &Conversation) -> ChatRequest {
    let mut chat = chat.clone();
    chat.send("Why is that hole 4.4 mm?", vec![]).unwrap().1
}

fn said(request: &ChatRequest) -> String {
    format!("{:?}", request.messages)
}

/// A build with questions, answers, an edited plan and Verify, up to the
/// card that waits for the user.
fn built() -> Saving {
    let mut s = Saving::new();
    let reply = s.send("Make a motor mount.");
    let questions = json!({ "questions": [
        { "question": "Which motor?", "default": "28 mm", "options": ["28 mm", "36 mm"] }
    ] });
    s.finish(reply, "One question.", &[("ask_questions", questions)]);
    assert_eq!(s.chat.waiting(), Some(Waiting::Answers));
    let (reply, _) = s.chat.answer(&[None], vec![]).unwrap();
    s.save();
    s.finish(reply, "My plan.", &[("submit_plan", plan())]);
    let mut edited = plan();
    edited["summary"] = json!("A thicker plate");
    let edited: PlanInput = serde_json::from_value(edited).unwrap();
    let (act, _) = s.chat.approve(reply, Some(edited), vec![]).unwrap();
    s.save();
    let next = s
        .finish(act, "", &[("create_part", json!({ "id": "plate" }))])
        .unwrap();
    s.finish(next, "The hole is 4.4 mm wide.", &[]);
    assert_eq!(s.chat.waiting(), Some(Waiting::Review));
    s
}

#[test]
fn a_finished_conversation_comes_back_whole() {
    let mut s = built();
    s.chat.accept().unwrap();
    s.save();
    let back = s.reopened();

    // The model gets the same conversation as if the app had not closed.
    assert_eq!(next_request(&back).messages, next_request(&s.chat).messages);
    assert!(said(&next_request(&back)).contains("diameter_mm"));

    // The window shows the same messages, cards, answers and costs.
    assert_eq!(back.entries().len(), s.chat.entries().len());
    for (now, before) in back.entries().iter().zip(s.chat.entries()) {
        assert_eq!(now.id, before.id + 99);
        assert_eq!((now.role, now.state), (before.role, before.state));
        assert_eq!(now.text, before.text);
        assert_eq!(now.calls, before.calls);
        assert_eq!(now.answers, before.answers);
        assert_eq!(now.verdict, before.verdict);
        assert_eq!(now.thought, before.thought);
        assert_eq!(now.model, before.model);
    }
    let (now, before) = (&back.plans()[0], &s.chat.plans()[0]);
    assert_eq!(now.reply, before.reply + 99);
    assert_eq!(now.ended, before.ended.map(|id| id + 99));
    assert_eq!((now.state, now.rounds), (PlanState::Accepted, 1));
    assert_eq!(
        (&now.proposed, &now.approved, &now.verdict),
        (&before.proposed, &before.approved, &before.verdict)
    );
    assert_eq!(back.session(), s.chat.session());
    assert_eq!(back.spent(), s.chat.spent());
    assert_eq!(back.phase(), s.chat.phase());
    // Reading it back changed nothing, so there is nothing to write.
    assert!(!back.is_unsaved());
}

/// A build that changed nothing in the model ended by itself (ACW-210). It
/// comes back as that, not as a change the user never accepted, and the
/// model still hears why nobody did.
#[test]
fn a_build_that_changed_nothing_comes_back_as_one() {
    let mut s = Saving::new();
    s.unchanged = true;
    let reply = s.send("Check the plate again.");
    s.finish(reply, "My plan.", &[("submit_plan", plan())]);
    let (act, _) = s.chat.approve(reply, None, vec![]).unwrap();
    s.save();
    s.finish(act, "It holds.", &[]);
    assert_eq!(s.chat.waiting(), None);

    let back = s.reopened();
    let card = &back.plans()[0];
    assert_eq!((card.state, card.rounds), (PlanState::Unchanged, 1));
    assert_eq!(card.verdict, Some(verdict(Status::Passed)));
    assert_eq!(back.waiting(), None);
    assert_eq!(next_request(&back).messages, next_request(&s.chat).messages);
    let heard = said(&next_request(&back));
    assert!(heard.contains("changed nothing in the model"), "{heard}");
}

/// A build in a small window reaches further tools with `use_tool` (F-307).
/// The file holds the call as the model made it, and reads it back as the
/// tool that ran.
#[test]
fn a_call_through_use_tool_comes_back_as_the_tool_that_ran() {
    let mut s = Saving::new();
    let reply = s.send("Make a plate.");
    s.finish(reply, "", &[("submit_plan", plan())]);
    let (act, _) = s.chat.approve(reply, None, vec![]).unwrap();
    s.save();
    let create = json!({ "tool": "create_part", "input": { "id": "plate" } });
    let calls = [
        (USE_TOOL, json!({ "tool": "add_loft" })),
        (USE_TOOL, create),
    ];
    let next = s.finish(act, "", &calls).unwrap();
    s.finish(next, "Built.", &[]);
    s.chat.accept().unwrap();
    s.save();

    let named = |chat: &Conversation| -> Vec<String> {
        let calls = chat.entries().iter().flat_map(|e| &e.calls);
        calls.map(|c| c.call.name.clone()).collect()
    };
    assert_eq!(named(&s.chat), ["submit_plan", USE_TOOL, "create_part"]);
    let back = s.reopened();
    assert_eq!(named(&back), named(&s.chat));
    assert_eq!(next_request(&back).messages, next_request(&s.chat).messages);
}

/// ACW-213: a reply that failed and was asked for again, and a turn whose
/// window turned out too small.
#[test]
fn a_reply_that_was_asked_for_again_comes_back_as_one() {
    let mut s = Saving::new();
    let first = s.send("Make a plate.");
    let broken = || {
        Outcome::Failed(GatewayError::BadCall {
            why: "invalid character ':'".into(),
            usage: Usage::default(),
        })
    };
    let mut app = App::default();
    let Finished::Again { id, .. } = s.chat.finish(first, "Let me".into(), broken(), &mut app)
    else {
        panic!("asked for once more");
    };
    s.save();
    s.finish(id, "Which size?", &[]);

    let second = s.send("60 x 40 mm.");
    let long = |window| {
        Outcome::Failed(GatewayError::TooLong {
            message: "longer than the context length".into(),
            window,
        })
    };
    let again = s
        .chat
        .finish(second, String::new(), long(Some(16_384)), &mut app);
    let Finished::Again { id, .. } = again else {
        panic!("asked for once more");
    };
    s.save();
    assert_eq!(s.chat.sized(id, 4_096, &mut app), Finished::Idle);
    s.save();

    let back = s.reopened();
    let ends = |chat: &Conversation| -> Vec<_> {
        let entries = chat.entries().iter();
        entries
            .map(|e| (e.state, e.error.clone(), e.retry, e.limit))
            .collect()
    };
    assert_eq!(ends(&back), ends(&s.chat));
    let states: Vec<State> = back.entries().iter().map(|e| e.state).collect();
    use State::{Done, Limit, Retried};
    assert_eq!(states, [Done, Retried, Done, Done, Retried, Limit]);
    assert_eq!(next_request(&back).messages, next_request(&s.chat).messages);
}

/// ACW-192: the change set of a call holds every part it touched, in full.
/// It is in the action log and not in the conversation.
#[test]
fn a_result_keeps_no_change_set() {
    let s = built();
    assert!(!s.file.contains("\"change\""), "{}", s.file);
    assert!(!said(&next_request(&s.reopened())).contains("change\\\""));
    // A file of an earlier version may hold some: the model does not get
    // them either.
    let older = s.file.replace(
        "\"measure\":{\"diameter_mm\":4.4}",
        "\"change\":{\"parts\":\"everything\"},\"measure\":{\"diameter_mm\":4.4}",
    );
    assert_ne!(older, s.file);
    let back = Conversation::restore(&older, 100).unwrap();
    let said = said(&next_request(&back));
    assert!(
        said.contains("diameter_mm") && !said.contains("everything"),
        "{said}"
    );
}

#[test]
fn a_reply_that_was_under_way_is_all_that_a_crash_loses() {
    let mut s = Saving::new();
    let reply = s.send("Make a plate.");
    s.finish(reply, "Done.", &[]);
    s.send("Now a hole.");
    let back = s.reopened();
    let states: Vec<_> = back
        .entries()
        .iter()
        .map(|e| (e.role, e.state, e.text.as_str()))
        .collect();
    assert_eq!(
        states,
        [
            (Role::User, State::Done, "Make a plate."),
            (Role::Assistant, State::Done, "Done."),
            (Role::User, State::Done, "Now a hole."),
            (Role::Assistant, State::Interrupted, ""),
        ]
    );
    assert_eq!((back.turn(), back.waiting()), (None, None));
    // The lost reply names its model too, which only the state held.
    let sonnet = Some("anthropic/claude-sonnet-5-5");
    let models: Vec<_> = back.entries().iter().map(|e| e.model.as_deref()).collect();
    assert_eq!(models, [None, sonnet, None, sonnet]);
    next_request(&back);
}

/// UC-08: the user switches in mid-conversation, and each reply keeps the
/// name of the model that gave it, also after a restart.
#[test]
fn each_reply_names_the_model_that_gave_it() {
    let mut s = Saving::new();
    let reply = s.send("Make a plate.");
    s.finish(reply, "Done.", &[]);
    s.chat.set_model("openai_compatible/qwen/qwen3:8b");
    let reply = s.send("Now a hole.");
    s.finish(reply, "Done too.", &[]);
    let models = |chat: &Conversation| -> Vec<Option<String>> {
        chat.entries().iter().map(|e| e.model.clone()).collect()
    };
    let named = |model: &str| Some(model.to_string());
    let expected = [
        None,
        named("anthropic/claude-sonnet-5-5"),
        None,
        named("openai_compatible/qwen/qwen3:8b"),
    ];
    assert_eq!(models(&s.chat), expected);
    assert_eq!(models(&s.reopened()), expected);
    // The model hears nothing of it.
    assert!(!said(&next_request(&s.chat)).contains("sonnet"));

    // A conversation written before replies named their model still reads.
    let old: String = s
        .file
        .lines()
        .map(|line| {
            let mut step: Value = serde_json::from_str(line).unwrap();
            for entry in step["entries"].as_array_mut().into_iter().flatten() {
                entry.as_object_mut().unwrap().remove("model");
            }
            step.to_string() + "\n"
        })
        .collect();
    let old = Conversation::restore(&old, 1).unwrap();
    assert_eq!(models(&old), [None, None, None, None]);
}

#[test]
fn a_torn_step_leaves_the_steps_before_it() {
    // The app cuts a torn last line off before it reads the file; every
    // prefix of whole lines is a conversation of its own.
    let s = built();
    let lines: Vec<&str> = s.file.split_inclusive('\n').collect();
    assert!(lines.len() > 5);
    for n in 1..=lines.len() {
        let mut back = Conversation::restore(&lines[..n].concat(), 7).unwrap();
        assert_eq!(back.turn(), None);
        // Whatever step was the last, the conversation goes on.
        back.send("Go on.", vec![]).unwrap();
    }
}

#[test]
fn a_build_that_waited_for_accept_kept_nothing() {
    let s = built();
    let back = s.reopened();
    let card = &back.plans()[0];
    assert_eq!(card.state, PlanState::Lost);
    assert_eq!(back.waiting(), None);
    assert!(said(&next_request(&back)).contains("nothing of it was kept"));
    // What reading back changed is written with the next step.
    assert!(back.is_unsaved());
    let step = back.unsaved_step(AT).unwrap();
    let again = Conversation::restore(&format!("{}{step}", s.file), 1).unwrap();
    assert_eq!(again.plans()[0].state, PlanState::Lost);
    assert!(!again.is_unsaved());
}

#[test]
fn a_build_that_ran_kept_nothing_either() {
    let mut s = Saving::new();
    let reply = s.send("Make a plate.");
    s.finish(reply, "", &[("submit_plan", plan())]);
    s.chat.approve(reply, None, vec![]).unwrap();
    s.save();
    let back = s.reopened();
    assert_eq!(back.plans()[0].state, PlanState::Lost);
    let last = back.entries().last().unwrap();
    assert_eq!(last.state, State::Interrupted);
    assert_eq!(back.plans()[0].ended, Some(last.id));
    assert!(said(&next_request(&back)).contains("nothing of it was kept"));
}

#[test]
fn questions_and_a_plan_still_wait_after_a_restart() {
    let mut s = Saving::new();
    let reply = s.send("Make a plate.");
    let questions = json!({ "questions": [{ "question": "How thick?", "default": "4 mm" }] });
    s.finish(reply, "", &[("ask_questions", questions)]);
    let mut back = s.reopened();
    assert_eq!(back.questions().unwrap().items[0].question, "How thick?");
    let (reply, _) = back.answer(&[Some("5 mm".into())], vec![]).unwrap();
    assert_eq!(back.phase(), acw_agent::Phase::Plan);
    back.finish(
        reply,
        String::new(),
        replied("", &[("submit_plan", plan())]),
        &mut App::default(),
    );
    let step = back.unsaved_step(AT).unwrap();
    let mut again = Conversation::restore(&format!("{}{step}", s.file), 500).unwrap();
    let card = again.plans()[0].reply;
    assert_eq!(again.waiting(), Some(Waiting::Approval));
    let (_, request) = again.approve(card, None, vec![]).unwrap();
    assert!(said(&request).contains("A plate with one hole"));
}

#[test]
fn a_call_that_waited_for_a_click_did_not_run() {
    let mut s = Saving::new();
    let reply = s.send("Export it.");
    let look = ("get_model_summary", json!({}));
    s.finish(
        reply,
        "Exporting.",
        &[look.clone(), ("export", json!({ "part": "plate" })), look],
    );
    assert_eq!(s.chat.waiting(), Some(Waiting::Confirmation));
    let back = s.reopened();
    let last = back.entries().last().unwrap();
    assert_eq!((last.state, back.waiting()), (State::Interrupted, None));
    assert!(last.calls[0].ok());
    for call in &last.calls[1..] {
        assert_eq!(
            call.ran,
            Ran::NotRun("The project was closed before this call ran.".into())
        );
    }
    // Every call has its result, as providers ask.
    let request = next_request(&back);
    let count = |want: fn(&Part) -> bool| {
        let parts = request.messages.iter().flat_map(|m| &m.parts);
        parts.filter(|p| want(p)).count()
    };
    assert_eq!(count(|p| matches!(p, Part::ToolCall(_))), 3);
    assert_eq!(count(|p| matches!(p, Part::ToolResult(_))), 3);
}

#[test]
fn outside_text_stays_marked_after_a_restart() {
    // NF-12: what the model read from outside needs the user's click for
    // what leaves the project, however often the app restarts.
    let mut s = Saving::new();
    let reply = s.send("Hello.");
    s.finish(reply, "Hello.", &[]);
    assert!(!s.reopened().context().read_outside_text);

    let reply = s.send("Use my printer.");
    let next = s.finish(reply, "", &[("read_import", json!({}))]).unwrap();
    s.finish(next, "Read.", &[]);
    assert!(s.reopened().context().read_outside_text);
}

#[test]
fn an_image_is_kept_by_name_and_still_counts_as_outside_text() {
    let mut s = Saving::new();
    s.chat.set_abilities(Abilities {
        images: true,
        ..Abilities::default()
    });
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend(b"pixels of a sketch");
    s.chat.attach("sketch.png", bytes).unwrap();
    let reply = s.send("Like this.");
    s.finish(reply, "I see.", &[]);
    assert!(!s.file.contains("pixels"));

    let mut back = s.reopened();
    back.set_abilities(Abilities {
        images: true,
        ..Abilities::default()
    });
    let image = &back.entries()[0].images[0];
    assert_eq!((image.name.as_str(), image.bytes), ("sketch.png", 26));
    assert_eq!(image.image, None);
    assert!(back.context().read_outside_text);
    let request = next_request(&back);
    assert!(said(&request).contains("1 image(s) the user attached here were not kept"));
    assert!(
        !request
            .messages
            .iter()
            .flat_map(|m| &m.parts)
            .any(|p| matches!(p, Part::Image(_)))
    );
}

/// F-907: what the app told the model with a question is there after a
/// restart, for the user to read and for the model.
#[test]
fn what_the_app_found_stays_with_the_question() {
    let mut s = Saving::new();
    let (reply, _) = s
        .chat
        .ask(
            "Why did it break?",
            "Found: a thin wall.".into(),
            None,
            vec![],
        )
        .unwrap();
    s.finish(reply, "The wall.", &[]);
    let back = s.reopened();
    assert_eq!(
        back.entries()[0].facts.as_deref(),
        Some("Found: a thin wall.")
    );
    assert!(back.context().read_outside_text);
    assert!(said(&next_request(&back)).contains("Found: a thin wall."));
}

#[test]
fn no_secret_and_no_hidden_thought_reaches_the_file() {
    // NF-13. The key is made up.
    let key = format!("sk-ant-{}", "a1B2".repeat(8));
    let mut s = Saving::new();
    let reply = s.send(&format!("My key is {key}."));
    let input = json!({ "id": "plate", "api_key": "anything", "note": key });
    let next = s
        .finish(reply, &format!("Got {key}."), &[("create_part", input)])
        .unwrap();
    s.chat.finish(
        next,
        String::new(),
        Outcome::Failed(GatewayError::Provider {
            status: 401,
            message: format!("bad key {key}"),
        }),
        &mut App::default(),
    );
    s.save();
    assert!(!s.file.contains(&key));
    assert!(!s.file.contains("anything"));
    assert!(!s.file.contains("hidden thoughts"));
    let back = s.reopened();
    assert!(back.entries()[0].text.contains("[redacted]"));
    assert_eq!(
        back.entries().last().unwrap().error,
        Some(GatewayError::Provider {
            status: 401,
            message: "bad key [redacted]".into()
        })
    );
    // The filter leaves the conversation's own numbers alone.
    assert_eq!(back.session().tokens, 1_100);
}

#[test]
fn a_file_of_someone_else_counts_as_outside_text_from_then_on() {
    let mut s = Saving::new();
    let reply = s.send("Hello.");
    s.finish(reply, "Hello.", &[]);
    let mut back = s.reopened();
    back.set_origin(Origin::Elsewhere);
    assert!(back.context().read_outside_text);
    back.send("Go on.", vec![]).unwrap();
    let step = back.unsaved_step(AT).unwrap();
    let again = Conversation::restore(&format!("{}{step}", s.file), 1).unwrap();
    assert_eq!(again.origin(), Origin::Elsewhere);
    assert!(again.context().read_outside_text);

    // While nobody can tell, it counts as outside text too, but the file
    // does not say so for good.
    let mut back = s.reopened();
    back.set_origin(Origin::Unknown);
    assert!(back.context().read_outside_text);
    back.send("Go on.", vec![]).unwrap();
    let step = back.unsaved_step(AT).unwrap();
    let again = Conversation::restore(&format!("{}{step}", s.file), 1).unwrap();
    assert_eq!(again.origin(), Origin::Own);
}

#[test]
fn a_failed_write_is_made_up_for_by_the_next_one() {
    let mut s = Saving::new();
    let reply = s.send("Hello.");
    // This step's write fails: the conversation keeps it.
    s.chat.finish(
        reply,
        "Hi.".into(),
        replied("Hi.", &[]),
        &mut App::default(),
    );
    assert!(s.chat.unsaved_step(AT).is_some());
    s.send("And now?");
    assert_eq!(s.reopened().entries()[1].text, "Hi.");

    // The file is gone: the next step holds everything.
    s.chat.save_again();
    let whole = s.chat.unsaved_step(AT).unwrap();
    let back = Conversation::restore(&whole, 1).unwrap();
    assert_eq!(back.entries().len(), 4);
}

#[test]
fn a_list_names_a_conversation_by_its_first_request_and_last_use() {
    let mut s = built();
    s.chat.accept().unwrap();
    let last = s.chat.unsaved_step("2026-12-24T08:00:00Z").unwrap();
    let first = s.file.lines().next().unwrap();
    let head = head(first, last.trim_end()).unwrap();
    assert_eq!(head.first, "Make a motor mount.");
    assert_eq!((head.at.as_str(), head.images), ("2026-12-24T08:00:00Z", 0));
}

#[test]
fn a_broken_or_newer_file_is_refused_with_the_reason() {
    let s = built();
    let refuse = |text: &str| Conversation::restore(text, 1).unwrap_err().to_string();
    assert!(refuse("").contains("it is empty"));
    assert!(refuse("not a line\n").contains("line 1"));
    let newer = s.file.replacen(
        &format!("\"schema_version\":{CHAT_SCHEMA_VERSION}"),
        "\"schema_version\":99",
        1,
    );
    assert!(refuse(&newer).contains("schema version 99"));

    // An id out of range, one that is there twice, and a result without
    // its call would each break the window or a provider's rules.
    let edit = |change: fn(&mut Value)| {
        let mut line: Value = serde_json::from_str(s.file.lines().next().unwrap()).unwrap();
        change(&mut line);
        refuse(&line.to_string())
    };
    assert!(edit(|l| l["entries"][0]["id"] = json!(77)).contains("out of range"));
    assert!(edit(|l| l["entries"][0]["id"] = json!(0)).contains("out of range"));
    assert!(edit(|l| l["state"]["next_id"] = json!(u64::MAX)).contains("out of range"));
    assert!(
        edit(|l| l["entries"][0]["images"] =
            json!([{ "id": 1, "name": "a", "media_type": "image/png", "bytes": 1 }]))
        .contains("twice")
    );
    assert!(
        edit(|l| l["entries"][0]["results"] = json!([{ "ran": { "not_run": "x" } }]))
            .contains("more results than calls")
    );
}

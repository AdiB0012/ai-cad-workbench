//! The assistant answers in the user's language (ACW-209, ACW-224, F-201).
//! Two real conversations are played here with scripted replies. In both the
//! user wrote English: in `car-upright` of 2026-12-24 every answer after the
//! first approval was German, and in the one of 2026-12-25 the answer to a
//! typed message was. No test can hold a real model to a language; these
//! hold what it reads.

#![allow(clippy::unwrap_used)]

use acw_agent::context::{self, Window};
use acw_agent::language::{self, Language};
use acw_agent::{
    Answered, Assertion, Cause, Check, Confirm, Conversation, Depth, Finished, Host, Look,
    MAX_TOKENS, Memory, Outcome, PlanInput, Summary, Verdict, Waiting,
};
use acw_gateway::{Abilities, ChatRequest, Part, Reply, Role, Stop, ToolCall, Usage};
use acw_tools::Context;
use serde_json::{Value, json};

const UPRIGHT: &str = "Make the left front upright of the car, the part that holds the wheel's \
axle, as the part upright_left. It lies flat, the way it prints. It is a block, 48 mm from left to \
right, 32 mm from front to back and 14 mm high.";
const BEARING: &str = "Two changes. The axle gets a stronger bearing: take a 6900 instead of the \
6800, in the same place. And the steering is too quick: make the arm 30 mm long.";
const ACHSSCHENKEL: &str = "Mach bitte den linken Achsschenkel, das Teil für die Achse des Rads, \
als upright_left. Er ist ein Block, 48 mm von links nach rechts und 14 mm hoch.";

const ENGLISH: &str = "The user writes in English. Write in English whatever they will read, \
unless they asked for another language.";
const GERMAN: &str = "The user writes in German. Write in German whatever they will read, \
unless they asked for another language.";

/// The app: every call works and changes the model, and Verify finds
/// nothing. A result has `size` bytes beside its envelope.
struct App {
    size: usize,
}

impl Host for App {
    fn run(&mut self, _: &Context, _: &ToolCall, _: bool) -> Option<Answered> {
        Some(Answered::plain(json!({
            "ok": true, "measure": { "data": "x".repeat(self.size) }, "warnings": [],
            "affected": ["upright_left"]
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

/// The app with results as short as most are.
fn app() -> App {
    App { size: 100 }
}

/// A reply of `text` with one call, or with none.
fn replying(text: &str, call: Option<(&str, Value)>) -> Outcome {
    let stop = if call.is_some() {
        Stop::ToolUse
    } else {
        Stop::End
    };
    let mut content = vec![Part::Text(text.into())];
    content.extend(call.map(|(name, input)| {
        Part::ToolCall(ToolCall {
            id: "call-1".into(),
            name: name.into(),
            input,
        })
    }));
    Outcome::Ended(Reply {
        stop,
        usage: Usage::default(),
        content,
        thought: false,
    })
}

/// The plan of the first round. The model wrote it in English, and it goes
/// with the approval.
fn plan() -> Outcome {
    let input = json!({
        "summary": "The left upright: a block with a bearing seat and a steering arm",
        "steps": ["The block, 48 x 32 x 14 mm", "The arm, 24 mm to the back"],
        "assertions": [{ "id": "x", "kind": "size", "part": "upright_left", "axis": "X",
            "min_mm": 47.95, "max_mm": 48.05 }],
    });
    replying("", Some(("submit_plan", input)))
}

fn sent(chat: &mut Conversation, text: &str) -> u64 {
    chat.send(text, vec![]).unwrap().0
}

/// Ends the reply `id` with the plan and approves it as it is.
fn approve(chat: &mut Conversation, id: u64) -> (u64, ChatRequest) {
    let ended = chat.finish(id, String::new(), plan(), &mut app());
    assert_eq!(ended, Finished::Idle);
    assert_eq!(chat.waiting(), Some(Waiting::Approval));
    let card = chat.plans().last().unwrap().reply;
    chat.approve(card, None, vec![]).unwrap()
}

/// The text of the last message of `request`, which is the user's.
fn last_text(request: &ChatRequest) -> &str {
    let last = request.messages.last().unwrap();
    assert_eq!(last.role, Role::User);
    match last.parts.last().unwrap() {
        Part::Text(text) => text,
        other => panic!("a text ends the message: {other:?}"),
    }
}

/// How often `request` says `text`.
fn said(request: &ChatRequest, text: &str) -> usize {
    let parts = request.messages.iter().flat_map(|m| &m.parts);
    parts
        .map(|p| match p {
            Part::Text(t) => t.matches(text).count(),
            _ => 0,
        })
        .sum()
}

/// The done-when of ACW-209.
#[test]
fn the_approval_of_the_upright_says_that_the_user_writes_english() {
    let mut chat = Conversation::starting_at(1);
    let id = sent(&mut chat, UPRIGHT);
    let (mut id, request) = approve(&mut chat, id);
    let note = last_text(&request);
    assert!(note.starts_with("The user approved your plan as it is."));
    assert!(note.ends_with(ENGLISH), "{note}");

    // The first answer came after nine calls. The line is still there, and
    // what the model read before never changes.
    let mut before = request.messages;
    for n in 0..9 {
        let call = ("create_part", json!({ "part": format!("part_{n}") }));
        let next = chat.finish(id, String::new(), replying("", Some(call)), &mut app());
        let Finished::Next { id: next, request } = next else {
            panic!("the build goes on");
        };
        assert_eq!(said(&request, ENGLISH), 1);
        assert!(request.messages.starts_with(&before));
        (id, before) = (next, request.messages);
    }

    // The model turned to German all the same. The next round says it anew,
    // whatever the answers before are in.
    let german = "Ich habe das Teil gebaut. Die Maße sind gemessen, und alles ist bestanden.";
    let ended = chat.finish(id, german.into(), replying(german, None), &mut app());
    assert_eq!(ended, Finished::Idle);
    chat.accept().unwrap();
    let id = sent(&mut chat, BEARING);
    let (_, request) = approve(&mut chat, id);
    assert!(last_text(&request).ends_with(ENGLISH));
    assert_eq!(said(&request, GERMAN), 0);
}

#[test]
fn a_german_request_still_gets_german_answers() {
    let mut chat = Conversation::starting_at(1);
    let id = sent(&mut chat, ACHSSCHENKEL);
    let (_, request) = approve(&mut chat, id);
    assert!(last_text(&request).ends_with(GERMAN));
    assert_eq!(said(&request, ENGLISH), 0);
}

/// The user's language is the one they write in now, and "ok" is none.
#[test]
fn a_user_who_changes_the_language_is_followed() {
    let mut chat = Conversation::starting_at(1);
    let id = sent(&mut chat, UPRIGHT);
    chat.finish(id, "Done.".into(), replying("Done.", None), &mut app());
    let id = sent(&mut chat, ACHSSCHENKEL);
    chat.finish(id, "Fertig.".into(), replying("Fertig.", None), &mut app());
    let id = sent(&mut chat, "ok");
    let (_, request) = approve(&mut chat, id);
    assert!(last_text(&request).ends_with(GERMAN));
}

/// Questions the user answers with a click leave no words of theirs either.
#[test]
fn the_answers_to_questions_say_it_too() {
    let mut chat = Conversation::starting_at(1);
    let id = sent(&mut chat, UPRIGHT);
    let questions = json!({ "questions": [
        { "question": "Which bearing?", "default": "6800", "options": ["6800", "6900"] }
    ]});
    let asks = replying("", Some(("ask_questions", questions)));
    chat.finish(id, String::new(), asks, &mut app());
    assert_eq!(chat.waiting(), Some(Waiting::Answers));
    let (id, request) = chat.answer(&[None], vec![]).unwrap();
    let note = last_text(&request);
    assert!(note.starts_with("The user's answers to your questions:"));
    assert!(note.ends_with(ENGLISH), "{note}");
    // The words of a click are the app's, so its note keeps the line in the
    // turns after it.
    chat.finish(id, String::new(), Outcome::Stopped(Cause::User), &mut app());
    let (_, request) = chat.send(BEARING, vec![]).unwrap();
    assert_eq!(said(&request, ENGLISH), 2);
}

/// Every text of `request` that the user did not write, line by line: the
/// instructions, the tools, the notes, the results and the answers.
fn all_but(request: &ChatRequest, typed: &[&str]) -> Vec<String> {
    let parts = request.messages.iter().flat_map(|m| &m.parts);
    let texts = parts.filter_map(|p| match p {
        Part::Text(t) if typed.contains(&t.as_str()) => None,
        Part::Text(t) => Some(t.clone()),
        Part::ToolCall(call) => Some(call.input.to_string()),
        Part::ToolResult(result) => Some(result.content.clone()),
        Part::Image(_) | Part::Opaque(_) => None,
    });
    let tools = request.tools.iter();
    let tools = tools.flat_map(|t| [t.description.clone(), t.input_schema.to_string()]);
    let all = [request.system.clone()].into_iter().chain(tools);
    all.chain(texts)
        .flat_map(|text| text.lines().map(String::from).collect::<Vec<_>>())
        .collect()
}

/// The done-when of ACW-224: the conversation of 2026-12-25, whose fifth
/// typed message got a German answer. Four typed requests, two approvals and
/// one edited plan came before it, and two edits by hand, which the model
/// sees in the core's summary alone.
#[test]
fn a_typed_message_says_that_the_user_writes_english() {
    const PLATE: &str = "Make a plate of 60 x 40 x 4 mm with four M3 holes, 5 mm from the edges.";
    const THICKER: &str = "Make the plate 2 mm thicker, please.";
    const WHY: &str = "Why is there a warning at that hole?";
    const RIB: &str = "Then put a rib along its back edge, and round the corners.";
    const EXPORT: &str = "The picture shows an older bracket, only so that you know it. Please \
                          export the plate as STL.";
    let summary = |thick: &str| {
        let parts = json!({ "parts": [{ "id": "plate", "status": "checked" }],
            "parameters": { "plate_thickness": thick }, "warnings": [] });
        Some(Summary {
            features: parts.clone(),
            outline: parts,
            made_for: Some("Bambu Lab P1S, 0.4 mm nozzle, PLA".into()),
            memory: Memory::default(),
        })
    };
    let mut chat = Conversation::starting_at(1);
    for (text, edited) in [(PLATE, false), (THICKER, false), (RIB, true)] {
        let id = sent(&mut chat, text);
        let ended = chat.finish(id, String::new(), plan(), &mut app());
        assert_eq!(ended, Finished::Idle);
        let card = chat.plans().last().unwrap();
        let (card, mut other) = (card.reply, card.proposed.clone());
        other.steps.0.pop();
        let (id, _) = chat.approve(card, edited.then_some(other), vec![]).unwrap();
        chat.finish(id, "Done.".into(), replying("Done.", None), &mut app());
        chat.accept().unwrap();
        if text == THICKER {
            let id = sent(&mut chat, WHY);
            let because = "The bearing is close to the edge there.";
            chat.finish(id, because.into(), replying(because, None), &mut app());
        }
    }
    chat.set_summary(summary("7.5 mm"));
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.resize(100, 0);
    chat.attach("alte-halterung.png", png).unwrap();
    let (id, request) = chat.send(EXPORT, vec![]).unwrap();

    // The turn's message: the summary, the picture, their words, the line.
    let [
        ..,
        Part::Text(core),
        Part::Image(_),
        Part::Text(typed),
        Part::Text(note),
    ] = &request.messages.last().unwrap().parts[..]
    else {
        panic!("{:?}", request.messages.last());
    };
    assert!(core.contains("\nThe model as it stood"), "{core}");
    assert_eq!((typed.as_str(), note.as_str()), (EXPORT, ENGLISH));

    // Nothing else the model reads is in another language, or names one: not
    // the picture's file name either. Each line is asked by itself, since a
    // German one is lost among all the English ones.
    let read = all_but(&request, &[PLATE, THICKER, WHY, RIB, EXPORT]);
    assert!(read.len() > 50, "{}", read.len());
    for line in &read {
        assert!(!language::is_another(line, Language::English), "{line}");
        let words = line.split(|c: char| !c.is_alphabetic());
        for word in words.map(str::to_lowercase) {
            let german = ["und", "ist", "eine", "nicht", "bitte", "für", "auf"];
            assert!(!german.contains(&word.as_str()), "{word}: {line}");
        }
        for word in ["German", "Deutsch", "whatever the user writes", "halterung"] {
            assert!(!line.contains(word), "{word}: {line}");
        }
    }

    // What the turn reads next leaves its message as it was.
    let export = ("export", json!({ "part": "plate", "format": "stl" }));
    let next = chat.finish(id, String::new(), replying("", Some(export)), &mut app());
    let Finished::Next { id, request: next } = next else {
        panic!("the result goes to the model");
    };
    assert!(next.messages.starts_with(&request.messages));

    // In the next turn the line stands at the new message only, as the
    // summary does; the approvals keep theirs.
    let before = said(&next, ENGLISH);
    chat.finish(id, "Done.".into(), replying("Done.", None), &mut app());
    let (_, request) = chat.send("Now round the edges.", vec![]).unwrap();
    assert_eq!(last_text(&request), ENGLISH);
    assert_eq!(said(&request, ENGLISH), before);
}

/// A message without words, such as a picture alone, goes by the earlier
/// ones. One of a few words that tell no language names none: the ones
/// before it may have been in another.
#[test]
fn a_short_message_is_not_said_to_be_in_the_language_before_it() {
    const UNNAMED: &str = "Write whatever the user will read in the language of their own words, \
                           unless they asked for another.";
    for (text, note) in [
        ("", GERMAN),
        ("60 x 40 x 5", GERMAN),
        ("Runde die Ecken auf 3 mm.", GERMAN),
        ("ok", UNNAMED),
        ("Why?", UNNAMED),
        ("And now?", UNNAMED),
        ("Why not?", ENGLISH),
    ] {
        let mut chat = Conversation::starting_at(1);
        let id = sent(&mut chat, ACHSSCHENKEL);
        chat.finish(id, "Fertig.".into(), replying("Fertig.", None), &mut app());
        chat.attach("a.png", b"\x89PNG\r\n\x1a\n".to_vec()).unwrap();
        let (_, request) = chat.send(text, vec![]).unwrap();
        assert_eq!(last_text(&request), note, "{text:?}");
    }
}

/// An answer the user typed is their newest word, there and in the approval
/// after it. An option they picked is the model's.
#[test]
fn an_answer_the_user_typed_counts_and_an_option_does_not() {
    let german = "Der 380er, bitte mit vier Schrauben, und nicht zu dick.";
    for (answer, note) in [(german, GERMAN), ("Der große Motor und das Lager", ENGLISH)] {
        let mut chat = Conversation::starting_at(1);
        let id = sent(&mut chat, UPRIGHT);
        let questions = json!({ "questions": [
            { "question": "Which motor?", "default": "540 can",
              "options": ["540 can", "Der große Motor und das Lager"] }
        ]});
        let asks = replying("", Some(("ask_questions", questions)));
        chat.finish(id, String::new(), asks, &mut app());
        let (id, request) = chat.answer(&[Some(answer.into())], vec![]).unwrap();
        assert!(last_text(&request).ends_with(note), "{answer}");
        let (_, request) = approve(&mut chat, id);
        assert!(last_text(&request).ends_with(note), "{answer}");
    }
}

/// A small window leaves the request itself out in a long conversation. The
/// approval still says what language it was in, at its end.
#[test]
fn the_language_outlives_the_request_in_a_small_window() {
    const WINDOW: u32 = 32_768;
    let mut app = App { size: 2_000 };
    let mut chat = Conversation::starting_at(1);
    chat.set_abilities(Abilities {
        context_tokens: Some(WINDOW),
        ..Abilities::default()
    });
    let id = sent(&mut chat, UPRIGHT);
    let (mut id, _) = approve(&mut chat, id);
    let (mut without_the_request, mut without_replies, mut requests) = (0, 0, 0);
    for n in 0..45 {
        // A long call too: a result can shrink to a note, a call cannot.
        let reason = "x".repeat(2_000);
        let call = (
            "create_part",
            json!({ "part": format!("part_{n}"), "reason": reason }),
        );
        let next = chat.finish(id, String::new(), replying("", Some(call)), &mut app);
        let Finished::Next { id: next, request } = next else {
            panic!("the build goes on: {:?}", chat.entries().last());
        };
        id = next;
        requests += 1;
        without_the_request += usize::from(said(&request, UPRIGHT) == 0);
        assert_eq!(said(&request, ENGLISH), 1);
        // The note on the replies that are left out stands before it.
        without_replies += said(&request, "earlier replies of this turn");
        assert!(
            request.messages.iter().any(
                |m| matches!(m.parts.last(), Some(Part::Text(text)) if text.ends_with(ENGLISH))
            )
        );
        let room = Window::new(WINDOW, MAX_TOKENS).input();
        assert!(context::request_tokens(&request) <= room);
    }
    assert!(
        without_the_request > 0 && without_replies > 0,
        "{without_the_request} and {without_replies} of {requests} requests were cut"
    );
}

/// The texts of the window are some 900 in each language, most of them
/// short and full of names and numbers. None is taken for the other one.
#[test]
fn no_text_of_the_window_is_taken_for_the_other_language() {
    let mut told = [0, 0];
    for (n, (file, own)) in [
        (
            include_str!("../../../ui/src/lib/i18n/en.json"),
            Language::English,
        ),
        (
            include_str!("../../../ui/src/lib/i18n/de.json"),
            Language::German,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let texts: serde_json::Map<String, Value> = serde_json::from_str(file).unwrap();
        for (key, text) in &texts {
            let text = text.as_str().unwrap();
            let found = language::of(text);
            assert!(found.is_none_or(|l| l == own), "{key}: {text}");
            assert!(!language::is_another(text, own), "{key}: {text}");
            told[n] += usize::from(found.is_some());
        }
    }
    assert!(told.iter().all(|&n| n > 300), "{told:?}");
}

//! The assistant looks at pictures of what it built before it says done
//! (F-206, ACW-110), and hears what Verify only warns of (F-112, ACW-232).

#![allow(clippy::unwrap_used)]

use acw_agent::look::{Picture, Pictured, View};
use acw_agent::{
    Answered, Assertion, Cause, Check, Confirm, Conversation, Depth, Finished, Host, LOOK, Limit,
    Limits, Look, Outcome, Pause, Plan, PlanInput, PlanState, State, Status, Verdict, Waiting,
};
use acw_gateway::{
    Abilities, ChatRequest, GatewayError, Image, MediaType, Part, Reply, Stop, ToolCall, Usage,
};
use acw_tools::Context;
use serde_json::{Value, json};

const AT: &str = "2026-12-24T09:00:00Z";

/// The start of a PNG file of 560 by 560 pixels: the context builder reads
/// no more of it.
fn png() -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    bytes.extend(560_u32.to_be_bytes());
    bytes.extend(560_u32.to_be_bytes());
    bytes
}

/// The app: every call but `measure` changes the model, and Verify answers
/// `verdicts`, one a round.
#[derive(Default)]
struct App {
    verdicts: Vec<Status>,
    /// The build changed no part's shape.
    nothing_to_see: bool,
    /// Stepping back fails.
    no_way_back: bool,
    /// The parts the pictures leave out.
    others: Vec<String>,
    stopped: Option<Cause>,
    /// How often Verify measured, and the app drew.
    measured: usize,
    drawn: usize,
    /// The changes in the staged workspace, and those it had when the turn
    /// went back.
    changes: Vec<String>,
    went_back: Vec<usize>,
}

impl App {
    fn new(verdicts: &[Status]) -> Self {
        Self {
            verdicts: verdicts.to_vec(),
            ..Self::default()
        }
    }
}

impl Host for App {
    fn run(&mut self, _: &Context, call: &ToolCall, _: bool) -> Option<Answered> {
        let change = (call.name != "measure").then(|| {
            self.changes.push(call.input["name"].to_string());
            json!({ "ops": [] })
        });
        Some(Answered::plain(
            json!({ "ok": true, "change": change, "measure": {}, "affected": ["plate"] }),
        ))
    }

    fn verify(&mut self, _: &PlanInput, depth: Depth, _: Option<&[String]>) -> Verdict {
        if depth == Depth::Quick {
            return Verdict { checks: Vec::new() };
        }
        self.measured += 1;
        verdict(self.verdicts.remove(0))
    }

    fn standing(&mut self, _: &PlanInput) -> Verdict {
        verdict(Status::Pending)
    }

    fn measure(&mut self, _: &[Assertion]) -> Vec<Check> {
        Vec::new()
    }

    fn confirm(&mut self, _: &Context, call: &ToolCall) -> Option<Confirm> {
        (call.name == "delete_part").then_some(Confirm::Risky)
    }

    fn stopped(&self) -> Option<Cause> {
        self.stopped
    }

    fn look(&mut self, _: &[std::ops::Range<usize>]) -> Option<Look> {
        if self.nothing_to_see {
            return None;
        }
        self.drawn += 1;
        let image = Image {
            media_type: MediaType::Png,
            bytes: png().into(),
        };
        let views = [
            View::Front,
            View::Right,
            View::Top,
            View::Isometric,
            View::SectionY(10.0),
        ];
        Some(Look {
            parts: vec![Pictured {
                part: "plate".into(),
                size_mm: [60.0, 40.0, 4.5],
                pictures: views
                    .map(|view| Picture {
                        view,
                        image: image.clone(),
                    })
                    .to_vec(),
            }],
            others: self.others.clone(),
        })
    }

    fn mark(&self) -> usize {
        self.changes.len()
    }

    fn back_to(&mut self, _: &Context, mark: usize) -> bool {
        self.went_back.push(self.changes.len());
        if !self.no_way_back {
            self.changes.truncate(mark);
        }
        !self.no_way_back
    }

    fn changed(&self, _: usize) -> bool {
        true
    }
}

/// What Verify says of the screw that no key reaches.
const STUCK: &str = "no key reaches screw[a] in clamp: tray is in the way after 13.35 mm, and \
                     the key needs 52 mm";

/// The plate is as thick as planned or not. A build that is only warned of
/// something has it thick enough, and a screw that no key reaches.
fn verdict(status: Status) -> Verdict {
    let warned = status == Status::Warned;
    let thick = Check {
        id: "thick".into(),
        status: if warned { Status::Passed } else { status },
        measured_mm: Some(4.5),
        detail: None,
    };
    let order = warned.then(|| Check {
        id: "assembly.order".into(),
        status,
        measured_mm: None,
        detail: Some(STUCK.into()),
    });
    Verdict {
        checks: std::iter::once(thick).chain(order).collect(),
    }
}

fn replied(text: &str, calls: &[(&str, Value)]) -> Outcome {
    let calls = calls.iter().enumerate().map(|(n, (name, input))| {
        Part::ToolCall(ToolCall {
            id: format!("call-{n}"),
            name: (*name).into(),
            input: input.clone(),
        })
    });
    let content: Vec<Part> = std::iter::once(Part::Text(text.into()))
        .chain(calls)
        .collect();
    Outcome::Ended(Reply {
        stop: if content.len() == 1 {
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
        thought: false,
    })
}

/// A step that changes the model.
fn step(name: &str) -> Outcome {
    replied("", &[("add_rib", json!({ "name": name }))])
}

fn done() -> Outcome {
    replied("Built.", &[])
}

/// A build under way.
struct Build {
    chat: Conversation,
    app: App,
    id: u64,
    request: ChatRequest,
}

impl Build {
    fn start(app: App) -> Self {
        Self::start_with(app, |_| {})
    }

    /// `set` prepares the conversation before its first turn.
    fn start_with(mut app: App, set: impl FnOnce(&mut Conversation)) -> Self {
        let mut chat = Conversation::starting_at(1);
        set(&mut chat);
        let plan = json!({
            "summary": "A plate with a rib at its back",
            "steps": ["The plate", "The rib"],
            "assertions": [{ "id": "thick", "kind": "size", "part": "plate", "axis": "Z",
                "min_mm": 4.45, "max_mm": 4.55 }]
        });
        let (id, _) = chat
            .send("A plate with a rib at its back.", vec![])
            .unwrap();
        let asked = replied("The plan:", &[("submit_plan", plan)]);
        assert_eq!(
            chat.finish(id, String::new(), asked, &mut app),
            Finished::Idle
        );
        app.changes.clear();
        let (id, request) = chat.approve(id, None, vec![]).unwrap();
        Self {
            chat,
            app,
            id,
            request,
        }
    }

    /// The reply under way ends with `outcome`. Answers whether the turn
    /// goes on.
    fn reply(&mut self, outcome: Outcome) -> bool {
        match self
            .chat
            .finish(self.id, "Text.".into(), outcome, &mut self.app)
        {
            Finished::Next { id, request } => {
                (self.id, self.request) = (id, request);
                true
            }
            Finished::Idle => false,
            Finished::Again { .. } | Finished::Stale => panic!("the reply was under way"),
        }
    }

    /// One step, then the end of the build: the model gets the pictures.
    fn looking(app: App) -> Self {
        let mut build = Self::start(app);
        assert!(build.reply(step("rib")));
        assert!(build.reply(done()));
        assert_eq!(pictures(&build.request), 5);
        build
    }

    fn card(&self) -> &Plan {
        &self.chat.plans()[0]
    }

    /// The build waits for the user, its verdict passed, and the staged
    /// workspace holds `changes`.
    fn waits_with(&self, changes: usize, seen: Option<bool>) {
        assert_eq!(self.chat.waiting(), Some(Waiting::Review));
        let card = self.card();
        assert_eq!(card.state, PlanState::Review);
        assert!(card.verdict.as_ref().unwrap().passed());
        assert_eq!(card.seen, seen);
        assert_eq!(card.ended, Some(self.chat.entries().last().unwrap().id));
        assert_eq!(self.app.changes.len(), changes);
    }
}

/// The pictures a request carries.
fn pictures(request: &ChatRequest) -> usize {
    request
        .messages
        .iter()
        .flat_map(|m| &m.parts)
        .filter(|p| matches!(p, Part::Image(_)))
        .count()
}

/// The text of a request's last message.
fn last_text(request: &ChatRequest) -> String {
    let texts: Vec<&str> = request
        .messages
        .last()
        .unwrap()
        .parts
        .iter()
        .filter_map(|p| match p {
            Part::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    texts.join("\n")
}

#[test]
fn the_model_sees_what_it_built_before_it_says_done() {
    let mut build = Build::start(App::new(&[Status::Passed]));
    assert_eq!(pictures(&build.request), 0);
    assert!(build.reply(step("rib")));
    assert_eq!(pictures(&build.request), 0, "only once Verify has passed");
    assert!(build.reply(done()), "the turn goes on with the pictures");

    // Each picture follows the line that says what it shows.
    let parts = &build.request.messages.last().unwrap().parts;
    let said: Vec<&str> = parts
        .windows(2)
        .filter_map(|pair| match pair {
            [Part::Text(text), Part::Image(_)] => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        said,
        [
            "Part plate, 60 x 40 x 4.5 mm, from the front, along +Y: X points right, Z up:",
            "Part plate, 60 x 40 x 4.5 mm, from the right, along -X: Y points right, Z up:",
            "Part plate, 60 x 40 x 4.5 mm, from above, along -Z: X points right, Y up:",
            "Part plate, 60 x 40 x 4.5 mm, from the corner between the front (-Y), the right \
             (+X) and the top:",
            "Part plate, 60 x 40 x 4.5 mm, cut at Y = 10 mm, and what lies before the cut taken \
             off, seen along +Y: X points right, Z up. The cut material is orange:",
        ]
    );
    let text = last_text(&build.request);
    assert!(text.starts_with("Verify: the core measured"), "{text}");
    assert!(text.contains(LOOK), "{text}");

    // It leaves the build as it is: Verify's word stands, measured once.
    assert!(!build.reply(done()));
    build.waits_with(1, Some(true));
    assert_eq!((build.app.measured, build.app.drawn), (1, 1));
    assert_eq!(build.card().rounds, 1);
    let looked: Vec<&[String]> = build.chat.entries().iter().map(|e| &e.looked[..]).collect();
    assert_eq!(looked.concat(), ["plate"]);
    // F-305: the reply that looked counts like any other.
    assert_eq!(build.chat.spent().tokens, 3 * 1_100);
}

#[test]
fn a_look_that_only_reads_the_model_is_no_repair() {
    let mut build = Build::looking(App::new(&[Status::Passed]));
    assert!(build.reply(replied("", &[("measure", json!({}))])));
    assert!(!build.reply(done()));
    build.waits_with(1, Some(true));
    assert_eq!((build.app.measured, build.app.drawn), (1, 1));
}

#[test]
fn a_repair_is_measured_again_and_looked_at_once_more() {
    let mut build = Build::looking(App::new(&[Status::Passed; 3]));
    assert!(build.reply(step("rib at the back")));
    assert!(build.reply(done()), "a second look");
    // Within the turn the request only grows at its end: the first pictures
    // stay.
    assert_eq!(pictures(&build.request), 10);
    assert_eq!((build.app.measured, build.app.drawn), (2, 2));
    // A third time it repairs something: Verify measures, and the user
    // decides. The card says that nobody looked at this one.
    assert!(build.reply(step("rib, thinner")));
    assert!(!build.reply(done()));
    build.waits_with(3, Some(false));
    assert_eq!((build.app.measured, build.app.drawn), (3, 2));
    assert!(build.app.went_back.is_empty());
}

#[test]
fn a_build_that_verify_failed_gets_no_pictures_and_none_passes_one() {
    // AD-18: whatever the model says about the pictures, a failed check
    // stays failed.
    let mut build = Build::start(App::new(&[Status::Failed; 3]));
    for _ in 0..2 {
        assert!(build.reply(step("rib")));
        assert!(build.reply(done()), "a failed check goes back");
        assert_eq!(pictures(&build.request), 0);
    }
    assert!(!build.reply(done()));
    assert_eq!(build.app.drawn, 0);
    assert_eq!(build.chat.waiting(), Some(Waiting::Review));
    let card = build.card();
    assert!(card.verdict.as_ref().unwrap().failed());
    assert_eq!((card.rounds, card.seen), (3, None));
}

#[test]
fn a_repair_that_verify_does_not_pass_costs_no_build_that_it_did() {
    let failed = [Status::Failed; 3];
    let mut build = Build::looking(App::new(&[&[Status::Passed], &failed[..]].concat()));
    assert!(build.reply(step("a worse rib")));
    // The look allows one more round: this is the second of four.
    assert!(build.reply(done()));
    assert!(last_text(&build.request).contains("Fix what failed"));
    assert!(build.reply(step("still worse")));
    assert!(build.reply(done()));
    assert!(!build.reply(done()));
    // The build is as Verify passed it, with that verdict on its card.
    build.waits_with(1, Some(true));
    assert_eq!(build.app.went_back, [3]);
    assert_eq!(build.card().rounds, 4);
    let last = build.chat.entries().last().unwrap();
    assert!(last.taken_back);
    assert!(last.verdict.as_ref().unwrap().failed(), "what it measured");
    // The model hears so.
    build.chat.accept().unwrap();
    let (_, request) = build.chat.send("Thanks.", vec![]).unwrap();
    let text = last_text(&request);
    assert!(text.contains("was taken back"), "{text}");
    assert!(!text.contains("No fixes are left"), "{text}");
    assert!(text.contains("The user accepted the change"), "{text}");
}

#[test]
fn a_build_that_verify_passed_is_never_lost_to_a_look() {
    let endings = [
        Outcome::Stopped(Cause::User),
        Outcome::Stopped(Cause::Limit(Limit::Time)),
        // One that no second try is worth, unlike a lost connection.
        Outcome::Failed(GatewayError::Protocol("half an event".into())),
        match replied("Half a", &[("add_rib", json!({}))]) {
            Outcome::Ended(reply) => Outcome::Ended(Reply {
                stop: Stop::MaxTokens,
                ..reply
            }),
            other => other,
        },
    ];
    for ending in endings {
        // It ends while the model looks.
        let mut build = Build::looking(App::new(&[Status::Passed]));
        assert!(!build.reply(ending.clone()));
        // Only a reply says that the model saw the pictures.
        let seen = matches!(ending, Outcome::Ended(_)).then_some(true);
        build.waits_with(1, seen);
        assert!(build.app.went_back.is_empty());
        let last = build.chat.entries().last().unwrap();
        assert!(!last.taken_back && last.state != State::Done, "{ending:?}");

        // It ends in the middle of a repair: that much is taken back.
        let mut build = Build::looking(App::new(&[Status::Passed]));
        assert!(build.reply(step("half a repair")));
        assert!(!build.reply(ending.clone()));
        build.waits_with(1, Some(true));
        assert_eq!(build.app.went_back, [2]);
        assert!(build.chat.entries().last().unwrap().taken_back);
    }
    // A second look that fails: the model saw the build before its repair.
    let mut build = Build::looking(App::new(&[Status::Passed; 2]));
    assert!(build.reply(step("a repair")));
    assert!(build.reply(done()));
    assert_eq!(pictures(&build.request), 10);
    assert!(!build.reply(Outcome::Failed(GatewayError::Protocol(
        "half an event".into()
    ))));
    build.waits_with(2, Some(false));

    // Before Verify passed it, a build that stops waits as it is (F-209).
    let mut build = Build::start(App::new(&[Status::Failed]));
    assert!(build.reply(step("rib")));
    assert!(!build.reply(Outcome::Stopped(Cause::User)));
    assert_eq!(build.chat.waiting(), Some(Waiting::Review));
    let card = build.card();
    assert_eq!((card.pause, card.seen), (Some(Pause::Stopped), None));
}

/// What is staged after a failed step back is not what Verify passed, so it
/// is measured again and waits with that (AD-18).
#[test]
fn a_build_with_no_way_back_is_not_shown_as_passed() {
    let waits = |verdicts: &[Status], replies: Vec<Outcome>, pause: Option<Pause>| {
        let mut build = Build::looking(App {
            no_way_back: true,
            ..App::new(verdicts)
        });
        for reply in replies {
            build.reply(reply);
        }
        assert_eq!(build.app.went_back.len(), 1);
        assert_eq!(build.chat.waiting(), Some(Waiting::Review));
        let card = build.card();
        assert_eq!((card.pause, card.seen), (pause, Some(false)));
        assert!(!card.verdict.as_ref().unwrap().passed());
        assert!(!build.chat.entries().last().unwrap().taken_back);
    };
    waits(
        &[Status::Passed],
        vec![step("a repair"), Outcome::Stopped(Cause::User)],
        Some(Pause::Stopped),
    );
    let never = [
        Status::Passed,
        Status::Failed,
        Status::Failed,
        Status::Failed,
    ];
    // This one came to its end, and Verify had the last word.
    waits(&never, vec![step("a repair"), done(), done(), done()], None);
}

#[test]
fn a_stop_while_a_call_waits_for_a_click_keeps_the_build_too() {
    let mut build = Build::looking(App::new(&[Status::Passed]));
    let calls = [
        ("add_rib", json!({ "name": "back" })),
        ("delete_part", json!({ "part": "old" })),
    ];
    assert!(!build.reply(replied("", &calls)));
    assert_eq!(build.chat.waiting(), Some(Waiting::Confirmation));
    assert!(build.chat.stop_waiting(Cause::User, &mut build.app));
    build.waits_with(1, Some(true));
    assert_eq!(build.app.went_back, [2]);
}

#[test]
fn a_turn_at_a_limit_does_not_start_a_look() {
    // Its tool calls are used up: the build that Verify passed waits.
    let mut build = Build::start_with(App::new(&[Status::Passed]), |chat| {
        chat.set_limits(Limits {
            tokens: 2_000,
            ..Limits::DEFAULT
        });
    });
    // The plan raises a limit this small; a reply that costs more ends it.
    let mut costly = done();
    if let Outcome::Ended(reply) = &mut costly {
        reply.usage.input_tokens = 100_000_000;
    }
    assert!(build.reply(step("rib")));
    assert!(!build.reply(costly));
    build.waits_with(1, None);
    assert_eq!(build.app.drawn, 0);
    let last = build.chat.entries().last().unwrap();
    assert_eq!((last.state, last.limit), (State::Done, None));

    // A limit in the middle of a repair takes the repair back.
    let mut build = Build::looking(App::new(&[Status::Passed]));
    let mut costly = step("rib");
    if let Outcome::Ended(reply) = &mut costly {
        reply.usage.input_tokens = 100_000_000;
    }
    assert!(!build.reply(costly));
    build.waits_with(1, Some(true));
    assert_eq!(build.chat.entries().last().unwrap().state, State::Limit);
}

#[test]
fn no_pictures_without_a_change_an_eye_or_the_users_wish() {
    let skipped = |app: App, set: fn(&mut Conversation)| {
        let mut build = Build::start_with(app, set);
        assert!(build.reply(step("rib")));
        assert!(!build.reply(done()), "the build waits for the user at once");
        build.waits_with(1, None);
        assert!(build.chat.entries().iter().all(|e| e.looked.is_empty()));
        build.app.drawn
    };
    let passed = || App::new(&[Status::Passed]);
    // Settings turned it off.
    assert_eq!(skipped(passed(), |chat| chat.set_looks(false)), 0);
    // The model reads no images (F-302).
    let blind = |chat: &mut Conversation| {
        chat.set_abilities(Abilities {
            images: false,
            ..Abilities::default()
        });
    };
    assert_eq!(skipped(passed(), blind), 0);
    // The build changed no part's shape.
    let nothing = App {
        nothing_to_see: true,
        ..passed()
    };
    assert_eq!(skipped(nothing, |_| {}), 0);
}

#[test]
fn a_switch_turned_during_a_turn_holds_from_the_next_one() {
    let mut build = Build::start(App::new(&[Status::Passed]));
    build.chat.set_looks(false);
    assert!(build.reply(step("rib")));
    assert!(build.reply(done()), "this turn started with it on");
    assert_eq!(pictures(&build.request), 5);
    assert!(!build.chat.looks());
}

#[test]
fn a_window_too_small_for_the_pictures_goes_without_them() {
    let windowed = |tokens: u32| {
        let mut build = Build::start_with(App::new(&[Status::Passed]), |chat| {
            chat.set_abilities(Abilities {
                context_tokens: Some(tokens),
                ..Abilities::default()
            });
        });
        assert!(build.reply(step("rib")));
        let looked = build.reply(done());
        (build, looked)
    };
    // The window of a local model has room for them (F-307).
    let (build, looked) = windowed(32_768);
    assert!(looked);
    assert_eq!(pictures(&build.request), 5);
    // In the smallest one that builds, the change waits as Verify passed it,
    // and nothing says that the model looked.
    let (mut build, looked) = windowed(10_500);
    assert!(!looked);
    build.waits_with(1, None);
    assert!(build.chat.entries().iter().all(|e| e.looked.is_empty()));
    assert_eq!(build.chat.entries().last().unwrap().state, State::Done);
    // The conversation goes on.
    build.chat.accept().unwrap();
    assert!(build.chat.send("And now?", vec![]).is_ok());
}

#[test]
fn the_pictures_stay_in_their_turn_and_are_not_outside_text() {
    let mut build = Build::looking(App {
        others: vec!["lid".into(), "clip".into()],
        ..App::new(&[Status::Passed])
    });
    assert!(
        last_text(&build.request)
            .contains("The build also changed lid, clip, which the pictures leave out.")
    );
    assert!(!build.reply(done()));
    // NF-12: the app drew them, so no later call needs a click for them.
    assert!(!build.chat.context().read_outside_text);
    build.chat.accept().unwrap();
    let (_, request) = build.chat.send("Make it wider.", vec![]).unwrap();
    assert_eq!(pictures(&request), 0);
    let said: Vec<&Part> = request.messages.iter().flat_map(|m| &m.parts).collect();
    let note = "[The app showed you pictures of plate here. They are left out now.]";
    assert!(said.contains(&&Part::Text(note.into())), "{said:?}");
}

#[test]
fn the_file_keeps_that_the_model_looked_and_no_picture() {
    let mut build = Build::looking(App::new(&[Status::Passed]));
    assert!(build.reply(step("half a repair")));
    assert!(!build.reply(Outcome::Stopped(Cause::User)));
    let line = build.chat.unsaved_step(AT).unwrap();
    assert!(line.contains(r#""looked":["plate"]"#), "{line}");
    assert!(line.contains(r#""taken_back":true"#), "{line}");
    assert!(!line.contains("PNG") && !line.contains("IHDR"), "{line}");
    let back = Conversation::restore(&line, 1).unwrap();
    let kept = |chat: &Conversation| -> Vec<(Vec<String>, bool)> {
        chat.entries()
            .iter()
            .map(|e| (e.looked.clone(), e.taken_back))
            .collect()
    };
    assert_eq!(kept(&back), kept(&build.chat));
    // A conversation from before this one's fields reads as before.
    let mut old = Build::start(App::new(&[]));
    assert!(old.reply(step("rib")));
    let line = old.chat.unsaved_step(AT).unwrap();
    assert!(!line.contains("looked") && !line.contains("taken_back"));
}

/// How many of the checks on the build's card only warn.
fn warnings(build: &Build) -> usize {
    let verdict = build.card().verdict.as_ref().unwrap();
    verdict.count(Status::Warned)
}

/// The words of Verify's that ask the model to say what stays.
const SAY_SO: &str = "Your last message tells the user of each warning that stays";

/// A build with nobody to look at it, so that a warning is all the model hears.
fn blind(verdicts: &[Status]) -> Build {
    let mut build = Build::start_with(App::new(verdicts), |chat| chat.set_looks(false));
    assert!(build.reply(step("rib")));
    build
}

/// Done when (b) of ACW-232: the model's last message comes after it read
/// which screw is stuck.
#[test]
fn a_warning_goes_back_once_so_that_the_last_message_says_so() {
    let mut build = blind(&[Status::Warned]);
    assert!(build.reply(done()), "the turn goes on with the warning");
    let text = last_text(&build.request);
    assert!(
        text.contains(&format!("assembly.order: warning ({STUCK})")),
        "{text}"
    );
    assert!(text.contains("1 of 2 hold."), "{text}");
    assert!(text.contains(SAY_SO), "{text}");
    assert!(!text.contains("Fix what failed"), "{text}");

    // It leaves the build as it is: nothing is measured again.
    assert!(!build.reply(replied(
        "Built. No key reaches screw a: the tray is over it.",
        &[]
    )));
    build.waits_with(1, None);
    assert_eq!((build.app.measured, warnings(&build)), (1, 1));
    assert_eq!(build.card().rounds, 1);
}

/// With pictures it reads of both at once, and that is one reply more, not
/// two.
#[test]
fn a_warning_comes_with_the_pictures_where_there_are_some() {
    let mut build = Build::start(App::new(&[Status::Warned]));
    assert!(build.reply(step("rib")));
    assert!(build.reply(done()));
    assert_eq!(pictures(&build.request), 5);
    let text = last_text(&build.request);
    assert!(text.contains(STUCK) && text.contains(SAY_SO), "{text}");
    assert!(!build.reply(done()));
    build.waits_with(1, Some(true));
    assert_eq!(warnings(&build), 1);
}

#[test]
fn a_warning_that_the_model_mends_is_measured_again() {
    let mut build = blind(&[Status::Warned, Status::Passed]);
    assert!(build.reply(done()));
    assert!(build.reply(step("a shorter tray")));
    assert!(!build.reply(done()));
    build.waits_with(2, None);
    assert_eq!((build.app.measured, warnings(&build)), (2, 0));

    // It tries, and the screw stays stuck: it hears so once more, and then the
    // user decides.
    let mut build = blind(&[Status::Warned; 3]);
    for n in 0..2 {
        assert!(build.reply(done()), "{n}");
        assert!(last_text(&build.request).contains(SAY_SO), "{n}");
        assert!(build.reply(step("another try")));
    }
    assert!(!build.reply(done()));
    build.waits_with(3, None);
    assert_eq!((build.app.measured, warnings(&build)), (3, 1));
    assert!(build.app.went_back.is_empty());
}

/// AD-18: what Verify passed is not lost to a repair of a warning either.
#[test]
fn a_repair_of_a_warning_that_fails_a_check_is_taken_back() {
    let failed = [Status::Failed; 3];
    let mut build = blind(&[&[Status::Warned], &failed[..]].concat());
    assert!(build.reply(done()));
    assert!(build.reply(step("a worse rib")));
    // The warning allows one more round, as a look does.
    for _ in 0..2 {
        assert!(build.reply(done()));
        assert!(last_text(&build.request).contains("Fix what failed"));
    }
    assert!(!build.reply(done()));
    build.waits_with(1, None);
    assert_eq!(
        (build.app.went_back.as_slice(), warnings(&build)),
        (&[2][..], 1)
    );
    assert!(build.chat.entries().last().unwrap().taken_back);

    // A stop in the middle of one, and one before it: the build stays.
    for (change, back) in [(true, vec![2]), (false, vec![])] {
        let mut build = blind(&[Status::Warned]);
        assert!(build.reply(done()));
        if change {
            assert!(build.reply(step("half a repair")));
        }
        assert!(!build.reply(Outcome::Stopped(Cause::User)));
        build.waits_with(1, None);
        assert_eq!((build.app.went_back.clone(), warnings(&build)), (back, 1));
    }
}

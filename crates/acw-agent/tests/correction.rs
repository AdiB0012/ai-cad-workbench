//! A check of the plan that was wrong, not the part (ACW-206, F-204,
//! AD-18). The three builds of 2026-12-24 whose parts were right and whose
//! plans were not are played here with scripted replies.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use acw_agent::look::{Look, Pictured};
use acw_agent::{
    AgentError, Answered, Assertion, Cause, Check, Confirm, Conversation, Depth, Finished, Host,
    Outcome, Plan, PlanInput, PlanState, State, Status, Verdict, Waiting,
};
use acw_gateway::{Abilities, ChatRequest, Part, Reply, Stop, ToolCall, Usage};
use acw_tools::Context;
use acw_tools::tools::submit_plan::AssertionKind;
use serde_json::{Value, json};

const AT: &str = "2026-12-24T22:00:00Z";

/// The app with a build on it: what each check would measure there, by what
/// it measures ([`what`]). `set_feature` moves one of the lengths. The
/// distance between two faces that is not listed cannot be measured.
#[derive(Default)]
struct App {
    lengths: BTreeMap<String, f64>,
    ran: Vec<String>,
    /// How often the core measured a correction alone, and the whole plan.
    measured: usize,
    verified: usize,
    /// The build has pictures to look at.
    pictures: bool,
    /// The lengths before each change.
    before: Vec<BTreeMap<String, f64>>,
    /// The build leaves the model as it is, as an export does.
    unchanged: bool,
}

/// What an assertion measures: a size of a part, or the way between two
/// faces.
fn what(a: &Assertion) -> String {
    let part = a.part.as_ref().unwrap();
    if a.kind == AssertionKind::Size {
        return format!("{part} {:?}", a.axis.unwrap());
    }
    let (from, to) = (a.reference.as_ref().unwrap(), a.to.as_ref().unwrap());
    let other = a.to_part.as_ref().unwrap_or(part);
    format!(
        "{} {part}/{} to {other}/{}",
        a.kind.name(),
        from.as_str(),
        to.as_str()
    )
}

impl App {
    fn with(lengths: &[(&str, f64)]) -> Self {
        Self {
            lengths: lengths
                .iter()
                .map(|(k, v)| ((*k).to_string(), *v))
                .collect(),
            ..Self::default()
        }
    }

    fn check(&self, a: &Assertion) -> Check {
        let mm = self.lengths.get(&what(a)).copied();
        let holds = mm.is_some_and(|mm| {
            a.min_mm.is_none_or(|min| mm >= min) && a.max_mm.is_none_or(|max| mm <= max)
        });
        Check {
            id: a.id.as_str().to_string(),
            status: if holds {
                Status::Passed
            } else {
                Status::Failed
            },
            measured_mm: mm,
            detail: (!holds).then(|| match mm {
                Some(mm) => format!("it is {mm} mm; the plan wants another"),
                None => "no feature made a face with this name".to_string(),
            }),
        }
    }
}

impl Host for App {
    fn run(&mut self, _: &Context, call: &ToolCall, _: bool) -> Option<Answered> {
        self.ran.push(call.name.clone());
        if call.name != "set_feature" {
            return Some(Answered::plain(
                json!({ "ok": true, "measure": {}, "warnings": [], "affected": [] }),
            ));
        }
        self.before.push(self.lengths.clone());
        let mm = call.input["mm"].as_f64().unwrap();
        self.lengths
            .insert(call.input["what"].as_str().unwrap().into(), mm);
        Some(Answered::plain(
            json!({ "ok": true, "change": { "ops": [] }, "measure": {},
            "warnings": [], "affected": ["wishbone"] }),
        ))
    }

    fn verify(&mut self, plan: &PlanInput, depth: Depth, _: Option<&[String]>) -> Verdict {
        self.verified += usize::from(depth == Depth::Full);
        Verdict {
            checks: plan.assertions.iter().map(|a| self.check(a)).collect(),
        }
    }

    /// Each needs the kernel, so it is open.
    fn standing(&mut self, plan: &PlanInput) -> Verdict {
        let open = |a: &Assertion| Check {
            id: a.id.as_str().to_string(),
            status: Status::Pending,
            measured_mm: None,
            detail: None,
        };
        Verdict {
            checks: plan.assertions.iter().map(open).collect(),
        }
    }

    fn measure(&mut self, checks: &[Assertion]) -> Vec<Check> {
        self.measured += 1;
        checks.iter().map(|a| self.check(a)).collect()
    }

    fn confirm(&mut self, _: &Context, _: &ToolCall) -> Option<Confirm> {
        None
    }

    fn stopped(&self) -> Option<Cause> {
        None
    }

    fn look(&mut self, _: &[std::ops::Range<usize>]) -> Option<Look> {
        self.pictures.then(|| Look {
            parts: vec![Pictured {
                part: "wishbone".into(),
                size_mm: [81.0, 59.0, 5.0],
                pictures: vec![],
            }],
            others: vec![],
        })
    }

    fn mark(&self) -> usize {
        self.before.len()
    }

    fn back_to(&mut self, _: &Context, mark: usize) -> bool {
        self.lengths = self.before[mark].clone();
        self.before.truncate(mark);
        true
    }

    fn changed(&self, _: usize) -> bool {
        !self.unchanged
    }
}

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
        usage: Usage::default(),
        content: std::iter::once(Part::Text("It stands.".into()))
            .chain(content)
            .collect(),
        thought: false,
    })
}

/// The build of a plan with `assertions`, approved: the conversation, the
/// card and the reply under way.
fn building(assertions: Value, app: &mut App) -> (Conversation, u64, u64) {
    let mut chat = Conversation::starting_at(1);
    chat.set_abilities(Abilities {
        images: true,
        ..Abilities::default()
    });
    let (id, _) = chat.send("Build it.", vec![]).unwrap();
    let plan = json!({ "steps": ["Build it"], "assertions": assertions });
    chat.finish(id, String::new(), replying(&[("submit_plan", plan)]), app);
    let card = chat.plans()[0].reply;
    let (turn, _) = chat.approve(card, None, vec![]).unwrap();
    app.ran.clear();
    (chat, card, turn)
}

/// The reply `id` makes `calls`; the next one's id and its request.
fn next(
    chat: &mut Conversation,
    id: u64,
    calls: &[(&str, Value)],
    app: &mut App,
) -> (u64, ChatRequest) {
    match chat.finish(id, String::new(), replying(calls), app) {
        Finished::Next { id, request } => (id, request),
        other => panic!("the turn goes on: {other:?}, {:?}", chat.entries().last()),
    }
}

/// The reply `id` ends the build, and the change waits for the user.
fn ends(chat: &mut Conversation, id: u64, app: &mut App) {
    let ended = chat.finish(id, String::new(), replying(&[]), app);
    assert_eq!(ended, Finished::Idle);
    assert_eq!(chat.waiting(), Some(Waiting::Review));
    assert_eq!(chat.entries().last().unwrap().state, State::Done);
}

fn correcting(checks: Value) -> (&'static str, Value) {
    ("correct_checks", json!({ "checks": checks }))
}

fn card(chat: &Conversation) -> &Plan {
    chat.plans().last().unwrap()
}

/// The last user message of a request: the results and the core's notes.
fn heard(request: &ChatRequest) -> String {
    let texts: Vec<&str> = request
        .messages
        .last()
        .unwrap()
        .parts
        .iter()
        .filter_map(|part| match part {
            Part::Text(text) => Some(text.as_str()),
            Part::ToolResult(result) => Some(result.content.as_str()),
            _ => None,
        })
        .collect();
    texts.join("\n")
}

/// The wishbone: eyes of 4.5 and 6.5 mm about centres 70 mm apart are 81 mm,
/// and the plan said 75.
fn length() -> Value {
    json!([
        { "id": "length_x", "kind": "size", "part": "wishbone", "axis": "X",
          "min_mm": 74.9, "max_mm": 75.1 },
        { "id": "thickness", "kind": "size", "part": "wishbone", "axis": "Z",
          "min_mm": 4.95, "max_mm": 5.05 }
    ])
}

fn wishbone() -> App {
    App::with(&[("wishbone X", 81.0), ("wishbone Z", 5.0)])
}

fn right_length() -> Value {
    json!({ "id": "length_x", "min_mm": 80.9, "max_mm": 81.1,
            "reason": "I left out the eyes at both ends" })
}

/// One case: the checks of the plan, what the core measures, the check that
/// was wrong and its correction.
struct Case {
    assertions: Value,
    app: App,
    id: &'static str,
    correction: Value,
    measured: Option<f64>,
    corrected: f64,
}

fn cases() -> [Case; 3] {
    [
        Case {
            assertions: length(),
            app: wishbone(),
            id: "length_x",
            correction: right_length(),
            measured: Some(81.0),
            corrected: 81.0,
        },
        // The upright: 3.4 to 3.6 mm from the hole's wall to the arm's end,
        // where the hole's middle was to be 5 mm from it. The plan does not
        // say what kind of hole it is, else it would have been refused.
        Case {
            assertions: json!([
                { "id": "inset", "kind": "clearance", "part": "upright",
                  "ref": "arm_hole[arm_c].wall", "to": "arm.side[outline.north]",
                  "min_mm": 3.4, "max_mm": 3.6 }
            ]),
            app: App::with(&[
                (
                    "clearance upright/arm_hole[arm_c].wall to upright/arm.side[outline.north]",
                    3.1,
                ),
                (
                    "axis_distance upright/arm_hole[arm_c].wall to upright/arm.side[outline.north]",
                    5.0,
                ),
            ]),
            id: "inset",
            correction: json!({ "id": "inset", "kind": "axis_distance", "min_mm": 4.95,
                "max_mm": 5.05, "reason": "You asked for 5 mm to the middle of the hole" }),
            measured: Some(3.1),
            corrected: 5.0,
        },
        // The nose: its back against a face that is the bulkhead's.
        Case {
            assertions: json!([
                { "id": "no_gap", "kind": "clearance", "part": "nose", "ref": "body.start",
                  "to": "wall.end", "min_mm": 0, "max_mm": 0.01 }
            ]),
            app: App::with(&[("clearance nose/body.start to bulkhead/wall.end", 0.0)]),
            id: "no_gap",
            correction: json!({ "id": "no_gap", "to_part": "bulkhead",
                "reason": "The wall is the bulkhead's, not the nose's" }),
            measured: None,
            corrected: 0.0,
        },
    ]
}

/// "The three cases above, played with scripted replies, end with the user's
/// yes and a green Verify, and with a red one without it."
#[test]
fn a_wrong_check_is_corrected_with_the_users_yes_alone() {
    for yes in [true, false] {
        for mut case in cases() {
            let app = &mut case.app;
            let (mut chat, plan, turn) = building(case.assertions, app);
            // Verify fails, and the verdict says that a check can be wrong.
            let (turn, request) = next(&mut chat, turn, &[], app);
            assert!(
                heard(&request).contains("correct_checks"),
                "{}",
                heard(&request)
            );
            let (turn, _) = next(
                &mut chat,
                turn,
                &[correcting(json!([case.correction]))],
                app,
            );
            assert_eq!(app.ran, ["correct_checks"]);
            ends(&mut chat, turn, app);

            // Verify measured twice, not as often as it may, and the plan's
            // own check stays red until the user says yes.
            assert_eq!((card(&chat).rounds, app.verified), (2, 2), "{}", case.id);
            let waits = &card(&chat).corrections;
            assert_eq!(waits.len(), 1);
            assert_eq!((waits[0].id(), waits[0].accepted), (case.id, false));
            assert_eq!(waits[0].measured.measured_mm, Some(case.corrected));
            assert_eq!(waits[0].measured.status, Status::Passed);
            assert!(card(&chat).result().unwrap().failed());

            if yes {
                chat.correct(plan, case.id, true).unwrap();
            }
            let result = card(&chat).result().unwrap();
            assert_eq!(result.passed(), yes, "{}: {result:?}", case.id);
            // What Verify measured against the plan stays as it was.
            let own = card(&chat).verdict.as_ref().unwrap();
            assert_eq!(own.checks[0].status, Status::Failed);
            assert_eq!(own.checks[0].measured_mm, case.measured);

            chat.accept().unwrap();
            assert_eq!(card(&chat).state, PlanState::Accepted);
            assert_eq!(card(&chat).result().unwrap().passed(), yes);
            // The next message tells the model what came of it.
            let (_, request) = chat.send("Thanks.", vec![]).unwrap();
            let heard = heard(&request);
            let says = if yes {
                format!(
                    "The user said yes to your correction of {}: it holds now.",
                    case.id
                )
            } else {
                format!(
                    "The user did not say yes to your correction of {}: it stays failed.",
                    case.id
                )
            };
            assert!(heard.contains(&says), "{heard}");
        }
    }
}

/// "A proposal that would make a really wrong part pass still needs the
/// user's click, and the card shows both numbers."
#[test]
fn a_correction_that_would_pass_a_wrong_part_waits_for_the_user_too() {
    // Asked for 5 mm, built 3.
    let mut app = App::with(&[("wishbone X", 75.0), ("wishbone Z", 3.0)]);
    let (mut chat, plan, turn) = building(length(), &mut app);
    let lie = json!([{ "id": "thickness", "min_mm": 2.95, "max_mm": 3.05,
        "reason": "The part is thinner than I planned" }]);
    let (turn, _) = next(&mut chat, turn, &[correcting(lie)], &mut app);
    ends(&mut chat, turn, &mut app);
    let correction = &card(&chat).corrections[0];
    let own = &card(&chat)
        .current()
        .assertions
        .iter()
        .find(|a| a.id.as_str() == "thickness");
    let own = own.as_ref().unwrap();
    assert_eq!((own.min_mm, own.max_mm), (Some(4.95), Some(5.05)));
    assert_eq!(
        (correction.check.min_mm, correction.check.max_mm),
        (Some(2.95), Some(3.05))
    );
    assert_eq!(correction.measured.measured_mm, Some(3.0));
    assert_eq!(correction.reason, "The part is thinner than I planned");
    // Without a click it stays failed; a yes can be taken back.
    assert!(card(&chat).result().unwrap().failed());
    chat.correct(plan, "thickness", true).unwrap();
    assert!(card(&chat).result().unwrap().passed());
    chat.correct(plan, "thickness", false).unwrap();
    assert!(card(&chat).result().unwrap().failed());
    // The user's yes is for a correction that is there.
    assert_eq!(
        chat.correct(plan, "length_x", true),
        Err(AgentError::NoCorrection)
    );
    assert_eq!(
        chat.correct(plan + 1, "thickness", true),
        Err(AgentError::NoCorrection)
    );
    chat.reject().unwrap();
    assert_eq!(
        chat.correct(plan, "thickness", true),
        Err(AgentError::NoReview)
    );
}

/// The core measures: it takes nothing the build does not hold, and nothing
/// for a check that holds.
#[test]
fn only_a_check_that_fails_is_corrected_and_only_by_one_that_holds() {
    let mut app = wishbone();
    let (mut chat, _, turn) = building(length(), &mut app);
    let mut turn = turn;
    for (checks, says) in [
        (
            json!([{ "id": "length_x", "min_mm": 76, "max_mm": 78, "reason": "Added up again" }]),
            "length_x would not hold either: it is 81 mm",
        ),
        (
            json!([{ "id": "thickness", "min_mm": 4, "max_mm": 6, "reason": "Not that exact" }]),
            "thickness does not fail",
        ),
        // One that does not count takes the others with it.
        (
            json!([right_length(),
                   { "id": "width", "min_mm": 4, "max_mm": 6, "reason": "Not that exact" }]),
            "the plan has no check \"width\"",
        ),
    ] {
        let (after, request) = next(&mut chat, turn, &[correcting(checks)], &mut app);
        turn = after;
        assert!(heard(&request).contains(says), "{}", heard(&request));
        assert!(card(&chat).corrections.is_empty());
    }
    assert!(app.ran.is_empty(), "none of them ran: {:?}", app.ran);
    // An input the registry does not take reaches it, and it says why.
    let (_, _) = next(
        &mut chat,
        turn,
        &[correcting(json!([{ "id": "length_x" }]))],
        &mut app,
    );
    assert_eq!(app.ran, ["correct_checks"]);
    assert!(card(&chat).corrections.is_empty());
}

/// "The proposal ends the build's repair rounds, so the model does not say
/// the same thing three times." What else fails is still the model's.
#[test]
fn what_else_fails_still_goes_back_to_the_model() {
    let mut app = App::with(&[("wishbone X", 81.0), ("wishbone Z", 4.0)]);
    let (mut chat, _, turn) = building(length(), &mut app);
    let (turn, _) = next(
        &mut chat,
        turn,
        &[correcting(json!([right_length()]))],
        &mut app,
    );
    // The same once more is no news, another range takes the place of it.
    let (turn, request) = next(
        &mut chat,
        turn,
        &[correcting(json!([right_length()]))],
        &mut app,
    );
    assert!(heard(&request).contains("proposed this for length_x already"));
    let mut wider = right_length();
    wider["max_mm"] = json!(81.2);
    let (turn, _) = next(&mut chat, turn, &[correcting(json!([wider]))], &mut app);
    assert_eq!(card(&chat).corrections.len(), 1);
    assert_eq!(card(&chat).corrections[0].check.max_mm, Some(81.2));

    let (turn, request) = next(&mut chat, turn, &[], &mut app);
    let text = heard(&request);
    assert!(text.contains("- length_x: failed, 81 mm"), "{text}");
    assert!(
        text.contains("; your correction holds\n- thickness: failed"),
        "{text}"
    );
    assert!(text.contains("Fix what failed with the tools"), "{text}");
    assert!(
        text.contains("The user decides on your correction"),
        "{text}"
    );

    // The repair changes the length too: the correction is measured again,
    // and a check it no longer mends is the model's to repair.
    let set = |what: &str, mm: f64| ("set_feature", json!({ "what": what, "mm": mm }));
    let (turn, _) = next(
        &mut chat,
        turn,
        &[set("wishbone Z", 5.0), set("wishbone X", 82.0)],
        &mut app,
    );
    let (turn, request) = next(&mut chat, turn, &[], &mut app);
    let text = heard(&request);
    assert!(
        text.contains("; your correction does not hold: it is 82 mm"),
        "{text}"
    );
    let (turn, _) = next(&mut chat, turn, &[set("wishbone X", 81.0)], &mut app);
    ends(&mut chat, turn, &mut app);
    assert_eq!(card(&chat).corrections.len(), 1);
    assert_eq!(card(&chat).rounds, 3);
}

/// A correction the build no longer needs, or that does not hold at the end,
/// is no question for the user.
#[test]
fn a_correction_that_is_not_needed_leaves_the_card() {
    for (mm, passes) in [(75.0, true), (90.0, false)] {
        let mut app = wishbone();
        let (mut chat, _, turn) = building(length(), &mut app);
        let set = ("set_feature", json!({ "what": "wishbone X", "mm": mm }));
        let (mut turn, _) = next(
            &mut chat,
            turn,
            &[correcting(json!([right_length()])), set],
            &mut app,
        );
        if !passes {
            // Its rounds run out.
            for _ in 0..2 {
                turn = next(&mut chat, turn, &[], &mut app).0;
            }
        }
        ends(&mut chat, turn, &mut app);
        assert_eq!(card(&chat).verdict.as_ref().unwrap().passed(), passes);
        assert!(card(&chat).corrections.is_empty(), "{mm}");
    }
}

/// The pictures come once nothing is left for the model to repair (F-206),
/// also when a correction waits. What it breaks after them is taken back,
/// with the correction as it was, and it proposes no more then.
/// A plan that only exports the part, with a check that is wrong: nothing
/// in the model changed, and the model's correction still waits for the
/// user's word (ACW-210). Without one the build ends by itself.
#[test]
fn a_correction_waits_for_the_user_after_a_build_that_changed_nothing() {
    for corrects in [true, false] {
        let mut app = App {
            unchanged: true,
            ..wishbone()
        };
        let (mut chat, plan, turn) = building(length(), &mut app);
        let export = ("export", json!({ "part": "wishbone", "format": "stl" }));
        let mut calls = vec![export];
        if corrects {
            calls.push(correcting(json!([right_length()])));
        }
        let (turn, _) = next(&mut chat, turn, &calls, &mut app);
        if corrects {
            ends(&mut chat, turn, &mut app);
            assert_eq!(card(&chat).state, PlanState::Review);
            assert_eq!(card(&chat).corrections.len(), 1);
            chat.correct(plan, "length_x", true).unwrap();
            chat.accept().unwrap();
            let (_, request) = chat.send("Thanks.", vec![]).unwrap();
            assert!(
                format!("{:?}", request.messages).contains("said yes to your correction"),
                "{request:?}"
            );
            continue;
        }
        // Three rounds, as for any check that fails; then nothing waits.
        let (turn, _) = next(&mut chat, turn, &[], &mut app);
        let (turn, _) = next(&mut chat, turn, &[], &mut app);
        let ended = chat.finish(turn, String::new(), replying(&[]), &mut app);
        assert_eq!((ended, chat.waiting()), (Finished::Idle, None));
        assert_eq!(card(&chat).state, PlanState::Unchanged);
        assert_eq!(
            chat.correct(plan, "length_x", true),
            Err(AgentError::NoReview)
        );
    }
}

#[test]
fn the_model_still_looks_at_the_build_while_a_correction_waits() {
    let mut app = App {
        pictures: true,
        ..wishbone()
    };
    let (mut chat, _, turn) = building(length(), &mut app);
    let (turn, _) = next(
        &mut chat,
        turn,
        &[correcting(json!([right_length()]))],
        &mut app,
    );
    let (turn, request) = next(&mut chat, turn, &[], &mut app);
    let text = heard(&request);
    assert!(text.contains("there is nothing to do about it"), "{text}");
    assert!(!text.contains("Fix what failed"), "{text}");
    assert!(text.contains("look at what you built"), "{text}");
    // It breaks the thickness, and would rather correct that check.
    let thinner = ("set_feature", json!({ "what": "wishbone Z", "mm": 3 }));
    let lie = json!([{ "id": "thickness", "min_mm": 2.9, "max_mm": 3.1,
        "reason": "It looks better thinner" }]);
    let (turn, request) = next(&mut chat, turn, &[thinner, correcting(lie)], &mut app);
    assert!(heard(&request).contains("The checks of this build are settled"));
    // Verify names no tool that would be refused now.
    let (mut turn, request) = next(&mut chat, turn, &[], &mut app);
    let text = heard(&request);
    assert!(text.contains("Fix what failed"), "{text}");
    assert!(!text.contains("with correct_checks"), "{text}");
    while let Finished::Next { id, .. } = chat.finish(turn, String::new(), replying(&[]), &mut app)
    {
        turn = id;
    }
    assert_eq!(chat.waiting(), Some(Waiting::Review));
    assert_eq!(app.lengths["wishbone Z"], 5.0);
    assert_eq!(
        card(&chat).verdict.as_ref().unwrap().checks[1].status,
        Status::Passed
    );
    assert_eq!(card(&chat).corrections.len(), 1);
    assert_eq!(card(&chat).corrections[0].id(), "length_x");
}

/// The conversation's file keeps what was proposed and what the user made of
/// it (D-11).
#[test]
fn a_kept_conversation_knows_the_corrections() {
    let mut app = wishbone();
    let (mut chat, plan, turn) = building(length(), &mut app);
    let (turn, _) = next(
        &mut chat,
        turn,
        &[correcting(json!([right_length()]))],
        &mut app,
    );
    ends(&mut chat, turn, &mut app);
    let mut file = chat.unsaved_step(AT).unwrap();
    chat.step_saved();
    chat.correct(plan, "length_x", true).unwrap();
    chat.accept().unwrap();
    file.push_str(&chat.unsaved_step(AT).unwrap());
    let mut back = Conversation::restore(&file, 1).unwrap();
    assert_eq!(card(&back).corrections, card(&chat).corrections);
    assert!(card(&back).result().unwrap().passed());
    assert_eq!(back.entries().last(), chat.entries().last());
    let (_, request) = back.send("Thanks.", vec![]).unwrap();
    assert!(heard(&request).contains("said yes to your correction of length_x"));

    // Closed before the user decided: nothing was kept, and nothing waits.
    let lost = Conversation::restore(file.lines().next().unwrap(), 1).unwrap();
    assert_eq!((card(&lost).state, lost.waiting()), (PlanState::Lost, None));
    assert!(card(&lost).result().unwrap().failed());
}

/// A build the app was closed in had no last Verify, so nobody knows whether
/// its corrections still hold: the card shows none.
#[test]
fn a_build_that_was_cut_off_shows_no_correction() {
    let mut app = wishbone();
    let (mut chat, _, turn) = building(length(), &mut app);
    next(
        &mut chat,
        turn,
        &[correcting(json!([right_length()]))],
        &mut app,
    );
    assert_eq!(card(&chat).corrections.len(), 1);
    let back = Conversation::restore(&chat.unsaved_step(AT).unwrap(), 1).unwrap();
    assert_eq!(card(&back).state, PlanState::Lost);
    assert!(card(&back).corrections.is_empty());
}

/// What a build made waits when it stops, with the correction that held when
/// it was proposed, although the stop leaves the plan's own check open. One
/// that changed nothing is over, and asks nothing (F-209).
#[test]
fn a_build_that_stops_waits_with_its_corrections() {
    let stopped = |unchanged: bool| {
        let mut app = App {
            unchanged,
            ..wishbone()
        };
        let (mut chat, _, turn) = building(length(), &mut app);
        let (turn, _) = next(
            &mut chat,
            turn,
            &[correcting(json!([right_length()]))],
            &mut app,
        );
        let stop = Outcome::Stopped(Cause::User);
        chat.finish(turn, String::new(), stop, &mut app);
        chat
    };
    let over = stopped(true);
    assert_eq!(card(&over).state, PlanState::Stopped);
    assert!(card(&over).corrections.is_empty());
    assert_eq!(over.waiting(), None);

    let mut waits = stopped(false);
    assert_eq!(waits.waiting(), Some(Waiting::Review));
    let plan = card(&waits).reply;
    waits.correct(plan, "length_x", true).unwrap();
    let verdict = card(&waits).result().unwrap();
    let corrected = |c: &Check| c.id == "length_x" && c.status == Status::Passed;
    assert!(verdict.checks.iter().any(corrected), "{verdict:?}");
}

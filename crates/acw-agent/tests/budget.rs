//! Token budgets of the assistant's requests (F-307, ACW-114, ACW-192).
//!
//! The instructions and the tools of a phase go with every request. When a
//! new tool or a longer text breaks a budget here, shorten a text: raising
//! the budget takes the room from the users of small local models.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use acw_agent::context::{self, Window};
use acw_agent::run::RUN_WINDOW;
use acw_agent::{
    Answered, Assertion, Cause, Check, Confirm, Conversation, Depth, Finished, Host, Limits, Look,
    MAX_TOKENS, Memory, Outcome, Phase, PlanInput, State, Status, Summary, USE_TOOL, Verdict,
    Waiting, instructions, offered,
};
use acw_gateway::{Abilities, ChatRequest, Part, Price, Reply, Stop, ToolCall, ToolDef, Usage};
use acw_tools::{Context, Registry};
use serde_json::{Value, json};

/// The window a local model needs to build (F-307), as the user sets it on
/// Ollama.
const LOCAL: u32 = 32_768;

/// The tokens a request in that window leaves for the model summary and the
/// conversation.
const FREE: u64 = 6_000;

/// The estimated tokens the instructions and the tools of each phase may
/// take. Clarify and Plan have to leave some room in a window of 8,192
/// tokens, where a small model still answers questions about the model: the
/// first number is for what they send there, the second for the window of a
/// local model that builds, and the third for every tool. The third is for a
/// window of [`RUN_WINDOW`] or more, where the list of stages is little
/// (F-215). Every tool of Act goes to a model whose request holds twice as
/// much.
const BUDGETS: [(Phase, u64, u64, u64); 3] = [
    (Phase::Clarify, 5_300, 7_200, 7_400),
    (Phase::Plan, 5_100, 7_020, 7_240),
    (Phase::Act, 23_700, 23_700, 23_700),
];

/// The tools a small window goes without: a project plan does not fit there
/// either (F-901), the user adds what they decided by hand (F-212), and the
/// window says why a value is what it is (F-208), has a gallery of the
/// ready-made parts (ACW-150) and shows the car's balance (F-406).
const FOR_LARGE: [&str; 6] = [
    "propose_project_plan",
    "propose_decision",
    "check_balance",
    "explain_value",
    "get_fit",
    "find_ready_parts",
];

/// The tool a window goes without only where no build fits: a plan names the
/// filament, and a model is not to pick that from memory (F-502, AD-04).
const FOR_BUILDS: &str = "suggest_material";

fn without(mut tools: Vec<ToolDef>, gone: &[&str]) -> Vec<ToolDef> {
    tools.retain(|tool| !gone.contains(&tool.name.as_str()));
    tools
}

/// `tools` with a plan that does without `fields`.
fn plan_without(mut tools: Vec<ToolDef>, fields: &[&str]) -> Vec<ToolDef> {
    // A build has its plan already.
    if let Some(plan) = tools.iter_mut().find(|tool| tool.name == "submit_plan") {
        let all = plan.input_schema["properties"].as_object_mut().unwrap();
        assert!(fields.iter().all(|field| all.remove(*field).is_some()));
    }
    tools
}

/// What a phase offers in the window of a local model: no run of several
/// stages fits it (F-215).
fn for_local(tools: Vec<ToolDef>) -> Vec<ToolDef> {
    plan_without(tools, &["stages"])
}

/// What a phase offers in a window that holds a small build: the plan there
/// names no components, and no spaces for them (F-407).
fn for_small_build(tools: Vec<ToolDef>) -> Vec<ToolDef> {
    plan_without(
        for_local(without(tools, &FOR_LARGE)),
        &["components", "spaces"],
    )
}

/// What a phase offers in a window of 8,192 tokens.
fn for_small(tools: Vec<ToolDef>) -> Vec<ToolDef> {
    without(for_small_build(tools), &[FOR_BUILDS])
}

fn fixed(request: &ChatRequest) -> u64 {
    context::fixed_tokens(&request.system, &request.tools)
}

fn window(tokens: u32) -> Window {
    Window::new(tokens, MAX_TOKENS)
}

#[test]
fn the_fixed_part_of_each_phase_stays_within_its_budget() {
    let sizes: Vec<(Phase, u64, u64)> = BUDGETS
        .into_iter()
        .flat_map(|(phase, small, local, whole)| {
            let takes = |tools: Vec<ToolDef>| context::fixed_tokens(instructions(phase), &tools);
            [
                (phase, takes(for_small(offered(phase))), small),
                (phase, takes(for_local(offered(phase))), local),
                (phase, takes(offered(phase)), whole),
            ]
        })
        .collect();
    let report: Vec<String> = sizes
        .iter()
        .map(|(phase, size, budget)| format!("{phase:?}: {size} of {budget} tokens"))
        .collect();
    let report = report.join(", ");
    println!("{report}");
    assert!(
        sizes.iter().all(|(_, size, budget)| size <= budget),
        "the instructions and tools of a phase are over their budget. {report}"
    );
    let small = window(8_192).input();
    assert!(BUDGETS[0].1 < small && BUDGETS[1].1 < small);
}

/// A small window does without five tools of Clarify, and one too small for a
/// build without a sixth. The window a local model builds in has them all
/// (F-901, F-212, F-208, F-502).
#[test]
fn a_small_window_leaves_out_what_the_user_has_in_the_window() {
    let every = offered(Phase::Clarify);
    let here = |name: &str| every.iter().any(|tool| tool.name == name);
    assert!(FOR_LARGE.into_iter().all(here) && here(FOR_BUILDS));
    let small = for_small_build(every.clone());
    for (tokens, expected) in [
        (Some(8_192), &for_small(every.clone())),
        (Some(10_000), &small),
        (Some(16_384), &small),
        (Some(LOCAL), &for_local(every.clone())),
        (Some(RUN_WINDOW - 1), &for_local(every.clone())),
        (Some(RUN_WINDOW), &every),
        (Some(200_000), &every),
        (None, &every),
    ] {
        let mut chat = Conversation::starting_at(1);
        chat.set_abilities(Abilities {
            context_tokens: tokens,
            ..Abilities::default()
        });
        let (_, request) = chat.send("Plan a 1:7 F1 car.", vec![]).unwrap();
        assert_eq!(&request.tools, expected, "{tokens:?}");
    }
}

/// A host that builds: each call answers what its tool's example measures,
/// with the change set of a part that grows with every step, and Verify
/// finds the plan's assertions one after the other. The one `late` names
/// fails after every step, and holds only at the end.
#[derive(Default)]
struct Building {
    ran: Vec<ToolCall>,
    features: Vec<Value>,
    late: Option<&'static str>,
}

impl Host for Building {
    fn run(&mut self, ctx: &Context, call: &ToolCall, _: bool) -> Option<Answered> {
        let registry = Registry::new();
        registry.check(ctx, &call.name, &call.input).unwrap();
        self.ran.push(call.clone());
        self.features.push(call.input.clone());
        let read = ctx.phase != Some(Phase::Act);
        Some(Answered::plain(json!({
            "ok": true,
            "change": (!read).then(|| json!({ "parts": { "chassis": { "features": self.features } } })),
            "measure": registry.find(&call.name).unwrap().example().measure,
            "warnings": [],
            "affected": ["chassis"],
        })))
    }

    fn verify(&mut self, plan: &PlanInput, depth: Depth, _: Option<&[String]>) -> Verdict {
        let done = self.ran.len();
        let check = |(n, a): (usize, &acw_tools::tools::submit_plan::Assertion)| Check {
            id: a.id.as_str().to_string(),
            status: if depth == Depth::Full || (self.late != Some(a.id.as_str()) && done > 6 * n) {
                Status::Passed
            } else {
                Status::Failed
            },
            measured_mm: Some(12.345),
            detail: Some("the plan wants 39.95 to 40.05 mm".into()),
        };
        Verdict {
            checks: plan.assertions.iter().enumerate().map(check).collect(),
        }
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
        content: std::iter::once(Part::Text("The next step.".into()))
            .chain(content)
            .collect(),
        thought: false,
    })
}

fn example(tool: &str) -> Value {
    Registry::new().find(tool).unwrap().example().input
}

/// A plan of `steps` steps with the tools they need and eight assertions.
fn plan(steps: usize, tools: &[&str]) -> Value {
    let assertions: Vec<Value> = (0..8)
        .map(|n| {
            json!({
                "id": format!("check_{n}"), "kind": "size", "part": "chassis",
                "axis": "X", "min_mm": 39.95, "max_mm": 40.05
            })
        })
        .collect();
    json!({
        "summary": "A chassis floor with its rails, holes and rounded edges",
        "parameters": [{ "name": "floor_length", "value": "240 mm" }],
        "steps": (1..=steps).map(|n| format!("Step {n}: rail {n}, 8 mm high")).collect::<Vec<_>>(),
        "tools": tools,
        "assertions": assertions,
    })
}

/// A conversation whose plan was approved, in a window of `tokens`: the
/// reply under way and its request.
fn approved(
    tokens: Option<u32>,
    plan: Value,
    host: &mut Building,
) -> (Conversation, u64, ChatRequest) {
    approved_at(tokens, None, plan, host)
}

/// [`approved`], on a model of `price`.
fn approved_at(
    tokens: Option<u32>,
    price: Option<Price>,
    plan: Value,
    host: &mut Building,
) -> (Conversation, u64, ChatRequest) {
    let mut chat = Conversation::starting_at(1);
    chat.set_price(price);
    chat.set_abilities(Abilities {
        context_tokens: tokens,
        ..Abilities::default()
    });
    chat.set_summary(Some(Summary {
        features: json!({ "parts": [], "parameters": {}, "warnings": [] }),
        outline: json!({ "parts": [], "parameters": {}, "warnings": [] }),
        made_for: Some("Bambu Lab P1S, 0.4 mm nozzle, PLA".into()),
        memory: Memory::default(),
    }));
    let (id, _) = chat
        .send("A chassis floor with eight rails and M3 inserts.", vec![])
        .unwrap();
    let ended = chat.finish(id, String::new(), replying(&[("submit_plan", plan)]), host);
    assert_eq!(ended, Finished::Idle);
    assert_eq!(chat.waiting(), Some(Waiting::Approval));
    host.ran.clear();
    host.features.clear();
    let card = chat.plans()[0].reply;
    let (id, request) = chat.approve(card, None, vec![]).unwrap();
    (chat, id, request)
}

/// Builds with `calls`, one for each reply, and answers every request of the
/// build. The build has to reach Verify, and the change waits for the user.
/// Its limits are the ones a new installation starts with, as far as the
/// plan does not raise them (F-209).
fn built(
    chat: &mut Conversation,
    first: (u64, ChatRequest),
    calls: impl IntoIterator<Item = (&'static str, Value)>,
    host: &mut Building,
) -> Vec<ChatRequest> {
    built_reporting(chat, first, calls, host, |_| Usage::default())
}

/// [`built`], with a model that reports `usage` for the requests so far.
fn built_reporting(
    chat: &mut Conversation,
    first: (u64, ChatRequest),
    calls: impl IntoIterator<Item = (&'static str, Value)>,
    host: &mut Building,
    usage: impl Fn(&[ChatRequest]) -> Usage,
) -> Vec<ChatRequest> {
    let (mut id, request) = first;
    let mut requests = vec![request];
    for call in calls {
        let mut reply = replying(&[call]);
        if let Outcome::Ended(reply) = &mut reply {
            reply.usage = usage(&requests);
        }
        let ended = chat.finish(id, String::new(), reply, host);
        let Finished::Next { id: next, request } = ended else {
            panic!("the build goes on: {:?}", chat.entries().last());
        };
        id = next;
        requests.push(request);
    }
    let ended = chat.finish(id, String::new(), replying(&[]), host);
    assert_eq!(ended, Finished::Idle);
    assert_eq!(chat.entries().last().unwrap().state, State::Done);
    assert_eq!(chat.waiting(), Some(Waiting::Review));
    requests
}

/// The done-when of ACW-114.
#[test]
fn a_plan_of_eight_steps_builds_in_the_window_of_a_local_model() {
    let steps = [
        "create_part",
        "add_sketch",
        "add_extrude",
        "add_hole",
        "add_pattern",
        "add_shell",
        "add_fillet",
        "add_chamfer",
    ];
    let mut host = Building::default();
    let (mut chat, id, request) = approved(Some(LOCAL), plan(8, &steps), &mut host);
    let calls = steps.map(|tool| (tool, example(tool)));
    let requests = built(&mut chat, (id, request), calls, &mut host);
    assert_eq!(host.ran.len(), 8);
    let room = window(LOCAL).input();
    for (n, request) in requests.iter().enumerate() {
        let free = room - fixed(request);
        assert!(free >= FREE, "request {n} leaves {free} tokens");
        assert!(context::request_tokens(request) <= room);
        // Every tool of the plan is at hand, and the list never changes, so
        // a cache of the request's start holds through the turn.
        assert_eq!(request.tools, requests[0].tools);
        let names: BTreeSet<&str> = request.tools.iter().map(|t| t.name.as_str()).collect();
        assert!(steps.iter().all(|tool| names.contains(tool)), "{names:?}");
        assert!(names.contains(USE_TOOL));
        // Nothing had to be cut.
        assert!(n == 0 || request.messages.starts_with(&requests[n - 1].messages));
    }
    println!(
        "Act for eight steps at {LOCAL}: {} fixed, {} in the last request, of {room}",
        fixed(&requests[0]),
        context::request_tokens(requests.last().unwrap())
    );
}

/// "A tool the plan did not foresee can still be asked for."
#[test]
fn a_tool_the_plan_did_not_foresee_is_two_calls_away() {
    let mut host = Building::default();
    let (mut chat, id, request) = approved(Some(LOCAL), plan(2, &["add_hole"]), &mut host);
    assert!(request.tools.iter().all(|t| t.name != "add_loft"));
    // What it does and takes, without running anything.
    let ask = (USE_TOOL, json!({ "tool": "add_loft" }));
    let next = chat.finish(id, String::new(), replying(&[ask]), &mut host);
    let Finished::Next { id, request } = next else {
        panic!("the build goes on");
    };
    assert!(host.ran.is_empty());
    let Part::ToolResult(said) = &request.messages.last().unwrap().parts[0] else {
        panic!("the call has its result");
    };
    assert!(!said.is_error);
    let loft = offered(Phase::Act)
        .into_iter()
        .find(|t| t.name == "add_loft")
        .unwrap();
    assert!(said.content.contains(&loft.input_schema.to_string()));
    // Then the call itself, checked by the registry like any other.
    let input = example("add_loft");
    let call = (USE_TOOL, json!({ "tool": "add_loft", "input": input }));
    let next = chat.finish(id, String::new(), replying(&[call]), &mut host);
    assert!(matches!(&next, Finished::Next { request: r, .. } if r.tools == request.tools));
    assert_eq!(host.ran.len(), 1);
    assert_eq!(
        (host.ran[0].name.as_str(), &host.ran[0].input),
        ("add_loft", &input)
    );
    // Both count against the limit on tool calls (F-209).
    assert_eq!(chat.spent().tool_calls, 2);
}

/// Whatever eight tools a plan names, a local model has them all.
#[test]
fn the_eight_longest_tools_leave_the_room_too() {
    let mut tools = offered(Phase::Act);
    tools.sort_by_key(|t| std::cmp::Reverse(context::tool_tokens(t)));
    let reads = offered(Phase::Clarify);
    let longest: Vec<&str> = tools
        .iter()
        .filter(|t| reads.iter().all(|r| r.name != t.name))
        .map(|t| t.name.as_str())
        .take(8)
        .collect();
    let mut host = Building::default();
    let (_, _, request) = approved(Some(LOCAL), plan(8, &longest), &mut host);
    let names: BTreeSet<&str> = request.tools.iter().map(|t| t.name.as_str()).collect();
    for tool in &longest {
        assert!(names.contains(tool), "{tool} is not in {names:?}");
    }
    let free = window(LOCAL).input() - fixed(&request);
    assert!(free >= FREE, "{longest:?} leave {free} tokens");
}

#[test]
fn a_model_with_a_large_window_has_every_tool_whatever_the_plan() {
    for tokens in [None, Some(200_000), Some(1_000_000)] {
        let mut host = Building::default();
        let (_, _, request) = approved(tokens, plan(8, &["add_extrude"]), &mut host);
        assert_eq!(request.tools, offered(Phase::Act), "{tokens:?}");
    }
}

/// The calls of a build of `steps` steps: a sketch, then the solid on it.
fn long_build(steps: usize) -> impl Iterator<Item = (&'static str, Value)> {
    (0..steps).map(|n| {
        let tool = if n % 2 == 0 {
            "add_sketch"
        } else {
            "add_extrude"
        };
        let mut input = example(tool);
        input["id"] = json!(format!("step_{n}"));
        (tool, input)
    })
}

/// The done-when of ACW-192: 80 steps, as the watering can of 2026-12-23
/// took. Its requests grew to 540 KB, about 180,000 tokens, since each
/// result held the whole part.
#[test]
fn a_build_of_80_steps_keeps_every_request_within_a_budget() {
    let mut host = Building::default();
    let (mut chat, id, request) = approved(None, plan(80, &["add_sketch"]), &mut host);
    let requests = built(&mut chat, (id, request), long_build(80), &mut host);
    let sizes: Vec<u64> = requests.iter().map(context::request_tokens).collect();
    let last = *sizes.last().unwrap();
    println!("80 steps: {} tokens at first, {last} at the end", sizes[0]);
    assert!(last <= 50_000, "the last request takes {last} tokens");
    // Each step adds its own call and result, whatever came before it.
    for (n, pair) in sizes.windows(2).enumerate() {
        let grew = pair[1] - pair[0];
        assert!(grew <= 600, "step {n} adds {grew} tokens");
    }
    // Each request holds the one before it, so a prompt cache holds.
    for pair in requests.windows(2) {
        assert!(pair[1].messages.starts_with(&pair[0].messages));
    }
}

/// The done-when of ACW-193: a plan of 80 steps, each a reply of its own,
/// runs to Verify on the default settings (F-209). Without the plan's raise
/// it stops at 50 calls, and at 1,000,000 tokens before that. The model
/// counts a quarter more tokens than the app estimates, as Claude does, and
/// reads what it had before from its cache, so the cost limit holds it as
/// it stands.
#[test]
fn a_plan_of_80_steps_runs_to_verify_on_the_default_limits() {
    let mut host = Building::default();
    let price = acw_gateway::price::claude("claude-sonnet-5-5");
    let (mut chat, id, request) = approved_at(None, price, plan(80, &["add_sketch"]), &mut host);
    assert_eq!(chat.limits(), Limits::DEFAULT);
    let counted = |request: &ChatRequest| context::request_tokens(request) * 5 / 4;
    built_reporting(
        &mut chat,
        (id, request),
        long_build(80),
        &mut host,
        |requests| {
            let input = counted(requests.last().unwrap());
            let before = requests.iter().rev().nth(1).map_or(0, counted);
            Usage {
                input_tokens: input,
                output_tokens: 400,
                cache_read_tokens: before,
                cache_write_tokens: input - before,
            }
        },
    );
    let (spent, limits) = (chat.spent(), chat.turn_limits());
    println!("80 steps: {spent:?} of {limits:?}");
    assert_eq!((spent.tool_calls, spent.idle_calls), (80, 0));
    assert!(spent.tokens > 2 * Limits::DEFAULT.tokens, "{spent:?}");
    // The room for repairs is there for the tokens too.
    assert!(
        limits.tokens > spent.tokens * 5 / 4,
        "{spent:?}, {limits:?}"
    );
    assert_eq!(limits.minutes, Limits::DEFAULT.minutes);
    assert_eq!(limits.cost_usd, Limits::DEFAULT.cost_usd);
}

/// In a small window old steps give way, and a cut makes room for several
/// steps: a cache of the request's start is lost once in a while and not
/// with every step.
#[test]
fn a_long_build_in_a_small_window_cuts_seldom() {
    let mut host = Building::default();
    let (mut chat, id, request) = approved(Some(LOCAL), plan(80, &["add_sketch"]), &mut host);
    let requests = built(&mut chat, (id, request), long_build(80), &mut host);
    let room = window(LOCAL).input();
    assert!(requests.iter().all(|r| context::request_tokens(r) <= room));
    let cuts = requests
        .windows(2)
        .filter(|pair| !pair[1].messages.starts_with(&pair[0].messages))
        .count();
    println!("80 steps at {LOCAL}: {cuts} cuts");
    assert!((1..=16).contains(&cuts), "{cuts} cuts in 80 steps");
}

/// A check that fails after every step keeps its numbers in every request,
/// also when the result that first said them was cut.
#[test]
fn a_check_that_still_fails_can_be_read_after_a_cut() {
    let mut host = Building {
        late: Some("check_0"),
        ..Building::default()
    };
    let (mut chat, id, request) = approved(Some(LOCAL), plan(80, &["add_sketch"]), &mut host);
    let requests = built(&mut chat, (id, request), long_build(80), &mut host);
    let room = window(LOCAL).input();
    let mut pointed = 0;
    for request in &requests[1..] {
        assert!(context::request_tokens(request) <= room);
        let results: Vec<&str> = request
            .messages
            .iter()
            .flat_map(|m| &m.parts)
            .filter_map(|part| match part {
                Part::ToolResult(result) => Some(result.content.as_str()),
                _ => None,
            })
            .collect();
        let said = |text: &str| results.iter().position(|r| r.contains(text));
        let numbers = said("- check_0: failed, 12.345 mm (the plan wants 39.95 to 40.05 mm)");
        assert!(numbers.is_some(), "{results:#?}");
        if let Some(at) = said("failed as before: check_0") {
            assert!(numbers.unwrap() < at);
            pointed += 1;
        }
    }
    assert!(pointed > 70, "{pointed} requests point back");
}

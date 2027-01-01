//! ACW-212 (F-201, F-209): a model that makes one mistake over and over
//! hears so, and its turn stops instead of going on to the limit.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use acw_agent::{
    Answered, Assertion, Cause, Check, Confirm, Conversation, Depth, Finished, Host, Limit, Look,
    Outcome, PlanInput, Reached, State, Verdict, Waiting,
};
use acw_core::{ProjectState, Transactions};
use acw_gateway::{ChatRequest, Part, Reply, Stop, ToolCall, Usage};
use acw_tools::{CommandPath, Context, CoreExecutor, MemoryLog, Registry, Request, Unchecked};
use serde_json::{Value, json};

const AT: &str = "2026-12-25T18:00:00Z";

/// The app's command path on an empty project, so every refusal is the one
/// a model reads.
struct App {
    path: CommandPath,
    log: MemoryLog,
}

impl App {
    fn new() -> Self {
        let state = Transactions::new(ProjectState::new(), 0);
        let path = CommandPath::new(
            Registry::new(),
            Box::new(CoreExecutor),
            Box::new(Unchecked),
            state,
        );
        Self {
            path,
            log: MemoryLog::default(),
        }
    }
}

impl Host for App {
    fn run(&mut self, ctx: &Context, call: &ToolCall, _: bool) -> Option<Answered> {
        let request = Request {
            tool: &call.name,
            input: &call.input,
            confirmation: None,
            at: AT,
        };
        if !self.path.transactions().is_staging() {
            self.path.begin(ctx, 0, AT, &mut self.log).unwrap();
        }
        let envelope = self.path.call(ctx, request, &mut self.log);
        Some(Answered::plain(serde_json::to_value(envelope).unwrap()))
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

/// The results of the newest reply's calls, as the model reads them.
fn results(request: &ChatRequest) -> Vec<String> {
    let parts = &request.messages.last().unwrap().parts;
    parts
        .iter()
        .filter_map(|part| match part {
            Part::ToolResult(result) => Some(result.content.clone()),
            _ => None,
        })
        .collect()
}

/// A conversation in which each reply makes the calls that `replies` gives
/// for it, until the turn ends: what the model read after each.
fn turn(replies: &[Vec<(&str, Value)>]) -> (Conversation, Vec<Vec<String>>) {
    let mut chat = Conversation::starting_at(1);
    let mut app = App::new();
    let (mut id, _) = chat.send("A plate of 60 x 40 mm.", vec![]).unwrap();
    let mut read = Vec::new();
    for calls in replies {
        match chat.finish(id, String::new(), calling(calls), &mut app) {
            Finished::Next { id: next, request } => {
                id = next;
                read.push(results(&request));
            }
            Finished::Idle => break,
            Finished::Again { .. } => panic!("no reply failed"),
            Finished::Stale => panic!("stale"),
        }
    }
    (chat, read)
}

fn plan(assertion: Value) -> Value {
    json!({ "steps": ["A plate"], "assertions": [assertion] })
}

/// A plan whose one assertion names no part.
fn wrong() -> (&'static str, Value) {
    let size = json!({ "id": "a", "kind": "size", "axis": "X", "min_mm": 59.9 });
    ("submit_plan", plan(size))
}

fn right() -> (&'static str, Value) {
    let size = json!({ "id": "a", "kind": "size", "part": "plate", "axis": "X", "min_mm": 59.9 });
    ("submit_plan", plan(size))
}

const HINT: &str = "for this same reason";

#[test]
fn a_mistake_made_a_third_time_is_said_so_and_a_fifth_time_ends_the_turn() {
    let (mut chat, read) = turn(&vec![vec![wrong()]; 9]);
    let hinted: Vec<bool> = read.iter().map(|r| r[0].contains(HINT)).collect();
    assert_eq!(hinted, [false, false, true, true]);
    assert!(
        read[2][0].ends_with(
            "Your calls were refused 3 times for this same reason. The same call always gets \
             the same answer. Do what `message` says: `example` shows how, so copy it, with your \
             own names and sizes. After 5 times your turn stops."
        ),
        "{}",
        read[2][0]
    );
    // The fifth reply was the last one, long before the limit of 50 calls.
    assert_eq!(chat.spent().tool_calls, 5);
    let last = chat.entries().last().unwrap();
    assert_eq!(last.state, State::Limit);
    assert_eq!(
        last.limit,
        Some(Reached {
            limit: Limit::Repeated,
            allowed: 5.0,
            used: 5.0
        })
    );
    // The next message says why, and starts to count anew.
    let (id, request) = chat.send("Try again.", vec![]).unwrap();
    let said = format!("{:?}", request.messages);
    assert!(said.contains("refused your calls 5 times for the same reason"));
    let mut app = App::new();
    let Finished::Next { request, .. } =
        chat.finish(id, String::new(), calling(&[wrong()]), &mut app)
    else {
        panic!("the turn ended")
    };
    assert!(!results(&request)[0].contains(HINT));
}

/// The requests of a turn only grow at their end, so a provider's prompt
/// cache holds: what the model read once stays as it was.
#[test]
fn a_hint_stays_with_the_refusal_it_came_with() {
    let mut chat = Conversation::starting_at(1);
    let mut app = App::new();
    let (mut id, mut request) = chat.send("A plate.", vec![]).unwrap();
    for _ in 0..4 {
        let before = request.messages.clone();
        let Finished::Next {
            id: next,
            request: r,
        } = chat.finish(id, String::new(), calling(&[wrong()]), &mut app)
        else {
            panic!("the turn ended")
        };
        (id, request) = (next, r);
        assert_eq!(request.messages[..before.len()], before);
    }
}

/// Five wrong calls in one reply are one mistake: the model has read no
/// refusal yet.
#[test]
fn a_reply_counts_once_however_many_calls_it_makes() {
    let (chat, read) = turn(&[vec![wrong(); 6], vec![wrong(); 6]]);
    assert_eq!(read.len(), 2);
    assert!(read.iter().flatten().all(|text| !text.contains(HINT)));
    assert_ne!(chat.entries().last().unwrap().state, State::Limit);
}

/// The phase refuses every tool that builds for one reason, so trying one
/// after the other is the same mistake.
#[test]
fn one_building_tool_after_another_before_a_plan_is_one_mistake() {
    let tools = [
        "create_part",
        "add_sketch",
        "add_extrude",
        "add_hole",
        "add_fillet",
    ];
    let replies: Vec<_> = tools.iter().map(|t| vec![(*t, json!({}))]).collect();
    let (chat, read) = turn(&replies);
    assert!(read[2][0].contains(HINT), "{}", read[2][0]);
    assert!(read[2][0].contains("send submit_plan now, with add_extrude"));
    let reached = chat.entries().last().unwrap().limit.unwrap();
    assert_eq!(reached.limit, Limit::Repeated);
}

/// Another mistake each time is a way ahead, also when the same tool
/// refuses it.
#[test]
fn mistakes_that_differ_do_not_add_up() {
    let with = |field: &str, value: Value| {
        let mut size =
            json!({ "id": "a", "kind": "size", "part": "plate", "axis": "X", "min_mm": 59.9 });
        size[field] = value;
        vec![("submit_plan", plan(size))]
    };
    let (_, read) = turn(&[
        with("size", json!("60 mm")),
        with("kind", json!("width")),
        with("axis", json!("long")),
    ]);
    assert_eq!(read.len(), 3);
    assert!(read.iter().flatten().all(|text| !text.contains(HINT)));
}

/// A plan that is right in the end waits for the user, however often it was
/// refused before.
#[test]
fn what_is_right_in_the_end_counts() {
    let mut replies = vec![vec![wrong()]; 4];
    replies.push(vec![wrong(), right()]);
    let (chat, _) = turn(&replies);
    assert_eq!(chat.waiting(), Some(Waiting::Approval));
}

/// A build whose reply makes the mistake once more and then gets the same
/// tool right goes on: it found the way.
#[test]
fn a_call_that_works_later_in_the_reply_clears_the_mistake() {
    let wrong = ("get_model_summary", json!({ "part": "wing" }));
    let right = ("get_model_summary", json!({}));
    let mut replies = vec![vec![wrong.clone()]; 4];
    replies.push(vec![wrong.clone(), right]);
    replies.push(vec![wrong.clone()]);
    let (chat, read) = turn(&replies);
    assert_eq!(read.len(), 6);
    assert!(read[4][0].contains("refused 5 times"), "{}", read[4][0]);
    assert!(!read[5][0].contains(HINT), "{}", read[5][0]);
    assert_ne!(chat.entries().last().unwrap().state, State::Limit);
}

/// The model knows which tool it called. The name with its version, which
/// the window and the log keep, taught a small model to write
/// `add_hole@1` into its plan.
#[test]
fn a_refusal_the_model_reads_names_no_version() {
    let (chat, read) = turn(&[vec![("create_part", json!({})), wrong()]]);
    for text in &read[0] {
        assert!(!text.contains("@1"), "{text}");
        assert!(!text.contains("\"fixes\""), "{text}");
    }
    let kept = format!("{:?}", chat.entries().last_chunk::<2>().unwrap()[0].calls);
    assert!(kept.contains("submit_plan@1"));
}

//! ACW-277 (F-209, F-205): a build that stops before its end, at whichever
//! limit, keeps what it made. It waits for the user, who lets it go on, keeps
//! it as it is or rejects it.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use acw_agent::{
    AgentError, Answered, Assertion, Budget, Cause, Check, Confirm, Conversation, Depth, Finished,
    Host, Limit, Limits, Look, Outcome, Pause, PlanInput, PlanState, State, Status, Summary,
    Verdict, Waiting,
};
use acw_core::{ProjectState, Transactions};
use acw_gateway::{
    Abilities, ChatRequest, GatewayError, Part, Price, Reply, Stop, ToolCall, Usage,
};
use acw_tools::{CommandPath, Context, CoreExecutor, MemoryLog, Registry, Request, Unchecked};
use serde_json::{Value, json};

const AT: &str = "2027-01-01T12:00:00Z";

/// The app's command path on a project of its own. A check of the plan holds
/// once the parameter with its name is there.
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

    /// The parameters that are staged.
    fn staged(&self) -> Vec<String> {
        let names = self.path.transactions().view().params().names();
        names.map(str::to_string).collect()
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
    fn verify(&mut self, plan: &PlanInput, _: Depth, _: Option<&[String]>) -> Verdict {
        let there = self.staged();
        let check = |a: &Assertion| Check {
            id: a.id.as_str().to_string(),
            status: if there.iter().any(|name| name == a.id.as_str()) {
                Status::Passed
            } else {
                Status::Failed
            },
            measured_mm: None,
            detail: None,
        };
        Verdict {
            checks: plan.assertions.iter().map(check).collect(),
        }
    }
    fn standing(&mut self, plan: &PlanInput) -> Verdict {
        self.verify(plan, Depth::Quick, None)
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
        self.path.changes()
    }
    fn back_to(&mut self, ctx: &Context, mark: usize) -> bool {
        while self.path.changes() > mark {
            if self.path.step_back(ctx, AT, &mut self.log).is_err() {
                return false;
            }
        }
        true
    }
    fn changed(&self, since: usize) -> bool {
        let view = self.path.transactions().view();
        self.path.staged_before(since).is_ok_and(|b| b != *view)
    }
    fn summary(&mut self) -> Option<Summary> {
        Some(Summary {
            features: json!({ "parameters": self.staged() }),
            outline: json!({ "parameters": self.staged() }),
            made_for: None,
            memory: Default::default(),
        })
    }
}

/// A reply that makes `calls` and uses `tokens`.
fn using(tokens: u64, stop: Stop, calls: &[(&str, Value)]) -> Outcome {
    let content = calls.iter().enumerate().map(|(n, (name, input))| {
        Part::ToolCall(ToolCall {
            id: format!("call-{n}"),
            name: (*name).into(),
            input: input.clone(),
        })
    });
    Outcome::Ended(Reply {
        stop,
        usage: Usage {
            input_tokens: tokens,
            ..Usage::default()
        },
        content: content.collect(),
        thought: false,
    })
}

fn calling(calls: &[(&str, Value)]) -> Outcome {
    let stop = if calls.is_empty() {
        Stop::End
    } else {
        Stop::ToolUse
    };
    using(0, stop, calls)
}

/// A call that sets the size `name`, which the plan's check `name` wants.
fn size(name: &str) -> (&'static str, Value) {
    let input = json!({ "name": name, "value": "3 mm", "intent": "A size" });
    ("set_parameter", input)
}

/// A call that is refused each time for the same reason.
fn wrong() -> (&'static str, Value) {
    let input = json!({ "name": "rib", "value": "3 apples", "intent": "A size" });
    ("set_parameter", input)
}

/// Everything the model reads in the newest message.
fn read(request: &ChatRequest) -> String {
    let parts = request.messages.last().unwrap().parts.iter();
    let texts = parts.filter_map(|part| match part {
        Part::Text(text) => Some(text.as_str()),
        Part::ToolResult(result) => Some(result.content.as_str()),
        _ => None,
    });
    texts.collect::<Vec<_>>().join("\n")
}

/// A build of a plate with a base and a rib, whose base is there.
struct Build {
    chat: Conversation,
    app: App,
    turn: u64,
    request: ChatRequest,
}

impl Build {
    fn new() -> Self {
        let mut chat = Conversation::starting_at(1);
        // $1 for a million tokens.
        chat.set_price(Some(Price {
            input_usd_per_mtok: 1.0,
            output_usd_per_mtok: 1.0,
            cache_read_usd_per_mtok: 1.0,
            cache_write_usd_per_mtok: 1.0,
            long_prompt: None,
        }));
        chat.set_limits(Limits {
            tool_calls: 1,
            minutes: 5,
            tokens: 6_000_000,
            cost_usd: 5.0,
        });
        chat.set_budget(Some(Budget {
            allowed_usd: 10.0,
            used_usd: 6.0,
        }));
        let mut app = App::new();
        let check = |id: &str| json!({ "id": id, "kind": "size", "part": "plate", "axis": "Z", "min_mm": 1 });
        let plan = json!({ "summary": "A plate", "steps": ["The base", "The rib"],
                           "assertions": [check("base"), check("rib")] });
        let (turn, _) = chat.send("A plate with a rib.", vec![]).unwrap();
        let planned = calling(&[("submit_plan", plan)]);
        assert_eq!(
            chat.finish(turn, String::new(), planned, &mut app),
            Finished::Idle
        );
        let plan = chat.plans()[0].reply;
        let (turn, request) = chat.approve(plan, None, vec![]).unwrap();
        let mut build = Self {
            chat,
            app,
            turn,
            request,
        };
        assert!(build.reply(calling(&[size("base")])));
        build
    }

    /// The model's next reply; whether its turn goes on.
    fn reply(&mut self, outcome: Outcome) -> bool {
        match self
            .chat
            .finish(self.turn, String::new(), outcome, &mut self.app)
        {
            Finished::Next { id, request } => {
                (self.turn, self.request) = (id, request);
                true
            }
            Finished::Idle => false,
            other => panic!("{other:?}"),
        }
    }

    fn go_on(&mut self) -> Result<(), AgentError> {
        (self.turn, self.request) = self.chat.go_on_build(&mut self.app)?;
        Ok(())
    }

    fn state(&self) -> (PlanState, Option<Pause>) {
        let card = &self.chat.plans()[0];
        (card.state, card.pause)
    }

    /// The ids of the plan's checks that do not hold, as the card shows them.
    fn open(&self) -> Vec<&str> {
        let verdict = self.chat.plans()[0].verdict.as_ref().unwrap();
        let open = verdict.checks.iter().filter(|c| c.status != Status::Passed);
        open.map(|c| c.id.as_str()).collect()
    }
}

/// One way a build ends before its end: the replies that bring it there, and
/// what the model hears of it as it goes on.
struct Case {
    replies: Vec<Outcome>,
    limit: Option<Limit>,
    hears: &'static str,
}

fn at(limit: Limit, replies: Vec<Outcome>, hears: &'static str) -> Case {
    Case {
        replies,
        limit: Some(limit),
        hears,
    }
}

/// ACW-277, "Done when": a build that stopped at any of its limits, or since
/// it was stopped, cut off or got no reply, waits with what it made. The user
/// lets it go on with as much again, and it comes to its end.
#[test]
fn a_build_stopped_before_its_end_waits_goes_on_and_is_finished() {
    let many: Vec<(&str, Value)> = (0..12)
        .map(|n| {
            let input = json!({ "name": format!("size_{n}"), "value": "3 mm", "intent": "A size" });
            ("set_parameter", input)
        })
        .collect();
    let same = vec![size("base"); 5];
    let refused = Outcome::Failed(GatewayError::Provider {
        status: 401,
        message: "no key".into(),
    });
    let cases = [
        at(
            Limit::ToolCalls,
            vec![calling(&many)],
            "it reached its limit of 12 tool calls",
        ),
        at(
            Limit::Tokens,
            vec![using(7_000_000, Stop::ToolUse, &[size("base")])],
            "it reached its limit of 6000000 tokens",
        ),
        at(
            Limit::Cost,
            vec![using(5_500_000, Stop::ToolUse, &[size("base")])],
            "it reached its limit of 5.00 US dollars",
        ),
        at(
            Limit::Budget,
            vec![using(4_500_000, Stop::ToolUse, &[size("base")])],
            "it reached its limit of 10.00 US dollars, its provider's budget for this month",
        ),
        at(
            Limit::Time,
            vec![Outcome::Stopped(Cause::Limit(Limit::Time))],
            "it reached its limit of 5 minutes",
        ),
        at(
            Limit::Repeated,
            vec![calling(&[wrong()]); 5],
            "Do not send that call again. First say in one sentence which other way",
        ),
        at(
            Limit::Stalled,
            vec![calling(&same); 2],
            "say in one sentence which other way you take",
        ),
        Case {
            replies: vec![Outcome::Stopped(Cause::User)],
            limit: None,
            hears: "the user stopped it",
        },
        Case {
            replies: vec![using(0, Stop::MaxTokens, &[size("rib")])],
            limit: None,
            hears: "your reply was cut off at its token limit",
        },
        Case {
            replies: vec![refused],
            limit: None,
            hears: "no answer came from the model's provider",
        },
    ];
    for case in cases {
        let what = format!("{:?}, {}", case.limit, case.hears);
        let mut build = Build::new();
        let last = case.replies.len() - 1;
        for (n, reply) in case.replies.into_iter().enumerate() {
            assert_eq!(build.reply(reply), n < last, "{what}");
        }
        let (state, pause) = build.state();
        assert_eq!(state, PlanState::Review, "{what}");
        let limit = match pause {
            Some(Pause::Limit(reached)) => Some(reached.limit),
            Some(Pause::Stopped | Pause::CutOff | Pause::Failed) => None,
            other => panic!("{what}: {other:?}"),
        };
        assert_eq!(limit, case.limit, "{what}");
        // What it made is there, and the card says what is missing.
        assert_eq!(build.app.staged()[0], "base", "{what}");
        assert_eq!(build.open(), ["rib"], "{what}");
        assert_eq!(build.chat.waiting(), Some(Waiting::Review), "{what}");
        assert!(build.chat.build_paused(), "{what}");

        // The next turn has the limits of one, and the model what it needs.
        build.chat.set_budget(None);
        build.go_on().unwrap();
        assert_eq!(build.chat.spent().tool_calls, 0, "{what}");
        let heard = read(&build.request);
        for said in [
            "The user lets the build of this plan go on:\n{\"summary\":\"A plate\"",
            "What you built before is still there",
            case.hears,
            "- rib: failed",
            "1 of 2 hold.",
            "{\"parameters\":[\"base\"",
        ] {
            assert!(heard.contains(said), "{what}, {said:?}: {heard}");
        }
        assert_eq!(build.state(), (PlanState::Building, None), "{what}");
        assert!(build.reply(calling(&[size("rib")])), "{what}");
        assert!(!build.reply(calling(&[])), "{what}");
        assert_eq!(build.state(), (PlanState::Review, None), "{what}");
        assert!(build.open().is_empty(), "{what}");
        assert_eq!(build.chat.entries().last().unwrap().state, State::Done);
        build.chat.accept().unwrap();
        assert!(!build.chat.build_paused());
        assert_eq!(build.go_on(), Err(AgentError::NoReview));
    }
}

/// The model hears which call was refused, and the same mistake made again
/// stops the build again: going on gives as much as before, and no more.
#[test]
fn a_build_that_repeats_its_mistake_stops_again() {
    let mut build = Build::new();
    for n in 1..=5 {
        assert_eq!(build.reply(calling(&[wrong()])), n < 5);
    }
    build.go_on().unwrap();
    let heard = read(&build.request);
    assert!(
        heard.contains("5 refusals for the same reason. set_parameter answered: \"unexpected name"),
        "{heard}"
    );
    for n in 1..=5 {
        assert_eq!(build.reply(calling(&[wrong()])), n < 5);
    }
    assert!(build.chat.build_paused());
    assert_eq!(build.app.staged(), ["base"]);
}

/// Keeping what is there is no finished build: the model hears so, and what
/// the checks say stays on the card. Rejecting it keeps nothing.
#[test]
fn what_a_stopped_build_made_is_kept_or_rejected_as_it_is() {
    let stopped = || {
        let mut build = Build::new();
        build.reply(Outcome::Stopped(Cause::User));
        build
    };
    let mut build = stopped();
    build.chat.accept().unwrap();
    assert_eq!(
        build.state(),
        (PlanState::Accepted, Some(Pause::Stopped)),
        "the card still says that the build did not come to its end"
    );
    assert_eq!(build.open(), ["rib"]);
    let (_, request) = build.chat.send("And now?", vec![]).unwrap();
    let all = format!("{:?}", request.messages);
    assert!(
        all.contains("The plan was not built to its end, so do not call it done."),
        "{all}"
    );
    assert!(all.contains("- rib: failed"), "{all}");

    let mut build = stopped();
    build.chat.reject().unwrap();
    assert_eq!(build.state(), (PlanState::Rejected, Some(Pause::Stopped)));
    let (_, request) = build.chat.send("And now?", vec![]).unwrap();
    let all = format!("{:?}", request.messages);
    assert!(all.contains("the model is as it was before the plan"));
    assert!(!all.contains("do not call it done"), "{all}");
}

/// A window too small for the message that lets the build go on: it does not
/// start, and what is built still waits (F-307).
#[test]
fn a_build_that_cannot_go_on_still_waits() {
    let mut build = Build::new();
    build.reply(Outcome::Stopped(Cause::User));
    let before = build.chat.clone();
    build.chat.set_abilities(Abilities {
        context_tokens: Some(4_096),
        ..Abilities::default()
    });
    assert!(matches!(
        build.go_on(),
        Err(AgentError::ContextTooSmall { .. })
    ));
    assert_eq!(build.state(), (PlanState::Review, Some(Pause::Stopped)));
    assert_eq!(build.chat.entries(), before.entries());
    build.chat.set_abilities(Abilities::default());
    build.go_on().unwrap();
}

/// A build that changed nothing when it stopped is over: there is nothing to
/// keep, and the next message starts afresh.
#[test]
fn a_build_stopped_with_nothing_changed_is_over() {
    let mut build = Build::new();
    let back = json!({ "name": "base" });
    assert!(build.reply(calling(&[("delete_parameter", back)])));
    assert!(build.app.staged().is_empty());
    build.reply(Outcome::Stopped(Cause::User));
    assert_eq!(build.state(), (PlanState::Stopped, None));
    assert_eq!(build.chat.waiting(), None);
    assert_eq!(build.go_on(), Err(AgentError::NoReview));
}

/// The file of the conversation keeps why the build stopped and that it went
/// on, so the model reads the same after a restart (D-11).
#[test]
fn the_conversation_keeps_how_a_build_stopped_and_went_on() {
    let mut build = Build::new();
    for _ in 0..5 {
        build.reply(calling(&[wrong()]));
    }
    build.go_on().unwrap();
    build.reply(Outcome::Stopped(Cause::User));
    build.chat.accept().unwrap();
    let file = build.chat.unsaved_step(AT).unwrap();
    let mut opened = Conversation::restore(&file, 1).unwrap();
    opened.set_origin(acw_agent::saved::Origin::Own);
    assert_eq!(opened.plans()[0].pause, Some(Pause::Stopped));
    let card = opened.plans()[0].reply;
    assert!(opened.entries().iter().any(|e| e.goes_on == Some(card)));
    let (_, before) = build.chat.send("And now?", vec![]).unwrap();
    let (_, after) = opened.send("And now?", vec![]).unwrap();
    let texts = |request: &ChatRequest| -> Vec<String> {
        let parts = request.messages.iter().flat_map(|m| &m.parts);
        let texts = parts.filter_map(|part| match part {
            Part::Text(text) => Some(text.clone()),
            _ => None,
        });
        // The summary of the model comes from the app, not from the file.
        texts
            .filter(|t| !t.contains("summarised by the core"))
            .collect()
    };
    assert_eq!(texts(&after), texts(&before));
}

//! ACW-64 (F-902, AC-05): one command path for hand edits, AI turns,
//! scripts and MCP clients, with one undo history and one action log.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Journal, JournalEntry, ProjectState, Source, Transactions};
use acw_tools::spec::Effect;
use acw_tools::{
    Actor, CommandPath, Context, CoreExecutor, ErrorCode, Event, MemoryLog, Phase, Registry,
    Request, Sinks, Unchecked,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-17T10:00:00Z";

#[derive(Default)]
struct Log(Vec<JournalEntry>);

impl Journal for Log {
    fn append(&mut self, entries: &[JournalEntry]) -> Result<(), String> {
        self.0.extend_from_slice(entries);
        Ok(())
    }
}

/// The motor mount: a base whose thickness is a parameter, and a motor
/// axis that depends on it.
fn motor_mount() -> CommandPath {
    let mut state = ProjectState::new();
    state
        .apply(
            &ChangeSet::default()
                .set_parameter("base_t", "4 mm")
                .set_parameter("plate_h", "50 mm")
                .set_parameter("axis_h", "base_t + plate_h / 2")
                .set_part(
                    "motor_mount",
                    json!({"features": [
                        {"id": "base", "type": "extrude", "distance": "base_t", "intent": "i-1"},
                        {"id": "motor_bore", "type": "hole", "at": ["0 mm", "axis_h"]},
                        {"id": "gussets", "type": "extrude", "distance": "2 mm"}
                    ]}),
                ),
        )
        .unwrap();
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Unchecked),
        Transactions::new(state, 128),
    )
}

fn request<'a>(tool: &'a str, input: &'a Value) -> Request<'a> {
    Request {
        tool,
        input,
        confirmation: None,
        at: AT,
    }
}

fn base_input(value: &str) -> Value {
    json!({ "name": "base_t", "value": value, "intent": "The motor needs a thicker base" })
}

#[test]
fn a_hand_edit_is_one_call_committed_at_once() {
    let mut path = motor_mount();
    let (mut journal, mut log) = (Log::default(), MemoryLog::default());
    let input = base_input("7 mm");
    let envelope = path.hand(
        request("set_parameter", &input),
        "Base thickness 4 → 7 mm",
        128,
        &mut Sinks {
            journal: &mut journal,
            log: &mut log,
        },
    );
    assert!(envelope.ok, "{envelope:?}");
    // The measurements: the value, its unit, and every feature that uses
    // it or a parameter that depends on it.
    assert_eq!(envelope.measure["value_resolved"], json!(7.0));
    assert_eq!(envelope.measure["unit"], "mm");
    assert_eq!(
        envelope.measure["used_by"],
        json!(["motor_mount/base", "motor_mount/motor_bore"])
    );
    assert_eq!(envelope.affected, ["motor_mount"]);

    let tx = path.transactions();
    assert_eq!(tx.revision(), 129);
    assert_eq!(tx.state().params().source("base_t"), Some("7 mm"));
    assert_eq!(
        tx.undo_labels().collect::<Vec<_>>(),
        ["Base thickness 4 → 7 mm"]
    );
    // The intent record carries the user as author and the call's time.
    let intent = tx.state().intent("parameter.base_t").unwrap();
    assert_eq!((intent.author, intent.at.as_str()), (Author::User, AT));
    assert_eq!(journal.0.len(), 1);
    assert_eq!(journal.0[0].source, Source::Hand);
    assert!(matches!(
        &log.events[..],
        [Event::Edit {
            revision: Some(129),
            ..
        }]
    ));
}

/// AC-05: an AI turn is one undo step, and hand edits and AI calls land in
/// the same action log and undo history.
#[test]
fn an_ai_turn_and_hand_edits_share_one_log_and_history() {
    let mut path = motor_mount();
    let (mut journal, mut log) = (Log::default(), MemoryLog::default());
    let agent = Context::agent(Phase::Act);

    path.begin(&agent, 128, AT, &mut log).unwrap();
    let summary = path.call(&agent, request("get_model_summary", &json!({})), &mut log);
    assert!(summary.ok);
    assert_eq!(summary.measure["parameters"]["base_t"], "4 mm");
    let seven = base_input("7 mm");
    assert!(
        path.call(&agent, request("set_parameter", &seven), &mut log)
            .ok
    );
    let plate = json!({ "name": "plate_h", "value": "60 mm" });
    assert!(
        path.call(&agent, request("set_parameter", &plate), &mut log)
            .ok
    );
    // The turn sees its own earlier calls; the committed state does not.
    assert_eq!(
        path.transactions().view().params().source("base_t"),
        Some("7 mm")
    );
    assert_eq!(
        path.transactions().state().params().source("base_t"),
        Some("4 mm")
    );
    let revision = path
        .accept(
            &Context::user(),
            "Make the base 3 mm thicker",
            AT,
            &mut Sinks {
                journal: &mut journal,
                log: &mut log,
            },
        )
        .unwrap();
    assert_eq!(revision, Some(129));

    let five = json!({ "name": "base_t", "value": "5 mm" });
    let hand = path.hand(
        request("set_parameter", &five),
        "Base thickness 7 → 5 mm",
        129,
        &mut Sinks {
            journal: &mut journal,
            log: &mut log,
        },
    );
    assert!(hand.ok);
    assert_eq!(
        path.transactions().undo_labels().collect::<Vec<_>>(),
        ["Base thickness 7 → 5 mm", "Make the base 3 mm thicker"]
    );
    let kinds: Vec<&str> = log
        .events
        .iter()
        .map(|e| match e {
            Event::Begin { .. } => "begin",
            Event::Call { .. } => "call",
            Event::Accept { .. } => "accept",
            Event::Edit { .. } => "edit",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["begin", "call", "call", "call", "accept", "edit"]);
    let sources: Vec<Source> = journal.0.iter().map(|e| e.source).collect();
    assert_eq!(sources, [Source::AiTurn, Source::Hand]);
    // The AI's intent record names the AI.
    let intent = path
        .transactions()
        .state()
        .intent("parameter.base_t")
        .unwrap();
    assert_eq!(intent.author, Author::Ai);

    // Undo works the same for both; any caller may ask.
    let mut sinks = Sinks {
        journal: &mut journal,
        log: &mut log,
    };
    path.undo(Actor::User, 130, AT, &mut sinks).unwrap();
    path.undo(Actor::User, 131, AT, &mut sinks).unwrap();
    assert_eq!(
        path.transactions().state(),
        motor_mount().transactions().state()
    );
}

#[test]
fn hand_edits_wait_while_a_turn_is_open() {
    let mut path = motor_mount();
    let (mut journal, mut log) = (Log::default(), MemoryLog::default());
    path.begin(&Context::agent(Phase::Act), 128, AT, &mut log)
        .unwrap();
    let input = base_input("7 mm");
    let envelope = path.hand(
        request("set_parameter", &input),
        "Edit",
        128,
        &mut Sinks {
            journal: &mut journal,
            log: &mut log,
        },
    );
    let err = envelope.error.unwrap();
    assert_eq!(err.code, ErrorCode::Denied);
    assert!(err.message.contains("AI turn is open"), "{}", err.message);
    assert_eq!(err.tool.as_deref(), Some("set_parameter@1"));
    assert!(journal.0.is_empty());
    assert!(matches!(
        log.events.last(),
        Some(Event::Edit { revision: None, .. })
    ));
}

#[test]
fn a_call_that_would_break_a_parameter_stages_nothing() {
    let mut path = motor_mount();
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Act);
    path.begin(&agent, 128, AT, &mut log).unwrap();
    // A loop: base_t would use axis_h, which uses base_t.
    let looped = json!({ "name": "base_t", "value": "axis_h - 25 mm" });
    let envelope = path.call(&agent, request("set_parameter", &looped), &mut log);
    let err = envelope.error.unwrap();
    assert_eq!(
        (err.code, err.field.as_deref()),
        (ErrorCode::InvalidInput, Some("value"))
    );
    assert!(
        err.message.contains("depend on each other"),
        "{}",
        err.message
    );
    // A unit that breaks a user of the parameter.
    let angle = json!({ "name": "plate_h", "value": "30 deg" });
    let err = path
        .call(&agent, request("set_parameter", &angle), &mut log)
        .error
        .unwrap();
    assert!(err.message.contains("axis_h would fail"), "{}", err.message);
    assert_eq!(path.transactions().view(), path.transactions().state());
}

#[test]
fn step_back_drops_the_last_change_only() {
    let mut path = motor_mount();
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Act);
    path.begin(&agent, 128, AT, &mut log).unwrap();
    let seven = base_input("7 mm");
    path.call(&agent, request("set_parameter", &seven), &mut log);
    // A read-only call stages nothing, so step_back skips it.
    path.call(&agent, request("get_model_summary", &json!({})), &mut log);
    let plate = json!({ "name": "plate_h", "value": "60 mm" });
    path.call(&agent, request("set_parameter", &plate), &mut log);
    path.step_back(&agent, AT, &mut log).unwrap();
    let view = path.transactions().view();
    assert_eq!(view.params().source("plate_h"), Some("50 mm"));
    assert_eq!(view.params().source("base_t"), Some("7 mm"));
    path.step_back(&agent, AT, &mut log).unwrap();
    assert!(path.step_back(&agent, AT, &mut log).is_err());
    assert!(matches!(log.events.last(), Some(Event::StepBack { .. })));
}

#[test]
fn a_turn_belongs_to_its_caller() {
    let mut path = motor_mount();
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Act);
    let input = base_input("7 mm");
    // No turn yet.
    let err = path
        .call(&agent, request("set_parameter", &input), &mut log)
        .error
        .unwrap();
    assert_eq!(err.code, ErrorCode::Denied);
    path.begin(&agent, 128, AT, &mut log).unwrap();
    // An MCP client cannot call into the agent's turn, or open its own.
    let mcp = Context::mcp_client();
    let err = path
        .call(&mcp, request("set_parameter", &input), &mut log)
        .error
        .unwrap();
    assert!(err.message.contains("another caller"), "{}", err.message);
    assert!(path.begin(&mcp, 128, AT, &mut log).is_err());
    // The user's own edits open no workspace.
    path.reject(&agent, AT, &mut log).unwrap();
    assert!(path.begin(&Context::user(), 128, AT, &mut log).is_err());
}

#[test]
fn every_offered_tool_has_an_executor() {
    // A model building in the act phase may call each `read` and `propose`
    // tool it is offered, and the right-click menu offers the same tools
    // (AC-23). The menu leaves out a tool without an executor, so each of
    // them must be on it, but `correct_checks`: a menu has no plan whose
    // checks it could correct, and `tests/correct_checks.rs` runs it. The
    // core's refusal of a tool without one is tested with the core's
    // executor.
    let registry = Registry::new();
    let offered: Vec<String> = acw_tools::catalogue::menu_tools(&registry)
        .iter()
        .map(|tool| tool["id"].as_str().unwrap().to_string())
        .collect();
    let act = Context::agent(Phase::Act);
    let waiting: Vec<String> = registry
        .entries()
        .filter(|entry| {
            matches!(entry.spec.effect, Effect::Read | Effect::Propose)
                && acw_tools::policy::offered(entry.spec, &act)
                && !acw_tools::policy::needs_a_build(entry.spec)
                && !offered.contains(&entry.spec.id())
        })
        .map(|entry| entry.spec.id())
        .collect();
    assert!(waiting.is_empty(), "no executor: {waiting:?}");
}

#[test]
fn the_summary_and_plan_come_from_the_core() {
    let mut path = motor_mount();
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Plan);
    path.begin(&agent, 128, AT, &mut log).unwrap();
    let outline = json!({ "detail": "outline" });
    let summary = path.call(&agent, request("get_model_summary", &outline), &mut log);
    assert_eq!(summary.measure["parts"], json!([{ "part": "motor_mount" }]));
    assert_eq!(summary.measure["parameters"], json!({}));
    let missing = json!({ "part": "wing" });
    let err = path
        .call(&agent, request("get_model_summary", &missing), &mut log)
        .error
        .unwrap();
    assert_eq!(err.field.as_deref(), Some("part"));

    let plan = json!({
        "steps": ["Thicker base"],
        "assertions": [{ "id": "t", "kind": "size", "part": "motor_mount", "axis": "Z", "min_mm": 7 }]
    });
    let first = path.call(&agent, request("submit_plan", &plan), &mut log);
    let again = path.call(&agent, request("submit_plan", &plan), &mut log);
    assert_eq!(first.measure, again.measure);
    assert!(first.measure["plan"].as_str().unwrap().starts_with("plan-"));
    // The plan phase changes nothing.
    assert_eq!(path.transactions().view(), path.transactions().state());
}

/// F-215: a plan that only sets sizes may have nothing to assert. What it
/// asserts of a part that nobody has made yet would fail its stage in Verify,
/// so the plan hears of it before.
#[test]
fn a_plan_of_sizes_asserts_nothing_of_what_is_not_there() {
    let mut path = motor_mount();
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Plan);
    path.begin(&agent, 128, AT, &mut log).unwrap();
    let mut asserts = |tools: &[&str], assertions: Value| {
        let plan = json!({ "steps": ["Set the sizes"], "tools": tools, "assertions": assertions,
            "parameters": [{ "name": "deck_length", "value": "400 mm" }] });
        let done = path.call(&agent, request("submit_plan", &plan), &mut log);
        done.error.map(|err| err.message.clone())
    };
    let sizes = ["set_parameter"];
    let long =
        |part: &str| json!({ "id": part, "kind": "size", "part": part, "axis": "X", "min_mm": 1 });
    assert_eq!(asserts(&sizes, json!([])), None);
    assert_eq!(asserts(&sizes, json!([long("motor_mount")])), None);
    // Nothing stands in the project, and there is no deck.
    let apart = json!({ "id": "apart", "kind": "no_collisions" });
    let why = asserts(&sizes, json!([long("motor_mount"), long("deck"), apart])).unwrap();
    assert!(why.contains("measure yet for deck, apart:"), "{why}");
    assert!(why.contains("`assertions` may be empty here"), "{why}");
    // A plan that makes the deck may name it.
    assert_eq!(
        asserts(&["set_parameter", "create_part"], json!([long("deck")])),
        None
    );
}

/// ACW-192: a call's result does not repeat the part, so a model reads what
/// a feature was made with here, in the form `set_feature` takes it.
#[test]
fn the_summary_says_what_a_feature_was_made_with() {
    let mut path = motor_mount();
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Act);
    path.begin(&agent, 128, AT, &mut log).unwrap();
    let mut read = |input: Value| path.call(&agent, request("get_model_summary", &input), &mut log);

    let all = read(json!({ "detail": "inputs" }));
    let part = &all.measure["parts"][0];
    assert_eq!(part["features"], json!(["base", "motor_bore", "gussets"]));
    assert_eq!(part["inputs"].as_object().unwrap().len(), 3);
    let base = json!({ "type": "extrude", "distance_mm": { "expr": "base_t" } });
    assert_eq!(part["inputs"]["base"], base);

    let one = read(json!({ "part": "motor_mount", "feature": "base" }));
    assert_eq!(one.measure["parts"][0]["inputs"], json!({ "base": base }));
    let err = read(json!({ "part": "motor_mount", "feature": "lid" }))
        .error
        .unwrap();
    assert_eq!(err.field.as_deref(), Some("feature"));
    // The summary each turn starts with has none of it.
    let usual = read(json!({}));
    assert_eq!(usual.measure["parts"][0].get("inputs"), None);
}

/// A summary warns about parameters that do not resolve.
#[test]
fn the_summary_warns_about_broken_parameters() {
    let mut state = ProjectState::new();
    state
        .apply(&ChangeSet::default().set_parameter("a", "missing + 1 mm"))
        .unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Unchecked),
        Transactions::new(state, 1),
    );
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Clarify);
    path.begin(&agent, 1, AT, &mut log).unwrap();
    let summary = path.call(&agent, request("get_model_summary", &json!({})), &mut log);
    assert_eq!(summary.measure["warnings"][0]["code"], "PARAMETER_ERROR");
    assert_eq!(summary.measure["warnings"][0]["parameter"], "a");
}

/// The core's own reads, such as the summary at the start of an AI turn
/// (F-307), see the model the turn sees and stay out of the action log.
#[test]
fn the_core_reads_the_turns_model_without_a_log_entry() {
    let mut path = motor_mount();
    let mut log = MemoryLog::default();
    let features = json!({ "detail": "features" });
    let before = path.core_read("get_model_summary", &features);
    assert!(before.ok);
    assert_eq!(before.measure["parameters"]["base_t"], "4 mm");
    assert_eq!(
        before.measure["parts"][0]["features"],
        json!(["base", "motor_bore", "gussets"])
    );

    let agent = Context::agent(Phase::Act);
    path.begin(&agent, 128, AT, &mut log).unwrap();
    let input = base_input("7 mm");
    assert!(
        path.call(&agent, request("set_parameter", &input), &mut log)
            .ok
    );
    let logged = log.events.len();
    let staged = path.core_read("get_model_summary", &features);
    assert_eq!(staged.measure["parameters"]["base_t"], "7 mm");
    assert_eq!(log.events.len(), logged);
    // The user's reads still go by the committed model.
    let read = path.read(request("get_model_summary", &features), &mut log);
    assert_eq!(read.measure["parameters"]["base_t"], "4 mm");
    // A tool that changes the model is no read.
    assert!(!path.core_read("set_parameter", &input).ok);
}

/// NF-12 holds for the rest of a turn once it has read outside text, and
/// never_ai and confirm keep their meaning through the command path.
#[test]
fn outside_text_holds_for_the_rest_of_the_turn() {
    let mut path = motor_mount();
    let mut log = MemoryLog::default();
    let mut agent = Context::agent(Phase::Act);
    path.begin(&agent, 128, AT, &mut log).unwrap();
    let export = json!({ "part": "motor_mount", "format": "3mf" });
    agent.read_outside_text = true;
    let err = path
        .call(&agent, request("export", &export), &mut log)
        .error
        .unwrap();
    assert!(
        err.message.contains("waits for the user's confirmation"),
        "{}",
        err.message
    );
    // A later call that says nothing of outside text is held all the same.
    agent.read_outside_text = false;
    let err = path
        .call(&agent, request("export", &export), &mut log)
        .error
        .unwrap();
    assert!(
        err.message.contains("waits for the user's confirmation"),
        "{}",
        err.message
    );
    // With the user's click the gate lets it through to its executor, which
    // finds that this short graph does not read.
    let checked = path
        .registry()
        .check(
            &Context {
                read_outside_text: true,
                ..agent
            },
            "export",
            &export,
        )
        .unwrap();
    let click = acw_tools::Confirmation::user_clicked(&checked);
    let envelope = path.call(
        &agent,
        Request {
            tool: "export",
            input: &export,
            confirmation: Some(&click),
            at: AT,
        },
        &mut log,
    );
    assert!(
        envelope
            .error
            .unwrap()
            .message
            .contains("the feature graph does not read")
    );
}

/// Nothing reaches the saved model until the user accepts the preview.
#[test]
fn only_the_user_accepts_a_turn() {
    let mut path = motor_mount();
    let (mut journal, mut log) = (Log::default(), MemoryLog::default());
    let agent = Context::agent(Phase::Act);
    path.begin(&agent, 128, AT, &mut log).unwrap();
    let input = base_input("7 mm");
    path.call(&agent, request("set_parameter", &input), &mut log);
    let mut sinks = Sinks {
        journal: &mut journal,
        log: &mut log,
    };
    let err = path.accept(&agent, "Mine", AT, &mut sinks).unwrap_err();
    assert!(
        err.message.contains("only the user accepts"),
        "{}",
        err.message
    );
    // Another model can neither accept nor drop it, nor step it back.
    let mcp = Context::mcp_client();
    assert!(path.accept(&mcp, "Theirs", AT, &mut sinks).is_err());
    assert!(path.reject(&mcp, AT, sinks.log).is_err());
    assert!(path.step_back(&mcp, AT, sinks.log).is_err());
    assert!(path.transactions().is_staging());
    // The user accepts; the event says so.
    assert_eq!(
        path.accept(&Context::user(), "Thicker", AT, &mut sinks)
            .unwrap(),
        Some(129)
    );
    assert!(matches!(
        log.events.last(),
        Some(Event::Accept {
            by: Actor::User,
            ..
        })
    ));
}

/// The intent's time is in what the caller gets back and in the log, the
/// same as in the journal.
#[test]
fn the_envelope_and_log_carry_the_stamped_intent() {
    let mut path = motor_mount();
    let (mut journal, mut log) = (Log::default(), MemoryLog::default());
    let input = base_input("7 mm");
    let envelope = path.hand(
        request("set_parameter", &input),
        "Base",
        128,
        &mut Sinks {
            journal: &mut journal,
            log: &mut log,
        },
    );
    let stamped = &envelope.change.as_ref().unwrap()["intents"]["parameter.base_t"]["at"];
    assert_eq!(stamped, AT);
    let Event::Edit { result, .. } = &log.events[0] else {
        panic!()
    };
    assert_eq!(result["change"]["intents"]["parameter.base_t"]["at"], AT);
    let journalled = journal.0[0].change.intents["parameter.base_t"]
        .as_ref()
        .unwrap();
    assert_eq!(journalled.at, AT);
}

/// F-212: a decision is dated when the user makes it or words it anew, and
/// only the user's hand puts one there.
#[test]
fn a_decision_is_the_users_and_carries_the_time_of_their_click() {
    let mut path = motor_mount();
    let (mut journal, mut log) = (Log::default(), MemoryLog::default());
    let mut sinks = Sinks {
        journal: &mut journal,
        log: &mut log,
    };
    let first = json!({ "decisions": [{ "decision": "Always M3 in heat inserts" }] });
    let envelope = path.hand(
        request("set_decisions", &first),
        "Remember",
        128,
        &mut sinks,
    );
    assert!(envelope.ok, "{:?}", envelope.error);
    assert_eq!(envelope.change.unwrap()["decisions"][0]["made"], AT);
    let later = "2026-12-26T12:00:00Z";
    let more = json!({ "decisions": [
        { "decision": "Always M3 in heat inserts" }, { "decision": "PLA only" }
    ]});
    let request_later = Request {
        at: later,
        ..request("set_decisions", &more)
    };
    assert!(path.hand(request_later, "More", 129, &mut sinks).ok);
    let kept = path.transactions().state().decisions();
    let made: Vec<&str> = kept.iter().map(|d| d.made.as_str()).collect();
    assert_eq!(made, [AT, later]);
    // One undo step each.
    path.undo(Actor::User, 130, AT, &mut sinks).unwrap();
    assert_eq!(path.transactions().state().decisions().len(), 1);
    // No model writes one, in any phase; it can offer one.
    for phase in [Phase::Clarify, Phase::Plan, Phase::Act] {
        let ctx = Context::agent(phase);
        path.begin(&ctx, 131, AT, sinks.log).unwrap();
        let envelope = path.call(&ctx, request("set_decisions", &more), sinks.log);
        assert_eq!(envelope.error.unwrap().code, ErrorCode::Denied, "{phase:?}");
        path.reject(&ctx, AT, sinks.log).unwrap();
    }
}

#[test]
fn a_bad_parameter_name_is_named_as_the_name() {
    let mut path = motor_mount();
    let input = json!({ "name": "mm", "value": "3 mm" });
    let envelope = path.hand(
        request("set_parameter", &input),
        "Bad",
        128,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    );
    assert_eq!(envelope.error.unwrap().field.as_deref(), Some("name"));
}

/// Only quantity fields are read for parameter names: an operation or an
/// entity id with a parameter's name is not a use of it.
#[test]
fn used_by_reads_only_quantities() {
    let mut state = ProjectState::new();
    state
        .apply(&ChangeSet::default().set_parameter("cut", "2 mm").set_part(
            "p",
            json!({"features": [
                {"id": "pocket", "type": "extrude", "operation": "cut", "distance": "3 mm"},
                {"id": "holes", "type": "hole", "points": [{"id": "cut", "at": ["0 mm", "0 mm"]}]},
                {"id": "sk", "type": "sketch", "entities": [
                    {"id": "l", "line": {"from": ["cut", "0 mm"], "to": ["1 mm", "1 mm"]}}
                ]}
            ]}),
        ))
        .unwrap();
    let names = std::collections::BTreeSet::from(["cut".to_string()]);
    assert_eq!(
        acw_tools::core_executor::features_using(&state, &names),
        ["p/sk"]
    );
}

#[test]
fn a_summary_of_names_says_they_are_not_there_yet() {
    let mut path = motor_mount();
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Plan);
    path.begin(&agent, 128, AT, &mut log).unwrap();
    let names = json!({ "detail": "names" });
    let summary = path.call(&agent, request("get_model_summary", &names), &mut log);
    let codes: Vec<&str> = summary.measure["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|w| w["code"].as_str())
        .collect();
    // The mount's project has no default target either (F-800).
    assert_eq!(codes, ["NO_TARGET", "FACE_NAMES_UNAVAILABLE"]);
}

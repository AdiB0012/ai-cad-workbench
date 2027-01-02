//! ACW-34 (F-201, F-902, NF-04): the registry gates, checks and dispatches
//! every call the same way, whoever makes it.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::time::Instant;

use acw_core::ProjectState;
use acw_tools::spec::Effect;
use acw_tools::tools::{HoleKind, SetParameterInput};
use acw_tools::types::Value as Quantity;
use acw_tools::{
    Actor, Call, Context, ErrorCode, Executor, Fix, FixAction, Outcome, Phase, Registry, ToolError,
    Warning,
};
use serde_json::{Value, json};

/// A fix with this label.
fn remove(label: &str) -> Fix {
    Fix {
        label: label.into(),
        action: FixAction::Remove {
            features: Vec::new(),
        },
        change: None,
        result: None,
        calls: Vec::new(),
    }
}

/// Records the calls it gets and answers with a fixed outcome.
#[derive(Default)]
struct Recorder {
    calls: RefCell<Vec<Call>>,
}

impl Executor for Recorder {
    fn run(
        &self,
        call: &Call,
        _ctx: &Context,
        _model: &ProjectState,
    ) -> Result<Outcome, ToolError> {
        self.calls.borrow_mut().push(call.clone());
        let mut outcome =
            Outcome::measured(&json!({ "value_resolved": 3.0, "unit": "mm", "used_by": [] }));
        outcome.affected = vec!["rear".into(), "chassis".into(), "rear".into()];
        outcome
            .warnings
            .push(Warning::new("FIT_UNCALIBRATED").in_part("chassis"));
        Ok(outcome)
    }
}

struct Failing;

impl Executor for Failing {
    fn run(
        &self,
        _call: &Call,
        _ctx: &Context,
        _model: &ProjectState,
    ) -> Result<Outcome, ToolError> {
        Err(ToolError::new(ErrorCode::KernelFailed, "fillet failed")
            .in_part("chassis")
            .at_feature("edge_round")
            .with_fix(remove("Smaller radius"))
            .with_fix(remove("Move the fillet last"))
            .with_fix(remove("Remove the fillet"))
            .with_fix(remove("A fourth fix")))
    }
}

fn extrude() -> Value {
    json!({
        "part": "chassis", "id": "rail", "intent": "Servo rail, right side",
        "profile": "rail_sketch", "distance_mm": 6, "operation": "add"
    })
}

fn error_of(result: Result<acw_tools::Checked, ToolError>) -> ToolError {
    result.err().unwrap()
}

#[test]
fn a_valid_call_reaches_the_executor_typed() {
    let registry = Registry::new();
    let recorder = Recorder::default();
    let input = json!({ "name": "floor_t", "value": "3 mm" });
    let envelope = registry.call(
        &Context::user(),
        "set_parameter",
        &input,
        None,
        &recorder,
        &ProjectState::new(),
    );
    assert!(envelope.ok, "{envelope:?}");
    let calls = recorder.calls.borrow();
    let Call::SetParameter(SetParameterInput { name, value, .. }) = &calls[0] else {
        panic!("{calls:?}");
    };
    assert_eq!((name.as_str(), value.as_str()), ("floor_t", "3 mm"));
    // Affected parts come sorted and once each (NF-09).
    assert_eq!(envelope.affected, ["chassis", "rear"]);
    let text = serde_json::to_value(&envelope).unwrap();
    assert_eq!(
        text,
        json!({
            "ok": true,
            "change": null,
            "measure": { "value_resolved": 3.0, "unit": "mm", "used_by": [] },
            "warnings": [{ "code": "FIT_UNCALIBRATED", "part": "chassis" }],
            "affected": ["chassis", "rear"]
        })
    );
}

#[test]
fn an_invalid_input_never_reaches_the_executor() {
    let registry = Registry::new();
    let recorder = Recorder::default();
    let mut input = extrude();
    input["distance_mm"] = json!(0);
    let envelope = registry.call(
        &Context::user(),
        "add_extrude",
        &input,
        None,
        &recorder,
        &ProjectState::new(),
    );
    assert!(!envelope.ok);
    assert!(recorder.calls.borrow().is_empty());
    let err = envelope.error.unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    // It names where: the tool, the part, the feature and the field.
    assert_eq!(err.tool.as_deref(), Some("add_extrude@1"));
    assert_eq!(err.part.as_deref(), Some("chassis"));
    assert_eq!(err.feature.as_deref(), Some("rail"));
    assert_eq!(err.field.as_deref(), Some("distance_mm"));
    assert!(err.message.contains("must be above 0"), "{}", err.message);
    assert_eq!(envelope.affected, ["chassis"]);
}

#[test]
fn a_missing_field_is_named() {
    let registry = Registry::new();
    let err = error_of(registry.check(
        &Context::user(),
        "add_hole",
        &json!({ "part": "c", "id": "h" }),
    ));
    assert_eq!(err.field.as_deref(), Some("intent"));
    assert!(err.message.contains("missing field `intent`"));

    let input = json!({
        "part": "c", "id": "h", "intent": "M3 inserts for the tray",
        "on": { "face": "rail.end" }, "at": [{ "id": "a" }],
        "kind": "heat_insert", "size": "M3"
    });
    let err = error_of(registry.check(&Context::user(), "add_hole", &input));
    assert_eq!(err.field.as_deref(), Some("at[0].at_mm"));
}

#[test]
fn nested_fields_are_named_by_their_path() {
    let registry = Registry::new();
    let input = json!({
        "part": "chassis", "id": "inserts", "intent": "M3 inserts for the tray",
        "on": { "face": "rail.end" },
        "at": [{ "id": "a", "at_mm": [1, 2] }, { "id": "b", "at_mm": [1, { "expr": "" }] }],
        "kind": "heat_insert", "size": "M3"
    });
    let err = error_of(registry.check(&Context::user(), "add_hole", &input));
    assert_eq!(err.field.as_deref(), Some("at[1].at_mm[1]"));
    assert!(err.message.contains("empty"), "{}", err.message);

    let mut input = input.clone();
    input["kind"] = json!("clearance");
    input["at"] = json!([{ "id": "a", "at_mm": [1, 2] }]);
    input["depth_mm"] = json!({ "expr": "d", "extra": 1 });
    let err = error_of(registry.check(&Context::user(), "add_hole", &input));
    assert_eq!(err.field.as_deref(), Some("depth_mm"));
    input["depth_mm"] = json!(-2);
    let err = error_of(registry.check(&Context::user(), "add_hole", &input));
    assert!(err.message.contains("must be above 0"), "{}", err.message);

    let mut input = extrude();
    input["distance_mm"] = json!({ "expr": "h", "unit": "mm" });
    let err = error_of(registry.check(&Context::user(), "add_extrude", &input));
    assert_eq!(err.field.as_deref(), Some("distance_mm"));
    assert!(
        err.message.contains("unknown field `unit`"),
        "{}",
        err.message
    );
}

#[test]
fn null_is_refused_with_its_path() {
    let registry = Registry::new();
    let mut input = extrude();
    input["body"] = Value::Null;
    let err = error_of(registry.check(&Context::user(), "add_extrude", &input));
    assert_eq!(err.field.as_deref(), Some("body"));
    assert!(err.message.contains("leave the field out"));
}

#[test]
fn a_fit_critical_number_from_the_model_is_refused() {
    let registry = Registry::new();
    let input = json!({
        "part": "chassis", "id": "inserts", "intent": "M3 inserts for the tray",
        "on": { "face": "rail.end" }, "at": [{ "id": "a", "at_mm": [1, 2] }],
        "kind": "heat_insert", "size": "M3", "diameter_mm": 4.0
    });
    let err = error_of(registry.check(&Context::agent(Phase::Act), "add_hole", &input));
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.field.as_deref(), Some("diameter_mm"));
    assert!(err.message.contains("fit table"), "{}", err.message);

    let mut no_depth = input.clone();
    no_depth.as_object_mut().unwrap().remove("diameter_mm");
    no_depth["depth_mm"] = json!(6);
    let err = error_of(registry.check(&Context::agent(Phase::Act), "add_hole", &no_depth));
    assert_eq!(err.field.as_deref(), Some("depth_mm"));

    let mut twice = input.clone();
    twice.as_object_mut().unwrap().remove("diameter_mm");
    twice["at"] = json!([{ "id": "a", "at_mm": [1, 2] }, { "id": "a", "at_mm": [3, 4] }]);
    let err = error_of(registry.check(&Context::agent(Phase::Act), "add_hole", &twice));
    assert_eq!(err.field.as_deref(), Some("at[1].id"));
    assert!(HoleKind::HeatInsert.depth_from_table());
}

#[test]
fn tools_are_found_by_name_or_name_and_version() {
    let registry = Registry::new();
    assert_eq!(registry.find("add_hole").unwrap().spec.id(), "add_hole@1");
    assert_eq!(registry.find("add_hole@1").unwrap().spec.id(), "add_hole@1");
    assert!(registry.find("add_hole@2").is_none());
    assert!(registry.find("add_hole@x").is_none());
    assert!(registry.find("drill").is_none());
    let err = error_of(registry.check(&Context::user(), "drill", &json!({})));
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert!(err.message.contains("no tool \"drill\""));
}

#[test]
fn plan_and_clarify_offer_only_what_leaves_the_model_as_it_is() {
    let registry = Registry::new();
    let ids =
        |ctx: &Context| -> Vec<String> { registry.offered(ctx).iter().map(|s| s.id()).collect() };
    // Appendix A, 2.3: Clarify offers the read tools, ask_questions,
    // submit_plan and the two proposals among them, and the exports,
    // which write a file of a part as it is (F-509, F-702). Plan follows
    // the answers and asks no more (F-203).
    let early = [
        "ask_questions@1",
        "check_balance@1",
        "check_collisions@1",
        "check_printability@1",
        "explain_value@1",
        "export@1",
        "export_slicer_3mf@1",
        "find_components@1",
        "find_faces@1",
        "find_ready_parts@1",
        "get_fit@1",
        "get_model_summary@1",
        "get_shopping_list@1",
        "mass_properties@1",
        "measure@1",
        "open_in_slicer@1",
        "propose_decision@1",
        "propose_project_plan@1",
        "score_orientations@1",
        "submit_plan@1",
        "suggest_joints@1",
        "suggest_material@1",
    ];
    assert_eq!(ids(&Context::agent(Phase::Clarify)), early);
    assert_eq!(ids(&Context::agent(Phase::Plan)), early[1..]);
    // None of them can change the model: the registry drops a change from
    // a tool that does not propose one.
    for phase in [Phase::Clarify, Phase::Plan] {
        for spec in registry.offered(&Context::agent(phase)) {
            assert_ne!(spec.effect, Effect::Propose, "{}", spec.id());
        }
    }
    // Act adds the propose tools, and builds the approved plan
    // without asking or planning again (F-204); it alone corrects a check of
    // that plan. So it has every other tool but
    // measure_cut, record_print, report_failure, report_fit, accept_warning,
    // print_with_supports,
    // set_project_plan, set_decisions, set_clearance, nudge_part, set_cable, set_prices,
    // set_export_resolution, export_shopping_list, start_layout, trace_line, the
    // five that bring files in, the four of the build plates, the two of a test piece,
    // the four of versions and variants and start_print, which no model sees
    // (never_ai, F-109, F-903, F-907, F-904, F-900, F-901, F-212, F-112, F-406,
    // F-409, F-702, F-706, F-413, F-700, F-701, F-511, F-513, F-114, F-810).
    let all = registry.entries().count();
    assert_eq!(all, 105);
    let act = ids(&Context::agent(Phase::Act));
    assert_eq!(act.len(), all - 35);
    assert!(act.contains(&"set_scale@1".to_string()));
    assert!(act.contains(&"correct_checks@1".to_string()));
    assert!(!act.contains(&"ask_questions@1".to_string()));
    assert!(!act.contains(&"submit_plan@1".to_string()));
    assert!(!act.contains(&"propose_project_plan@1".to_string()));
    assert!(!act.contains(&"set_project_plan@1".to_string()));
    assert!(!act.contains(&"propose_decision@1".to_string()));
    assert!(!act.contains(&"set_decisions@1".to_string()));
    assert!(!act.contains(&"measure_cut@1".to_string()));
    assert!(!act.contains(&"record_print@1".to_string()));
    assert!(!act.contains(&"report_failure@1".to_string()));
    assert!(!act.contains(&"report_fit@1".to_string()));
    assert!(!act.contains(&"accept_warning@1".to_string()));
    assert!(!act.contains(&"print_with_supports@1".to_string()));
    assert!(!act.contains(&"set_clearance@1".to_string()));
    assert!(!act.contains(&"nudge_part@1".to_string()));
    assert!(!act.contains(&"set_cable@1".to_string()));
    assert!(!act.contains(&"set_prices@1".to_string()));
    assert!(!act.contains(&"set_export_resolution@1".to_string()));
    assert!(!act.contains(&"export_shopping_list@1".to_string()));
    for tool in [
        "trace_line",
        "keep_reference",
        "add_import",
        "add_drawing",
        "set_blueprint",
        "start_layout",
        "arrange_plates",
        "change_plates",
        "record_plate",
        "export_plate",
        "record_test_piece",
        "export_test_piece",
        "open_version",
        "start_variant",
        "open_variant",
        "change_variant",
        "start_print",
    ] {
        assert!(!act.contains(&format!("{tool}@1")), "{tool}");
    }
    let err = error_of(registry.check(&Context::agent(Phase::Plan), "add_extrude", &extrude()));
    assert_eq!(err.code, ErrorCode::Denied);
    assert_eq!(err.tool.as_deref(), Some("add_extrude@1"));

    // An agent without a phase fails closed, with the read tools alone; an
    // MCP client has no phases and gets the full list but the `never_ai` ones and
    // `correct_checks`, which needs a plan under way, its changes staged like
    // the agent's (F-902).
    let no_phase = Context {
        actor: Actor::Agent,
        phase: None,
        read_outside_text: false,
    };
    let read: Vec<&str> = early
        .into_iter()
        .filter(|id| !id.contains("export") && !id.contains("slicer"))
        .collect();
    assert_eq!(ids(&no_phase), read);
    assert_eq!(ids(&Context::mcp_client()).len(), all - 31);
}

/// A change from a tool that does not propose is dropped, and measurements
/// of the wrong shape are dropped too, each with a warning.
#[test]
fn an_outcome_is_held_to_its_tool() {
    struct Sloppy;
    impl Executor for Sloppy {
        fn run(
            &self,
            _call: &Call,
            _ctx: &Context,
            _model: &ProjectState,
        ) -> Result<Outcome, ToolError> {
            let mut outcome = Outcome::measured(&json!({ "parts": "none" }));
            outcome.change = Some(json!({ "ops": [] }));
            Ok(outcome)
        }
    }
    let registry = Registry::new();
    let envelope = registry.call(
        &Context::user(),
        "get_model_summary",
        &json!({}),
        None,
        &Sloppy,
        &ProjectState::new(),
    );
    assert!(envelope.ok);
    assert_eq!(envelope.change, None);
    assert!(envelope.measure.is_empty());
    let codes: Vec<&str> = envelope.warnings.iter().map(|w| w.code.as_str()).collect();
    assert_eq!(codes, ["CHANGE_DROPPED", "MEASURE_INVALID"]);

    // The conformance check executor tests use.
    let wrong_code = registry.call(
        &Context::user(),
        "get_model_summary",
        &json!({}),
        None,
        &Failing,
        &ProjectState::new(),
    );
    let err = registry
        .conforms("get_model_summary", &wrong_code)
        .unwrap_err();
    assert!(err.contains("KERNEL_FAILED"), "{err}");
    let fine = registry.call(
        &Context::user(),
        "add_extrude",
        &extrude(),
        None,
        &Failing,
        &ProjectState::new(),
    );
    assert_eq!(registry.conforms("add_extrude", &fine), Ok(()));
}

#[test]
fn dispatch_asks_the_gate_again_and_keeps_the_actor() {
    let registry = Registry::new();
    let recorder = Recorder::default();
    let checked = registry
        .check(&Context::agent(Phase::Act), "add_extrude", &extrude())
        .unwrap();
    // A plan-phase dispatch of an act-phase check is refused.
    let later = registry.dispatch(
        &checked,
        &Context::agent(Phase::Plan),
        None,
        &recorder,
        &ProjectState::new(),
    );
    assert_eq!(later.error.unwrap().code, ErrorCode::Denied);
    // Another actor cannot run it.
    let other = registry.dispatch(
        &checked,
        &Context::user(),
        None,
        &recorder,
        &ProjectState::new(),
    );
    assert_eq!(other.error.unwrap().code, ErrorCode::Denied);
    assert!(recorder.calls.borrow().is_empty());
}

#[test]
fn every_actor_goes_through_the_same_checks() {
    let registry = Registry::new();
    let mut input = extrude();
    input["distance_mm"] = json!(-1);
    for actor in [Actor::User, Actor::Agent, Actor::Script, Actor::McpClient] {
        let ctx = Context {
            actor,
            phase: Some(Phase::Act),
            read_outside_text: false,
        };
        let err = error_of(registry.check(&ctx, "add_extrude", &input));
        assert_eq!(err.code, ErrorCode::InvalidInput, "{actor:?}");
    }
}

#[test]
fn an_executor_error_names_the_tool_and_keeps_three_fixes() {
    let registry = Registry::new();
    let envelope = registry.call(
        &Context::user(),
        "add_extrude",
        &extrude(),
        None,
        &Failing,
        &ProjectState::new(),
    );
    assert!(!envelope.ok);
    let err = envelope.error.unwrap();
    assert_eq!(err.tool.as_deref(), Some("add_extrude@1"));
    assert_eq!(err.fixes.len(), 3);
    assert_eq!(err.fixes[0].label, "Smaller radius");
    assert_eq!(
        err.to_string(),
        "KERNEL_FAILED at add_extrude@1 / chassis / edge_round: fillet failed"
    );
}

#[test]
fn the_checked_input_is_stored_in_a_stable_form() {
    let registry = Registry::new();
    let mut input = extrude();
    input["distance_mm"] = json!({ "expr": "rail_h" });
    let checked = registry
        .check(&Context::user(), "add_extrude", &input)
        .unwrap();
    let Call::AddExtrude(typed) = checked.call() else {
        panic!();
    };
    let acw_tools::tools::Depth::Length(distance) = &typed.distance_mm else {
        panic!();
    };
    assert_eq!(distance.0, Quantity::Expr("rail_h".into()));
}

/// The action log stores the checked input (`Call::input`); every tool's
/// example and the inputs with special forms read back to the same call.
#[test]
fn every_checked_input_reads_back_the_same() {
    let registry = Registry::new();
    let mut inputs: Vec<(String, Value)> = registry
        .entries()
        .map(|entry| (entry.spec.id(), entry.example().input))
        .collect();
    let hole = |extra: Value| {
        let mut input = json!({
            "part": "chassis", "id": "h", "intent": "Clearance holes for M3",
            "on": { "face": "rail.end", "expect": "all" },
            "at": [{ "id": "a", "at_mm": [-0.0, { "expr": "w / 2" }] }],
            "kind": "clearance", "size": "M3"
        });
        for (k, v) in extra.as_object().unwrap() {
            input[k] = v.clone();
        }
        ("add_hole@1".to_string(), input)
    };
    inputs.push(hole(json!({ "depth_mm": "through" })));
    inputs.push(hole(json!({ "depth_mm": 4.5 })));
    inputs.push(hole(json!({ "depth_mm": { "expr": "t" } })));
    inputs.push(hole(json!({ "at": { "sketch": "hole_points" } })));
    for (tool, input) in inputs {
        // Only a build under way has a plan whose checks to correct.
        let ctx = match tool.as_str() {
            "correct_checks@1" => Context::agent(Phase::Act),
            _ => Context::user(),
        };
        let first = registry.check(&ctx, &tool, &input).unwrap();
        let stored = first.call().input();
        let again = registry.check(&ctx, &tool, &stored);
        assert!(again.is_ok(), "{tool}: {stored} -> {again:?}");
        assert_eq!(again.unwrap().call(), first.call(), "{tool}");
    }
}

/// NF-04: tool-call overhead without geometry work is under 50 ms.
#[test]
fn call_overhead_is_far_below_50_ms() {
    let registry = Registry::new();
    let executor = Recorder::default();
    let input = json!({
        "part": "chassis", "id": "inserts", "intent": "M3 inserts for the tray",
        "on": { "face": "rail.end" },
        "at": [{ "id": "a", "at_mm": [1, 2] }, { "id": "b", "at_mm": [3, { "expr": "w / 2" }] }],
        "kind": "heat_insert", "size": "M3"
    });
    let ctx = Context::agent(Phase::Act);
    let runs = 2_000;
    let start = Instant::now();
    for _ in 0..runs {
        let envelope = registry.call(
            &ctx,
            "add_hole",
            &input,
            None,
            &executor,
            &ProjectState::new(),
        );
        assert!(envelope.ok);
    }
    let per_call = start.elapsed() / runs;
    println!("NF-04: registry overhead per call: {per_call:?}");
    assert!(per_call.as_millis() < 50, "{per_call:?}");
}

/// Inside sketch entities, axes and references, the field is the path to
/// the value at fault.
#[test]
fn nested_references_and_entities_name_their_field() {
    let registry = Registry::new();
    let sketch = |entity: Value| json!({"part": "c", "id": "s", "intent": "A test sketch", "on": {"plane": "XY"}, "entities": [entity]});
    let revolve = |axis: Value| json!({"part": "h", "id": "b", "intent": "Hub body", "profile": "p", "axis": axis, "operation": "new"});
    let cases = [
        (
            "add_sketch",
            sketch(json!({"id": "a", "line": {"from_mm": [0, 0], "to_mm": [1]}})),
            "entities[0].line.to_mm",
        ),
        (
            "add_sketch",
            sketch(json!({"id": "A", "point": {"at_mm": [0, 0]}})),
            "entities[0].id",
        ),
        (
            "add_sketch",
            sketch(json!({"id": "a", "circle": {"centre_mm": [0, 0], "d_mm": 0}})),
            "entities[0].circle.d_mm",
        ),
        (
            "add_sketch",
            sketch(json!({"id": "a", "point": {}})),
            "entities[0].point.at_mm",
        ),
        ("add_sketch", sketch(json!({"id": "a"})), "entities[0]"),
        (
            "add_revolve",
            revolve(json!({"axis": "X", "reverse": "yes"})),
            "axis.reverse",
        ),
        (
            "add_revolve",
            revolve(json!({"edge": ["a.b", "a.b"]})),
            "axis.edge",
        ),
        (
            "measure",
            json!({"part": "c", "what": "distance", "refs": [{"face": "a b"}, {"face": "a.c"}]}),
            "refs[0].face",
        ),
    ];
    for (tool, input, field) in cases {
        let err = registry.check(&Context::user(), tool, &input).unwrap_err();
        assert_eq!(
            err.field.as_deref(),
            Some(field),
            "{tool}: {input} -> {err}"
        );
    }
}

/// A whole number writes back as an integer, so a count stays one in the
/// action log (Appendix B).
#[test]
fn whole_numbers_write_back_as_integers() {
    let registry = Registry::new();
    let input = json!({"part": "c", "id": "v", "intent": "Vents in a row", "features": ["vent"],
                       "linear": {"direction": {"axis": "X"}, "count": 4, "spacing_mm": 12.5}});
    let checked = registry
        .check(&Context::user(), "add_pattern", &input)
        .unwrap();
    let stored = checked.call().input();
    assert_eq!(stored["linear"]["count"], json!(4));
    assert!(stored["linear"]["count"].is_u64());
    assert_eq!(stored["linear"]["spacing_mm"], json!(12.5));
    // Counts have no upper bound but the schema's: whole and 1 or more.
    let mut big = input.clone();
    big["linear"]["count"] = json!(4_294_967_296_u64);
    assert!(
        registry
            .check(&Context::user(), "add_pattern", &big)
            .is_ok()
    );
}

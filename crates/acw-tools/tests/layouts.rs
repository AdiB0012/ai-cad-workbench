//! ACW-126 (F-413): a project starts from a layout, and the layout's rules
//! hold through what the user and the assistant change, on the command path.
//! Nothing here needs the geometry worker: a layout brings no part.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, ProjectState, Transactions};
use acw_print::Catalog;
use acw_tools::layouts::{self, layouts};
use acw_tools::registry::Tool;
use acw_tools::tools::add_ready_part::Language;
use acw_tools::tools::start_layout::StartLayout;
use acw_tools::{
    Actor, CommandPath, Confirmation, Context, CoreExecutor, Envelope, ErrorCode, Geometry,
    MemoryLog, Phase, Registry, Request, Sinks, ToolError, Warning,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-28T10:00:00Z";
const RC_CAR: &str = "rc_car";

/// No part has a feature here, so nothing is rebuilt.
struct NoWorker;

impl Geometry for NoWorker {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        Ok(json!({ "part": request["part"], "bodies": {}, "features": [], "references": [] }))
    }

    fn query(&mut self, _: &Value) -> Result<Value, ToolError> {
        panic!("nothing to measure");
    }
}

/// An empty project that is made for what a new one is made for.
fn empty() -> ProjectState {
    let catalog = Catalog::builtin().unwrap();
    let selection = catalog.default_selection("bambu-lab-p1s").unwrap();
    let target = serde_json::to_value(catalog.resolve(&selection).unwrap()).unwrap();
    let mut state = ProjectState::new();
    let change = ChangeSet::default().set_target("pla", target);
    state
        .apply(&change.set_default_target(Some("pla")))
        .unwrap();
    state
}

struct Bench {
    path: CommandPath,
}

impl Bench {
    fn new(state: ProjectState) -> Self {
        Self {
            path: CommandPath::new(
                Registry::new(),
                Box::new(CoreExecutor),
                Box::new(NoWorker),
                Transactions::new(state, 1),
            ),
        }
    }

    /// A project that started from the 1:10 RC car.
    fn started() -> Self {
        let mut bench = Self::new(empty());
        bench.done("start_layout", json!({ "layout": RC_CAR }));
        bench
    }

    fn hand(&mut self, tool: &str, input: Value) -> Envelope {
        let based_on = self.path.transactions().revision();
        // The user's own edit comes with their click.
        let checked = self.path.registry().check(&Context::user(), tool, &input);
        let click = checked.map(|checked| Confirmation::user_clicked(&checked));
        let request = Request {
            tool,
            input: &input,
            confirmation: click.as_ref().ok(),
            at: AT,
        };
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        };
        let envelope = self.path.hand(request, tool, based_on, &mut sinks);
        self.path.registry().conforms(tool, &envelope).unwrap();
        envelope
    }

    fn done(&mut self, tool: &str, input: Value) -> Envelope {
        let envelope = self.hand(tool, input);
        assert!(envelope.ok, "{tool}: {:?}", envelope.error);
        envelope
    }

    fn refused(&mut self, tool: &str, input: Value) -> ToolError {
        let envelope = self.hand(tool, input);
        assert!(!envelope.ok, "{tool} went through");
        envelope.error.unwrap()
    }

    /// A call of the assistant in a turn of its own that is open.
    fn asks(&mut self, tool: &str, input: &Value, clicked: bool) -> Envelope {
        let agent = Context::agent(Phase::Act);
        let checked = self.path.registry().check(&agent, tool, input).unwrap();
        let click = Confirmation::user_clicked(&checked);
        let request = Request {
            tool,
            input,
            confirmation: clicked.then_some(&click),
            at: AT,
        };
        self.path.call(&agent, request, &mut MemoryLog::default())
    }

    fn begin(&mut self) {
        let agent = Context::agent(Phase::Act);
        let revision = self.path.transactions().revision();
        self.path
            .begin(&agent, revision, AT, &mut MemoryLog::default())
            .unwrap();
    }

    fn state(&self) -> &ProjectState {
        self.path.transactions().state()
    }

    /// The rules that do not hold, each with what is wrong.
    fn broken(&self) -> Vec<String> {
        let state = self.state();
        let misses = state.layout().misses(state);
        misses
            .iter()
            .map(|(rule, miss)| format!("{}: {miss}", rule.id))
            .collect()
    }

    fn mm(&self, parameter: &str) -> f64 {
        let values = self.state().params().evaluate();
        values.values[parameter].value
    }
}

fn rules_of(warnings: &[Warning]) -> Vec<&str> {
    warnings
        .iter()
        .filter(|warning| warning.code == "LAYOUT_RULE")
        .filter_map(|warning| warning.reference.as_deref())
        .collect()
}

/// F-413, "a test checks each layout file and rebuilds it": a project starts
/// from every one in both languages, with its texts filled in and within what
/// the files of a project hold.
#[test]
fn a_project_starts_from_every_layout() {
    assert!(!layouts().is_empty());
    for file in layouts() {
        for language in ["en", "de"] {
            let mut bench = Bench::new(empty());
            let input = json!({ "layout": file.id, "language": language });
            let made = bench.done("start_layout", input);
            let state = bench.state();
            assert_eq!(bench.broken(), Vec::<String>::new());
            assert!(state.params().evaluate().errors.is_empty());
            assert_eq!(state.scale(), 1.0 / file.one_to);
            for (name, interface) in state.interfaces() {
                let values = state.params().evaluate();
                interface.resolve(name, state, &values).unwrap();
            }
            // Every size says why, and names where it was published.
            for size in &file.parameters {
                let text = &state
                    .intent(&format!("parameter.{}", size.id))
                    .unwrap()
                    .text;
                assert!(!text.contains(['{', '}']), "{text}");
                for key in &size.cite {
                    assert!(text.contains(&file.sources[key].title), "{text}");
                }
            }
            let plan = state.plan();
            assert_eq!(made.measure["open_question_count"], plan.questions.len());
            assert!(plan.items.iter().all(|item| item.name.is_some()));
            for question in &plan.questions {
                assert!(question.answer.is_none());
                for text in [&question.question, &question.proposal] {
                    assert!(!text.contains(['{', '}']), "{text}");
                }
            }
            // Nothing is built yet, and one undo takes all of it out again.
            assert_eq!(state.part_ids().count(), 0);
            let mut sinks = Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            };
            let revision = bench.path.transactions().revision();
            bench
                .path
                .undo(Actor::User, revision, AT, &mut sinks)
                .unwrap();
            assert_eq!(bench.state(), &empty());
        }
    }
}

/// What the registry shows as the tool's answer is what it gives.
#[test]
fn the_rc_car_brings_what_its_example_says() {
    let mut bench = Bench::new(empty());
    let made = bench.done(
        "start_layout",
        json!({ "layout": RC_CAR, "language": "en" }),
    );
    assert_eq!(Value::Object(made.measure), StartLayout::example().measure);
    // The limits of a 1:10 track car (EFRA, 2026).
    assert!((bench.mm("wheelbase") - 270.0).abs() < 1e-3);
    assert!((bench.mm("car_width") - 190.0).abs() < 1e-3);
    // The spur gear hangs no lower than the plate, and one tooth more would.
    let below = |teeth: f64| bench.mm("tyre_d") / 2.0 - (teeth + 2.0) * 25.4 / 96.0;
    assert!(below(98.0) >= 5.0 && below(99.0) < 5.0);
}

/// F-413, "changing the wheelbase keeps every rule of the layout".
#[test]
fn another_wheelbase_keeps_every_rule() {
    let mut bench = Bench::started();
    for wheelbase in [240, 255, 260, 290, 320] {
        let value = format!("{wheelbase} mm");
        let set = bench.done(
            "set_parameter",
            json!({ "name": "wheelbase", "value": value }),
        );
        assert_eq!(rules_of(&set.warnings), Vec::<&str>::new());
        assert_eq!(bench.broken(), Vec::<String>::new());
    }
}

/// A rule breaks for the user with a warning, and for the assistant not at
/// all.
#[test]
fn a_change_that_breaks_a_rule_is_the_users_alone() {
    let low = json!({ "name": "ride_height", "value": "3 mm" });
    let mut bench = Bench::started();
    bench.begin();
    let err = bench.asks("set_parameter", &low, false).error.unwrap();
    assert_eq!(err.code, ErrorCode::CheckFailed);
    assert_eq!(err.reference.as_deref(), Some("clearance"));
    assert!(err.message.contains("at least 5 mm above the ground"));
    assert!(err.message.contains("set_layout_rule"), "{}", err.message);
    assert!(err.fixes.is_empty());
    // What keeps the rules goes through.
    let high = json!({ "name": "ride_height", "value": "6 mm" });
    let set = bench.asks("set_parameter", &high, false);
    assert!(set.ok, "{:?}", set.error);

    let mut bench = Bench::started();
    let set = bench.done("set_parameter", low.clone());
    assert_eq!(rules_of(&set.warnings), ["clearance"]);
    assert_eq!(bench.broken().len(), 1);
    // It is said once: what comes after breaks nothing more.
    let again = bench.done(
        "set_parameter",
        json!({ "name": "wheelbase", "value": "265 mm" }),
    );
    assert_eq!(rules_of(&again.warnings), Vec::<&str>::new());
    // Nor does it hold the assistant up in other work.
    bench.begin();
    let other = json!({ "name": "wheelbase", "value": "260 mm" });
    assert!(bench.asks("set_parameter", &other, false).ok);
}

/// What a rule holds is measured, not read from a parameter that a model can
/// set to what it likes.
#[test]
fn the_assistant_does_not_get_round_a_rule() {
    let refused = |calls: &[(&str, Value)], rule: &str| {
        let mut bench = Bench::started();
        bench.begin();
        let (last, before) = calls.split_last().unwrap();
        for (tool, input) in before {
            let done = bench.asks(tool, input, false);
            assert!(done.ok, "{tool} {input}: {:?}", done.error);
        }
        let err = bench.asks(last.0, &last.1, false).error.unwrap();
        assert_eq!(err.code, ErrorCode::CheckFailed, "{}", err.message);
        assert_eq!(err.reference.as_deref(), Some(rule), "{}", err.message);
    };
    let set = |name: &str, value: &str| {
        let input = json!({ "name": name, "value": value });
        ("set_parameter", input)
    };
    // A wider car would make room for any track.
    refused(&[set("car_width", "400 mm")], "width");
    // The gear reaches below the ground whatever the clearance is said to be.
    let gear = set("drive_gear_teeth", "150");
    refused(&[set("ground_clearance", "2 mm"), gear], "clearance");
    // The pinion is where the motor is, and the battery lies along the car.
    let put = |part: &str, more: Value| {
        let mut input = json!({ "part": part, "place": part, "intent": "Closer" });
        input
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        ("place_part", input)
    };
    let motor = json!({ "component": "mabuchi-rs-540sh", "on": { "skeleton": "motor_axis" },
                        "anchor": { "axis": "Z" }, "flip": true, "offset_mm": [80, 0, 60] });
    refused(&[put("motor", motor)], "gears");
    let battery = json!({ "component": "gens-ace-redline-2s-5000",
                          "on": { "skeleton": "battery_bay" },
                          "offset_mm": [0, 200, 0], "turn_deg": [0, 0, 90] });
    refused(&[put("battery", battery)], "battery");
    // The pinion reaches the gear, and nothing goes through the plate.
    let far = json!({ "component": "mabuchi-rs-540sh", "on": { "skeleton": "motor_axis" },
                      "anchor": { "axis": "Z" }, "flip": true, "offset_mm": [0, 150, 0] });
    refused(&[put("motor", far)], "gears");
    for (part, component, down) in [
        ("battery", "gens-ace-redline-2s-5000", -30),
        ("servo", "hitec-hs-422", -60),
    ] {
        let on = json!({ "skeleton": format!("{part}_bay") });
        let low = json!({ "component": component, "on": on, "offset_mm": [0, 0, down] });
        refused(&[put(part, low)], part);
    }
}

/// F-413, "it asks before it leaves one of its rules".
#[test]
fn the_assistant_asks_before_a_rule_goes() {
    let mut bench = Bench::started();
    bench.begin();
    let leave = json!({ "rule": "clearance", "keep": false,
                        "why": "It only drives on a smooth floor" });
    let err = bench.asks("set_layout_rule", &leave, false).error.unwrap();
    assert_eq!(err.code, ErrorCode::Denied);
    assert!(err.message.contains("waits for the user's confirmation"));
    let left = bench.asks("set_layout_rule", &leave, true);
    assert!(left.ok, "{:?}", left.error);
    let low = json!({ "name": "ride_height", "value": "3 mm" });
    assert!(bench.asks("set_parameter", &low, false).ok);
    // The other rules hold on.
    let wide = json!({ "name": "rear_track", "value": "300 mm" });
    assert!(bench.asks("set_parameter", &wide, false).error.is_some());
    // Taken up again, the rule says at once that it does not hold.
    let keep = json!({ "rule": "clearance", "keep": true });
    let kept = bench.asks("set_layout_rule", &keep, true);
    assert!(kept.ok, "{:?}", kept.error);
    assert_eq!(rules_of(&kept.warnings), ["clearance"]);
}

#[test]
fn a_rule_goes_with_a_reason_and_only_once() {
    let mut bench = Bench::started();
    let field = |err: ToolError| err.field.clone().unwrap_or_default();
    let leave = |rule: &str| json!({ "rule": rule, "keep": false, "why": "I have a gearbox" });
    let without = json!({ "rule": "gears", "keep": false });
    assert_eq!(field(bench.refused("set_layout_rule", without)), "why");
    assert_eq!(
        field(bench.refused("set_layout_rule", leave("wings"))),
        "rule"
    );
    let left = bench.done("set_layout_rule", leave("gears"));
    assert_eq!(left.measure["kept"], false);
    let again = bench.refused("set_layout_rule", leave("gears"));
    assert_eq!(field(again), "keep");
    bench.done("set_layout_rule", json!({ "rule": "gears", "keep": true }));
    // A project without a layout has no such rules.
    let mut plain = Bench::new(empty());
    let err = plain.refused("set_layout_rule", leave("gears"));
    assert!(err.message.contains("did not start from a layout"));
}

/// The slots take the components that are proposed for them: each fits its
/// space, and none stands in another.
#[test]
fn the_proposed_components_fit_their_slots() {
    for file in layouts() {
        let mut bench = Bench::new(empty());
        bench.done("start_layout", json!({ "layout": file.id }));
        for slot in &file.slots {
            let Some(proposed) = &slot.proposed else {
                continue;
            };
            let mut input = serde_json::to_value(slot.place()).unwrap();
            for tuple in ["offset", "turn"] {
                if let Some(values) = input.as_object_mut().unwrap().remove(tuple) {
                    let values = values.as_array().unwrap().iter();
                    let values: Vec<Value> = values.map(|v| json!({ "expr": v })).collect();
                    input[format!("{tuple}_mm")] = json!(values);
                }
            }
            input["component"] = json!(proposed);
            input["intent"] = json!("The layout's proposal");
            let placed = bench.done("place_part", input);
            assert_eq!(rules_of(&placed.warnings), Vec::<&str>::new());
        }
        assert_eq!(bench.broken(), Vec::<String>::new());
        let state = bench.state();
        for slot in &state.layout().slots {
            assert_eq!(slot.holds(state), slot.proposed.as_deref(), "{}", slot.id);
        }
        let found = bench.done("check_collisions", json!({}));
        assert_eq!(found.measure.get("no_room"), None);
        let summary = bench.done("get_model_summary", json!({}));
        assert_eq!(
            summary.measure["layout"]["slots"]["motor"]["component"],
            "mabuchi-rs-540sh"
        );
    }
}

/// F-413, "the assistant reads the layout by tool".
#[test]
fn the_summary_shows_the_slots_and_the_rules() {
    let mut bench = Bench::started();
    let layout = |bench: &mut Bench, input: Value| {
        let summary = bench.done("get_model_summary", input);
        summary.measure.get("layout").cloned()
    };
    let all = layout(&mut bench, json!({})).unwrap();
    assert_eq!(all["id"], RC_CAR);
    assert_eq!(all["slots"]["battery"]["kinds"], json!(["battery"]));
    assert_eq!(all["slots"]["battery"]["place"], "battery on battery_bay");
    assert_eq!(
        all["slots"]["battery"]["proposed"],
        "gens-ace-redline-2s-5000"
    );
    assert_eq!(all["slots"]["battery"].get("component"), None);
    let clearance = all["rules"]["clearance"].as_str().unwrap();
    assert!(clearance.starts_with("The plate stays at least 5 mm"));
    let short = layout(&mut bench, json!({ "detail": "outline" })).unwrap();
    assert_eq!(
        short["slots"],
        json!([
            "motor",
            "differential",
            "battery",
            "servo",
            "esc",
            "receiver"
        ])
    );
    // What is broken and what the user let go of stand with the rule.
    bench.done(
        "set_parameter",
        json!({ "name": "ride_height", "value": "3 mm" }),
    );
    bench.done(
        "set_layout_rule",
        json!({ "rule": "receiver", "keep": false, "why": "A long antenna wire" }),
    );
    let all = layout(&mut bench, json!({})).unwrap();
    let clearance = all["rules"]["clearance"].as_str().unwrap();
    assert!(clearance.contains("BROKEN: it is 3 mm"), "{clearance}");
    let receiver = all["rules"]["receiver"].as_str().unwrap();
    assert!(receiver.ends_with("The user let go of it: A long antenna wire"));
    // A project without a layout says nothing of one.
    assert_eq!(layout(&mut Bench::new(empty()), json!({})), None);
}

#[test]
fn a_layout_starts_an_empty_project_alone() {
    let mut bench = Bench::new(empty());
    let unknown = bench.refused("start_layout", json!({ "layout": "race_truck" }));
    assert!(unknown.message.contains(RC_CAR), "{}", unknown.message);
    bench.done("start_layout", json!({ "layout": RC_CAR }));
    let twice = bench.refused("start_layout", json!({ "layout": RC_CAR }));
    assert!(twice.message.contains("holds something already"));
    // What the user picks is not the assistant's to pick.
    let agent = Context::agent(Phase::Act);
    let registry = Registry::new();
    let input = json!({ "layout": RC_CAR });
    let err = registry.check(&agent, "start_layout", &input).unwrap_err();
    assert_eq!(err.code, ErrorCode::Denied);
    // Its fits come from the project's target.
    let mut bare = Bench::new(ProjectState::new());
    let err = bare.refused("start_layout", json!({ "layout": RC_CAR }));
    assert!(err.message.contains("no manufacturing target"));
}

/// The window shows every layout with a picture that stays on the car, in the
/// user's language.
#[test]
fn a_layout_is_offered_with_a_picture_and_what_it_needs() {
    let library = acw_rules::component::builtin().unwrap();
    for language in [Language::En, Language::De] {
        let offers = layouts::offers(language, &empty(), &library).unwrap();
        assert_eq!(offers.len(), layouts().len());
        let car = &offers[0];
        assert_eq!(car.id, RC_CAR);
        assert!(!car.needs.is_empty() && !car.sources.is_empty());
        assert_eq!(car.components.len(), 6);
        assert!(car.components[0].proposed.as_ref().unwrap().contains("540"));
        // The library has no differential, so nothing is proposed for it.
        assert_eq!(car.components[1].slot, "differential");
        assert_eq!(car.components[1].proposed, None);
        for shape in &car.picture {
            let far = |i: usize| shape.at_mm[i].abs() + shape.size_mm[i] / 2.0;
            assert!(shape.size_mm.iter().all(|mm| *mm > 0.0));
            assert!(far(0) <= (270.0 + 63.0) / 2.0 && far(1) <= 190.0 / 2.0);
        }
    }
}

/// F-102: a parameter's new name reaches the slots and the rules, and one that
/// a rule reads is not lost.
#[test]
fn a_renamed_parameter_reaches_the_layout() {
    let mut bench = Bench::started();
    for (from, to) in [("motor_l", "can_l"), ("front_track", "track_f")] {
        bench.done("rename_parameter", json!({ "name": from, "to": to }));
        assert_eq!(bench.broken(), Vec::<String>::new());
    }
    let layout = serde_json::to_string(bench.state().layout()).unwrap();
    assert!(layout.contains("can_l / 2") && layout.contains("track_f + front_tyre_w"));
    assert!(!layout.contains("motor_l") && !layout.contains("front_track"));
    let err = bench.refused("delete_parameter", json!({ "name": "ground_clearance" }));
    assert!(
        err.message.contains("the layout's rule clearance"),
        "{}",
        err.message
    );
    // A rule the user let go of holds nothing.
    let leave = json!({ "rule": "clearance", "keep": false, "why": "A smooth floor" });
    bench.done("set_layout_rule", leave);
    bench.done("delete_parameter", json!({ "name": "ground_clearance" }));
    // So is one that a slot reads, though nothing else does any more.
    for interface in ["motor_foot", "axle_left"] {
        bench.done("set_interface", json!({ "name": interface }));
    }
    let err = bench.refused("delete_parameter", json!({ "name": "can_l" }));
    assert!(
        err.message.contains(
            "in use by the layout's slot motor, the layout's slot differential; a slot always"
        ),
        "{}",
        err.message
    );
}

/// The window's mocked core offers and starts from the layouts as the core
/// does: it reads them from a file this test writes.
#[test]
fn the_ui_mock_has_the_core_s_layouts() {
    use acw_tools::assembly::{element_input, place_input};
    use acw_tools::interfaces::interface_input;
    let library = acw_rules::component::builtin().unwrap();
    let offers = |language| json!(layouts::offers(language, &empty(), &library).unwrap());
    let bench = Bench::started();
    let state = bench.state();
    let values = state.params().evaluate();
    let parameters: Vec<Value> = state
        .params()
        .names()
        .map(|name| {
            json!({ "name": name, "expression": state.params().source(name),
                    "value": values.value(name).map(|value| value.display()) })
        })
        .collect();
    let skeleton: serde_json::Map<_, _> = state
        .skeleton()
        .map(|(name, element)| (name.to_string(), json!(element_input(element))))
        .collect();
    let interfaces: serde_json::Map<_, _> = state
        .interfaces()
        .map(|(name, interface)| (name.to_string(), json!(interface_input(interface))))
        .collect();
    let layout = state.layout();
    let slots: Vec<Value> = layout
        .slots
        .iter()
        .map(|slot| {
            json!({ "id": slot.id, "name": slot.name, "kinds": slot.kinds, "proposed": slot.proposed,
                    "input": place_input(&slot.place) })
        })
        .collect();
    let started = json!({
        "parameters": parameters, "skeleton": skeleton, "interfaces": interfaces,
        "plan": state.plan(),
        "layout": { "name": layout.name, "slots": slots, "rules": layout.rules,
                    "sources": layout.sources },
    });
    let all = json!({
        "offers": { "en": offers(Language::En), "de": offers(Language::De) },
        "started": started,
    });
    let text = format!("{}\n", serde_json::to_string_pretty(&all).unwrap());
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../ui/src/lib/core/mock-layouts.json");
    if std::env::var_os("ACW_UPDATE_SCHEMAS").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == text,
        "{} is out of date: run ACW_UPDATE_SCHEMAS=1 cargo test -p acw-tools",
        path.display()
    );
}

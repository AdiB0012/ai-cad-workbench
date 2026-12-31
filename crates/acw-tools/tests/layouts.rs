//! ACW-126 (F-413): a project starts from a layout, and the layout's rules
//! hold through what the user and the assistant change, on the command path.
//! Nothing here needs the geometry worker: a layout brings no part.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::sync::{Arc, RwLock};

use acw_checks::vehicle::Measure;
use acw_core::motion::{Asked, moved};
use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, Pose, ProjectState, Transactions};
use acw_print::Catalog;
use acw_rules::component::{Component, Feature};
use acw_tools::assembly::slot_input;
use acw_tools::geometry::Is;
use acw_tools::layouts::{self, layouts};
use acw_tools::registry::Tool;
use acw_tools::tools::add_ready_part::Language;
use acw_tools::tools::start_layout::StartLayout;
use acw_tools::tools::submit_plan::SubmitPlanInput;
use acw_tools::verify::Depth;
use acw_tools::{
    Actor, CommandPath, Confirmation, Context, CoreExecutor, Envelope, ErrorCode, Executor,
    Geometry, LibraryExecutor, MemoryLog, Phase, Registry, Request, Sinks, ToolError, Warning,
    links, poses,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-28T10:00:00Z";
const RC_CAR: &str = "rc_car";
const SUSPENSION_CAR: &str = "suspension_car";
const WHEEL: &str = "arrma-dboots-hoons-42-100";
const WIDER_WHEEL: &str = "arrma-dboots-hoons-53-107";
const SHORTER_SHOCK: &str = "rc4wd-bilstein-sz-100";
const DIFFERENTIAL: &str = "hsp-02024-differential";

/// The parts here hold bought components alone, so no shape is built.
struct NoWorker;

impl Geometry for NoWorker {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let ids = request["features"].as_array().into_iter().flatten();
        let ids = ids.filter_map(|one| one["id"].as_str());
        let bought = |id: &str| (id.to_string(), json!({ "volume_mm3": 9.0 }));
        let held: serde_json::Map<String, Value> = ids.map(bought).collect();
        Ok(
            json!({ "part": request["part"], "bodies": {}, "standard_parts": held,
                   "features": [], "references": [] }),
        )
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

/// The library of a user who has measured the hub and the rim of the proposed
/// wheel, and the case and the outputs of the differential.
fn measured() -> Vec<Component> {
    let mut library = acw_rules::component::builtin().unwrap();
    for one in &mut library {
        if one.id == WHEEL {
            one.envelope.sinks_mm = Some(14.0);
        }
        if one.id == DIFFERENTIAL {
            one.envelope.length_mm = 30.0;
            let outputs = json!({ "diameter_mm": 10.0, "length_mm": 8.5, "side": "both",
                                  "measured": true });
            one.shaft = Some(serde_json::from_value(outputs).unwrap());
            one.unknown.clear();
        }
    }
    library
}

impl Bench {
    fn new(state: ProjectState) -> Self {
        Self::by(state, Box::new(CoreExecutor))
    }

    fn by(state: ProjectState, executor: Box<dyn Executor + Send>) -> Self {
        Self {
            path: CommandPath::new(
                Registry::new(),
                executor,
                Box::new(NoWorker),
                Transactions::new(state, 1),
            ),
        }
    }

    /// `state` with the library of a user who has measured their parts.
    fn measured(state: ProjectState) -> Self {
        Self::with(state, measured())
    }

    fn with(state: ProjectState, library: Vec<Component>) -> Self {
        let catalog = Catalog::builtin().unwrap().with_components(library);
        let library = LibraryExecutor::new(Arc::new(RwLock::new(catalog)));
        Self::by(state, Box::new(library))
    }

    /// The same car, with what the layout proposes in every slot of `slots`.
    fn filled(&mut self, slots: &[&str]) {
        for slot in slots {
            let slot = self.state().layout().slot(slot).unwrap().clone();
            self.fill(&slot.id, slot.proposed.as_ref().unwrap());
        }
    }

    fn undo(&mut self) {
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        };
        let revision = self.path.transactions().revision();
        self.path
            .undo(Actor::User, revision, AT, &mut sinks)
            .unwrap();
    }

    fn why(&self, parameter: &str) -> &str {
        let record = format!("parameter.{parameter}");
        &self.state().intent(&record).unwrap().text
    }

    /// A project that started from the 1:10 RC car.
    fn started() -> Self {
        Self::started_from(RC_CAR)
    }

    fn started_from(layout: &str) -> Self {
        let mut bench = Self::new(empty());
        bench.done("start_layout", json!({ "layout": layout }));
        bench
    }

    /// Puts `component` into the slot `id`, as the window does.
    fn fill(&mut self, id: &str, component: &str) -> Envelope {
        let mut input = slot_input(self.state().layout().slot(id).unwrap());
        input.insert("component".into(), json!(component));
        input.insert("intent".into(), json!("The layout's proposal"));
        self.done("place_part", json!(input))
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
            bench.undo();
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

/// The same for the car with suspension, and for its width, which its bought
/// drive shafts leave the least room.
#[test]
fn another_size_keeps_every_rule_of_the_suspension_car() {
    let mut bench = Bench::started_from(SUSPENSION_CAR);
    for (name, values) in [
        ("wheelbase", &["320 mm", "340 mm", "379 mm"][..]),
        ("car_width", &["300 mm", "305 mm", "310 mm"]),
        ("plate_t", &["2 mm", "5 mm", "6 mm", "3 mm"]),
        ("ride_height", &["6.25 mm", "12 mm", "9 mm"]),
        ("drive_pinion_teeth", &["20", "14", "18"]),
        ("drive_gear_teeth", &["36", "50", "60"]),
    ] {
        for value in values {
            let set = json!({ "name": name, "value": value });
            let set = bench.done("set_parameter", set);
            assert_eq!(rules_of(&set.warnings), Vec::<&str>::new());
            assert_eq!(bench.broken(), Vec::<String>::new(), "{name} {value}");
        }
    }

    // A narrower car needs shorter shafts, and says so.
    let set = |bench: &mut Bench, name: &str, value: &str| {
        let set = json!({ "name": name, "value": value });
        rules_of(&bench.done("set_parameter", set).warnings).join(" ")
    };
    assert_eq!(set(&mut bench, "car_width", "280 mm"), "drive_shafts");
    assert_eq!(bench.broken().len(), 1, "{:?}", bench.broken());
    set(&mut bench, "drive_shaft_l", "70 mm");
    set(&mut bench, "drive_shaft_whole", "74 mm");
    assert_eq!(bench.broken(), Vec::<String>::new());
    // Wider than the rules of racing, it breaks that rule alone.
    assert_eq!(set(&mut bench, "car_width", "330 mm"), "drive_shafts width");
    assert_eq!(set(&mut bench, "wheelbase", "390 mm"), "axles");
}

type Point = [f64; 3];

fn apart(a: Point, b: Point) -> f64 {
    let squares = a.iter().zip(b).map(|(a, b)| (a - b).powi(2));
    squares.sum::<f64>().sqrt()
}

/// How far `way` leaves the plane that `across` stands on, in degrees.
fn tilt_deg(way: Point, across: Point) -> f64 {
    let along: f64 = way.iter().zip(across).map(|(a, b)| a * b).sum();
    let length = apart(way, [0.0; 3]) * apart(across, [0.0; 3]);
    (along / length).abs().asin().to_degrees()
}

/// One corner of the car with suspension, such as `front_left`, of parts
/// without a shape: what the layout says of the joints alone has to make a
/// wheel that moves.
struct Corner {
    bench: Bench,
    front: bool,
    /// The outer joints of the wishbones, the lower one first.
    balls: [Point; 2],
    /// The two ends of the push rod.
    rod: [Point; 2],
    rocker_pin: Point,
}

impl Corner {
    fn new(mut bench: Bench, at: &str) -> Self {
        let (end, side) = at.split_once('_').unwrap();
        let front = end == "front";
        let left = if side == "left" { 1.0 } else { -1.0 };
        let mm = |name: &str| bench.mm(name);
        let axle = mm("wheelbase") / 2.0 * if front { 1.0 } else { -1.0 };
        // Towards the middle of the car.
        let inward = |x: f64| axle - x * axle.signum();
        let out = left * mm("kingpin_y");
        let balls = [-1.0, 1.0].map(|up| [axle, out, mm("axle_h") + up * mm("hinge_drop")]);
        let rod_x = inward(mm("push_rod_x"));
        let (shock_h, arm) = (mm("shock_h"), mm("rocker_arm"));
        let rod = [
            [rod_x, left * mm("push_rod_y"), balls[0][2] + mm("joint_w")],
            [rod_x, left * (mm("shock_y") + arm), shock_h],
        ];
        let rocker_pin = [inward(mm("push_rod_x") + arm), rod[1][1], shock_h];
        let shock_eye = [rocker_pin[0], left * mm("shock_y"), shock_h];
        let tie =
            ["hinge_y", "kingpin_y"].map(|y| [axle - mm("steer_x"), left * mm(y), mm("steer_h")]);
        let shock = ["shock_shortest", "shock_longest"].map(|end| mm(end) - mm("shock_l"));

        let element = |name: &str, how: Value| {
            let mut input = json!({ "name": name, "intent": "Where two parts meet" });
            input
                .as_object_mut()
                .unwrap()
                .extend(how.as_object().unwrap().clone());
            input
        };
        let mut elements = vec![
            element(
                "shock_line",
                json!({ "axis": { "axis": "X", "through_mm": shock_eye } }),
            ),
            element(
                "ball_line",
                json!({ "axis": { "axis": "X", "through_mm": balls[0] } }),
            ),
        ];
        for (name, point) in [
            ("low_ball", balls[0]),
            ("high_ball", balls[1]),
            ("rod_top", rod[1]),
            ("shock_eye", shock_eye),
            ("tie_in", tie[0]),
            ("tie_out", tie[1]),
        ] {
            elements.push(element(name, json!({ "point_mm": point })));
        }
        for input in elements {
            bench.done("set_skeleton", input);
        }
        let kingpin = format!("kingpin_{at}");
        for (part, on) in [
            ("lower", "ground"),
            ("upper", "ground"),
            ("upright", &kingpin),
            ("push_rod", "ground"),
            ("rocker", "ground"),
            ("housing", "ground"),
            ("piston", "ground"),
            ("tie_rod", "ground"),
        ] {
            bench.done("create_part", json!({ "part": part }));
            let place = json!({ "part": part, "on": { "skeleton": on }, "intent": "Its place" });
            bench.done("place_part", place);
        }

        let mut corner = Self {
            bench,
            front,
            balls,
            rod,
            rocker_pin,
        };
        for (hinge, arm) in [("lower", "lower"), ("upper", "upper")] {
            corner.join(
                "revolute",
                arm,
                None,
                &format!("{hinge}_hinge_{side}"),
                json!({ "range_deg": [-30, 30] }),
            );
        }
        let ball = json!({ "tilt_deg": 40 });
        corner.join(
            "revolute",
            "rocker",
            None,
            &format!("rocker_{at}"),
            json!({}),
        );
        corner.join(
            "ball",
            "push_rod",
            Some("lower"),
            &format!("push_rod_{at}"),
            ball.clone(),
        );
        corner.join(
            "ball",
            "housing",
            None,
            &format!("shock_mount_{at}"),
            ball.clone(),
        );
        corner.join(
            "slider",
            "piston",
            Some("housing"),
            "shock_line",
            // It counts forward, and the shock of the front lies so.
            json!({ "range_mm": if front { shock } else { [-shock[1], -shock[0]] } }),
        );
        if front {
            corner.join("ball", "upright", Some("lower"), "low_ball", ball.clone());
            corner.join("ball", "tie_rod", None, "tie_in", ball.clone());
            corner.join("ball", "tie_rod", Some("upright"), "tie_out", ball.clone());
        } else {
            corner.join("revolute", "upright", Some("lower"), "ball_line", json!({}));
        }
        corner.join("ball", "upright", Some("upper"), "high_ball", ball.clone());
        corner.join("ball", "push_rod", Some("rocker"), "rod_top", ball.clone());
        corner.join("ball", "piston", Some("rocker"), "shock_eye", ball);
        corner
    }

    fn join(&mut self, kind: &str, moves: &str, on: Option<&str>, at: &str, more: Value) {
        let mut input = json!({ "name": format!("{moves}_at_{at}"), "kind": kind,
            "moves": moves, "at": { "skeleton": at }, "intent": "How the wheel moves" });
        if let Some(on) = on {
            input["on"] = json!(on);
        }
        let input_fields = input.as_object_mut().unwrap();
        input_fields.extend(more.as_object().unwrap().clone());
        let joined = self.bench.done("set_moving_joint", input);
        assert!(joined.warnings.is_empty(), "{:?}", joined.warnings);
    }

    /// Where the parts stand with the wheel `up` higher, and how long the
    /// shock is then.
    fn lifted(&mut self, up: f64) -> (impl Fn(&str) -> Pose + use<>, f64) {
        let path = &mut self.bench.path;
        let places = path.places();
        let joints = path.joints(&places);
        let links = links(path.transactions().state(), &places, &joints);
        let placed = poses(&places);
        let there = moved(&links, &placed, &[Asked::lift("upright", up)]);
        assert!(there.open.is_empty(), "{:?}", there.open);
        assert_eq!(there.stopped, None, "{up} mm");
        assert!((there.lifts["upright"] - up).abs() < 1e-3);
        let slid = there.positions["piston_at_shock_line"][0];
        let long = self.bench.mm("shock_l") + if self.front { slid } else { -slid };
        let stands = move |part: &str| *there.poses.get(part).unwrap_or(&placed[part]);
        (stands, long)
    }
}

/// ACW-241: every wheel goes up until the plate touches the ground, and down
/// as far, with every joint closed and the shock within its stroke. It stays
/// upright, and a front wheel does not steer. The joints swing no further
/// than the plan's question on them says.
#[test]
fn every_wheel_of_the_suspension_car_moves() {
    for (at, sizes) in [
        ("front_left", &[][..]),
        ("rear_right", &[]),
        (
            "front_right",
            &[("car_width", "300 mm"), ("wheelbase", "320 mm")],
        ),
        ("rear_left", &[("plate_t", "5 mm")]),
    ] {
        let mut bench = Bench::started_from(SUSPENSION_CAR);
        for (name, value) in sizes {
            bench.done("set_parameter", json!({ "name": name, "value": value }));
        }
        let mut corner = Corner::new(bench, at);
        let ride = corner.bench.mm("ride_height");
        let range = ["shock_shortest", "shock_longest"].map(|end| corner.bench.mm(end));
        let (at_rest, rest) = corner.lifted(0.0);
        let upright = at_rest("upright");
        assert!((rest - corner.bench.mm("shock_l")).abs() < 1e-3);
        let mut before = f64::INFINITY;
        for step in -4..=4 {
            let up = ride * f64::from(step) / 4.0;
            let (stands, long) = corner.lifted(up);
            // Up, the shock gets shorter, and it has room left at both ends.
            assert!(long < before, "{at}, {up} mm: {long}");
            assert!((range[0] + 3.0..=range[1] - 3.0).contains(&long), "{long}");
            before = long;

            let now = stands("upright");
            let turned = now.rotation.iter().flatten();
            let was = upright.rotation.iter().flatten();
            let turned = turned.zip(was).map(|(a, b)| (a - b).abs());
            assert!(turned.fold(0.0, f64::max) < 1e-6, "{at}, {up} mm: {now:?}");

            let of = |part: &str, point: Point| stands(part).apply(point);
            let [low, high] = corner.rod;
            let rod: Point =
                std::array::from_fn(|i| of("push_rod", high)[i] - of("push_rod", low)[i]);
            assert!((apart(rod, [0.0; 3]) - apart(low, high)).abs() < 1e-6);
            let arm: Point =
                std::array::from_fn(|i| of("rocker", high)[i] - of("rocker", corner.rocker_pin)[i]);
            assert!(
                tilt_deg(rod, arm) < 17.0,
                "{at}, {up} mm: {}",
                tilt_deg(rod, arm)
            );
            assert!(tilt_deg(rod, [1.0, 0.0, 0.0]) < 10.0);
            let hinge = [
                corner.balls[0][0],
                corner.bench.mm("hinge_y"),
                corner.balls[0][2],
            ];
            let hinge = [hinge[0], hinge[1] * corner.balls[0][1].signum(), hinge[2]];
            let outer = of("lower", corner.balls[0]);
            let wishbone: Point = std::array::from_fn(|i| outer[i] - hinge[i]);
            assert!(tilt_deg(wishbone, [0.0, 0.0, 1.0]) < 10.0);

            // The drive shaft hardly slides in its cups.
            if !corner.front {
                let (axle, side) = (corner.bench.mm("axle_h"), corner.balls[0][1].signum());
                let shaft = corner.bench.mm("drive_shaft_l");
                let outer = [corner.balls[0][0], corner.balls[0][1], axle];
                let inner = [outer[0], outer[1] - side * shaft, axle];
                let moved: Point =
                    std::array::from_fn(|i| outer[i] + now.move_mm[i] - upright.move_mm[i]);
                assert!((apart(inner, moved) - shaft).abs() < 0.5);
            }
        }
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
    let refused_in = |layout: &str, calls: &[(&str, Value)], rule: &str| {
        let mut bench = Bench::started_from(layout);
        bench.begin();
        let (last, before) = calls.split_last().unwrap();
        for (tool, input) in before {
            let done = bench.asks(tool, input, false);
            assert!(done.ok, "{tool} {input}: {:?}", done.error);
        }
        let err = bench.asks(last.0, &last.1, false).error;
        let err = err.unwrap_or_else(|| panic!("{} goes through", last.1));
        assert_eq!(err.code, ErrorCode::CheckFailed, "{}", err.message);
        assert_eq!(err.reference.as_deref(), Some(rule), "{}", err.message);
    };
    let refused = |calls: &[(&str, Value)], rule: &str| refused_in(RC_CAR, calls, rule);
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

    // In the car with suspension the shocks and the drive shafts have a length,
    // and what the wishbones hang on is where the rule has it.
    let refused = |calls: &[(&str, Value)], rule: &str| refused_in(SUSPENSION_CAR, calls, rule);
    refused(&[set("car_width", "290 mm")], "drive_shafts");
    refused(&[set("shock_l", "104 mm")], "shocks");
    refused(&[set("ride_height", "20 mm")], "shocks");
    refused(&[set("hinge_drop", "5 mm")], "wishbones");
    let shorter = json!({ "name": "upper_hinge_left", "intent": "Shorter",
        "axis": { "axis": "X", "through_mm": [0, 40, 70] } });
    refused(&[("set_skeleton", shorter)], "wishbones");
    let start = Bench::started_from(SUSPENSION_CAR);
    let state = start.state();
    let put = |slot: &str, change: Value| {
        let slot = state.layout().slot(slot).unwrap();
        let mut more = slot_input(slot);
        more.insert("component".into(), json!(slot.proposed));
        more.extend(change.as_object().unwrap().clone());
        put(&slot.id, json!(more))
    };
    for (slot, change, rule) in [
        ("shock_front_left", json!({ "length_mm": 80 }), "shocks"),
        (
            "shock_rear_right",
            json!({ "turn_deg": [0, 0, 90] }),
            "shocks",
        ),
        (
            "drive_shaft_left",
            json!({ "offset_mm": [0, 30, 0] }),
            "drive_shafts",
        ),
        (
            "drive_shaft_right",
            json!({ "flip": false }),
            "drive_shafts",
        ),
        (
            "differential",
            json!({ "offset_mm": [0, 0, 0] }),
            "differential",
        ),
        (
            "wheel_rear_left",
            json!({ "offset_mm": [0, 130, 0] }),
            "width",
        ),
        (
            "receiver",
            json!({ "on": { "skeleton": "battery_bay" } }),
            "receiver",
        ),
    ] {
        refused(&[put(slot, change)], rule);
    }
    // As long there, but it comes to its end before the wheel does. Alone, the
    // car would be laid out for it.
    let first = put("shock_front_left", json!({}));
    let shorter = put("shock_front_right", json!({ "component": SHORTER_SHOCK }));
    refused(&[first, shorter], "shocks");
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
/// space, and none stands in another. A slot without a proposal takes one that
/// the library has, since the window says of any other that there is none.
#[test]
fn the_proposed_components_fit_their_slots() {
    let library = acw_rules::component::builtin().unwrap();
    for file in layouts() {
        let mut bench = Bench::new(empty());
        bench.done("start_layout", json!({ "layout": file.id }));
        let fitting = file.slots.iter().map(|slot| {
            let mut kind = library.iter().filter(|c| slot.kinds.contains(&c.category));
            let first = kind.next().map(|c| &c.id);
            let component = slot.proposed.as_ref().or(first);
            component.unwrap_or_else(|| panic!("{}: nothing for {}", file.id, slot.id))
        });
        let fitting: Vec<&String> = fitting.collect();
        for (slot, component) in file.slots.iter().zip(&fitting) {
            let placed = bench.fill(&slot.id, component);
            assert_eq!(rules_of(&placed.warnings), Vec::<&str>::new());
        }
        assert_eq!(bench.broken(), Vec::<String>::new());
        let state = bench.state();
        for (slot, component) in state.layout().slots.iter().zip(&fitting) {
            assert_eq!(slot.holds(state), Some(component.as_str()), "{}", slot.id);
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

/// F-413: the 1:10 car offers the library's differential without proposing it,
/// and says in the plan why it does not suit.
#[test]
fn the_rc_car_says_why_it_proposes_no_differential() {
    for language in ["en", "de"] {
        let mut bench = Bench::new(empty());
        bench.done(
            "start_layout",
            json!({ "layout": RC_CAR, "language": language }),
        );
        let state = bench.state();
        let mut slots = state.layout().slots.iter();
        let slot = slots.find(|slot| slot.id == "differential").unwrap();
        assert_eq!(slot.proposed, None);
        let mut questions = state.plan().questions.iter();
        let told = questions.any(|question| question.proposal.contains("HSP 02024"));
        assert!(told, "{language}");
    }
}

/// F-411: with the wheels the layout proposes in their slots, the car has the
/// measures it was laid out with. Its lowest point is one of the bought parts
/// while it has no plate.
#[test]
fn the_suspension_car_is_measured_between_its_wheels() {
    let mut bench = Bench::started_from(SUSPENSION_CAR);
    let known = |bench: &mut Bench| -> Vec<(Measure, String)> {
        let vehicle = bench.path.vehicle(&BTreeSet::new(), false);
        assert_eq!(vehicle.left_out, Vec::<String>::new());
        let shown = vehicle.measures.iter().map(|one| {
            let is = match &one.is {
                Is::Known { mm, off_mm, .. } => format!("{mm} of {}, {off_mm:?}", one.limit_mm),
                other => format!("{other:?}"),
            };
            (one.measure, is)
        });
        shown.collect()
    };
    let empty = known(&mut bench);
    assert_eq!(empty[0], (Measure::Wheelbase, "NoWheels".into()));
    assert_eq!(empty[3], (Measure::GroundClearance, "Nothing".into()));
    let slots: Vec<_> = bench.state().layout().slots.clone();
    for slot in &slots {
        bench.fill(&slot.id, slot.proposed.as_ref().unwrap());
    }
    let (base, track) = (bench.mm("wheelbase"), bench.mm("track"));
    let full = known(&mut bench);
    let as_laid_out = |mm: f64| format!("{mm} of {mm}, None");
    assert_eq!(full[0], (Measure::Wheelbase, as_laid_out(base)));
    assert_eq!(full[1], (Measure::FrontTrack, as_laid_out(track)));
    assert_eq!(full[2], (Measure::RearTrack, as_laid_out(track)));
    assert!(full[3].1.ends_with("of 8.75, None"), "{full:?}");
}

/// The codes of `warnings` that a slot of the layout has, each with what it is
/// about.
fn slot_notes(envelope: &Envelope) -> Vec<(&str, &str)> {
    let about = envelope.warnings.iter().map(|warning| {
        let reference = warning.reference.as_deref().unwrap_or_default();
        (warning.code.as_str(), reference)
    });
    about
        .filter(|(code, _)| code.starts_with("SLOT_"))
        .collect()
}

const WHEELS: [&str; 4] = [
    "wheel_front_left",
    "wheel_front_right",
    "wheel_rear_left",
    "wheel_rear_right",
];

/// ACW-247: a wheel with a deep hub and a differential without its outputs
/// stand right in the car with suspension, whether they were measured before
/// it was started or after. The rim reaches over the upright, and the hinges
/// stay beside the outputs.
#[test]
fn the_car_with_suspension_follows_what_the_user_has_measured() {
    // Measured before the start.
    let mut before = Bench::measured(empty());
    before.done("start_layout", json!({ "layout": SUSPENSION_CAR }));
    // And after: the project started from the library's sizes.
    let started = Bench::started_from(SUSPENSION_CAR);
    let of_the_library = started.mm("hinge_y");
    assert_eq!(started.mm("hub_depth"), 0.0);
    assert_eq!(started.mm("differential_case"), 47.0);
    let mut after = Bench::measured(started.state().clone());

    let wheel = after.fill("wheel_rear_right", WHEEL);
    assert_eq!(slot_notes(&wheel), [("SLOT_SIZES", "wheel_rear_right")]);
    let said = wheel.warnings.iter().find(|one| one.code == "SLOT_SIZES");
    let said = said.unwrap().message.as_deref().unwrap();
    assert!(said.ends_with(": hub_depth 0 mm to 14 mm"), "{said}");
    // One undo takes the wheel out and gives the size back.
    after.undo();
    assert_eq!(after.state(), started.state());

    for bench in [&mut before, &mut after] {
        let slots = bench.state().layout().slots.clone();
        for slot in &slots {
            bench.fill(&slot.id, slot.proposed.as_ref().unwrap());
        }
        assert_eq!(bench.broken(), Vec::<String>::new());
        assert_eq!(bench.state().layout().rules.len(), 13);
        assert_eq!(bench.mm("hub_depth"), 14.0);
        assert_eq!(bench.mm("differential_case"), 30.0);
        assert_eq!(bench.mm("differential_l"), 47.0);
        assert_eq!(bench.mm("hinge_y"), of_the_library);
        // The inner side of each rim is where it was, 14 mm inside the hub.
        let values = bench.state().params().evaluate();
        let inside = bench.mm("track") / 2.0 - bench.mm("tyre_w") / 2.0;
        for (slot, side) in WHEELS.into_iter().zip([1.0, -1.0, 1.0, -1.0]) {
            let stands = acw_core::carried::stands(bench.state(), &values, slot).unwrap();
            let rim = stands.apply([0.0, 0.0, -14.0]);
            assert!((rim[1] - side * inside).abs() < 1e-9, "{slot}: {rim:?}");
        }
        let there = acw_core::carried::stands(bench.state(), &values, "differential").unwrap();
        assert!(there.apply([0.0, 0.0, 15.0])[1].abs() < 1e-9);
        let found = bench.done("check_collisions", json!({}));
        assert_eq!(found.measure.get("no_room"), None);
    }
    // What was put in before it was measured takes its new sizes over there,
    // for all four at once, and the layout goes along.
    let mut bench = Bench::started_from(SUSPENSION_CAR);
    bench.filled(&WHEELS);
    let mut bench = Bench::measured(bench.state().clone());
    let now = json!({ "part": "wheel_rear_left", "id": "wheel_rear_left",
                      "set": { "component": WHEEL } });
    let took = bench.done("set_feature", now);
    assert_eq!(slot_notes(&took), [("SLOT_SIZES", "wheel_front_left")]);
    assert_eq!(bench.mm("hub_depth"), 14.0);
    assert_eq!(bench.broken(), Vec::<String>::new());

    // It is the same car either way.
    assert_eq!(before.state().params(), after.state().params());
    assert_eq!(before.state().layout(), after.state().layout());
}

/// Another component in the slot gives its sizes, and the reason of each says
/// whose they are. What the user set by hand stays, with a note.
#[test]
fn sizes_follow_another_component_but_not_the_hand() {
    let mut bench = Bench::started_from(SUSPENSION_CAR);
    let place = |bench: &mut Bench, slot: &str, component: &str| bench.fill(slot, component);
    assert!(
        bench
            .why("tyre_d")
            .ends_with("dBoots Hoons 42/100 2.9 (ARA550063)")
    );
    let put = place(&mut bench, "wheel_front_left", WIDER_WHEEL);
    assert_eq!(slot_notes(&put), [("SLOT_SIZES", "wheel_front_left")]);
    assert_eq!((bench.mm("tyre_d"), bench.mm("tyre_w")), (107.0, 53.0));
    for size in ["tyre_d", "tyre_w", "hub_depth"] {
        let why = bench.why(size);
        assert!(
            why.ends_with("ARRMA dBoots Hoons 53/107 2.9 (ARA550085)"),
            "{why}"
        );
        assert!(!why.contains("42/100"), "{why}");
    }
    // The first of the four says it, whatever the others are.
    let other = place(&mut bench, "wheel_rear_left", WHEEL);
    assert_eq!(slot_notes(&other), []);
    assert_eq!(bench.mm("tyre_d"), 107.0);
    // The slot empties, and the sizes stay until something else is there.
    bench.done("delete_part", json!({ "part": "wheel_rear_left" }));
    bench.done("delete_part", json!({ "part": "wheel_front_left" }));
    assert_eq!(bench.mm("tyre_d"), 107.0);

    // Shorter shocks all round: what the wheels hang on moves with them.
    for slot in [
        "shock_front_left",
        "shock_front_right",
        "shock_rear_left",
        "shock_rear_right",
    ] {
        place(&mut bench, slot, SHORTER_SHOCK);
    }
    assert_eq!(bench.mm("shock_l"), 86.0);
    // The wide tyres alone leave too little room, for the drive shafts.
    let broken = bench.broken();
    assert!(
        broken.len() == 1 && broken[0].starts_with("drive_shafts"),
        "{broken:?}"
    );

    // By hand the user has other tyres on.
    bench.done(
        "set_parameter",
        json!({ "name": "tyre_w", "value": "40 mm" }),
    );
    let back = place(&mut bench, "wheel_front_right", WHEEL);
    assert_eq!(
        slot_notes(&back),
        [
            ("SLOT_SIZE_KEPT", "tyre_w"),
            ("SLOT_SIZES", "wheel_front_right")
        ]
    );
    assert_eq!((bench.mm("tyre_d"), bench.mm("tyre_w")), (100.0, 40.0));
    assert!(!bench.why("tyre_d").contains("53/107"));
    // Set to the component's own size again, it follows again, however that is
    // written. A formula is the user's own.
    for (value, then) in [("42mm", 53.0), ("4.2 cm", 53.0), ("21 mm * 2", 42.0)] {
        let mut bench = Bench::new(bench.state().clone());
        let own = json!({ "name": "tyre_w", "value": value });
        bench.done("set_parameter", own);
        place(&mut bench, "wheel_front_left", WIDER_WHEEL);
        assert_eq!(bench.mm("tyre_w"), then, "{value}");
    }
    let own = json!({ "name": "tyre_w", "value": "42 mm" });
    bench.done("set_parameter", own);
    place(&mut bench, "wheel_front_left", WIDER_WHEEL);
    assert_eq!(bench.mm("tyre_w"), 53.0);

    // Under another name it follows too, and a deleted one is gone from the
    // layout.
    bench.done(
        "rename_parameter",
        json!({ "name": "tyre_w", "to": "rubber_w" }),
    );
    place(&mut bench, "wheel_front_left", WHEEL);
    assert_eq!(bench.mm("rubber_w"), 42.0);
    assert!(!bench.state().layout().sizes.contains_key("tyre_w"));
    bench.done(
        "set_parameter",
        json!({ "name": "shock_shortest", "value": "80 mm" }),
    );
    let mut plain = Bench::started();
    assert!(plain.state().layout().sizes.contains_key("receiver_h"));
    for name in ["receiver_h", "receiver_w", "receiver_l"] {
        if plain.hand("delete_parameter", json!({ "name": name })).ok {
            assert!(!plain.state().layout().sizes.contains_key(name));
        }
    }
}

/// A size that the new component leaves open is still that of the one before,
/// and the app says so once.
#[test]
fn a_size_that_the_new_component_leaves_open_is_said() {
    let mut library = acw_rules::component::builtin().unwrap();
    let shock = library.iter_mut().find(|one| one.id == SHORTER_SHOCK);
    let shock = shock.unwrap();
    shock.eyes = None;
    shock.unknown.insert(Feature::Eyes);
    let mut bench = Bench::with(Bench::started_from(SUSPENSION_CAR).state().clone(), library);
    let eye = bench.mm("shock_eye");
    let why = bench.why("shock_eye").to_owned();
    let put = bench.fill("shock_front_left", SHORTER_SHOCK);
    assert_eq!(
        slot_notes(&put),
        [
            ("SLOT_SIZE_UNKNOWN", "shock_eye"),
            ("SLOT_SIZES", "shock_front_left")
        ]
    );
    assert_eq!(
        (bench.mm("shock_longest"), bench.mm("shock_eye")),
        (100.0, eye)
    );
    // Its reason still names the shock it is of.
    assert_eq!(bench.why("shock_eye"), why);
    assert_eq!(
        slot_notes(&bench.fill("shock_rear_left", SHORTER_SHOCK)),
        []
    );
    // Once somebody has set it, there is nothing to say.
    let mut set = Bench::started_from(SUSPENSION_CAR);
    set.done(
        "set_parameter",
        json!({ "name": "shock_eye", "value": "5 mm" }),
    );
    let mut library = acw_rules::component::builtin().unwrap();
    let shock = library.iter_mut().find(|one| one.id == SHORTER_SHOCK);
    shock.unwrap().eyes = None;
    let mut set = Bench::with(set.state().clone(), library);
    let put = set.fill("shock_front_left", SHORTER_SHOCK);
    assert_eq!(slot_notes(&put), [("SLOT_SIZES", "shock_front_left")]);
    assert_eq!(set.mm("shock_eye"), 5.0);
}

/// The model's own step moves the sizes too, and is held to the rules with
/// them: a wheel that makes the car too narrow for its drive shafts is
/// refused.
#[test]
fn the_assistant_is_held_to_the_rules_with_the_sizes_that_follow() {
    let mut bench = Bench::started_from(SUSPENSION_CAR);
    bench.begin();
    let mut input = slot_input(bench.state().layout().slot("wheel_front_left").unwrap());
    input.insert("component".into(), json!(WIDER_WHEEL));
    input.insert("intent".into(), json!("Wider tyres"));
    let put = bench.asks("place_part", &json!(input), false);
    let error = put.error.expect("the drive shafts are too long for it");
    assert_eq!(error.code, ErrorCode::CheckFailed);
    assert_eq!(error.reference.as_deref(), Some("drive_shafts"));
    input.insert("component".into(), json!(WHEEL));
    let put = bench.asks("place_part", &json!(input), false);
    assert!(put.ok, "{:?}", put.error);
}

/// ACW-247, "a housing that brings its differential fills the slot instead of
/// doubling it", whichever of the two comes first.
#[test]
fn a_housing_brings_the_differential_of_its_slot() {
    let held = |bench: &Bench| {
        let state = bench.state();
        let values = state.params().evaluate();
        state.layout().holds("differential", state, &values)
    };
    let housing = |bench: &mut Bench| {
        bench.done("create_part", json!({ "part": "gearbox" }));
        bench.done(
            "add_component",
            json!({ "part": "gearbox", "id": "held", "component": DIFFERENTIAL,
                    "on": { "plane": "XZ" }, "offset_mm": -15, "intent": "It holds it" }),
        );
    };
    let stands = json!({ "part": "gearbox", "on": { "skeleton": "rear_axle" },
                         "intent": "On the axle" });

    // The housing first: its differential is the slot's.
    let started = Bench::started_from(SUSPENSION_CAR);
    let mut bench = Bench::measured(started.state().clone());
    housing(&mut bench);
    assert_eq!(held(&bench), None);
    assert_eq!(bench.mm("differential_case"), 47.0);
    let put = bench.done("place_part", stands.clone());
    assert_eq!(slot_notes(&put), [("SLOT_SIZES", "differential")]);
    assert_eq!(held(&bench).as_deref(), Some(DIFFERENTIAL));
    assert_eq!(bench.mm("differential_case"), 30.0);
    assert_eq!(bench.mm("differential_l"), 47.0);
    assert_eq!(bench.broken(), Vec::<String>::new());
    let summary = bench.done("get_model_summary", json!({}));
    let slot = &summary.measure["layout"]["slots"]["differential"];
    assert_eq!(slot["component"], DIFFERENTIAL);
    assert_eq!(slot["in"], "gearbox");
    assert_eq!(slot.get("proposed"), None);
    // No second one goes in beside it.
    let mut second = slot_input(bench.state().layout().slot("differential").unwrap());
    second.insert("component".into(), json!(DIFFERENTIAL));
    let err = bench.refused("place_part", json!(second));
    assert_eq!(err.field.as_deref(), Some("component"));
    assert!(err.message.contains("gearbox brings"), "{}", err.message);

    // The other way round: the one that stood there by itself goes out, in
    // the same step.
    let mut bench = Bench::measured(started.state().clone());
    bench.filled(&["differential"]);
    housing(&mut bench);
    let alone = bench.state().clone();
    let put = bench.done("place_part", stands.clone());
    assert_eq!(slot_notes(&put), [("SLOT_BROUGHT", "differential")]);
    assert!(put.affected.contains(&"differential".to_string()));
    assert!(bench.state().part("differential").is_none());
    assert!(bench.state().placement("differential").is_none());
    assert!(bench.state().component(DIFFERENTIAL).is_some());
    assert_eq!(held(&bench).as_deref(), Some(DIFFERENTIAL));
    assert_eq!(bench.broken(), Vec::<String>::new());
    bench.undo();
    assert_eq!(bench.state(), &alone);

    // A model's change leaves what the project has there, since only the
    // user's click takes it out (F-209).
    let mut bench = Bench::measured(alone.clone());
    bench.begin();
    let put = bench.asks("place_part", &stands, false);
    assert!(put.ok, "{:?}", put.error);
    assert_eq!(slot_notes(&put), [("SLOT_TWICE", "differential")]);
    let said = put.warnings.iter().find(|one| one.code == "SLOT_TWICE");
    let said = said.unwrap().message.as_deref().unwrap();
    assert!(said.contains("delete_part"), "{said}");
    let out = json!({ "part": "differential" });
    let err = bench.asks("delete_part", &out, false).error.unwrap();
    assert_eq!(err.code, ErrorCode::Denied);
    assert!(bench.asks("delete_part", &out, true).ok);
    assert_eq!(held(&bench).as_deref(), Some(DIFFERENTIAL));

    // One that stood elsewhere does not come back beside the housing's, and is
    // not taken out for trying.
    let mut bench = Bench::measured(started.state().clone());
    bench.filled(&["differential"]);
    let mut there = slot_input(bench.state().layout().slot("differential").unwrap());
    there.insert("component".into(), json!(DIFFERENTIAL));
    let mut aside = there.clone();
    aside.insert("offset_mm".into(), json!([100, 0, 0]));
    bench.hand("place_part", json!(aside));
    housing(&mut bench);
    assert_eq!(slot_notes(&bench.done("place_part", stands.clone())), []);
    let err = bench.refused("place_part", json!(there));
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.field.as_deref(), Some("component"));
    assert!(bench.state().part("differential").is_some());

    // One that turns about a joint stays, and the app says that there are two.
    let mut bench = Bench::measured(alone);
    let joint = json!({ "name": "spin", "kind": "revolute", "moves": "differential",
                        "at": { "skeleton": "rear_axle" }, "intent": "It turns" });
    bench.done("set_moving_joint", joint);
    let put = bench.done("place_part", stands);
    assert_eq!(slot_notes(&put), [("SLOT_TWICE", "differential")]);
    assert!(bench.state().part("differential").is_some());
    // It is said once.
    let moved = json!({ "part": "gearbox", "on": { "skeleton": "rear_axle" },
                        "offset_mm": [0, 0.5, 0] });
    assert_eq!(slot_notes(&bench.done("place_part", moved)), []);
}

/// ACW-264: the ready-made housing takes the place of a differential whose
/// outputs nobody has measured, as the library ships it: its case is as long
/// as the housing is made for.
#[test]
fn a_ready_made_housing_takes_the_differential_nobody_measured() {
    let shipped = acw_rules::component::builtin().unwrap();
    let started = Bench::started_from(SUSPENSION_CAR);
    let mut bench = Bench::with(started.state().clone(), shipped);
    let held = |bench: &Bench| {
        let state = bench.state();
        let values = state.params().evaluate();
        let (it, past) = state.layout().brings("differential", state, &values)?;
        Some((it.part.to_string(), it.component, past))
    };
    let filled = |past: f64| Some(("gearbox".to_string(), DIFFERENTIAL.to_string(), past));
    bench.filled(&["differential"]);
    let alone = bench.state().clone();
    let stands = json!({ "part": "gearbox", "on": { "skeleton": "rear_axle" },
                         "intent": "On the axle" });
    // As the form starts, and with a case the user has measured on theirs.
    for (values, case) in [(json!({}), 30.0), (json!({ "case_l": 28.4 }), 28.4)] {
        let made = json!({ "ready_part": "differential_housing", "part": "gearbox",
                           "values": values });
        let made = bench.done("add_ready_part", made);
        // The app says what nobody has measured.
        let said = made
            .warnings
            .iter()
            .find(|one| one.code == "COMPONENT_UNMEASURED");
        let said = said.unwrap().message.as_deref().unwrap();
        assert!(said.contains("the shaft and the bearings"), "{said}");
        let put = bench.done("place_part", stands.clone());
        assert_eq!(slot_notes(&put), [("SLOT_BROUGHT", "differential")]);
        assert!(bench.state().part("differential").is_none());
        assert_eq!(held(&bench), filled(0.0));
        assert_eq!(bench.broken(), Vec::<String>::new());
        assert_eq!(bench.mm("gearbox_case_l"), case);
        // What nobody knows changes no size of the layout.
        assert_eq!(bench.mm("differential_case"), 47.0);
        bench.undo();
        bench.undo();
        assert_eq!(bench.state(), &alone);
    }
}

/// ACW-253: the ready-made mount holds its motor on a face. It fills the slot
/// as the housing does, whichever of the two comes first.
#[test]
fn a_motor_mount_brings_the_motor_of_its_slot() {
    const MOTOR: &str = "mabuchi-rs-540sh";
    let held = |bench: &Bench, slot: &str| {
        let state = bench.state();
        let values = state.params().evaluate();
        state.layout().holds(slot, state, &values)
    };
    let slot = |bench: &mut Bench, slot: &str| {
        let summary = bench.done("get_model_summary", json!({}));
        summary.measure["layout"]["slots"][slot].clone()
    };
    let make = |bench: &mut Bench, kind: &str, values: Value| {
        let input = json!({ "ready_part": kind, "part": kind, "values": values });
        bench.done("add_ready_part", input);
    };
    let started = || Bench::measured(Bench::started().state().clone());
    // Its foot stands on the plate, and its wall as high as the axle.
    let gap = json!({ "expr": "axle_h - ride_height - plate_t - 4 mm - motor_d / 2" });
    let motor = json!({ "motor": MOTOR, "gap": gap });
    let stands = |aside: f64| {
        json!({ "part": "motor_mount", "on": { "skeleton": "deck" }, "intent": "On the plate",
                "offset_mm": [{ "expr": format!("-wheelbase / 2 + drive_centre + {aside} mm") },
                              { "expr": "motor_l / 2" }, 0] })
    };

    // What the check at the end of a build says of a motor that the plan has
    // in its slot.
    let plan = json!({ "steps": ["Put in the motor"],
        "assertions": [{ "id": "free", "kind": "no_collisions" }],
        "components": [{ "part": "motor", "component": MOTOR }] });
    let plan: SubmitPlanInput = serde_json::from_value(plan).unwrap();
    let planned = |bench: &mut Bench| {
        let checks = bench.path.verify(&plan, Depth::Full, None).checks;
        let motor = checks.into_iter().find(|check| check.id == "layout.motor");
        motor.unwrap().detail
    };

    let mut bench = started();
    make(&mut bench, "motor_mount", motor.clone());
    assert_eq!(held(&bench, "motor"), None);
    // Nowhere yet, so the layout still proposes one.
    assert_eq!(slot(&mut bench, "motor")["proposed"], MOTOR);
    bench.done("place_part", stands(0.0));
    assert_eq!(held(&bench, "motor").as_deref(), Some(MOTOR));
    assert_eq!(planned(&mut bench), None);
    assert_eq!(bench.broken(), Vec::<String>::new());
    let full = slot(&mut bench, "motor");
    assert_eq!(
        (&full["component"], &full["in"]),
        (&json!(MOTOR), &json!("motor_mount"))
    );
    // No second one goes in beside it.
    let mut second = slot_input(bench.state().layout().slot("motor").unwrap());
    second.insert("component".into(), json!(MOTOR));
    let err = bench.refused("place_part", json!(second));
    assert!(
        err.message.contains("motor_mount brings"),
        "{}",
        err.message
    );
    // The slot follows a longer wheelbase, and the mount with it.
    bench.done(
        "set_parameter",
        json!({ "name": "wheelbase", "value": "257 mm" }),
    );
    assert_eq!(held(&bench, "motor").as_deref(), Some(MOTOR));

    // Beside it the slot is empty, says why and proposes no other one.
    bench.done("place_part", stands(3.0));
    assert_eq!(held(&bench, "motor"), None);
    let empty = slot(&mut bench, "motor");
    assert_eq!(
        empty["beside"],
        format!("{MOTOR} in motor_mount: it stands 3 mm beside the slot")
    );
    let says = |bench: &mut Bench, why: &str, mend: &str| {
        let said = planned(bench).unwrap();
        let wants = format!("motor_mount holds {MOTOR}, but not at motor: {why}");
        assert!(said.starts_with(&wants) && said.ends_with(mend), "{said}");
    };
    says(
        &mut bench,
        "it stands 3 mm beside the slot. ",
        r#"with {"offset_mm":[{"expr":"-wheelbase / 2 + drive_centre"},{"expr":"motor_l / 2"},0]}"#,
    );
    let mut round = stands(0.0);
    round["turn_deg"] = json!([0, 0, 180]);
    bench.done("place_part", round);
    let mend = r#"{"expr":"motor_l / 2"},0],"turn_deg":[0,0,0]}"#;
    says(&mut bench, "it is turned another way", mend);
    // On a side of the foot nobody knows where it is, and no other place for
    // the mount changes that.
    let on = |face: &str| json!({ "part": "motor_mount", "id": "motor", "set": { "on": { "face": face } } });
    bench.done("set_feature", on("foot.side[outline.north]"));
    says(&mut bench, "it lies on a face", "or such a face");
    bench.done("set_feature", on("wall.start"));
    bench.done("place_part", stands(3.0));
    assert_eq!(
        (empty.get("component"), empty.get("proposed")),
        (None, None)
    );

    // The servo of a servo mount lies on its side, and the layout has it
    // upright.
    make(&mut bench, "servo_mount", json!({}));
    bench.done(
        "place_part",
        json!({ "part": "servo_mount", "on": { "skeleton": "servo_bay" }, "intent": "In its room" }),
    );
    let servo = slot(&mut bench, "servo");
    let beside = servo["beside"].as_str().unwrap();
    assert!(
        beside.ends_with("in servo_mount: it is turned another way than the slot has it"),
        "{beside}"
    );
    assert_eq!(servo.get("proposed"), None);

    // The one that stood there by itself goes out as the mount comes.
    let mut bench = started();
    bench.filled(&["motor"]);
    make(&mut bench, "motor_mount", motor);
    let put = bench.done("place_part", stands(0.0));
    assert_eq!(slot_notes(&put), [("SLOT_BROUGHT", "motor")]);
    assert!(bench.state().part("motor").is_none());
    assert_eq!(held(&bench, "motor").as_deref(), Some(MOTOR));
}

/// A battery that was moved to bring the weight forward keeps its slot, and
/// the slot says how far it is from there.
#[test]
fn a_component_that_was_moved_out_of_its_slot_says_so() {
    for id in [RC_CAR, SUSPENSION_CAR] {
        let mut bench = Bench::started_from(id);
        let slots = bench.state().layout().slots.clone();
        let proposed = slots.iter().filter(|slot| slot.proposed.is_some());
        let ids: Vec<&str> = proposed.map(|slot| slot.id.as_str()).collect();
        bench.filled(&ids);
        let moved = |bench: &Bench| {
            let values = bench.state().params().evaluate();
            let moved = bench.state().layout().moved(bench.state(), &values);
            let told = moved
                .iter()
                .map(|(id, why)| (id.to_string(), why.to_string()));
            told.collect::<Vec<_>>()
        };
        assert_eq!(moved(&bench), [], "{id}");
        let ahead = json!({ "place": "battery", "by_mm": [119, 0, 0] });
        bench.done("nudge_part", ahead);
        let says = "it stands 119 mm beside the slot".to_string();
        assert_eq!(moved(&bench), [("battery".to_string(), says.clone())]);
        let summary = bench.done("get_model_summary", json!({})).measure;
        let battery = &summary["layout"]["slots"]["battery"];
        assert_eq!(battery["moved"], says);
        assert!(battery["component"].is_string());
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

    // The length of what stands in a slot follows too.
    let mut bench = Bench::started_from(SUSPENSION_CAR);
    bench.done(
        "rename_parameter",
        json!({ "name": "drive_shaft_l", "to": "bone_l" }),
    );
    assert_eq!(bench.broken(), Vec::<String>::new());
    let slot = bench.state().layout().slot("drive_shaft_left").unwrap();
    assert_eq!(slot.length.as_deref(), Some("bone_l"));
    let summary = bench.done("get_model_summary", json!({}));
    let place = &summary.measure["layout"]["slots"]["drive_shaft_left"]["place"];
    let place = place.as_str().unwrap();
    assert!(place.ends_with(", length bone_l"), "{place}");
}

/// What a project that starts from `layout` holds, as the window's mocked core
/// reads it.
fn recorded(layout: &str) -> Value {
    use acw_tools::assembly::element_input;
    use acw_tools::interfaces::interface_input;
    let bench = Bench::started_from(layout);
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
                    "input": slot_input(slot) })
        })
        .collect();
    json!({
        "one_to": state.one_to(),
        "parameters": parameters, "skeleton": skeleton, "interfaces": interfaces,
        "plan": state.plan(),
        "layout": { "name": layout.name, "slots": slots, "rules": layout.rules,
                    "sources": layout.sources },
    })
}

/// The window's mocked core offers and starts from the layouts as the core
/// does: it reads them from a file this test writes.
#[test]
fn the_ui_mock_has_the_core_s_layouts() {
    let library = acw_rules::component::builtin().unwrap();
    let offers = |language| json!(layouts::offers(language, &empty(), &library).unwrap());
    let started: serde_json::Map<_, _> = layouts()
        .iter()
        .map(|file| (file.id.clone(), recorded(&file.id)))
        .collect();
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

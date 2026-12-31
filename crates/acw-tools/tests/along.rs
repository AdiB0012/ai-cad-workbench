//! ACW-269 (F-404, F-407, F-209): a build around bought parts that also adds
//! the ready-made mounts for them, on the command path. A mount brings its
//! motor along, so that one counts as the plan's, and there are never two.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, ProjectState, Transactions, carried};
use acw_print::Catalog;
use acw_tools::tools::submit_plan::SubmitPlanInput;
use acw_tools::verify::{Depth, Status};
use acw_tools::{
    CommandPath, Confirmation, Context, CoreExecutor, Envelope, ErrorCode, Geometry, MemoryLog,
    Phase, Registry, Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-31T10:00:00Z";
const MOTOR: &str = "mabuchi-rs-540sh";
const SERVO: &str = "hitec-hs-422";
const BATTERY: &str = "gens-ace-redline-2s-5000";

/// Only where things stand is looked at here, so no shape is built.
struct NoWorker;

impl Geometry for NoWorker {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let all = request["features"].as_array().unwrap();
        let bought = |one: &Value| {
            (
                one["id"].as_str().unwrap().to_string(),
                json!({ "volume_mm3": 9.0 }),
            )
        };
        let held: serde_json::Map<String, Value> = all.iter().map(bought).collect();
        let made = all.iter().map(|one| {
            let id = one["id"].as_str().unwrap();
            json!({ "id": id, "faces_made": [format!("{id}.start"), format!("{id}.end")] })
        });
        let mut bodies = json!({});
        if all.iter().any(|one| one["type"] == "extrude") {
            bodies["main"] = json!({ "volume_mm3": 1000.0, "names": {}, "bbox_mm": {
                "min": [-30.0, -30.0, 0.0], "max": [30.0, 30.0, 5.0], "size": [60.0, 60.0, 5.0] } });
        }
        Ok(
            json!({ "part": request["part"], "bodies": bodies, "standard_parts": held,
                   "features": made.collect::<Vec<_>>(), "references": [] }),
        )
    }

    fn query(&mut self, _: &Value) -> Result<Value, ToolError> {
        Err(ToolError::new(
            ErrorCode::WorkerCrashed,
            "nothing to measure",
        ))
    }
}

struct Bench {
    path: CommandPath,
}

impl Bench {
    /// A project with a deck to stand on and a bay for a battery.
    fn new() -> Self {
        let catalog = Catalog::builtin().unwrap();
        let selection = catalog.default_selection("bambu-lab-p1s").unwrap();
        let target = serde_json::to_value(catalog.resolve(&selection).unwrap()).unwrap();
        let mut state = ProjectState::new();
        let change = ChangeSet::default().set_target("pla", target);
        state
            .apply(&change.set_default_target(Some("pla")))
            .unwrap();
        let path = CommandPath::new(
            Registry::new(),
            Box::new(CoreExecutor),
            Box::new(NoWorker),
            Transactions::new(state, 1),
        );
        let mut bench = Self { path };
        for (tool, input) in [
            (
                "set_parameter",
                json!({ "name": "deck_h", "value": "10 mm" }),
            ),
            (
                "set_skeleton",
                json!({ "name": "deck", "plane": { "plane": "XY", "offset_mm": { "expr": "deck_h" } } }),
            ),
            (
                "set_skeleton",
                json!({ "name": "bay", "space": { "from_mm": [-80, -30, 10], "to_mm": [80, 30, 45] } }),
            ),
        ] {
            bench.by_hand(tool, input);
        }
        bench
    }

    /// The user's own edit, with their click.
    fn by_hand(&mut self, tool: &str, input: Value) -> Envelope {
        let based_on = self.path.transactions().revision();
        let user = Context::user();
        let click = self.path.user_clicked(&user, tool, &input);
        let request = Request {
            tool,
            input: &input,
            confirmation: click.as_ref(),
            at: AT,
        };
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        };
        let envelope = self.path.hand(request, tool, based_on, &mut sinks);
        assert!(envelope.ok, "{tool}: {:?}", envelope.error);
        envelope
    }

    fn begin(&mut self) {
        let agent = Context::agent(Phase::Act);
        let revision = self.path.transactions().revision();
        let log = &mut MemoryLog::default();
        self.path.begin(&agent, revision, AT, log).unwrap();
    }

    /// Takes the open build into the project.
    fn accept(&mut self) {
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        };
        let user = Context::user();
        self.path.accept(&user, "Build", AT, &mut sinks).unwrap();
    }

    /// A call of the assistant in the open build, without a click.
    fn asks(&mut self, tool: &str, input: Value) -> Envelope {
        self.asks_with(tool, input, None)
    }

    fn asks_with(&mut self, tool: &str, input: Value, click: Option<&Confirmation>) -> Envelope {
        let request = Request {
            tool,
            input: &input,
            confirmation: click,
            at: AT,
        };
        let agent = Context::agent(Phase::Act);
        let envelope = self.path.call(&agent, request, &mut MemoryLog::default());
        self.path.registry().conforms(tool, &envelope).unwrap();
        envelope
    }

    fn done(&mut self, tool: &str, input: Value) -> Envelope {
        let envelope = self.asks(tool, input);
        assert!(envelope.ok, "{tool}: {:?}", envelope.error);
        envelope
    }

    fn refused(&mut self, tool: &str, input: Value) -> ToolError {
        let envelope = self.asks(tool, input);
        assert!(!envelope.ok, "{tool} went through");
        envelope.error.unwrap()
    }

    /// Adds the ready-made part `kind`, under its own name.
    fn mount(&mut self, kind: &str, values: Value) {
        let input = json!({ "ready_part": kind, "part": kind, "values": values });
        self.done("add_ready_part", input);
    }

    fn view(&self) -> &ProjectState {
        self.path.transactions().view()
    }

    /// What Verify says of the plan's component at `part`: nothing where it
    /// is as planned.
    fn wrong(&mut self, plan: &SubmitPlanInput, part: &str) -> Option<String> {
        let checks = self.path.verify(plan, Depth::Full, None).checks;
        let id = format!("layout.{part}");
        let check = checks.into_iter().find(|check| check.id == id);
        check.unwrap().detail
    }

    /// Every component that stands in the model by itself.
    fn alone(&self) -> Vec<String> {
        let all = carried::all(self.view());
        all.map(|one| one.part.to_string()).collect()
    }
}

fn plan(components: Value) -> SubmitPlanInput {
    let plan = json!({ "steps": ["Build round them"],
        "assertions": [{ "id": "free", "kind": "no_collisions" }],
        "components": components });
    serde_json::from_value(plan).unwrap()
}

/// The numbers that a message gives for `place_part`.
fn numbers(said: &str) -> Value {
    let (from, to) = (said.find('{').unwrap(), said.find('}').unwrap());
    let to = said[to..]
        .find("]}")
        .map_or(said.rfind('}').unwrap(), |at| to + at + 1);
    serde_json::from_str(&said[from..=to]).unwrap()
}

/// `patch` over `call`.
fn with(mut call: Value, patch: &Value) -> Value {
    for (key, value) in patch.as_object().unwrap() {
        call[key] = value.clone();
    }
    call
}

fn codes(envelope: &Envelope) -> Vec<&str> {
    let slots = envelope.warnings.iter().map(|one| one.code.as_str());
    slots.filter(|code| code.starts_with("SLOT_")).collect()
}

fn said<'e>(envelope: &'e Envelope, code: &str) -> &'e str {
    let mut all = envelope.warnings.iter();
    let one = all.find(|one| one.code == code).unwrap();
    one.message.as_deref().unwrap()
}

/// The motor of the plan stands level, its shaft to the left, and the mount
/// stands on the deck.
fn motor_mount(patch: Value) -> Value {
    let call = json!({ "part": "motor_mount", "on": { "skeleton": "deck" },
                       "intent": "It holds the motor" });
    with(call, &patch)
}

/// ACW-269: the plan has the motor by itself, and the build adds the mount that
/// brings it along. That one is the plan's, once it stands there, and until
/// then the check says with which numbers.
#[test]
fn a_motor_in_its_mount_is_the_plans() {
    let mut bench = Bench::new();
    bench.begin();
    let along_x = plan(json!([{ "part": "motor", "component": MOTOR,
                                "at_mm": [40, 5, 40], "turn_deg": [0, 90, 0] }]));
    let missing = bench.wrong(&along_x, "motor").unwrap();
    assert!(
        missing.contains("put it there with place_part"),
        "{missing}"
    );
    // A mount that stands nowhere holds nothing anywhere.
    bench.mount("motor_mount", json!({ "motor": MOTOR }));
    let missing = bench.wrong(&along_x, "motor").unwrap();
    assert!(missing.contains("does not stand at a place"), "{missing}");

    let up = json!({ "expr": "deck_h / 10" });
    bench.done(
        "place_part",
        motor_mount(json!({ "offset_mm": [0, 0, up] })),
    );
    let why = bench.wrong(&along_x, "motor").unwrap();
    let turned = "motor_mount holds mabuchi-rs-540sh, but turned another way than the plan has \
                  motor. Put motor_mount right with place_part, on deck as before, with ";
    assert!(why.starts_with(turned), "{why}");
    let right = json!({ "offset_mm": [40, 5, { "expr": "deck_h / 10 + 5.1 mm" }],
                        "turn_deg": [0, 0, 90] });
    assert_eq!(numbers(&why), right);
    bench.done("place_part", motor_mount(right.clone()));
    assert_eq!(bench.wrong(&along_x, "motor"), None);

    // Beside its place, and turned as it should be.
    let beside = with(right.clone(), &json!({ "offset_mm": [40, 0, 6.5] }));
    bench.done("place_part", motor_mount(beside));
    let why = bench.wrong(&along_x, "motor").unwrap();
    assert!(
        why.contains("5.016 mm beside where the plan has motor"),
        "{why}"
    );
    // All that the call needs, since it replaces the place.
    let there = json!({ "offset_mm": [40, 5, 6.1], "turn_deg": [0, 0, 90] });
    assert_eq!(numbers(&why), there);
    bench.done("place_part", motor_mount(there));
    assert_eq!(bench.wrong(&along_x, "motor"), None);
    let by_axis = json!({ "anchor": { "axis": "Z" }, "offset_mm": [38, 5, 6.1],
                          "turn_deg": [0, 0, 90] });
    bench.done("place_part", motor_mount(by_axis));
    let why = bench.wrong(&along_x, "motor").unwrap();
    let there = json!({ "anchor": { "axis": "Z" }, "offset_mm": [40, 5, 6.1],
                        "turn_deg": [0, 0, 90] });
    assert_eq!(numbers(&why), there);
    bench.done("place_part", motor_mount(there));
    assert_eq!(bench.wrong(&along_x, "motor"), None);

    // Upright, as the maker draws it, no turn of the mount helps.
    let upright = plan(json!([{ "part": "motor", "component": MOTOR, "at_mm": [40, 5, 40] }]));
    let why = bench.wrong(&upright, "motor").unwrap();
    assert!(
        why.contains("Where it cannot hold it that way, leave motor_mount"),
        "{why}"
    );
    assert!(why.ends_with("tell the user, whose plan it is"), "{why}");
}

/// Each component that is brought along is for one of the plan's, and one that
/// stood there before the build is for none it does not stand at.
#[test]
fn two_motors_of_a_plan_need_two_mounts() {
    let mut bench = Bench::new();
    let left = json!({ "part": "left", "component": MOTOR, "at_mm": [0, 40, 40],
                       "turn_deg": [90, 0, 0] });
    let right = with(
        left.clone(),
        &json!({ "part": "right", "at_mm": [0, -40, 40] }),
    );
    let both = plan(json!([left, right]));
    bench.begin();
    bench.mount("motor_mount", json!({ "motor": MOTOR }));
    bench.done(
        "place_part",
        motor_mount(json!({ "offset_mm": [0, -39, 6.1] })),
    );
    let near = bench.wrong(&both, "right").unwrap();
    assert!(
        near.contains("1 mm beside where the plan has right"),
        "{near}"
    );
    let missing = bench.wrong(&both, "left").unwrap();
    assert!(
        missing.contains("does not stand at a place left"),
        "{missing}"
    );
    bench.done(
        "place_part",
        motor_mount(json!({ "offset_mm": [0, -40, 6.1] })),
    );
    assert_eq!(bench.wrong(&both, "right"), None);
    let missing = bench.wrong(&both, "left").unwrap();
    assert!(
        missing.contains("does not stand at a place left"),
        "{missing}"
    );
    bench.accept();

    // The one the project has is not to be moved for a new one.
    bench.begin();
    let more = plan(
        json!([{ "part": "third", "component": MOTOR, "at_mm": [0, 0, 40],
                             "turn_deg": [90, 0, 0] }]),
    );
    let missing = bench.wrong(&more, "third").unwrap();
    assert!(
        missing.contains("does not stand at a place third"),
        "{missing}"
    );
}

/// A battery stands on the floor of its tray, and that is where it stands in
/// its room, while it fits in.
#[test]
fn a_battery_in_its_tray_fills_its_bay() {
    let mut bench = Bench::new();
    bench.begin();
    let bay = plan(json!([{ "part": "battery", "component": BATTERY, "space": "bay" }]));
    bench.mount("battery_tray", json!({ "battery": BATTERY }));
    let tray = |up: f64| {
        json!({ "part": "battery_tray", "on": { "skeleton": "bay" },
                                 "offset_mm": [0, 0, up], "intent": "In its bay" })
    };
    bench.done("place_part", tray(0.0));
    assert_eq!(bench.wrong(&bay, "battery"), None);
    // Lifted out of its bay, it is not where the user approved it.
    bench.done("place_part", tray(20.0));
    let why = bench.wrong(&bay, "battery").unwrap();
    assert!(why.contains("in battery_tray stands out of bay"), "{why}");
}

/// The ready-made mount holds a servo on its side. A plan that has it upright
/// cannot be met with it, and the check says so instead of sending the
/// assistant round again.
#[test]
fn a_servo_on_its_side_is_said_to_be_so() {
    let mut bench = Bench::new();
    bench.begin();
    let upright = plan(json!([{ "part": "servo", "component": SERVO, "at_mm": [0, 0, 40] }]));
    bench.mount("servo_mount", json!({ "servo": SERVO }));
    let place =
        json!({ "part": "servo_mount", "on": { "skeleton": "deck" }, "intent": "It steers" });
    bench.done("place_part", place);
    let why = bench.wrong(&upright, "servo").unwrap();
    assert!(
        why.contains("turned another way than the plan has servo"),
        "{why}"
    );
    assert!(
        why.contains("leave servo_mount as it stands, place no second"),
        "{why}"
    );
}

/// ACW-269: the assistant puts the motor first and its mount after that. The
/// motor by itself goes out then, and no other one goes there.
#[test]
fn a_mount_takes_the_place_of_the_motor_by_itself() {
    let mut bench = Bench::new();
    let motor = json!({ "part": "motor", "component": MOTOR, "on": { "skeleton": "deck" },
                        "offset_mm": [0, 0, 30], "turn_deg": [90, 0, 0],
                        "intent": "It drives the car" });
    let right = json!({ "offset_mm": [0, 0, 6.1] });
    bench.begin();
    bench.done("place_part", motor.clone());
    bench.mount("motor_mount", json!({ "motor": MOTOR }));
    // Beside it there are two, and the note says how to come to one.
    let put = bench.done(
        "place_part",
        motor_mount(json!({ "offset_mm": [0, 3, 6.1] })),
    );
    assert_eq!(codes(&put), ["SLOT_TWICE"]);
    let note = said(&put, "SLOT_TWICE");
    assert_eq!(numbers(note), right, "{note}");
    assert!(note.contains("motor then goes out by itself"), "{note}");
    assert_eq!(bench.alone(), ["motor"]);

    let put = bench.done("place_part", motor_mount(right.clone()));
    assert_eq!(codes(&put), ["SLOT_BROUGHT"]);
    assert!(said(&put, "SLOT_BROUGHT").contains("nothing is to be put back"));
    assert!(put.affected.contains(&"motor".to_string()));
    assert_eq!(bench.alone(), [""; 0]);
    let err = bench.refused("place_part", motor.clone());
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert!(
        err.message.contains("motor_mount brings"),
        "{}",
        err.message
    );
    assert!(err.message.contains("that one counts"), "{}", err.message);
    // Another motor elsewhere is one more.
    let far = json!({ "part": "other", "offset_mm": [0, 90, 30] });
    assert_eq!(
        codes(&bench.done("place_part", with(motor.clone(), &far))),
        [""; 0]
    );
    assert_eq!(bench.alone(), ["other"]);

    // What the project had is the user's to take out.
    let mut bench = Bench::new();
    bench.by_hand("place_part", motor);
    bench.begin();
    bench.mount("motor_mount", json!({ "motor": MOTOR }));
    let put = bench.done("place_part", motor_mount(right));
    assert_eq!(codes(&put), ["SLOT_TWICE"]);
    let note = said(&put, "SLOT_TWICE");
    assert!(note.contains("which the user confirms"), "{note}");
    assert_eq!(bench.alone(), ["motor"]);
}

/// What the plan asserts of the motor holds for the one in the mount too, which
/// has no part of its own: how it goes together is asked of the mount, and its
/// own sizes are measured as if it stood there by itself.
#[test]
fn what_the_plan_says_of_the_motor_is_measured_on_the_one_in_the_mount() {
    let mut bench = Bench::new();
    let motor = json!({ "part": "motor", "component": MOTOR, "at_mm": [0, 0, 40],
                        "turn_deg": [90, 0, 0], "held_by": "motor_mount" });
    let about = |motor: &Value| -> SubmitPlanInput {
        serde_json::from_value(json!({
            "summary": "A mount", "steps": ["All of it"], "components": [motor],
            "assertions": [
                { "id": "free", "kind": "no_collisions", "part": "motor" },
                { "id": "goes_in", "kind": "can_be_assembled", "part": "motor" },
                { "id": "high", "kind": "position", "part": "motor", "place": "motor",
                  "axis": "Z", "min_mm": 39.9, "max_mm": 40.1 },
            ],
        }))
        .unwrap()
    };
    let plan = about(&motor);
    let said = |bench: &mut Bench, plan: &SubmitPlanInput, id: &str| {
        let checks = bench.path.verify(plan, Depth::Full, None).checks;
        let check = checks.into_iter().find(|check| check.id == id).unwrap();
        (check.status, check.detail.unwrap_or_default())
    };
    bench.begin();
    let nowhere = "there is no part \"motor\"";
    assert!(said(&mut bench, &plan, "free").1.contains(nowhere));
    bench.mount("motor_mount", json!({ "motor": MOTOR }));
    bench.done(
        "place_part",
        motor_mount(json!({ "offset_mm": [0, 0, 6.1] })),
    );
    assert_eq!(said(&mut bench, &plan, "layout.motor").0, Status::Passed);
    for id in ["free", "high"] {
        let (status, why) = said(&mut bench, &plan, id);
        assert_eq!(status, Status::Passed, "{id}: {why}");
    }
    // The mount is looked at, which takes a worker.
    let (status, why) = said(&mut bench, &plan, "goes_in");
    assert_eq!(status, Status::Unchecked, "{why}");
    assert!(why.starts_with("motor_mount could not"), "{why}");
    // After a call that moved the mount, they count as about it.
    let moved = ["motor_mount".to_string()];
    let checks = bench
        .path
        .verify(&plan, Depth::Quick, Some(&moved))
        .checks
        .len();
    assert_eq!(checks, 3);

    // The user hears that another part holds it than they approved.
    let floor = about(&with(motor, &json!({ "held_by": "floor" })));
    let (status, why) = said(&mut bench, &floor, "layout.motor");
    assert_eq!(status, Status::Warned);
    assert!(why.contains("the plan has floor hold it"), "{why}");
}

/// A mount of the assistant's own that has the motor as a feature takes its
/// place too. Another part's holes can only be for one that stands by itself,
/// so what the core says about those can be done.
#[test]
fn holes_of_another_part_keep_the_motor_by_itself() {
    let mut bench = Bench::new();
    let motor = json!({ "part": "motor", "component": MOTOR, "on": { "skeleton": "deck" },
                        "offset_mm": [0, 0, 5], "intent": "It drives the car" });
    let drill = json!({ "part": "floor", "id": "screws", "kind": "clearance", "size": "M3",
                        "on": { "face": "plate.end" }, "at": { "component": "motor", "item": "mount.holes" },
                        "depth_mm": "through", "intent": "The motor's screws" });
    let own = |bench: &mut Bench, part: &str| {
        bench.done("create_part", json!({ "part": part }));
        let outline = json!({ "part": part, "id": "outline", "on": { "plane": "XY" },
                              "entities": [{ "id": "edge", "circle": { "centre_mm": [0, 0],
                                             "d_mm": 60 } }], "intent": "Round" });
        bench.done("add_sketch", outline);
        let plate = json!({ "part": part, "id": "plate", "profile": "outline",
                            "distance_mm": 5, "operation": "new", "intent": "The plate" });
        bench.done("add_extrude", plate);
    };
    bench.begin();
    bench.done("place_part", motor.clone());
    own(&mut bench, "wall");
    let held = json!({ "part": "wall", "id": "held", "component": MOTOR,
                       "on": { "face": "plate.end" }, "at_mm": [0, 0], "intent": "The motor" });
    bench.done("add_component", held.clone());
    let place = |part: &str| json!({ "part": part, "on": { "skeleton": "deck" }, "intent": "It stands here" });
    let put = bench.done("place_part", place("wall"));
    assert_eq!(codes(&put), ["SLOT_BROUGHT"]);
    let note = said(&put, "SLOT_BROUGHT");
    assert!(note.contains("take held out of wall"), "{note}");
    own(&mut bench, "floor");
    bench.done("place_part", place("floor"));
    let err = bench.refused("place_part", motor.clone());
    assert!(
        err.message.contains("take held out of wall first"),
        "{}",
        err.message
    );
    // So it goes: the wall lets go of it, and the floor is drilled for it.
    bench.done("delete_feature", json!({ "part": "wall", "id": "held" }));
    bench.done("place_part", motor);
    bench.done("add_hole", drill);
    assert_eq!(bench.alone(), ["motor"]);

    // The other way round the note names the holes, and what it says works.
    let put = bench.done("add_component", held);
    assert_eq!(codes(&put), ["SLOT_TWICE"]);
    let note = said(&put, "SLOT_TWICE");
    assert!(
        note.contains(
            "screws of floor is drilled for that one. Keep it, and take held out of wall"
        ),
        "{note}"
    );
    bench.done("delete_feature", json!({ "part": "wall", "id": "held" }));
    assert_eq!(bench.alone(), ["motor"]);
}

/// Two wheels alike on one axle are two, wherever along it they stand.
#[test]
fn two_alike_on_one_axle_stay_two() {
    let mut bench = Bench::new();
    let axle = json!({ "name": "axle", "axis": { "axis": "Y", "through_mm": [0, 0, 30] } });
    bench.by_hand("set_skeleton", axle);
    bench.begin();
    let held = json!({ "part": "motor", "component": MOTOR, "on": { "skeleton": "axle" },
                       "anchor": { "axis": "Z" }, "offset_mm": [0, 80, 0], "intent": "Left" });
    bench.done("place_part", held);
    bench.mount("motor_mount", json!({ "motor": MOTOR }));
    let put = bench.done(
        "place_part",
        motor_mount(json!({ "offset_mm": [0, 0, 6.1] })),
    );
    assert_eq!(codes(&put), [""; 0]);
    assert_eq!(bench.alone(), ["motor"]);
}

/// ACW-269 (F-209): what the build made itself goes without a click, and what
/// the project has waits for one, also under a name the build gave again.
#[test]
fn a_part_of_the_open_build_goes_without_a_click() {
    let agent = Context::agent(Phase::Act);
    let mut bench = Bench::new();
    let out = json!({ "part": "bracket" });
    let make = |bench: &mut Bench| {
        bench.done("create_part", json!({ "part": "bracket" }));
        let place = json!({ "part": "bracket", "on": { "skeleton": "deck" }, "intent": "On it" });
        bench.done("place_part", place);
    };
    bench.begin();
    make(&mut bench);
    assert_eq!(bench.path.confirm_needed(&agent, "delete_part", &out), None);
    let gone = bench.done("delete_part", out.clone());
    assert_eq!(gone.measure["places_removed"], json!(["bracket"]));
    assert!(bench.view().part("bracket").is_none());
    make(&mut bench);
    bench.accept();

    let needed = |bench: &Bench, input: &Value| {
        let needed = bench.path.confirm_needed(&agent, "delete_part", input);
        needed.is_some()
    };
    bench.begin();
    assert!(needed(&bench, &out));
    let err = bench.refused("delete_part", out.clone());
    assert_eq!(err.code, ErrorCode::Denied);
    let click = bench.path.user_clicked(&agent, "delete_part", &out);
    assert!(
        bench
            .asks_with("delete_part", out.clone(), click.as_ref())
            .ok
    );
    // A new part at a place the project has would take that place along.
    bench.done("create_part", json!({ "part": "plate" }));
    let new = json!({ "part": "plate" });
    assert!(!needed(&bench, &new));
    let there = json!({ "part": "plate", "place": "bracket", "on": { "skeleton": "deck" },
                        "intent": "Instead of it" });
    bench.done("place_part", there);
    assert!(needed(&bench, &new));
    // So would the same part, made again.
    bench.accept();
    bench.begin();
    assert!(needed(&bench, &new));
}

/// What a ready-made part brings is said before it is planned, and where: a
/// plan with those numbers has the motor where the mount will hold it.
#[test]
fn a_ready_made_part_says_what_it_brings() {
    let mut bench = Bench::new();
    let all = bench.by_hand("find_ready_parts", json!({}));
    let all = all.measure["ready_parts"].as_array().unwrap().clone();
    let with_note = all.iter().filter(|one| one.get("note").is_some());
    let with_note: Vec<&str> = with_note.map(|one| one["id"].as_str().unwrap()).collect();
    let holds = [
        "motor_mount",
        "servo_mount",
        "wishbone",
        "differential_housing",
        "battery_tray",
    ];
    assert_eq!(with_note, [&holds[..], &["electronics_box"]].concat());
    let ask = json!({ "ready_part": "motor_mount", "values": { "motor": MOTOR } });
    let one = bench.by_hand("find_ready_parts", ask).measure["ready_parts"][0].clone();
    assert!(
        one["note"]
            .as_str()
            .unwrap()
            .starts_with("It brings its motor along")
    );
    let brings = &one["brings"][0];
    assert_eq!(brings["component"], MOTOR);
    let planned = json!({ "part": "motor", "component": MOTOR, "at_mm": brings["at_mm"],
                          "turn_deg": brings["turn_deg"], "held_by": "motor_mount" });
    bench.begin();
    bench.mount("motor_mount", json!({ "motor": MOTOR }));
    bench.done(
        "place_part",
        motor_mount(json!({ "offset_mm": [0, 0, { "expr": "-deck_h" }] })),
    );
    assert_eq!(bench.wrong(&plan(json!([planned])), "motor"), None);
    for (kind, of) in [("servo_mount", SERVO), ("battery_tray", BATTERY)] {
        let one = bench.done("find_ready_parts", json!({ "ready_part": kind }));
        assert_eq!(one.measure["ready_parts"][0]["brings"][0]["component"], of);
    }
}

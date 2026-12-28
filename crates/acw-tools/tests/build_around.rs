//! ACW-124 (F-404, F-407): the motor and the battery have their places on the
//! skeleton first, and a chassis is built around them, on the command path. A
//! stand-in answers for the worker, so what is checked here is what the app
//! asks it, what the project holds, and what follows when something moves.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use acw_core::rebuild::part_request;
use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, ProjectState, Transactions};
use acw_print::Catalog;
use acw_tools::mass::Missing;
use acw_tools::tools::submit_plan::SubmitPlanInput;
use acw_tools::verify::{Check, Depth, Status};
use acw_tools::{
    Actor, CommandPath, Context, CoreExecutor, Envelope, ErrorCode, Geometry, MemoryLog, Phase,
    Registry, Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-28T10:00:00Z";
const MOTOR: &str = "hobbywing-quicrun-3652sl-g2";
const OTHER: &str = "mabuchi-rs-540sh";
const BATTERY: &str = "gens-ace-redline-2s-5000";
const SHOCK: &str = "rc4wd-king-dual-spring-110";

type Shared<T> = Arc<Mutex<T>>;

/// A stand-in for the worker: an extrude makes a plate of 160 by 160 mm that
/// lies on its plane, a hole its walls. It lists the parts it rebuilds and
/// what it is asked, and answers `mounting` with what it was told. What two
/// parts share is `shared`, and without it the worker cannot compare them.
/// `far` has where the far eye of each shock it built stood.
#[derive(Clone, Default)]
struct Kernel {
    rebuilt: Shared<Vec<String>>,
    asked: Shared<Vec<Value>>,
    mounting: Shared<Value>,
    shared: Shared<Option<Value>>,
    far: Shared<Vec<f64>>,
}

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let part = request["part"].as_str().unwrap().to_string();
        self.rebuilt.lock().unwrap().push(part.clone());
        let mut bodies = json!({});
        let mut bought = json!({});
        let mut made = Vec::new();
        for feature in request["features"].as_array().unwrap() {
            let id = feature["id"].as_str().unwrap();
            let names: Vec<String> = match feature["type"].as_str().unwrap() {
                "extrude" => {
                    bodies["main"] = json!({ "volume_mm3": 1000.0, "names": {}, "bbox_mm": {
                        "min": [-80.0, -80.0, -3.0], "max": [80.0, 80.0, 0.0],
                        "size": [160.0, 160.0, 3.0] } });
                    vec![format!("{id}.start"), format!("{id}.end")]
                }
                "component" => {
                    if let Some(holes) = feature["solid"]["holes"].as_array()
                        && let Some(far) = holes.iter().find(|hole| hole["id"] == "m2")
                    {
                        let far = far["at_mm"][0].as_f64().unwrap();
                        self.far.lock().unwrap().push(far);
                    }
                    bought[id] = json!({ "names": {}, "bbox_mm": {
                        "min": [-18.0, -18.0, 0.0], "max": [18.0, 18.0, 50.0],
                        "size": [36.0, 36.0, 50.0] } });
                    vec![]
                }
                "hole" => (feature["points"].as_array().unwrap().iter())
                    .map(|p| format!("{id}[{}].wall", p["id"].as_str().unwrap()))
                    .collect(),
                _ => vec![],
            };
            made.push(json!({ "id": id, "faces_made": names }));
        }
        Ok(
            json!({ "part": part, "bodies": bodies, "standard_parts": bought,
                   "features": made, "references": [] }),
        )
    }

    fn query(&mut self, request: &Value) -> Result<Value, ToolError> {
        let mut asked = request["measure"].clone();
        asked["part"] = request["part"].clone();
        self.asked.lock().unwrap().push(asked);
        Ok(json!({ "mounting": self.mounting.lock().unwrap().clone() }))
    }

    fn collide(&mut self, request: &Value) -> Result<Value, ToolError> {
        let Some(shared) = self.shared.lock().unwrap().clone() else {
            return Err(ToolError::new(ErrorCode::WorkerCrashed, "the worker died"));
        };
        let pairs = request["pairs"].as_array().unwrap().iter();
        let pairs: Vec<Value> = pairs
            .map(|pair| match pair["b"].is_null() {
                true => json!({ "found": [] }),
                false => json!({ "found": shared }),
            })
            .collect();
        Ok(json!({ "pairs": pairs }))
    }
}

struct Bench {
    path: CommandPath,
    kernel: Kernel,
}

impl Bench {
    /// A project with a parameter `wheelbase`, and planes to stand on.
    fn new() -> Self {
        let kernel = Kernel::default();
        let catalog = Catalog::builtin().unwrap();
        let selection = catalog.default_selection("bambu-lab-p1s").unwrap();
        let target = serde_json::to_value(catalog.resolve(&selection).unwrap()).unwrap();
        let mut state = ProjectState::new();
        let change = ChangeSet::default().set_target("pla", target);
        state
            .apply(&change.set_default_target(Some("pla")))
            .unwrap();
        let mut bench = Self {
            path: CommandPath::new(
                Registry::new(),
                Box::new(CoreExecutor),
                Box::new(kernel.clone()),
                Transactions::new(state, 1),
            ),
            kernel,
        };
        for (tool, input) in [
            (
                "set_parameter",
                json!({ "name": "wheelbase", "value": "200 mm" }),
            ),
            (
                "set_skeleton",
                json!({ "name": "deck", "plane": { "plane": "XY", "offset_mm": 10 } }),
            ),
            (
                "set_skeleton",
                json!({ "name": "rear", "point_mm": [{ "expr": "-wheelbase / 4" }, 0, 10] }),
            ),
        ] {
            bench.done(tool, input);
        }
        bench
    }

    fn hand(&mut self, tool: &str, input: Value) -> Envelope {
        let based_on = self.path.transactions().revision();
        let envelope = self.path.hand(
            Request {
                tool,
                input: &input,
                confirmation: None,
                at: AT,
            },
            tool,
            based_on,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        );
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

    /// Opens a build of the assistant.
    fn begin(&mut self) {
        let revision = self.path.transactions().revision();
        let agent = Context::agent(Phase::Act);
        let log = &mut MemoryLog::default();
        self.path.begin(&agent, revision, AT, log).unwrap();
    }

    /// A call of the assistant in the build that is open.
    fn builds(&mut self, tool: &str, input: &Value) {
        let request = Request {
            tool,
            input,
            confirmation: None,
            at: AT,
        };
        let agent = Context::agent(Phase::Act);
        let envelope = self.path.call(&agent, request, &mut MemoryLog::default());
        assert!(envelope.ok, "{tool}: {:?}", envelope.error);
    }

    /// Takes the open build out again.
    fn reject(&mut self) {
        let agent = Context::agent(Phase::Act);
        let log = &mut MemoryLog::default();
        self.path.reject(&agent, AT, log).unwrap();
    }

    fn state(&self) -> &ProjectState {
        self.path.transactions().state()
    }

    /// The motor on the point at the rear, and the chassis plate under it.
    fn with_chassis(mut self) -> Self {
        self.done("place_part", motor());
        self.done("create_part", json!({ "part": "chassis" }));
        self.done(
            "add_sketch",
            json!({ "part": "chassis", "id": "outline", "on": { "plane": "XY" },
                    "intent": "The plate", "entities": [
                        { "id": "o", "rect": { "centre_mm": [0, 0], "length_mm": 160,
                                               "width_mm": 160 } }] }),
        );
        self.done(
            "add_extrude",
            json!({ "part": "chassis", "id": "plate", "profile": "outline", "distance_mm": 3,
                    "operation": "new", "direction": "reverse", "intent": "It carries all" }),
        );
        self.done(
            "place_part",
            json!({ "part": "chassis", "on": { "skeleton": "deck" } }),
        );
        self
    }

    fn drill(&mut self) -> Envelope {
        self.done("add_hole", drill("motor"))
    }

    /// The points of the motor's holes in the chassis, with the seat they
    /// are given in.
    fn drilled(&self) -> Value {
        let state = self.state();
        let request = part_request(state, "chassis", &state.params().evaluate())
            .unwrap()
            .unwrap();
        let features = request["features"].as_array().unwrap();
        let hole = features.iter().find(|f| f["type"] == "hole").unwrap();
        json!({ "count": hole["points"].as_array().unwrap().len(), "seat": hole["seat"] })
    }

    fn verify(&mut self) -> Vec<Check> {
        let plan: SubmitPlanInput = serde_json::from_value(json!({
            "steps": ["Build around the motor"],
            "assertions": [{ "id": "long", "kind": "size", "part": "chassis", "axis": "X",
                             "min_mm": 160, "max_mm": 160 }]
        }))
        .unwrap();
        self.path.verify(&plan, Depth::Full, None).checks
    }
}

fn motor() -> Value {
    json!({ "part": "motor", "component": MOTOR, "on": { "skeleton": "rear" },
            "intent": "It drives the rear axle" })
}

fn drill(component: &str) -> Value {
    json!({ "part": "chassis", "id": "motor_screws", "intent": "They hold the motor",
            "on": { "face": "plate.start" }, "at": { "component": component },
            "kind": "clearance", "size": "M3" })
}

/// `F-404`: one call puts the component there, with its spec and its place,
/// and one undo takes all of it back.
#[test]
fn one_call_puts_a_component_in_its_place() {
    let mut bench = Bench::new();
    let placed = bench.done("place_part", motor());
    assert_eq!(placed.measure["origin_mm"], json!([-50.0, 0.0, 10.0]));
    // The spec gives its size, and the shaft goes down through what holds it.
    let bbox = &placed.measure["bbox_mm"];
    assert_eq!(bbox["min"], json!([-68.0, -18.0, -5.0]), "{bbox}");
    assert_eq!(bbox["max"], json!([-32.0, 18.0, 62.0]), "{bbox}");
    let of = &placed.measure["component"];
    assert_eq!(of["name"], "Hobbywing QuicRun 3652SL G2 4000KV");
    assert_eq!(of["holes"][0]["thread"], "M3");
    let codes: Vec<&str> = placed.warnings.iter().map(|w| w.code.as_str()).collect();
    assert_eq!(codes, ["COMPONENT_UNMEASURED"]);
    let state = bench.state();
    assert!(state.component(MOTOR).is_some());
    assert_eq!(acw_core::carried::all(state).count(), 1);
    let why = state.part("motor").unwrap()["features"][0]["intent"].clone();
    let why = state.intent(why.as_str().unwrap()).unwrap();
    assert_eq!(why.text, "It drives the rear axle");

    let based_on = bench.path.transactions().revision();
    let mut log = MemoryLog::default();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut log,
    };
    bench
        .path
        .undo(Actor::User, based_on, AT, &mut sinks)
        .unwrap();
    let state = bench.state();
    assert!(state.part("motor").is_none() && state.component(MOTOR).is_none());
    assert_eq!(state.placements().count(), 0);
}

/// A differential turns with its axle, so it stands on an axis of the skeleton
/// and lies along it, wherever the axle goes.
#[test]
fn a_round_component_lies_along_an_axle() {
    let mut bench = Bench::new();
    bench.done(
        "set_skeleton",
        json!({ "name": "rear_axle", "axis": { "axis": "Y",
                "through_mm": [{ "expr": "-wheelbase / 2" }, 0, 32] } }),
    );
    let on_axle = json!({ "part": "differential", "component": OTHER, "anchor": { "axis": "Z" },
                          "on": { "skeleton": "rear_axle" }, "offset_mm": [0, -25, 0] });
    let bbox = bench.done("place_part", on_axle).measure["bbox_mm"].clone();
    // 35.8 mm round the axle, and its 50 mm along it, half on each side.
    for (corner, at) in [("min", [-117.9, -25.0, 14.1]), ("max", [-82.1, 25.0, 49.9])] {
        for (i, at) in at.into_iter().enumerate() {
            let off = bbox[corner][i].as_f64().unwrap() - at;
            assert!(off.abs() < 1e-9, "{corner} {i}: {bbox}");
        }
    }
    let longer = json!({ "name": "wheelbase", "value": "240 mm" });
    assert_eq!(bench.done("set_parameter", longer).moves.len(), 1);
}

/// F-706: it is to buy, once for each place it stands at, and nobody prints
/// it or lays it on a build plate.
#[test]
fn a_component_that_stands_by_itself_is_bought() {
    let mut bench = Bench::new().with_chassis();
    let list = acw_tools::shopping::of(bench.state(), &mut |_| Err(Missing::Empty));
    let printed: Vec<&str> = list.printed.iter().map(|row| row.part.as_str()).collect();
    assert_eq!(printed, ["chassis"]);
    let bought: Vec<(bool, u32)> = (list.bought.iter())
        .map(|row| (row.key.contains(MOTOR), row.count))
        .collect();
    assert_eq!(bought, [(true, 1)]);
    let err = bench.refused(
        "arrange_plates",
        json!({ "pieces": [{ "part": "motor", "count": 1 }] }),
    );
    assert!(err.message.contains("nobody prints it"), "{}", err.message);
}

#[test]
fn what_is_no_place_for_a_component_is_refused() {
    let mut bench = Bench::new().with_chassis();
    for (patch, field, why) in [
        (
            json!({ "part": "chassis" }),
            "component",
            "chassis is a part to make already",
        ),
        (
            json!({ "part": "pack", "component": "no-such-pack" }),
            "component",
            "the library has no component \"no-such-pack\"",
        ),
        (
            json!({ "part": "pack", "on": null }),
            "on",
            "what stands there",
        ),
        (
            json!({ "part": "pack", "anchor": { "face": "pack.mount" } }),
            "anchor.face",
            "stands by its origin",
        ),
        (
            json!({ "part": "pack", "place": "chassis" }),
            "place",
            "is where chassis stands",
        ),
    ] {
        let mut input = motor();
        for (key, value) in patch.as_object().unwrap() {
            input[key] = value.clone();
        }
        input.as_object_mut().unwrap().retain(|_, v| !v.is_null());
        let err = bench.refused("place_part", input);
        assert_eq!(err.code, ErrorCode::InvalidInput);
        assert_eq!(err.field.as_deref(), Some(field), "{}", err.message);
        assert!(err.message.contains(why), "{}", err.message);
    }
    assert!(bench.state().part("pack").is_none());
}

/// F-404: the holes come from the component's mounting interface where it
/// stands, and go along when it moves or the wheelbase does.
#[test]
fn a_mount_in_another_part_follows_the_component() {
    let mut bench = Bench::new().with_chassis();
    let holes = bench.drill();
    assert_eq!(
        holes.measure["holes"],
        json!(["m1", "m2", "m3", "m4", "m5", "m6"])
    );
    // The file says that the motor stands in the project and not in the part.
    let graph = bench.state().part("chassis").unwrap();
    assert_eq!(
        graph["features"][2]["at"],
        json!({ "placed": "motor", "item": "mount.holes" })
    );
    let seat = |x: f64| {
        json!({ "count": 6, "seat": {
        "of": "component", "origin_mm": [x, 0.0, 0.0], "x": [1.0, 0.0, 0.0],
        "normal": [0.0, 0.0, 1.0] } })
    };
    assert_eq!(bench.drilled(), seat(-50.0));

    bench.kernel.rebuilt.lock().unwrap().clear();
    let longer = bench.done(
        "set_parameter",
        json!({ "name": "wheelbase", "value": "240 mm" }),
    );
    assert_eq!(bench.drilled(), seat(-60.0));
    // The motor only moves. The chassis has its holes elsewhere, so it is
    // another version of itself.
    assert_eq!(longer.affected, ["chassis"]);
    assert_eq!(*bench.kernel.rebuilt.lock().unwrap(), ["chassis"]);

    // An edit reads and writes the component by the same word as the tool.
    bench.done(
        "set_feature",
        json!({ "part": "chassis", "id": "motor_screws",
                "set": { "at": { "component": "motor", "item": "mount.holes" } },
                "intent": "As before" }),
    );
    let hole = &bench.state().part("chassis").unwrap()["features"][2];
    assert_eq!(hole["at"]["placed"], "motor");
    assert_eq!(
        acw_tools::edit::to_input(hole)["at"],
        json!({ "component": "motor", "item": "mount.holes" })
    );
}

/// F-407: a component that stands by itself is moved where it stands. Turned
/// inside its part it would be a part to make, and nothing would hold it to
/// its space any more.
#[test]
fn a_component_that_stands_by_itself_is_not_moved_inside_its_part() {
    let mut bench = Bench::new().with_chassis();
    for (field, input) in [
        ("set", json!({ "set": { "turn_deg": 90 } })),
        ("set", json!({ "set": { "offset_mm": 0 } })),
        ("set", json!({ "set": { "reverse": true } })),
        ("suppressed", json!({ "suppressed": true })),
    ] {
        let mut call = json!({ "part": "motor", "id": "motor", "intent": "Turn it" });
        (call.as_object_mut().unwrap()).extend(input.as_object().unwrap().clone());
        let err = bench.refused("set_feature", call);
        assert_eq!(
            err.field.as_deref(),
            Some(field),
            "{input}: {}",
            err.message
        );
        assert!(err.message.contains("place_part"), "{}", err.message);
    }
    // Another motor of the library is still one bought part.
    bench.done(
        "set_feature",
        json!({ "part": "motor", "id": "motor", "set": { "component": OTHER } }),
    );
    let there = acw_core::carried::at(bench.state(), "motor").unwrap();
    assert_eq!(there.component, OTHER);
}

/// F-106: holes never stand where a component was.
#[test]
fn a_component_that_holes_are_drilled_for_stays() {
    let mut bench = Bench::new().with_chassis();
    bench.drill();
    let out = bench.refused("place_part", json!({ "part": "motor" }));
    assert_eq!(out.code, ErrorCode::RefNotFound);
    assert!(
        out.message
            .contains("motor_screws of chassis is drilled for the component at \"motor\""),
        "{}",
        out.message
    );
    // Another motor takes its place, with holes of its own.
    let swapped = bench.done(
        "place_part",
        json!({ "part": "motor", "component": OTHER, "on": { "skeleton": "rear" } }),
    );
    assert_eq!(swapped.affected, ["chassis", "motor"]);
    assert_eq!(bench.drilled()["count"], 2);
    let state = bench.state();
    assert!(state.component(MOTOR).is_none() && state.component(OTHER).is_some());
    // Without the holes it can go.
    bench.done(
        "delete_feature",
        json!({ "part": "chassis", "id": "motor_screws" }),
    );
    bench.done("place_part", json!({ "part": "motor" }));
    assert!(bench.state().placement("motor").is_none());
}

#[test]
fn a_hole_for_what_is_no_component_is_refused() {
    let mut bench = Bench::new().with_chassis();
    bench.done("create_part", json!({ "part": "tray" }));
    bench.done(
        "place_part",
        json!({ "part": "tray", "on": { "skeleton": "deck" } }),
    );
    let err = bench.refused("add_hole", drill("tray"));
    assert!(
        err.message
            .contains("tray at \"tray\" is no component that stands by itself"),
        "{}",
        err.message
    );
    let err = bench.refused("add_hole", drill("servo"));
    assert!(err.message.contains("servo"), "{}", err.message);
}

/// F-407: a battery longer than the space for it is named, by how much, and
/// nothing had to be built for that.
#[test]
fn a_battery_longer_than_its_space_is_named() {
    let mut bench = Bench::new();
    let bay = |long: f64| {
        json!({ "name": "bay", "space": { "from_mm": [-long / 2.0, -25, 10],
                                          "to_mm": [long / 2.0, 25, 40] } })
    };
    let made = bench.done("set_skeleton", bay(120.0));
    assert_eq!(made.measure["kind"], "space");
    assert_eq!(made.measure["size_mm"], json!([120.0, 50.0, 30.0]));
    bench.done(
        "place_part",
        json!({ "part": "battery", "component": BATTERY, "on": { "skeleton": "bay" } }),
    );
    let found = bench.done("check_collisions", json!({}));
    assert_eq!(
        found.measure["no_room"],
        json!([{ "place": "battery", "part": "battery", "space": "bay", "fits_turned": false,
                 "too_long": [{ "axis": "X", "needs_mm": 139.0, "has_mm": 120.0 }] }])
    );
    let bay_checks = |bench: &mut Bench| -> Vec<Check> {
        let mut checks = bench.verify();
        checks.retain(|check| check.id == "assembly.spaces");
        checks
    };
    // Verify of a build says it too; without one there is nothing to hold it
    // against.
    assert!(bay_checks(&mut bench).is_empty());
    let longer = bench.done("set_skeleton", bay(140.0));
    assert_eq!(longer.measure["places"], json!(["battery"]));
    let fits = bench.done("check_collisions", json!({}));
    assert_eq!(fits.measure.get("no_room"), None);
}

/// Verify holds the mount against the spec, whichever part has it.
#[test]
fn verify_finds_the_part_that_holds_a_component() {
    let mut bench = Bench::new().with_chassis();
    bench.drill();
    let holes: Vec<Value> = (1..=6)
        .map(|n| {
            json!({ "id": format!("m{n}"), "wall_mm": 3.0, "near": {
            "at_mm": [f64::from(n), 0.0], "off_mm": 0.0, "d_mm": 3.4 } })
        })
        .collect();
    let told = |bench: &Bench, holes: &Vec<Value>| {
        *bench.kernel.mounting.lock().unwrap() = json!({
            "holes": holes, "in_the_way_mm3": { "shaft": 80.0 }
        });
    };
    // Without a build that changed anything, the plan names what is looked at.
    told(&bench, &holes);
    let plan: SubmitPlanInput = serde_json::from_value(json!({
        "steps": ["Look at the motor"],
        "assertions": [{ "id": "there", "kind": "position", "part": "motor", "axis": "X",
                         "min_mm": -50, "max_mm": -50 }]
    }))
    .unwrap();
    let mut verify = |holes: &Vec<Value>| {
        told(&bench, holes);
        let mut checks = bench.path.verify(&plan, Depth::Full, None).checks;
        checks.retain(|check| check.id == "components.motor");
        checks.remove(0)
    };
    // What of the plate is in the shaft's way, the collisions say.
    let good = verify(&holes);
    assert_eq!(good.status, Status::Passed, "{good:?}");
    // A plate without holes under the motor holds nothing.
    let solid: Vec<Value> = (1..=6)
        .map(|n| json!({ "id": format!("m{n}"), "wall_mm": 3.0, "open_mm": 0.0 }))
        .collect();
    let bad = verify(&solid);
    assert_eq!(bad.status, Status::Failed);
    assert!(bad.detail.unwrap().contains("no screw holds it"));
    // While nothing lies under it, that is only said.
    let far: Vec<Value> = (1..=6)
        .map(|n| json!({ "id": format!("m{n}"), "wall_mm": 3.0, "gap_mm": 20.0 }))
        .collect();
    let open = verify(&far);
    assert_eq!(open.status, Status::Passed);
    assert!(
        open.detail
            .unwrap()
            .contains("no part lies at its mounting holes yet")
    );
    // The worker was asked for the motor's shape where the plate has it.
    let asked = bench.kernel.asked.lock().unwrap()[0].clone();
    assert_eq!(asked["part"], "chassis");
    assert_eq!(asked["at"]["move_mm"], json!([-50.0, 0.0, 0.0]));
    assert_eq!(asked["solid"]["holes"].as_array().unwrap().len(), 6);
}

/// A plan that puts a motor, and a battery in its bay, around no part yet.
fn plan(patch: Value) -> Value {
    let mut plan = json!({
        "steps": ["Place the motor and the battery", "Build the chassis round them"],
        "parameters": [{ "name": "motor_x", "value": "-60 mm" }],
        "spaces": [{ "name": "bay", "from_mm": [0, -25, 0], "to_mm": [145, 25, 30] }],
        "components": [
            { "part": "motor", "component": MOTOR, "at_mm": [{ "expr": "motor_x" }, 0, 5],
              "held_by": "chassis" },
            { "part": "battery", "component": BATTERY, "space": "bay" }
        ],
        "assertions": [{ "id": "long", "kind": "size", "part": "chassis", "axis": "X",
                         "min_mm": 220, "max_mm": 220 }]
    });
    for (key, value) in patch.as_object().unwrap() {
        plan[key] = value.clone();
    }
    plan
}

/// F-407: components of a plan that share room are found although the project
/// has none of them yet. Where they could not be compared, the answer says so
/// and does not pass them as fitting.
#[test]
fn a_plan_whose_components_share_room_is_refused() {
    let mut bench = Bench::new();
    let near = |x: &str| plan(json!({ "parameters": [{ "name": "motor_x", "value": x }] }));
    let unknown = bench.done("submit_plan", near("60 mm"));
    let codes: Vec<&str> = unknown.warnings.iter().map(|w| w.code.as_str()).collect();
    assert_eq!(codes, ["COLLISIONS_NOT_COMPARED"], "{unknown:?}");
    let message = unknown.warnings[0].message.as_deref().unwrap();
    assert!(
        message.contains("battery with motor (the worker died)"),
        "{message}"
    );

    *bench.kernel.shared.lock().unwrap() = Some(json!([{
        "a": "battery", "a_body": null, "b": "motor", "b_body": null, "kind": "overlap",
        "volume_mm3": 900.0, "at_mm": [2, 0, 10], "size_mm": [8, 30, 20], "deep_mm": 8,
        "a_faces": [], "b_faces": []
    }]));
    let err = bench.refused("submit_plan", near("60 mm"));
    assert_eq!(err.code, ErrorCode::CheckFailed);
    assert_eq!(err.field.as_deref(), Some("components"));
    assert!(err.message.contains("8 mm"), "{}", err.message);

    *bench.kernel.shared.lock().unwrap() = Some(json!([]));
    let apart = bench.done("submit_plan", near("61 mm"));
    assert!(apart.warnings.is_empty(), "{apart:?}");
}

/// F-407: what does not fit is said when the plan is made, with the numbers,
/// and before any call builds something.
#[test]
fn a_plan_says_what_does_not_fit_before_anything_is_built() {
    let mut bench = Bench::new();
    bench.done("submit_plan", plan(json!({})));
    let short = json!([{ "name": "bay", "from_mm": [0, -25, 0], "to_mm": [120, 25, 30] }]);
    let err = bench.refused("submit_plan", plan(json!({ "spaces": short })));
    assert_eq!(err.code, ErrorCode::CheckFailed);
    assert_eq!(err.field.as_deref(), Some("components"));
    assert!(
        err.message
            .contains("battery needs 139 mm along X and bay has 120: 19 mm too long"),
        "{}",
        err.message
    );
    // A bay that is only turned the wrong way says so.
    let across = json!([{ "name": "bay", "from_mm": [0, -72, 0], "to_mm": [50, 72, 30] }]);
    let err = bench.refused("submit_plan", plan(json!({ "spaces": across })));
    assert!(
        err.message
            .contains("turned a quarter turn about Z it fits"),
        "{}",
        err.message
    );
    // Nothing of the plan is in the project.
    assert_eq!(bench.state().placements().count(), 0);
    assert_eq!(bench.state().skeleton_element("bay"), None);
}

#[test]
fn a_plan_with_a_layout_that_does_not_read_names_the_field() {
    let mut bench = Bench::new().with_chassis();
    let bought = |patch: Value| {
        let mut one = json!({ "part": "servo", "component": MOTOR, "at_mm": [0, 0, 5] });
        for (key, value) in patch.as_object().unwrap() {
            one[key] = value.clone();
        }
        one.as_object_mut().unwrap().retain(|_, v| !v.is_null());
        json!({ "components": [one] })
    };
    for (patch, field, why) in [
        (
            bought(json!({ "component": "no-such-servo" })),
            "components[0].component",
            "the library has no component",
        ),
        (
            bought(json!({ "part": "chassis" })),
            "components[0].part",
            "chassis is a part to make",
        ),
        (
            bought(json!({ "space": "nowhere" })),
            "components[0].space",
            "nowhere",
        ),
        (
            bought(json!({ "at_mm": [0, { "expr": "no_such * 2" }, 5] })),
            "components[0].at_mm[1]",
            "no_such",
        ),
        (
            bought(json!({ "at_mm": null })),
            "components[0].at_mm",
            "has a place in the plan",
        ),
        (
            bought(json!({ "held_by": "servo" })),
            "components[0].held_by",
            "does not hold itself",
        ),
        (
            json!({ "spaces": [{ "name": "bay", "from_mm": [0, 0, 0], "to_mm": [10, -5, 9] }] }),
            "spaces[0].to_mm[1]",
            "is not above",
        ),
    ] {
        let err = bench.refused("submit_plan", plan(patch));
        assert_eq!(err.code, ErrorCode::InvalidInput, "{}", err.message);
        assert_eq!(err.field.as_deref(), Some(field), "{}", err.message);
        assert!(err.message.contains(why), "{}", err.message);
    }
}

/// Verify holds the build to the places the user approved (AD-18).
#[test]
fn verify_holds_the_build_to_the_planned_places() {
    let mut bench = Bench::new();
    let plan: SubmitPlanInput = serde_json::from_value(plan(json!({}))).unwrap();
    let said = |bench: &mut Bench, id: &str| {
        let mut checks = bench.path.verify(&plan, Depth::Full, None).checks;
        checks.retain(|check| check.id == id);
        let check = checks.remove(0);
        (check.status, check.detail.unwrap_or_default())
    };
    let (status, why) = said(&mut bench, "layout.motor");
    assert_eq!(status, Status::Failed);
    assert!(why.contains("does not stand at a place motor yet"), "{why}");
    let (_, why) = said(&mut bench, "spaces.bay");
    assert!(why.contains("the skeleton has no space bay"), "{why}");

    bench.done(
        "set_parameter",
        json!({ "name": "motor_x", "value": "-60 mm" }),
    );
    let bay = |long: f64| json!({ "name": "bay", "space": { "from_mm": [0, -25, 0], "to_mm": [long, 25, 30] } });
    bench.done("set_skeleton", bay(150.0));
    let rear = |x: Value| json!({ "name": "rear", "point_mm": [x, 0, 5] });
    bench.done("set_skeleton", rear(json!(-61)));
    bench.done("place_part", motor());
    bench.done(
        "place_part",
        json!({ "part": "battery", "component": BATTERY, "on": { "skeleton": "rear" } }),
    );
    let (_, why) = said(&mut bench, "layout.motor");
    assert_eq!(
        why,
        "it stands at (-61, 0, 5), and the plan says (-60, 0, 5)"
    );
    let (_, why) = said(&mut bench, "layout.battery");
    assert!(why.contains("it has to stand on the space bay"), "{why}");
    let (_, why) = said(&mut bench, "spaces.bay");
    assert_eq!(
        why,
        "it runs from (0, -25, 0) to (150, 25, 30), and the plan says from (0, -25, 0) to \
         (145, 25, 30)"
    );

    bench.done("set_skeleton", bay(145.0));
    bench.done("set_skeleton", rear(json!({ "expr": "motor_x" })));
    bench.done(
        "place_part",
        json!({ "part": "battery", "on": { "skeleton": "bay" } }),
    );
    for id in ["layout.motor", "layout.battery", "spaces.bay"] {
        assert_eq!(
            said(&mut bench, id),
            (Status::Passed, String::new()),
            "{id}"
        );
    }
    // The plan has the chassis hold the motor, and there is none.
    let (status, why) = said(&mut bench, "components.motor");
    assert_eq!(status, Status::Failed);
    assert!(why.contains("the plan has chassis hold it"), "{why}");
    // Turned round, it is not where the plan has it.
    bench.done(
        "place_part",
        json!({ "part": "motor", "on": { "skeleton": "rear" }, "turn_deg": [0, 0, 90] }),
    );
    let (_, why) = said(&mut bench, "layout.motor");
    assert_eq!(why, "it is turned another way than in the plan");
}

/// A shock on the point at the rear, `patch` over the call.
fn shock(patch: Value) -> Value {
    let mut call = json!({ "part": "shock", "component": SHOCK, "on": { "skeleton": "rear" },
                           "intent": "It carries the rear axle" });
    (call.as_object_mut().unwrap()).extend(patch.as_object().unwrap().clone());
    call
}

/// How long the shock is between its eyes, in the shape the worker draws.
fn drawn(bench: &Bench) -> f64 {
    let state = bench.state();
    let request = part_request(state, "shock", &state.params().evaluate())
        .unwrap()
        .unwrap();
    let holes = request["features"][0]["solid"]["holes"].as_array().unwrap();
    holes[1]["at_mm"][0].as_f64().unwrap() - holes[0]["at_mm"][0].as_f64().unwrap()
}

/// ACW-244: a shock is as long as its place needs, within what its maker
/// says, and the project holds that beside its name.
#[test]
fn a_shock_stands_at_the_length_its_place_needs() {
    let mut bench = Bench::new();
    let made = bench.done("place_part", shock(json!({})));
    assert_eq!(
        made.measure["component"]["ends"],
        "75 to 110 mm, as length_mm sets it, from m1, at its origin, to m2 on its +X; the ball \
         for the M3 screw is 6.3 mm thick; its bar is 3.97 mm round in a housing of 12.6 mm"
    );
    assert_eq!(drawn(&bench), 110.0);

    let half = json!({ "expr": "wheelbase / 2 - 10 mm" });
    bench.done("place_part", shock(json!({ "length_mm": half })));
    assert_eq!(drawn(&bench), 90.0);
    let graph = bench.state().part("shock").unwrap();
    assert_eq!(graph["features"][0]["length"], "wheelbase / 2 - 10 mm");
    // It follows the parameter, and keeps its length where it moves.
    bench.done(
        "set_parameter",
        json!({ "name": "wheelbase", "value": "210 mm" }),
    );
    assert_eq!(drawn(&bench), 95.0);
    bench.done("place_part", shock(json!({ "on": { "skeleton": "deck" } })));
    assert_eq!(drawn(&bench), 95.0);

    // An edit sets it as well, and null gives it back its own.
    let set =
        |length: Value| json!({ "part": "shock", "id": "shock", "set": { "length_mm": length } });
    bench.done("set_feature", set(json!(80)));
    assert_eq!(drawn(&bench), 80.0);
    bench.done("set_feature", set(Value::Null));
    assert_eq!(drawn(&bench), 110.0);

    // Another component that takes its place has a length of its own.
    bench.done("set_feature", set(json!(80)));
    bench.done("place_part", shock(json!({ "component": MOTOR })));
    let graph = bench.state().part("shock").unwrap();
    assert_eq!(graph["features"][0].get("length"), None);
}

#[test]
fn a_length_that_no_shock_has_is_refused() {
    let mut bench = Bench::new();
    let of = |bench: &mut Bench, call: Value| {
        let err = bench.refused("place_part", call);
        assert_eq!(err.code, ErrorCode::InvalidInput, "{}", err.message);
        (err.field.clone().unwrap_or_default(), err.message.clone())
    };
    let (field, why) = of(&mut bench, shock(json!({ "length_mm": 120 })));
    assert_eq!(field, "length_mm");
    assert!(
        why.contains("is 75 to 110 mm long between its ends"),
        "{why}"
    );
    let (field, why) = of(
        &mut bench,
        shock(json!({ "component": MOTOR, "length_mm": 50 })),
    );
    assert_eq!(field, "length_mm");
    assert!(why.contains("has no length to set"), "{why}");
    let (field, why) = of(
        &mut bench,
        json!({ "part": "shock", "on": { "skeleton": "rear" }, "length_mm": 90 }),
    );
    assert_eq!(field, "length_mm");
    assert!(why.contains("name it in component"), "{why}");

    // A parameter that would pull it apart is refused, and the shock stays.
    bench.done(
        "place_part",
        shock(json!({ "length_mm": { "expr": "wheelbase / 2" } })),
    );
    let err = bench.refused(
        "set_parameter",
        json!({ "name": "wheelbase", "value": "240 mm" }),
    );
    assert!(
        err.message.contains("75 to 110 mm long between its ends"),
        "{}",
        err.message
    );
    assert_eq!(drawn(&bench), 100.0);
}

/// ACW-244: a shock hangs on two parts, each with the hole for its own eye,
/// and the hole at the far eye goes along when the shock gets shorter.
#[test]
fn each_eye_of_a_shock_is_drilled_for_by_itself() {
    let mut bench = Bench::new().with_chassis();
    bench.done("place_part", shock(json!({ "length_mm": 100 })));
    let bolt = |id: &str, item: &str| {
        json!({ "part": "chassis", "id": id, "intent": "It holds the shock",
                "on": { "face": "plate.start" }, "at": { "component": "shock", "item": item },
                "kind": "clearance", "size": "M3" })
    };
    let near = bench.done("add_hole", bolt("near", "m1"));
    assert_eq!(near.measure["holes"], json!(["m1"]));
    let far = bench.done("add_hole", bolt("far", "m2"));
    assert_eq!(far.measure["holes"], json!(["m2"]));
    let points = |bench: &Bench, id: &str| {
        let state = bench.state();
        let request = part_request(state, "chassis", &state.params().evaluate())
            .unwrap()
            .unwrap();
        let features = request["features"].as_array().unwrap();
        let hole = features.iter().find(|f| f["id"] == id).unwrap();
        hole["points"].clone()
    };
    assert_eq!(
        points(&bench, "near"),
        json!([{ "id": "m1", "at_mm": [0.0, 0.0] }])
    );
    assert_eq!(
        points(&bench, "far"),
        json!([{ "id": "m2", "at_mm": [100.0, 0.0] }])
    );
    let shorter = bench.done("place_part", shock(json!({ "length_mm": 80 })));
    assert!(shorter.affected.contains(&"chassis".to_string()));
    assert_eq!(
        points(&bench, "far"),
        json!([{ "id": "m2", "at_mm": [80.0, 0.0] }])
    );
    // A motor's holes are one pattern, and one of them holds nothing alone.
    bench.done("place_part", motor());
    let one = bench.done(
        "add_hole",
        json!({ "part": "chassis", "id": "one", "intent": "One screw",
                "on": { "face": "plate.start" }, "at": { "component": "motor", "item": "m2" },
                "kind": "clearance", "size": "M3" }),
    );
    assert_eq!(one.measure["holes"], json!(["m2"]));
}

/// A shock turns on its bolts, so one screw at an eye holds that eye. A part
/// at the far eye is found where the shock is as long as it is there.
#[test]
fn verify_takes_one_screw_at_each_eye() {
    let mut bench = Bench::new().with_chassis();
    bench.done("place_part", shock(json!({ "length_mm": 80 })));
    let holes = json!([
        { "id": "m1", "wall_mm": 3.0, "near": { "at_mm": [0.0, 0.0], "off_mm": 0.0, "d_mm": 3.4 } }
    ]);
    *bench.kernel.mounting.lock().unwrap() = json!({ "holes": holes, "in_the_way_mm3": {} });
    let plan: SubmitPlanInput = serde_json::from_value(json!({
        "steps": ["Look at the shock"],
        "assertions": [{ "id": "there", "kind": "position", "part": "shock", "axis": "X",
                         "min_mm": -50, "max_mm": -50 }]
    }))
    .unwrap();
    let mut checks = bench.path.verify(&plan, Depth::Full, None).checks;
    checks.retain(|check| check.id == "components.shock");
    let check = checks.remove(0);
    assert_eq!(check.status, Status::Passed, "{check:?}");
    let note = check.detail.unwrap();
    assert!(note.contains("held at m1, not at m2"), "{note}");
    // The motor beside it was measured as well.
    let asked = bench.kernel.asked.lock().unwrap().clone();
    let far: Vec<&Value> = asked
        .iter()
        .map(|one| &one["solid"]["holes"])
        .filter(|holes| holes.as_array().is_some_and(|holes| holes.len() == 2))
        .map(|holes| &holes[1]["at_mm"][0])
        .collect();
    assert_eq!(far, [80.0]);
}

/// F-407: the plan's shock is compared at the length the plan gives it, and
/// Verify asks for the same.
#[test]
fn a_plan_says_how_long_its_shock_stands() {
    let mut bench = Bench::new();
    let of = |long: Value| {
        plan(json!({ "spaces": [], "components": [
            { "part": "shock", "component": SHOCK, "at_mm": [0, 0, 5], "length_mm": long }] }))
    };
    let err = bench.refused("submit_plan", of(json!(60)));
    assert_eq!(err.field.as_deref(), Some("components[0].length_mm"));
    *bench.kernel.shared.lock().unwrap() = Some(json!([]));
    bench.done("submit_plan", of(json!(90)));

    let plan: SubmitPlanInput = serde_json::from_value(of(json!(90))).unwrap();
    let said = |bench: &mut Bench| {
        let mut checks = bench.path.verify(&plan, Depth::Full, None).checks;
        checks.retain(|check| check.id == "layout.shock");
        let check = checks.remove(0);
        (check.status, check.detail.unwrap_or_default())
    };
    let at = json!({ "name": "rear", "point_mm": [0, 0, 5] });
    bench.done("set_skeleton", at);
    bench.done("place_part", shock(json!({})));
    assert_eq!(
        said(&mut bench),
        (
            Status::Failed,
            "it is 110 mm long between its eyes, and the plan has it 90 mm long".into()
        )
    );
    bench.done("place_part", shock(json!({ "length_mm": 90 })));
    assert_eq!(said(&mut bench), (Status::Passed, String::new()));
}

/// F-407: a plan that gives no length means the one the shock has already,
/// both where it is tried and where Verify compares the build with it.
#[test]
fn a_plan_without_a_length_keeps_the_one_there_is() {
    let mut bench = Bench::new();
    bench.done(
        "set_skeleton",
        json!({ "name": "rear", "point_mm": [0, 0, 5] }),
    );
    let of = |long: Option<u8>| {
        let mut shock = json!({ "part": "shock", "component": SHOCK, "at_mm": [0, 0, 5] });
        if let Some(long) = long {
            shock["length_mm"] = json!(long);
        }
        plan(json!({ "spaces": [], "components": [shock] }))
    };
    let parsed: SubmitPlanInput = serde_json::from_value(of(None)).unwrap();
    let said = |bench: &mut Bench| {
        let mut checks = bench.path.verify(&parsed, Depth::Full, None).checks;
        checks.retain(|check| check.id == "layout.shock");
        let check = checks.remove(0);
        (check.status, check.detail.unwrap_or_default())
    };
    let failed = |made: u8, meant: u8| {
        let why =
            format!("it is {made} mm long between its eyes, and the plan has it {meant} mm long");
        (Status::Failed, why)
    };
    let passed = (Status::Passed, String::new());

    // New in the build, it stands as long as it goes.
    bench.begin();
    bench.builds("place_part", &shock(json!({ "length_mm": 90 })));
    assert_eq!(said(&mut bench), failed(90, 110));
    bench.reject();

    // It has 90 mm already, so it is tried at that and stays at it.
    bench.done("place_part", shock(json!({ "length_mm": 90 })));
    *bench.kernel.shared.lock().unwrap() = Some(json!([]));
    bench.kernel.far.lock().unwrap().clear();
    bench.done("submit_plan", of(None));
    let far = |bench: &Bench| bench.kernel.far.lock().unwrap().clone();
    assert!(far(&bench).iter().all(|x| *x == 90.0), "{:?}", far(&bench));
    bench.done("submit_plan", of(Some(105)));
    assert!(far(&bench).contains(&105.0), "{:?}", far(&bench));
    bench.begin();
    assert_eq!(said(&mut bench), passed);
    bench.builds("place_part", &shock(json!({ "length_mm": 80 })));
    assert_eq!(said(&mut bench), failed(80, 90));
    bench.reject();

    // Without a build nobody knows what the plan started from.
    bench.done("place_part", shock(json!({ "length_mm": 80 })));
    assert_eq!(said(&mut bench), passed);
}

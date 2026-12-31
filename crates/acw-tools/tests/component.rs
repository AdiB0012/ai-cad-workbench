//! `find_components@1` and `add_component@1` on the command path (F-400,
//! F-404, F-407): every size comes from the component's spec, the project
//! keeps the spec it was built with, and Verify holds the mount against it.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex, RwLock};

use acw_core::component::{Spec, faces};
use acw_core::transaction::NoJournal;
use acw_core::{ProjectState, Transactions};
use acw_print::Catalog;
use acw_rules::component::Category;
use acw_tools::tools::submit_plan::SubmitPlanInput;
use acw_tools::verify::{Depth, Status, Verdict};
use acw_tools::{
    Actor, CommandPath, Context, Envelope, ErrorCode, Geometry, LibraryExecutor, MemoryLog, Phase,
    Registry, Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-24T10:00:00Z";
const MOTOR: &str = "hobbywing-quicrun-3652sl-g2";
const SERVO: &str = "hitec-hs-422";
const BATTERY: &str = "gens-ace-redline-2s-5000";

type Shared<T> = Arc<Mutex<T>>;

/// A stand-in for the worker. An extrude makes a body with an `end`, a hole
/// a wall at each point, and a component the faces its spec gives it. It
/// keeps the last request, and answers `mounting` with what it was told.
#[derive(Clone, Default)]
struct Kernel {
    last: Shared<Value>,
    asked: Shared<Vec<Value>>,
    mounting: Shared<Value>,
}

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        *self.last.lock().unwrap() = request.clone();
        let mut bodies = json!({});
        let mut standard = json!({});
        let mut made = Vec::new();
        for feature in request["features"].as_array().unwrap() {
            let id = feature["id"].as_str().unwrap();
            let names: Vec<String> = match feature["type"].as_str().unwrap() {
                "extrude" => {
                    bodies["main"] = json!({ "volume_mm3": 1000.0, "names": {}, "bbox_mm": {
                        "min": [0.0, 0.0, 0.0], "max": [60.0, 60.0, 5.0],
                        "size": [60.0, 60.0, 5.0] } });
                    vec![format!("{id}.end")]
                }
                "component" => {
                    standard[id] = json!({ "volume_mm3": 9.0 });
                    let of = [MOTOR, SERVO, BATTERY, "mabuchi-rs-540sh"]
                        .map(|id| spec(id).solid().unwrap())
                        .into_iter()
                        .find(|solid| json!(solid)["holes"] == feature["solid"]["holes"])
                        .unwrap();
                    let mut names: Vec<String> =
                        faces(&of).iter().map(|f| format!("{id}{f}")).collect();
                    names.sort();
                    names
                }
                "hole" => feature["points"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|p| format!("{id}[{}].wall", p["id"].as_str().unwrap()))
                    .collect(),
                _ => vec![],
            };
            made.push(json!({ "id": id, "faces_made": names }));
        }
        Ok(
            json!({ "part": request["part"], "bodies": bodies, "standard_parts": standard,
                   "features": made, "references": [] }),
        )
    }

    fn query(&mut self, request: &Value) -> Result<Value, ToolError> {
        let measure = request["measure"].clone();
        assert_eq!(measure["what"], "mounting");
        self.asked.lock().unwrap().push(measure);
        Ok(json!({ "mounting": self.mounting.lock().unwrap().clone() }))
    }
}

/// A project with a 60 x 60 x 5 mm plate, whose user has `library`.
struct Bench {
    path: CommandPath,
    kernel: Kernel,
    catalog: Arc<RwLock<Catalog>>,
}

fn builtin() -> Vec<Spec> {
    acw_rules::component::builtin().unwrap()
}

fn spec(id: &str) -> Spec {
    builtin().into_iter().find(|c| c.id == id).unwrap()
}

impl Bench {
    fn new() -> Self {
        let mut state = ProjectState::new();
        let corner = |x: &str, y: &str| json!([x, y]);
        let line =
            |id: &str, a: Value, b: Value| json!({ "id": id, "line": { "from": a, "to": b } });
        let (o, x) = ("0 mm", "60 mm");
        let plate = json!({
            "schema_version": 1, "part": "mount", "bodies": ["main"], "features": [
                { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
                  "entities": [
                    line("a", corner(o, o), corner(x, o)),
                    line("b", corner(x, o), corner(x, x)),
                    line("c", corner(x, x), corner(o, x)),
                    line("d", corner(o, x), corner(o, o)),
                  ] },
                { "type": "extrude", "id": "plate", "intent": "i-1", "profile": "outline",
                  "distance": "5 mm", "operation": "new" },
            ],
        });
        let intent = serde_json::from_value(
            json!({ "part": "mount", "text": "The plate", "author": "user", "at": AT }),
        )
        .unwrap();
        let catalog = Catalog::builtin().unwrap();
        let selection = catalog.default_selection("bambu-lab-p1s").unwrap();
        let target = catalog.resolve(&selection).unwrap();
        state
            .apply(
                &acw_core::ChangeSet::default()
                    .add_intent("i-1", intent)
                    .set_parameter("tilt", "30 deg")
                    .set_target("pla", serde_json::to_value(&target).unwrap())
                    .set_default_target(Some("pla"))
                    .set_part("mount", plate),
            )
            .unwrap();
        let kernel = Kernel::default();
        let catalog = Arc::new(RwLock::new(catalog));
        Self {
            path: CommandPath::new(
                Registry::new(),
                Box::new(LibraryExecutor::new(catalog.clone())),
                Box::new(kernel.clone()),
                Transactions::new(state, 1),
            ),
            kernel,
            catalog,
        }
    }

    /// The user's library from now on.
    fn library(&self, components: Vec<Spec>) {
        let mut catalog = self.catalog.write().unwrap();
        *catalog = catalog.clone().with_components(components);
    }

    fn hand(&mut self, tool: &str, input: Value) -> Envelope {
        let based_on = self.path.transactions().revision();
        self.path.hand(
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
        )
    }

    fn state(&self) -> &ProjectState {
        self.path.transactions().state()
    }

    fn undo(&mut self) {
        let based_on = self.path.transactions().revision();
        let mut log = MemoryLog::default();
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut log,
        };
        self.path
            .undo(Actor::User, based_on, AT, &mut sinks)
            .unwrap();
    }

    fn held(&self) -> Vec<String> {
        self.state()
            .components()
            .map(|(id, _)| id.to_string())
            .collect()
    }
}

/// `add_component`, changed by `patch`.
fn motor(patch: Value) -> Value {
    let mut input = json!({
        "part": "mount", "id": "motor", "intent": "The motor this mount holds",
        "component": MOTOR, "on": { "face": "plate.end" }, "at_mm": [30, 30],
    });
    for (key, value) in patch.as_object().unwrap() {
        input[key] = value.clone();
    }
    input
}

/// The holes for the motor's screws.
fn drill(patch: Value) -> Value {
    let mut input = json!({
        "part": "mount", "id": "screws", "intent": "They hold the motor",
        "on": { "face": "plate.end" }, "at": { "component": "motor" },
        "kind": "clearance", "size": "M3",
    });
    for (key, value) in patch.as_object().unwrap() {
        input[key] = value.clone();
    }
    input
}

fn codes(envelope: &Envelope) -> Vec<&str> {
    envelope.warnings.iter().map(|w| w.code.as_str()).collect()
}

fn refused(envelope: &Envelope) -> (ErrorCode, String, String) {
    let err = envelope.error.as_ref().unwrap();
    (
        err.code,
        err.field.clone().unwrap_or_default(),
        err.message.clone(),
    )
}

#[test]
fn the_library_is_searched_by_kind_maker_and_model() {
    let mut bench = Bench::new();
    let mut find = |text: Option<&str>| {
        let input = text.map_or_else(|| json!({}), |text| json!({ "text": text }));
        let found = bench.hand("find_components", input);
        assert!(found.ok, "{found:?}");
        let ids: Vec<String> = found.measure["components"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["id"].as_str().unwrap().to_string())
            .collect();
        (ids, Value::Object(found.measure))
    };
    assert_eq!(find(None).0.len(), builtin().len());
    assert_eq!(find(Some("servo")).0, [SERVO]);
    assert_eq!(find(Some("HITEC")).0, [SERVO]);
    assert_eq!(find(Some("turbine")).0, Vec::<String>::new());
    // The one that matches most words comes first.
    let (ids, measure) = find(Some("brushless motor from Hobbywing"));
    assert_eq!(ids[0], MOTOR);
    let first = &measure["components"][0];
    assert_eq!(first["name"], "Hobbywing QuicRun 3652SL G2 4000KV");
    assert_eq!(first["body"], "36 mm round, 52 mm long");
    assert_eq!(first["holes"], "6 x M3, threaded, 5.5 mm deep");
    // Nobody measured it, and one size nobody knows.
    assert!(
        first["not_measured"]
            .as_array()
            .unwrap()
            .contains(&json!("the shaft"))
    );
    assert_eq!(first["not_known"], json!(["the boss round the shaft"]));
}

/// ACW-244: what the library knows of the parts of a suspension, so that the
/// assistant picks one by its sizes.
#[test]
fn a_part_of_a_suspension_says_how_it_is_joined() {
    let mut bench = Bench::new();
    let mut one = |id: &str| {
        let found = bench.hand("find_components", json!({ "text": spec(id).title() }));
        found.measure["components"][0].clone()
    };
    let shock = one("rc4wd-king-dual-spring-110");
    assert_eq!(shock["category"], "shock");
    assert_eq!(shock["holes"], "2 x M3, plain, 3 mm wide");
    assert!(shock["ends"].as_str().unwrap().starts_with("75 to 110 mm"));
    // An eye nobody knows has no name a hole could be put at.
    let bilstein = one("rc4wd-bilstein-sz-100");
    let ends = bilstein["ends"].as_str().unwrap();
    assert!(
        ends.contains("from one eye, at its origin, to the other on its +X; nobody knows its eyes"),
        "{ends}"
    );
    assert!(!ends.contains("m1") && !ends.contains("m2"), "{ends}");
    let joint = one("bambu-lab-m3-rod-end");
    assert_eq!(joint["category"], "ball_joint");
    assert!(
        joint["ends"]
            .as_str()
            .unwrap()
            .contains("with an M3 thread"),
        "{joint}"
    );
    let shaft = one("rc4me-dogbone-8x150");
    assert_eq!(shaft["category"], "drive_shaft");
    let ends = shaft["ends"].as_str().unwrap();
    assert!(ends.contains("150 mm between the middles"), "{ends}");
    let wheel = one("arrma-dboots-hoons-42-100");
    assert_eq!(wheel["category"], "wheel");
    assert_eq!(wheel["hex_mm"], 17.0);
    // What nobody published is asked for, and never made up.
    let differential = one("hsp-02024-differential");
    assert_eq!(differential["category"], "differential");
    assert_eq!(
        differential["not_known"],
        json!(["the shaft", "the bearings"])
    );
}

#[test]
fn a_long_library_is_cut_and_says_so() {
    let mut bench = Bench::new();
    let many = (0..23)
        .map(|n| Spec {
            id: format!("servo-{n}"),
            ..spec(SERVO)
        })
        .collect();
    bench.library(many);
    let found = bench.hand("find_components", json!({}));
    assert_eq!(found.measure["components"].as_array().unwrap().len(), 20);
    assert_eq!(found.measure["more_count"], 3);
}

#[test]
fn a_component_takes_every_size_from_its_spec_and_says_what_nobody_measured() {
    let mut bench = Bench::new();
    let added = bench.hand(
        "add_component",
        motor(json!({ "turn_deg": { "expr": "tilt" }, "offset_mm": 1 })),
    );
    assert!(added.ok, "{added:?}");
    // The example of the catalogue is this answer.
    let example = Registry::new()
        .find("add_component")
        .unwrap()
        .example()
        .measure;
    assert_eq!(Value::Object(added.measure.clone()), example);
    assert_eq!(codes(&added), ["COMPONENT_UNMEASURED"]);
    let said = added.warnings[0].message.as_deref().unwrap();
    assert!(said.contains("nobody has measured the body"), "{said}");
    assert!(said.contains("nobody knows"), "{said}");
    // The graph names the component and holds no size of it (AD-04).
    let graph = bench.state().part("mount").unwrap();
    assert_eq!(
        graph["features"][2],
        json!({ "type": "component", "id": "motor", "intent": "feature.mount.motor",
                "component": MOTOR, "on": { "face": "plate.end" }, "at": ["30 mm", "30 mm"],
                "turn": "tilt", "offset": "1 mm" })
    );
    // The worker gets finished numbers.
    let sent = &bench.kernel.last.lock().unwrap()["features"][2];
    assert_eq!(sent["turn_deg"], 30.0);
    assert_eq!(sent["solid"]["body"]["d_mm"], 36.0);
}

#[test]
fn a_mount_takes_its_holes_from_the_spec() {
    let mut bench = Bench::new();
    assert!(bench.hand("add_component", motor(json!({}))).ok);
    let drilled = bench.hand("add_hole", drill(json!({})));
    assert!(drilled.ok, "{drilled:?}");
    assert_eq!(
        bench.state().part("mount").unwrap()["features"][3]["at"],
        json!({ "component": "motor", "item": "mount.holes" })
    );
    let sent = bench.kernel.last.lock().unwrap()["features"][3].clone();
    let places: Vec<(String, [f64; 2])> = spec(MOTOR)
        .mounting_holes()
        .into_iter()
        .map(|h| (h.id, [h.x_mm, h.y_mm]))
        .collect();
    let points: Vec<(String, [f64; 2])> = sent["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            let at = &p["at_mm"];
            (
                p["id"].as_str().unwrap().to_string(),
                [at[0].as_f64().unwrap(), at[1].as_f64().unwrap()],
            )
        })
        .collect();
    assert_eq!(points, places);
    // M4 does not go into its M3 holes, and an insert not where the screw
    // comes from the other side.
    let wide = bench.hand("add_hole", drill(json!({ "id": "wide", "size": "M4" })));
    let (code, _, why) = refused(&wide);
    assert_eq!(code, ErrorCode::InvalidInput);
    assert!(why.contains("no mounting hole for M4"), "{why}");
    let insert = bench.hand(
        "add_hole",
        drill(json!({ "id": "inserts", "kind": "heat_insert" })),
    );
    assert!(
        refused(&insert).2.contains("make clearance holes"),
        "{insert:?}"
    );
    // The motor cannot go while its holes are drilled.
    let gone = bench.hand("delete_feature", json!({ "part": "mount", "id": "motor" }));
    assert!(!gone.ok, "{gone:?}");
}

#[test]
fn what_the_library_lacks_is_refused_and_never_made_up() {
    let mut bench = Bench::new();
    let (code, field, why) = refused(&bench.hand(
        "add_component",
        motor(json!({ "component": "acme-turbo-9000" })),
    ));
    assert_eq!(
        (code, field.as_str()),
        (ErrorCode::InvalidInput, "component")
    );
    assert!(why.contains("find_components"), "{why}");
    assert!(why.contains("adds one in the component library"), "{why}");
    // A size in the call is no field of the tool.
    let sized = bench.hand("add_component", motor(json!({ "diameter_mm": 40 })));
    assert_eq!(refused(&sized).0, ErrorCode::InvalidInput);
    assert_eq!(bench.held(), Vec::<String>::new());
}

/// The motor as the user measured it, 0.2 mm wider than published.
fn measured_motor() -> Vec<Spec> {
    let mut library = builtin();
    let motor = library.iter_mut().find(|c| c.id == MOTOR).unwrap();
    motor.envelope.diameter_mm = Some(36.2);
    motor.envelope.measured = true;
    library
}

#[test]
fn the_project_keeps_the_sizes_until_the_component_is_taken_again() {
    let mut bench = Bench::new();
    assert!(bench.hand("add_component", motor(json!({}))).ok);
    assert_eq!(bench.held(), [MOTOR]);
    bench.library(measured_motor());
    // A second one in the project is the same component.
    let second = bench.hand("add_component", motor(json!({ "id": "spare" })));
    assert_eq!(
        codes(&second),
        ["COMPONENT_UNMEASURED", "COMPONENT_OUTDATED"]
    );
    let wide =
        |bench: &Bench| bench.state().component(MOTOR).unwrap()["envelope"]["diameter_mm"].clone();
    assert_eq!(wide(&bench), 36.0);
    // And a third one in another part.
    let part = json!({ "part": "cover" });
    assert!(bench.hand("create_part", part).ok);
    let beside = json!({ "part": "cover", "on": { "plane": "XY" } });
    let beside = bench.hand("add_component", motor(beside));
    assert!(beside.ok, "{beside:?}");
    // Named again, it comes as the library has it now, for all of them, and
    // the answer names each.
    let taken = bench.hand(
        "set_feature",
        json!({ "part": "mount", "id": "motor", "set": { "component": MOTOR } }),
    );
    assert!(taken.ok, "{taken:?}");
    assert_eq!(taken.affected, ["cover", "mount"]);
    let mut said: Vec<(&str, &str, &str)> = taken
        .warnings
        .iter()
        .map(|w| {
            let at = |of: &'static str| match of {
                "part" => w.part.as_deref().unwrap(),
                _ => w.feature.as_deref().unwrap(),
            };
            (w.code.as_str(), at("part"), at("feature"))
        })
        .collect();
    said.sort_unstable();
    let open = "COMPONENT_UNMEASURED";
    assert_eq!(
        said,
        [
            (open, "cover", "motor"),
            (open, "mount", "motor"),
            (open, "mount", "spare")
        ]
    );
    assert_eq!(wide(&bench), 36.2);
    // The same sizes once more change this feature alone.
    let again = bench.hand(
        "set_feature",
        json!({ "part": "mount", "id": "motor", "set": { "component": MOTOR, "offset_mm": 1 } }),
    );
    assert_eq!(again.affected, ["mount"]);
    assert_eq!(codes(&again), [open]);
    bench.undo();
    bench.undo();
    assert_eq!(wide(&bench), 36.0);
}

#[test]
fn a_component_that_is_swapped_or_deleted_leaves_the_project() {
    let mut bench = Bench::new();
    assert!(bench.hand("add_component", motor(json!({}))).ok);
    let swapped = bench.hand(
        "set_feature",
        json!({ "part": "mount", "id": "motor", "set": { "component": "mabuchi-rs-540sh" } }),
    );
    assert!(swapped.ok, "{swapped:?}");
    assert_eq!(bench.held(), ["mabuchi-rs-540sh"]);
    assert!(
        bench
            .hand("delete_feature", json!({ "part": "mount", "id": "motor" }))
            .ok
    );
    assert_eq!(bench.held(), Vec::<String>::new());
    bench.undo();
    assert_eq!(bench.held(), ["mabuchi-rs-540sh"]);
    bench.undo();
    assert_eq!(bench.held(), [MOTOR]);
    // A library that lacks it changes nothing of what the project has, and
    // the name the project gives it is outside text from then on (NF-12).
    let own = bench.hand("add_component", motor(json!({ "id": "spare" })));
    assert!(!own.quotes_outside_text, "{own:?}");
    bench.undo();
    bench.library(Vec::new());
    let foreign = bench.hand("add_component", motor(json!({ "id": "spare" })));
    assert!(foreign.quotes_outside_text, "{foreign:?}");
    bench.undo();
    let kept = bench.hand(
        "set_feature",
        json!({ "part": "mount", "id": "motor", "set": { "component": MOTOR, "offset_mm": 2 } }),
    );
    assert!(kept.ok, "{kept:?}");
    assert_eq!(bench.held(), [MOTOR]);
}

fn plan() -> SubmitPlanInput {
    serde_json::from_value(json!({
        "steps": ["Put the motor on the plate", "Drill its holes"],
        "assertions": [
            { "id": "tall", "kind": "size", "part": "mount", "axis": "Z", "min_mm": 5, "max_mm": 5 }
        ]
    }))
    .unwrap()
}

/// The kernel's answer for the motor's six holes: `d_mm` wide and `off_mm`
/// to the side, those from `m1` to `made`.
fn drilled(made: usize, d_mm: f64, off_mm: f64) -> Value {
    let holes: Vec<Value> = spec(MOTOR)
        .mounting_holes()
        .into_iter()
        .enumerate()
        .map(|(n, hole)| {
            if n >= made {
                return json!({ "id": hole.id, "wall_mm": 5.0, "open_mm": 0.0 });
            }
            let near = json!({ "at_mm": [hole.x_mm + off_mm, hole.y_mm], "off_mm": off_mm,
                               "d_mm": d_mm });
            if d_mm / 2.0 - off_mm >= 1.5 {
                json!({ "id": hole.id, "wall_mm": 5.0, "near": near })
            } else {
                json!({ "id": hole.id, "wall_mm": 5.0, "open_mm": 0.0, "near": near })
            }
        })
        .collect();
    json!({ "holes": holes, "in_the_way_mm3": {} })
}

#[test]
fn verify_holds_the_mount_against_the_spec() {
    let mut bench = Bench::new();
    assert!(bench.hand("add_component", motor(json!({}))).ok);
    assert!(bench.hand("add_hole", drill(json!({}))).ok);
    let mut verify = |found: Value, depth: Depth| -> Verdict {
        *bench.kernel.mounting.lock().unwrap() = found;
        bench.path.verify(&plan(), depth, None)
    };
    // The plan says nothing of the motor, and code checks it all the same.
    let good = verify(drilled(6, 3.4, 0.0), Depth::Full);
    let check = &good.checks[1];
    assert_eq!(check.id, "components.mount.motor");
    assert_eq!(check.status, Status::Passed);
    let note = check.detail.as_deref().unwrap();
    assert!(note.contains("nobody has measured"), "{note}");
    // After each step only what is kept is read.
    assert_eq!(verify(drilled(6, 3.4, 0.0), Depth::Quick).checks.len(), 1);
    let mut failed = |found: Value, why: &str| {
        let check = verify(found, Depth::Full).checks.remove(1);
        let said = check.detail.unwrap();
        assert_eq!(check.status, Status::Failed, "{said}");
        assert!(said.contains(why), "{said}");
    };
    failed(
        drilled(6, 3.4, 0.8),
        "the hole at m1 is 0.8 mm off its M3 hole",
    );
    failed(
        drilled(6, 2.9, 0.0),
        "2.9 mm wide, too narrow for its M3 screw",
    );
    failed(drilled(1, 3.4, 0.0), "only m1 of its 6 mounting holes");
    let mut blocked = drilled(6, 3.4, 0.0);
    blocked["in_the_way_mm3"]["shaft"] = json!(24.19);
    failed(blocked, "24.2 mm³ of the part are where the shaft goes");
    // Turned round, the body is in the plate and no screw reaches it.
    let turned = json!({ "holes": [], "in_the_way_mm3": { "body": 4321.0, "ears": 0.6 } });
    failed(turned.clone(), "no screw holds it: no hole of the part");
    failed(
        turned,
        "4321.0 mm³ of the part are where the body goes; 0.6 mm³ of the part are where the ears go",
    );
    failed(drilled(0, 3.4, 0.0), "no screw holds it");
    // A pocket a little narrower than the motor: it does not go in either.
    let mut narrow = drilled(6, 3.4, 0.0);
    narrow["tight_mm"]["body"] = json!(0.05);
    failed(narrow, "0.05 mm");
    // A plate far below has holes, and holds nothing.
    let gap = |mm: f64| {
        let mut found = drilled(6, 3.4, 0.0);
        for hole in found["holes"].as_array_mut().unwrap() {
            hole["gap_mm"] = json!(mm);
        }
        found
    };
    failed(
        gap(14.0),
        "no screw holds it: the part starts 14 mm below its mounting face",
    );
    let spaced = verify(gap(1.5), Depth::Full).checks.remove(1);
    assert_eq!(spaced.status, Status::Passed, "{spaced:?}");
    assert!(spaced.detail.unwrap().starts_with("1.5 mm between it and"));
    // The kernel was asked for the thread each hole takes.
    let asked = bench.kernel.asked.lock().unwrap()[0].clone();
    assert_eq!(
        asked,
        json!({ "what": "mounting", "component": "motor",
                "pins_mm": { "m1": 3.0, "m2": 3.0, "m3": 3.0, "m4": 3.0, "m5": 3.0, "m6": 3.0 } })
    );
}

#[test]
fn verify_says_which_mounting_holes_the_part_leaves_out() {
    let mut bench = Bench::new();
    assert!(bench.hand("add_component", motor(json!({}))).ok);
    let mut note = |found: Value| {
        *bench.kernel.mounting.lock().unwrap() = found;
        let check = bench
            .path
            .verify(&plan(), Depth::Full, None)
            .checks
            .remove(1);
        assert_eq!(check.status, Status::Passed, "{check:?}");
        check.detail.unwrap()
    };
    let some = note(drilled(2, 3.4, 0.0));
    assert!(some.starts_with("held at m1, m2, not at m3"), "{some}");
    // The screws go through slots, whose ends stand to the side.
    let mut slots = drilled(6, 3.4, 0.0);
    for hole in slots["holes"].as_array_mut().unwrap() {
        hole["near"]["off_mm"] = json!(2.3);
    }
    let slots = note(slots);
    assert!(slots.starts_with("nobody has measured"), "{slots}");
    // A hole that takes m1's screw stands near m2 too: it is not m2's.
    let mut shared = drilled(3, 3.4, 0.0);
    let first = shared["holes"][0]["near"]["at_mm"].clone();
    shared["holes"][2] = json!({ "id": "m3", "wall_mm": 5.0, "open_mm": 0.0,
                                 "near": { "at_mm": first, "off_mm": 2.0, "d_mm": 3.4 } });
    let near = note(shared);
    assert!(near.starts_with("held at m1, m2, not at m3"), "{near}");
}

#[test]
fn a_component_without_holes_only_needs_its_room() {
    let mut bench = Bench::new();
    let battery = bench.hand(
        "add_component",
        motor(json!({ "id": "battery", "component": BATTERY })),
    );
    assert!(battery.ok, "{battery:?}");
    assert!(battery.measure.get("holes").is_none());
    let drilled = bench.hand(
        "add_hole",
        drill(json!({ "at": { "component": "battery" } })),
    );
    assert!(
        refused(&drilled).2.contains("has no mounting holes"),
        "{drilled:?}"
    );
    let nothing = json!({ "holes": [], "in_the_way_mm3": {} });
    *bench.kernel.mounting.lock().unwrap() = nothing.clone();
    let verdict = bench.path.verify(&plan(), Depth::Full, None);
    assert_eq!(verdict.checks[1].status, Status::Passed);
    // Tape may hold a speed controller that has holes too. A servo needs its
    // screws.
    let held = |category: Category| {
        let mut bench = Bench::new();
        bench.library(vec![Spec {
            category,
            ..spec(MOTOR)
        }]);
        assert!(bench.hand("add_component", motor(json!({}))).ok);
        *bench.kernel.mounting.lock().unwrap() = nothing.clone();
        let mut verdict = bench.path.verify(&plan(), Depth::Full, None);
        verdict.checks.remove(1)
    };
    assert_eq!(held(Category::Servo).status, Status::Failed);
    let taped = held(Category::Esc);
    assert_eq!(taped.status, Status::Passed, "{taped:?}");
    let said = taped.detail.unwrap();
    assert!(said.starts_with("no hole of the part goes with"), "{said}");
}

/// An AI turn on the bench, up to its Verify: the calls of `steps`, then
/// what the kernel finds at a component from then on.
fn turn(bench: &mut Bench, steps: &[(&str, Value)]) {
    let agent = Context::agent(Phase::Act);
    let mut log = MemoryLog::default();
    let based_on = bench.path.transactions().revision();
    bench.path.begin(&agent, based_on, AT, &mut log).unwrap();
    for (tool, input) in steps {
        let done = bench.path.call(
            &agent,
            Request {
                tool,
                input,
                confirmation: None,
                at: AT,
            },
            &mut log,
        );
        assert!(done.ok, "{done:?}");
    }
}

#[test]
fn verify_checks_the_components_of_every_part_a_build_touches() {
    let mut bench = Bench::new();
    let cover = |input: Value| patched(motor(input), json!({ "part": "cover" }));
    assert!(bench.hand("create_part", json!({ "part": "cover" })).ok);
    let plane = json!({ "on": { "plane": "XY" } });
    assert!(bench.hand("add_component", cover(plane)).ok);
    *bench.kernel.mounting.lock().unwrap() = drilled(6, 3.4, 0.8);
    let ids = |bench: &mut Bench| -> Vec<String> {
        let verdict = bench.path.verify(&plan(), Depth::Full, None);
        verdict.checks.into_iter().map(|c| c.id).collect()
    };
    // The plan speaks of the mount alone, and the build leaves the cover be.
    turn(&mut bench, &[("add_component", motor(json!({})))]);
    assert_eq!(ids(&mut bench), ["tall", "components.mount.motor"]);
    bench
        .path
        .reject(&Context::user(), AT, &mut MemoryLog::default())
        .unwrap();
    // It moves the cover's motor too, which nothing in the plan says.
    let moved = json!({ "part": "cover", "id": "motor", "set": { "offset_mm": 1 } });
    turn(&mut bench, &[("set_feature", moved)]);
    assert_eq!(ids(&mut bench), ["tall", "components.cover.motor"]);
}

#[test]
fn a_mount_that_was_wrong_before_the_build_is_only_noted() {
    let mut bench = Bench::new();
    assert!(bench.hand("add_component", motor(json!({}))).ok);
    *bench.kernel.mounting.lock().unwrap() = drilled(0, 3.4, 0.0);
    let verify = |bench: &mut Bench| {
        let mut verdict = bench.path.verify(&plan(), Depth::Full, None);
        verdict.checks.remove(1)
    };
    // The user put the motor there and has not drilled its holes. Without a
    // build, that is wrong.
    assert_eq!(verify(&mut bench).status, Status::Failed);
    let depth = json!({ "part": "mount", "id": "plate", "set": { "distance_mm": 6 } });
    turn(&mut bench, &[("set_feature", depth)]);
    let kept = verify(&mut bench);
    assert_eq!(kept.status, Status::Passed, "{kept:?}");
    let said = kept.detail.unwrap();
    assert!(
        said.starts_with("as before this build: no screw holds it"),
        "{said}"
    );
    bench
        .path
        .reject(&Context::user(), AT, &mut MemoryLog::default())
        .unwrap();
    // A motor the build itself adds has to be held.
    turn(
        &mut bench,
        &[("add_component", motor(json!({ "id": "spare" })))],
    );
    let verdict = bench.path.verify(&plan(), Depth::Full, None);
    let status: Vec<Status> = verdict.checks.iter().map(|c| c.status).collect();
    assert_eq!(status, [Status::Passed, Status::Passed, Status::Failed]);
}

/// `base` with the keys of `patch`.
fn patched(mut base: Value, patch: Value) -> Value {
    for (key, value) in patch.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

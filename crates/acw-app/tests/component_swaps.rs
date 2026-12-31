//! AC-07 on the real geometry worker (F-405): ten swaps with planted
//! differences, each of one bought component for another that is wider, longer
//! or held by other screws. At least eight need no edit by hand, and the ones
//! that do say what no longer fits. Whether it does is judged by Verify, with
//! the checks it makes at the end of a build, and by the numbers that a person
//! would have drawn.
//!
//! The components are made up, so that each difference is one on purpose. The
//! second swap is of the two motors the library ships with.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[allow(
    dead_code,
    reason = "it opens the golden projects, and these start empty"
)]
mod common;
#[path = "common/printing.rs"]
mod printing;
mod window;

use std::path::Path;
use std::sync::{Arc, RwLock};

use acw_core::assembly::Pose;
use acw_core::{carried, pieces};
use acw_gateway::Part;
use acw_gateway::testing::{Script, Scripted};
use acw_print::Catalog;
use acw_rules::component::Component;
use acw_store::Project;
use acw_store::session::load_state;
use acw_tools::assembly::slot_input;
use acw_tools::geometry::{Placed, Shown};
use acw_tools::tools::submit_plan::SubmitPlanInput;
use acw_tools::verify::{Depth, Status};
use acw_tools::{CommandPath, Envelope, LibraryExecutor, Warning};
use serde_json::{Value, json};

use printing::{hand, undo};

const MOTOR: &str = "hobbywing-quicrun-3652sl-g2";
const MABUCHI: &str = "mabuchi-rs-540sh";

/// A made-up component: `with` beside its kind and its body.
fn made_up(id: &str, kind: &str, envelope: Value, with: Value) -> Component {
    let mut spec = json!({
        "schema_version": 1, "id": id, "maker": "Nobody", "model": id, "category": kind,
        "envelope": envelope
    });
    for (key, value) in with.as_object().unwrap() {
        spec[key] = value.clone();
    }
    Component::pinned(id, &spec).unwrap()
}

fn round(d: f64, long: f64) -> Value {
    json!({ "shape": "cylinder", "diameter_mm": d, "length_mm": long, "measured": true })
}

fn cuboid(l: f64, w: f64, h: f64) -> Value {
    json!({ "shape": "box", "length_mm": l, "width_mm": w, "height_mm": h, "measured": true })
}

fn circle(thread: &str, d: f64, count: u32, deep: f64) -> Value {
    json!({ "holes": [
        { "thread": thread, "pitch_circle_mm": d, "count": count, "depth_mm": deep }
    ] })
}

/// A motor of `wide` mm with a boss of `boss` mm, a shaft that comes out by
/// `shaft` mm, and `mount` in its face.
fn motor(id: &str, wide: f64, boss: f64, shaft: f64, mount: Value) -> Component {
    made_up(
        id,
        "motor_brushless",
        round(wide, 60.0),
        json!({
            "boss": { "diameter_mm": boss, "height_mm": 3.0 },
            "shaft": { "diameter_mm": 5.0, "length_mm": shaft, "side": "mount" },
            "mount": mount
        }),
    )
}

/// The motor of 36 mm that needs air round it.
fn hot_motor() -> Component {
    let motor = motor("hot-motor", 36.0, 12.0, 17.0, circle("M3", 25.0, 4, 6.0));
    let mut spec = serde_json::to_value(&motor).unwrap();
    spec["keep_out"] = json!({ "zones": [{ "zone": "cooling", "side": "around", "reach_mm": 6.0 }], "measured": true });
    Component::pinned("hot-motor", &spec).unwrap()
}

fn servo(id: &str, body: [f64; 3], ears: f64, screw: (&str, f64), apart: &[f64]) -> Component {
    let mut holes = json!([{ "thread": screw.0, "diameter_mm": screw.1,
                             "spacing_x_mm": apart[0] }]);
    if let Some(across) = apart.get(1) {
        holes[0]["spacing_y_mm"] = json!(across);
    }
    let flange = json!({ "length_mm": ears, "width_mm": body[1], "thickness_mm": 2.5 });
    let mut envelope = cuboid(body[0], body[1], body[2]);
    // How far it reaches below its ears.
    envelope["sinks_mm"] = json!(0.7 * body[2]);
    made_up(
        id,
        "servo",
        envelope,
        json!({ "flange": flange, "mount": { "holes": holes } }),
    )
}

fn shock(id: &str, longest: f64, shortest: f64, eye: (&str, f64)) -> Component {
    made_up(
        id,
        "shock",
        round(12.0, longest + 8.0),
        json!({
            "span": { "longest_mm": longest, "shortest_mm": shortest },
            "eyes": { "hole_mm": eye.1, "width_mm": 14.0, "thread": eye.0 },
            "rod": { "diameter_mm": 3.0 }
        }),
    )
}

fn differential(id: &str, body: [f64; 2], shaft: (f64, f64), bearing: &str) -> Component {
    made_up(
        id,
        "differential",
        round(body[0], body[1]),
        json!({
            "shaft": { "diameter_mm": shaft.0, "length_mm": shaft.1, "side": "both" },
            "bearings": { "size": bearing }
        }),
    )
}

/// What the swaps need beside the library's own.
fn made_up_ones() -> Vec<Component> {
    vec![
        motor("small-motor", 28.0, 8.0, 15.0, circle("M3", 19.0, 4, 5.0)),
        motor("motor", 36.0, 12.0, 17.0, circle("M3", 25.0, 4, 6.0)),
        motor("wide-motor", 42.0, 16.0, 17.0, circle("M4", 30.0, 4, 6.0)),
        motor("flat-motor", 36.0, 12.0, 17.0, circle("M3", 25.0, 4, 3.0)),
        motor("huge-motor", 62.0, 16.0, 9.0, circle("M4", 55.0, 4, 6.0)),
        motor(
            "huge-motor-too",
            62.0,
            16.0,
            9.0,
            circle("M4", 55.0, 4, 6.0),
        ),
        hot_motor(),
        servo(
            "small-servo",
            [22.8, 12.2, 22.5],
            32.5,
            ("M2", 2.2),
            &[28.0],
        ),
        servo(
            "servo",
            [40.0, 20.0, 38.0],
            54.0,
            ("M4", 4.4),
            &[49.5, 10.0],
        ),
        made_up("battery", "battery", cuboid(70.0, 34.0, 18.0), json!({})),
        made_up(
            "large-battery",
            "battery",
            cuboid(96.0, 46.0, 25.0),
            json!({}),
        ),
        differential("small-differential", [26.0, 18.0], (5.0, 14.0), "MR105ZZ"),
        differential("differential", [38.0, 30.0], (10.0, 17.0), "6700ZZ"),
        // Both as long over their outputs as the one the layout proposes.
        differential("long-case", [38.0, 30.0], (10.0, 8.5), "6700ZZ"),
        differential("short-case", [36.0, 28.0], (10.0, 9.5), "6700ZZ"),
        shock("shock", 100.0, 75.0, ("M3", 3.1)),
        shock("long-shock", 112.0, 80.0, ("M4", 4.1)),
    ]
}

/// An empty project made for PLA on a P1S.
fn empty(root: &Path) -> Bench {
    let catalog = Catalog::builtin().unwrap();
    let mut library = catalog.components().to_vec();
    library.extend(made_up_ones());
    let catalog = Arc::new(RwLock::new(catalog.with_components(library)));
    let state = load_state(&Project::create(root, "Swaps").unwrap()).unwrap();
    let executor = LibraryExecutor::new(catalog.clone());
    let path = common::worked_on(root, state, Box::new(executor));
    let mut bench = Bench {
        path,
        library: catalog,
    };
    let pla = json!({ "printer": "bambu-lab-p1s", "material": "pla" });
    bench.does("set_target", pla);
    bench
}

/// The same with two planes for things to stand on.
fn project(root: &Path) -> Bench {
    let mut bench = empty(root);
    for (name, high) in [("under", 0), ("deck", 5)] {
        let plane = json!({ "plane": "XY", "offset_mm": high });
        let input = json!({ "name": name, "plane": plane, "intent": "Where things stand" });
        bench.does("set_skeleton", input);
    }
    bench
}

struct Bench {
    path: CommandPath,
    library: Arc<RwLock<Catalog>>,
}

impl Bench {
    fn does(&mut self, tool: &str, input: Value) -> Envelope {
        let made = hand(&mut self.path, tool, &input);
        assert!(made.ok, "{tool} {input}: {:?}", made.error);
        made
    }

    /// The library's component `id` gets the sizes of `as_large`, as when the
    /// user has measured it.
    fn measured(&self, id: &str, as_large: &str) {
        let mut catalog = self.library.write().unwrap();
        let mut library = catalog.components().to_vec();
        let of = |id: &str| library.iter().position(|one| one.id == id).unwrap();
        let (at, mut spec) = (of(id), library[of(as_large)].clone());
        spec.id = id.into();
        library[at] = spec;
        *catalog = Catalog::builtin().unwrap().with_components(library);
    }

    /// A plate `l` by `w` mm and 5 mm thick.
    fn plate(&mut self, part: &str, l: u32, w: u32) {
        self.does("create_part", json!({ "part": part }));
        let rect = json!({ "centre_mm": [0, 0], "length_mm": l, "width_mm": w });
        self.does(
            "add_sketch",
            json!({ "part": part, "id": "outline", "intent": "From above", "on": { "plane": "XY" },
                    "entities": [{ "id": "r", "rect": rect }] }),
        );
        self.does(
            "add_extrude",
            json!({ "part": part, "id": "plate", "intent": "The plate", "profile": "outline",
                    "distance_mm": 5, "operation": "new" }),
        );
    }

    /// Puts `of` on `face` of `part`, as its feature `it`.
    fn on_it(&mut self, part: &str, of: &str, face: &str) {
        self.does(
            "add_component",
            json!({ "part": part, "id": "it", "intent": "It works here", "component": of,
                    "on": { "face": face } }),
        );
    }

    /// A round pocket of `d` mm in the plate, `deep` mm deep.
    fn pocket(&mut self, part: &str, d: f64, deep: f64) {
        self.does(
            "add_sketch",
            json!({ "part": part, "id": "round", "intent": "Round the can",
                    "on": { "face": "plate.end" }, "entities": [
                        { "id": "c", "circle": { "centre_mm": [0, 0], "d_mm": d } }] }),
        );
        self.does(
            "add_extrude",
            json!({ "part": part, "id": "pocket", "intent": "The can sits in it",
                    "profile": "round", "distance_mm": deep, "operation": "cut",
                    "direction": "reverse" }),
        );
    }

    /// The hole `id` through `part` at the component `at`.
    fn hole(&mut self, part: &str, id: &str, at: Value, with: Value) {
        let mut input = json!({ "part": part, "id": id, "intent": "For the component",
            "on": { "face": "plate.end" }, "at": at, "depth_mm": "through" });
        for (key, value) in with.as_object().unwrap() {
            input[key] = value.clone();
        }
        self.does("add_hole", input);
    }

    /// A motor's mount as a person draws it: a bore for the boss, a clearance
    /// hole at every thread, and the screws in them.
    fn mount(&mut self, of: &str, size: (u32, u32), bore: f64, long: u32) {
        self.plate("mount", size.0, size.1);
        self.on_it("mount", of, "plate.end");
        self.drill("plate.end", bore);
        self.screw(long);
    }

    /// The bore and the holes for the screws of the motor on `face`.
    fn drill(&mut self, face: &str, bore: f64) {
        let shaft = json!({ "component": "it", "item": "shaft" });
        let on = json!({ "face": face });
        let plain = json!({ "kind": "plain", "diameter_mm": bore, "on": on });
        self.hole("mount", "bore", shaft, plain);
        let through = json!({ "kind": "clearance", "size": "M3", "on": on });
        self.hole("mount", "screws", json!({ "component": "it" }), through);
    }

    fn screw(&mut self, long: u32) {
        self.does(
            "add_standard_part",
            json!({ "part": "mount", "id": "bolts", "intent": "They hold it", "kind": "screw",
                    "size": "M3", "length_mm": long, "on": { "face": "plate.start" },
                    "at": { "hole": "screws" } }),
        );
    }

    fn ready(&mut self, kind: &str, values: Value) {
        let input = json!({ "ready_part": kind, "part": "mount", "values": values });
        self.does("add_ready_part", input);
    }

    /// The component `of` by itself on the deck, which is the upper face of
    /// the plate `mount`.
    fn by_itself(&mut self, of: &str, with: Value) {
        let mut input = json!({ "part": "it", "component": of, "on": { "skeleton": "deck" },
                                "intent": "It works here" });
        for (key, value) in with.as_object().unwrap() {
            input[key] = value.clone();
        }
        self.does("place_part", input);
        self.plate("mount", 220, 60);
        let under = json!({ "part": "mount", "on": { "skeleton": "under" } });
        self.does("place_part", under);
    }

    fn swap(&mut self, part: &str, feature: &str, to: &str) -> Envelope {
        let input = json!({ "part": part, "id": feature, "set": { "component": to } });
        hand(&mut self.path, "set_feature", &input)
    }

    /// What Verify finds wrong with the part `mount` and all that stands on
    /// it, as at the end of a build.
    fn wrong(&mut self) -> Vec<String> {
        let placed = self.path.transactions().state().placements().count() > 0;
        let mut assertions =
            vec![json!({ "id": "prints", "kind": "checks_pass", "part": "mount" })];
        if placed {
            assertions.push(json!({ "id": "free", "kind": "no_collisions" }));
            // Naming it is what makes Verify look at how it is held.
            assertions.push(json!({ "id": "stands", "kind": "position", "part": "it",
                                    "place": "it", "axis": "Z", "min_mm": 0, "max_mm": 80 }));
        }
        let plan = json!({ "steps": ["Swap it"], "assertions": assertions });
        let plan: SubmitPlanInput = serde_json::from_value(plan).unwrap();
        let checks = self.path.verify(&plan, Depth::Full, None).checks;
        assert!(
            checks
                .iter()
                .any(|check| check.id.starts_with("components.")),
            "nothing says whether the component is held: {checks:?}"
        );
        let wrong = checks.iter().filter(|check| check.status != Status::Passed);
        wrong
            .map(|check| format!("{}: {:?}", check.id, check.detail))
            .collect()
    }

    /// The field `path` of the project's part `mount`, as in
    /// `screws.size`, or the parameter of that name.
    fn has(&self, path: &str) -> String {
        let state = self.path.transactions().state();
        let Some((id, field)) = path.split_once('.') else {
            return state.params().source(path).unwrap().to_string();
        };
        let features = state.part("mount").unwrap()["features"].as_array().unwrap();
        let feature = features.iter().find(|f| f["id"] == id).unwrap();
        feature[field].as_str().unwrap().to_string()
    }
}

/// What the swap says that asks for a look. That nobody has measured a size is
/// true of a component wherever it stands.
fn says(envelope: &Envelope) -> Vec<&Warning> {
    let swaps = envelope
        .warnings
        .iter()
        .filter(|w| w.code.starts_with("SWAP_"));
    swaps.filter(|w| w.code != "SWAP_MEASURE").collect()
}

/// One swap: what stands there before, what is swapped for what, and what the
/// part `mount` has to have then.
struct Case {
    name: &'static str,
    set_up: fn(&mut Bench),
    /// The part and the feature of the component.
    at: (&'static str, &'static str),
    to: &'static str,
    has: &'static [(&'static str, &'static str)],
}

const CASES: [Case; 10] = [
    Case {
        name: "larger screws on a wider circle, and a wider boss",
        set_up: |bench| bench.mount("motor", (60, 60), 13.0, 10),
        at: ("mount", "it"),
        to: "wide-motor",
        has: &[
            ("screws.size", "M4"),
            ("bore.diameter", "17 mm"),
            ("bolts.size", "M4"),
            ("bolts.length", "10 mm"),
        ],
    },
    Case {
        name: "the two motors of the library: two screws in place of six",
        set_up: |bench| bench.mount(MOTOR, (50, 50), 13.0, 8),
        at: ("mount", "it"),
        to: MABUCHI,
        // Nobody knows the shaft of either well, so the bore stays.
        has: &[("screws.size", "M3"), ("bore.diameter", "13 mm")],
    },
    Case {
        name: "threads half as deep",
        set_up: |bench| bench.mount("motor", (50, 50), 13.0, 10),
        at: ("mount", "it"),
        to: "flat-motor",
        has: &[("screws.size", "M3"), ("bolts.length", "8 mm")],
    },
    Case {
        name: "a ready-made mount for a motor half as wide again",
        set_up: |bench| {
            let of = json!({ "motor": "small-motor", "screw": "M4", "wall": 5 });
            bench.ready("motor_mount", of);
        },
        at: ("mount", "motor"),
        to: "wide-motor",
        has: &[
            ("motor_screws.size", "M4"),
            ("mount_motor_d", "42 mm"),
            ("mount_bore", "17 mm"),
            ("mount_wall", "5 mm"),
        ],
    },
    Case {
        name: "a servo of standard size for a small one",
        set_up: |bench| bench.ready("servo_mount", json!({ "servo": "small-servo" })),
        at: ("mount", "servo"),
        to: "servo",
        has: &[
            ("mount_servo_l", "40 mm"),
            ("mount_ears", "54 mm"),
            ("ear_screws.size", "M4"),
        ],
    },
    Case {
        name: "a longer, wider and higher battery",
        set_up: |bench| bench.ready("battery_tray", json!({ "battery": "battery" })),
        at: ("mount", "battery"),
        to: "large-battery",
        has: &[("mount_battery_l", "96 mm"), ("mount_battery_w", "46 mm")],
    },
    Case {
        name: "a larger differential on larger bearings, and a lid that fits",
        set_up: |bench| {
            let of = json!({ "differential": "small-differential" });
            bench.ready("differential_housing", of);
        },
        at: ("mount", "differential"),
        to: "differential",
        has: &[
            ("mount_case_l", "30 mm"),
            ("left_bearing.size", "6700ZZ"),
            ("right_bearing.size", "6700ZZ"),
        ],
    },
    Case {
        name: "a motor by itself on a plate that is drilled for it",
        set_up: |bench| {
            bench.by_itself("motor", json!({}));
            let through = json!({ "kind": "clearance", "size": "M3" });
            bench.hole("mount", "screws", json!({ "component": "it" }), through);
            let shaft = json!({ "component": "it", "item": "shaft" });
            let plain = json!({ "kind": "plain", "diameter_mm": 14 });
            bench.hole("mount", "bore", shaft, plain);
        },
        at: ("it", "it"),
        to: "wide-motor",
        has: &[("screws.size", "M4"), ("bore.diameter", "18 mm")],
    },
    Case {
        name: "a longer shock with larger eyes, between the same two bolts",
        set_up: |bench| {
            bench.by_itself("shock", json!({ "length_mm": 90 }));
            for (id, item) in [("fixed", "m1"), ("moved", "m2")] {
                let at = json!({ "component": "it", "item": item });
                bench.hole(
                    "mount",
                    id,
                    at,
                    json!({ "kind": "clearance", "size": "M3" }),
                );
            }
        },
        at: ("it", "it"),
        to: "long-shock",
        has: &[("fixed.size", "M4"), ("moved.size", "M4")],
    },
    // The one that needs a hand: nothing says that the pocket was made for the
    // motor, so the app does not touch it.
    Case {
        name: "a motor sunk into a pocket drawn with numbers",
        set_up: |bench| {
            bench.plate("mount", 60, 60);
            bench.pocket("mount", 36.6, 2.0);
            bench.on_it("mount", "motor", "pocket.end");
            bench.drill("pocket.end", 13.0);
        },
        at: ("mount", "it"),
        to: "wide-motor",
        has: &[],
    },
];

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn at_least_eight_of_ten_swaps_need_no_edit_by_hand() {
    let mut by_hand = Vec::new();
    let scratch = tempfile::TempDir::new().unwrap();
    let mut bench = project(&scratch.path().join("swaps"));
    let empty = bench.path.transactions().state().clone();
    for case in &CASES {
        (case.set_up)(&mut bench);
        let name = case.name;
        let wrong = bench.wrong();
        assert!(wrong.is_empty(), "{name}: {wrong:?} before the swap");
        let before = bench.path.transactions().state().clone();
        let envelope = bench.swap(case.at.0, case.at.1, case.to);
        assert!(envelope.ok, "{name}: {:?}", envelope.error);
        let said = says(&envelope);
        let wrong = bench.wrong();
        // The two say the same: whether somebody has to look.
        assert_eq!(
            said.is_empty(),
            wrong.is_empty(),
            "{name}: {said:?}, {wrong:?}, {:?}",
            envelope.followed
        );
        if wrong.is_empty() {
            for (path, value) in case.has {
                assert_eq!(bench.has(path), *value, "{name}: {path}");
            }
        } else {
            by_hand.push(name);
        }
        undo(&mut bench.path);
        assert_eq!(*bench.path.transactions().state(), before, "{name}: undo");
        while *bench.path.transactions().state() != empty {
            undo(&mut bench.path);
        }
    }
    assert_eq!(by_hand, [CASES[9].name], "AC-07 asks for eight of ten");
}

/// Asks for the swap of the component `it` of `part` for `to` and gives the
/// codes of what it says, each with its length and the feature or the place it
/// is about.
fn misfits(bench: &mut Bench, part: &str, to: &str) -> Vec<(String, Option<f64>, String)> {
    let envelope = bench.swap(part, "it", to);
    assert!(envelope.ok, "{to}: {:?}", envelope.error);
    let said = says(&envelope);
    let about = |w: &Warning| w.reference.clone().or(w.feature.clone()).unwrap();
    said.iter()
        .map(|w| (w.code.clone(), w.mm, about(w)))
        .collect()
}

/// The ticket's own three: a hole too close to an edge, a shaft too short and
/// a space that has to stay free. And what is not new is not said.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn what_no_longer_fits_is_said_with_its_length() {
    let scratch = tempfile::TempDir::new().unwrap();
    let mut bench = project(&scratch.path().join("swaps"));
    let empty = bench.path.transactions().state().clone();
    bench.mount("motor", (60, 60), 13.0, 10);
    let said = misfits(&mut bench, "mount", "huge-motor");
    let said: Vec<_> = said
        .iter()
        .map(|(code, mm, at)| (code.as_str(), *mm, at.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            // 30 mm to the edge, 27.5 mm to the screw, and half of 4.8 mm.
            ("SWAP_EDGE", Some(0.1), "screws"),
            ("SWAP_SHAFT_SHORT", Some(8.0), "it"),
        ]
    );
    // The next one has the same shaft, and its holes are as near to the edge.
    assert_eq!(misfits(&mut bench, "mount", "huge-motor-too"), []);
    while *bench.path.transactions().state() != empty {
        undo(&mut bench.path);
    }

    // A wall beside the motor, 19 mm from its axis: its can is in it, and with
    // the other one the space it keeps free is.
    bench.by_itself("motor", json!({}));
    let shaft = json!({ "component": "it", "item": "shaft" });
    bench.hole(
        "mount",
        "bore",
        shaft,
        json!({ "kind": "plain", "diameter_mm": 18 }),
    );
    let rect = json!({ "centre_mm": [21, 0], "length_mm": 4, "width_mm": 40 });
    bench.does(
        "add_sketch",
        json!({ "part": "mount", "id": "beside", "intent": "Beside the motor",
                "on": { "face": "plate.end" }, "entities": [{ "id": "r", "rect": rect }] }),
    );
    bench.does(
        "add_extrude",
        json!({ "part": "mount", "id": "wall", "intent": "A wall", "profile": "beside",
                "distance_mm": 20, "operation": "add" }),
    );
    let said = misfits(&mut bench, "it", "wide-motor");
    assert_eq!(
        said,
        [("SWAP_HITS".to_string(), Some(2.0), "mount".to_string())]
    );
    undo(&mut bench.path);
    let said = misfits(&mut bench, "it", "hot-motor");
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0].0, "SWAP_KEEPS_FREE");
}

/// ACW-270: an opening a little narrower than what goes in it is said too,
/// though the overlap is too small to be a collision. One it slides into is
/// not.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn an_opening_a_little_too_narrow_is_said() {
    let scratch = tempfile::TempDir::new().unwrap();
    let mut bench = project(&scratch.path().join("swaps"));
    let empty = bench.path.transactions().state().clone();
    // The motor of 28 mm goes, and the one of 36 mm comes. The size is for a side.
    for (inner, wants) in [(35.9, Some(0.05)), (36.2, None)] {
        bench.plate("mount", 60, 60);
        bench.on_it("mount", "small-motor", "plate.end");
        let circle =
            |id: &str, d: f64| json!({ "id": id, "circle": { "centre_mm": [0, 0], "d_mm": d } });
        bench.does(
            "add_sketch",
            json!({ "part": "mount", "id": "round", "intent": "Round the motor",
                    "on": { "face": "plate.end" },
                    "entities": [circle("outer", 46.0), circle("inner", inner)] }),
        );
        bench.does(
            "add_extrude",
            json!({ "part": "mount", "id": "collar", "intent": "Holds the motor",
                    "profile": "round", "distance_mm": 12, "operation": "add" }),
        );
        let said = misfits(&mut bench, "mount", "motor");
        let tight: Vec<_> = said
            .iter()
            .filter(|(code, ..)| code == "SWAP_TIGHT")
            .collect();
        assert_eq!(
            tight.len(),
            usize::from(wants.is_some()),
            "{inner}: {said:?}"
        );
        if let (Some(wants), Some((_, mm, _))) = (wants, tight.first()) {
            assert!((mm.unwrap() - wants).abs() < 0.005, "{said:?}");
        }
        assert!(
            !said.iter().any(|(code, ..)| code == "SWAP_HITS"),
            "{said:?}"
        );
        while *bench.path.transactions().state() != empty {
            undo(&mut bench.path);
        }
    }
}

/// ACW-264: a component that takes the sizes somebody has measured since does
/// so in every part that holds it, and each says what no longer fits.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn new_sizes_say_what_no_longer_fits_in_every_part() {
    let scratch = tempfile::TempDir::new().unwrap();
    let mut bench = project(&scratch.path().join("swaps"));
    for part in ["mount", "twin"] {
        bench.plate(part, 60, 60);
        bench.on_it(part, "motor", "plate.end");
        let through = json!({ "kind": "clearance", "size": "M3" });
        bench.hole(part, "screws", json!({ "component": "it" }), through);
    }
    bench.measured("motor", "huge-motor");
    let took = bench.swap("mount", "it", "motor");
    assert!(took.ok, "{:?}", took.error);
    for line in ["mount/screws: size M3 to M4", "twin/screws: size M3 to M4"] {
        assert!(took.followed.contains(&line.into()), "{:?}", took.followed);
    }
    let edges = says(&took).into_iter().filter(|w| w.code == "SWAP_EDGE");
    let edges: Vec<_> = edges.map(|w| (w.part.as_deref().unwrap(), w.mm)).collect();
    assert_eq!(edges, [("mount", Some(0.1)), ("twin", Some(0.1))]);
    // Taken once more they are the same, and nothing follows.
    let again = bench.swap("twin", "it", "motor");
    assert!(again.followed.is_empty() && says(&again).is_empty());
}

/// A mount that is printed in pieces takes the new motor as a whole one does:
/// what follows is said once, and the pieces have it too (F-803).
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_mount_in_pieces_follows_like_a_whole_one() {
    let scratch = tempfile::TempDir::new().unwrap();
    let mut bench = project(&scratch.path().join("swaps"));
    let empty = bench.path.transactions().state().clone();
    let by_hand: fn(&mut Bench) = |bench| bench.mount("motor", (120, 60), 13.0, 10);
    let ready: fn(&mut Bench) = |bench| bench.ready("motor_mount", json!({ "motor": "motor" }));
    for (set_up, feature, cut) in [(by_hand, "it", 40), (ready, "motor", 0)] {
        set_up(&mut bench);
        let whole = bench.swap("mount", feature, "wide-motor");
        assert!(whole.ok, "{:?}", whole.error);
        assert!(!whole.followed.is_empty());
        undo(&mut bench.path);

        let cuts = json!([{ "id": "c1", "across": "X", "at_mm": cut }]);
        bench.does("split_part", json!({ "part": "mount", "cuts": cuts }));
        let split = bench.path.transactions().state().clone();
        let pieces: Vec<String> = pieces::of(&split, "mount")
            .into_iter()
            .map(str::to_string)
            .collect();
        assert_eq!(pieces.len(), 2);
        let swapped = bench.swap("mount", feature, "wide-motor");
        assert!(swapped.ok, "{:?}", swapped.error);
        assert_eq!(swapped.followed, whole.followed);
        let codes =
            |of: &Envelope| -> Vec<String> { says(of).iter().map(|w| w.code.clone()).collect() };
        assert_eq!(codes(&swapped), codes(&whole));
        let state = bench.path.transactions().state();
        let has = |part: &str| {
            let features = state.part(part).unwrap()["features"].as_array().unwrap();
            let holds = features.iter().find(|f| f["id"] == feature).unwrap();
            holds["component"].clone()
        };
        for piece in &pieces {
            assert_eq!(has(piece), "wide-motor");
        }
        undo(&mut bench.path);
        assert_eq!(*bench.path.transactions().state(), split);
        while *bench.path.transactions().state() != empty {
            undo(&mut bench.path);
        }
    }
}

/// ACW-247: in a car that started from a layout, the ready-made housing takes
/// the place of the differential that stood there by itself. A swap of the one
/// it holds takes the layout's sizes along, makes the housing again, and is
/// one step. No second differential comes of it.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_swap_in_a_car_from_a_layout_takes_its_sizes_along() {
    let dir = tempfile::tempdir().unwrap();
    let mut bench = empty(dir.path());
    bench.does("start_layout", json!({ "layout": "suspension_car" }));
    let differentials = |bench: &Bench| -> Vec<String> {
        let state = bench.path.transactions().state();
        let all = state.part_ids().flat_map(|part| pieces::own(state, part));
        let bought = all.filter(|feature| feature["type"] == "component");
        let bought = bought.map(|feature| feature["component"].as_str().unwrap().to_owned());
        let bought: Vec<String> = bought.collect();
        let values = state.params().evaluate();
        let held = state.layout().holds("differential", state, &values);
        assert_eq!(held.as_ref(), bought.last());
        let broken = state.layout().misses(state);
        assert!(broken.is_empty(), "{broken:?}");
        bought
    };
    let slot = |bench: &Bench| {
        let layout = bench.path.transactions().state().layout();
        slot_input(layout.slot("differential").unwrap())
    };
    let mut alone = slot(&bench);
    alone.insert("component".into(), json!("long-case"));
    bench.does("place_part", json!(alone));
    let of = |expr: &str| json!({ "expr": expr });
    let values = json!({ "differential": "long-case", "hinge_y": of("hinge_y"),
        "hinge_z": of("hinge_drop"), "axis_h": of("axle_h - ride_height - plate_t") });
    bench.ready("differential_housing", values);
    let stands = json!({ "part": "mount", "on": { "skeleton": "rear_axle" } });
    let put = bench.does("place_part", stands);
    assert!(put.warnings.iter().any(|one| one.code == "SLOT_BROUGHT"));
    assert_eq!(differentials(&bench), ["long-case"]);
    let before = bench.path.transactions().state().clone();

    let made = bench.swap("mount", "differential", "short-case");
    assert!(made.ok, "{:?}", made.error);
    assert_eq!(differentials(&bench), ["short-case"]);
    for line in [
        "differential_case: 30 mm to 28 mm",
        "differential_d: 38 mm to 36 mm",
        "mount_case_l: 30 mm to 28 mm",
    ] {
        let said = made.followed.iter().filter(|one| *one == line).count();
        assert_eq!(said, 1, "{line}: {:?}", made.followed);
    }
    // The outputs end where they did, and so nothing hangs elsewhere.
    let moved = made.followed.iter().any(|one| one.starts_with("hinge_y"));
    assert!(!moved, "{:?}", made.followed);
    assert_eq!(says(&made), Vec::<&Warning>::new());
    let sizes = made.warnings.iter().filter(|one| one.code == "SLOT_SIZES");
    assert_eq!(sizes.count(), 1, "{:?}", made.warnings);
    undo(&mut bench.path);
    assert_eq!(bench.path.transactions().state(), &before);
}

/// Two points or two ways that are the same, but for rounding.
#[track_caller]
fn same(what: &str, is: [f64; 3], wants: [f64; 3]) {
    let off = std::array::from_fn::<f64, 3, _>(|i| (is[i] - wants[i]).abs());
    assert!(
        off.iter().all(|off| *off < 1e-6),
        "{what}: {is:?}, not {wants:?}"
    );
}

/// Whether each made-up motor in the part `mount` is where the core says that
/// the part brings it: its seat, and two of its threads.
fn stands_as_the_core_says(bench: &mut Bench, motors: &[&str]) {
    let shown = bench.path.shown(&["mount"]);
    let mount = shown.iter().find(|(part, _)| part == "mount").unwrap();
    let Shown::Request {
        outcome: Some(Ok(made)),
        ..
    } = &mount.1
    else {
        panic!("{:?}", mount.1);
    };
    let places = bench.path.places();
    let (_, Placed::At(stands)) = places.iter().find(|(place, _)| place == "mount").unwrap() else {
        panic!("{places:?}");
    };
    let state = bench.path.transactions().state();
    let values = state.params().evaluate();
    let brought = carried::brought(state, &values);
    let ids: Vec<&str> = brought.iter().map(|one| one.feature.as_str()).collect();
    assert_eq!(ids, motors);
    // A way in a space that stands at `pose`.
    let way = |pose: &Pose, of: [f64; 3]| {
        let to = pose.apply(of);
        std::array::from_fn::<f64, 3, _>(|i| to[i] - pose.move_mm[i])
    };
    for one in &brought {
        let id = &one.feature;
        let core = one.pose.unwrap_or_else(|| panic!("{id} is nowhere"));
        let frames = &made["standard_parts"][id]["frames"];
        let read = |face: &str, what: &str| -> [f64; 3] {
            serde_json::from_value(frames[format!("{id}{face}")][what].clone()).unwrap()
        };
        let dot = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| a[i] * b[i]).sum::<f64>();
        // It sits on Z = 0 of its own space and looks down there.
        let out = way(stands, read(".seat", "direction"));
        same(
            &format!("the seat of {id}"),
            out,
            way(&core, [0.0, 0.0, -1.0]),
        );
        let seat = stands.apply(read(".seat", "point"));
        let off = dot(out, seat) - dot(out, core.move_mm);
        assert!(off.abs() < 1e-6, "the seat of {id} is {off} mm off");
        // Its threads, on a circle of 25 mm.
        for (thread, at) in [
            ("[m1].wall", [12.5, 0.0, 0.0]),
            ("[m2].wall", [0.0, 12.5, 0.0]),
        ] {
            let along = way(stands, read(thread, "direction"));
            let is = stands.apply(read(thread, "point"));
            let wants = core.apply(at);
            // The worker may name any point of the axis.
            let past = dot(along, wants) - dot(along, is);
            let is = std::array::from_fn(|i| is[i] + past * along[i]);
            same(&format!("{id}{thread}"), is, wants);
        }
    }
}

/// F-413: where the core puts a component that lies on a flat end of an
/// extrusion, before anything is built, is where the worker puts it
/// (Appendix B, 4.2 and 4.3), and the same for a part that such an end holds.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_component_on_an_end_stands_where_the_core_says() {
    let scratch = tempfile::TempDir::new().unwrap();
    let mut bench = project(scratch.path());
    bench.plate("mount", 120, 80);
    let part = |mut input: Value| {
        input["part"] = json!("mount");
        input["intent"] = json!("One of its ends");
        input
    };
    let rect = |centre: [f64; 2], l: u32, w: u32| json!([{ "id": "r", "rect": { "centre_mm": centre, "length_mm": l, "width_mm": w } }]);
    let round =
        |centre: [f64; 2]| json!([{ "id": "c", "circle": { "centre_mm": centre, "d_mm": 14 } }]);
    let tilt = json!({ "about": "X", "angle_deg": 30, "hinge_mm": -30 });
    for (id, on, entities, with) in [
        (
            "wall",
            json!({ "plane": "XZ", "offset_mm": -10 }),
            rect([0.0, 20.0], 100, 40),
            json!({ "distance_mm": 6, "direction": "reverse", "operation": "add" }),
        ),
        (
            "rib",
            json!({ "plane": "YZ", "offset_mm": 20 }),
            rect([-12.0, 15.0], 30, 30),
            json!({ "distance_mm": 3, "direction": "symmetric", "operation": "add" }),
        ),
        (
            "ramp",
            json!({ "plane": "XY", "offset_mm": 4, "tilt": tilt }),
            rect([-30.0, -30.0], 20, 20),
            json!({ "distance_mm": 12, "operation": "add" }),
        ),
        (
            "boss",
            json!({ "face": "wall.start" }),
            round([-30.0, 25.0]),
            json!({ "distance_mm": 7, "operation": "add" }),
        ),
        (
            "pocket",
            json!({ "face": "plate.end" }),
            round([45.0, -25.0]),
            json!({ "distance_mm": 2, "direction": "reverse", "operation": "cut" }),
        ),
    ] {
        let sketch = format!("{id}_outline");
        bench.does(
            "add_sketch",
            part(json!({ "id": sketch, "on": on, "entities": entities })),
        );
        let mut extrude = part(with);
        extrude["id"] = json!(id);
        extrude["profile"] = json!(sketch);
        bench.does("add_extrude", extrude);
    }
    let mut motors = Vec::new();
    for (id, face, with) in [
        ("on_plate", "plate.end", json!({ "at_mm": [10, -5] })),
        (
            "under_plate",
            "plate.start",
            json!({ "at_mm": [10, -5], "turn_deg": 20 }),
        ),
        (
            "before_wall",
            "wall.start",
            json!({ "at_mm": [30, 20], "turn_deg": -35 }),
        ),
        (
            "behind_wall",
            "wall.end",
            json!({ "at_mm": [30, 20], "offset_mm": 2 }),
        ),
        ("left_of_rib", "rib.start", json!({ "turn_deg": 10 })),
        (
            "right_of_rib",
            "rib.end",
            json!({ "at_mm": [5, 7], "reverse": true }),
        ),
        (
            "on_ramp",
            "ramp.end",
            json!({ "at_mm": [-30, -20], "turn_deg": 50 }),
        ),
        ("on_boss", "boss.end", json!({ "at_mm": [30, 25] })),
        (
            "in_pocket",
            "pocket.end",
            json!({ "at_mm": [45, -25], "turn_deg": 5 }),
        ),
    ] {
        let mut input = part(with);
        input["id"] = json!(id);
        input["component"] = json!("motor");
        input["on"] = json!({ "face": face });
        bench.does("add_component", input);
        motors.push(id);
    }
    for held in [
        json!({ "on": { "skeleton": "deck" }, "offset_mm": [7, 0, 3], "turn_deg": [0, 0, 25] }),
        json!({ "on": { "skeleton": "deck" }, "anchor": { "face": "wall.end" } }),
        json!({ "on": { "skeleton": "deck" }, "anchor": { "face": "ramp.end" }, "flip": true,
                "offset_mm": [0, 4, 0], "turn_deg": [0, 0, 60] }),
    ] {
        bench.does("place_part", part(held));
        stands_as_the_core_says(&mut bench, &motors);
    }
}

/// F-413: a ready-made motor mount in a car from a layout fills the place of
/// its motor on the real worker too. Another motor for it is one step, with
/// the sizes that the layout and the mount take from it.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_motor_of_a_mount_fills_its_slot_and_so_does_the_next_one() {
    let scratch = tempfile::TempDir::new().unwrap();
    let mut bench = empty(scratch.path());
    bench.does("start_layout", json!({ "layout": "rc_car" }));
    let gap = json!({ "expr": "axle_h - ride_height - plate_t - 4 mm - motor_d / 2" });
    bench.ready("motor_mount", json!({ "motor": MABUCHI, "gap": gap }));
    let offset = json!([{ "expr": "-wheelbase / 2 + drive_centre" }, { "expr": "motor_l / 2" }, 0]);
    let stands = json!({ "part": "mount", "on": { "skeleton": "deck" }, "offset_mm": offset,
                         "intent": "On the plate" });
    bench.does("place_part", stands);
    let filled = |bench: &Bench| {
        let state = bench.path.transactions().state();
        let broken = state.layout().misses(state);
        assert!(broken.is_empty(), "{broken:?}");
        state
            .layout()
            .holds("motor", state, &state.params().evaluate())
    };
    assert_eq!(filled(&bench).as_deref(), Some(MABUCHI));
    // ACW-269: what a plan says of the motor is measured on that one.
    let state = bench.path.transactions().state().clone();
    let values = state.params().evaluate();
    let stands = state.layout().brings("motor", &state, &values).unwrap().0;
    let high = stands.pose.unwrap().move_mm[2];
    let plan: SubmitPlanInput = serde_json::from_value(json!({
        "steps": ["Put the motor on its mount"],
        "components": [{ "part": "motor", "component": MABUCHI, "held_by": "mount" }],
        "assertions": [
            { "id": "free", "kind": "no_collisions", "part": "motor" },
            { "id": "goes_in", "kind": "can_be_assembled", "part": "motor" },
            { "id": "high", "kind": "position", "part": "motor", "place": "motor", "axis": "Z",
              "min_mm": high - 0.01, "max_mm": high + 0.01 },
        ],
    }))
    .unwrap();
    let checks = bench.path.verify(&plan, Depth::Full, None).checks;
    let of_motor = ["free", "goes_in", "high", "layout.motor"];
    for id in of_motor {
        let check = checks.iter().find(|check| check.id == id).unwrap();
        assert_eq!(check.status, Status::Passed, "{check:?}");
    }
    let made = bench.swap("mount", "motor", MOTOR);
    assert!(made.ok, "{:?}", made.error);
    for line in ["motor_l: 50 mm to 52 mm", "mount_gap: 1.6 mm to 1.5 mm"] {
        assert!(
            made.followed.iter().any(|one| one == line),
            "{line}: {:?}",
            made.followed
        );
    }
    assert_eq!(says(&made), Vec::<&Warning>::new());
    assert_eq!(filled(&bench).as_deref(), Some(MOTOR));
}

/// A swap that cannot work changes nothing and says why.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_swap_that_cannot_work_changes_nothing_and_says_why() {
    let scratch = tempfile::TempDir::new().unwrap();
    let mut bench = project(&scratch.path().join("swaps"));
    bench.mount("motor", (50, 50), 13.0, 10);
    let before = bench.path.transactions().state().clone();
    for (to, why) in [
        // Its holes lie beside the plate.
        ("huge-motor", "lies off the face it is drilled into"),
        // It is held by nothing the app knows.
        ("battery", "no mounting holes"),
        ("nobody-sells-it", "nobody-sells-it"),
    ] {
        let envelope = bench.swap("mount", "it", to);
        assert!(!envelope.ok, "{to} was taken");
        let err = envelope.error.unwrap();
        assert!(err.message.contains(why), "{to}: {}", err.message);
        assert_eq!(*bench.path.transactions().state(), before);
    }
}

/// The way in the window: the list of others, the preview that changes
/// nothing, the swap as one step, and the assistant, which hears what the app
/// found when the user asks it to repair the rest.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_window_swaps_a_motor_and_the_assistant_hears_what_is_left() {
    let scratch = tempfile::TempDir::new().unwrap();
    let model = Arc::new(Scripted::new("scripted", [Script::reply(&["I will."])]));
    let run = window::start(scratch.path(), Some(model.clone()));
    let pla = json!({ "printer": "bambu-lab-p1s", "material": "pla" });
    run.change(
        "edit_call",
        json!({ "tool": "set_target", "input": pla, "label": "Target", "confirmed": true }),
    );
    run.edit("create_part", json!({ "part": "mount" }));
    let rect = json!({ "centre_mm": [0, 0], "length_mm": 50, "width_mm": 50 });
    run.edit(
        "add_sketch",
        json!({ "part": "mount", "id": "outline", "intent": "From above", "on": { "plane": "XY" },
                "entities": [{ "id": "r", "rect": rect }] }),
    );
    run.edit(
        "add_extrude",
        json!({ "part": "mount", "id": "plate", "intent": "The plate", "profile": "outline",
                "distance_mm": 5, "operation": "new" }),
    );
    run.edit(
        "add_component",
        json!({ "part": "mount", "id": "motor", "intent": "It drives", "component": MOTOR,
                "on": { "face": "plate.end" } }),
    );
    // Its screws go through into the can: 5 mm of plate, and 5.5 mm of thread.
    run.edit(
        "add_hole",
        json!({ "part": "mount", "id": "screws", "intent": "For its screws", "kind": "clearance",
                "size": "M3", "on": { "face": "plate.end" }, "at": { "component": "motor" },
                "depth_mm": "through" }),
    );
    let asked = json!({ "part": "mount", "id": "motor" });
    let others = run.invoke("component_swaps", asked).unwrap();
    assert_eq!(others["was"]["id"], MOTOR);
    assert_eq!(others["others"][0]["id"], MABUCHI);
    let differs = &others["others"][0]["differs"];
    assert_eq!(*differs, json!(["envelope", "mount", "shaft", "mass"]));
    let refused = run.invoke("component_swaps", json!({ "part": "mount", "id": "plate" }));
    assert_eq!(refused.unwrap_err()["code"], "no_component");
    // No swap yet, so there is nothing to ask about.
    let refused = run.invoke("chat_ask_swap", json!({ "text": "Repair it" }));
    assert_eq!(refused.unwrap_err()["code"], "no_swap");

    let steps = run.undo().as_array().unwrap().len();
    let to = json!({ "part": "mount", "id": "motor", "set": { "component": MABUCHI } });
    run.edit("set_feature", to);
    assert_eq!(run.undo().as_array().unwrap().len(), steps + 1);
    let text = "Repair what no longer fits.";
    run.invoke("chat_ask_swap", json!({ "text": text }))
        .unwrap();
    run.wait_for(|slices| slices["chat"]["turn"] == Value::Null);
    let requests = model.requests();
    let parts = &requests.last().unwrap().messages.last().unwrap().parts;
    let texts = parts.iter().filter_map(|part| match part {
        Part::Text(text) => Some(text.as_str()),
        _ => None,
    });
    let sent = texts.collect::<Vec<_>>().join("\n");
    for said in [MOTOR, MABUCHI, "part \"mount\"", text] {
        assert!(sent.contains(said), "{said:?} is not in {sent}");
    }
    // After another change what was measured may not be so any more.
    let thicker = json!({ "part": "mount", "id": "plate", "set": { "distance_mm": 6 } });
    run.edit("set_feature", thicker);
    let refused = run.invoke("chat_ask_swap", json!({ "text": text }));
    assert_eq!(refused.unwrap_err()["code"], "no_swap");
}

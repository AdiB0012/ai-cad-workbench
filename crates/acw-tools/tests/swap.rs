//! F-405: one bought component in place of another, on the command path. What
//! follows is worked out here from the specs and the rules engine; whether it
//! fits is measured by the worker (`crates/acw-app/tests/component_swaps.rs`).

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, RwLock};

use acw_core::transaction::NoJournal;
use acw_core::{ProjectState, Transactions};
use acw_print::Catalog;
use acw_rules::component::Component;
use acw_tools::assembly::slot_input;
use acw_tools::swap::others::others;
use acw_tools::{
    Actor, CommandPath, Confirmation, Context, Envelope, LibraryExecutor, MemoryLog, Registry,
    Request, Sinks, Unchecked,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-30T10:00:00Z";
const MOTOR: &str = "hobbywing-quicrun-3652sl-g2";
const MABUCHI: &str = "mabuchi-rs-540sh";
const SHOCK: &str = "rc4wd-king-dual-spring-110";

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

fn circle(thread: &str, d: f64, count: u32, deep: f64) -> Value {
    json!({ "holes": [
        { "thread": thread, "pitch_circle_mm": d, "count": count, "depth_mm": deep }
    ] })
}

/// A motor of `wide` mm with a boss, and `mount` in its face.
fn motor(id: &str, wide: f64, boss: f64, mount: Value) -> Component {
    made_up(
        id,
        "motor_brushless",
        round(wide, 60.0),
        json!({
            "boss": { "diameter_mm": boss, "height_mm": 3.0 },
            "shaft": { "diameter_mm": 5.0, "length_mm": 17.0, "side": "mount" },
            "mount": mount
        }),
    )
}

struct Bench {
    path: CommandPath,
    library: Arc<RwLock<Catalog>>,
}

impl Bench {
    /// A project made for PLA on the P1S, with the built-in library and
    /// `more` in it.
    fn new(more: Vec<Component>) -> Self {
        let catalog = Catalog::builtin().unwrap();
        let mut library = catalog.components().to_vec();
        library.extend(more);
        let catalog = Arc::new(RwLock::new(catalog.with_components(library)));
        let mut bench = Self {
            path: CommandPath::new(
                Registry::new(),
                Box::new(LibraryExecutor::new(catalog.clone())),
                Box::new(Unchecked),
                Transactions::new(ProjectState::new(), 1),
            ),
            library: catalog,
        };
        let pla = json!({ "printer": "bambu-lab-p1s", "material": "pla" });
        bench.does("set_target", pla);
        bench
    }

    fn hand(&mut self, tool: &str, input: Value) -> Envelope {
        let based_on = self.path.transactions().revision();
        let confirmation = Registry::new()
            .check(&Context::user(), tool, &input)
            .ok()
            .map(|checked| Confirmation::user_clicked(&checked));
        self.path.hand(
            Request {
                tool,
                input: &input,
                confirmation: confirmation.as_ref(),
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

    fn does(&mut self, tool: &str, input: Value) -> Envelope {
        let envelope = self.hand(tool, input);
        assert!(envelope.ok, "{tool}: {:?}", envelope.error);
        envelope
    }

    /// The library's component `id` with what the user has measured.
    fn measured(&self, id: &str, with: Value) {
        let mut catalog = self.library.write().unwrap();
        let mut library = catalog.components().to_vec();
        let one = library.iter_mut().find(|one| one.id == id).unwrap();
        let mut spec = serde_json::to_value(&*one).unwrap();
        for (key, value) in with.as_object().unwrap() {
            spec[key] = value.clone();
        }
        *one = Component::pinned(id, &spec).unwrap();
        *catalog =
            std::mem::replace(&mut *catalog, Catalog::builtin().unwrap()).with_components(library);
    }

    fn undo(&mut self) {
        let based_on = self.path.transactions().revision();
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        };
        self.path
            .undo(Actor::User, based_on, AT, &mut sinks)
            .unwrap();
    }

    fn state(&self) -> &ProjectState {
        self.path.transactions().state()
    }

    /// A plate of 60 x 60 mm that holds the motor `of` on its upper face.
    fn plate(of: &str, more: Vec<Component>) -> Self {
        let mut bench = Self::new(more);
        bench.does("create_part", json!({ "part": "mount" }));
        bench.block("mount");
        bench.does(
            "add_component",
            json!({ "part": "mount", "id": "motor", "intent": "It drives the car",
                    "component": of, "on": { "face": "plate.end" } }),
        );
        bench
    }

    fn block(&mut self, part: &str) {
        self.does(
            "add_sketch",
            json!({ "part": part, "id": "outline", "intent": "From above", "on": { "plane": "XY" },
                "entities": [{ "id": "r", "rect": {
                    "centre_mm": [0, 0], "length_mm": 60, "width_mm": 60 } }] }),
        );
        self.does(
            "add_extrude",
            json!({ "part": part, "id": "plate", "intent": "The plate", "profile": "outline",
                    "distance_mm": 5, "operation": "new" }),
        );
    }

    fn hole(&mut self, part: &str, id: &str, at: Value, with: Value) {
        let mut input = json!({ "part": part, "id": id, "intent": "For the component",
            "on": { "face": "plate.end" }, "at": at, "depth_mm": "through" });
        for (key, value) in with.as_object().unwrap() {
            input[key] = value.clone();
        }
        if input["kind"] == "heat_insert" {
            input.as_object_mut().unwrap().remove("depth_mm");
        }
        self.does("add_hole", input);
    }

    fn screws(&mut self, part: &str, hole: &str, size: &str, long: impl Into<Value>) {
        let long = long.into();
        self.does(
            "add_standard_part",
            json!({ "part": part, "id": "bolts", "intent": "They hold it", "kind": "screw",
                    "size": size, "length_mm": long, "on": { "face": "plate.start" },
                    "at": { "hole": hole } }),
        );
    }

    /// The component `of` by itself on the deck, 5 mm above the skeleton's
    /// lower plane.
    fn put(&mut self, part: &str, of: &str) {
        for (name, high) in [("deck", 5), ("under", 0)] {
            let origin = json!({ "plane": "XY", "offset_mm": high });
            self.does(
                "set_skeleton",
                json!({ "name": name, "plane": origin, "intent": "Where things stand" }),
            );
        }
        self.does(
            "place_part",
            json!({ "part": part, "component": of, "on": { "skeleton": "deck" },
                    "intent": "It works by itself" }),
        );
    }

    fn swap(&mut self, part: &str, feature: &str, to: &str) -> Envelope {
        let input = json!({ "part": part, "id": feature, "set": { "component": to } });
        self.hand("set_feature", input)
    }

    fn feature(&self, part: &str, id: &str) -> Value {
        let features = self.state().part(part).unwrap()["features"]
            .as_array()
            .unwrap();
        features.iter().find(|f| f["id"] == id).unwrap().clone()
    }

    fn source(&self, name: &str) -> &str {
        self.state().params().source(name).unwrap()
    }
}

fn followed(envelope: &Envelope) -> Vec<&str> {
    envelope.followed.iter().map(String::as_str).collect()
}

/// The codes of what the swap says beside the sizes nobody has measured.
fn codes(envelope: &Envelope) -> Vec<&str> {
    let codes = envelope.warnings.iter().map(|w| w.code.as_str());
    codes.filter(|code| code.starts_with("SWAP_")).collect()
}

/// What the swap refuses it with, with the project as it was.
fn refused(bench: &mut Bench, part: &str, feature: &str, to: &str) -> String {
    let before = bench.state().clone();
    let envelope = bench.swap(part, feature, to);
    assert!(!envelope.ok, "{to} was taken");
    assert_eq!(*bench.state(), before, "a refused swap changed something");
    envelope.error.unwrap().message.clone()
}

/// F-405: the holes, the bore, the screws and their length follow, and one
/// undo takes all of it back.
#[test]
fn what_was_made_for_the_motor_follows_and_one_undo_takes_it_back() {
    let old = motor("old", 36.0, 12.0, circle("M3", 25.0, 4, 6.0));
    let new = motor("new", 42.0, 16.0, circle("M4", 30.0, 4, 4.0));
    let mut bench = Bench::plate("old", vec![old, new]);
    bench.does(
        "set_parameter",
        json!({ "name": "bore_d", "value": "13 mm" }),
    );
    let shaft = json!({ "component": "motor", "item": "shaft" });
    let plain = json!({ "kind": "plain", "diameter_mm": { "expr": "bore_d" } });
    bench.hole("mount", "bore", shaft, plain);
    let through = json!({ "kind": "clearance", "size": "M3" });
    bench.hole("mount", "screws", json!({ "component": "motor" }), through);
    // It ends 5 mm in the motor, through 5 mm of plate.
    bench.screws("mount", "screws", "M3", 10);
    let before = bench.state().clone();

    let envelope = bench.swap("mount", "motor", "new");
    assert!(envelope.ok, "{:?}", envelope.error);
    assert_eq!(
        followed(&envelope),
        [
            "bore_d: 13 mm to 17 mm",
            "mount/screws: size M3 to M4",
            // 4 mm of thread behind 5 mm of plate.
            "mount/bolts: length_mm 10 to 8, size M3 to M4",
        ]
    );
    assert_eq!(codes(&envelope), ["SWAP_UNCHECKED"]);
    assert_eq!(bench.feature("mount", "motor")["component"], "new");
    let ids: Vec<&str> = bench.state().components().map(|(id, _)| id).collect();
    assert_eq!(ids, ["new"], "the old one's spec left with it");

    bench.undo();
    assert_eq!(*bench.state(), before);
}

/// The preview of the window and the assistant's own call say the same.
#[test]
fn a_component_put_in_the_place_of_itself_moves_nothing() {
    let mut bench = Bench::plate(MOTOR, Vec::new());
    let through = json!({ "kind": "clearance", "size": "M3" });
    bench.hole("mount", "screws", json!({ "component": "motor" }), through);
    let before = bench.state().clone();
    let envelope = bench.swap("mount", "motor", MOTOR);
    assert!(followed(&envelope).is_empty() && codes(&envelope).is_empty());
    assert_eq!(*bench.state(), before);
}

/// An insert is sized by its outside, so it takes the usual one of the new
/// thread; the servo's own ears have plain holes.
#[test]
fn heat_inserts_take_the_new_thread() {
    let servo = |id: &str, thread: &str, wide: f64| {
        let body = json!({ "shape": "box", "length_mm": 40, "width_mm": 20, "height_mm": 38 });
        let holes = json!([{ "thread": thread, "spacing_x_mm": 49.5, "spacing_y_mm": 10,
                             "diameter_mm": wide }]);
        let flange = json!({ "length_mm": 56, "width_mm": 20, "thickness_mm": 2.5 });
        let with = json!({ "flange": flange, "mount": { "holes": holes } });
        made_up(id, "servo", body, with)
    };
    let more = vec![servo("old", "M3", 3.4), servo("new", "M4", 4.5)];
    let mut bench = Bench::plate("old", more);
    let insert = json!({ "kind": "heat_insert", "size": "M3x5.7" });
    bench.hole("mount", "screws", json!({ "component": "motor" }), insert);
    let envelope = bench.swap("mount", "motor", "new");
    assert!(envelope.ok, "{:?}", envelope.error);
    let size = bench.feature("mount", "screws")["size"].clone();
    assert!(size.as_str().unwrap().starts_with("M4x"), "{size}");
}

/// A hole that goes by numbers of others keeps going by them.
#[test]
fn a_bore_others_share_a_number_with_gets_a_size_of_its_own() {
    let old = motor("old", 36.0, 12.0, circle("M3", 25.0, 4, 6.0));
    let new = motor("new", 36.0, 9.0, circle("M3", 25.0, 4, 6.0));
    let mut bench = Bench::plate("old", vec![old, new]);
    bench.does("set_parameter", json!({ "name": "d", "value": "13 mm" }));
    let shaft = json!({ "component": "motor", "item": "shaft" });
    let plain = json!({ "kind": "plain", "diameter_mm": { "expr": "d" } });
    bench.hole("mount", "bore", shaft, plain.clone());
    bench.hole(
        "mount",
        "other",
        json!([{ "id": "a", "at_mm": [22, 22] }]),
        plain,
    );
    let envelope = bench.swap("mount", "motor", "new");
    assert!(envelope.ok, "{:?}", envelope.error);
    assert_eq!(bench.source("d"), "13 mm");
    assert_eq!(bench.feature("mount", "bore")["diameter"], "(d) - 3 mm");
    assert_eq!(bench.feature("mount", "other")["diameter"], "d");
}

/// A hole too narrow for the old one's boss goes round the shaft alone, such
/// as one in a wall further out. The boss is nothing to it, whichever of the
/// two is the wider.
#[test]
fn a_hole_round_the_shaft_alone_goes_by_the_shaft() {
    let spec = |id: &str, boss: f64| motor(id, 42.0, boss, circle("M3", 25.0, 4, 6.0));
    let thick = |id: &str, boss: f64, shaft: f64| {
        let with = json!({
            "boss": { "diameter_mm": boss, "height_mm": 3.0 },
            "shaft": { "diameter_mm": shaft, "length_mm": 17.0, "side": "mount" },
            "mount": circle("M3", 25.0, 4, 6.0)
        });
        made_up(id, "motor_brushless", round(42.0, 60.0), with)
    };
    for (old, new, wide, is) in [
        (spec("old", 12.0), spec("new", 16.0), 5.4, "5.4 mm"),
        (spec("old", 16.0), spec("new", 6.0), 5.4, "5.4 mm"),
        (spec("old", 12.0), thick("new", 16.0, 6.0), 5.4, "6.4 mm"),
        // As wide as the boss, it lets that through.
        (spec("old", 12.0), spec("new", 16.0), 12.0, "16 mm"),
    ] {
        let mut bench = Bench::plate("old", vec![old, new]);
        let shaft = json!({ "component": "motor", "item": "shaft" });
        let plain = json!({ "kind": "plain", "diameter_mm": wide });
        bench.hole("mount", "bore", shaft, plain);
        let envelope = bench.swap("mount", "motor", "new");
        assert!(envelope.ok, "{:?}", envelope.error);
        assert_eq!(bench.feature("mount", "bore")["diameter"], is, "{wide}");
        assert!(!codes(&envelope).contains(&"SWAP_MEASURE"));
    }
}

/// A screw whose length is a parameter stays tied to it: the parameter takes
/// the new length where this screw alone goes by it.
#[test]
fn a_screw_length_from_a_parameter_keeps_its_tie() {
    let old = motor("old", 36.0, 12.0, circle("M3", 25.0, 4, 6.0));
    let new = motor("new", 36.0, 12.0, circle("M3", 25.0, 4, 3.0));
    let mounted = || {
        let mut bench = Bench::plate("old", vec![old.clone(), new.clone()]);
        let long = json!({ "name": "bolt_len", "value": "10 mm" });
        bench.does("set_parameter", long);
        let through = json!({ "kind": "clearance", "size": "M3" });
        bench.hole("mount", "screws", json!({ "component": "motor" }), through);
        bench.screws("mount", "screws", "M3", json!({ "expr": "bolt_len" }));
        bench
    };
    let mut bench = mounted();
    let envelope = bench.swap("mount", "motor", "new");
    assert!(envelope.ok, "{:?}", envelope.error);
    assert_eq!(followed(&envelope), ["bolt_len: 10 mm to 8 mm"]);
    assert_eq!(bench.feature("mount", "bolts")["length"], "bolt_len");

    // What others go by too stays, and the screw says how much less it is.
    let mut bench = mounted();
    let twice = json!({ "name": "twice", "value": "bolt_len * 2" });
    bench.does("set_parameter", twice);
    let envelope = bench.swap("mount", "motor", "new");
    assert!(envelope.ok, "{:?}", envelope.error);
    assert_eq!(bench.source("bolt_len"), "10 mm");
    let bolts = bench.feature("mount", "bolts");
    assert_eq!(bolts["length"], "(bolt_len) - 2 mm");
}

/// Nobody knows the boss of either library motor, so the bore is never made
/// smaller, and it keeps its middle where the new one's shaft is not known.
#[test]
fn a_bore_round_a_shaft_nobody_knows_stays_in_the_middle() {
    let mut bench = Bench::plate(MOTOR, Vec::new());
    let shaft = json!({ "component": "motor", "item": "shaft" });
    let plain = json!({ "kind": "plain", "diameter_mm": 13 });
    bench.hole("mount", "bore", shaft, plain);

    let envelope = bench.swap("mount", "motor", MABUCHI);
    assert!(envelope.ok, "{:?}", envelope.error);
    assert_eq!(followed(&envelope), ["mount/bore: at.item shaft to middle"]);
    assert!(codes(&envelope).contains(&"SWAP_MEASURE"));
    let bore = bench.feature("mount", "bore");
    assert_eq!(bore["at"]["item"], "middle");
    assert_eq!(bore["diameter"], "13 mm");

    let envelope = bench.swap("mount", "motor", MOTOR);
    assert!(envelope.ok, "{:?}", envelope.error);
    assert_eq!(bench.feature("mount", "bore")["at"]["item"], "shaft");
}

/// Two patterns of holes for two sizes of screw have no home in a motor with
/// one: the app does not guess which of them the user wants.
#[test]
fn two_patterns_for_a_motor_with_one_are_refused_with_the_reason() {
    let two = json!({ "holes": [
        { "thread": "M3", "pitch_circle_mm": 16.0, "count": 2, "depth_mm": 5.0 },
        { "thread": "M4", "pitch_circle_mm": 25.0, "count": 4, "depth_mm": 5.0 }
    ] });
    let new = motor("new", 36.0, 12.0, circle("M5", 25.0, 4, 6.0));
    let more = vec![motor("old", 36.0, 12.0, two), new];
    let mut bench = Bench::plate("old", more);
    for size in ["M3", "M4"] {
        let through = json!({ "kind": "clearance", "size": size });
        let id = format!("for_{}", size.to_lowercase());
        bench.hole("mount", &id, json!({ "component": "motor" }), through);
    }
    let why = refused(&mut bench, "mount", "motor", "new");
    assert!(
        why.contains("for_m3 and for_m4") && why.contains("M5"),
        "{why}"
    );
}

/// A swap that cannot work changes nothing and says why.
#[test]
fn a_component_the_mount_cannot_hold_is_refused() {
    let bare = made_up(
        "bare",
        "motor_brushed",
        round(30.0, 40.0),
        json!({ "unknown": ["mount"] }),
    );
    let mut bench = Bench::plate(MOTOR, vec![bare]);
    let through = json!({ "kind": "clearance", "size": "M3" });
    bench.hole("mount", "screws", json!({ "component": "motor" }), through);
    let why = refused(&mut bench, "mount", "motor", "bare");
    assert!(why.contains("screws"), "{why}");
    let why = refused(&mut bench, "mount", "motor", "nobody-sells-it");
    assert!(why.contains("nobody-sells-it"), "{why}");
}

/// A shock stands as far pushed together as its place needs, while the new
/// one can be.
#[test]
fn a_shock_keeps_the_length_of_its_place_as_far_as_it_can() {
    let shock = |id: &str, longest: f64, shortest: f64| {
        let with = json!({
            "span": { "longest_mm": longest, "shortest_mm": shortest },
            "eyes": { "hole_mm": 3.0, "width_mm": 6.0, "thread": "M3" },
            "rod": { "diameter_mm": 3.0 }
        });
        made_up(id, "shock", round(14.0, longest + 8.0), with)
    };
    let more = vec![shock("longer", 120.0, 90.0), shock("short", 90.0, 70.0)];
    let mut bench = Bench::new(more);
    bench.put("shock", SHOCK);
    let length = |bench: &Bench, part: &str| {
        let features = bench.state().part(part).unwrap()["features"].clone();
        features[0]["length"].clone()
    };
    let (part, feature) = by_itself(&bench);
    // As long as it was, it is a longer one pushed together.
    let envelope = bench.swap(&part, &feature, "longer");
    assert!(envelope.ok, "{:?}", envelope.error);
    assert_eq!(length(&bench, &part), "110 mm");
    assert!(!codes(&envelope).contains(&"SWAP_LENGTH"));
    // And one that cannot be so long says by how much.
    let envelope = bench.swap(&part, &feature, "short");
    assert!(envelope.ok, "{:?}", envelope.error);
    assert_eq!(
        length(&bench, &part),
        Value::Null,
        "it is as long as it gets"
    );
    let warning = envelope.warnings.iter().find(|w| w.code == "SWAP_LENGTH");
    assert_eq!(warning.unwrap().mm, Some(90.0));
}

/// So does a shock whose length is a parameter.
#[test]
fn a_shock_as_long_as_a_parameter_keeps_its_tie() {
    let short = json!({
        "span": { "longest_mm": 90.0, "shortest_mm": 70.0 },
        "eyes": { "hole_mm": 3.0, "width_mm": 6.0, "thread": "M3" },
        "rod": { "diameter_mm": 3.0 }
    });
    let mut bench = Bench::new(vec![made_up("short", "shock", round(14.0, 98.0), short)]);
    bench.put("shock", SHOCK);
    let long = json!({ "name": "damper_len", "value": "100 mm" });
    bench.does("set_parameter", long);
    let (part, feature) = by_itself(&bench);
    let set = json!({ "length_mm": { "expr": "damper_len" } });
    let input = json!({ "part": part, "id": feature, "set": set });
    bench.does("set_feature", input);
    let envelope = bench.swap(&part, &feature, "short");
    assert!(envelope.ok, "{:?}", envelope.error);
    assert!(codes(&envelope).contains(&"SWAP_LENGTH"));
    assert_eq!(bench.source("damper_len"), "90 mm");
    assert_eq!(bench.feature(&part, &feature)["length"], "damper_len");
}

/// The part and the feature of the one component by itself.
fn by_itself(bench: &Bench) -> (String, String) {
    let (_, placed) = bench.state().placements().next().unwrap();
    let graph = bench.state().part(&placed.part).unwrap();
    let id = graph["features"][0]["id"].as_str().unwrap();
    (placed.part.clone(), id.to_string())
}

/// F-404 with F-405: the plate beside a motor that stands by itself is
/// drilled by it, so its holes follow too, whichever of the two calls
/// swaps it.
#[test]
fn the_part_beside_a_motor_by_itself_follows() {
    for by_place in [false, true] {
        let big = motor("big", 42.0, 16.0, circle("M4", 30.0, 4, 6.0));
        let mut bench = Bench::new(vec![big]);
        bench.put("drive", MOTOR);
        bench.does("create_part", json!({ "part": "mount" }));
        bench.block("mount");
        bench.does(
            "place_part",
            json!({ "part": "mount", "on": { "skeleton": "under" } }),
        );
        let through = json!({ "kind": "clearance", "size": "M3" });
        bench.hole("mount", "screws", json!({ "component": "drive" }), through);
        let before = bench.state().clone();
        let envelope = if by_place {
            let input =
                json!({ "part": "drive", "component": "big", "on": { "skeleton": "deck" } });
            bench.hand("place_part", input)
        } else {
            let (part, feature) = by_itself(&bench);
            bench.swap(&part, &feature, "big")
        };
        assert!(envelope.ok, "{:?}", envelope.error);
        assert_eq!(followed(&envelope), ["mount/screws: size M3 to M4"]);
        assert!(envelope.rebuilt.contains(&"mount".to_string()));
        bench.undo();
        assert_eq!(*bench.state(), before);
    }
}

/// A ready-made mount is made again: what the form takes from the motor
/// comes from the new one, and what the user chose stays.
#[test]
fn a_ready_made_mount_is_made_again_for_the_new_motor() {
    let big = motor("big", 42.0, 16.0, circle("M4", 30.0, 4, 6.0));
    let mut bench = Bench::new(vec![big]);
    bench.does(
        "add_ready_part",
        json!({ "ready_part": "motor_mount", "part": "holder", "language": "de",
                "values": { "wall": 6, "screw": "M4", "bore": 14, "motor": MOTOR } }),
    );
    let before = bench.state().clone();
    let envelope = bench.swap("holder", "motor", "big");
    assert!(envelope.ok, "{:?}", envelope.error);
    let lines = followed(&envelope);
    assert!(
        lines.contains(&"holder/motor_screws: size M3 to M4"),
        "{lines:?}"
    );
    assert!(
        lines.contains(&"holder_motor_d: 36 mm to 42 mm"),
        "{lines:?}"
    );
    assert_eq!(bench.source("holder_wall"), "6 mm");
    // The same as one made for the new motor in the first place.
    let mut other = Bench::new(vec![motor("big", 42.0, 16.0, circle("M4", 30.0, 4, 6.0))]);
    other.does(
        "add_ready_part",
        json!({ "ready_part": "motor_mount", "part": "holder", "language": "de",
                "values": { "motor": "big", "wall": 6, "screw": "M4" } }),
    );
    assert_eq!(bench.state().part("holder"), other.state().part("holder"));
    for name in other.state().params().evaluate().values.keys() {
        assert_eq!(bench.source(name), other.source(name), "{name}");
    }
    bench.undo();
    assert_eq!(*bench.state(), before);
}

/// The form made the holes of a ready-made mount, and the user put the screws
/// in: these follow too, and once more with the next motor.
#[test]
fn screws_put_into_a_ready_made_mount_follow_its_holes() {
    let big = motor("big", 42.0, 16.0, circle("M4", 30.0, 4, 4.0));
    let mut bench = Bench::new(vec![big]);
    let mount = json!({ "ready_part": "motor_mount", "part": "holder" });
    bench.does("add_ready_part", mount);
    let motor_screws = bench.feature("holder", "motor_screws");
    let rests = motor_screws["on"]["face"].as_str().unwrap();
    let head = if rests == "wall.end" {
        "wall.start"
    } else {
        "wall.end"
    };
    let bolts = json!({ "part": "holder", "id": "bolts", "intent": "They hold it",
                        "kind": "screw", "size": "M3", "length_mm": 10, "on": { "face": head },
                        "at": { "hole": "motor_screws" } });
    bench.does("add_standard_part", bolts);
    let before = bench.state().clone();
    let envelope = bench.swap("holder", "motor", "big");
    assert!(envelope.ok, "{:?}", envelope.error);
    let bolts = bench.feature("holder", "bolts");
    assert_eq!(bolts["size"], "M4");
    // 4 mm of wall and 4 mm of thread.
    assert_eq!(bolts["length"], "8 mm");
    let line = "holder/bolts: length_mm 10 to 8, size M3 to M4";
    assert!(followed(&envelope).contains(&line), "{envelope:?}");
    let envelope = bench.swap("holder", "motor", MOTOR);
    assert!(envelope.ok, "{:?}", envelope.error);
    assert_eq!(bench.feature("holder", "bolts")["size"], "M3");
    bench.undo();
    bench.undo();
    assert_eq!(*bench.state(), before);
}

/// What the user changed since by hand is theirs: it stays, and the swap
/// says so where the new motor would have wanted something else.
#[test]
fn a_ready_made_mount_keeps_what_the_user_changed_since() {
    let big = motor("big", 42.0, 16.0, circle("M4", 30.0, 4, 6.0));
    let mut bench = Bench::new(vec![big]);
    let mount = json!({ "ready_part": "motor_mount", "part": "holder" });
    bench.does("add_ready_part", mount);
    let hole = json!([{ "id": "a", "at_mm": [0, 0] }]);
    bench.does(
        "add_hole",
        json!({ "part": "holder", "id": "cable", "intent": "For the cable", "kind": "plain",
                "on": { "face": "wall.end" }, "at": hole, "diameter_mm": 4, "depth_mm": "through" }),
    );
    let round = json!({ "name": "holder_round", "value": "25 mm" });
    bench.does("set_parameter", round);
    let envelope = bench.swap("holder", "motor", "big");
    assert!(envelope.ok, "{:?}", envelope.error);
    let cable = bench.feature("holder", "cable");
    assert_eq!(cable["diameter"], "4 mm");
    assert_eq!(bench.source("holder_round"), "25 mm");
    let kept = envelope.warnings.iter().find(|w| w.code == "SWAP_KEPT");
    assert_eq!(kept.unwrap().reference.as_deref(), Some("holder_round"));
    // What nobody touched follows all the same.
    assert_eq!(bench.source("holder_motor_d"), "42 mm");
    assert_eq!(bench.feature("holder", "motor_screws")["size"], "M4");
}

/// A ready-made part whose form does not take the new one is a part like any
/// other then: its holes follow, its shape does not, and the swap says so.
#[test]
fn a_tray_that_has_no_room_for_a_battery_says_so() {
    let huge = json!({ "shape": "box", "length_mm": 900.0, "width_mm": 400.0, "height_mm": 80.0 });
    let small = json!({ "shape": "box", "length_mm": 70.0, "width_mm": 34.0, "height_mm": 18.0 });
    let larger = json!({ "shape": "box", "length_mm": 96.0, "width_mm": 46.0, "height_mm": 25.0 });
    let more = vec![
        made_up("small", "battery", small, json!({})),
        made_up("larger", "battery", larger, json!({})),
        made_up("huge", "battery", huge, json!({})),
    ];
    let mut bench = Bench::new(more);
    bench.does(
        "add_ready_part",
        json!({ "ready_part": "battery_tray", "part": "tray", "values": { "battery": "small" } }),
    );
    let envelope = bench.swap("tray", "battery", "larger");
    assert!(envelope.ok, "{:?}", envelope.error);
    let lines = followed(&envelope).join("\n");
    assert!(lines.contains("70 mm to 96 mm"), "{lines}");
    assert!(lines.contains("34 mm to 46 mm"), "{lines}");
    let envelope = bench.swap("tray", "battery", "huge");
    assert!(envelope.ok, "{:?}", envelope.error);
    assert!(codes(&envelope).contains(&"SWAP_NOT_REMADE"));
}

/// The window lists the others of the kind: first those with the same holes,
/// then the nearest in size, each with what it has otherwise.
#[test]
fn the_others_of_a_kind_come_with_what_they_have_otherwise() {
    let same = motor("same", 36.0, 12.0, circle("M3", 25.0, 4, 6.0));
    let wide = motor("wide", 42.0, 12.0, circle("M3", 25.0, 4, 6.0));
    let mut dear =
        serde_json::to_value(motor("dear", 36.0, 12.0, circle("M3", 25.0, 4, 6.0))).unwrap();
    dear["price"] = json!({ "amount": 30.0, "currency": "EUR" });
    dear["mass"] = json!({ "g": 200.0 });
    let dear = Component::pinned("dear", &dear).unwrap();
    let old = motor("old", 36.0, 12.0, circle("M3", 25.0, 4, 6.0));
    let more = vec![wide, dear, same, old];
    let bench = Bench::plate("old", more.clone());
    let mut library = Catalog::builtin().unwrap().components().to_vec();
    library.extend(more);
    let found = others(bench.state(), "mount", "motor", &library).unwrap();
    assert_eq!(found.was.id, "old");
    let listed: Vec<_> = found
        .others
        .iter()
        .map(|other| (other.kind.id.as_str(), other.differs.as_slice()))
        .collect();
    assert_eq!(
        listed[..3],
        [
            ("dear", &["mass", "price"][..]),
            ("same", &[][..]),
            ("wide", &["envelope"][..]),
        ]
    );
    // Brushed or not, both turn a pinion; nothing of another kind is there.
    let ids: Vec<&str> = listed.iter().map(|(id, _)| *id).collect();
    assert!(
        ids.contains(&MABUCHI) && ids.contains(&MOTOR) && !ids.contains(&SHOCK),
        "{ids:?}"
    );
    assert!(others(bench.state(), "mount", "plate", &library).is_err());
}

/// What the user paid for it in this project counts before the library's.
#[test]
fn the_price_the_user_noted_counts() {
    let mut priced =
        serde_json::to_value(motor("old", 36.0, 12.0, circle("M3", 25.0, 4, 6.0))).unwrap();
    priced["price"] = json!({ "amount": 30.0, "currency": "EUR" });
    let priced = Component::pinned("old", &priced).unwrap();
    let mut bench = Bench::plate("old", vec![priced.clone()]);
    let paid = |bench: &Bench| {
        let library = [priced.clone()];
        let was = others(bench.state(), "mount", "motor", &library)
            .unwrap()
            .was;
        was.price.unwrap().amount
    };
    assert!((paid(&bench) - 30.0).abs() < 1e-9);
    let items = json!([{ "item": "component.old", "price": 25, "pack_count": 2 }]);
    bench.does("set_prices", json!({ "items": items }));
    assert!((paid(&bench) - 12.5).abs() < 1e-9);
}

/// The four shocks of the car with suspension.
const SHOCKS: [&str; 4] = [
    "shock_front_left",
    "shock_front_right",
    "shock_rear_left",
    "shock_rear_right",
];

/// A project from the layout with suspension, with its four shocks in it, and
/// one in the library that is much shorter.
fn car_on_shocks() -> Bench {
    let catalog = Catalog::builtin().unwrap();
    let shock = catalog.components().iter().find(|one| one.id == SHOCK);
    let mut short = shock.unwrap().clone();
    short.id = "short-shock".into();
    short.model = "Short shock".into();
    let span = json!({ "longest_mm": 80.0, "shortest_mm": 57.0 });
    short.span = Some(serde_json::from_value(span).unwrap());
    let mut bench = Bench::new(vec![short]);
    bench.does("start_layout", json!({ "layout": "suspension_car" }));
    for id in SHOCKS {
        let mut input = slot_input(bench.state().layout().slot(id).unwrap());
        input.insert("component".into(), json!(SHOCK));
        input.insert("intent".into(), json!("It springs"));
        bench.does("place_part", json!(input));
    }
    bench
}

/// How long the shock `id` is, as its feature says.
fn long(bench: &Bench, id: &str) -> String {
    let graph = bench.state().part(id).unwrap();
    graph["features"][0]["length"].as_str().unwrap().to_owned()
}

fn all_codes(envelope: &Envelope) -> Vec<&str> {
    let codes = envelope.warnings.iter();
    codes.map(|warning| warning.code.as_str()).collect()
}

fn broken(bench: &Bench) -> Vec<String> {
    let misses = bench.state().layout().misses(bench.state());
    misses.iter().map(|(rule, _)| rule.id.clone()).collect()
}

fn swap_shock(bench: &mut Bench, id: &str, to: &str) -> Envelope {
    let input = json!({ "part": id, "id": id, "set": { "component": to } });
    bench.does("set_feature", input)
}

/// ACW-247: in a project that started from a layout, the layout's sizes go
/// along with a swap, are in the lines of what followed, and one undo takes
/// all of it back. A shock that is as long as one of them stays so.
#[test]
fn a_swap_takes_the_sizes_of_the_layout_along() {
    let mut bench = car_on_shocks();
    let before = bench.state().clone();
    let made = swap_shock(&mut bench, "shock_front_left", "rc4wd-bilstein-sz-100");
    let lines = followed(&made);
    for line in [
        "shock_l: 92.5 mm to 86 mm",
        "shock_longest: 110 mm to 100 mm",
    ] {
        assert!(lines.contains(&line), "{line}: {lines:?}");
    }
    let sizes = all_codes(&made);
    assert_eq!(
        sizes.iter().filter(|code| **code == "SLOT_SIZES").count(),
        1
    );
    assert!(!sizes.contains(&"SWAP_LENGTH"), "{sizes:?}");
    assert_eq!(broken(&bench), Vec::<String>::new());
    assert!(SHOCKS.iter().all(|id| long(&bench, id) == "shock_l"));
    bench.undo();
    assert_eq!(bench.state(), &before);

    // The call that puts another one on the place does the same.
    let mut input = slot_input(before.layout().slot("shock_front_left").unwrap());
    input.insert("component".into(), json!("rc4wd-bilstein-sz-100"));
    let placed = bench.does("place_part", json!(input));
    assert_eq!(followed(&placed), lines);
}

/// Four shocks go out one after another. While the other three cannot be as
/// short as the new one, the layout's sizes wait, and the app says so once.
/// With the last one they follow, and all four are as long as the layout says.
#[test]
fn the_sizes_of_the_layout_wait_for_the_last_of_four_shocks() {
    let mut bench = car_on_shocks();
    let [first, others @ ..] = SHOCKS;
    let made = swap_shock(&mut bench, first, "short-shock");
    let said = all_codes(&made);
    for code in ["SLOT_SIZES_WAIT", "SWAP_LENGTH", "LAYOUT_RULE"] {
        let times = said.iter().filter(|one| **one == code).count();
        assert_eq!(times, 1, "{code}: {said:?}");
    }
    assert!(!said.contains(&"SLOT_SIZES"), "{said:?}");
    assert_eq!(long(&bench, first), "(shock_l) - 12.5 mm");
    for id in &others[..2] {
        let made = swap_shock(&mut bench, id, "short-shock");
        assert!(
            !all_codes(&made)
                .iter()
                .any(|code| code.starts_with("SLOT_"))
        );
        assert_eq!(broken(&bench), ["shocks"]);
    }
    let waiting = bench.state().clone();
    let made = swap_shock(&mut bench, others[2], "short-shock");
    assert!(
        all_codes(&made).contains(&"SLOT_SIZES"),
        "{:?}",
        all_codes(&made)
    );
    let lines = followed(&made);
    assert!(lines.contains(&"shock_l: 92.5 mm to 68.5 mm"), "{lines:?}");
    for id in SHOCKS {
        assert_eq!(long(&bench, id), "shock_l", "{id}");
    }
    assert_eq!(broken(&bench), Vec::<String>::new());
    bench.undo();
    assert_eq!(bench.state(), &waiting);
}

/// ACW-264: a housing for a differential whose outputs nobody has measured
/// holds it, with a case as long as the housing is made for. Once the user has
/// measured theirs, the project takes the sizes in one step: every housing of
/// one is made again, and the layout goes along.
#[test]
fn a_housing_follows_its_differential_once_it_is_measured() {
    const DIFFERENTIAL: &str = "hsp-02024-differential";
    let mut bench = Bench::new(Vec::new());
    bench.does("start_layout", json!({ "layout": "suspension_car" }));
    // One on the rear axle, and one more of the same for the front.
    for part in ["rear_box", "front_box"] {
        let made = json!({ "ready_part": "differential_housing", "part": part,
                           "values": { "pinion_d": 13.5 } });
        bench.does("add_ready_part", made);
        assert_eq!(
            bench.feature(part, "differential")["length"],
            format!("{part}_case_l")
        );
    }
    let stands = json!({ "part": "rear_box", "on": { "skeleton": "rear_axle" } });
    bench.does("place_part", stands);
    assert_eq!(broken(&bench), Vec::<String>::new());
    let before = bench.state().clone();

    bench.measured(
        DIFFERENTIAL,
        json!({
            "envelope": { "shape": "cylinder", "diameter_mm": 38.0, "length_mm": 28.0,
                          "measured": true },
            "shaft": { "diameter_mm": 10.0, "length_mm": 9.0, "side": "both", "measured": true },
            "bearings": { "size": "6800ZZ", "measured": true },
            "unknown": [], "sources": {}
        }),
    );
    let took = bench.swap("rear_box", "differential", DIFFERENTIAL);
    assert!(took.ok, "{:?}", took.error);
    for line in [
        "rear_box_case_l: 30 mm to 28 mm",
        "front_box_case_l: 30 mm to 28 mm",
        "differential_case: 47 mm to 28 mm",
        "differential_l: 47 mm to 46 mm",
    ] {
        let said = took.followed.iter().filter(|one| *one == line).count();
        assert_eq!(said, 1, "{line}: {:?}", took.followed);
    }
    for part in ["rear_box", "front_box"] {
        assert_eq!(bench.feature(part, "differential").get("length"), None);
        assert_eq!(bench.feature(part, "left_bearing")["size"], "6800");
        // What else the user told the form stays.
        assert_eq!(bench.source(&format!("{part}_pinion_d")), "13.5 mm");
    }
    assert_eq!(broken(&bench), Vec::<String>::new());
    let state = bench.state();
    let held = state
        .layout()
        .brings("differential", state, &state.params().evaluate());
    let (held, past) = held.unwrap();
    assert_eq!((held.part, past), ("rear_box", 0.0));
    bench.undo();
    assert_eq!(*bench.state(), before);
}

/// The case of a differential nobody has measured is a matter of the part made
/// for it. By itself it stands as long as it is over both outputs.
#[test]
fn a_differential_by_itself_has_no_length_to_set() {
    let mut bench = Bench::new(Vec::new());
    bench.does("start_layout", json!({ "layout": "suspension_car" }));
    let mut input = slot_input(bench.state().layout().slot("differential").unwrap());
    input.insert("component".into(), json!("hsp-02024-differential"));
    input.insert("intent".into(), json!("It turns the wheels"));
    input.insert("length_mm".into(), json!(30));
    let err = bench.hand("place_part", json!(input)).error.unwrap();
    assert_eq!(err.field.as_deref(), Some("length_mm"));
    assert!(err.message.contains("over both outputs"), "{}", err.message);
    // Nor once it stands there, nor as the first thing in a part.
    input.remove("length_mm");
    bench.does("place_part", json!(input));
    let shorter =
        json!({ "part": "differential", "id": "differential", "set": { "length_mm": 30 } });
    let err = bench.hand("set_feature", shorter).error.unwrap();
    assert_eq!(err.field.as_deref(), Some("length_mm"));
    assert!(err.message.contains("over both outputs"), "{}", err.message);
    bench.does("create_part", json!({ "part": "bare" }));
    let bare = json!({ "part": "bare", "id": "it", "component": "hsp-02024-differential",
                       "on": { "plane": "XY" }, "length_mm": 30, "intent": "It turns" });
    let err = bench.hand("add_component", bare).error.unwrap();
    assert_eq!(err.field.as_deref(), Some("length_mm"));
    // A housing for a case longer than all of it is refused where it was typed.
    let made = json!({ "ready_part": "differential_housing", "part": "gearbox",
                       "values": { "case_l": 48 } });
    let err = bench.hand("add_ready_part", made).error.unwrap();
    assert_eq!(err.field.as_deref(), Some("values.case_l"));
}

/// The sizes of a differential are taken also where the part it is in cannot
/// be made for them: how long the case was assumed to be goes with the
/// unmeasured one, and does not hold the change up.
#[test]
fn measured_sizes_are_taken_where_nothing_can_follow() {
    const DIFFERENTIAL: &str = "hsp-02024-differential";
    let measured = |case: f64, bearing: &str| {
        json!({
            "envelope": { "shape": "cylinder", "diameter_mm": 38.0, "length_mm": case,
                          "measured": true },
            "shaft": { "diameter_mm": 10.0, "length_mm": 9.0, "side": "both", "measured": true },
            "bearings": { "size": bearing, "measured": true },
            "unknown": [], "sources": {}
        })
    };
    // A bearing the housing is not made for, and a case too short for it.
    for (case, bearing) in [(28.0, "6801ZZ"), (12.0, "6800ZZ")] {
        let mut bench = Bench::new(Vec::new());
        let made = json!({ "ready_part": "differential_housing", "part": "gearbox" });
        bench.does("add_ready_part", made);
        bench.measured(DIFFERENTIAL, measured(case, bearing));
        let took = bench.swap("gearbox", "differential", DIFFERENTIAL);
        assert!(took.ok, "{case}, {bearing}: {:?}", took.error);
        let codes: Vec<&str> = took.warnings.iter().map(|one| one.code.as_str()).collect();
        assert!(codes.contains(&"SWAP_NOT_REMADE"), "{codes:?}");
        assert_eq!(bench.feature("gearbox", "differential").get("length"), None);
        assert_eq!(bench.source("gearbox_case_l"), "30 mm");
    }

    // A part somebody drew around it, with a post beside it.
    let other = made_up(
        "other-differential",
        "differential",
        round(38.0, 26.0),
        json!({ "shaft": { "diameter_mm": 10.0, "length_mm": 8.0, "side": "both" } }),
    );
    for to in [DIFFERENTIAL, "other-differential"] {
        let mut bench = Bench::new(vec![other.clone()]);
        bench.does("create_part", json!({ "part": "box" }));
        let rect = json!({ "centre_mm": [40, 0], "length_mm": 20, "width_mm": 40 });
        bench.does(
            "add_sketch",
            json!({ "part": "box", "id": "outline", "intent": "Beside it", "on": { "plane": "XY" },
                    "entities": [{ "id": "r", "rect": rect }] }),
        );
        bench.does(
            "add_extrude",
            json!({ "part": "box", "id": "post", "intent": "A post", "profile": "outline",
                    "distance_mm": 30, "operation": "new" }),
        );
        bench.does(
            "add_component",
            json!({ "part": "box", "id": "it", "component": DIFFERENTIAL, "on": { "plane": "XY" },
                    "length_mm": 30, "intent": "The box is made around it" }),
        );
        assert_eq!(bench.feature("box", "it")["length"], "30 mm");
        bench.measured(DIFFERENTIAL, measured(28.0, "6800ZZ"));
        let took = bench.swap("box", "it", to);
        assert!(took.ok, "{to}: {:?}", took.error);
        assert_eq!(bench.feature("box", "it").get("length"), None);
    }
}

/// A differential whose spec says that it has no shaft has two outputs all the
/// same, so a housing holds it as one that nobody has measured. And one made
/// for a measured differential takes such a one in its place.
#[test]
fn a_housing_holds_a_differential_without_a_word_on_its_outputs() {
    let bare = made_up(
        "bare-differential",
        "differential",
        round(38.0, 46.0),
        json!({}),
    );
    let known = made_up(
        "known-differential",
        "differential",
        round(38.0, 28.0),
        json!({
            "shaft": { "diameter_mm": 10.0, "length_mm": 9.0, "side": "both" },
            "bearings": { "size": "6800ZZ" }
        }),
    );
    let mut bench = Bench::new(vec![bare, known]);
    let made = json!({ "ready_part": "differential_housing", "part": "one",
                       "values": { "differential": "bare-differential" } });
    bench.does("add_ready_part", made);
    let holds = |bench: &Bench, part: &str| {
        let feature = bench.feature(part, "differential");
        assert_eq!(feature["component"], "bare-differential");
        assert_eq!(feature["length"], format!("{part}_case_l"));
    };
    holds(&bench, "one");
    let made = json!({ "ready_part": "differential_housing", "part": "two",
                       "values": { "differential": "known-differential" } });
    bench.does("add_ready_part", made);
    let swapped = bench.swap("two", "differential", "bare-differential");
    assert!(swapped.ok, "{:?}", swapped.error);
    holds(&bench, "two");
}

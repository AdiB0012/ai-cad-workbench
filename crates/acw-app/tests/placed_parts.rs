//! Which placed parts run into each other, in the app with the real geometry
//! worker (ACW-107, F-112): a wheel in the chassis with its volume, one with
//! too little air, and an assembly of 30 parts that is compared again within
//! a second after one of them moved. And what the window measures on the cut
//! of its section view, on one part and between two (ACW-152, F-109). And two
//! parts that share an interface: their holes and outlines meet on the real
//! shapes, before and after what they hang on changes (ACW-121, F-118, AC-19),
//! and so do the hooks of a lid and the catches of its box, a tail and its
//! slot, a ridge and a tongue (ACW-234, F-503, F-507).
//! And a car with three mistakes that nobody could put together: what the
//! window shows of them (ACW-159), and what the assistant is told (ACW-232).
//! And the bought parts of a suspension: placed, held by a printed part and
//! compared with it (ACW-244), and in the places the layout with suspension
//! has for them (ACW-241), and there with the ready-made parts that hold them,
//! where they stand and while the wheels go up and down and steer (ACW-243).
//!
//! The tests need the worker's Python in `ACW_PYTHON`, as those of
//! `workflow.rs` do.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]
// The test prints what it measured to its own output; the app's lines
// pass the redaction filter (NF-13, crates/acw-app/clippy.toml).
#![allow(clippy::disallowed_macros)]

mod window;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use acw_core::Evaluation;
use acw_core::component::{at_length, faces};
use acw_gateway::testing::{Script, Scripted};
use acw_gateway::{ChatRequest, Part, Provider};
use acw_rules::component::Component;
use serde_json::{Value, json};
use window::Run;

/// How long the test waits for what the kernel's first load may hold up.
const PATIENCE: Duration = Duration::from_secs(180);

/// How long an assembly of 30 parts may take to be compared again after one
/// of them moved (ACW-107, "Done when").
const AGAIN: Duration = Duration::from_secs(1);

/// The app with a project that has a skeleton.
struct Assembly {
    run: Run,
}

impl Assembly {
    /// Without a model.
    fn new(dir: &Path) -> Self {
        Self::with(dir, None)
    }

    fn with(dir: &Path, model: Option<Arc<dyn Provider>>) -> Self {
        let assembly = Self {
            run: window::start(dir, model),
        };
        assembly.edit(
            "set_skeleton",
            json!({ "name": "middle", "point_mm": [0, 0, 0], "intent": "The middle of the car" }),
        );
        assembly
    }

    fn edit(&self, tool: &str, input: Value) -> Value {
        self.run.edit(tool, input)
    }

    /// A new part `part` with one body, extruded from `outline` upward.
    fn part(&self, part: &str, outline: Value, height: f64) {
        self.edit("create_part", json!({ "part": part }));
        self.edit(
            "add_sketch",
            json!({ "part": part, "id": "outline", "intent": "Its outline",
                    "on": { "plane": "XY" }, "entities": outline }),
        );
        self.edit(
            "add_extrude",
            json!({ "part": part, "id": "body", "intent": "Its body", "profile": "outline",
                    "distance_mm": height, "operation": "new" }),
        );
    }

    /// Puts `part` at `place`, its origin at `at` from the middle and turned
    /// by `turn`.
    fn place(&self, place: &str, part: &str, at: [f64; 3], turn: [f64; 3]) {
        self.edit(
            "place_part",
            json!({ "part": part, "place": place, "on": { "skeleton": "middle" },
                    "offset_mm": at, "turn_deg": turn, "intent": "Its place in the car" }),
        );
    }

    /// Puts what the project's layout proposes into each of its slots.
    fn fill_slots(&self) {
        let slots = self.run.slices()["layout"]["slots"].clone();
        for slot in slots.as_array().unwrap() {
            let mut call = slot["input"].clone();
            call["part"] = slot["id"].clone();
            call["component"] = slot["proposed"].clone();
            call["intent"] = json!("What the layout proposes");
            self.edit("place_part", call);
        }
    }

    /// The library's component `id` with the sizes the user has measured.
    fn measure(&self, id: &str, draft: &Value) {
        let args = json!({ "id": id, "draft": draft, "files_url": null });
        self.run.invoke("components_save", args).unwrap();
    }

    /// The collisions as the window shows them, once every pair of the model
    /// has its answer.
    fn compared(&self) -> Value {
        let began = Instant::now();
        loop {
            let shown = self.run.slices()["collisions"].clone();
            if shown["state"] == "checked" {
                return shown;
            }
            assert!(began.elapsed() < PATIENCE, "still comparing: {shown}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A steering for the layout with suspension: its rack turns the inner
    /// front wheel by 30 degrees. `more` goes into the call.
    fn steer(&self, more: Value) {
        let mut call = json!({
            "name": "steering", "kingpins": ["kingpin_front_left", "kingpin_front_right"],
            "rear": "rear_axle", "at": "steering_line", "lock_deg": 30, "turn_deg": 45,
            "rod_mm": { "expr": "arm_l" }, "intent": "It turns the front wheels"
        });
        let more = more.as_object().unwrap().clone();
        call.as_object_mut().unwrap().extend(more);
        self.edit("set_steering", call);
    }

    /// How the parts go together, as the window shows it, once everything
    /// was looked at.
    fn put_together(&self) -> Value {
        let began = Instant::now();
        loop {
            let shown = self.run.slices()["assembly_order"].clone();
            if shown["state"] == "checked" {
                return shown;
            }
            assert!(began.elapsed() < PATIENCE, "still looking: {shown}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// What the vehicle measures, as the window shows it, by the measure, once
    /// everything is known (F-411): how large, and how far off.
    fn measured(&self) -> BTreeMap<String, (f64, Option<f64>)> {
        let began = Instant::now();
        loop {
            let shown = self.run.slices()["vehicle"]["measures"].clone();
            let measures = shown.as_array().unwrap();
            if measures.iter().all(|one| one["state"] == "known") {
                let of = |one: &Value| {
                    let is = (one["mm"].as_f64().unwrap(), one["off_mm"].as_f64());
                    (one["measure"].as_str().unwrap().to_owned(), is)
                };
                return measures.iter().map(of).collect();
            }
            assert!(began.elapsed() < PATIENCE, "still measuring: {shown}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Adds a block to `part`: a rectangle around `centre`, `size` long and
    /// wide, extruded by `height` from the face `on`.
    fn block(&self, part: &str, id: &str, on: &str, centre: [f64; 2], size: [f64; 2], height: f64) {
        let outline = format!("{id}_outline");
        self.edit(
            "add_sketch",
            json!({ "part": part, "id": outline, "intent": "Its outline", "on": { "face": on },
                    "entities": rect(centre, size) }),
        );
        self.edit(
            "add_extrude",
            json!({ "part": part, "id": id, "intent": "A part of it", "profile": outline,
                    "distance_mm": height, "operation": "add" }),
        );
    }

    /// Adds a hole of `kind` to `part` at `at` on the face `on`.
    fn hole(&self, part: &str, id: &str, on: &str, at: Value, kind: Value) {
        let mut input = json!({ "part": part, "id": id, "intent": "A hole", "on": { "face": on },
                                "at": at });
        input
            .as_object_mut()
            .unwrap()
            .extend(kind.as_object().unwrap().clone());
        self.edit("add_hole", input);
    }

    /// Puts a bought part into the holes `hole` of `part`.
    fn bought(&self, part: &str, id: &str, on: &str, hole: &str, kind: Value) {
        let mut input = json!({ "part": part, "id": id, "intent": "Bought", "on": { "face": on },
                                "at": { "hole": hole } });
        input
            .as_object_mut()
            .unwrap()
            .extend(kind.as_object().unwrap().clone());
        self.edit("add_standard_part", input);
    }

    /// Waits until every part's print checks have their results.
    fn printable(&self) {
        let began = Instant::now();
        let busy =
            |part: &Value| part["state"] == "checking" || part["orientation"]["scoring"] == true;
        while self.run.slices()["checks"]
            .as_array()
            .unwrap()
            .iter()
            .any(busy)
        {
            assert!(began.elapsed() < PATIENCE, "still checking");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn names(finding: &Value) -> [String; 2] {
    ["a", "b"].map(|side| finding[side]["place"].as_str().unwrap().to_owned())
}

/// ACW-107, "Done when": a wheel pushed 1 mm into the chassis is found with
/// the right volume, one with 0.3 mm of air at a clearance of 0.5 mm, and
/// undoing the move takes the finding away.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_wheel_in_the_chassis_is_found_with_its_volume() {
    let dir = tempfile::tempdir().unwrap();
    let car = Assembly::new(dir.path());
    // The floor is 10 mm thick and ends at y = 50. The wheel's inner side
    // stands on it, its axle along Y and level with the floor's middle.
    car.part(
        "floor",
        json!([{ "id": "r", "rect": { "centre_mm": [0, 0], "length_mm": 200, "width_mm": 100 } }]),
        10.0,
    );
    car.part(
        "wheel",
        json!([{ "id": "tire", "circle": { "centre_mm": [0, 0], "d_mm": 60 } }]),
        20.0,
    );
    car.place("floor", "floor", [0.0; 3], [0.0; 3]);
    let upright = [-90.0, 0.0, 0.0];
    car.place("wheel_fl", "wheel", [40.0, 60.0, 5.0], upright);
    let apart = |y: f64| {
        car.place("wheel_fl", "wheel", [40.0, y, 5.0], upright);
        car.compared()
    };
    assert_eq!(apart(50.3)["findings"], json!([]));

    // 1 mm deep: a slice of the wheel as high as the floor.
    let pushed = apart(49.0);
    let found = &pushed["findings"][0];
    assert_eq!(names(found), ["floor", "wheel_fl"], "{pushed}");
    assert_eq!(found["kind"], "overlap", "{pushed}");
    let (r, half): (f64, f64) = (30.0, 5.0);
    let slice = 2.0 * (half * (r * r - half * half).sqrt() + r * r * (half / r).asin());
    let volume = found["volume_mm3"].as_f64().unwrap();
    assert!((volume / slice - 1.0).abs() < 0.001, "{volume} of {slice}");
    assert_eq!(found["a"]["faces"][0], "body.side[r.north]", "{pushed}");
    assert_eq!(found["b"]["faces"][0], "body.start", "{pushed}");
    let mesh = found["shape"]["mesh"].as_str().unwrap();
    assert!(!mesh.is_empty(), "{pushed}");

    // Undoing the push takes the finding away.
    car.run
        .invoke(
            "edit_undo",
            json!({ "based_on": car.run.slices()["project"]["revision"] }),
        )
        .unwrap();
    assert_eq!(car.compared()["findings"], json!([]));

    // With 0.5 mm of air asked for, the 0.3 mm it has are too little.
    car.edit("set_clearance", json!({ "clearance_mm": 0.5 }));
    let tight = car.compared();
    let found = &tight["findings"][0];
    assert_eq!(found["kind"], "close", "{tight}");
    let gap = found["gap_mm"].as_f64().unwrap();
    assert!((gap - 0.3).abs() < 1e-6, "{tight}");

    // What it has is all that is asked for now (ACW-236).
    car.edit("set_clearance", json!({ "clearance_mm": 0.3 }));
    assert_eq!(car.compared()["findings"], json!([]));
    car.edit("set_clearance", json!({ "clearance_mm": 0.301 }));
    assert_eq!(car.compared()["findings"][0]["kind"], "close");
    car.run.stop();
}

/// ACW-107, "Done when": an assembly of 30 parts is compared again within a
/// second after one of them moved.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn thirty_parts_are_compared_again_within_a_second() {
    let dir = tempfile::tempdir().unwrap();
    let car = Assembly::new(dir.path());
    floor(&car);
    wheel(&car);
    upright(&car);
    beam(&car);
    let mut places = 0;
    let mut put = |place: &str, part: &str, at: [f64; 3], turn: [f64; 3]| {
        car.place(place, part, at, turn);
        places += 1;
    };
    put("floor", "floor", [0.0; 3], [0.0; 3]);
    for (n, x) in [-100.0, 100.0].into_iter().enumerate() {
        put(
            &format!("wheel_l{n}"),
            "wheel",
            [x, 72.0, 12.0],
            [-90.0, 0.0, 0.0],
        );
        put(
            &format!("wheel_r{n}"),
            "wheel",
            [x, -72.0, 12.0],
            [90.0, 0.0, 0.0],
        );
        put(
            &format!("upright_l{n}"),
            "upright",
            [x, 60.0, 12.0],
            [-90.0, 0.0, 0.0],
        );
        put(
            &format!("upright_r{n}"),
            "upright",
            [x, -60.0, 12.0],
            [90.0, 0.0, 0.0],
        );
    }
    for n in 0..21_u8 {
        let x = f64::from(n) * 11.0 - 110.0;
        put(&format!("beam_{n}"), "beam", [x, 0.0, 9.0], [0.0; 3]);
    }
    assert_eq!(places, 30);
    let first = car.compared();
    assert_eq!(first["not_compared"], json!([]), "{first}");
    // The worker also checks how each part prints; this is about a car that
    // was open for a while.
    car.printable();

    // A wheel goes to three places it was not at yet, so its pairs are
    // measured each time. The fastest counts: another program may hold up
    // the computer once.
    let mut fastest = Duration::MAX;
    for y in [66.0, 65.5, 65.0] {
        let moved = Instant::now();
        car.place("wheel_l0", "wheel", [-100.0, y, 12.0], [-90.0, 0.0, 0.0]);
        let shown = car.compared();
        let took = moved.elapsed();
        println!(
            "ACW-107: 30 parts compared again after {:.0} ms",
            took.as_secs_f64() * 1000.0
        );
        let findings = shown["findings"].as_array().unwrap();
        assert!(
            findings
                .iter()
                .any(|f| names(f).contains(&"wheel_l0".to_owned())),
            "{shown}"
        );
        fastest = fastest.min(took);
    }
    assert!(fastest < AGAIN, "{fastest:?}");
    car.run.stop();
}

/// F-204, F-407: the window tries an edit of a plan with every component at
/// its real size, in a project that has none of them yet, and changes nothing.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn an_edited_plan_is_tried_at_the_real_sizes() {
    let dir = tempfile::tempdir().unwrap();
    let car = Assembly::new(dir.path());
    let tried = |battery_x: f64| {
        let plan = json!({
            "components": [
                { "part": "motor", "component": "hobbywing-quicrun-3652sl-g2",
                  "at_mm": [0, 0, 0] },
                { "part": "battery", "component": "gens-ace-redline-2s-5000",
                  "at_mm": [battery_x, 0, 5] }
            ],
            "steps": ["Put both in their places"],
            "assertions": [{ "id": "apart", "kind": "no_collisions" }]
        });
        car.run
            .invoke("plan_try", json!({ "edited": plan }))
            .unwrap()
    };
    // The battery is 139 mm long and the motor 36 mm wide.
    let nothing = json!({ "collisions": [], "no_room": [], "not_compared": [] });
    assert_eq!(tried(100.0), nothing);
    let found = tried(80.0);
    assert_eq!(names(&found["collisions"][0]), ["battery", "motor"]);
    assert_eq!(tried(100.0), nothing);
}

/// ACW-244, "Done when": a shock, a ball joint, a differential, a drive shaft
/// and a wheel out of the library are placed in a car, a printed plate has the
/// holes that hold each of them, and one pushed into its plate is found. The
/// worker names their faces as the core says.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn bought_suspension_parts_are_placed_held_and_compared() {
    let dir = tempfile::tempdir().unwrap();
    let car = Assembly::new(dir.path());
    // Each with its length, what its plate drills for, and the hole there.
    let bolt = || json!({ "kind": "clearance", "size": "M3" });
    let bore = |d_mm: f64| json!({ "kind": "plain", "diameter_mm": d_mm });
    let kinds = [
        (
            "shock",
            "rc4wd-king-dual-spring-110",
            Some(90.0),
            vec![("m1", bolt()), ("m2", bolt())],
        ),
        // Nobody knows its eyes, so nothing is drilled for them, and both of
        // its ends are as wide as its body.
        (
            "slim_shock",
            "rc4wd-bilstein-sz-100",
            Some(80.0),
            Vec::new(),
        ),
        (
            "ball_joint",
            "bambu-lab-m3-rod-end",
            None,
            vec![("mount.holes", bolt())],
        ),
        (
            "differential",
            "hsp-02024-differential",
            None,
            vec![("shaft", bore(12.0))],
        ),
        (
            "drive_shaft",
            "rc4me-dogbone-8x150",
            None,
            vec![("shaft", bore(6.0))],
        ),
        (
            "wheel",
            "arrma-dboots-hoons-42-100",
            None,
            vec![("shaft", bore(12.0))],
        ),
    ];
    // No page gives the differential's outputs, so the app asks for them, and
    // the user has measured theirs.
    let measured = json!({
        "maker": "HSP", "model": "Differential 38T (02024)", "category": "differential",
        "unknown": ["bearings"],
        "envelope": { "shape": "cylinder", "diameter_mm": 38.0, "length_mm": 30.0, "measured": true },
        "shaft": { "diameter_mm": 8.0, "length_mm": 9.0, "side": "both", "measured": true },
    });
    let args = json!({ "id": "hsp-02024-differential", "draft": measured, "files_url": null });
    car.run.invoke("components_save", args).unwrap();

    let y = |row: usize| 150.0 * f64::from(u32::try_from(row).unwrap());
    let stand = |row: usize, part: &str, component: &str, length: Option<f64>, z: f64| {
        let mut call = json!({ "part": part, "component": component, "on": { "skeleton": "middle" },
                               "offset_mm": [0, y(row), z], "intent": "It carries a wheel" });
        if let Some(length) = length {
            call["length_mm"] = json!(length);
        }
        car.edit("place_part", call);
    };
    for (row, (part, component, length, holes)) in kinds.iter().enumerate() {
        stand(row, part, component, *length, 0.0);
        let plate = format!("{part}_plate");
        let mut outline = rect([40.0, 0.0], [140.0, 40.0]);
        if *part == "shock" {
            // The spring is wider than the eyes, so it hangs in a window.
            let window = json!({ "id": "window", "rect": { "centre_mm": [45, 0], "length_mm": 80.2,
                                                           "width_mm": 20 } });
            outline.as_array_mut().unwrap().push(window);
        }
        car.part(&plate, outline, 5.0);
        car.place(&plate, &plate, [0.0, y(row), -5.0], [0.0; 3]);
        for (hole, (item, kind)) in holes.iter().enumerate() {
            let at = json!({ "component": part, "item": item });
            car.hole(
                &plate,
                &format!("hole_{hole}"),
                "body.end",
                at,
                kind.clone(),
            );
        }
    }

    // Every one lies on its plate, and none is in it: an output of the
    // differential goes through its hole.
    let compared = car.compared();
    assert_eq!(compared["findings"], json!([]), "{compared}");

    // The window can pick the faces that the core's calls name.
    car.run.all_built();
    let meshes = car.run.slices()["meshes"].clone();
    let shown = |part: &str| -> BTreeSet<String> {
        let mesh = meshes
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["part"] == part);
        let faces = mesh.unwrap()["bodies"][0]["faces"].as_array().unwrap();
        let names = faces.iter().flat_map(|names| names.as_array().unwrap());
        names
            .map(|name| name.as_str().unwrap().to_owned())
            .collect()
    };
    let library = car.run.slices()["components"]["components"].clone();
    for (part, component, length, _) in &kinds {
        let known = library.as_array().unwrap().iter();
        let known = known.clone().find(|c| c["id"] == *component).unwrap();
        let spec: Component = serde_json::from_value(known["spec"].clone()).unwrap();
        let length = length.map(|mm| format!("{mm} mm"));
        let spec = at_length(spec, length.as_deref(), &Evaluation::default()).unwrap();
        let named = faces(&spec.solid().unwrap());
        let named: BTreeSet<String> = named.iter().map(|f| format!("{part}{f}")).collect();
        assert_eq!(shown(part), named, "{part}");
    }

    // 1 mm too low, each is in its plate, and only there.
    for (row, (part, component, length, _)) in kinds.iter().enumerate() {
        stand(row, part, component, *length, -1.0);
        let pushed = car.compared();
        let found = pushed["findings"].as_array().unwrap();
        assert_eq!(found.len(), 1, "{part}: {pushed}");
        assert_eq!(found[0]["kind"], "overlap", "{part}: {pushed}");
        let mut both = names(&found[0]);
        both.sort();
        assert_eq!(both, [(*part).to_owned(), format!("{part}_plate")]);
        assert!(found[0]["volume_mm3"].as_f64().unwrap() > 1.0, "{pushed}");
        stand(row, part, component, *length, 0.0);
    }

    // Each stands on the shopping list once.
    let bought = car.run.slices()["shopping"]["bought"].clone();
    let listed: BTreeSet<&str> = (bought.as_array().unwrap().iter())
        .map(|row| row["key"].as_str().unwrap())
        .collect();
    let asked = kinds
        .each_ref()
        .map(|(_, id, ..)| format!("component.{id}"));
    assert_eq!(listed, asked.iter().map(String::as_str).collect());
    car.run.stop();
}

/// ACW-268: a differential lies between the spur gear and the left wheel,
/// which it carries, and not back over the motor beside the gear. The layout
/// proposes none, so the test takes the one that the library has.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn what_goes_into_the_rc_car_stands_free() {
    let dir = tempfile::tempdir().unwrap();
    let run = window::launch(dir.path(), None);
    let layout = json!({ "input": { "layout": "rc_car" }, "label": "Start from a layout" });
    let folder = json!({ "folder": run.project.to_str().unwrap(), "layout": layout });
    run.invoke("project_create", folder).unwrap();
    let car = Assembly { run };
    let slots = car.run.slices()["layout"]["slots"].clone();
    for slot in slots.as_array().unwrap() {
        let mut call = slot["input"].clone();
        let of_the_library = json!("hsp-02024-differential");
        let proposed = Some(&slot["proposed"]).filter(|one| !one.is_null());
        call["component"] = proposed.unwrap_or(&of_the_library).clone();
        call["intent"] = json!("What fits its place");
        car.edit("place_part", call);
    }
    let compared = car.compared();
    assert_eq!(compared["findings"], json!([]), "{compared}");
    assert_eq!(compared["not_compared"], json!([]), "{compared}");
    for slot in car.run.slices()["layout"]["slots"].as_array().unwrap() {
        assert_ne!(slot["component"], Value::Null, "{slot}");
    }
    car.run.stop();
}

/// ACW-241, "Done when": a project from the layout with suspension takes every
/// component it proposes, and no two of them are in each other's way. The end
/// of a drive shaft belongs into the differential, but only its end.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn what_the_suspension_car_proposes_stands_free() {
    let dir = tempfile::tempdir().unwrap();
    let run = window::launch(dir.path(), None);
    let layout = json!({ "input": { "layout": "suspension_car" }, "label": "Start from a layout" });
    let folder = json!({ "folder": run.project.to_str().unwrap(), "layout": layout });
    run.invoke("project_create", folder).unwrap();
    let car = Assembly { run };
    let slots = car.run.slices()["layout"]["slots"].clone();
    let slots = slots.as_array().unwrap();
    assert_eq!(slots.len(), 16);
    let put = |slot: &Value, change: Value| {
        let mut call = slot["input"].clone();
        call["part"] = slot["id"].clone();
        call["component"] = slot["proposed"].clone();
        call["intent"] = json!("What the layout proposes");
        for (key, value) in change.as_object().unwrap() {
            call[key] = value.clone();
        }
        car.edit("place_part", call);
    };
    for slot in slots {
        put(slot, json!({}));
    }
    let compared = car.compared();
    assert_eq!(compared["findings"], json!([]), "{compared}");
    assert_eq!(compared["not_compared"], json!([]), "{compared}");
    let layout = car.run.slices()["layout"].clone();
    for rule in layout["rules"].as_array().unwrap() {
        assert_eq!(rule["miss"], Value::Null, "{rule}");
    }
    let touches = |shown: &Value| -> BTreeSet<[String; 2]> {
        shown["touching"]
            .as_array()
            .unwrap()
            .iter()
            .map(names)
            .collect()
    };
    let shafts = ["drive_shaft_left", "drive_shaft_right"];
    let in_their_cups = shafts.map(|shaft| ["differential".to_owned(), shaft.to_owned()]);
    let touching = touches(&compared);
    assert!(
        touching.is_superset(&BTreeSet::from(in_their_cups)),
        "{touching:?}"
    );
    let order = car.put_together();
    assert_eq!(order["findings"], json!([]), "{order}");
    assert_eq!(order["not_looked_at"], json!([]), "{order}");

    // The tyres stand where the layout has them, 100 mm high at 1:8 (F-411).
    let measured = car.measured();
    assert_eq!(measured["wheelbase"], (379.0, None));
    assert_eq!(measured["front_track"], (268.0, None));
    assert_eq!(measured["rear_track"], (268.0, None));
    assert_eq!(measured["ground_clearance"].1, None);
    // A plate on the floor of the car keeps the 8.75 mm, and 1 mm lower it
    // does not. Leaning by 2 degrees, one of its ends is 100 sin 2° = 3.49 mm
    // lower, and the kernel measures that.
    let plate = json!([{ "id": "plate",
                         "rect": { "centre_mm": [0, 0], "length_mm": 200, "width_mm": 60 } }]);
    car.part("chassis", plate, 4.0);
    let lay = |lower_mm: f64, turn: [f64; 3]| {
        let place = json!({ "part": "chassis", "on": { "skeleton": "floor" },
                            "offset_mm": [0, 0, -lower_mm], "turn_deg": turn,
                            "intent": "The floor of the car" });
        car.edit("place_part", place);
        car.measured()["ground_clearance"]
    };
    assert_eq!(lay(0.0, [0.0; 3]), (8.75, None));
    assert_eq!(lay(1.0, [0.0; 3]), (7.75, Some(-1.0)));
    let (leaning, off) = lay(0.0, [0.0, 2.0, 0.0]);
    assert!((leaning - 5.26).abs() < 0.01, "{leaning}");
    assert!((off.unwrap() + 3.49).abs() < 0.01, "{off:?}");
    // At 1:10 the wheels stand closer together and are as large as before (F-103).
    car.edit(
        "set_scale",
        json!({ "one_to": 10, "follow": ["wheelbase"] }),
    );
    assert_eq!(car.measured()["wheelbase"], (303.2, None));
    car.edit("set_scale", json!({ "one_to": 8 }));
    car.edit("place_part", json!({ "part": "chassis" }));

    // A shaft swings in its cup, and what they share there is none of it.
    let of = |size: &str| json!({ "expr": size });
    let pin = ["-wheelbase / 2", "kingpin_y - drive_shaft_l", "axle_h"].map(of);
    let cup = json!({ "name": "cup", "point_mm": pin, "intent": "Where a shaft swings" });
    car.edit("set_skeleton", cup);
    car.edit(
        "set_moving_joint",
        json!({ "name": "swing", "kind": "ball", "moves": "drive_shaft_left", "tilt_deg": 8,
                "at": { "skeleton": "cup" }, "intent": "The wheel goes up and down" }),
    );
    let done = |slices: &Value| slices["on_the_way"]["state"] == "checked";
    let way = car.run.wait_for(done)["on_the_way"].clone();
    assert_eq!(way["moving_count"], 1, "{way}");
    assert_eq!(way["findings"], json!([]), "{way}");
    assert_eq!(way["not_compared"], json!([]), "{way}");

    // Its end 3 mm from the middle, a shaft is where the gears are.
    let slot = slots.iter().find(|slot| slot["id"] == "drive_shaft_left");
    put(slot.unwrap(), json!({ "offset_mm": [0, 3, 0] }));
    let pushed = car.compared();
    let found = pushed["findings"].as_array().unwrap();
    assert_eq!(found.len(), 1, "{pushed}");
    assert_eq!(names(&found[0]), ["differential", "drive_shaft_left"]);
    car.run.stop();
}

/// ACW-272 (F-112): a drive shaft belongs into its differential also once the
/// user has measured its rod, which is thinner than the ends, and whether the
/// outputs are measured or not. Deeper than a quarter of the differential it
/// is in the way.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_measured_drive_shaft_belongs_into_its_differential() {
    let dir = tempfile::tempdir().unwrap();
    let run = window::launch(dir.path(), None);
    let layout = json!({ "input": { "layout": "suspension_car" }, "label": "Start from a layout" });
    let folder = json!({ "folder": run.project.to_str().unwrap(), "layout": layout });
    run.invoke("project_create", folder).unwrap();
    let car = Assembly { run };
    let shaft = json!({
        "maker": "HSP", "model": "Dogbone 89 mm (08029)", "category": "drive_shaft",
        "envelope": { "shape": "cylinder", "diameter_mm": 6.0, "length_mm": 89.0 },
        "span": { "longest_mm": 85.0 },
        "rod": { "diameter_mm": 3.0, "measured": true },
    });
    car.measure("hsp-08029-drive-shaft", &shaft);
    // As long over its outputs as the one in the library.
    let differential = json!({
        "maker": "", "model": "Differential", "category": "differential",
        "unknown": ["bearings"],
        "envelope": { "shape": "cylinder", "diameter_mm": 38.0, "length_mm": 30.0, "measured": true },
        "shaft": { "diameter_mm": 8.0, "length_mm": 8.5, "side": "both", "measured": true },
    });
    let saved = json!({ "id": null, "draft": differential });
    let saved = car.run.invoke("components_save", saved).unwrap();

    let put = |id: &str, component: &str, deeper_mm: f64| {
        let slots = car.run.slices()["layout"]["slots"].clone();
        let mut slots = slots.as_array().unwrap().iter();
        let mut call = slots.find(|slot| slot["id"] == id).unwrap()["input"].clone();
        call["part"] = json!(id);
        call["component"] = json!(component);
        call["intent"] = json!("It drives a rear wheel");
        if deeper_mm > 0.0 {
            let end =
                format!("kingpin_y - (drive_shaft_l + drive_shaft_whole) / 2 - {deeper_mm} mm");
            call["offset_mm"] = json!([0, { "expr": end }, 0]);
        }
        car.edit("place_part", call);
    };
    let shafts = ["drive_shaft_left", "drive_shaft_right"];
    for known in ["hsp-02024-differential", saved["id"].as_str().unwrap()] {
        put("differential", known, 0.0);
        for shaft in shafts {
            put(shaft, "hsp-08029-drive-shaft", 0.0);
        }
        // Each end is 6.5 mm in the differential, of 47 mm.
        let compared = car.compared();
        assert_eq!(compared["findings"], json!([]), "{known}: {compared}");
        let touching = compared["touching"].as_array().unwrap();
        let touching: BTreeSet<[String; 2]> = touching.iter().map(names).collect();
        let in_their_cups = shafts.map(|shaft| ["differential".to_owned(), shaft.to_owned()]);
        assert_eq!(touching, BTreeSet::from(in_their_cups), "{known}");
        assert_eq!(car.put_together()["findings"], json!([]), "{known}");

        // 12.5 mm are more than a quarter of it.
        put("drive_shaft_left", "hsp-08029-drive-shaft", 6.0);
        let pushed = car.compared();
        let found = pushed["findings"].as_array().unwrap();
        assert_eq!(found.len(), 1, "{known}: {pushed}");
        assert_eq!(names(&found[0]), ["differential", "drive_shaft_left"]);
    }
    car.run.stop();
}

/// ACW-272: a part that holds a differential nobody has measured draws its case
/// alone. How deep a drive shaft reaches in still counts from the end of the
/// output, which stands out of the case.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_drive_shaft_reaches_no_deeper_into_a_differential_in_its_holder() {
    let dir = tempfile::tempdir().unwrap();
    let car = Assembly::new(dir.path());
    car.part("holder", rect([0.0, 0.0], [60.0, 60.0]), 5.0);
    // 47 mm over its outputs, so each stands 8.5 mm out of the case.
    let held = json!({ "part": "holder", "id": "differential", "on": { "face": "body.end" },
                       "component": "hsp-02024-differential", "length_mm": 30,
                       "intent": "It drives the rear wheels" });
    car.edit("add_component", held);
    car.place("holder", "holder", [0.0, 0.0, -5.0], [0.0; 3]);
    let reaches_in = |deep_mm: f64| {
        let shaft = json!({ "part": "shaft", "component": "hsp-08029-drive-shaft",
                            "on": { "skeleton": "middle" }, "offset_mm": [0, 0, 38.5 - deep_mm],
                            "intent": "It drives a wheel" });
        car.edit("place_part", shaft);
        let compared = car.compared();
        let of = |list: &str| -> BTreeSet<[String; 2]> {
            let list = compared[list].as_array().unwrap().iter();
            list.filter(|one| one["b"]["item"] == "shaft" || one["a"]["item"] == "shaft")
                .map(names)
                .collect()
        };
        (of("touching").len(), of("findings").len())
    };
    // In the output, which is not drawn; then in the case; and then deeper than
    // a quarter of 47 mm, though only 4.5 mm into the case.
    assert_eq!(reaches_in(7.0), (0, 0));
    assert_eq!(reaches_in(10.0), (1, 0));
    assert_eq!(reaches_in(13.0), (0, 1));
    car.run.stop();
}

/// ACW-275 (F-112): the ready-made tyre is stretched over the ready-made wheel,
/// which is how it holds. Beside its place, in the chassis or in a stiff
/// material it is in the way.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_ready_made_tyre_belongs_on_its_wheel() {
    let dir = tempfile::tempdir().unwrap();
    let car = Assembly::new(dir.path());
    for (ready, part) in [("wheel", "rim"), ("tyre", "slick")] {
        let input = json!({ "ready_part": ready, "part": part });
        car.edit("add_ready_part", input);
    }
    let axle = [90.0, 0.0, 0.0];
    let found = || {
        let compared = car.compared();
        let of = |list: &str| -> Vec<[String; 2]> {
            let list = compared[list].as_array().unwrap();
            list.iter().map(names).collect()
        };
        (of("findings"), of("touching"))
    };
    let on = vec![["rim".to_owned(), "slick".to_owned()]];
    car.place("rim", "rim", [0.0; 3], axle);
    car.place("slick", "slick", [0.0; 3], axle);
    assert_eq!(found(), (vec![], on.clone()));
    assert_eq!(car.put_together()["findings"], json!([]));

    // The wheel turns in the tyre, and the two share no more than before.
    car.edit(
        "set_moving_joint",
        json!({ "name": "roll", "kind": "revolute", "moves": "rim", "at": { "axis": "Z" },
                "intent": "The wheel rolls" }),
    );
    let done = |slices: &Value| slices["on_the_way"]["state"] == "checked";
    let way = car.run.wait_for(done)["on_the_way"].clone();
    assert_eq!(way["moving_count"], 1, "{way}");
    assert_eq!(way["findings"], json!([]), "{way}");
    assert_eq!(way["not_compared"], json!([]), "{way}");
    // Nothing takes the tyre along when the wheel is steered, and that is said.
    car.edit(
        "set_moving_joint",
        json!({ "name": "roll", "kind": "revolute", "moves": "rim", "at": { "axis": "Y" },
                "range_deg": [-20, 20], "intent": "The wheel is steered" }),
    );
    let left = |slices: &Value| {
        let way = &slices["on_the_way"];
        way["state"] == "checked" && way["not_compared"] != json!([])
    };
    let way = car.run.wait_for(left)["on_the_way"].clone();
    assert_eq!(way["not_compared"][0]["places"], json!(["rim", "slick"]));

    // 2 mm along the axle and 2 mm to the side.
    for at in [[0.0, 2.0, 0.0], [0.0, -2.0, 0.0], [2.0, 0.0, 0.0]] {
        car.place("slick", "slick", at, axle);
        assert_eq!(found(), (on.clone(), vec![]), "{at:?}");
    }
    car.place("slick", "slick", [0.0; 3], axle);
    assert_eq!(found(), (vec![], on.clone()));

    // A wider rim takes its tyre along, and one that is made tighter by hand
    // still holds.
    for (size, value) in [("rim_rim_d", "90 mm"), ("slick_grip", "1 mm")] {
        car.edit("set_parameter", json!({ "name": size, "value": value }));
        assert_eq!(found(), (vec![], on.clone()), "{size}");
    }

    // Its tread is 1 mm deep in a chassis, and on the rim as before.
    car.part("chassis", rect([0.0, 0.0], [40.0, 60.0]), 5.0);
    car.place("chassis", "chassis", [0.0, 0.0, -56.0], [0.0; 3]);
    let (findings, touching) = found();
    assert_eq!(findings, [["chassis".to_owned(), "slick".to_owned()]]);
    assert_eq!(touching, on);

    // One of PLA does not go on.
    car.place("chassis", "chassis", [0.0, 0.0, -90.0], [0.0; 3]);
    assert_eq!(found(), (vec![], on.clone()));
    let pla = json!({ "tool": "set_target", "input": { "part": "slick", "material": "pla" },
                      "label": "A stiff tyre", "confirmed": true });
    car.run.change("edit_call", pla);
    assert_eq!(found(), (on, vec![]));
    car.run.stop();
}

/// The left side of the car with suspension on its joints, with the steering
/// in front and the drive shaft at the rear. A push rod, a tie rod and what
/// slides have no shape: the layout says where they are held.
fn hang_on_joints(car: &Assembly) {
    let of = |expr: &str| json!({ "expr": expr });
    let point = |name: &str, at: [&str; 3]| {
        let at = at.map(of);
        car.edit(
            "set_skeleton",
            json!({ "name": name, "point_mm": at, "intent": "The middle of a ball" }),
        );
    };
    let line = |name: &str, axis: &str, at: [&str; 3]| {
        let axis = json!({ "axis": axis, "through_mm": at.map(of) });
        car.edit(
            "set_skeleton",
            json!({ "name": name, "axis": axis, "intent": "What a part turns about" }),
        );
    };
    let (front, rear) = ("wheelbase / 2", "-wheelbase / 2");
    let (low, high) = ("axle_h - hinge_drop", "axle_h + hinge_drop");
    let eye = "wheelbase / 2 - push_rod_x - rocker_arm";
    point("low_front", [front, "kingpin_y", low]);
    point("high_front", [front, "kingpin_y", high]);
    point("high_rear", [rear, "kingpin_y", high]);
    point("shaft_out", [rear, "kingpin_y", "axle_h"]);
    let rod_top = [
        "wheelbase / 2 - push_rod_x",
        "shock_y + rocker_arm",
        "shock_h",
    ];
    point("rod_top", rod_top);
    line("low_rear", "X", [rear, "kingpin_y", low]);
    line(
        "shaft_in",
        "X",
        [rear, "kingpin_y - drive_shaft_l", "axle_h"],
    );
    line("across", "Y", [rear, "kingpin_y", "axle_h"]);
    line("shock_eye", "Z", [eye, "shock_y", "shock_h"]);
    let mount = format!("{eye} - shock_l");
    line("shock_pin", "Z", [&mount, "shock_y", "shock_h"]);
    for part in ["push_rod", "tie_rod", "rack", "cup"] {
        car.edit("create_part", json!({ "part": part }));
        car.edit(
            "place_part",
            json!({ "part": part, "on": { "skeleton": "ground" }, "intent": "Its joints move it" }),
        );
    }

    let join = |kind: &str, moves: &str, on: Option<&str>, at: Value, more: Value| {
        let name = format!("{moves}_on_{}", on.unwrap_or("car"));
        let mut call = json!({ "name": name, "kind": kind, "moves": moves,
                               "intent": "How the wheel moves" });
        if let Some(on) = on {
            call["on"] = json!(on);
        }
        for fields in [at, more] {
            let fields = fields.as_object().unwrap().clone();
            call.as_object_mut().unwrap().extend(fields);
        }
        car.edit("set_moving_joint", call);
    };
    let at = |element: &str| json!({ "at": { "skeleton": element } });
    // A joint at a shock names its end: the housing or the rod.
    let shock_at = |end: &str, element: &str| {
        let face = format!("shock_front_left[{end}].wall");
        json!({ "at": { "face": face }, "on_at": { "skeleton": element } })
    };
    let swing = |deg: f64| json!({ "range_deg": [-deg, deg] });
    let slide = |mm: &str| json!({ "range_mm": [{ "expr": format!("-({mm})") }, { "expr": mm }] });
    let ball = json!({ "tilt_deg": 40 });
    for (arm, hinge) in [
        ("lower_arm_front", "lower_hinge_left"),
        ("upper_arm_front", "upper_hinge_left"),
        ("lower_arm_rear", "lower_hinge_left"),
        ("upper_arm_rear", "upper_hinge_left"),
    ] {
        join("revolute", arm, None, at(hinge), swing(8.0));
    }
    join(
        "revolute",
        "upright_rear",
        Some("lower_arm_rear"),
        at("low_rear"),
        json!({}),
    );
    join(
        "revolute",
        "rocker_front_left",
        None,
        at("rocker_front_left"),
        swing(30.0),
    );
    join(
        "revolute",
        "shock_front_left",
        None,
        shock_at("m1", "shock_pin"),
        swing(30.0),
    );
    join(
        "slider",
        "rack",
        None,
        at("across"),
        slide("steering_travel"),
    );
    join("revolute", "cup", None, at("shaft_in"), swing(30.0));
    join(
        "slider",
        "drive_shaft_left",
        Some("cup"),
        at("across"),
        slide("10 mm"),
    );
    let spin = json!({});
    join(
        "revolute",
        "wheel_front_left",
        Some("upright_front"),
        at("front_axle"),
        spin.clone(),
    );
    join(
        "revolute",
        "wheel_rear_left",
        Some("upright_rear"),
        at("rear_axle"),
        spin,
    );
    for (moves, on, element) in [
        ("upright_front", "lower_arm_front", "low_front"),
        ("upright_front", "upper_arm_front", "high_front"),
        ("upright_rear", "upper_arm_rear", "high_rear"),
        ("push_rod", "lower_arm_front", "push_rod_front_left"),
        ("push_rod", "rocker_front_left", "rod_top"),
        ("tie_rod", "rack", "steering_rod_left"),
        ("tie_rod", "upright_front", "steering_arm_left"),
        ("drive_shaft_left", "upright_rear", "shaft_out"),
    ] {
        join("ball", moves, Some(on), at(element), ball.clone());
    }
    let rocker = Some("rocker_front_left");
    join(
        "ball",
        "shock_front_left",
        rocker,
        shock_at("m2", "shock_eye"),
        ball,
    );
    car.run.all_built();
}

/// The car of the layout with suspension, with a rack that turns its inner
/// front wheel by 30 degrees (F-412).
fn steered_car(dir: &Path) -> Assembly {
    let car = Assembly {
        run: window::launch(dir, None),
    };
    let layout = json!({ "input": { "layout": "suspension_car" }, "label": "Start from a layout" });
    let folder = json!({ "folder": car.run.project.to_str().unwrap(), "layout": layout });
    car.run.invoke("project_create", folder).unwrap();
    car.steer(json!({}));
    car
}

/// ACW-249, "Done when": in the car with a steering for 30 degrees, the hole
/// for the tie rod in the ready-made front upright is where the steering has
/// the hinge of the rod, on the real shape, and so is that in its mirror image
/// on the right. They still are after another lock. A second pair holds all
/// three ball joints where wheels and king pins that lean have them.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_ready_made_front_uprights_hold_the_rods_where_the_steering_has_them() {
    let dir = tempfile::tempdir().unwrap();
    let car = steered_car(dir.path());
    let upright = |part: &str, turn: Value| {
        car.edit(
            "add_ready_part",
            json!({ "ready_part": "front_upright", "part": part }),
        );
        car.edit(
            "place_part",
            json!({ "part": part, "place": part, "on": { "skeleton": "kingpin_front_left" },
                    "turn_deg": turn, "intent": "It stands as its wheel does" }),
        );
        // The right one is its mirror image, and stands where that is.
        let right = format!("{part}_right");
        car.edit("mirror_part", json!({ "part": right, "of": part }));
    };
    // What stands where the middle of a ball is: it ends where the ring round
    // the ball lies on the upright, round the hole.
    let round = json!([{ "id": "round", "circle": { "centre_mm": [0, 0], "d_mm": 6 } }]);
    car.part("ball", round, ROD_END_EYE_MM / 2.0);
    let ball = |place: &str, turn: Value| {
        car.edit(
            "place_part",
            json!({ "part": "ball", "place": place, "on": { "skeleton": place },
                    "turn_deg": turn, "intent": "Where the steering has a ball joint" }),
        );
    };
    // How far the hole `hole` of `part` is aside of the ball at `place`, and
    // how far the face it is in is off the ball's ring.
    let off = |part: &str, hole: &str, face: &str, place: &str| {
        let wall = format!("{hole}[ball].wall");
        [
            ("axis_distance", wall.as_str(), "body.side[round]"),
            ("distance", face, "body.end"),
        ]
        .map(|(what, a, b)| {
            let input = json!({ "part": part, "place": part, "to_part": "ball", "to_place": place,
                                "what": what, "refs": [{ "face": a }, { "face": b }] });
            let call = json!({ "tool": "measure", "input": input });
            let answer = car.run.invoke("read_call", call).unwrap();
            let mm = answer["measure"]["distance_mm"].as_f64();
            mm.unwrap_or_else(|| panic!("{a} to {b}: {answer}"))
        })
    };
    let holds = |part: &str, hole: &str, face: &str, place: &str| {
        let off = off(part, hole, face, place);
        assert!(off.iter().all(|mm| *mm < 0.001), "{part}, {place}: {off:?}");
    };

    upright("straight", json!([0, 0, 0]));
    for side in ["left", "right"] {
        ball(&format!("steering_arm_{side}"), json!([180, 0, 0]));
    }
    let rods = || {
        for (part, side) in [("straight", "left"), ("straight_right", "right")] {
            let place = format!("steering_arm_{side}");
            holds(part, "steer_insert", "arm.side[top]", &place);
        }
        let shown = car.run.slices()["parameters"].clone();
        let mut shown = shown.as_array().unwrap().iter();
        shown.find(|one| one["name"] == "straight_arm").unwrap()["value"].clone()
    };
    let at_30 = rods();
    let lock = json!({ "name": "steering_lock", "value": "22 deg" });
    car.edit("set_parameter", lock);
    assert_ne!(rods(), at_30);

    let balls = json!(["lower_hinge_left", "upper_hinge_left"]);
    car.steer(json!({
        "balls": balls, "camber_deg": -2, "toe_deg": 1, "caster_deg": 8, "kingpin_deg": 6
    }));
    let of = |expr: String| json!({ "expr": expr });
    let turned = |sign: &str, from: &str| {
        let [camber, toe] = ["camber", "toe"].map(|angle| format!("{sign} steering_{angle}"));
        json!([
            of(format!("{from} deg {camber}")),
            0,
            of(format!("0 deg {toe}"))
        ])
    };
    upright("leaning", turned("-", "0"));
    // On the right the wheel leans the other way round.
    for (part, side, sign) in [("leaning", "left", "-"), ("leaning_right", "right", "+")] {
        // Each ball lies as the upright does, turned over where it is on top.
        for (end, hole, face, from) in [
            ("arm", "steer_insert", "arm.side[top]", "180"),
            ("upper", "upper_insert", "posts.side[upper]", "180"),
            ("lower", "lower_insert", "posts.side[lower]", "0"),
        ] {
            let place = format!("steering_{end}_{side}");
            ball(&place, turned(sign, from));
            holds(part, hole, face, &place);
        }
    }
    car.run.stop();
}

/// The width of the ball joint of the library that the uprights are made for.
const ROD_END_EYE_MM: f64 = 4.7;

/// The differential that the layout with suspension proposes. Its library entry
/// has the length over both outputs, and says that nobody measured these.
const DIFFERENTIAL: &str = "hsp-02024-differential";

/// It as the user measures it: 30 mm between the two bearings, and as long over
/// both outputs as the library says.
fn measured_differential() -> Value {
    json!({
        "maker": "HSP", "model": "Differential 38T (02024)", "category": "differential",
        "envelope": { "shape": "cylinder", "diameter_mm": 38.0, "length_mm": 30.0, "measured": true },
        "shaft": { "diameter_mm": 10.0, "length_mm": 8.5, "side": "both", "measured": true },
        "bearings": { "size": "6700ZZ", "measured": true },
    })
}

/// What the form of the differential housing gets in the layout with suspension.
fn housing_of_the_car() -> Value {
    let of = |expr: &str| json!({ "expr": expr });
    json!({
        "axis_h": of("axle_h - ride_height - plate_t"), "hinge_y": of("hinge_y"),
        "hinge_z": of("hinge_drop"),
    })
}

/// ACW-264, "Done when": the housing takes the place of a differential whose
/// case and outputs nobody has measured. It holds it with the sizes that are
/// known, and nothing runs into it. Measured in the library and taken from
/// there, it stands in the same housing.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_housing_holds_a_differential_nobody_has_measured() {
    let dir = tempfile::tempdir().unwrap();
    let car = steered_car(dir.path());
    car.fill_slots();
    let alone = || {
        let now = car.run.slices();
        let mut parts = now["parts"].as_array().unwrap().iter();
        parts.any(|part| part["id"] == "differential")
    };
    assert!(alone());
    car.edit(
        "add_ready_part",
        json!({ "ready_part": "differential_housing", "part": "gearbox",
                "values": housing_of_the_car() }),
    );
    for part in ["gearbox", "gearbox_lid"] {
        car.edit(
            "place_part",
            json!({ "part": part, "on": { "skeleton": "rear_axle" }, "intent": "Round the axle" }),
        );
    }
    let holds = || {
        let compared = car.compared();
        assert_eq!(compared["findings"], json!([]), "{compared}");
        assert_eq!(compared["not_compared"], json!([]), "{compared}");
        let slots = car.run.slices()["layout"]["slots"].clone();
        let mut slots = slots.as_array().unwrap().iter();
        let slot = slots.find(|slot| slot["id"] == "differential").unwrap();
        assert_eq!(slot["component"], DIFFERENTIAL, "{slot}");
        assert_eq!(slot["brought_by"], "gearbox", "{slot}");
        assert!(!alone());
    };
    holds();

    car.measure(DIFFERENTIAL, &measured_differential());
    let taken = json!({ "part": "gearbox", "id": "differential", "set": { "component": DIFFERENTIAL },
                        "intent": "The sizes of ours" });
    car.edit("set_feature", taken);
    holds();
    car.run.stop();
}

/// ACW-243, "Done when": the ready-made suspension parts hold what is bought
/// for them. In the car of the layout with suspension, made with the sizes of
/// that car, they stand where the layout says, with the wheels, the shocks and
/// the drive shafts in their places. Nothing is in the way of anything there,
/// nor while the left wheels go up and down and steer.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_ready_made_suspension_holds_what_is_bought_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let car = steered_car(dir.path());
    // No page gives the case and the outputs of the differential or the room
    // in the rim, so the app asks for them, and the user has measured theirs.
    let measured = [
        (DIFFERENTIAL, measured_differential()),
        (
            "arrma-dboots-hoons-42-100",
            json!({
                "maker": "ARRMA", "model": "dBoots Hoons 42/100 2.9 (ARA550063)", "category": "wheel",
                "envelope": { "shape": "cylinder", "diameter_mm": 100.0, "length_mm": 42.0, "sinks_mm": 14.0, "measured": true },
                "bore": { "diameter_mm": 5.0, "measured": true },
                "rim": { "diameter_mm": 60.0, "measured": true },
                "hex": { "across_mm": 17.0, "measured": true },
            }),
        ),
    ];
    for (id, draft) in measured {
        car.measure(id, &draft);
    }
    // Everything goes where the layout has it, the differential too, and its
    // sizes follow what was measured (ACW-247).
    car.fill_slots();

    let of = |expr: &str| json!({ "expr": expr });
    let make = |ready: &str, part: &str, values: Value| {
        car.edit(
            "add_ready_part",
            json!({ "ready_part": ready, "part": part, "values": values }),
        );
    };
    let lower = |tip: &str, rod: &str| {
        json!({
            "length": of("arm_l"), "tip": tip, "push_rod": rod,
            "rod_x": of("push_rod_x"), "rod_y": of("push_rod_y - hinge_y"),
        })
    };
    make("wishbone", "lower_arm_front", lower("ball", "rear"));
    make("wishbone", "lower_arm_rear", lower("pin", "front"));
    make("wishbone", "upper_arm", json!({ "length": of("arm_l") }));
    make(
        "front_upright",
        "upright_front",
        // Its arm is that of the steering.
        json!({ "joint_h": of("hinge_drop") }),
    );
    make(
        "rear_upright",
        "upright_rear",
        json!({ "joint_h": of("hinge_drop") }),
    );
    make(
        "rocker",
        "rocker",
        json!({ "push_l": of("rocker_arm"), "shock_l": of("rocker_arm") }),
    );
    make("differential_housing", "gearbox", housing_of_the_car());

    let stand = |part: &str, place: &str, on: &str, more: Value| {
        let mut call = json!({ "part": part, "place": place, "on": { "skeleton": on },
                               "intent": "Where the layout has it" });
        call.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        car.edit("place_part", call);
    };
    let hinged = |x: &str| json!({ "anchor": { "axis": "X" }, "offset_mm": [of(x), 0, 0] });
    stand(
        "lower_arm_front",
        "lower_arm_front",
        "lower_hinge_left",
        hinged("wheelbase / 2"),
    );
    stand(
        "lower_arm_rear",
        "lower_arm_rear",
        "lower_hinge_left",
        hinged("-wheelbase / 2"),
    );
    stand(
        "upper_arm",
        "upper_arm_front",
        "upper_hinge_left",
        hinged("wheelbase / 2"),
    );
    stand(
        "upper_arm",
        "upper_arm_rear",
        "upper_hinge_left",
        hinged("-wheelbase / 2"),
    );
    stand(
        "upright_front",
        "upright_front",
        "kingpin_front_left",
        json!({}),
    );
    // The right one is its mirror image, and stands clear of its wheel too.
    car.edit(
        "mirror_part",
        json!({ "part": "upright_front_right", "of": "upright_front" }),
    );
    stand(
        "upright_rear",
        "upright_rear",
        "kingpin_rear_left",
        json!({}),
    );
    stand(
        "rocker",
        "rocker_front_left",
        "rocker_front_left",
        json!({}),
    );
    stand(
        "rocker",
        "rocker_rear_right",
        "rocker_rear_right",
        json!({ "turn_deg": [0, 0, 180] }),
    );
    stand("gearbox", "gearbox", "rear_axle", json!({}));
    stand("gearbox_lid", "gearbox_lid", "rear_axle", json!({}));

    // The housing brings its differential along, so the one that stood there
    // by itself is gone and the slot is as full as the others.
    let now = car.run.slices();
    let slots = now["layout"]["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 16);
    for slot in slots {
        assert_eq!(slot["component"], slot["proposed"], "{slot}");
        let by = (slot["id"] == "differential").then_some("gearbox");
        assert_eq!(slot["brought_by"], json!(by), "{slot}");
    }
    let parts = now["parts"].as_array().unwrap();
    assert!(parts.iter().all(|part| part["id"] != "differential"));
    let rules = now["layout"]["rules"].as_array().unwrap();
    assert_eq!(rules.len(), 13);
    let broken: Vec<&Value> = rules
        .iter()
        .filter(|rule| !rule["miss"].is_null())
        .collect();
    assert!(broken.is_empty(), "{broken:?}");

    let compared = car.compared();
    assert_eq!(compared["findings"], json!([]), "{compared}");
    assert_eq!(compared["not_compared"], json!([]), "{compared}");
    // Each ball joint and each shock lies on the part it is screwed to, and
    // the drive shafts reach into the differential in its housing.
    let touching = compared["touching"].as_array().unwrap().iter().map(names);
    let touching: BTreeSet<[String; 2]> = touching.collect();
    let meant = [
        ["drive_shaft_left", "gearbox"],
        ["drive_shaft_right", "gearbox"],
        ["gearbox", "gearbox_lid"],
        ["lower_arm_front", "upright_front"],
        ["rocker_front_left", "shock_front_left"],
        ["rocker_rear_right", "shock_rear_right"],
        ["upper_arm_front", "upright_front"],
        ["upper_arm_rear", "upright_rear"],
    ];
    assert_eq!(touching, meant.map(|two| two.map(str::to_owned)).into());
    let order = car.put_together();
    assert_eq!(order["findings"], json!([]), "{order}");
    assert_eq!(order["not_looked_at"], json!([]), "{order}");

    // And nothing runs into anything while the wheels go up and down and
    // steer (F-113). The arms swing 8 degrees, which lifts a wheel by 10 mm.
    hang_on_joints(&car);
    let lifted = |place: &str, up: f64| {
        let asked = json!({ "asked": [{ "place": place, "up_mm": up }] });
        car.run.invoke("joint_positions", asked).unwrap()
    };
    for place in ["wheel_front_left", "wheel_rear_left"] {
        for up in [-10.0, 10.0] {
            let there = lifted(place, up);
            assert!(there.get("open").is_none(), "{place}, {up} mm: {there}");
        }
    }
    let shock = |there: Value| {
        let long = &there["positions"]["shock_front_left/shock_front_left"][0];
        long.as_f64().unwrap()
    };
    let travel = shock(lifted("wheel_front_left", -10.0)) - shock(lifted("wheel_front_left", 10.0));
    assert!(travel > 10.0, "the push rod moves the shock by {travel} mm");
    let on_the_way = car
        .run
        .wait_for(|now| now["on_the_way"]["state"] == "checked");
    let on_the_way = &on_the_way["on_the_way"];
    assert_eq!(on_the_way["findings"], json!([]), "{on_the_way:#}");
    assert_eq!(on_the_way["not_compared"], json!([]), "{on_the_way:#}");
    // Two wheels that turn, two that go up and down, and the steering.
    assert_eq!(on_the_way["moving_count"], 5, "{on_the_way:#}");
    car.run.stop();
}

/// F-411: each wheel is bought into the corner that carries it. It is a wheel
/// there too, steered and with a camber, and a screw under a leaning plate is
/// named as what hangs lowest.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_wheel_in_a_corner_rolls_and_a_screw_under_the_plate_hangs_lowest() {
    let dir = tempfile::tempdir().unwrap();
    let car = Assembly::new(dir.path());
    for (name, value) in [("wheelbase", 300), ("track", 200), ("ride_height", 5)] {
        let value = format!("{value} mm");
        car.edit("set_parameter", json!({ "name": name, "value": value }));
    }
    car.part("corner", rect([0.0, 0.0], [20.0, 20.0]), 8.0);
    let tyre = json!({ "part": "corner", "id": "tyre", "component": "arrma-dboots-hoons-42-100",
                       "on": { "plane": "XY" }, "intent": "It rolls" });
    car.edit("add_component", tyre);
    // The tyre is 42 mm wide and starts at the corner's origin, whose axis Z
    // points along Y here.
    let stand = |place: &str, x: f64, side: f64, camber: f64| {
        let (sin, cos) = camber.to_radians().sin_cos();
        let at = [x, side * 100.0 - 21.0 * cos, 50.0 - 21.0 * sin];
        car.place(place, "corner", at, [camber - 90.0, 0.0, 0.0]);
    };
    stand("front_left", 150.0, 1.0, 0.0);
    stand("front_right", 150.0, -1.0, 0.0);
    stand("rear_left", -150.0, 1.0, 0.0);
    stand("rear_right", -150.0, -1.0, 0.0);
    car.part("chassis", rect([0.0, 0.0], [200.0, 60.0]), 4.0);
    car.hole(
        "chassis",
        "fixing",
        "body.start",
        json!([{ "id": "a", "at_mm": [90, 0] }]),
        json!({ "kind": "clearance", "size": "M3", "depth_mm": "through" }),
    );
    let kind = json!({ "kind": "screw", "size": "M3", "length_mm": 8 });
    car.bought("chassis", "screw", "body.start", "fixing", kind);
    car.place("chassis", "chassis", [0.0, 0.0, 20.0], [0.0; 3]);
    let lowest = || {
        let clearance = car.measured()["ground_clearance"].0;
        let shown = car.run.slices()["vehicle"]["measures"].clone();
        let of = shown.as_array().unwrap().iter();
        let one = of
            .into_iter()
            .find(|one| one["measure"] == "ground_clearance");
        (clearance, one.unwrap()["item"].clone())
    };
    let measured = car.measured();
    assert_eq!(measured["wheelbase"], (300.0, None));
    assert_eq!(measured["front_track"], (200.0, None));
    assert_eq!(measured["rear_track"], (200.0, None));
    // The head of an M3 socket screw is 3 mm high (ISO 4762).
    assert_eq!(lowest(), (17.0, json!("screw")));

    // Two degrees lower at the front, where the screw is: its head reaches
    // 90 sin 2° + 3 cos 2° + 2.75 sin 2° = 6.24 mm below the origin.
    car.place("chassis", "chassis", [0.0, 0.0, 20.0], [0.0, 2.0, 0.0]);
    let (low, item) = lowest();
    assert_eq!(item, "screw");
    assert!((low - (20.0 - 6.24)).abs() < 0.02, "{low}");

    // A camber of 3 degrees turns the wheel about its middle.
    stand("front_left", 150.0, 1.0, 3.0);
    let measured = car.measured();
    assert_eq!(measured["front_track"], (200.0, None));
    assert!((measured["ground_clearance"].0 - low).abs() < 1e-9);
    assert_eq!(car.run.slices()["vehicle"]["left_out"], json!([]));
    car.run.stop();
}

/// ACW-167 (F-406): two controllers with a plug at one end sit on and under a
/// plate, and the battery stands behind them. The plugs are where the room that
/// the controllers keep free for them is, the weight is the sum, and a drag is
/// seen before it is kept.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_car_is_weighed_and_its_cables_start_at_the_plugs() {
    let dir = tempfile::tempdir().unwrap();
    let car = Assembly::new(dir.path());
    let controller = json!({
        "maker": "", "model": "Controller", "category": "esc",
        "envelope": { "shape": "box", "length_mm": 40, "width_mm": 30, "height_mm": 20,
                      "measured": true },
        "mass": { "g": 50, "measured": true },
        "keep_out": { "zones": [{ "zone": "connector", "side": "east", "reach_mm": 15 }],
                      "measured": true },
    });
    let saved = json!({ "id": null, "draft": controller });
    let saved = car.run.invoke("components_save", saved).unwrap();
    let controller = saved["id"].as_str().unwrap();
    car.part("chassis", rect([0.0, 0.0], [200.0, 80.0]), 4.0);
    for (id, on, at, turn) in [
        ("esc", "body.end", [30, 10], 90),
        ("radio", "body.start", [-40, 5], 30),
    ] {
        let held = json!({ "part": "chassis", "id": id, "component": controller,
                           "on": { "face": on }, "at_mm": at, "turn_deg": turn,
                           "intent": "It drives the motor" });
        car.edit("add_component", held);
    }
    car.place("chassis", "chassis", [100.0, 0.0, 50.0], [0.0, 0.0, 90.0]);
    let battery = json!({ "part": "battery", "component": "gens-ace-redline-2s-5000",
                          "on": { "skeleton": "middle" }, "offset_mm": [-150, 0, 50],
                          "intent": "It drives the car" });
    car.edit("place_part", battery);
    let ends = |from: Value, to: Value| json!({ "name": "power", "from": from, "to": to });
    let held = |id: &str| json!({ "place": "chassis", "item": id });
    car.edit("set_cable", ends(held("esc"), held("radio")));

    let waits = |now: &Value| now["balance"]["waits"] == false;
    let balance = car.run.wait_for(waits)["balance"].clone();
    // 224 g, twice 50 g, and the plate in PLA: two walls of 0.42 mm on
    // 34,240 mm² and 15 % infill in the rest are 34,047 mm³.
    let whole = 324.0 + 34_047.4 * 1.24e-3;
    let mass_g = balance["all"]["mass_g"].as_f64().unwrap();
    assert!((mass_g - whole).abs() < 0.001, "{balance:#}");
    assert_eq!(balance["missing"], json!([]));
    assert_eq!(balance["axles"]["state"], "none");
    let run = &balance["cables"][0]["run"];
    assert_eq!(run["plugs_known"], true, "{balance:#}");
    let corners: Vec<[f64; 3]> = serde_json::from_value(run["corners"].clone()).unwrap();

    // On the plate: 20 mm from its middle to its east side, 10 mm up, and a
    // quarter turn: at (30, 30, 14) in the plate, whose own quarter turn makes
    // that (-30, 30). The cable goes on to where the plate's Y points: to -X.
    let near = |at: [f64; 3], by_hand: [f64; 3]| {
        let off = (0..3)
            .map(|i| (at[i] - by_hand[i]).abs())
            .fold(0.0, f64::max);
        assert!(off < 1e-6, "{at:?}, by hand {by_hand:?}");
    };
    near(corners[0], [70.0, 30.0, 64.0]);
    near(corners[1], [55.0, 30.0, 64.0]);

    // Under the plate the frame is another one: there a small block tells.
    // Halfway along the way out it is in the room for the connector.
    let (last, before) = (corners[corners.len() - 1], corners[corners.len() - 2]);
    assert!((last[2] - 40.0).abs() < 1e-6, "{last:?}");
    let out: f64 = (0..3)
        .map(|i| (before[i] - last[i]).powi(2))
        .sum::<f64>()
        .sqrt();
    assert!((out - 15.0).abs() < 1e-6, "{out}");
    car.part("probe", rect([0.0, 0.0], [2.0, 2.0]), 2.0);
    let halfway: [f64; 3] = std::array::from_fn(|i| (last[i] + before[i]) / 2.0);
    car.place(
        "probe",
        "probe",
        [halfway[0], halfway[1], halfway[2] - 1.0],
        [0.0; 3],
    );
    let found = car.compared()["findings"].clone();
    let found = found.as_array().unwrap();
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0]["kind"], "keep_out");
    assert_eq!(
        (&found[0]["a"]["item"], &found[0]["b"]["place"]),
        (&json!("radio"), &json!("probe"))
    );

    // What a drag would do is seen while nothing is kept.
    car.edit(
        "set_cable",
        ends(json!({ "place": "battery" }), held("esc")),
    );
    let long = |now: &Value| now["cables"][0]["run"]["way_mm"].as_f64().unwrap();
    let before = car.run.wait_for(waits)["balance"].clone();
    let push = json!([{ "tool": "nudge_part",
                        "input": { "place": "battery", "by_mm": [10, 0, 0] } }]);
    let based_on = car.run.slices()["project"]["revision"].clone();
    let asked = json!({ "calls": push, "based_on": based_on });
    let shown = car.run.invoke("edit_calls_preview", asked).unwrap();
    let after = &shown["preview"]["balance"];
    let centre = |now: &Value| now["all"]["centre_mm"][0].as_f64().unwrap();
    let ahead = 10.0 * 224.0 / before["all"]["mass_g"].as_f64().unwrap();
    assert!((centre(after) - centre(&before) - ahead).abs() < 1e-6);
    assert!((long(&before) - long(after) - 10.0).abs() < 1e-6);
    assert_eq!(car.run.slices()["balance"], before);

    // In a tray the battery comes out at the top, without anything else taken
    // off, until a lid is on it.
    car.part("tray", rect([0.0, 0.0], [150.0, 56.0]), 24.0);
    car.edit(
        "add_sketch",
        json!({ "part": "tray", "id": "room", "intent": "Room for the battery",
                "on": { "face": "body.end" }, "entities": rect([0.0, 0.0], [141.0, 49.0]) }),
    );
    car.edit(
        "add_extrude",
        json!({ "part": "tray", "id": "pocket", "intent": "Room for the battery",
                "profile": "room", "distance_mm": 22, "operation": "cut",
                "direction": "reverse" }),
    );
    car.place("tray", "tray", [-150.0, 0.0, 48.0], [0.0; 3]);
    let battery = || {
        let order = car.put_together();
        let batteries = order["batteries"].as_array().unwrap();
        assert_eq!(batteries.len(), 1, "{order:#}");
        assert_eq!(batteries[0]["what"]["place"], "battery");
        batteries[0].clone()
    };
    let free = battery();
    assert_eq!(free["way"], json!([0.0, 0.0, 1.0]), "{free:#}");
    assert_eq!(free["by"], json!([]));
    car.part("lid", rect([0.0, 0.0], [150.0, 56.0]), 2.0);
    car.place("lid", "lid", [-150.0, 0.0, 72.0], [0.0; 3]);
    let shut = battery();
    let by = shut["by"].as_array().unwrap();
    assert_eq!(by.len(), 1, "{shut:#}");
    assert_eq!(by[0]["place"], "lid");
    car.run.stop();
}

/// What cannot be put in: its kind, its place, which bought part it is, and
/// the places in its way.
fn stuck(order: &Value) -> Vec<Value> {
    let findings = order["findings"].as_array().unwrap().iter();
    findings
        .map(|one| {
            let by = one["by"].as_array().unwrap().iter();
            let by: Vec<&Value> = by.map(|by| &by["place"]).collect();
            json!([one["kind"], one["what"]["place"], one["what"]["item"], by])
        })
        .collect()
}

/// ACW-159, "Done when": in a car with three planted mistakes exactly these
/// three are found, and moving the battery tray away from the screw takes its
/// finding away.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn three_mistakes_in_a_car_are_found_and_no_others() {
    let dir = tempfile::tempdir().unwrap();
    let car = Assembly::new(dir.path());
    car_with_mistakes(&car);
    assert_eq!(car.compared()["findings"], json!([]));
    let order = car.put_together();
    let screw = json!(["screw", "clamp", "screw[a]", ["tray"]]);
    let insert = json!(["insert", "bracket", "insert[a]", ["bracket"]]);
    let motor = json!(["part", "motor", null, ["pod"]]);
    assert_eq!(
        stuck(&order),
        [insert.clone(), screw.clone(), motor.clone()],
        "{order}"
    );
    assert_eq!(order["not_looked_at"], json!([]), "{order}");
    assert_eq!(
        ["screw_count", "insert_count", "part_count"].map(|count| &order[count]),
        [3, 3, 10]
    );
    // The head of the M3 button screw is 1.65 mm high (ISO 7380-1), on the
    // clamp's top at 11 mm. The tray's deck begins at 26 mm.
    let tool = &order["findings"][1]["tool"];
    let near = |value: &Value, mm: f64| {
        let got = value.as_f64().unwrap();
        assert!((got - mm).abs() < 0.01, "{got}, not {mm}: {tool}");
    };
    near(&tool["free_mm"], 13.35);
    for (i, mm) in [28.0, 0.0, 12.65].into_iter().enumerate() {
        near(&tool["from_mm"][i], mm);
    }
    near(&tool["at_mm"][0], 28.0);
    near(&tool["at_mm"][2], 27.0);

    // 30 mm further on, the clamp is beside the tray and its screw is free.
    // The clamp holds nothing then, which is no mistake of this kind.
    car.place("tray", "tray", [30.0, 0.0, 6.0], [0.0; 3]);
    let moved = car.put_together();
    assert_eq!(stuck(&moved), [insert.clone(), motor.clone()], "{moved}");
    // An undo finds it again, without a look at the shapes.
    let revision = &car.run.slices()["project"]["revision"];
    let undo = json!({ "based_on": revision });
    car.run.invoke("edit_undo", undo).unwrap();
    assert_eq!(stuck(&car.put_together()), [insert, screw, motor]);
    car.run.stop();
}

/// The text and the tool results of the last message of `request`.
fn heard(request: &ChatRequest) -> Vec<&str> {
    let parts = &request.messages.last().unwrap().parts;
    let said = parts.iter().filter_map(|part| match part {
        Part::Text(text) => Some(text.as_str()),
        Part::ToolResult(result) => Some(result.content.as_str()),
        _ => None,
    });
    said.collect()
}

/// ACW-232, "Done when": asked whether the car can be put together, the
/// assistant reads the three planted mistakes and no other, and after a build
/// that puts the tray over the screw that holds it, it reads which screw that
/// is before its last message.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_assistant_is_told_which_screw_no_key_reaches() {
    let dir = tempfile::tempdir().unwrap();
    let model = Arc::new(Scripted::new("scripted model", []));
    let car = Assembly::with(dir.path(), Some(model.clone()));
    car_with_mistakes(&car);
    car.put_together();
    let waits_for = |what: &Value| {
        let began = Instant::now();
        loop {
            let chat = car.run.slices()["chat"].clone();
            if chat["turn"].is_null() && chat["waiting"] == *what {
                break chat;
            }
            assert!(began.elapsed() < PATIENCE, "{chat}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };

    model.push(Script::reply(&["Let me look."]).calling("check_collisions", json!({})));
    model.push(Script::reply(&["No: three things cannot be put in."]));
    let ask = json!({ "text": "Can the car be put together?" });
    car.run.invoke("chat_send", ask).unwrap();
    waits_for(&Value::Null);
    let asked = model.requests();
    assert_eq!(asked.len(), 2);
    // The summary the turn starts with says so already.
    let summary = heard(&asked[0]).concat();
    assert_eq!(summary.matches("CANNOT_BE_PUT_IN").count(), 3, "{summary}");
    let answer: Value = serde_json::from_str(heard(&asked[1])[0]).unwrap();
    let told = &answer["measure"];
    let what = |part: &str, item: &str| json!({ "place": part, "part": part, "item": item });
    let by = |part: &str| json!([{ "place": part, "part": part }]);
    let found = told["stuck"].as_array().unwrap();
    assert_eq!(told["stuck_count"], 3, "{told}");
    let sides: Vec<[&Value; 3]> = (found.iter())
        .map(|one| [&one["kind"], &one["what"], &one["by"]])
        .collect();
    assert_eq!(
        sides,
        [
            [
                &json!("insert"),
                &what("bracket", "insert[a]"),
                &by("bracket")
            ],
            [&json!("screw"), &what("clamp", "screw[a]"), &by("tray")],
            [
                &json!("part"),
                &json!({ "place": "motor", "part": "motor" }),
                &by("pod")
            ],
        ],
        "{told}"
    );
    let free = found[1]["free_mm"].as_f64().unwrap();
    assert!((free - 13.35).abs() < 0.01, "{told}");
    assert_eq!(told["finding_count"], 0, "{told}");
    assert_eq!(told["not_looked_at_count"], 0, "{told}");

    // The user moves the tray away, and the assistant puts it back.
    car.place("tray", "tray", [30.0, 0.0, 6.0], [0.0; 3]);
    let home = json!({ "part": "tray", "place": "tray", "on": { "skeleton": "middle" },
                       "offset_mm": [0, 0, 6] });
    let plan = json!({
        "summary": "The tray under its clamp", "steps": ["Move the tray"],
        "assertions": [{ "id": "there", "kind": "position", "part": "tray", "axis": "X",
                         "min_mm": 39, "max_mm": 41 }]
    });
    model.push(Script::reply(&["The plan."]).calling("submit_plan", plan));
    model.push(Script::reply(&["Moving it."]).calling("place_part", home));
    model.push(Script::reply(&["Moved."]));
    model.push(Script::reply(&[
        "Moved. No key reaches the clamp's screw a: the tray is over it.",
    ]));
    let ask = json!({ "text": "Put the tray under its clamp." });
    car.run.invoke("chat_send", ask).unwrap();
    let planned = waits_for(&json!("approval"));
    let reply = &planned["plans"][0]["reply"];
    let yes = json!({ "plan": reply, "edited": null });
    car.run.invoke("chat_approve", yes).unwrap();
    let built = waits_for(&json!("review"));
    let checks = built["plans"][0]["verdict"]["checks"].as_array().unwrap();
    let order = checks.iter().find(|c| c["id"] == "assembly.order").unwrap();
    assert_eq!(order["status"], "warned", "{order}");
    let why = "no key reaches screw[a] in clamp: tray is in the way after 13.35 mm, and the key \
               needs ";
    let detail = order["detail"].as_str().unwrap();
    assert!(detail.starts_with(why), "{detail}");
    // It was told of the one its build brought about, and of no other.
    assert!(
        !detail.contains("bracket") && !detail.contains("motor"),
        "{detail}"
    );
    let asked = model.requests();
    assert_eq!(asked.len(), 6, "one reply more, for the warning");
    let verify = heard(&asked[5]).concat();
    assert!(
        verify.contains(&format!("assembly.order: warning ({detail})")),
        "{verify}"
    );
    let last = built["messages"].as_array().unwrap().last().unwrap();
    assert!(
        last["text"].as_str().unwrap().contains("No key reaches"),
        "{last}"
    );
    car.run.stop();
}

/// ACW-152: on a cut through the middle of a hole, the window measures the
/// floor below it, the hole itself, and the air to a lid that stands turned
/// over the block, all where the plane goes through them.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_lines_of_a_cut_are_measured_on_the_real_shapes() {
    let dir = tempfile::tempdir().unwrap();
    let car = Assembly::new(dir.path());
    let plate =
        json!([{ "id": "r", "rect": { "centre_mm": [0, 0], "length_mm": 30, "width_mm": 20 } }]);
    let hole = |part: &str, d_mm: f64, depth: Value| {
        car.edit(
            "add_hole",
            json!({ "part": part, "id": "hole", "intent": "For the screw", "kind": "plain",
                    "diameter_mm": d_mm, "on": { "face": "body.end" },
                    "at": [{ "id": "a", "at_mm": [4, 0] }], "depth_mm": depth }),
        );
    };
    car.part("block", plate.clone(), 10.0);
    hole("block", 5.0, json!(8));
    car.part("lid", plate, 3.0);
    hole("lid", 3.4, json!("through"));
    car.place("block", "block", [0.0; 3], [0.0; 3]);
    // Upside down, 0.3 mm above the block: its hole is over the block's again.
    car.place("lid", "lid", [0.0, 0.0, 13.3], [180.0, 0.0, 0.0]);

    let line = |face: &str, at: [f64; 3]| json!({ "face": face, "cut": { "at_mm": at, "normal_unit": [0, 1, 0] } });
    let answer = |mut input: Value, what: &str, refs: Value| {
        input["what"] = json!(what);
        input["refs"] = refs;
        let call = json!({ "tool": "measure_cut", "input": input });
        car.run.invoke("read_call", call).unwrap()
    };
    let near = |answer: &Value, key: &str, mm: f64| {
        let got = answer["measure"][key].as_f64().unwrap_or(f64::NAN);
        assert!(
            (got - mm).abs() < 1e-6,
            "{key} is {got}, not {mm}: {answer}"
        );
    };

    let alone = json!({ "part": "block" });
    let wall = line("hole[a].wall", [1.5, 0.0, 6.0]);
    let below = line("body.start", [4.0, 0.0, 0.0]);
    let floor = answer(alone.clone(), "distance", json!([below, wall]));
    near(&floor, "distance_mm", 2.0);
    near(
        &answer(alone.clone(), "length", json!([wall])),
        "length_mm",
        8.0,
    );
    let sides = json!([wall, line("hole[a].wall", [6.5, 0.0, 6.0])]);
    near(&answer(alone, "distance", sides), "distance_mm", 5.0);

    // Between the two where they stand: the lid's top as modeled looks down.
    let both = json!({ "part": "block", "place": "block", "to_part": "lid", "to_place": "lid" });
    let air = json!([
        line("body.end", [-9.0, 0.0, 10.0]),
        line("body.end", [-9.0, 0.0, 10.3])
    ]);
    near(&answer(both.clone(), "distance", air), "distance_mm", 0.3);
    // The lid's hole is 0.8 mm narrower on each side, and 0.3 mm above.
    let walls = json!([wall, line("hole[a].wall", [2.3, 0.0, 11.0])]);
    let nearest = f64::hypot(0.8, 0.3);
    near(&answer(both, "distance", walls), "distance_mm", nearest);
    car.run.stop();
}

/// ACW-121, "Done when": a nose on a bulkhead shares four pins and a tongue
/// with it, on an upright plane and turned. The axes of both sides' holes are
/// one, and so are the sides of the tongue and of its pocket. They stay so when
/// the wheelbase, the height of the nose and one of the holes change, each in
/// one undo step.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_two_sides_of_an_interface_meet_on_the_real_shapes() {
    let dir = tempfile::tempdir().unwrap();
    let car = Assembly::new(dir.path());
    let plate = |length: i32, width: i32| {
        json!([{ "id": "r", "rect": {
            "centre_mm": [0, 0], "length_mm": length, "width_mm": width } }])
    };
    for (name, value) in [("wheelbase", "300 mm"), ("nose_z", "5 mm")] {
        car.edit("set_parameter", json!({ "name": name, "value": value }));
    }
    for (name, back) in [("bulkhead_back", 5), ("bulkhead_front", 0)] {
        let offset = json!({ "expr": format!("wheelbase / 2 - {back} mm") });
        car.edit(
            "set_skeleton",
            json!({ "name": name, "plane": { "plane": "YZ", "offset_mm": offset } }),
        );
    }
    let holes = |a: [i32; 2]| {
        json!([{ "id": "a", "at_mm": a }, { "id": "b", "at_mm": [15, -8] },
               { "id": "c", "at_mm": [15, 8] }, { "id": "d", "at_mm": [-15, 8] }])
    };
    car.edit(
        "set_interface",
        json!({ "name": "nose_joint", "on": { "skeleton": "bulkhead_front" },
                "at_mm": [0, { "expr": "nose_z" }], "turn_deg": 30, "holes": holes([-15, -8]),
                "joint": { "kind": "pins", "diameter_mm": 4, "length_mm": 3, "fit": "sliding" },
                "outline": { "length_mm": 20, "width_mm": 8, "corner_radius_mm": 2 } }),
    );
    car.part("bulkhead", plate(90, 80), 5.0);
    car.edit(
        "place_part",
        json!({ "part": "bulkhead", "on": { "skeleton": "bulkhead_back" },
                "anchor": { "axis": "Z" } }),
    );
    car.part("nose", plate(40, 26), 30.0);
    for (part, side, face) in [
        ("bulkhead", "base", "body.end"),
        ("nose", "attached", "body.start"),
    ] {
        let take = |more: Value| {
            let mut input = json!({ "part": part, "interface": "nose_joint", "side": side,
                                    "intent": "Where the nose meets the bulkhead" });
            let all = input.as_object_mut().unwrap();
            all.extend(more.as_object().unwrap().clone());
            car.edit("apply_interface", input)
        };
        take(json!({ "id": "pins", "on": { "face": face } }));
        take(json!({ "id": "shape", "item": "outline", "on": { "face": face } }));
    }
    // The nose's tongue goes 1 mm into the bulkhead's pocket.
    let deep = |part: &str, operation: &str, direction: &str| {
        car.edit(
            "add_extrude",
            json!({ "part": part, "id": "tongue", "intent": "Keeps the nose from turning",
                    "profile": "shape", "distance_mm": 1, "operation": operation,
                    "direction": direction }),
        );
    };
    deep("bulkhead", "cut", "reverse");
    deep("nose", "add", "normal");

    let between = |what: &str, a: &str, b: &str| -> f64 {
        let input = json!({ "part": "bulkhead", "place": "bulkhead", "to_part": "nose",
                            "to_place": "nose", "what": what,
                            "refs": [{ "face": a }, { "face": b }] });
        let call = json!({ "tool": "measure", "input": input });
        let answer = car.run.invoke("read_call", call).unwrap();
        answer["measure"]["distance_mm"]
            .as_f64()
            .unwrap_or_else(|| panic!("{a} to {b}: {answer}"))
    };
    let meet = |when: &str| {
        for id in ["a", "b", "c", "d"] {
            let (hole, pin) = (format!("pins[{id}].wall"), format!("pins[{id}].outer"));
            let off = between("axis_distance", &hole, &pin);
            assert!(off < 1e-6, "{when}: {id} is {off} mm off");
        }
        for side in ["north", "east", "south_west"] {
            let side = format!("tongue.side[o.{side}]");
            let off = between("distance", &side, &side);
            assert!(off < 1e-6, "{when}: {side} is {off} mm off");
        }
    };
    meet("as built");
    let off = between("axis_distance", "pins[b].wall", "pins[c].outer");
    assert!((off - 16.0).abs() < 1e-6, "two holes are {off} mm apart");

    // An edit's whole answer: its measurements do not say what it reaches.
    let edit = |tool: &str, input: Value| -> Value {
        let based_on = car.run.slices()["project"]["revision"].clone();
        let call = json!({ "tool": tool, "input": input, "label": tool, "based_on": based_on });
        let done = car.run.invoke("edit_call", call).unwrap()["result"].clone();
        assert_eq!(done["ok"], true, "{done}");
        done
    };
    // Nothing of the two parts moved against the other, so neither is built
    // again: both move along.
    let longer = edit(
        "set_parameter",
        json!({ "name": "wheelbase", "value": "330 mm" }),
    );
    assert_eq!(longer["affected"], json!([]), "{longer}");
    assert_eq!(longer["moves"].as_array().unwrap().len(), 2, "{longer}");
    meet("with a longer wheelbase");
    // The nose goes up, and the bulkhead's holes and pocket with it.
    let higher = edit(
        "set_parameter",
        json!({ "name": "nose_z", "value": "11 mm" }),
    );
    assert_eq!(higher["affected"], json!(["bulkhead"]), "{higher}");
    assert_eq!(higher["rebuilt"], json!(["bulkhead"]), "{higher}");
    meet("with a higher nose");
    // One hole of the pattern moves in both.
    let moved = edit(
        "set_interface",
        json!({ "name": "nose_joint", "holes": holes([-12, -7]) }),
    );
    assert_eq!(moved["affected"], json!(["bulkhead", "nose"]), "{moved}");
    assert_eq!(moved["rebuilt"], json!(["bulkhead", "nose"]), "{moved}");
    meet("with a moved hole");
    let apart = |mm: f64| {
        let off = between("axis_distance", "pins[a].wall", "pins[b].outer");
        assert!((off - mm).abs() < 1e-6, "a and b are {off} mm apart");
    };
    apart(27.0_f64.hypot(1.0));
    let revision = car.run.slices()["project"]["revision"].clone();
    car.run
        .invoke("edit_undo", json!({ "based_on": revision }))
        .unwrap();
    apart(30.0);
    meet("after undo");
    assert_eq!(car.compared()["findings"], json!([]));
    car.run.stop();
}

/// ACW-234, "Done when": a lid and a box share a snap fit through an
/// interface, and a wider hook in the interface changes both in one undo step.
/// The barbs spring into the walls and leave the fit's play on each hand.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_lid_snaps_into_its_box_with_hooks_of_any_width() {
    let dir = tempfile::tempdir().unwrap();
    let car = Assembly::new(dir.path());
    let rim = json!({ "plane": "XY", "offset_mm": 40 });
    car.edit("set_skeleton", json!({ "name": "rim", "plane": rim }));
    let places = json!([{ "id": "left", "at_mm": [-37, 0], "toward_deg": 180 },
                        { "id": "right", "at_mm": [37, 0] }]);
    let hooks = |width: i32| {
        json!({ "kind": "snap_fit", "length_mm": 15, "width_mm": width, "undercut_mm": 1.2,
                "use": "repeated", "fit": "sliding" })
    };
    car.edit(
        "set_interface",
        json!({ "name": "lid_snap", "on": { "skeleton": "rim" }, "holes": places,
                "joint": hooks(6) }),
    );
    let plate = |height: f64, part: &str| car.part(part, rect([0.0, 0.0], [80.0, 50.0]), height);
    plate(40.0, "box");
    car.edit(
        "add_shell",
        json!({ "part": "box", "id": "hollow", "intent": "Open at the top",
                "open": [{ "face": "body.end" }], "thickness_mm": 3 }),
    );
    car.place("box", "box", [0.0; 3], [0.0; 3]);
    plate(3.0, "lid");
    for (part, side, id, face) in [
        ("box", "base", "catches", "body.end"),
        ("lid", "attached", "hooks", "body.start"),
    ] {
        car.edit(
            "apply_interface",
            json!({ "part": part, "interface": "lid_snap", "side": side, "id": id,
                    "on": { "face": face }, "intent": "They hold the lid on the box" }),
        );
    }

    let between = |a: [&str; 2], b: [&str; 2]| -> f64 {
        let input = json!({ "part": a[0], "place": a[0], "to_part": b[0], "to_place": b[0],
                            "what": "distance", "refs": [{ "face": a[1] }, { "face": b[1] }] });
        let call = json!({ "tool": "measure", "input": input });
        let answer = car.run.invoke("read_call", call).unwrap();
        answer["measure"]["distance_mm"].as_f64().unwrap()
    };
    // A sliding fit leaves 0.2 mm between the arm and the catch.
    let snaps = |width: f64| {
        for id in ["left", "right"] {
            let hook = |face: &str| format!("hooks[{id}].{face}");
            let catch = |face: &str| format!("catches[{id}].{face}");
            let near = |a: [&str; 2], b: [&str; 2], mm: f64| {
                let is = between(a, b);
                assert!((is - mm).abs() < 1e-6, "{a:?} to {b:?}: {is}, not {mm}");
            };
            let (left, right) = (hook("side[left]"), hook("side[right]"));
            near(["lid", &left], ["lid", &right], width);
            for (of_hook, of_catch) in [
                (left, "side[left]"),
                (right, "side[right]"),
                (hook("under"), "side[back]"),
            ] {
                near(["lid", &of_hook], ["box", &catch(of_catch)], 0.2);
            }
        }
        assert_eq!(car.compared()["findings"], json!([]), "{width} mm");
        let order = car.put_together();
        assert_eq!(order["findings"], json!([]), "{order}");
        assert_eq!(order["not_looked_at"], json!([]), "{order}");
    };
    snaps(6.0);

    let revision = || car.run.slices()["project"]["revision"].clone();
    let steps = || {
        car.run.slices()["history"]["undo"]
            .as_array()
            .unwrap()
            .len()
    };
    let before = steps();
    let input = json!({ "name": "lid_snap", "joint": hooks(9) });
    let call = json!({ "tool": "set_interface", "input": input, "label": "Wider hooks",
                       "based_on": revision() });
    let wider = car.run.invoke("edit_call", call).unwrap()["result"].clone();
    assert_eq!(wider["rebuilt"], json!(["box", "lid"]), "{wider}");
    assert_eq!(steps(), before + 1);
    snaps(9.0);
    let undo = json!({ "based_on": revision() });
    car.run.invoke("edit_undo", undo).unwrap();
    snaps(6.0);
    car.run.stop();
}

/// The other joints of parts that come apart again (ACW-234, F-507): each has
/// room for its other side, and the upper part comes off a tail against the
/// way it points, and off a tongue that only lines up straight upward.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_part_slides_on_along_its_interface_and_comes_off_again() {
    let dir = tempfile::tempdir().unwrap();
    let car = Assembly::new(dir.path());
    let top = json!({ "plane": "XY", "offset_mm": 20 });
    car.edit("set_skeleton", json!({ "name": "top", "plane": top }));
    let kinds = [
        ("dovetail", json!({ "depth_mm": 4 }), [0.0, -1.0, 0.0]),
        (
            "slide_catch",
            json!({ "depth_mm": 3, "width_mm": 6 }),
            [0.0, -1.0, 0.0],
        ),
        ("v_guide", json!({ "width_mm": 6 }), [0.0, 0.0, 1.0]),
    ];
    // Three pairs beside each other.
    for (i, (kind, size, _)) in kinds.iter().enumerate() {
        let x = 200.0 * i as f64;
        let mut joint = json!({ "kind": kind, "length_mm": 25, "fit": "sliding" });
        let size = size.as_object().unwrap().clone();
        joint.as_object_mut().unwrap().extend(size);
        // Two rails with a ridge each, as close beside each other as the app
        // lets them.
        let mut places = vec![json!({ "id": "a", "at_mm": [-20, 0], "toward_deg": 90 })];
        if *kind == "slide_catch" {
            places.push(json!({ "id": "b", "at_mm": [3.464, 0], "toward_deg": 90 }));
        }
        car.edit(
            "set_interface",
            json!({ "name": kind, "on": { "skeleton": "top" }, "at_mm": [x, 0], "joint": joint,
                    "holes": places }),
        );
        for (half, side, face) in [
            ("below", "base", "body.end"),
            ("above", "attached", "body.start"),
        ] {
            let part = format!("{kind}_{half}");
            car.part(&part, rect([0.0, 0.0], [60.0, 40.0]), 20.0);
            if side == "base" {
                car.place(&part, &part, [x, 0.0, 0.0], [0.0; 3]);
            }
            car.edit(
                "apply_interface",
                json!({ "part": part, "interface": kind, "side": side, "id": "joint",
                        "on": { "face": face }, "intent": "They slide together" }),
            );
        }
    }
    let met = car.compared();
    assert_eq!(met["findings"], json!([]));
    assert_eq!(met["touching"].as_array().unwrap().len(), 3, "{met}");
    // Each ridge has its groove for itself, with the fit's play at both ends.
    // The two faces look at each other, so one's start is at the other's end.
    for (id, below, above) in [
        ("a", "start", "end"),
        ("a", "end", "start"),
        ("b", "start", "end"),
        ("b", "end", "start"),
    ] {
        let face = |role: &str| json!({ "face": format!("joint_catch[{id}].{role}") });
        let input = json!({ "part": "slide_catch_below", "place": "slide_catch_below",
                            "to_part": "slide_catch_above", "to_place": "slide_catch_above",
                            "what": "distance", "refs": [face(below), face(above)] });
        let call = json!({ "tool": "measure", "input": input });
        let answer = car.run.invoke("read_call", call).unwrap();
        let mm = answer["measure"]["distance_mm"].as_f64();
        assert!(
            mm.is_some_and(|mm| (mm - 0.2).abs() < 1e-6),
            "{id} {below}: {answer}"
        );
    }
    let order = car.put_together();
    assert_eq!(order["findings"], json!([]), "{order}");
    assert_eq!(order["not_looked_at"], json!([]), "{order}");
    for (kind, _, way) in kinds {
        let half = |step: &Value, half: &str| step["parts"][0]["part"] == format!("{kind}_{half}");
        let steps = order["steps"].as_array().unwrap();
        let off = steps
            .iter()
            .find(|step| half(step, "below") || half(step, "above"))
            .unwrap_or_else(|| panic!("{kind} never comes apart: {order}"));
        // The lower part goes the other way.
        let sign = if half(off, "above") { 1.0 } else { -1.0 };
        for (i, along) in way.into_iter().enumerate() {
            let is = off["way"][i].as_f64().unwrap() * sign;
            assert!((is - along).abs() < 1e-6, "{kind}: {off}");
        }
    }
    car.run.stop();
}

fn rect(centre: [f64; 2], size: [f64; 2]) -> Value {
    json!([{ "id": "r", "rect": { "centre_mm": centre, "length_mm": size[0], "width_mm": size[1] } }])
}

/// A tub under a lid, with three mistakes:
///
/// - a clamp holds the battery tray's rim down, and the tray's deck covers
///   the clamp's screw;
/// - a bracket has a roof over its own heat insert;
/// - a motor is wider than the opening of the pod around it.
///
/// The rest is as it should be: the lid's screws go into the inserts of two
/// posts, and a bearing sits in its seat.
fn car_with_mistakes(car: &Assembly) {
    let one = |x: f64, y: f64| json!([{ "id": "a", "at_mm": [x, y] }]);

    car.part("tub", rect([0.0, 0.0], [200.0, 100.0]), 40.0);
    car.edit(
        "add_sketch",
        json!({ "part": "tub", "id": "inside", "intent": "Room for the parts",
                "on": { "face": "body.end" }, "entities": rect([0.0, 0.0], [190.0, 90.0]) }),
    );
    car.edit(
        "add_extrude",
        json!({ "part": "tub", "id": "room", "intent": "Room for the parts", "profile": "inside",
                "distance_mm": 34, "direction": "reverse", "operation": "cut" }),
    );
    let thread = json!({ "kind": "plain", "diameter_mm": 2.6, "depth_mm": "through" });
    car.hole("tub", "thread", "room.end", one(28.0, 0.0), thread);

    car.part("tray", rect([50.0, 0.0], [20.0, 40.0]), 3.0);
    car.block("tray", "wall", "body.end", [45.0, 0.0], [2.0, 40.0], 17.0);
    car.block("tray", "deck", "wall.end", [40.0, 0.0], [40.0, 40.0], 2.0);

    car.part("clamp", rect([28.0, 0.0], [16.0, 20.0]), 3.0);
    car.block("clamp", "lip", "body.end", [31.5, 0.0], [23.0, 20.0], 2.0);
    let m3 = json!({ "kind": "clearance", "size": "M3", "depth_mm": "through" });
    car.hole("clamp", "hole", "lip.end", one(28.0, 0.0), m3.clone());
    let screw = |length: f64| json!({ "kind": "screw", "style": "button_head", "size": "M3", "length_mm": length });
    car.bought("clamp", "screw", "lip.end", "hole", screw(10.0));

    let insert = json!({ "kind": "heat_insert", "size": "M3" });
    car.part("bracket", rect([0.0, 0.0], [30.0, 20.0]), 10.0);
    car.hole("bracket", "seat", "body.end", one(5.0, 0.0), insert.clone());
    car.bought("bracket", "insert", "body.end", "seat", insert.clone());
    car.block(
        "bracket",
        "wall",
        "body.end",
        [-13.0, 0.0],
        [4.0, 20.0],
        25.0,
    );
    car.block("bracket", "roof", "wall.end", [0.0, 0.0], [30.0, 20.0], 3.0);

    car.part("pod", rect([0.0, 0.0], [30.0, 30.0]), 36.0);
    let round = |d: f64| json!({ "kind": "plain", "diameter_mm": d, "depth_mm": 33 });
    car.hole("pod", "room", "body.end", one(0.0, 0.0), round(22.0));
    car.edit(
        "add_sketch",
        json!({ "part": "pod", "id": "rim", "intent": "Holds the motor in", "on": { "face": "body.end" },
                "entities": [{ "id": "out", "circle": { "centre_mm": [0, 0], "d_mm": 28 } },
                             { "id": "in", "circle": { "centre_mm": [0, 0], "d_mm": 12 } }] }),
    );
    car.edit(
        "add_extrude",
        json!({ "part": "pod", "id": "cap", "intent": "Holds the motor in", "profile": "rim",
                "distance_mm": 3, "operation": "add" }),
    );
    let motor = json!([{ "id": "can", "circle": { "centre_mm": [0, 0], "d_mm": 20 } }]);
    car.part("motor", motor, 30.0);

    car.part("post", rect([0.0, 0.0], [12.0, 12.0]), 54.0);
    car.hole("post", "seat", "body.end", one(0.0, 0.0), insert.clone());
    car.bought("post", "insert", "body.end", "seat", insert);
    car.part("lid", rect([0.0, 0.0], [200.0, 100.0]), 3.0);
    let ends = json!([{ "id": "l", "at_mm": [-85, 30] }, { "id": "r", "at_mm": [85, -30] }]);
    car.hole("lid", "holes", "body.end", ends, m3);
    car.bought("lid", "screws", "body.end", "holes", screw(8.0));

    car.part("upright", rect([0.0, 0.0], [30.0, 30.0]), 12.0);
    let bearing = json!({ "kind": "bearing", "size": "608-2RS" });
    let seat = json!({ "kind": "bearing_seat", "size": "608" });
    car.hole("upright", "seat", "body.end", one(0.0, 0.0), seat);
    car.bought("upright", "bearing", "body.end", "seat", bearing);

    for (place, part, at) in [
        ("tub", "tub", [0.0, 0.0, 0.0]),
        ("tray", "tray", [0.0, 0.0, 6.0]),
        ("clamp", "clamp", [0.0, 0.0, 6.0]),
        ("bracket", "bracket", [-60.0, 0.0, 6.0]),
        ("pod", "pod", [-20.0, 0.0, 6.0]),
        ("motor", "motor", [-20.0, 0.0, 10.0]),
        ("post_l", "post", [-85.0, 30.0, 6.0]),
        ("post_r", "post", [85.0, -30.0, 6.0]),
        ("lid", "lid", [0.0, 0.0, 60.0]),
        ("upright", "upright", [-50.0, 30.0, 6.0]),
    ] {
        car.place(place, part, at, [0.0; 3]);
    }
}

/// A floor of 300 x 100 x 8 mm with 16 screw holes and rounded edges.
fn floor(car: &Assembly) {
    car.part(
        "floor",
        json!([{ "id": "r", "rect": { "centre_mm": [0, 0], "length_mm": 300, "width_mm": 100,
                                      "corner_radius_mm": 8 } }]),
        8.0,
    );
    let at: Vec<Value> = (0..16)
        .map(|n| {
            let (x, y) = (
                f64::from(n % 8) * 35.0 - 122.5,
                if n < 8 { -40 } else { 40 },
            );
            json!({ "id": format!("h{n}"), "at_mm": [x, y] })
        })
        .collect();
    car.edit(
        "add_hole",
        json!({ "part": "floor", "id": "holes", "intent": "For the screws", "kind": "clearance",
                "size": "M3", "on": { "face": "body.end" }, "at": at, "depth_mm": "through" }),
    );
    car.edit(
        "add_standard_part",
        json!({ "part": "floor", "id": "screws", "intent": "They hold the beams", "kind": "screw",
                "style": "button_head", "size": "M3", "length_mm": 12, "on": { "face": "body.end" },
                "at": { "hole": "holes" } }),
    );
}

/// A wheel of 60 mm with a bearing seat's step, five holes and a rounded
/// tread.
fn wheel(car: &Assembly) {
    car.part(
        "wheel",
        json!([{ "id": "tire", "circle": { "centre_mm": [0, 0], "d_mm": 60 } },
               { "id": "bore", "circle": { "centre_mm": [0, 0], "d_mm": 12 } }]),
        20.0,
    );
    let at: Vec<Value> = (0..5)
        .map(|n| {
            let (y, x) = (f64::from(n) * 72.0).to_radians().sin_cos();
            json!({ "id": format!("h{n}"), "at_mm": [18.0 * x, 18.0 * y] })
        })
        .collect();
    car.edit(
        "add_hole",
        json!({ "part": "wheel", "id": "spokes", "intent": "Less weight", "kind": "plain",
                "diameter_mm": 9, "on": { "face": "body.end" }, "at": at, "depth_mm": "through" }),
    );
    car.edit(
        "add_fillet",
        json!({ "part": "wheel", "id": "tread", "intent": "It rolls over edges", "radius_mm": 3,
                "edges": [{ "id": "out", "edge": ["body.side[tire]", "body.end"] },
                          { "id": "in", "edge": ["body.side[tire]", "body.start"] }] }),
    );
}

/// What a wheel stands on: a block with an axle's bore.
fn upright(car: &Assembly) {
    car.part(
        "upright",
        json!([{ "id": "r", "rect": { "centre_mm": [0, 0], "length_mm": 24, "width_mm": 30,
                                      "corner_radius_mm": 4 } },
               { "id": "bore", "circle": { "centre_mm": [0, 0], "d_mm": 8 } }]),
        10.0,
    );
}

/// A beam across the floor, 1 mm above it.
fn beam(car: &Assembly) {
    car.part(
        "beam",
        json!([{ "id": "r", "rect": { "centre_mm": [0, 0], "length_mm": 8, "width_mm": 60,
                                      "corner_radius_mm": 3 } }]),
        12.0,
    );
}

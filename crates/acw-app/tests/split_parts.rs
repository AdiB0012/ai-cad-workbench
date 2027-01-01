//! A chassis that is longer than the plate of its printer, printed in pieces
//! on the real geometry worker (F-803, F-507, AC-08; architecture, "Split
//! parts"): one click cuts it, each piece fits the plate with its joints and
//! its number, and an edit of the whole chassis reaches the pieces in the
//! same step.
//!
//! The tests need the geometry worker's Python in `ACW_PYTHON`, as those of
//! `rebuild.rs` do. Where the planner cuts a part is tested in
//! `acw-tools/src/split/plan.rs`, what the kernel makes of a cut in
//! `workers/tests/test_cut_piece.py`.

// Tests may unwrap (.claude/rules/rust.md).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use acw_app::geometry::{session, worker_spec};
use acw_app::splitting::SplitMode;
use acw_app::turn::Halt;
use acw_app::workbench::{EditCall, EditResult, MeshState, Slices, Workbench};
use acw_checks::{Check, Status};
use serde_json::{Value, json};

const AT: &str = "2026-12-30T10:00:00Z";
const WHOLE: &str = "chassis";

/// An open project of its own, made for PETG on a P1S.
struct App {
    wb: Workbench,
    root: PathBuf,
    _dir: tempfile::TempDir,
}

impl App {
    fn new() -> Self {
        let python = std::env::var_os("ACW_PYTHON").expect("set ACW_PYTHON to the worker's Python");
        let mut spec = worker_spec(PathBuf::from(python), None);
        // The first rebuild waits for the kernel to load.
        spec.call_limit = Duration::from_secs(180);
        let (_, make) = session(spec, 1, Halt::default());
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("car");
        let mut wb = Workbench::new();
        wb.set_geometry(make);
        wb.create(&root, AT).unwrap();
        wb.publish();
        let mut app = Self {
            wb,
            root,
            _dir: dir,
        };
        let target = json!({ "printer": "bambu-lab-p1s", "material": "petg" });
        // The user's own click confirms it.
        let made = app.wb.edit("set_target", &target, "Target", true, 0, AT);
        assert!(made.unwrap().ok);
        app.wb.publish();
        app
    }

    fn revision(&self) -> u64 {
        self.wb.snapshot().slices.project.unwrap().revision
    }

    fn try_edit(&mut self, calls: &[(&str, Value)]) -> EditResult {
        let calls: Vec<EditCall> = calls
            .iter()
            .map(|(tool, input)| EditCall {
                tool: (*tool).to_string(),
                input: input.clone(),
            })
            .collect();
        let based_on = self.revision();
        let done = self.wb.edit_all(&calls, "Edit", based_on, AT).unwrap();
        self.wb.publish();
        done
    }

    /// One change of the user's, in one step.
    fn make(&mut self, calls: &[(&str, Value)]) -> EditResult {
        let done = self.try_edit(calls);
        assert!(done.ok, "{:?}", done.error);
        done
    }

    /// What the window shows once every part is rebuilt and checked.
    fn settle(&mut self) -> Slices {
        let started = Instant::now();
        self.wb.publish();
        while self.wb.build_view() || self.wb.build_checks() {
            self.wb.publish();
            assert!(started.elapsed() < Duration::from_secs(300));
        }
        self.wb.publish();
        let slices = self.wb.snapshot().slices;
        for mesh in &slices.meshes {
            let state = (mesh.state, &mesh.error);
            assert_eq!(state, (MeshState::Ready, &None), "{}", mesh.part);
        }
        slices
    }

    /// A tool that is a step of its own, with the click that confirms it.
    fn alone(&mut self, tool: &str, input: Value) -> EditResult {
        let based_on = self.revision();
        let done = self.wb.edit(tool, &input, "Edit", true, based_on, AT);
        self.wb.publish();
        done.unwrap()
    }

    fn undo(&mut self) {
        let based_on = self.revision();
        self.wb.undo(based_on, AT).unwrap();
        self.wb.publish();
    }

    fn volume(&mut self, part: &str) -> f64 {
        let found = self.read("mass_properties", json!({ "part": part }));
        found["volume_mm3"].as_f64().unwrap()
    }

    /// The box round a face of `part`, or round all of it.
    fn bbox(&mut self, part: &str, face: Option<&str>) -> [[f64; 3]; 2] {
        let mut input = json!({ "part": part, "what": "bbox" });
        if let Some(face) = face {
            input["refs"] = json!([{ "face": face }]);
        }
        let found = self.read("measure", input)["bbox_mm"].take();
        ["min", "max"].map(|corner| serde_json::from_value(found[corner].clone()).unwrap())
    }

    fn read(&mut self, tool: &str, input: Value) -> Value {
        let answer = self.wb.read(tool, &input, AT).unwrap();
        assert!(answer.ok, "{input}: {:?}", answer.error);
        Value::Object(answer.measure)
    }
}

/// A trough 486 mm long, 130 mm wide and 32 mm high, with walls of 6 mm, and
/// four holes for a motor plate round its middle.
fn chassis() -> App {
    let mut app = App::new();
    app.make(&[
        ("create_part", json!({ "part": WHOLE, "name": "Chassis" })),
        (
            "set_parameter",
            json!({ "name": "wall", "value": "6 mm" }),
        ),
        (
            "set_parameter",
            json!({ "name": "length", "value": "486 mm" }),
        ),
        (
            "add_sketch",
            json!({ "part": WHOLE, "id": "outline", "intent": "The room for the electronics",
                "on": { "plane": "XY" }, "entities": [
                    { "id": "floor", "rect": { "centre_mm": [{ "expr": "length / 2" }, 0], "length_mm": { "expr": "length" }, "width_mm": 130 } }] }),
        ),
        (
            "add_extrude",
            json!({ "part": WHOLE, "id": "tub", "intent": "The chassis", "profile": "outline",
                "distance_mm": 32, "operation": "new" }),
        ),
        (
            "add_shell",
            json!({ "part": WHOLE, "id": "hollow", "intent": "Open at the top",
                "open": [{ "face": "tub.end" }], "thickness_mm": { "expr": "wall" } }),
        ),
        (
            "add_hole",
            json!({ "part": WHOLE, "id": "motor", "intent": "Holds the motor plate",
                "on": { "face": "tub.start" }, "kind": "plain", "diameter_mm": 3.4,
                "at": [
                    { "id": "a", "at_mm": [{ "expr": "length / 2 - 10 mm" }, -20] },
                    { "id": "b", "at_mm": [{ "expr": "length / 2 + 10 mm" }, -20] },
                    { "id": "c", "at_mm": [{ "expr": "length / 2 - 10 mm" }, 20] },
                    { "id": "d", "at_mm": [{ "expr": "length / 2 + 10 mm" }, 20] }] }),
        ),
    ]);
    app
}

fn split(app: &mut App) -> EditResult {
    app.make(&[("split_part", json!({ "part": WHOLE }))])
}

fn part_ids(slices: &Slices) -> Vec<&str> {
    slices.parts.iter().map(|part| part.id.as_str()).collect()
}

fn codes(done: &EditResult) -> Vec<&str> {
    done.warnings.iter().map(|w| w.code.as_str()).collect()
}

/// Done when (AC-08): one click cuts the chassis into pieces that fit the
/// plate, joined and numbered, and the cut leaves the motor's holes alone.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn one_click_cuts_a_chassis_into_pieces_that_fit() {
    let mut app = chassis();
    let whole = app.volume(WHOLE);
    let started = Instant::now();
    let made = split(&mut app);
    // NF-01 leaves a tool of this kind a few seconds.
    assert!(started.elapsed() < Duration::from_secs(20));
    let measure = Value::Object(made.measure.clone());
    let pieces = measure["pieces"].as_array().unwrap();
    assert_eq!(pieces.len(), 2);
    for piece in pieces {
        assert_eq!(piece["fits"], true, "{piece}");
        assert!(piece["numbered"].is_string(), "{piece}");
        for mm in piece["size_mm"].as_array().unwrap() {
            assert!(mm.as_f64().unwrap() <= 256.0, "{piece}");
        }
    }
    assert_eq!(measure["cuts"].as_array().unwrap().len(), 1);
    assert_eq!(measure["joints"][0]["kind"], "pins");
    assert_eq!(codes(&made), ["FIT_UNCALIBRATED"; 2]);

    let slices = app.settle();
    let pin = "chassis_joint_1_2_pin";
    assert_eq!(part_ids(&slices), [WHOLE, "chassis_1", "chassis_2", pin]);
    // Together they are the chassis, but for the pin holes and the numbers.
    let [one, two] = ["chassis_1", "chassis_2"].map(|id| app.volume(id));
    let taken = whole - one - two;
    assert!((50.0..800.0).contains(&taken), "{taken}");
    // The holes for the pins lie on one line (within 0.3 mm of each other in
    // print; here to the last digit that is shown).
    for n in 1..=3 {
        let at = |app: &mut App, id: &str, side: &str| {
            let face = format!("chassis_joint_1_2_holes_{side}[p{n}].wall");
            let [low, high] = app.bbox(id, Some(&face));
            [1, 2].map(|i| f64::midpoint(low[i], high[i]))
        };
        let (a, b) = (
            at(&mut app, "chassis_1", "a"),
            at(&mut app, "chassis_2", "b"),
        );
        assert!(
            a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6),
            "{a:?} {b:?}"
        );
    }
}

/// An edit of the chassis is in its pieces in the same step, one step back
/// takes it out of all of them, and the joints follow the cut (F-804).
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn an_edit_of_the_chassis_reaches_its_pieces_and_their_joints() {
    let mut app = chassis();
    split(&mut app);
    let was = ["chassis_1", "chassis_2"].map(|id| app.volume(id));

    // A hole far from the cut changes the piece it is in and no joint.
    let vent = json!({ "part": WHOLE, "id": "vent", "intent": "Lets the motor breathe",
        "on": { "face": "tub.start" }, "kind": "plain", "diameter_mm": 20,
        "at": [{ "id": "a", "at_mm": [60, 0] }] });
    let done = app.make(&[("add_hole", vent)]);
    assert_eq!(codes(&done), [""; 0], "{:?}", done.warnings);
    let bored = std::f64::consts::PI * 100.0 * 6.0;
    let now = ["chassis_1", "chassis_2"].map(|id| app.volume(id));
    assert!((was[0] - now[0] - bored).abs() < 0.01, "{was:?} {now:?}");
    assert!((was[1] - now[1]).abs() < 1e-6, "{was:?} {now:?}");

    // A thicker wall makes another face at the cut, so the pins move.
    let pins = |app: &mut App| app.bbox("chassis_1", Some("chassis_joint_1_2_holes_a[p1].wall"));
    let stood = pins(&mut app);
    let revision = app.revision();
    let done = app.make(&[("set_parameter", json!({ "name": "wall", "value": "8 mm" }))]);
    assert_eq!(app.revision(), revision + 1);
    assert!(
        codes(&done).contains(&"JOINT_PLACED_ANEW"),
        "{:?}",
        done.warnings
    );
    assert_ne!(pins(&mut app), stood);
    app.settle();
    app.undo();
    assert_eq!(pins(&mut app), stood);
    app.settle();

    // A chassis that ends before the cut leaves its second piece empty.
    let refused = app.try_edit(&[(
        "set_parameter",
        json!({ "name": "length", "value": "200 mm" }),
    )]);
    let error = refused.error.unwrap();
    assert_eq!(error.part.as_deref(), Some(WHOLE), "{error:?}");
}

/// The pieces are in the project's files, and the split is taken back in one
/// step.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_split_lasts_in_the_files_until_it_is_taken_back() {
    let mut app = chassis();
    let whole = app.volume(WHOLE);
    split(&mut app);
    let pieces = ["chassis_1", "chassis_2"].map(|id| app.volume(id));
    app.settle();
    app.wb.close().unwrap();
    app.wb.open(&app.root, AT).unwrap();
    app.settle();
    assert_eq!(["chassis_1", "chassis_2"].map(|id| app.volume(id)), pieces);

    // A piece goes with the split, not on its own.
    let refused = app.alone("delete_part", json!({ "part": "chassis_2" }));
    assert_eq!(refused.error.unwrap().reference.as_deref(), Some(WHOLE));
    app.make(&[("split_part", json!({ "part": WHOLE, "cuts": [] }))]);
    assert_eq!(part_ids(&app.settle()), [WHOLE]);
    assert!((app.volume(WHOLE) - whole).abs() < 1e-6);
    app.undo();
    assert_eq!(part_ids(&app.settle()).len(), 4);

    // The chassis takes them along when it goes.
    let gone = app.alone("delete_part", json!({ "part": WHOLE }));
    assert!(gone.ok, "{:?}", gone.error);
    let gone = Value::Object(gone.measure);
    assert_eq!(gone["pieces_removed"].as_array().unwrap().len(), 3);
    assert_eq!(app.settle().parts.len(), 0);
}

/// Split anew at other cuts (F-804): what was added to one piece alone goes
/// to the piece that lies there now. And a part of two bodies, which nothing
/// held together before either, falls into pieces as any other (F-803).
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn what_a_piece_has_for_itself_stays_in_its_place() {
    let mut app = chassis();
    split(&mut app);
    let cable = json!({ "part": "chassis_2", "id": "cable", "intent": "Lets a cable out",
        "on": { "face": "tub.start" }, "kind": "plain", "diameter_mm": 8,
        "at": [{ "id": "a", "at_mm": [440, 0] }] });
    app.make(&[("add_hole", cable)]);
    let stood = app.bbox("chassis_2", Some("cable[a].wall"));
    let done = app.make(&[(
        "split_part",
        json!({ "part": WHOLE, "cuts": [
            { "id": "front", "across": "X", "at_mm": 100 },
            { "id": "rear", "across": "X", "at_mm": 300 },
        ] }),
    )]);
    assert!(
        !codes(&done).contains(&"FEATURE_LEFT_OUT"),
        "{:?}",
        done.warnings
    );
    assert_eq!(app.bbox("chassis_3", Some("cable[a].wall")), stood);
    // New cuts could leave the hole without a place, so the app asks first.
    let _ = app.wb.set_split_mode(SplitMode::Auto);
    app.make(&[(
        "set_parameter",
        json!({ "name": "length", "value": "700 mm" }),
    )]);
    let asked = app.settle().splitting.offer.unwrap();
    assert_eq!((asked.part.as_str(), asked.by_itself), (WHOLE, false));

    let bar = |id: &str, y: f64| {
        json!({ "part": "rails", "id": id, "intent": "One of two rails", "on": { "plane": "XY" },
            "entities": [{ "id": "all", "rect": {
                "centre_mm": [0, y], "length_mm": 486, "width_mm": 20 } }] })
    };
    let rail = |id: &str, profile: &str, body: &str| {
        json!({ "part": "rails", "id": id, "intent": "One of two rails", "profile": profile,
            "distance_mm": 12, "operation": "new", "body": body })
    };
    app.make(&[
        ("create_part", json!({ "part": "rails" })),
        ("add_sketch", bar("left_outline", 40.0)),
        ("add_extrude", rail("left", "left_outline", "main")),
        ("add_sketch", bar("right_outline", -40.0)),
        ("add_extrude", rail("right", "right_outline", "other")),
    ]);
    let done = app.make(&[("split_part", json!({ "part": "rails" }))]);
    let made = Value::Object(done.measure.clone());
    assert_eq!(made["pieces"].as_array().unwrap().len(), 2, "{made}");
    assert_eq!(made["joints"][0]["cut"], "c1", "{made}");
    for half in ["rails_1", "rails_2"] {
        // Half of each rail, less the number.
        let volume = app.volume(half);
        assert!(
            volume > 2.0 * 243.0 * 20.0 * 12.0 - 40.0,
            "{half}: {volume}"
        );
    }
}

/// Done when (AC-08): in the automatic split mode the chassis falls into
/// pieces that fit without a click, an edit keeps them, and one that makes a
/// piece too big has it cut anew. What undo takes back stays so (F-804).
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_app_splits_a_chassis_by_itself_and_again_once_it_has_grown() {
    let mut app = chassis();
    // At first the app only asks.
    let asked = app.settle().splitting.offer.unwrap();
    assert_eq!((asked.part.as_str(), asked.by_itself), (WHOLE, false));
    // Without a folder of its own the app cannot keep the mode, but has it.
    let _ = app.wb.set_split_mode(SplitMode::Auto);

    // The window sends what the core offers, as a step of its own.
    let by_itself = |app: &mut App| {
        let offer = app.settle().splitting.offer.unwrap();
        assert!(offer.by_itself);
        let made = app.alone("split_part", json!({ "part": offer.part }));
        assert!(made.ok, "{:?}", made.error);
        let pieces = made.measure["pieces"].as_array().unwrap().clone();
        assert!(pieces.iter().all(|piece| piece["fits"] == true));
        let slices = app.settle();
        assert_eq!(slices.splitting.offer, None);
        assert!(!slices.checks.iter().any(|row| {
            let mut results = row.results.iter();
            results.any(|r| r.check == Check::BuildVolume && r.status == Status::Fail)
        }));
        pieces.len()
    };
    assert_eq!(by_itself(&mut app), 2);

    app.make(&[(
        "set_parameter",
        json!({ "name": "length", "value": "490 mm" }),
    )]);
    let kept = app.settle();
    assert_eq!(kept.splitting.offer, None);
    assert_eq!(kept.parts.len(), 4);

    app.make(&[(
        "set_parameter",
        json!({ "name": "length", "value": "700 mm" }),
    )]);
    let pieces = by_itself(&mut app);
    assert!(pieces > 2, "{pieces}");

    app.undo();
    let back = app.settle();
    assert_eq!(back.splitting.offer, None);
    assert_eq!(back.parts.len(), 4);
}

/// Cuts that somebody names: one that follows a parameter, and one that goes
/// through one side of it alone.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_cuts_of_a_call_go_where_it_says_and_no_further() {
    let mut app = chassis();
    let made = app.make(&[(
        "split_part",
        json!({ "part": WHOLE, "cuts": [
            { "id": "middle", "across": "X", "at_mm": { "expr": "length / 2" }, "joint": "screw_flange" },
            { "id": "keel", "across": "Y", "at_mm": 0, "within": [{ "cut": "middle", "side": "after" }] },
        ] }),
    )]);
    let measure = Value::Object(made.measure.clone());
    assert_eq!(measure["pieces"].as_array().unwrap().len(), 3, "{measure}");
    assert_eq!(measure["cuts"][0]["at_mm"], 243.0);
    // Longer by 14 mm, and the first cut is still in the middle.
    app.make(&[(
        "set_parameter",
        json!({ "name": "length", "value": "500 mm" }),
    )]);
    let [low, high] = app.bbox("chassis_1", None);
    assert!(high[0] - low[0] >= 250.0 - 1e-6, "{low:?} {high:?}");
    // Once the pieces are too big, new cuts would take the place of these, so
    // the app asks first, also in the automatic mode.
    let _ = app.wb.set_split_mode(SplitMode::Auto);
    app.make(&[(
        "set_parameter",
        json!({ "name": "length", "value": "700 mm" }),
    )]);
    let slices = app.settle();
    let asked = slices.splitting.offer.unwrap();
    assert_eq!((asked.part.as_str(), asked.by_itself), (WHOLE, false));
    let whole = slices.parts.iter().find(|part| part.id == WHOLE).unwrap();
    assert!(whole.cuts_picked);
    // One through nothing, and one that leaves the rim loose.
    for (cut, field) in [
        (
            json!({ "id": "c", "across": "X", "at_mm": 900 }),
            "cuts[0].at_mm",
        ),
        (
            json!({ "id": "c", "across": "Z", "at_mm": 100 }),
            "cuts[0].at_mm",
        ),
    ] {
        let refused = app.try_edit(&[("split_part", json!({ "part": WHOLE, "cuts": [cut] }))]);
        assert_eq!(refused.error.unwrap().field.as_deref(), Some(field));
    }
}

/// The form that moves the cuts (F-803, F-507): the window has the cuts of
/// the chassis as the tool takes them, and asks which joints fit one that is
/// not made yet. One that is picked there is built.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_cut_is_moved_and_gets_a_joint_that_was_picked_for_it() {
    let mut app = chassis();
    split(&mut app);
    let own = |slices: &Slices| {
        let whole = slices.parts.iter().find(|part| part.id == WHOLE).unwrap();
        json!(whole.cuts)
    };
    let cuts = own(&app.settle());
    let at = cuts[0]["at_mm"].as_i64().unwrap();
    assert_eq!(cuts, json!([{ "id": "c1", "across": "X", "at_mm": at }]));

    let mut moved = cuts.clone();
    moved[0]["at_mm"] = json!(at + 6);
    let calls = [EditCall {
        tool: "split_part".into(),
        input: json!({ "part": WHOLE, "cuts": moved }),
    }];
    let based_on = app.revision();
    let started = Instant::now();
    let found = app
        .wb
        .split_joints(&calls, based_on, (WHOLE, "c1"), None, AT)
        .unwrap();
    assert!(started.elapsed() < Duration::from_secs(20));
    assert!(found.ok, "{:?}", found.error);
    assert_eq!(app.revision(), based_on);
    let found = Value::Object(found.measure);
    assert_eq!(found["between"][0]["part"], "chassis_1");
    // The trough is 130 mm wide and 32 mm high at the cut, with walls of 6 mm.
    assert!(found["length_mm"].as_f64().unwrap() > 100.0, "{found}");
    let options = found["joints"].as_array().unwrap();
    let fitting = options.iter().filter(|option| option["fits"] == true);
    let fitting: Vec<&str> = fitting.map(|o| o["kind"].as_str().unwrap()).collect();
    assert!(fitting.contains(&"pins"), "{fitting:?}");

    // What fits there by the answer is built there by the tool.
    for kind in fitting {
        moved[0]["joint"] = json!(kind);
        let input = json!({ "part": WHOLE, "cuts": moved });
        let made = app.make(&[("split_part", input)]);
        assert_eq!(made.measure["joints"][0]["kind"], kind, "{made:?}");
        assert_eq!(own(&app.wb.snapshot().slices), moved);
    }
}

/// Each piece has checks, a place on a build plate, a file for the slicer and
/// a print record of its own, and the chassis is as far as they are. What the
/// car weighs and where parts meet, the chassis says for them.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn each_piece_goes_its_own_way_to_the_printer() {
    let mut app = chassis();
    let slices = app.settle();
    let view = |slices: &Slices, id: &str| {
        let part = slices.parts.iter().find(|part| part.id == id);
        part.unwrap().clone()
    };
    // Too big for the plate: the finding that offers the split.
    assert!(view(&slices, WHOLE).lifecycle.failures > 0);
    let weighed = slices.analysis.mass_g.unwrap();
    split(&mut app);

    let slices = app.settle();
    let whole = view(&slices, WHOLE);
    assert_eq!(whole.printed_as, ["chassis_1", "chassis_2"]);
    let one = view(&slices, "chassis_1");
    assert_eq!(one.name, "Chassis 1");
    let piece = one.piece.unwrap();
    assert_eq!((piece.of.as_str(), piece.number), (WHOLE, Some(1)));
    // Of its features it shows its own: the pin holes and the number.
    assert_eq!(one.features.len(), 2);
    let pin = view(&slices, "chassis_joint_1_2_pin").piece.unwrap();
    assert_eq!((pin.of.as_str(), pin.number), (WHOLE, None));

    // The pieces are checked, and the chassis is not.
    for checked in &slices.checks {
        let code = checked.error.as_ref().map(|err| err.code);
        let expected = (checked.part == WHOLE).then_some("in_pieces");
        assert_eq!(code, expected, "{}", checked.part);
    }
    let fits = |id: &str| {
        let checks = slices.checks.iter().find(|c| c.part == id).unwrap();
        let volume = checks
            .results
            .iter()
            .find(|r| r.check.name() == "build_volume");
        volume.unwrap().status == acw_checks::Status::Pass
    };
    assert!(fits("chassis_1") && fits("chassis_2"));
    let least = ["chassis_1", "chassis_2"].map(|id| view(&slices, id).lifecycle.status);
    assert_eq!(Some(whole.lifecycle.status), least.into_iter().min());

    // Printed are the pieces and the pins; the mass is that of the chassis.
    let printed: Vec<(&str, u32)> = (slices.shopping.printed.iter())
        .map(|row| (row.part.as_str(), row.count))
        .collect();
    let pins = "chassis_joint_1_2_pin";
    assert_eq!(printed, [("chassis_1", 1), ("chassis_2", 1), (pins, 3)]);
    let counted: Vec<&str> = (slices.build_plates.parts.iter())
        .map(|part| part.part.as_str())
        .collect();
    assert_eq!(counted, ["chassis_1", "chassis_2", pins]);
    let now = slices.analysis.mass_g.unwrap();
    assert!(
        (now - weighed).abs() < 3.0,
        "{now} g, and it was {weighed} g"
    );

    // One piece as a file for the slicer, and the other one printed.
    let done = app.alone(
        "record_print",
        json!({ "part": "chassis_2", "result": "ok" }),
    );
    assert!(done.ok);
    let export = app.wb.export(
        "export_slicer_3mf",
        &json!({ "part": "chassis_1" }),
        "Export",
        true,
        AT,
    );
    let export = export.unwrap();
    assert!(export.ok, "{:?}", export.error);
    let slices = app.settle();
    assert_eq!(view(&slices, "chassis_2").prints.len(), 1);
    assert_eq!(view(&slices, "chassis_1").prints.len(), 0);
    // The chassis itself goes to no plate.
    let refused = app.alone("record_print", json!({ "part": WHOLE, "result": "ok" }));
    assert!(
        refused
            .error
            .unwrap()
            .message
            .contains("chassis_1, chassis_2")
    );
}

/// A tray 440 mm long and 5 mm thick. Its first 100 mm are 16 mm above the
/// plate, and the next 100 mm slope down to it, so its near end needs support
/// under most of it, whichever side it lies on. Its long sides bulge, so it
/// stands on none.
fn raised_tray() -> App {
    let mut app = App::new();
    let corners = [
        [0, 16],
        [100, 16],
        [200, 0],
        [440, 0],
        [440, 5],
        [200, 5],
        [100, 21],
        [0, 21],
    ];
    let side: Vec<Value> = (0..corners.len())
        .map(|n| {
            let to = corners[(n + 1) % corners.len()];
            json!({ "id": format!("l{n}"), "line": { "from_mm": corners[n], "to_mm": to } })
        })
        .collect();
    let above = json!([
        { "id": "near", "line": { "from_mm": [0, -10], "to_mm": [0, -130] } },
        { "id": "right", "arc": { "from_mm": [0, -130], "through_mm": [220, -140], "to_mm": [440, -130] } },
        { "id": "far", "line": { "from_mm": [440, -130], "to_mm": [440, -10] } },
        { "id": "left", "arc": { "from_mm": [440, -10], "through_mm": [220, 0], "to_mm": [0, -10] } }]);
    app.make(&[
        ("create_part", json!({ "part": WHOLE, "name": "Tray" })),
        (
            "add_sketch",
            json!({ "part": WHOLE, "id": "side", "intent": "The tray from the side",
                "on": { "plane": "XZ" }, "entities": side }),
        ),
        (
            "add_extrude",
            json!({ "part": WHOLE, "id": "tray", "intent": "The tray", "profile": "side",
                "distance_mm": 140, "operation": "new" }),
        ),
        (
            "add_sketch",
            json!({ "part": WHOLE, "id": "above", "intent": "The tray from above",
                "on": { "plane": "XY" }, "entities": above }),
        ),
        (
            "add_extrude",
            json!({ "part": WHOLE, "id": "sides", "intent": "Sides that bulge",
                "profile": "above", "distance_mm": 30, "operation": "intersect" }),
        ),
    ]);
    app
}

/// A piece that needs much support lying down does not stand tall on the tips
/// of the cones of its joint instead: nothing would hold it there (F-506).
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_long_piece_does_not_stand_on_the_tips_of_its_joint() {
    let mut app = raised_tray();
    app.make(&[(
        "split_part",
        json!({ "part": WHOLE, "cuts": [
            { "id": "middle", "across": "X", "at_mm": 240, "joint": "screw_flange" }] }),
    )]);
    let scores = app.read("score_orientations", json!({ "part": "chassis_1" }));
    let ways = scores["ways"].as_array().unwrap();
    let best = &ways[0];
    assert_eq!(best["holds"], json!(true), "{ways:#?}");
    assert!(best["size_mm"][2].as_f64().unwrap() < 40.0, "{best}");
    assert!(best["contact_mm2"].as_f64().unwrap() > 1000.0, "{best}");
    // Nor did the split lay it on them.
    let lies = ways.iter().find(|way| way["chosen"] == json!(true));
    assert_eq!(lies.unwrap()["holds"], json!(true), "{lies:?}");
}

/// ACW-274: a piece is laid down before its joint is built, and the lugs of
/// the joint can make another way the better one. It then lies that way, and
/// a split of pieces that are there leaves each as somebody laid it.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_piece_lies_the_way_that_prints_best_with_its_joint() {
    let mut app = App::new();
    let corners = [
        [0, 0],
        [60, 0],
        [60, 30],
        [120, 30],
        [120, 36],
        [54, 36],
        [54, 6],
        [0, 6],
    ];
    let side: Vec<Value> = (0..corners.len())
        .map(|n| {
            let to = corners[(n + 1) % corners.len()];
            json!({ "id": format!("l{n}"), "line": { "from_mm": corners[n], "to_mm": to } })
        })
        .collect();
    app.make(&[
        ("create_part", json!({ "part": WHOLE, "name": "Rail" })),
        (
            "add_sketch",
            json!({ "part": WHOLE, "id": "side", "intent": "The rail from its end",
                "on": { "plane": "YZ" }, "entities": side }),
        ),
        (
            "add_extrude",
            json!({ "part": WHOLE, "id": "rail", "intent": "The rail", "profile": "side",
                "distance_mm": 440, "operation": "new" }),
        ),
    ]);
    let cut = json!({ "part": WHOLE, "cuts": [
        { "id": "middle", "across": "X", "at_mm": 220, "joint": "screw_flange" }] });
    app.make(&[("split_part", cut.clone())]);
    let ways = |app: &mut App| {
        let scores = app.read("score_orientations", json!({ "part": "chassis_1" }));
        scores["ways"].as_array().unwrap().clone()
    };
    let found = ways(&mut app);
    assert_eq!(found[0]["chosen"], json!(true), "{found:#?}");
    assert!(
        found[0]["size_mm"][2].as_f64().unwrap() < 60.0,
        "{found:#?}"
    );

    app.make(&[(
        "set_orientation",
        json!({ "part": "chassis_1", "up": "+X" }),
    )]);
    app.make(&[("split_part", cut)]);
    let found = ways(&mut app);
    let lies = found.iter().find(|way| way["chosen"] == json!(true));
    assert_eq!(lies.unwrap()["up"], "+X", "{found:#?}");
}

//! ACW-153 (F-513, F-904): a small test piece round one hole, seat or joint
//! on the command path. It is cut as the part lies, both sides of a joint go
//! onto one plate, and its print is reported on like any other without being
//! a print of the part.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex, RwLock};

use acw_core::rebuild::part_build;
use acw_core::test_piece::Side;
use acw_core::transaction::NoJournal;
use acw_core::{ProjectState, Transactions};
use acw_print::Catalog;
use acw_print::packing::APART_MM;
use acw_tools::geometry::FileLabel;
use acw_tools::resolution::tag;
use acw_tools::test_piece::Asked;
use acw_tools::tools::export::Exported;
use acw_tools::{
    Actor, CommandPath, Confirmation, Context, Envelope, ErrorCode, Geometry, LibraryExecutor,
    MemoryLog, Phase, Registry, Request, Sinks, SlicerOpener, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-27T10:00:00Z";

/// The size of every block the stand-in cuts.
const BLOCK: [f64; 3] = [30.0, 20.0, 13.0];

/// What the stand-in for the worker was asked.
#[derive(Default)]
struct Asks {
    cut: Vec<Value>,
    checked: usize,
    written: Vec<Value>,
    files: Vec<String>,
}

/// A stand-in for the worker. A block is always [`BLOCK`] and a part 60 x 40
/// x 10 mm; a part whose id starts with `hook` hangs over.
#[derive(Clone, Default)]
struct Worker(Arc<Mutex<Asks>>);

impl Geometry for Worker {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let made: Vec<Value> = request["features"]
            .as_array()
            .unwrap()
            .iter()
            .map(|feature| {
                let id = feature["id"].as_str().unwrap();
                let names: Vec<String> = match feature["type"].as_str().unwrap() {
                    "sketch" => Vec::new(),
                    "extrude" => vec![format!("{id}.start"), format!("{id}.end")],
                    _ => (feature["points"].as_array().unwrap().iter())
                        .map(|p| format!("{id}[{}].wall", p["id"].as_str().unwrap()))
                        .collect(),
                };
                json!({ "id": id, "faces_made": names })
            })
            .collect();
        let size = if request.get("cut").is_some() {
            self.0.lock().unwrap().cut.push(request.clone());
            BLOCK
        } else {
            [60.0, 40.0, 10.0]
        };
        let bodies = json!({ "main": { "volume_mm3": size.iter().product::<f64>(), "bbox_mm": {
            "min": [0.0, 0.0, 0.0], "max": size, "size": size } } });
        Ok(json!({ "part": request["part"], "bodies": bodies, "features": made, "references": [] }))
    }

    fn check(&mut self, request: &Value) -> Result<Value, ToolError> {
        assert!(request.get("cut").is_some(), "only the block is checked");
        self.0.lock().unwrap().checked += 1;
        let hangs = request["part"].as_str().unwrap().starts_with("hook");
        let none = json!({ "count": 0, "faces": [], "unnamed": 0 });
        Ok(json!({
            "overhang": { "angle_deg": if hangs { 90.0 } else { 0.0 }, "faces": [], "unnamed": 0 },
            "horizontal_hole": { "widest_mm": null, "faces": [], "unnamed": 0 },
            "bridge": { "longest_mm": null, "faces": [], "unnamed": 0 },
            "island": none, "trapped_volume": none,
        }))
    }

    fn export_plate(&mut self, request: &Value, label: &FileLabel) -> Result<Exported, ToolError> {
        self.0.lock().unwrap().written.push(request.clone());
        let fine = tag(label.resolution);
        Ok(Exported {
            file: format!("exports/{}-{}{fine}-print.3mf", label.name, label.version),
            version: label.version.clone(),
            bytes: 10,
            triangles: Some(24),
            volume_mm3: Some(7800.0),
            outline: None,
        })
    }
}

impl SlicerOpener for Worker {
    fn open(&self, file: &str) -> Result<String, String> {
        self.0.lock().unwrap().files.push(file.to_owned());
        Ok("Bambu Studio".to_owned())
    }
}

fn call(path: &mut CommandPath, tool: &str, input: &Value) -> Envelope {
    let confirmation = path
        .registry()
        .check(&Context::user(), tool, input)
        .ok()
        .map(|checked| Confirmation::user_clicked(&checked));
    let based_on = path.transactions().revision();
    let envelope = path.hand(
        Request {
            tool,
            input,
            confirmation: confirmation.as_ref(),
            at: AT,
        },
        tool,
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    );
    if envelope.ok {
        path.registry().conforms(tool, &envelope).unwrap();
    }
    envelope
}

fn ok(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let envelope = call(path, tool, &input);
    assert!(envelope.ok, "{tool}: {envelope:?}");
    envelope
}

/// The field, and the message, of a refused call.
fn refused(path: &mut CommandPath, tool: &str, input: Value) -> (String, String) {
    let envelope = call(path, tool, &input);
    assert!(!envelope.ok, "{envelope:?}");
    let err = envelope.error.unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput, "{err:?}");
    (err.field.clone().unwrap(), err.message.clone())
}

fn undo(path: &mut CommandPath) {
    let revision = path.transactions().revision();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    path.undo(Actor::User, revision, AT, &mut sinks).unwrap();
}

fn state(path: &CommandPath) -> &ProjectState {
    path.transactions().state()
}

fn slab(path: &mut CommandPath, part: &str) {
    ok(path, "create_part", json!({ "part": part }));
    let corners = [[0, 0], [60, 0], [60, 40], [0, 40]];
    let sides: Vec<Value> = (0..4)
        .map(|i| {
            json!({ "id": format!("e{i}"),
                    "line": { "from_mm": corners[i], "to_mm": corners[(i + 1) % 4] } })
        })
        .collect();
    let sketch = json!({ "part": part, "id": "outline", "intent": "The outline",
                         "on": { "plane": "XY" }, "entities": sides });
    ok(path, "add_sketch", sketch);
    let plate = json!({ "part": part, "id": "body", "intent": "The plate", "profile": "outline",
                        "distance_mm": 10, "operation": "new" });
    ok(path, "add_extrude", plate);
}

fn pin(path: &mut CommandPath, part: &str, id: &str, end: &str, places: &[(&str, [i32; 2])]) {
    let at: Vec<Value> = places
        .iter()
        .map(|(id, at)| json!({ "id": id, "at_mm": at }))
        .collect();
    let input = json!({ "part": part, "id": id, "intent": "It turns here",
                        "on": { "face": "body.end" }, "at": at, "end": end, "diameter_mm": 4,
                        "length_mm": 6, "fit": "sliding" });
    ok(path, "add_pin", input);
}

/// For PLA on a P1S: `mount` has a 608 seat, a vent and two holes `hinge`
/// for a pin, `arm` has two pins that go in there, and `hook_arm` has one.
fn project() -> (CommandPath, Worker) {
    let worker = Worker::default();
    let shared = Arc::new(RwLock::new(Catalog::builtin().unwrap()));
    let path = CommandPath::new(
        Registry::new(),
        Box::new(LibraryExecutor::new(shared)),
        Box::new(worker.clone()),
        Transactions::new(ProjectState::new(), 1),
    );
    let mut path = path.with_slicer(Box::new(worker.clone()));
    let target = json!({ "printer": "bambu-lab-p1s", "material": "pla" });
    ok(&mut path, "set_target", target);
    slab(&mut path, "mount");
    for (id, at, how) in [
        (
            "seat",
            [30, 20],
            json!({ "kind": "bearing_seat", "size": "608" }),
        ),
        (
            "vent",
            [10, 30],
            json!({ "kind": "plain", "diameter_mm": 5 }),
        ),
    ] {
        let mut input = json!({ "part": "mount", "id": id, "intent": "Why",
                                "on": { "face": "body.end" }, "at": [{ "id": "a", "at_mm": at }] });
        for (key, value) in how.as_object().unwrap() {
            input[key] = value.clone();
        }
        ok(&mut path, "add_hole", input);
    }
    let both = [("a", [50, 10]), ("b", [50, 30])];
    pin(&mut path, "mount", "hinge", "hole", &both);
    slab(&mut path, "arm");
    pin(&mut path, "arm", "axle", "pin", &both);
    slab(&mut path, "hook_arm");
    pin(&mut path, "hook_arm", "stub", "pin", &[("only", [10, 10])]);
    (path, worker)
}

fn of(part: &str, feature: &str) -> Value {
    json!({ "part": part, "feature": feature })
}

/// F-513: the block is cut out of the part as it lies on the plate, and goes
/// out for the slicer as a part does.
#[test]
fn a_seat_goes_out_as_a_small_block() {
    let (mut path, worker) = project();
    let file = ok(&mut path, "export_test_piece", of("mount", "seat"));
    assert!(file.warnings.is_empty(), "{file:?}");
    assert_eq!(file.change, None, "nothing of it is in the project");
    let version = file.measure["version"].as_str().unwrap().to_owned();
    assert_eq!(
        file.measure["file"],
        format!("exports/test-Mount-seat-{version}-print.3mf")
    );
    assert_eq!(
        file.measure["blocks"],
        json!([{ "part": "mount", "feature": "seat", "size_mm": BLOCK }])
    );
    assert_eq!(file.measure["tries"], json!([of("mount", "seat")]));
    assert_eq!(
        file.measure["made_for"],
        "Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate"
    );
    assert_eq!(file.measure["settings"]["wall_count"], 2);
    assert_eq!(file.measure.get("supports"), None);
    assert_eq!(file.measure.get("support_angle_deg"), None);
    assert_eq!(file.measure.get("slicer"), None);
    {
        let asks = worker.0.lock().unwrap();
        assert_eq!(asks.cut.len(), 1);
        assert_eq!(
            asks.cut[0]["cut"],
            json!({ "feature": "seat", "side_mm": 5.0, "under_mm": 3.0, "most_mm": 20.0 })
        );
        let [written] = &asks.written[..] else {
            panic!("{:?}", asks.written)
        };
        assert_eq!(written["parts"][0]["cut"], asks.cut[0]["cut"]);
        assert_eq!(written["parts"][0]["name"], "Mount: Seat");
        assert_eq!(written["metadata"]["name"], "Test piece Mount: Seat");
        assert_eq!(written["metadata"]["material"], "pla");
        // In the middle of the plate, as a slicer puts a single part.
        let at = &written["parts"][0]["pieces"];
        assert_eq!(at.as_array().unwrap().len(), 1);
        assert!(asks.files.is_empty());
    }

    // The same block is the same file, and the worker cuts it once.
    let mut open = of("mount", "seat");
    open["open"] = json!(true);
    let again = ok(&mut path, "export_test_piece", open);
    assert_eq!(again.measure["file"], file.measure["file"]);
    assert_eq!(again.measure["slicer"], "Bambu Studio");
    let asks = worker.0.lock().unwrap();
    assert_eq!((asks.cut.len(), asks.checked), (1, 1));
    assert_eq!(asks.files, [file.measure["file"].as_str().unwrap()]);
}

/// Both sides of a joint print together, in one go and apart from each
/// other.
#[test]
fn both_sides_of_a_joint_go_onto_one_plate() {
    let (mut path, worker) = project();
    let mut input = of("arm", "axle");
    input["point"] = json!("b");
    let file = ok(&mut path, "export_test_piece", input);
    let blocks = file.measure["blocks"].as_array().unwrap();
    let on_it: Vec<(&str, &str)> = blocks
        .iter()
        .map(|b| (b["part"].as_str().unwrap(), b["feature"].as_str().unwrap()))
        .collect();
    assert_eq!(on_it, [("arm", "axle"), ("mount", "hinge")]);
    // The pin's own size says nothing: the hole has the clearance.
    assert_eq!(file.measure["tries"], json!([of("mount", "hinge")]));
    let asks = worker.0.lock().unwrap();
    let points: Vec<&Value> = asks.cut.iter().map(|ask| &ask["cut"]["point"]).collect();
    assert_eq!(points, ["b", "b"], "the same place on both sides");
    let at = |i: usize| -> [f64; 2] {
        let piece = &asks.written[0]["parts"][i]["pieces"][0];
        assert_eq!(piece["turn_deg"], 0, "a block lies as its part does");
        serde_json::from_value(piece["center_mm"].clone()).unwrap()
    };
    let (a, b) = (at(0), at(1));
    let apart = [
        (a[0] - b[0]).abs() - BLOCK[0],
        (a[1] - b[1]).abs() - BLOCK[1],
    ];
    assert!(
        apart.iter().any(|gap| (gap - APART_MM).abs() < 0.01),
        "{a:?} {b:?}"
    );
}

/// Several parts may have a pin of this size, so the user can pick. A point
/// that only one side has is not asked of the other.
#[test]
fn the_user_picks_the_other_side() {
    let (mut path, worker) = project();
    let mut input = of("mount", "hinge");
    input["with"] = of("hook_arm", "stub");
    input["point"] = json!("b");
    let file = ok(&mut path, "export_test_piece", input.clone());
    assert_eq!(file.measure["blocks"][1]["part"], "hook_arm");
    assert_eq!(file.measure["supports"], true, "the hook hangs over");
    assert_eq!(file.measure["support_angle_deg"], 44);
    let points: Vec<Value> = (worker.0.lock().unwrap().cut.iter())
        .map(|ask| ask["cut"]["point"].clone())
        .collect();
    assert_eq!(points, [json!("b"), Value::Null]);

    // Sliced, only the hook's block gets supports. The user's file carries no
    // settings (F-509).
    let hook = Asked {
        side: Side::new("mount", "hinge"),
        point: Some("b".into()),
        with: Some(Side::new("hook_arm", "stub")),
    };
    path.test_piece(&hook).unwrap();
    let question = path.test_piece_file_question(&hook).unwrap();
    let told = |request: &Value| -> Vec<Value> {
        let parts = request["parts"].as_array().unwrap().iter();
        parts.map(|part| part["supports"].clone()).collect()
    };
    assert_eq!(told(question.call()), [json!(false), json!(true)]);
    let opened = worker.0.lock().unwrap().written[0].clone();
    assert_eq!(told(&opened), [Value::Null, Value::Null]);

    let asked = Asked {
        side: Side::new("mount", "hinge"),
        point: None,
        with: None,
    };
    let piece = path.test_piece(&asked).unwrap();
    let others: Vec<&str> = piece.trial.others.iter().map(|s| s.part.as_str()).collect();
    assert_eq!(others, ["arm", "hook_arm"]);

    input["with"] = of("mount", "seat");
    let (field, message) = refused(&mut path, "export_test_piece", input.clone());
    assert_eq!(field, "with");
    assert!(message.contains("not the other side of hinge"), "{message}");
    input["with"] = of("mount", "hinge");
    let (field, _) = refused(&mut path, "export_test_piece", input);
    assert_eq!(field, "with");
}

#[test]
fn what_shows_no_fit_is_refused() {
    let (mut path, worker) = project();
    let refuse = |path: &mut CommandPath, input: Value| refused(path, "export_test_piece", input);
    let (field, message) = refuse(&mut path, of("mount", "body"));
    assert_eq!(field, "feature");
    assert!(
        message.starts_with("nothing of body shows a fit"),
        "{message}"
    );
    assert_eq!(refuse(&mut path, of("mount", "no_such")).0, "feature");
    assert_eq!(refuse(&mut path, of("nobody", "seat")).0, "part");
    assert!(worker.0.lock().unwrap().cut.is_empty());
}

/// Two parts of different material print one after the other, so each side
/// is a test piece of its own.
#[test]
fn a_side_of_another_material_is_left_out() {
    let (mut path, _) = project();
    ok(&mut path, "delete_part", json!({ "part": "hook_arm" }));
    let petg = json!({ "part": "arm", "material": "petg" });
    ok(&mut path, "set_target", petg);
    let file = ok(&mut path, "export_test_piece", of("mount", "hinge"));
    assert_eq!(file.measure["blocks"].as_array().unwrap().len(), 1);
    assert_eq!(file.warnings.len(), 1);
    assert_eq!(file.warnings[0].code, "OTHER_SIDE_LEFT_OUT");
    assert_eq!(file.warnings[0].part.as_deref(), Some("arm"));

    // Of the pin alone there is nothing to report.
    let (field, message) = refused(&mut path, "export_test_piece", of("arm", "axle"));
    assert_eq!(field, "feature");
    assert!(message.contains("hinge of part \"mount\""), "{message}");
}

/// F-904: the print of a test piece speaks for its own hole, and "too tight"
/// on it changes the seat in the part, as one undo step.
#[test]
fn too_tight_on_a_test_piece_corrects_the_part() {
    let (mut path, _) = project();
    let drawn = |path: &CommandPath| {
        let model = state(path);
        let build = part_build(model, "mount", &model.params().evaluate());
        let points = &build.unwrap().unwrap().points;
        let seat = points.iter().find(|p| p.feature == "seat").unwrap();
        (seat.basis.drawn_mm, seat.own)
    };
    let was = drawn(&path);
    let before = state(&path).clone();
    let printed = ok(&mut path, "record_test_piece", of("mount", "seat"));
    let record = printed.measure["records"][0]["record"].as_u64().unwrap();
    assert_eq!(
        printed.measure["records"][0]["features"],
        json!(["seat"]),
        "{printed:?}"
    );
    let kept = state(&path).print(record).unwrap();
    assert!(kept.test_piece);
    assert_eq!(kept.pieces, None);
    assert_eq!(kept.at, AT);
    assert_eq!(kept.drawn_mm.keys().collect::<Vec<_>>(), ["seat"]);

    // It says nothing of the rest of the part.
    let other = json!({ "record": record, "fits": [{ "feature": "hinge", "fit": "fits" }] });
    let (_, message) = refused(&mut path, "report_fit", other);
    assert!(message.contains("hinge is not on it"), "{message}");
    let whole = json!({ "record": record, "fits": [] });
    let (_, message) = refused(&mut path, "report_fit", whole);
    assert!(message.contains("is a test piece of part"), "{message}");

    let tight = json!({ "record": record,
                        "fits": [{ "feature": "seat", "fit": "too_tight" }] });
    let report = ok(&mut path, "report_fit", tight);
    assert_eq!(report.measure["confirmed"], false);
    ok(
        &mut path,
        "propose_fit_correction",
        json!({ "part": "mount" }),
    );
    let now = drawn(&path);
    assert!(now.0 > was.0 && now.1, "{was:?} {now:?}");
    undo(&mut path);
    assert_eq!(drawn(&path), was, "the correction is one step");
    undo(&mut path);
    undo(&mut path);
    assert_eq!(state(&path), &before);
}

/// A test piece of a joint makes one record for each part that shows a fit.
#[test]
fn a_joint_is_recorded_for_the_side_that_shows_it() {
    let (mut path, _) = project();
    let mut input = of("arm", "axle");
    input["note"] = json!("Came off well");
    let printed = ok(&mut path, "record_test_piece", input);
    let records = printed.measure["records"].as_array().unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["part"], "mount");
    assert_eq!(records[0]["features"], json!(["hinge"]));
    assert_eq!(printed.affected, ["mount"]);
    let id = records[0]["record"].as_u64().unwrap();
    let note = state(&path).print(id).unwrap().note.clone();
    assert_eq!(note.as_deref(), Some("Came off well"));
}

/// Only who prints it knows, so no model exports or records one.
#[test]
fn a_model_may_not_call_them() {
    let (path, _) = project();
    for tool in ["export_test_piece", "record_test_piece"] {
        let err = path
            .registry()
            .check(&Context::agent(Phase::Act), tool, &of("mount", "seat"))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Denied, "{tool}");
    }
}

//! ACW-177 (F-511, F-903, AD-14): the build plates on the command path.
//! Parts are laid out by what they are made for and how they lie; the user
//! moves, turns, locks and takes off; a plate goes out as one file, named
//! after its version; and its print is recorded piece by piece.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use acw_core::plates::{self, PieceId};
use acw_core::prints::PrintResult;
use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions, shopping};
use acw_print::Catalog;
use acw_print::packing::APART_MM;
use acw_tools::geometry::{Blocked, FileLabel, PlateNow};
use acw_tools::print_sender::{NotSent, PrintOf, PrintSender, Sent};
use acw_tools::resolution::tag;
use acw_tools::tools::export::Exported;
use acw_tools::{
    Actor, CommandPath, Confirmation, Context, CoreExecutor, Envelope, ErrorCode, Geometry,
    MemoryLog, Phase, Registry, Request, Sinks, SlicerOpener, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-26T10:00:00Z";
const PLA: &str = "bambu_lab_p1s_0_4_stainless_steel_textured_pei_pla";
const PETG: &str = "bambu_lab_p1s_0_4_stainless_steel_textured_pei_petg";

/// A stand-in for the worker. A part is as long as its circle is wide, half
/// as wide when its id starts with `bar` and 80 mm wide when it starts with
/// `beam`, and as high as its extrude. One whose id starts with `hook` hangs
/// over. It keeps each plate it is asked to
/// write.
#[derive(Clone, Default)]
struct Worker {
    written: Arc<Mutex<Vec<Value>>>,
}

impl Geometry for Worker {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let part = request["part"].as_str().unwrap();
        let features = request["features"].as_array().unwrap();
        let mut beside = json!({});
        for import in features.iter().filter(|f| f["type"] == "import") {
            beside[import["id"].as_str().unwrap()] = json!({
                "imported": true, "solids": 1, "faces": 6, "names": {}, "frames": {},
                "bbox_mm": { "min": [0.0, 0.0, 0.0], "max": [28.0, 28.0, 30.0],
                             "size": [28.0, 28.0, 30.0] },
            });
        }
        // A part that holds nothing else prints nothing.
        if features.iter().all(|f| f["type"] == "import") {
            return Ok(json!({ "features": [], "bodies": {}, "standard_parts": beside }));
        }
        let number = |at: &str| request.pointer(at).and_then(Value::as_f64).unwrap();
        let x = number("/features/0/entities/0/circle/d_mm");
        let y = match part {
            _ if part.starts_with("bar") => x / 2.0,
            _ if part.starts_with("beam") => 80.0,
            _ => x,
        };
        let z = number("/features/1/distance_mm");
        if z > 900.0 {
            return Err(ToolError::new(ErrorCode::KernelFailed, "it fails").at_feature("body"));
        }
        let main = json!({
            "volume_mm3": x * y * z,
            "bbox_mm": { "min": [0.0, 0.0, 0.0], "max": [x, y, z] },
        });
        Ok(json!({ "features": [], "standard_parts": beside, "bodies": { "main": main } }))
    }

    fn check(&mut self, request: &Value) -> Result<Value, ToolError> {
        let hangs = request["part"].as_str().unwrap().starts_with("hook");
        let angle = if hangs { 90.0 } else { 0.0 };
        let none = json!({ "count": 0, "faces": [], "unnamed": 0 });
        Ok(json!({
            "overhang": { "angle_deg": angle, "faces": [], "unnamed": 0 },
            "horizontal_hole": { "widest_mm": null, "faces": [], "unnamed": 0 },
            "bridge": { "longest_mm": null, "faces": [], "unnamed": 0 },
            "island": none, "trapped_volume": none,
        }))
    }

    fn export_plate(&mut self, request: &Value, label: &FileLabel) -> Result<Exported, ToolError> {
        self.written.lock().unwrap().push(request.clone());
        Ok(Exported {
            file: format!(
                "exports/{}-{}{}-print.3mf",
                label.name,
                label.version,
                tag(label.resolution)
            ),
            version: label.version.clone(),
            bytes: 10,
            triangles: Some(24),
            volume_mm3: Some(2000.0),
            outline: None,
        })
    }
}

/// A slicer that notes each file it gets.
#[derive(Clone, Default)]
struct Studio(Arc<Mutex<Vec<String>>>);

impl SlicerOpener for Studio {
    fn open(&self, file: &str) -> Result<String, String> {
        self.0.lock().unwrap().push(file.to_owned());
        Ok("Bambu Studio".to_owned())
    }
}

/// The job the print dialog shows for plate 1.
const JOB: &str = "7c1e2f903f9a2c1e";

/// A print dialog that shows [`JOB`] and notes the name of each file it
/// hands over.
#[derive(Clone, Default)]
struct Dialog(Arc<Mutex<Vec<String>>>);

impl PrintSender for Dialog {
    fn send(&self, of: &PrintOf, job: &str, stem: &str, name: &str) -> Result<Sent, NotSent> {
        assert_eq!((of, job, name), (&PrintOf::Plate(1), JOB, "Plate 1"));
        self.0.lock().unwrap().push(stem.to_owned());
        Ok(Sent {
            file: format!("exports/{stem}.gcode.3mf"),
            bytes: 10,
            to: Ok("Bambu Connect".to_owned()),
            printer: "Bambu Lab P1S 0.4 nozzle".into(),
            filament: "Bambu PLA Basic @BBL P1S 0.4 nozzle".into(),
            time_s: 9000,
            grams: 61.0,
        })
    }
}

/// `parts`, each with its length and height in mm, made for PLA on a P1S,
/// or for PETG when the id ends in `petg`.
fn state(parts: &[(&str, f64, f64)]) -> ProjectState {
    let catalog = Catalog::builtin().unwrap();
    let mut change = ChangeSet::default()
        .set_default_target(Some(PLA))
        .add_intent(
            "i-1",
            Intent {
                part: None,
                feature: None,
                text: "Why".into(),
                author: Author::User,
                at: AT.into(),
            },
        );
    let mut selection = catalog.default_selection("bambu-lab-p1s").unwrap();
    for (name, material) in [(PLA, "pla"), (PETG, "petg")] {
        selection.material = material.into();
        let target = catalog.resolve(&selection).unwrap();
        assert_eq!(target.name(), name);
        change = change.set_target(name, serde_json::to_value(&target).unwrap());
    }
    for (part, d, t) in parts {
        let mut graph = json!({
            "schema_version": 1, "part": part, "bodies": ["main"], "aliases": {},
            "features": [
                { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
                  "entities": [{ "id": "c",
                    "circle": { "centre": ["0 mm", "0 mm"], "d": format!("{part}_d") } }] },
                { "type": "extrude", "id": "body", "intent": "i-1", "profile": "outline",
                  "distance": format!("{t} mm"), "operation": "new" },
            ]
        });
        if part.ends_with("petg") {
            graph["target"] = json!(PETG);
        }
        change = change
            .set_parameter(&format!("{part}_d"), &format!("{d} mm"))
            .set_part(part, graph);
    }
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    state
}

fn project(parts: &[(&str, f64, f64)]) -> (CommandPath, Worker) {
    let worker = Worker::default();
    let path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(worker.clone()),
        Transactions::new(state(parts), 1),
    );
    (path, worker)
}

/// The user's call of `tool`, held to its schema.
fn hand(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let click = path
        .registry()
        .check(&Context::user(), tool, &input)
        .ok()
        .map(|checked| Confirmation::user_clicked(&checked));
    let revision = path.transactions().revision();
    let envelope = path.hand(
        Request {
            tool,
            input: &input,
            confirmation: click.as_ref(),
            at: AT,
        },
        tool,
        revision,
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

/// The user takes the last step back.
fn undo(path: &mut CommandPath) {
    let revision = path.transactions().revision();
    let mut log = MemoryLog::default();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut log,
    };
    path.undo(Actor::User, revision, AT, &mut sinks).unwrap();
}

fn done(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let envelope = hand(path, tool, input);
    assert!(envelope.ok, "{envelope:?}");
    envelope
}

/// The refusal of a call: its field and its sentence.
fn refused(path: &mut CommandPath, tool: &str, input: Value) -> (Option<String>, String) {
    let revision = path.transactions().revision();
    let err = hand(path, tool, input).error.unwrap();
    assert_eq!(path.transactions().revision(), revision);
    (err.field.clone(), err.message.clone())
}

fn arrange(path: &mut CommandPath, pieces: &[(&str, u32)]) -> Envelope {
    let pieces: Vec<Value> = pieces
        .iter()
        .map(|(part, count)| json!({ "part": part, "count": count }))
        .collect();
    done(path, "arrange_plates", json!({ "pieces": pieces }))
}

fn model(path: &CommandPath) -> &ProjectState {
    path.transactions().state()
}

fn version_of(model: &ProjectState, part: &str) -> String {
    let version = acw_core::rebuild::part_version(model, part, &model.params().evaluate());
    version.unwrap().unwrap()
}

/// The pieces on each plate, by part and number.
fn on_plates(path: &CommandPath) -> Vec<(u32, Vec<String>)> {
    let plates = &model(path).plates().0;
    plates
        .iter()
        .map(|plate| {
            let pieces = plate.pieces.iter();
            let names = pieces.map(|p| format!("{} {}", p.part, p.copy)).collect();
            (plate.number, names)
        })
        .collect()
}

/// The plates as the window shows them, once every part was looked at.
fn now(path: &mut CommandPath) -> Vec<PlateNow> {
    path.plates_now()
}

fn whys(plates: &[PlateNow]) -> Vec<Vec<Blocked>> {
    let pieces = plates.iter().flat_map(|plate| &plate.pieces);
    pieces.map(|piece| piece.in_the_way.clone()).collect()
}

fn piece(part: &str, copy: u32) -> PieceId {
    PieceId {
        part: part.into(),
        copy,
    }
}

/// Each target gets plates of its own, a part needed four times lies there
/// four times, nothing is in the way of anything, and one undo takes it all
/// back.
#[test]
fn parts_go_on_plates_by_what_they_are_made_for() {
    let (mut path, _) = project(&[
        ("wheel", 70.0, 20.0),
        ("bar", 200.0, 10.0),
        ("clip_petg", 30.0, 5.0),
    ]);
    let answer = arrange(&mut path, &[("wheel", 4), ("bar", 1), ("clip_petg", 2)]);
    assert_eq!(answer.measure["left"], json!([]));
    assert_eq!(
        answer.measure["plates"],
        json!([
            { "plate": 1, "target": PLA, "piece_count": 5 },
            { "plate": 2, "target": PETG, "piece_count": 2 },
        ])
    );
    let all: Vec<String> = on_plates(&path).into_iter().flat_map(|(_, p)| p).collect();
    assert_eq!(
        all,
        [
            "bar 1",
            "wheel 1",
            "wheel 2",
            "wheel 3",
            "wheel 4",
            "clip_petg 1",
            "clip_petg 2"
        ]
    );
    let plates = now(&mut path);
    assert!(whys(&plates).iter().all(Vec::is_empty), "{plates:?}");
    assert_eq!(plates[1].target.material.id, "petg");
    assert!(plates.iter().all(|plate| plate.version.is_some()));

    // The same call gives the same plates (NF-09).
    let first = model(&path).plates().clone();
    arrange(&mut path, &[("wheel", 4), ("bar", 1), ("clip_petg", 2)]);
    assert_eq!(*model(&path).plates(), first);
}

/// What does not fit is said and left out, and the rest is laid out.
#[test]
fn a_part_can_join_the_plates_that_are_there() {
    let parts = [
        ("bar", 120.0, 5.0),
        ("wheel", 90.0, 40.0),
        ("tail_petg", 40.0, 5.0),
    ];
    let (mut path, _) = project(&parts);
    arrange(&mut path, &[("bar", 1), ("tail_petg", 1)]);
    let before = path.transactions().state().plates().clone();
    let put = |path: &mut CommandPath, part: &str, count: u32| {
        let input = json!({ "pieces": [{ "part": part, "count": count }], "keep_plates": true });
        done(path, "arrange_plates", input)
    };
    // Four wheels fit round the bar, and the others lie on one new plate. The
    // part made for PETG gets none of them.
    let answer = put(&mut path, "wheel", 6);
    assert_eq!(answer.measure["left"], json!([]));
    let on = on_plates(&path);
    let wheels = |plate: usize| {
        on[plate]
            .1
            .iter()
            .filter(|p| p.starts_with("wheel"))
            .count()
    };
    assert_eq!(
        on.iter().map(|(number, _)| *number).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert_eq!((wheels(0), wheels(1), wheels(2)), (4, 0, 2), "{on:?}");
    // What lay there did not move.
    let after = model(&path).plates();
    for plate in &before.0 {
        let now = after.plate(plate.number).unwrap();
        assert!(plate.pieces.iter().all(|piece| now.pieces.contains(piece)));
    }
    assert!(
        now(&mut path)
            .iter()
            .all(|plate| plate.pieces.iter().all(|p| p.in_the_way.is_empty()))
    );
    // A locked plate takes nothing, though it has room.
    done(
        &mut path,
        "change_plates",
        json!({ "lock": { "plate": 2, "locked": true } }),
    );
    put(&mut path, "tail_petg", 1);
    assert_eq!(on_plates(&path)[3], (4, vec!["tail_petg 2".to_owned()]));
}

#[test]
fn a_part_too_large_for_the_plate_is_left_over() {
    let (mut path, _) = project(&[
        ("disk", 300.0, 10.0),
        ("tower", 50.0, 400.0),
        ("cube", 40.0, 40.0),
    ]);
    let answer = arrange(&mut path, &[("disk", 2), ("tower", 1), ("cube", 1)]);
    assert_eq!(
        answer.measure["left"],
        json!([{ "part": "tower", "count": 1 }, { "part": "disk", "count": 2 }])
    );
    let warned: Vec<_> = answer
        .warnings
        .iter()
        .map(|w| (&*w.code, w.part.as_deref()))
        .collect();
    assert_eq!(
        warned,
        [
            ("DOES_NOT_FIT", Some("tower")),
            ("DOES_NOT_FIT", Some("disk"))
        ]
    );
    assert_eq!(on_plates(&path), [(1, vec!["cube 1".to_owned()])]);
    // Nor does it go there by hand.
    for part in ["disk", "tower"] {
        let (field, message) = refused(
            &mut path,
            "change_plates",
            json!({ "place": { "part": part } }),
        );
        assert_eq!(field.as_deref(), Some("place.part"));
        assert_eq!(
            message,
            format!("{part} fits no plate of its printer as it lies")
        );
    }
}

/// ACW-281 (F-802): what fits its plate only on the slant gets a plate to
/// itself, in the middle and turned, by arranging and by hand.
#[test]
fn a_part_longer_than_the_plate_lies_on_the_slant() {
    let (mut path, worker) = project(&[("beam", 277.0, 20.0), ("cube", 40.0, 40.0)]);
    let answer = arrange(&mut path, &[("beam", 2), ("cube", 1)]);
    assert_eq!(answer.measure["left"], json!([]));
    assert!(answer.warnings.is_empty(), "{:?}", answer.warnings);
    assert_eq!(
        on_plates(&path),
        [
            (1, vec!["cube 1".to_owned()]),
            (2, vec!["beam 1".to_owned()]),
            (3, vec!["beam 2".to_owned()]),
        ]
    );
    let lies = |path: &CommandPath, plate: usize| {
        let piece = &model(path).plates().0[plate].pieces[0];
        (piece.x_mm, piece.y_mm, piece.turn_deg)
    };
    assert_eq!(lies(&path, 1), (128.0, 128.0, 45));
    assert!(whys(&now(&mut path)).iter().all(Vec::is_empty));

    // The file holds it turned, and no slicer moves it.
    let file = done(&mut path, "export_plate", json!({ "plate": 2 }));
    assert_eq!(file.measure.get("slicer_move_mm"), None);
    let written = worker.written.lock().unwrap().pop().unwrap();
    assert!(
        written.to_string().contains(r#""turn_deg":45"#),
        "{written}"
    );

    // By hand it goes there too, and no other way.
    let place = |turn: Value| json!({ "place": { "part": "beam", "copy": 1, "turn_deg": turn } });
    let took = json!({ "take_off": [{ "part": "beam", "copy": 2 }] });
    done(&mut path, "change_plates", took);
    let added = done(
        &mut path,
        "change_plates",
        json!({ "place": { "part": "beam" } }),
    );
    assert_eq!(added.measure["placed"]["turn_deg"], 45);
    assert_eq!(added.measure["placed"]["at_mm"], json!([128.0, 128.0]));
    let (_, why) = refused(&mut path, "change_plates", place(json!(0)));
    assert!(why.contains("beam"), "{why}");
    // The other way round, it is clear as well.
    let turned = done(&mut path, "change_plates", place(json!(135)));
    assert_eq!(turned.measure["placed"]["turn_deg"], 135);
}

/// Arranging goes round a locked plate, and nothing changes on it by hand.
#[test]
fn a_locked_plate_stays_as_it_is() {
    let (mut path, _) = project(&[("cube", 40.0, 40.0), ("ring", 50.0, 5.0)]);
    arrange(&mut path, &[("cube", 2)]);
    done(
        &mut path,
        "change_plates",
        json!({ "lock": { "plate": 1, "locked": true } }),
    );
    let locked = model(&path).plates().0[0].clone();
    assert!(locked.locked);
    arrange(&mut path, &[("cube", 1), ("ring", 1)]);
    assert_eq!(model(&path).plates().0[0], locked);
    // The third cube is number 3: 1 and 2 lie on the locked plate.
    assert_eq!(
        on_plates(&path)[1],
        (2, vec!["cube 3".into(), "ring 1".into()])
    );

    let locked_out = "plate 1 is locked; unlock it first";
    for (input, field) in [
        (
            json!({ "place": { "part": "cube", "copy": 1, "at_mm": [100.0, 100.0] } }),
            "place.plate",
        ),
        (
            json!({ "place": { "part": "ring", "copy": 1, "plate": 1 } }),
            "place.plate",
        ),
        (
            json!({ "take_off": [{ "part": "cube", "copy": 2 }] }),
            "take_off[0]",
        ),
    ] {
        let (at, message) = refused(&mut path, "change_plates", input);
        assert_eq!((at.as_deref(), &*message), (Some(field), locked_out));
    }
    // One more ring goes to the plate that is open.
    let answer = done(
        &mut path,
        "change_plates",
        json!({ "place": { "part": "ring" } }),
    );
    assert_eq!(answer.measure["placed"]["plate"], 2);
    assert_eq!(answer.measure["placed"]["copy"], 2);
    done(
        &mut path,
        "change_plates",
        json!({ "lock": { "plate": 1, "locked": false } }),
    );
    done(
        &mut path,
        "change_plates",
        json!({ "take_off": [{ "part": "cube", "copy": 2 }] }),
    );
}

/// A piece goes where the user puts it, or to the nearest place that is
/// free, on its plate, on another or on a new one.
#[test]
fn a_piece_moves_where_there_is_room() {
    let (mut path, _) = project(&[
        ("cube", 40.0, 40.0),
        ("bar", 120.0, 10.0),
        ("clip_petg", 30.0, 5.0),
    ]);
    arrange(&mut path, &[("cube", 2), ("bar", 1)]);
    let place = |path: &mut CommandPath, input: Value| {
        done(path, "change_plates", json!({ "place": input })).measure["placed"].clone()
    };
    // Free: exactly there.
    let at = place(
        &mut path,
        json!({ "part": "cube", "copy": 1, "at_mm": [200.0, 200.0] }),
    );
    assert_eq!(
        at,
        json!({ "plate": 1, "copy": 1, "at_mm": [200.0, 200.0], "turn_deg": 0 })
    );
    // On top of it: beside it, at the slicer's distance.
    let at = place(
        &mut path,
        json!({ "part": "cube", "copy": 2, "at_mm": [195.0, 200.0] }),
    );
    assert_eq!(at["at_mm"], json!([200.0 - 40.0 - APART_MM, 200.0]));
    // Turned, it needs its place again: 120 mm along Y.
    let at = place(
        &mut path,
        json!({ "part": "bar", "copy": 1, "turn_deg": 90, "at_mm": [60.0, 20.0] }),
    );
    assert_eq!(
        (&at["turn_deg"], &at["at_mm"][0]),
        (&json!(90), &json!(60.0))
    );
    assert!(at["at_mm"][1].as_f64().unwrap() >= 60.0);
    assert!(whys(&now(&mut path)).iter().all(Vec::is_empty));
    // To a plate that is not there yet, which leaves the others.
    let at = place(&mut path, json!({ "part": "bar", "copy": 1, "plate": 2 }));
    assert_eq!((&at["plate"], &at["turn_deg"]), (&json!(2), &json!(90)));
    assert_eq!(on_plates(&path)[1], (2, vec!["bar 1".into()]));
    // And back: plate 2 is empty, so it is gone.
    place(&mut path, json!({ "part": "bar", "copy": 1, "plate": 1 }));
    assert_eq!(on_plates(&path).len(), 1);

    // One material a plate.
    let clip = json!({ "place": { "part": "clip_petg", "plate": 1 } });
    let (field, message) = refused(&mut path, "change_plates", clip);
    assert_eq!(field.as_deref(), Some("place.plate"));
    assert_eq!(
        message,
        "plate 1 is made for another printer or material than clip_petg"
    );
    let at = place(&mut path, json!({ "part": "clip_petg" }));
    assert_eq!(at["plate"], 2);
    let (_, message) = refused(
        &mut path,
        "change_plates",
        json!({ "place": { "part": "cube", "copy": 7 } }),
    );
    assert_eq!(message, "piece 7 of cube lies on no plate");
}

/// Two parts that fill a plate each: the second finds no room beside the
/// first, and gets a plate of its own when nobody names one.
#[test]
fn a_full_plate_takes_nothing_more() {
    let (mut path, _) = project(&[("big", 200.0, 10.0), ("other", 180.0, 10.0)]);
    arrange(&mut path, &[("big", 1)]);
    let (field, message) = refused(
        &mut path,
        "change_plates",
        json!({ "place": { "part": "other", "plate": 1 } }),
    );
    assert_eq!(field.as_deref(), Some("place.plate"));
    assert_eq!(message, "plate 1 has no room for other");
    let answer = done(
        &mut path,
        "change_plates",
        json!({ "place": { "part": "other" } }),
    );
    assert_eq!(answer.measure["placed"]["plate"], 2);
}

#[test]
fn a_call_changes_one_thing_and_names_it_right() {
    let (mut path, _) = project(&[("cube", 40.0, 40.0), ("ring", 50.0, 5.0)]);
    arrange(&mut path, &[("cube", 1)]);
    for (tool, input, field) in [
        ("change_plates", json!({}), "place"),
        (
            "change_plates",
            json!({ "lock": { "plate": 1, "locked": true }, "take_off": [{ "part": "cube", "copy": 1 }] }),
            "place",
        ),
        (
            "change_plates",
            json!({ "place": { "part": "cube", "copy": 1, "turn_deg": 360 } }),
            "place.turn_deg",
        ),
        (
            "change_plates",
            json!({ "place": { "part": "cube", "plate": 100 } }),
            "place.plate",
        ),
        (
            "change_plates",
            json!({ "place": { "part": "cube", "at_mm": [1e6, 0.0] } }),
            "place.at_mm",
        ),
        (
            "change_plates",
            json!({ "lock": { "plate": 4, "locked": true } }),
            "lock.plate",
        ),
        (
            "arrange_plates",
            json!({ "pieces": [{ "part": "cube", "count": 0 }] }),
            "pieces[0].count",
        ),
        (
            "arrange_plates",
            json!({ "pieces": [{ "part": "cube", "count": 1 }, { "part": "cube", "count": 1 }] }),
            "pieces[1].part",
        ),
        (
            "arrange_plates",
            json!({ "pieces": [{ "part": "gone", "count": 1 }] }),
            "part",
        ),
        ("export_plate", json!({ "plate": 0 }), "plate"),
        ("export_plate", json!({ "plate": 3 }), "plate"),
        ("record_plate", json!({ "plate": 3 }), "plate"),
        (
            "record_plate",
            json!({ "plate": 1, "failed": [{ "part": "cube", "copy": 2 }] }),
            "failed[0]",
        ),
        (
            "record_print",
            json!({ "part": "cube", "result": "ok", "piece_count": 0 }),
            "piece_count",
        ),
    ] {
        let (at, message) = refused(&mut path, tool, input.clone());
        assert_eq!(at.as_deref(), Some(field), "{tool} {input}: {message}");
    }
    let (_, message) = refused(
        &mut path,
        "arrange_plates",
        json!({ "pieces": [{ "part": "cube", "count": 300 }, { "part": "ring", "count": 1 }] }),
    );
    assert_eq!(message, "at most 300 pieces lie on plates");
}

/// A part that hangs over gets supports in the slicer, so it keeps more room
/// around it.
#[test]
fn a_part_with_supports_keeps_its_distance() {
    let (mut path, _) = project(&[("cube", 40.0, 40.0), ("hook", 40.0, 40.0)]);
    arrange(&mut path, &[("cube", 1), ("hook", 1)]);
    let plates = &model(&path).plates().0;
    let [a, b] = &plates[0].pieces[..] else {
        panic!("{plates:?}")
    };
    let apart = (a.x_mm - b.x_mm).abs().max((a.y_mm - b.y_mm).abs()) - 40.0;
    assert_eq!(apart, 15.0);
    let file = done(&mut path, "export_plate", json!({ "plate": 1 }));
    assert_eq!(file.measure["supports"], true);
    assert_eq!(file.measure["support_angle_deg"], 44);
}

/// The file the app has sliced says which parts get supports, so that the
/// slicer gives none to the others, which lie nearer to each other than its
/// supports reach. The one the user opens carries no settings (F-509).
#[test]
fn only_the_parts_that_need_supports_are_sliced_with_them() {
    let (mut path, worker) = project(&[
        ("bar", 80.0, 10.0),
        ("cube", 40.0, 40.0),
        ("hook", 40.0, 40.0),
    ]);
    let told = |request: &Value| -> Vec<(String, Value)> {
        let parts = request["parts"].as_array().unwrap().iter();
        parts
            .map(|p| (p["part"].as_str().unwrap().into(), p["supports"].clone()))
            .collect()
    };
    arrange(&mut path, &[("bar", 2), ("cube", 1), ("hook", 1)]);
    now(&mut path);
    let question = path.plate_file_question(1).unwrap();
    let expected = [("bar", false), ("cube", false), ("hook", true)];
    assert_eq!(
        told(question.call()),
        expected.map(|(part, supports)| (part.to_owned(), json!(supports)))
    );
    let to_slice = path.plate_to_slice(1).unwrap();
    assert!(to_slice.supports);

    done(&mut path, "export_plate", json!({ "plate": 1 }));
    let mut opened = question.call().clone();
    for part in opened["parts"].as_array_mut().unwrap() {
        part.as_object_mut().unwrap().remove("supports");
    }
    assert_eq!(worker.written.lock().unwrap()[0], opened);

    // Without a part that needs them, supports are off for the whole plate.
    arrange(&mut path, &[("bar", 2), ("cube", 1)]);
    now(&mut path);
    assert!(!path.plate_to_slice(1).unwrap().supports);
    let question = path.plate_file_question(1).unwrap();
    assert!(told(question.call()).iter().all(|(_, s)| s.is_null()));
}

/// The file holds each part once and every piece where the window shows it.
/// It is named after the plate's version, which a move changes.
#[test]
fn a_plate_goes_out_as_one_file() {
    let (path, worker) = project(&[("cube", 40.0, 40.0), ("bar", 120.0, 10.0)]);
    let studio = Studio::default();
    let mut path = path.with_slicer(Box::new(studio.clone()));
    arrange(&mut path, &[("cube", 2), ("bar", 1)]);
    let file = done(&mut path, "export_plate", json!({ "plate": 1 }));
    assert!(file.warnings.is_empty(), "{file:?}");
    let version = file.measure["version"].as_str().unwrap().to_owned();
    assert_eq!(
        file.measure["file"],
        format!("exports/plate-1-{version}-print.3mf")
    );
    assert_eq!(file.measure["piece_count"], 3);
    assert_eq!(
        file.measure["made_for"],
        "Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate"
    );
    assert_eq!(file.affected, ["bar", "cube"]);
    assert_eq!(file.change, None);
    let shown = now(&mut path);
    assert!(shown[0].version.as_ref().unwrap().starts_with(&version));
    assert!(studio.0.lock().unwrap().is_empty());

    let written = worker.written.lock().unwrap()[0].clone();
    let parts: Vec<&str> = written["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["part"].as_str().unwrap())
        .collect();
    assert_eq!(parts, ["bar", "cube"]);
    let lies: Vec<Value> = written["parts"][1]["pieces"].as_array().unwrap().clone();
    let plates = model(&path).plates();
    let expected: Vec<Value> = [1, 2]
        .map(|copy| plates.find(&piece("cube", copy)).unwrap().1)
        .iter()
        .map(|p| json!({ "center_mm": [p.x_mm, p.y_mm], "turn_deg": p.turn_deg }))
        .collect();
    assert_eq!(lies, expected);
    assert_eq!(written["metadata"]["name"], "Plate 1");
    assert_eq!(written["metadata"]["material"], "pla");
    assert_eq!(written["metadata"]["layer_height_mm"], "0.2");

    // The same plate is the same file; a piece that moved makes another.
    let again = done(
        &mut path,
        "export_plate",
        json!({ "plate": 1, "open": true }),
    );
    assert_eq!(again.measure["file"], file.measure["file"]);
    assert_eq!(again.measure["slicer"], "Bambu Studio");
    assert_eq!(
        *studio.0.lock().unwrap(),
        [file.measure["file"].as_str().unwrap()]
    );
    done(
        &mut path,
        "change_plates",
        json!({ "place": { "part": "cube", "copy": 1, "at_mm": [30.0, 230.0] } }),
    );
    let moved = done(&mut path, "export_plate", json!({ "plate": 1 }));
    assert_ne!(moved.measure["version"], json!(version));
}

/// F-807: a plate goes to the program that prints it under the name of the
/// file for the slicer, so both say which version of the plate they are.
#[test]
fn a_plate_is_printed_as_one_job() {
    let (path, _) = project(&[("cube", 40.0, 40.0), ("bar", 120.0, 10.0)]);
    let dialog = Dialog::default();
    let mut path = path.with_sender(Box::new(dialog.clone()));
    let print = json!({ "plate": 1, "job": JOB });
    let (field, _) = refused(&mut path, "start_print", print.clone());
    assert_eq!(field.as_deref(), Some("plate"));
    arrange(&mut path, &[("cube", 2), ("bar", 1)]);
    let file = done(&mut path, "export_plate", json!({ "plate": 1 }));
    let sent = done(&mut path, "start_print", print);
    let version = file.measure["version"].as_str().unwrap();
    assert_eq!(
        *dialog.0.lock().unwrap(),
        [format!("plate-1-{version}-print")]
    );
    assert_eq!(sent.measure["sent_to"], "Bambu Connect");
    assert_eq!((sent.affected, sent.change), (vec![], None));
}

/// NF-19: a refusal names its reason, so the window can say it in the user's
/// language.
#[test]
fn a_refusal_says_why_as_data() {
    let (mut path, _) = project(&[("cube", 200.0, 40.0), ("tower", 50.0, 400.0)]);
    arrange(&mut path, &[("cube", 1)]);
    let mut why = |lock: bool, place: Value| {
        done(
            &mut path,
            "change_plates",
            json!({ "lock": { "plate": 1, "locked": lock } }),
        );
        let input = json!({ "place": place });
        let refused = hand(&mut path, "change_plates", input).error.unwrap();
        serde_json::to_value(&refused.why).unwrap()
    };
    let second = json!({ "part": "cube", "plate": 1 });
    assert_eq!(
        why(false, second.clone()),
        json!({ "kind": "plate_full", "plate": 1 })
    );
    assert_eq!(
        why(true, second),
        json!({ "kind": "plate_locked", "plate": 1 })
    );
    assert_eq!(
        why(false, json!({ "part": "tower" })),
        json!({ "kind": "fits_no_plate" })
    );
}

/// F-704, F-709: a file to design around is not printed, so it goes on no
/// plate. A part that is designed with one goes there, and the plate's file
/// says that the license does not let the user pass that file on.
#[test]
fn a_file_to_design_around_lies_on_no_plate() {
    const FILE: &str = "5e884898da28047151d0e56f8dc6292773603d0d6aabbdd62a11ef721d1542d8.step";
    let (mut path, _) = project(&[("cube", 40.0, 40.0)]);
    done(&mut path, "create_part", json!({ "part": "motor" }));
    done(
        &mut path,
        "keep_reference",
        json!({ "file": FILE, "name": "motor.step", "bytes": 1200, "may_share": false }),
    );
    for part in ["motor", "cube"] {
        let import = json!({ "part": part, "id": "motor_model", "intent": "To design around",
                             "file": FILE, "on": { "plane": "XY" } });
        done(&mut path, "add_import", import);
    }
    for (tool, input) in [
        (
            "arrange_plates",
            json!({ "pieces": [{ "part": "motor", "count": 1 }] }),
        ),
        ("change_plates", json!({ "place": { "part": "motor" } })),
    ] {
        let (_, message) = refused(&mut path, tool, input);
        assert!(message.contains("nothing of that is printed"), "{message}");
    }
    arrange(&mut path, &[("cube", 1)]);
    let file = done(&mut path, "export_plate", json!({ "plate": 1 }));
    let warned: Vec<_> = file
        .warnings
        .iter()
        .map(|w| (&*w.code, w.part.as_deref()))
        .collect();
    assert_eq!(warned, [("REFERENCE_LICENSE", Some("cube"))]);
}

/// F-404: what the user buys leaves its plate and goes on none.
#[test]
fn a_bought_part_lies_on_no_plate() {
    let (mut path, _) = project(&[("cube", 40.0, 40.0), ("rod", 60.0, 5.0)]);
    arrange(&mut path, &[("cube", 1), ("rod", 1)]);
    done(
        &mut path,
        "set_target",
        json!({ "part": "rod", "bought": true }),
    );
    let stand = model(&path).plates().standing(model(&path));
    let lie: Vec<&str> = stand
        .iter()
        .flat_map(|plate| plate.pieces.iter().map(|piece| &*piece.part))
        .collect();
    assert_eq!(lie, ["cube"]);
    let (_, message) = refused(
        &mut path,
        "arrange_plates",
        json!({ "pieces": [{ "part": "rod", "count": 1 }] }),
    );
    assert!(message.contains("nobody prints it"), "{message}");
}

/// A part that grew where it lies runs into its neighbour: the window says
/// so, the plate is not written, and arranging again mends it.
#[test]
fn a_part_that_grew_needs_a_new_layout() {
    let (mut path, worker) = project(&[("cube", 40.0, 40.0), ("ring", 40.0, 5.0)]);
    arrange(&mut path, &[("cube", 2), ("ring", 1)]);
    let grow = |path: &mut CommandPath, d: f64| {
        done(
            path,
            "set_parameter",
            json!({ "name": "ring_d", "value": format!("{d} mm") }),
        );
    };
    // Nearer than a slicer puts them, but not into each other.
    grow(&mut path, 46.0);
    let near = whys(&now(&mut path));
    assert!(
        near.iter()
            .flatten()
            .all(|why| matches!(why, Blocked::TooNear(_))),
        "{near:?}"
    );
    assert!(near.iter().flatten().count() > 0);
    let file = done(&mut path, "export_plate", json!({ "plate": 1 }));
    assert!(file.warnings.iter().all(|w| w.code == "PIECES_TOO_NEAR"));
    assert!(!file.warnings.is_empty());

    grow(&mut path, 60.0);
    let blocked = whys(&now(&mut path));
    assert!(
        blocked
            .iter()
            .flatten()
            .any(|why| *why == Blocked::Piece(piece("ring", 1)))
    );
    let before = worker.written.lock().unwrap().len();
    let (field, message) = refused(&mut path, "export_plate", json!({ "plate": 1 }));
    assert_eq!(field.as_deref(), Some("plate"));
    assert!(
        message.ends_with("on plate 1; arrange the plates again"),
        "{message}"
    );
    assert_eq!(worker.written.lock().unwrap().len(), before);
    arrange(&mut path, &[("cube", 2), ("ring", 1)]);
    done(&mut path, "export_plate", json!({ "plate": 1 }));

    // One that reaches past the plate is refused too.
    grow(&mut path, 300.0);
    let (_, message) = refused(&mut path, "export_plate", json!({ "plate": 1 }));
    assert_eq!(
        message,
        "ring does not fit where it lies on plate 1; arrange the plates again"
    );
    // And one that does not rebuild says where.
    done(
        &mut path,
        "set_parameter",
        json!({ "name": "ring_d", "value": "40 mm" }),
    );
}

/// ACW-265: a slicer moves everything on a plate to its middle. The plate says
/// how far, what then lies in the cutter's corner, and so does its file.
#[test]
fn a_plate_says_where_the_slicer_moves_it() {
    let (mut path, _) = project(&[("cube", 40.0, 40.0), ("bar", 200.0, 10.0)]);
    let place = |path: &mut CommandPath, part: &str, at: [f64; 2], turn: u16| {
        let place = json!({ "part": part, "copy": 1, "at_mm": at, "turn_deg": turn });
        done(path, "change_plates", json!({ "place": place }));
    };
    // Laid out by the app, it lies where the slicer puts it.
    arrange(&mut path, &[("cube", 1), ("bar", 1)]);
    assert_eq!(now(&mut path)[0].in_slicer, None);
    let file = done(&mut path, "export_plate", json!({ "plate": 1 }));
    assert_eq!(file.measure.get("slicer_move_mm"), None);

    // By hand it lies elsewhere, and the slicer moves both as one.
    place(&mut path, "bar", [190.0, 110.0], 90);
    place(&mut path, "cube", [100.0, 30.0], 0);
    let there = now(&mut path)[0].in_slicer.clone().unwrap();
    assert_eq!(there.move_mm, [-32.0, 18.0]);
    assert_eq!(there.in_the_way, []);
    let file = done(&mut path, "export_plate", json!({ "plate": 1 }));
    assert_eq!(file.measure["slicer_move_mm"], json!([-32.0, 18.0]));
    assert!(file.warnings.is_empty(), "{:?}", file.warnings);

    // The cube is clear of the corner here, and in it over there.
    place(&mut path, "bar", [206.0, 110.0], 90);
    place(&mut path, "cube", [40.0, 20.0], 0);
    let plate = now(&mut path).remove(0);
    assert!(plate.is_printable());
    let there = plate.in_slicer.unwrap();
    assert_eq!(there.move_mm, [-10.0, 23.0]);
    assert_eq!(there.in_the_way, [piece("cube", 1)]);
    let file = done(&mut path, "export_plate", json!({ "plate": 1 }));
    let [warning] = file.warnings.as_slice() else {
        panic!("one warning: {:?}", file.warnings);
    };
    assert_eq!(warning.code, "MOVED_INTO_THE_WAY");
    assert_eq!(warning.part.as_deref(), Some("cube"));
}

/// ACW-265: what the app adds to a plate stays clear in the slicer too.
#[test]
fn what_joins_a_plate_stays_clear_where_the_slicer_moves_it() {
    let sizes = [
        ("bar", 200.0, 10.0),
        ("cube", 30.0, 40.0),
        ("slab", 148.0, 10.0),
    ];
    // The bar, 100 mm wide and 200 mm long, lies in the back right corner. So
    // the slicer moves what joins it to the left and to the front: a cube
    // beside the cutter's corner, or a slab as near to the middle of the plate
    // as it goes, would come to lie on that corner.
    let place = json!({ "part": "bar", "copy": 1, "at_mm": [206.0, 156.0], "turn_deg": 90 });
    let joined = [
        // "Put on a plate" looks for a place from the front left corner on.
        (
            "arrange_plates",
            json!({ "pieces": [{ "part": "cube", "count": 1 }], "keep_plates": true }),
        ),
        // "One more" and "Move to plate" look from the middle on.
        (
            "change_plates",
            json!({ "place": { "part": "slab", "plate": 1 } }),
        ),
    ];
    for (tool, input) in joined {
        let (mut path, _) = project(&sizes);
        arrange(&mut path, &[("bar", 1)]);
        done(&mut path, "change_plates", json!({ "place": place }));
        done(&mut path, tool, input);
        assert_eq!(on_plates(&path).len(), 1, "{tool}");
        let plate = now(&mut path).remove(0);
        assert_eq!(plate.pieces.len(), 2, "{tool}");
        let hit = plate.in_slicer.map(|there| there.in_the_way);
        assert!(hit.is_none_or(|pieces| pieces.is_empty()), "{tool}");
    }
}

/// The whole plate printed: what came out leaves it with a record for each
/// part, what failed stays for the next try, and one undo takes it back.
#[test]
fn a_whole_plate_is_recorded_with_what_failed() {
    let (mut path, _) = project(&[("cube", 40.0, 40.0), ("wheel", 60.0, 20.0)]);
    arrange(&mut path, &[("cube", 1), ("wheel", 4)]);
    done(
        &mut path,
        "change_plates",
        json!({ "lock": { "plate": 1, "locked": true } }),
    );
    let before = model(&path).clone();
    let answer = done(
        &mut path,
        "record_plate",
        json!({ "plate": 1, "failed": [{ "part": "wheel", "copy": 3 }], "note": "Came loose" }),
    );
    assert_eq!(answer.affected, ["cube", "wheel"]);
    let now = model(&path);
    let records: Vec<_> = now
        .prints()
        .map(|(_, r)| {
            (
                r.part.as_str(),
                r.result,
                r.pieces,
                r.note.as_deref(),
                r.at.as_str(),
            )
        })
        .collect();
    assert_eq!(
        records,
        [
            ("cube", PrintResult::Ok, Some(1), None, AT),
            (
                "wheel",
                PrintResult::Failed,
                Some(1),
                Some("Came loose"),
                AT
            ),
            ("wheel", PrintResult::Ok, Some(3), None, AT),
        ]
    );
    assert_eq!(on_plates(&path), [(1, vec!["wheel 3".to_owned()])]);
    let version = version_of(now, "wheel");
    assert_eq!(plates::printed(now, "wheel", &version, 4), 3);

    // The next try: everything came out, and the plate is gone.
    done(
        &mut path,
        "record_plate",
        json!({ "plate": 1, "note": "Fine" }),
    );
    assert!(model(&path).plates().is_empty());
    assert_eq!(plates::printed(model(&path), "wheel", &version, 4), 4);
    let notes: Vec<_> = model(&path)
        .prints()
        .filter_map(|(_, r)| r.note.clone())
        .collect();
    assert_eq!(notes, ["Came loose", "Fine"]);
    for _ in 0..2 {
        undo(&mut path);
    }
    assert_eq!(*model(&path), before);
}

/// A part of which the user printed some alone says how many.
#[test]
fn a_print_of_one_part_can_be_of_some_pieces() {
    let (mut path, _) = project(&[("wheel", 60.0, 20.0)]);
    let answer = done(
        &mut path,
        "record_print",
        json!({ "part": "wheel", "result": "ok", "piece_count": 2 }),
    );
    assert_eq!(answer.measure["piece_count"], 2);
    let version = version_of(model(&path), "wheel");
    assert_eq!(plates::printed(model(&path), "wheel", &version, 4), 2);
}

/// A record that names no number keeps how many the project needed when it
/// was made: a wheel that is printed once and then stands at three more
/// places is still to print three times.
#[test]
fn a_print_counts_only_the_pieces_there_were() {
    let (mut path, _) = project(&[("wheel", 60.0, 20.0)]);
    done(
        &mut path,
        "set_skeleton",
        json!({ "name": "middle", "point_mm": [0, 0, 0], "intent": "The middle of the car" }),
    );
    let place = |path: &mut CommandPath, corner: u32| {
        done(
            path,
            "place_part",
            json!({ "part": "wheel", "place": format!("wheel_{corner}"), "on": { "skeleton": "middle" },
                    "offset_mm": [corner * 100, 0, 0], "intent": "A corner of the car" }),
        );
    };
    place(&mut path, 1);
    let answer = done(
        &mut path,
        "record_print",
        json!({ "part": "wheel", "result": "ok" }),
    );
    assert_eq!(answer.measure["piece_count"], 1);
    for corner in 2..=4 {
        place(&mut path, corner);
    }
    let needed = |path: &CommandPath| {
        let state = model(path);
        shopping::pieces(state, &state.params().evaluate())["wheel"]
    };
    assert_eq!(needed(&path), 4);
    let version = version_of(model(&path), "wheel");
    assert_eq!(plates::printed(model(&path), "wheel", &version, 4), 1);
    // The next print without a number is of all four.
    let answer = done(
        &mut path,
        "record_print",
        json!({ "part": "wheel", "result": "ok" }),
    );
    assert_eq!(answer.measure["piece_count"], 4);
    assert_eq!(plates::printed(model(&path), "wheel", &version, 4), 4);
}

/// A deleted part takes its pieces off the plates, so a new part with its id
/// lies nowhere. Undo brings the part back to its place.
#[test]
fn a_deleted_part_leaves_its_plates() {
    let (mut path, _) = project(&[("cube", 40.0, 40.0), ("ring", 50.0, 5.0)]);
    arrange(&mut path, &[("cube", 2), ("ring", 1)]);
    done(
        &mut path,
        "change_plates",
        json!({ "lock": { "plate": 1, "locked": true } }),
    );
    let before = model(&path).plates().clone();
    done(&mut path, "delete_part", json!({ "part": "ring" }));
    assert_eq!(
        on_plates(&path),
        [(1, vec!["cube 1".to_string(), "cube 2".to_string()])]
    );
    undo(&mut path);
    assert_eq!(*model(&path).plates(), before);
}

/// A slicer may count from another point than the corner of the area the
/// printer prints in. The file then holds the pieces in the slicer's
/// coordinates, and the plates stay in the app's own.
#[test]
fn a_file_counts_from_where_the_slicer_does() {
    let mut state = state(&[("cube", 40.0, 40.0)]);
    let mut target = state.target(PLA).unwrap().clone();
    target["printer"]["usable"]["corner_mm"] = json!([-128.0, 25.5]);
    state
        .apply(&ChangeSet::default().set_target(PLA, target))
        .unwrap();
    let worker = Worker::default();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(worker.clone()),
        Transactions::new(state, 1),
    );
    arrange(&mut path, &[("cube", 1)]);
    let lies = model(&path)
        .plates()
        .find(&piece("cube", 1))
        .unwrap()
        .1
        .clone();
    assert_eq!([lies.x_mm, lies.y_mm], [128.0, 128.0]);
    done(&mut path, "export_plate", json!({ "plate": 1 }));
    let written = worker.written.lock().unwrap()[0].clone();
    assert_eq!(
        written["parts"][0]["pieces"],
        json!([{ "center_mm": [0.0, 153.5], "turn_deg": 0 }])
    );
}

/// NF-09: a plate is written at the project's resolution and says so in its
/// name. At the finest the request is the one it always was.
#[test]
fn a_plate_goes_out_at_the_projects_resolution() {
    let (mut path, worker) = project(&[("cube", 40.0, 40.0)]);
    arrange(&mut path, &[("cube", 1)]);
    let fine = done(&mut path, "export_plate", json!({ "plate": 1 }));
    hand(
        &mut path,
        "set_export_resolution",
        json!({ "resolution": "coarse" }),
    );
    let coarse = done(&mut path, "export_plate", json!({ "plate": 1 }));
    let version = fine.measure["version"].as_str().unwrap();
    assert_eq!(coarse.measure["version"], json!(version));
    assert_eq!(
        coarse.measure["file"],
        format!("exports/plate-1-{version}-coarse-print.3mf")
    );
    let written = worker.written.lock().unwrap();
    assert_eq!(written[0].get("resolution"), None);
    assert_eq!(
        written[1]["resolution"],
        json!({ "max_error_mm": 0.1, "max_turn_deg": 30.0 })
    );
    let mut same = written[1].clone();
    same.as_object_mut().unwrap().remove("resolution");
    assert_eq!(same, written[0]);
}

/// A part that is made for something else since lies on no plate. The next
/// change of the plates forgets it.
#[test]
fn a_part_that_changed_its_material_leaves_its_plate() {
    let (mut path, _) = project(&[("cube", 40.0, 40.0), ("ring", 50.0, 5.0)]);
    arrange(&mut path, &[("cube", 2), ("ring", 1)]);
    done(
        &mut path,
        "set_target",
        json!({ "part": "ring", "printer": "bambu-lab-p1s", "material": "petg" }),
    );
    let plates = now(&mut path);
    assert_eq!(plates.len(), 1);
    assert_eq!(plates[0].pieces.len(), 2);
    assert_eq!(on_plates(&path)[0].1.len(), 3);
    let file = done(&mut path, "export_plate", json!({ "plate": 1 }));
    assert_eq!(file.affected, ["cube"]);
    done(
        &mut path,
        "change_plates",
        json!({ "lock": { "plate": 1, "locked": true } }),
    );
    assert_eq!(
        on_plates(&path),
        [(1, vec!["cube 1".into(), "cube 2".into()])]
    );
}

/// No model lays out, writes or records a plate: the user prints (F-810).
#[test]
fn no_model_sees_the_plates() {
    let registry = Registry::new();
    let calls: BTreeMap<&str, Value> = BTreeMap::from([
        ("arrange_plates", json!({ "pieces": [] })),
        (
            "change_plates",
            json!({ "lock": { "plate": 1, "locked": true } }),
        ),
        ("record_plate", json!({ "plate": 1 })),
        ("export_plate", json!({ "plate": 1 })),
    ]);
    for (tool, input) in calls {
        for ctx in [Context::agent(Phase::Act), Context::mcp_client()] {
            let err = registry.check(&ctx, tool, &input).err().unwrap();
            assert_eq!(err.code, ErrorCode::Denied, "{tool}");
        }
        assert!(
            registry.check(&Context::user(), tool, &input).is_ok(),
            "{tool}"
        );
    }
}

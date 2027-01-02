//! ACW-58 (F-509): `export_slicer_3mf@1` on the command path. The core
//! decides where the part goes on its target's plate and what the file
//! records (AD-04, AD-13); the geometry writes it.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_print::{Catalog, NozzleChoice, NozzleMaterial, Selection, Target};
use acw_tools::geometry::{FileLabel, Method};
use acw_tools::tools::export::{Exported, VERSION_DIGITS};
use acw_tools::{
    CommandPath, Confirmation, Context, CoreExecutor, Envelope, ErrorCode, Geometry, MemoryLog,
    Phase, Registry, Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-22T10:00:00Z";

/// A stand-in for the worker: it notes each export for a slicer, and fails
/// with the error it was given, if any. Its rebuild gives the part one body
/// with the box `box_mm`, along X, Y and Z, from the origin up; without
/// one, no body.
#[derive(Clone, Default)]
struct Files {
    asked: Arc<Mutex<Vec<(Value, Value, String)>>>,
    fails: Option<ToolError>,
    box_mm: Option<[f64; 3]>,
}

impl Geometry for Files {
    fn rebuild_part(&mut self, _request: &Value) -> Result<Value, ToolError> {
        Ok(match self.box_mm {
            None => Value::Null,
            Some(size) => json!({ "bodies": { "main": {
                "volume_mm3": size[0] * size[1] * size[2],
                "bbox_mm": { "min": [0.0, 0.0, 0.0], "max": size },
            } } }),
        })
    }

    fn export_for_slicer(
        &mut self,
        request: &Value,
        layout: &Value,
        label: &FileLabel,
    ) -> Result<Exported, ToolError> {
        self.asked
            .lock()
            .unwrap()
            .push((request.clone(), layout.clone(), label.version.clone()));
        if let Some(err) = &self.fails {
            return Err(err.clone());
        }
        Ok(Exported {
            file: format!("exports/{}-{}-print.3mf", label.name, label.version),
            version: label.version.clone(),
            bytes: 10,
            triangles: Some(12),
            volume_mm3: Some(1000.0),
            outline: None,
        })
    }
}

/// The built-in target for `printer` with `material`, and the printer's own
/// nozzle and plate.
fn target(printer: &str, material: &str) -> Target {
    let catalog = Catalog::builtin().unwrap();
    let mut selection = catalog.default_selection(printer).unwrap();
    selection.material = material.to_owned();
    catalog.resolve(&selection).unwrap()
}

fn graph(target: Option<&str>) -> Value {
    let mut graph = json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"], "aliases": {},
        "features": [
            { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "20 mm" } }] },
            { "type": "extrude", "id": "body", "intent": "i-1", "profile": "outline",
              "distance": "4 mm", "operation": "new" },
        ]
    });
    if let Some(name) = target {
        graph["target"] = json!(name);
    }
    graph
}

/// A round plate, 4 mm thick, made for `default` unless it names a target
/// of its own.
fn project(files: &Files, default: Option<&Target>, own: Option<&Target>) -> CommandPath {
    let record = Intent {
        part: Some("plate".into()),
        feature: None,
        text: "Why".into(),
        author: Author::User,
        at: AT.into(),
    };
    let mut change = ChangeSet::default()
        .set_part("plate", graph(own.map(|t| t.name()).as_deref()))
        .add_intent("i-1", record);
    for target in default.iter().chain(own.iter()) {
        change = change.set_target(&target.name(), serde_json::to_value(target).unwrap());
    }
    if let Some(target) = default {
        change = change.set_default_target(Some(&target.name()));
    }
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(files.clone()),
        Transactions::new(state, 1),
    )
}

fn hand(path: &mut CommandPath, input: &Value) -> Envelope {
    let based_on = path.transactions().revision();
    let envelope = path.hand(
        Request {
            tool: "export_slicer_3mf",
            input,
            confirmation: None,
            at: AT,
        },
        "edit",
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    );
    path.registry()
        .conforms("export_slicer_3mf", &envelope)
        .unwrap();
    envelope
}

fn plate() -> Value {
    json!({ "part": "plate" })
}

#[test]
fn the_file_goes_on_the_middle_of_the_target_s_plate_and_names_what_to_pick() {
    let files = Files::default();
    let p1s = target("bambu-lab-p1s", "pla");
    let mut path = project(&files, Some(&p1s), None);
    let revision = path.transactions().revision();
    let undo = path.transactions().undo_labels().count();
    let done = hand(&mut path, &plate());
    assert!(done.ok && done.change.is_none(), "{done:?}");
    // Exporting is no edit.
    assert_eq!(path.transactions().revision(), revision);
    assert_eq!(path.transactions().undo_labels().count(), undo);
    assert_eq!(done.affected, ["plate"]);
    let version = done.measure["version"].as_str().unwrap().to_owned();
    assert_eq!(version.len(), VERSION_DIGITS);
    assert_eq!(
        done.measure["file"],
        format!("exports/Plate-{version}-print.3mf")
    );
    assert_eq!(done.measure["target"], p1s.name());
    assert_eq!(
        done.measure["made_for"],
        "Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate"
    );
    let asked = files.asked.lock().unwrap();
    let (_, layout, short) = &asked[0];
    assert_eq!(short, &version);
    // The P1S prints on 256 x 256 mm from the plate's front-left corner.
    assert_eq!(layout["plate_center_mm"], json!([128.0, 128.0]));
    let metadata = &layout["metadata"];
    // The whole geometry hash, so a print record can find this version.
    let full = metadata["version"].as_str().unwrap();
    assert_eq!(full.len(), 64);
    assert!(full.starts_with(&version));
    for (key, value) in [
        ("part", "plate"),
        ("orientation", "as_modeled"),
        ("printer", "bambu-lab-p1s"),
        ("printer_name", "Bambu Lab P1S"),
        ("nozzle_mm", "0.4"),
        ("nozzle_material", "stainless_steel"),
        ("plate", "textured_pei"),
        ("plate_name", "Bambu Textured PEI Plate"),
        ("material", "pla"),
        ("material_name", "PLA"),
        ("filament", "Bambu PLA Basic"),
    ] {
        assert_eq!(metadata[key], value, "{key}");
    }
    assert_eq!(metadata["target"], p1s.name());
    assert_eq!(metadata["made_for"], done.measure["made_for"]);
    // Every value is text, as the 3MF stores it.
    assert!(metadata.as_object().unwrap().values().all(Value::is_string));
    // The settings Bambu Studio starts a 0.4 mm nozzle on (ACW-51), in the
    // answer and in the file.
    assert_eq!(
        done.measure["settings"],
        json!({
            "layer_height_mm": 0.2, "line_width_mm": 0.42, "wall_count": 2,
            "top_layer_count": 5, "bottom_layer_count": 3, "sparse_infill_pct": 15.0,
        })
    );
    for (key, value) in [
        ("layer_height_mm", "0.2"),
        ("line_width_mm", "0.42"),
        ("wall_count", "2"),
        ("top_layer_count", "5"),
        ("bottom_layer_count", "3"),
        ("sparse_infill_pct", "15"),
    ] {
        assert_eq!(metadata[key], value, "{key}");
    }
    assert!(done.warnings.is_empty(), "{:?}", done.warnings);
}

#[test]
fn the_settings_follow_the_target_s_nozzle() {
    let catalog = Catalog::builtin().unwrap();
    let selection = Selection {
        printer: "bambu-lab-p1s".into(),
        nozzle: NozzleChoice {
            diameter_mm: 0.6,
            material: NozzleMaterial::HardenedSteel,
        },
        plate: "textured_pei".into(),
        material: "pla".into(),
    };
    let wide = catalog.resolve(&selection).unwrap();
    let files = Files::default();
    let mut path = project(&files, Some(&wide), None);
    let done = hand(&mut path, &plate());
    assert_eq!(done.measure["settings"]["layer_height_mm"], 0.3);
    assert_eq!(done.measure["settings"]["line_width_mm"], 0.62);
    let metadata = files.asked.lock().unwrap()[0].1["metadata"].clone();
    assert_eq!(metadata["layer_height_mm"], "0.3");
}

#[test]
fn a_part_the_middle_puts_on_a_no_go_zone_moves_clear_of_it() {
    // ACW-58 review: centred on the P1S, a 240 x 220 mm part would lie on
    // the filament cutter stopper (x 0 to 18, y 0 to 28), where Verify's
    // fits_target finds it a place.
    let files = Files {
        box_mm: Some([240.0, 220.0, 10.0]),
        ..Files::default()
    };
    let p1s = target("bambu-lab-p1s", "pla");
    let mut path = project(&files, Some(&p1s), None);
    let done = hand(&mut path, &plate());
    assert!(done.ok, "{done:?}");
    let layout = files.asked.lock().unwrap()[0].1.clone();
    assert_eq!(layout["plate_center_mm"], json!([128.0, 139.0]));
    // The slicer moves it to the middle all the same, and the answer says so
    // (ACW-265).
    assert_eq!(done.measure["slicer_move_mm"], json!([0.0, -11.0]));
    let [warning] = done.warnings.as_slice() else {
        panic!("one warning: {:?}", done.warnings);
    };
    assert_eq!(warning.code, "MOVED_INTO_THE_WAY");
    assert_eq!(warning.part.as_deref(), Some("plate"));
}

#[test]
fn the_file_counts_from_where_the_slicer_does() {
    // Some presets count from the middle of the bed.
    let mut p1s = target("bambu-lab-p1s", "pla");
    p1s.printer.usable.corner_mm = [-128.0, -128.0];
    let files = Files::default();
    let mut path = project(&files, Some(&p1s), None);
    let done = hand(&mut path, &plate());
    assert!(done.ok && done.warnings.is_empty(), "{done:?}");
    let layout = files.asked.lock().unwrap()[0].1.clone();
    assert_eq!(layout["plate_center_mm"], json!([0.0, 0.0]));
}

#[test]
fn a_part_that_does_not_fit_goes_out_with_the_reason() {
    let p1s = target("bambu-lab-p1s", "pla");
    for (size, says, centre) in [
        // Too wide: it goes on the middle, and the slicer shows it off the plate.
        (
            [360.0, 20.0, 10.0],
            "reaches past the usable",
            [128.0, 128.0],
        ),
        // Too tall: it has a place on the plate, but not the height.
        ([20.0, 20.0, 300.0], "by 50 mm along Z", [128.0, 128.0]),
        // It reaches into the cutter stopper, and it is square: no turn
        // helps.
        (
            [250.0, 250.0, 10.0],
            "exclusion zone \"Filament cutter stopper\"",
            [128.0, 128.0],
        ),
    ] {
        let files = Files {
            box_mm: Some(size),
            ..Files::default()
        };
        let mut path = project(&files, Some(&p1s), None);
        let done = hand(&mut path, &plate());
        assert!(done.ok, "{done:?}");
        let [warning] = done.warnings.as_slice() else {
            panic!("one warning: {:?}", done.warnings);
        };
        assert_eq!(warning.code, "DOES_NOT_FIT");
        assert_eq!(warning.part.as_deref(), Some("plate"));
        let message = warning.message.as_deref().unwrap();
        assert!(message.starts_with("on the Bambu Lab P1S, "), "{message}");
        assert!(message.contains(says), "{size:?}: {message}");
        let layout = files.asked.lock().unwrap()[0].1.clone();
        assert_eq!(layout["plate_center_mm"], json!(centre), "{size:?}");
        assert_eq!(layout.get("turn_deg"), None, "{size:?}");
        assert_eq!(done.measure.get("turn_deg"), None, "{size:?}");
    }
}

/// ACW-281 (F-802): what fits its plate only turned about Z lies like that in
/// the file, and the answer says by how much.
#[test]
fn a_part_that_fits_only_turned_goes_out_turned() {
    let p1s = target("bambu-lab-p1s", "pla");
    for (size, turn) in [
        // As modeled, every place reaches into the cutter stopper.
        ([250.0, 230.0, 10.0], Some(90)),
        // Longer than the plate.
        ([277.0, 80.2, 93.2], Some(45)),
        // No turn is needed.
        ([250.0, 20.0, 10.0], None),
    ] {
        let files = Files {
            box_mm: Some(size),
            ..Files::default()
        };
        let mut path = project(&files, Some(&p1s), None);
        let done = hand(&mut path, &plate());
        assert!(done.ok, "{size:?}: {done:?}");
        let misfits = done.warnings.iter().any(|w| w.code == "DOES_NOT_FIT");
        assert!(!misfits, "{size:?}: {done:?}");
        let turned = turn.map(|turn| json!(turn));
        assert_eq!(done.measure.get("turn_deg"), turned.as_ref(), "{size:?}");
        let layout = files.asked.lock().unwrap()[0].1.clone();
        assert_eq!(layout.get("turn_deg"), turned.as_ref(), "{size:?}");
        if turn == Some(45) {
            assert_eq!(layout["plate_center_mm"], json!([128.0, 128.0]));
        }
    }
}

#[test]
fn a_part_made_for_its_own_target_goes_out_for_that_one() {
    let files = Files::default();
    let pla = target("bambu-lab-p1s", "pla");
    let petg = target("bambu-lab-p1p", "petg");
    let mut path = project(&files, Some(&pla), Some(&petg));
    let done = hand(&mut path, &plate());
    assert!(done.ok, "{done:?}");
    assert_eq!(done.measure["target"], petg.name());
    let metadata = files.asked.lock().unwrap()[0].1["metadata"].clone();
    assert_eq!(metadata["printer"], "bambu-lab-p1p");
    assert_eq!(metadata["material"], "petg");
}

#[test]
fn a_hardened_nozzle_is_named_in_the_file() {
    let catalog = Catalog::builtin().unwrap();
    let selection = Selection {
        printer: "bambu-lab-p1s".into(),
        nozzle: NozzleChoice {
            diameter_mm: 0.4,
            material: NozzleMaterial::HardenedSteel,
        },
        plate: "textured_pei".into(),
        material: "pa-cf".into(),
    };
    let hardened = catalog.resolve(&selection).unwrap();
    let files = Files::default();
    let mut path = project(&files, Some(&hardened), None);
    assert!(hand(&mut path, &plate()).ok);
    let metadata = files.asked.lock().unwrap()[0].1["metadata"].clone();
    assert_eq!(metadata["nozzle_material"], "hardened_steel");
    assert_eq!(metadata["material"], "pa-cf");
}

#[test]
fn what_the_app_cannot_place_is_refused_before_the_worker() {
    let files = Files::default();
    let p1s = target("bambu-lab-p1s", "pla");
    let mut path = project(&files, Some(&p1s), None);
    let err = hand(&mut path, &json!({ "part": "wing" })).error.unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.field.as_deref(), Some("part"));
    // A geometry that cannot measure the ways to lie knows no best one
    // (F-506).
    let best = json!({ "part": "plate", "orientation": "best" });
    let err = hand(&mut path, &best).error.unwrap();
    assert_eq!(err.code, ErrorCode::WorkerCrashed);
    assert!(files.asked.lock().unwrap().is_empty());
    let modeled = json!({ "part": "plate", "orientation": "as_modeled" });
    assert!(hand(&mut path, &modeled).ok);
}

#[test]
fn a_part_made_for_no_printer_has_no_plate_to_go_on() {
    let files = Files::default();
    let mut path = project(&files, None, None);
    let err = hand(&mut path, &plate()).error.unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.part.as_deref(), Some("plate"));
    assert!(err.message.contains("set_target"), "{}", err.message);
    assert!(files.asked.lock().unwrap().is_empty());
}

/// F-404: no printer gets a part the user buys.
#[test]
fn a_bought_part_goes_to_no_slicer() {
    let files = Files::default();
    let mut path = project(&files, Some(&target("bambu-lab-p1s", "pla")), None);
    let mut graph = graph(None);
    graph["bought"] = json!(true);
    let mut state = path.transactions().state().clone();
    state
        .apply(&ChangeSet::default().set_part("plate", graph))
        .unwrap();
    path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(files.clone()),
        Transactions::new(state, 0),
    );
    let err = hand(&mut path, &plate()).error.unwrap();
    assert!(err.message.contains("nobody prints it"), "{}", err.message);
    assert!(files.asked.lock().unwrap().is_empty());
}

#[test]
fn a_target_that_breaks_a_rule_is_never_used() {
    let files = Files::default();
    let p1s = target("bambu-lab-p1s", "pla");
    let path = project(&files, Some(&p1s), None);
    // Someone edited targets.lock by hand: the plate is not the printer's.
    let mut broken = serde_json::to_value(&p1s).unwrap();
    broken["plate"] = json!("glass");
    let mut state = path.transactions().state().clone();
    state
        .apply(&ChangeSet::default().set_target(&p1s.name(), broken))
        .unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(files.clone()),
        Transactions::new(state, 1),
    );
    let err = hand(&mut path, &plate()).error.unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert!(err.message.contains(&p1s.name()), "{}", err.message);
    assert!(err.message.contains("set_target"), "{}", err.message);
    assert!(files.asked.lock().unwrap().is_empty());
}

#[test]
fn a_turn_exports_what_it_built() {
    let files = Files::default();
    let p1s = target("bambu-lab-p1s", "pla");
    let mut path = project(&files, Some(&p1s), None);
    let agent = Context::agent(Phase::Act);
    let mut log = MemoryLog::default();
    path.begin(&agent, 1, AT, &mut log).unwrap();
    let mut call = |path: &mut CommandPath, tool: &str, input: &Value| {
        let request = Request {
            tool,
            input,
            confirmation: None,
            at: AT,
        };
        path.call(&agent, request, &mut log)
    };
    let set = json!({ "part": "plate", "id": "body", "set": { "distance_mm": 7.0 }, "intent": "Stiffer" });
    let edited = call(&mut path, "set_feature", &set);
    assert!(edited.ok, "{edited:?}");
    let staged = call(&mut path, "export_slicer_3mf", &plate());
    assert!(staged.ok, "{staged:?}");
    let saved = hand(&mut path, &plate());
    assert_ne!(staged.measure["version"], saved.measure["version"]);
    let asked = files.asked.lock().unwrap();
    let thickness: Vec<_> = asked
        .iter()
        .map(|(request, ..)| request["features"][1]["distance_mm"].clone())
        .collect();
    assert_eq!(thickness, [json!(7.0), json!(4.0)]);
}

/// `hand` checks each error against the tool's own list (Appendix A).
#[test]
fn failures_keep_to_the_tool_s_error_codes() {
    use ErrorCode::*;
    let feature = |code| ToolError::new(code, "why").at_feature("body");
    let p1s = target("bambu-lab-p1s", "pla");
    for (fails, code, at) in [
        (feature(KernelFailed), InvalidInput, Some("body")),
        (feature(RefNotFound), InvalidInput, Some("body")),
        // The part rebuilt; its file did not come out (AC-04).
        (ToolError::new(KernelFailed, "why"), CheckFailed, None),
        (ToolError::new(LimitExceeded, "why"), LimitExceeded, None),
        (ToolError::new(WorkerCrashed, "why"), WorkerCrashed, None),
    ] {
        let files = Files {
            fails: Some(fails),
            ..Files::default()
        };
        let mut path = project(&files, Some(&p1s), None);
        let err = hand(&mut path, &plate()).error.unwrap();
        assert_eq!((err.code, err.feature.as_deref()), (code, at));
        assert_eq!(err.part.as_deref(), Some("plate"));
        assert!(err.message.ends_with("why"), "{}", err.message);
    }
}

/// The file of the plate for a slicer, as the second worker answers for it.
fn written(name: &str) -> Result<Value, ToolError> {
    Ok(json!({ "file": name, "bytes": 10 }))
}

/// F-510: what a slicer works the print time out from is the file of the
/// tool, asked beside the model and kept in the project's cache alone.
#[test]
fn a_slicer_s_file_is_the_tool_s_and_is_asked_once() {
    let files = Files {
        box_mm: Some([20.0, 20.0, 4.0]),
        ..Files::default()
    };
    let p1s = target("bambu-lab-p1s", "pla");
    let mut path = project(&files, Some(&p1s), None);
    // Nothing of the part is worked out yet, and this look works out nothing.
    assert_eq!(path.to_slice("plate"), None);
    let question = path.slicer_file_question("plate").unwrap();
    assert_eq!(question.part(), "plate");
    assert_eq!(question.method(), Method::Export);
    assert!(files.asked.lock().unwrap().is_empty(), "it asks nobody");
    let waits = path.to_slice("plate").unwrap();
    assert_eq!(waits.target, p1s);
    assert!(waits.fits);
    assert_eq!(waits.file, None);
    assert!(path.still_asked(&question));

    path.answered(&question, written("plate.3mf")).unwrap();
    assert!(!path.still_asked(&question));
    assert_eq!(path.slicer_file_question("plate"), None);
    let there = path.to_slice("plate").unwrap();
    assert_eq!(there.file, Some(Ok("plate.3mf".into())));
    assert_eq!(there.key, waits.key);

    // The tool writes the same.
    let done = hand(&mut path, &plate());
    assert!(done.ok, "{done:?}");
    let (request, layout, _) = files.asked.lock().unwrap()[0].clone();
    let mut call = question.call().clone();
    let print = call.as_object_mut().unwrap().remove("print").unwrap();
    assert_eq!((call, print), (request, layout));

    // One that is gone from the cache is written again.
    path.forget_slicer_file(&there.key);
    assert_eq!(path.to_slice("plate").unwrap().file, None);
    assert!(path.still_asked(&question));
    path.answered(&question, written("plate.3mf")).unwrap();
    path.forget_slicer_files();
    assert_eq!(path.to_slice("plate").unwrap().file, None);
}

/// F-510, F-802: a box that reaches into the corner of the filament cutter
/// goes to the slicer, since the part's outline may clear it. One past a
/// limit does not, whichever way it is turned.
#[test]
fn a_part_goes_to_the_slicer_unless_its_box_is_past_a_limit() {
    let p1s = target("bambu-lab-p1s", "pla");
    for (size, goes) in [
        ([20.0, 20.0, 4.0], true),
        ([250.0, 250.0, 4.0], true),
        ([360.0, 20.0, 4.0], false),
        ([277.0, 80.2, 93.2], true),
        ([20.0, 20.0, 260.0], false),
    ] {
        let files = Files {
            box_mm: Some(size),
            ..Files::default()
        };
        let mut path = project(&files, Some(&p1s), None);
        path.slicer_file_question("plate").unwrap();
        assert_eq!(path.to_slice("plate").unwrap().fits, goes, "{size:?}");
    }
}

/// F-510: the file goes by what the part is and what it is made for.
#[test]
fn a_slicer_s_file_counts_for_its_version_and_target_only() {
    let files = Files {
        box_mm: Some([20.0, 20.0, 4.0]),
        ..Files::default()
    };
    let p1s = target("bambu-lab-p1s", "pla");
    let mut path = project(&files, Some(&p1s), None);
    let old = path.slicer_file_question("plate").unwrap();
    path.answered(&old, written("old.3mf")).unwrap();
    let edit = |path: &mut CommandPath, tool: &str, input: &Value| {
        let based_on = path.transactions().revision();
        let checked = path
            .registry()
            .check(&Context::user(), tool, input)
            .unwrap();
        let clicked = Confirmation::user_clicked(&checked);
        let request = Request {
            tool,
            input,
            confirmation: Some(&clicked),
            at: AT,
        };
        let sinks = &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        };
        let done = path.hand(request, "edit", based_on, sinks);
        assert!(done.ok, "{done:?}");
    };
    let thick = |t: f64| json!({ "part": "plate", "id": "body", "set": { "distance_mm": t } });
    edit(&mut path, "set_feature", &thick(6.0));
    assert_eq!(path.to_slice("plate").unwrap().file, None);
    let new = path.slicer_file_question("plate").unwrap();
    assert!(!path.still_asked(&old));

    // An answer that comes late is the old part's.
    path.answered(&old, written("late.3mf")).unwrap();
    assert_eq!(path.to_slice("plate").unwrap().file, None);
    edit(&mut path, "set_feature", &thick(4.0));
    assert!(!path.still_asked(&new));
    let back = path.to_slice("plate").unwrap();
    assert_eq!(back.file, Some(Ok("late.3mf".into())));

    let petg = json!({ "printer": "bambu-lab-p1s", "material": "petg" });
    edit(&mut path, "set_target", &petg);
    let other = path.to_slice("plate").unwrap();
    assert_eq!(other.file, None);
    assert_eq!(other.target.material.id, "petg");

    // F-702: at another resolution it is another file, which the worker is
    // asked for, and at the finest the question is as it always was.
    let question = path.slicer_file_question("plate").unwrap();
    assert!(question.call().get("resolution").is_none());
    path.answered(&question, written("fine.3mf")).unwrap();
    edit(
        &mut path,
        "set_export_resolution",
        &json!({ "resolution": "standard" }),
    );
    let standard = path.to_slice("plate").unwrap();
    assert_eq!(standard.file, None);
    let question = path.slicer_file_question("plate").unwrap();
    assert_eq!(
        question.call()["resolution"],
        json!({ "max_error_mm": 0.05, "max_turn_deg": 15.0 })
    );
    edit(
        &mut path,
        "set_export_resolution",
        &json!({ "resolution": "fine" }),
    );
    assert!(!path.still_asked(&question));
    let fine = path.to_slice("plate").unwrap();
    assert_eq!(fine.file, Some(Ok("fine.3mf".into())));
}

/// F-510: a file that could not be written is asked for once, and again
/// when the user says so. A part that is made for nothing has no file.
#[test]
fn a_slicer_s_file_that_fails_waits_for_nobody() {
    let files = Files {
        box_mm: Some([360.0, 20.0, 4.0]),
        ..Files::default()
    };
    let p1s = target("bambu-lab-p1s", "pla");
    let mut path = project(&files, Some(&p1s), None);
    let question = path.slicer_file_question("plate").unwrap();
    let too_big = path.to_slice("plate").unwrap();
    assert!(!too_big.fits);
    let late = ToolError::new(ErrorCode::LimitExceeded, "it took too long");
    path.answered(&question, Err(late)).unwrap_err();
    assert_eq!(path.slicer_file_question("plate"), None);
    let failed = path.to_slice("plate").unwrap().file.unwrap().unwrap_err();
    assert_eq!(failed.code, ErrorCode::LimitExceeded);
    path.forget_slicer_files();
    assert!(path.slicer_file_question("plate").is_some());
    // An answer without a file's name is none.
    let nameless = path.answered(&question, Ok(json!({ "bytes": 10 })));
    assert_eq!(nameless.unwrap_err().code, ErrorCode::WorkerCrashed);

    let mut path = project(&files, None, None);
    assert_eq!(path.slicer_file_question("plate"), None);
    assert_eq!(path.to_slice("plate"), None);
}

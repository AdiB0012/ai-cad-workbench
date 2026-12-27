//! ACW-82 (F-501, AD-13): `apply_calibration` on the command path. A
//! project moves to the user's calibration only when asked, in one undo
//! step, and the answer lists the parts and the numbers that change.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, RwLock};

use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, ProjectState, Transactions};
use acw_print::{Catalog, Target};
use acw_tools::calibration::{apply_calibration, repin};
use acw_tools::target::pinned;
use acw_tools::tools::apply_calibration::ApplyCalibrationInput;
use acw_tools::{
    Actor, CommandPath, Confirmation, Context, CoreExecutor, Envelope, ErrorCode, Geometry,
    LibraryExecutor, MemoryLog, Registry, Request, SharedCatalog, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-22T10:00:00Z";
const PLA: &str = "bambu_lab_p1s_0_4_stainless_steel_textured_pei_pla";
const TPU: &str = "bambu_lab_p1s_0_4_stainless_steel_textured_pei_tpu";

/// A stand-in for the worker: an extrude makes a body and names its start
/// and end, a hole names a wall per point. Enough for the gate to keep a
/// rebuild of each part.
struct Kernel;

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let mut made = Vec::new();
        let mut solid = false;
        for feature in request["features"].as_array().unwrap() {
            let id = feature["id"].as_str().unwrap();
            let names: Vec<String> = match feature["type"].as_str().unwrap() {
                "sketch" => Vec::new(),
                "extrude" => {
                    solid = true;
                    vec![format!("{id}.start"), format!("{id}.end")]
                }
                "hole" => feature["points"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .flat_map(|p| {
                        let p = p["id"].as_str().unwrap();
                        [format!("{id}[{p}].wall"), format!("{id}[{p}].floor")]
                    })
                    .collect(),
                other => panic!("the stand-in builds no {other}"),
            };
            made.push(json!({ "id": id, "faces_made": names }));
        }
        let bodies = if solid {
            json!({ "main": { "volume_mm3": 24000.0, "bbox_mm": {
                "min": [0.0, 0.0, 0.0], "max": [60.0, 40.0, 10.0], "size": [60.0, 40.0, 10.0] } } })
        } else {
            json!({})
        };
        Ok(json!({ "part": request["part"], "bodies": bodies, "features": made, "references": [] }))
    }

    fn query(&mut self, _: &Value) -> Result<Value, ToolError> {
        Err(ToolError::denied("the stand-in answers no query"))
    }
}

fn sinks_call(path: &mut CommandPath, tool: &str, input: &Value, click: bool) -> Envelope {
    let confirmation = path
        .registry()
        .check(&Context::user(), tool, input)
        .ok()
        .filter(|_| click)
        .map(|checked| Confirmation::user_clicked(&checked));
    let based_on = path.transactions().revision();
    path.hand(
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
    )
}

/// The user's own call, with their click where the tool asks for one.
fn hand(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    sinks_call(path, tool, &input, true)
}

fn ok(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let envelope = hand(path, tool, input);
    assert!(envelope.ok, "{tool}: {envelope:?}");
    envelope
}

fn refused(path: &mut CommandPath, input: Value) -> ToolError {
    let envelope = hand(path, "apply_calibration", input);
    assert!(!envelope.ok, "{envelope:?}");
    envelope.error.unwrap()
}

/// The P1S default table for `material`, calibrated with a hole shrink of
/// `shrink_mm` per side, as the library keeps it.
fn calibration(material: &str, shrink_mm: f64) -> Value {
    let builtin = Catalog::builtin().unwrap();
    let printer = builtin.printer("bambu-lab-p1s").unwrap();
    let material = builtin.material(material).unwrap();
    let table = builtin.fit_table(printer, material).unwrap().unwrap();
    let mut table = serde_json::to_value(table).unwrap();
    table["calibration"] = json!("calibrated");
    table["hole_shrink_mm"] = json!(shrink_mm);
    table
}

/// The user calibrates: the library holds `tables` from now on.
fn calibrate(shared: &SharedCatalog, tables: Vec<Value>) {
    let calibrated = catalog(tables).read().unwrap().clone();
    *shared.write().unwrap() = calibrated;
}

/// A project as [`project`] makes it, on default fits, and then the
/// user's calibration of PLA with a hole shrink of 0.1 mm per side.
fn calibrated_project(tpu: bool) -> CommandPath {
    let shared = catalog(Vec::new());
    let path = project(shared.clone(), tpu);
    calibrate(&shared, vec![calibration("pla", 0.1)]);
    path
}

fn catalog(calibrated: Vec<Value>) -> SharedCatalog {
    let builtin = Catalog::builtin().unwrap();
    let calibrated = calibrated
        .into_iter()
        .map(|table| serde_json::from_value(table).unwrap())
        .collect();
    Arc::new(RwLock::new(Catalog::new(
        builtin.printers().to_vec(),
        builtin.materials().to_vec(),
        calibrated,
    )))
}

/// Two parts made for PLA on a P1S, `plate` with two M3 inserts and a
/// plain vent, `lid` with nothing from the fit table. With `tpu`,
/// `tyre` has its own TPU target and an M3 insert.
fn project(shared: SharedCatalog, tpu: bool) -> CommandPath {
    let mut state = ProjectState::new();
    let mut parts = vec!["plate", "lid"];
    if tpu {
        parts.push("tyre");
    }
    let change = parts.iter().fold(ChangeSet::default(), |change, id| {
        change.set_part(
            id,
            json!({ "schema_version": 1, "part": id, "bodies": [], "features": [] }),
        )
    });
    state.apply(&change).unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(LibraryExecutor::new(shared)),
        Box::new(Kernel),
        Transactions::new(state, 0),
    );
    ok(
        &mut path,
        "set_target",
        json!({ "printer": "bambu-lab-p1s", "material": "pla" }),
    );
    if tpu {
        ok(
            &mut path,
            "set_target",
            json!({ "part": "tyre", "material": "tpu" }),
        );
    }
    for part in &parts {
        slab(&mut path, part);
    }
    ok(
        &mut path,
        "add_hole",
        json!({
            "part": "plate", "id": "inserts", "intent": "Inserts for the lid screws",
            "on": { "face": "slab.end" }, "kind": "heat_insert", "size": "M3",
            "at": [{ "id": "a", "at_mm": [10, 10] }, { "id": "b", "at_mm": [50, 10] }]
        }),
    );
    ok(
        &mut path,
        "add_hole",
        json!({
            "part": "plate", "id": "vent", "intent": "A vent",
            "on": { "face": "slab.end" }, "kind": "plain", "diameter_mm": 3, "depth_mm": 2,
            "at": [{ "id": "a", "at_mm": [30, 30] }]
        }),
    );
    if tpu {
        ok(
            &mut path,
            "add_hole",
            json!({
                "part": "tyre", "id": "insert", "intent": "An insert",
                "on": { "face": "slab.end" }, "kind": "heat_insert", "size": "M3",
                "at": [{ "id": "a", "at_mm": [10, 10] }]
            }),
        );
    }
    path
}

/// A 60 x 40 x 10 mm slab in `part`.
fn slab(path: &mut CommandPath, part: &str) {
    let line = |e: &str, a: [f64; 2], b: [f64; 2]| json!({ "id": e, "line": { "from_mm": a, "to_mm": b } });
    ok(
        path,
        "add_sketch",
        json!({
            "part": part, "id": "outline", "intent": "The outline", "on": { "plane": "XY" },
            "entities": [
                line("e1", [0.0, 0.0], [60.0, 0.0]),
                line("e2", [60.0, 0.0], [60.0, 40.0]),
                line("e3", [60.0, 40.0], [0.0, 40.0]),
                line("e4", [0.0, 40.0], [0.0, 0.0]),
            ]
        }),
    );
    ok(
        path,
        "add_extrude",
        json!({ "part": part, "id": "slab", "intent": "The slab", "profile": "outline",
                "distance_mm": 10, "operation": "new" }),
    );
}

fn state(path: &CommandPath) -> &ProjectState {
    path.transactions().state()
}

fn target(path: &CommandPath, name: &str) -> Target {
    pinned(state(path), name).unwrap()
}

fn undo(path: &mut CommandPath) {
    let revision = path.transactions().revision();
    path.undo(
        Actor::User,
        revision,
        AT,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    )
    .unwrap();
}

/// F-501: one click moves the project to the calibration, lists every
/// number it changes, and one undo takes it back.
#[test]
fn the_project_moves_to_the_calibration_in_one_undo_step() {
    let mut path = calibrated_project(false);
    let before = state(&path).clone();
    let pinned_before = target(&path, PLA);
    assert!(!pinned_before.fit_table.is_calibrated());

    let moved = ok(&mut path, "apply_calibration", json!({}));
    assert_eq!(
        Value::Object(moved.measure.clone()),
        json!({
            "targets": [{
                "target": PLA,
                "made_for": "Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate",
                "was": "default:bambu-lab-p1s/pla",
                "fit_source": "calibrated:bambu-lab-p1s/pla"
            }],
            // The lid takes no number from the table, and the vent is a
            // plain hole.
            "parts": ["plate"],
            "sizes": [{
                "part": "plate", "feature": "inserts", "size": "diameter_mm",
                "was_mm": 4.404, "now_mm": 4.217
            }]
        })
    );
    assert!(moved.warnings.is_empty(), "{:?}", moved.warnings);
    assert_eq!(moved.affected, ["lid", "plate"]);

    // AD-13: only the fit table changes; the printer and the material keep
    // what they pinned.
    let after = target(&path, PLA);
    assert_eq!(
        serde_json::to_value(&after.fit_table).unwrap(),
        calibration("pla", 0.1)
    );
    assert_eq!(after.printer, pinned_before.printer);
    assert_eq!(after.material, pinned_before.material);

    undo(&mut path);
    assert_eq!(state(&path), &before);
}

/// AD-13: a calibration in the library changes no project until the user
/// moves it, and a moved project has nothing left to move to.
#[test]
fn a_project_moves_only_when_asked_and_only_once() {
    let shared = catalog(Vec::new());
    let mut path = project(shared.clone(), false);
    let err = refused(&mut path, json!({}));
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.field.as_deref(), Some("targets"));
    assert!(err.message.contains("calibrate"), "{err:?}");

    calibrate(&shared, vec![calibration("pla", 0.1)]);
    assert!(!target(&path, PLA).fit_table.is_calibrated());
    ok(&mut path, "apply_calibration", json!({}));
    let err = refused(&mut path, json!({ "targets": [PLA] }));
    assert!(err.message.contains("no other calibration"), "{err:?}");

    // Calibrating again offers the table that differs.
    calibrate(&shared, vec![calibration("pla", 0.12)]);
    let again = ok(&mut path, "apply_calibration", json!({ "targets": [PLA] }));
    assert_eq!(
        again.measure["targets"][0]["was"],
        "calibrated:bambu-lab-p1s/pla"
    );
    assert_eq!(again.measure["sizes"][0]["was_mm"], 4.217);
}

/// F-209: a confirm tool waits for the user's click.
#[test]
fn the_move_waits_for_the_user_s_click() {
    let mut path = calibrated_project(false);
    let before = state(&path).clone();
    let unclicked = sinks_call(&mut path, "apply_calibration", &json!({}), false);
    assert_eq!(unclicked.error.unwrap().code, ErrorCode::Denied);
    assert_eq!(state(&path), &before);
}

/// F-501: a target without a calibration stays, and its parts still warn.
#[test]
fn a_target_without_a_calibration_stays_on_its_default() {
    let mut path = calibrated_project(true);
    let tpu_before = target(&path, TPU);
    let moved = ok(&mut path, "apply_calibration", json!({}));
    assert_eq!(moved.measure["targets"].as_array().unwrap().len(), 1);
    assert_eq!(moved.measure["parts"], json!(["plate"]));
    assert_eq!(target(&path, TPU), tpu_before);
    assert_eq!(moved.warnings.len(), 1, "{:?}", moved.warnings);
    let warning = &moved.warnings[0];
    assert_eq!(warning.code, "FIT_UNCALIBRATED");
    assert_eq!(warning.part.as_deref(), Some("tyre"));
    assert_eq!(warning.feature.as_deref(), Some("insert"));
    let why = warning.message.as_deref().unwrap();
    assert!(why.contains("the library has no calibration"), "{why}");
    // The tyre is not made for the moved target.
    assert_eq!(moved.affected, ["lid", "plate"]);

    // Named, it says why it does not move.
    let err = refused(&mut path, json!({ "targets": [TPU] }));
    assert!(err.message.contains("no calibration"), "{err:?}");
}

/// PLA's calibration without the steel pin: the hole shrink is the room the
/// peg moves in.
fn peg_only() -> Value {
    let mut table = calibration("pla", 0.05);
    table["sliding_mm"] = json!(0.05);
    table["press_mm"] = json!(0.025);
    table["not_measured"] = json!({ "press": "between_holes", "hole_shrink": "peg_room" });
    table
}

/// ACW-230: the insert's hole needs the hole shrink, which the calibration
/// has not measured yet. Both calls that pin the table say so.
#[test]
fn a_calibration_that_lacks_a_value_says_so_where_it_is_pinned() {
    let shared = catalog(Vec::new());
    let mut path = project(shared.clone(), false);
    calibrate(&shared, vec![peg_only()]);
    let open = |envelope: &Envelope| {
        assert_eq!(envelope.warnings.len(), 1, "{:?}", envelope.warnings);
        let warning = &envelope.warnings[0];
        assert_eq!(warning.code, "FIT_UNCALIBRATED");
        assert_eq!(warning.part.as_deref(), Some("plate"));
        let why = warning.message.as_deref().unwrap();
        assert!(
            why.contains("has not measured the hole shrink yet"),
            "{why}"
        );
    };
    let moved = ok(&mut path, "apply_calibration", json!({}));
    open(&moved);
    let target = &moved.measure["targets"][0];
    assert_eq!(target["was"], "default:bambu-lab-p1s/pla");
    assert_eq!(target["fit_source"], "estimated:bambu-lab-p1s/pla");
    undo(&mut path);

    let refreshed = json!({ "refresh": true });
    let set = ok(&mut path, "set_target", refreshed.clone());
    open(&set);
    assert_eq!(set.measure["fit_source"], "estimated:bambu-lab-p1s/pla");

    // The steel pin's row settles it.
    calibrate(&shared, vec![calibration("pla", 0.1)]);
    let set = ok(&mut path, "set_target", refreshed);
    assert!(set.warnings.is_empty(), "{:?}", set.warnings);
    assert_eq!(set.measure["fit_source"], "calibrated:bambu-lab-p1s/pla");

    // The project does not go back to the one that measured less.
    calibrate(&shared, vec![peg_only()]);
    let err = refused(&mut path, json!({ "targets": [PLA] }));
    assert!(err.message.contains("has measured less"), "{err:?}");
}

#[test]
fn a_named_target_must_be_one_the_project_uses() {
    let mut path = calibrated_project(false);
    let err = refused(&mut path, json!({ "targets": [PLA, "p1s_abs"] }));
    assert_eq!(err.field.as_deref(), Some("targets"));
    assert!(err.message.contains(PLA), "{err:?}");
    for wrong in [json!([""]), json!([]), json!([PLA, PLA])] {
        let err = refused(&mut path, json!({ "targets": wrong }));
        assert_eq!(err.code, ErrorCode::InvalidInput);
    }
}

/// F-904: named targets move in one step, and the others stay.
#[test]
fn only_the_named_targets_move() {
    let shared = catalog(Vec::new());
    let mut path = project(shared.clone(), true);
    calibrate(
        &shared,
        vec![calibration("pla", 0.1), calibration("tpu", 0.1)],
    );
    let before = state(&path).clone();
    let one = ok(&mut path, "apply_calibration", json!({ "targets": [TPU] }));
    assert_eq!(one.measure["parts"], json!(["tyre"]));
    assert!(!target(&path, PLA).fit_table.is_calibrated());
    // The plate's warning does not send the user to print a coupon again.
    assert_eq!(one.warnings.len(), 1, "{:?}", one.warnings);
    assert_eq!(one.warnings[0].part.as_deref(), Some("plate"));
    let why = one.warnings[0].message.as_deref().unwrap();
    assert!(why.contains("the call did not name it"), "{why}");
    undo(&mut path);

    // In the order of targets.lock, whatever the call's order.
    let both = ok(
        &mut path,
        "apply_calibration",
        json!({ "targets": [TPU, PLA] }),
    );
    let moved = both.measure["targets"].as_array().unwrap();
    let names: Vec<&Value> = moved.iter().map(|t| &t["target"]).collect();
    assert_eq!(names, [PLA, TPU]);
    assert_eq!(both.measure["parts"], json!(["plate", "tyre"]));
    undo(&mut path);
    assert_eq!(state(&path), &before);
}

/// F-501: a target that breaks a rule has to be set again; a refusal says
/// so and does not ask for a calibration the library has.
#[test]
fn a_target_that_breaks_a_rule_is_named_and_not_moved() {
    let path = calibrated_project(true);
    let mut model = state(&path).clone();
    let mut broken = model.target(PLA).unwrap().clone();
    broken["plate"] = json!("no-such-plate");
    model
        .apply(&ChangeSet::default().set_target(PLA, broken))
        .unwrap();
    let library = catalog(vec![calibration("pla", 0.1)]);
    let run = |model: &ProjectState, library: &SharedCatalog, targets: Option<Vec<String>>| {
        apply_calibration(
            &ApplyCalibrationInput { targets },
            model,
            &library.read().unwrap(),
        )
    };

    // The tyre's TPU has no calibration; the plate's target breaks a rule.
    let err = run(&model, &library, None).unwrap_err();
    assert!(err.message.contains("calibrate"), "{err:?}");
    assert!(err.message.contains(PLA), "{err:?}");
    assert!(err.message.contains("set_target"), "{err:?}");
    let err = run(&model, &library, Some(vec![PLA.into()])).unwrap_err();
    assert!(err.message.contains("set_target"), "{err:?}");

    // Where the others move, the part left behind says what it waits for.
    let both = catalog(vec![calibration("pla", 0.1), calibration("tpu", 0.1)]);
    let moved = run(&model, &both, None).unwrap();
    assert_eq!(moved.measure["targets"].as_array().unwrap().len(), 1);
    assert_eq!(moved.warnings.len(), 1, "{:?}", moved.warnings);
    assert_eq!(moved.warnings[0].part.as_deref(), Some("plate"));
    let why = moved.warnings[0].message.as_deref().unwrap();
    assert!(why.contains("set_target"), "{why}");
}

/// Without the app's library there is no calibration to move to.
#[test]
fn the_core_alone_has_no_calibration() {
    let mut path = calibrated_project(false);
    let state = state(&path).clone();
    let mut core = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Kernel),
        Transactions::new(state, 1),
    );
    let err = refused(&mut core, json!({}));
    assert!(err.message.contains("calibrate"), "{err:?}");
    // The calibrated path still works.
    ok(&mut path, "apply_calibration", json!({}));
}

/// F-501, F-904: any table can be pinned on its target, such as a default
/// one corrected from a print. Only the table changes, and several targets
/// move in one change.
#[test]
fn a_target_takes_any_fit_table_and_keeps_everything_else() {
    let path = project(catalog(Vec::new()), true);
    let model = state(&path);
    let corrected = |name: &str, more_mm: f64| {
        let mut table = target(&path, name).fit_table;
        table.hole_shrink_mm += more_mm;
        table
    };
    let (pla, tpu) = (corrected(PLA, 0.05), corrected(TPU, 0.05));

    let one = repin(model, [(PLA, &pla)]).unwrap();
    assert_eq!(one.parts(), ["plate"]);
    let sizes = one.sizes();
    assert_eq!(sizes.len(), 1, "{sizes:?}");
    assert_eq!(sizes[0].feature, "inserts");
    assert!(sizes[0].now_mm > sizes[0].was_mm, "{sizes:?}");
    // Byte for byte, all but the table stays.
    let mut expected = model.target(PLA).unwrap().clone();
    expected["fit_table"] = serde_json::to_value(&pla).unwrap();
    assert_eq!(one.after.target(PLA), Some(&expected));
    assert_eq!(one.after.target(TPU), model.target(TPU));

    let both = repin(model, [(PLA, &pla), (TPU, &tpu)]).unwrap();
    assert_eq!(both.parts(), ["plate", "tyre"]);
    let mut after = model.clone();
    let inverse = after.apply(&both.change).unwrap();
    assert_eq!(after, both.after);
    after.apply(&inverse).unwrap();
    assert_eq!(&after, model);

    let err = repin(model, [("other", &pla)]).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert!(err.message.contains(PLA), "{err:?}");
}

//! ACW-66 (F-904, F-501, AC-17): `report_fit` and `propose_fit_correction`
//! on the command path. The user says how a print fits, the app proposes a
//! correction of the part or of the fit table, and the old print is
//! outdated once a correction is made.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, RwLock};

use acw_core::prints::{self, Verdict};
use acw_core::rebuild::{Build, part_build, part_version};
use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, ProjectState, Transactions};
use acw_print::Catalog;
use acw_rules::fit::{FitTable, StandIn};
use acw_rules::hole::FitValue;
use acw_tools::fit_feedback::{self, correction};
use acw_tools::{
    Actor, CommandPath, Confirmation, Context, Envelope, ErrorCode, Geometry, LibraryExecutor,
    MemoryLog, Phase, Registry, Request, SharedCatalog, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-23T10:00:00Z";
const LATER: &str = "2026-12-24T08:30:00Z";
const PLA: &str = "bambu_lab_p1s_0_4_stainless_steel_textured_pei_pla";

/// A stand-in for the worker: an extrude makes a body and names its start
/// and end, a hole or a pin's hole a wall per point.
struct Kernel;

impl Geometry for Kernel {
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
                    _ => feature["points"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|p| format!("{id}[{}].wall", p["id"].as_str().unwrap()))
                        .collect(),
                };
                json!({ "id": id, "faces_made": names })
            })
            .collect();
        let bodies = json!({ "main": { "volume_mm3": 24000.0, "bbox_mm": {
            "min": [0.0, 0.0, 0.0], "max": [60.0, 40.0, 10.0], "size": [60.0, 40.0, 10.0] } } });
        Ok(json!({ "part": request["part"], "bodies": bodies, "features": made, "references": [] }))
    }

    fn query(&mut self, _: &Value) -> Result<Value, ToolError> {
        Err(ToolError::denied("the stand-in answers no query"))
    }
}

fn call(path: &mut CommandPath, tool: &str, input: &Value, at: &str) -> Envelope {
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
            at,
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
    let envelope = call(path, tool, &input, AT);
    assert!(envelope.ok, "{tool}: {envelope:?}");
    envelope
}

/// The field, and the message, of a refused call.
fn refused(path: &mut CommandPath, tool: &str, input: Value) -> (String, String) {
    let envelope = call(path, tool, &input, AT);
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

/// The user's library, with these fit tables.
fn library(tables: Vec<FitTable>) -> Catalog {
    let builtin = Catalog::builtin().unwrap();
    Catalog::new(
        builtin.printers().to_vec(),
        builtin.materials().to_vec(),
        tables,
    )
}

fn default_table(material: &str) -> FitTable {
    acw_rules::fit::default_table("bambu-lab-p1s", material)
        .unwrap()
        .unwrap()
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

fn hole(path: &mut CommandPath, part: &str, id: &str, at: [i32; 2], how: Value) {
    let mut input = json!({ "part": part, "id": id, "intent": "Holds the other part",
                            "on": { "face": "body.end" }, "at": [{ "id": "a", "at_mm": at }] });
    for (key, value) in how.as_object().unwrap() {
        input[key] = value.clone();
    }
    ok(path, "add_hole", input);
}

/// Two parts for PLA on a P1S. `mount` has M3 inserts, a bearing seat, a
/// sliding pin hole and a plain vent; `lid` has an M3 nut.
fn project(library: Catalog) -> (CommandPath, SharedCatalog) {
    let shared: SharedCatalog = Arc::new(RwLock::new(library));
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(LibraryExecutor::new(shared.clone())),
        Box::new(Kernel),
        Transactions::new(ProjectState::new(), 1),
    );
    let target = json!({ "printer": "bambu-lab-p1s", "material": "pla" });
    ok(&mut path, "set_target", target);
    slab(&mut path, "mount");
    let insert = json!({ "kind": "heat_insert", "size": "M3" });
    hole(&mut path, "mount", "inserts", [10, 10], insert);
    let seat = json!({ "kind": "bearing_seat", "size": "608" });
    hole(&mut path, "mount", "seat", [30, 20], seat);
    let vent = json!({ "kind": "plain", "diameter_mm": 5 });
    hole(&mut path, "mount", "vent", [50, 30], vent);
    let hinge = json!({ "part": "mount", "id": "hinge", "intent": "The hinge pin turns here",
                        "on": { "face": "body.end" }, "at": [{ "id": "a", "at_mm": [50, 10] }],
                        "end": "hole", "diameter_mm": 4, "length_mm": 6, "fit": "sliding" });
    ok(&mut path, "add_pin", hinge);
    slab(&mut path, "lid");
    let nut = json!({ "kind": "captive_nut", "size": "M3" });
    hole(&mut path, "lid", "nut", [10, 10], nut);
    (path, shared)
}

fn printed(path: &mut CommandPath, part: &str) -> u64 {
    let envelope = ok(
        path,
        "record_print",
        json!({ "part": part, "result": "ok" }),
    );
    envelope.measure["record"].as_u64().unwrap()
}

fn report(path: &mut CommandPath, record: u64, fits: Value) -> Envelope {
    ok(
        path,
        "report_fit",
        json!({ "record": record, "fits": fits }),
    )
}

fn build(path: &CommandPath, part: &str) -> Arc<Build> {
    let model = state(path);
    part_build(model, part, &model.params().evaluate())
        .unwrap()
        .unwrap()
}

/// The size `feature` is drawn at, and whether a correction of its own
/// decides it.
fn drawn(path: &CommandPath, part: &str, feature: &str) -> (f64, bool) {
    let build = build(path, part);
    let point = build.points.iter().find(|p| p.feature == feature).unwrap();
    (point.basis.drawn_mm, point.own)
}

/// Whether print `id` no longer matches its part.
fn outdated(path: &CommandPath, id: u64) -> bool {
    let model = state(path);
    let record = model.print(id).unwrap();
    let now = part_version(model, &record.part, &model.params().evaluate()).unwrap();
    record.is_outdated(now.as_deref())
}

/// F-904: each click adds to the report, in the part's order, and the part
/// is Fit confirmed once every hole by kind and joint fits.
#[test]
fn the_user_reports_one_fit_at_a_time_and_the_part_is_confirmed() {
    let (mut path, _) = project(library(Vec::new()));
    let print = printed(&mut path, "mount");
    let kept = state(&path).print(print).unwrap();
    assert_eq!(kept.drawn_mm["inserts"], 4.404);
    assert_eq!(kept.drawn_mm["vent"], 5.0);

    let input = json!({ "record": print, "fits": [
        { "feature": "seat", "fit": "fits", "measured_mm": 22.0 }] });
    let envelope = call(&mut path, "report_fit", &input, LATER);
    assert_eq!(
        Value::Object(envelope.measure),
        json!({
            "record": print, "part": "mount",
            "version": &state(&path).print(print).unwrap().version[..8],
            "fits": [{ "feature": "seat", "fit": "fits", "measured_mm": 22.0 }],
            "not_reported": ["inserts", "hinge"], "confirmed": false
        })
    );
    assert_eq!(envelope.affected, ["mount"]);
    let fit = state(&path).print(print).unwrap().fit.clone().unwrap();
    assert_eq!(fit.at, LATER, "the command path stamps the report");
    assert_eq!(state(&path).print(print).unwrap().at, AT);

    let two =
        json!([{ "feature": "hinge", "fit": "fits" }, { "feature": "inserts", "fit": "fits" }]);
    let envelope = report(&mut path, print, two);
    let order = |e: &Envelope| -> Vec<String> {
        let fits = e.measure["fits"].as_array().unwrap();
        fits.iter()
            .map(|f| f["feature"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(order(&envelope), ["inserts", "seat", "hinge"]);
    // The vent holds nothing, so nobody has to report on it.
    assert_eq!(envelope.measure["confirmed"], true);

    // A new word on a feature replaces the old one, and each is one undo.
    let tight = json!([{ "feature": "vent", "fit": "too_tight" }]);
    assert_eq!(report(&mut path, print, tight).measure["confirmed"], false);
    let fine = json!([{ "feature": "vent", "fit": "fits" }]);
    assert_eq!(report(&mut path, print, fine).measure["confirmed"], true);
    undo(&mut path);
    let fit = state(&path).print(print).unwrap().fit.clone().unwrap();
    assert_eq!(fit.of("vent").unwrap().fit, Verdict::TooTight);
}

#[test]
fn a_part_without_sized_fits_is_confirmed_as_a_whole() {
    let (mut path, _) = project(library(Vec::new()));
    slab(&mut path, "tray");
    let vent = json!({ "kind": "plain", "diameter_mm": 5 });
    hole(&mut path, "tray", "vent", [10, 10], vent);
    let tray = printed(&mut path, "tray");
    assert_eq!(
        report(&mut path, tray, json!([])).measure["confirmed"],
        true
    );
    // A plain hole that does not fit speaks against the whole part.
    let tight = json!([{ "feature": "vent", "fit": "too_tight" }]);
    assert_eq!(report(&mut path, tray, tight).measure["confirmed"], false);
    let whole = json!({ "record": tray, "fits": [] });
    let (field, message) = refused(&mut path, "report_fit", whole);
    assert_eq!(field, "fits");
    assert!(
        message.starts_with("vent was reported too tight"),
        "{message}"
    );

    let mount = printed(&mut path, "mount");
    let (field, message) = refused(
        &mut path,
        "report_fit",
        json!({ "record": mount, "fits": [] }),
    );
    assert_eq!(field, "fits");
    assert!(message.contains("such as inserts"), "{message}");
}

#[test]
fn a_report_needs_a_print_that_shows_the_feature() {
    let (mut path, _) = project(library(Vec::new()));
    let said = |feature: &str, mm: f64| json!([{ "feature": feature, "fit": "too_tight", "measured_mm": mm }]);
    let refuse = |path: &mut CommandPath, record: u64, fits: Value| {
        refused(
            path,
            "report_fit",
            json!({ "record": record, "fits": fits }),
        )
    };
    let (field, message) = refuse(&mut path, 7, said("inserts", 3.9));
    assert_eq!(
        (field.as_str(), message.as_str()),
        ("record", "prints.jsonl holds no print 7")
    );

    let failed = ok(
        &mut path,
        "record_print",
        json!({ "part": "mount", "result": "failed" }),
    );
    let failed = failed.measure["record"].as_u64().unwrap();
    let (field, message) = refuse(&mut path, failed, said("inserts", 3.9));
    assert_eq!(field, "record");
    assert!(message.contains("failed"), "{message}");

    let print = printed(&mut path, "mount");
    let (field, message) = refuse(&mut path, print, said("body", 3.9));
    assert_eq!(field, "fits[0].feature");
    assert!(
        message.ends_with("it has inserts, seat, vent, hinge"),
        "{message}"
    );
    // Inches, or the depth: a size no print of the hole can have.
    let (field, message) = refuse(&mut path, print, said("inserts", 0.17));
    assert_eq!(field, "fits[0].measured_mm");
    assert!(message.contains("measure again, in mm"), "{message}");
    let twice = json!([{ "feature": "seat", "fit": "fits" }, { "feature": "seat", "fit": "fits" }]);
    assert_eq!(refuse(&mut path, print, twice).0, "fits[1].feature");
}

/// AC-17: a hole is reported too tight, the app proposes a correction, the
/// part is drawn larger, and the old print is outdated.
#[test]
fn a_tight_hole_is_corrected_in_its_part_and_the_old_print_is_outdated() {
    let (mut path, _) = project(library(Vec::new()));
    let print = printed(&mut path, "mount");
    let nothing = json!({ "part": "mount" });
    let (field, message) = refused(&mut path, "propose_fit_correction", nothing.clone());
    assert_eq!(field, "part");
    assert!(message.contains("no print of the part"), "{message}");

    let tight = json!([{ "feature": "inserts", "fit": "too_tight", "measured_mm": 3.8 }]);
    report(&mut path, print, tight);
    let before = state(&path).clone();
    let envelope = ok(&mut path, "propose_fit_correction", nothing.clone());
    // 4.404 drawn and 3.8 measured: the hole lost 0.302 mm per side.
    assert_eq!(
        envelope.measure["this_part"],
        json!([{
            "feature": "inserts", "fit": "too_tight", "measured_mm": 3.8, "record": print,
            "value": "hole_shrink", "was_per_side_mm": 0.202, "now_per_side_mm": 0.302,
            "was_mm": 4.404, "now_mm": 4.604
        }])
    );
    assert_eq!(envelope.measure["recommended"], "this_part");
    // The other parts a table change affects (F-904): the lid's nut, and
    // the seat in this part.
    let table = &envelope.measure["fit_table"];
    assert_eq!(table["fit_source"], "corrected:bambu-lab-p1s/pla");
    assert_eq!(table["corrects"], json!(["inserts"]));
    assert_eq!(table["parts"], json!(["lid", "mount"]));
    assert_eq!(table["targets"], json!([PLA]));
    let sizes = table["sizes"].as_array().unwrap();
    let names: Vec<&str> = sizes
        .iter()
        .map(|s| s["feature"].as_str().unwrap())
        .collect();
    assert!(
        names.contains(&"seat") && names.contains(&"nut"),
        "{names:?}"
    );
    let insert = sizes.iter().find(|s| s["feature"] == "inserts").unwrap();
    assert_eq!(insert["now_mm"], 4.604, "the table gives the same hole");

    assert_eq!(drawn(&path, "mount", "inserts"), (4.604, true));
    assert_eq!(drawn(&path, "mount", "seat").0, 22.076);
    assert!(outdated(&path, print));
    // The reason is on record, with the print it came from (F-207).
    let why = state(&path).intent("edit.mount.inserts.1").unwrap();
    assert_eq!(
        why.text,
        format!(
            "Print {print} showed that it is too tight, measured 3.8 mm where 4.404 mm is drawn: \
             hole shrink 0.302 mm per side here, not 0.202 mm"
        )
    );
    // The same report corrects it once: the print shows another hole now.
    let (_, message) = refused(&mut path, "propose_fit_correction", nothing.clone());
    assert!(message.contains("as it is drawn now"), "{message}");

    // The reprinted part fits.
    let reprint = printed(&mut path, "mount");
    assert!(!outdated(&path, reprint));
    let fits = ["inserts", "seat", "hinge"].map(|f| json!({ "feature": f, "fit": "fits" }));
    let envelope = report(&mut path, reprint, json!(fits));
    assert_eq!(envelope.measure["confirmed"], true);

    // Undo back over the reprint and the correction: the old report
    // counts again.
    for _ in 0..3 {
        undo(&mut path);
    }
    assert_eq!(state(&path), &before);
    assert!(!outdated(&path, print));
}

/// F-907: a part that broke after the report was tried all the same, so the
/// hole that was too tight is still to be corrected, and what the user said
/// can still be put right.
#[test]
fn a_part_that_broke_later_keeps_what_was_said_of_its_fits() {
    let (mut path, _) = project(library(vec![]));
    let id = printed(&mut path, "mount");
    let tight = json!([{ "feature": "seat", "fit": "too_tight" }]);
    report(&mut path, id, tight);
    let input = json!({ "part": "mount" });
    let before = ok(&mut path, "propose_fit_correction", input.clone());
    undo(&mut path);

    let broke = json!({ "record": id, "cause": "broke_elsewhere" });
    ok(&mut path, "report_failure", broke);
    let after = ok(&mut path, "propose_fit_correction", input);
    assert_eq!(after.measure, before.measure);
    undo(&mut path);
    report(&mut path, id, json!([{ "feature": "seat", "fit": "fits" }]));
    let print = state(&path).print(id).unwrap();
    assert_eq!(print.result, acw_core::PrintResult::Failed);
    assert_eq!(print.fit.as_ref().unwrap().features.len(), 1);

    // One that failed before anyone could try it shows nothing.
    let second = printed(&mut path, "mount");
    let broke = json!({ "record": second, "cause": "came_off" });
    ok(&mut path, "report_failure", broke);
    let fits = json!({ "record": second, "fits": [{ "feature": "seat", "fit": "fits" }] });
    let (field, message) = refused(&mut path, "report_fit", fits);
    assert_eq!(field, "record");
    assert!(message.contains("failed"), "{message}");
}

/// A print takes hours. What the user changes elsewhere meanwhile does not
/// lose the report on a hole that stayed as it was printed.
#[test]
fn a_print_still_shows_the_holes_that_stayed_as_they_were() {
    let (mut path, _) = project(library(Vec::new()));
    let print = printed(&mut path, "mount");
    let edit = json!({ "part": "mount", "id": "vent", "set": { "diameter_mm": 8 } });
    ok(&mut path, "set_feature", edit);
    assert!(outdated(&path, print));

    let input = json!({ "record": print, "fits": [{ "feature": "vent", "fit": "too_tight" }] });
    let (field, message) = refused(&mut path, "report_fit", input);
    assert_eq!(field, "fits[0].feature");
    assert!(message.contains("drawn 8 mm wide now"), "{message}");

    let loose = json!([{ "feature": "seat", "fit": "too_loose" }]);
    let envelope = report(&mut path, print, loose);
    assert_eq!(envelope.measure["confirmed"], false);
    ok(
        &mut path,
        "propose_fit_correction",
        json!({ "part": "mount" }),
    );
    let (now, own) = drawn(&path, "mount", "seat");
    assert!(now < 22.076 && own, "{now}");
}

/// Several features that show the same are the table's to correct.
#[test]
fn two_tight_holes_point_at_the_fit_table() {
    let (mut path, _) = project(library(Vec::new()));
    let print = printed(&mut path, "mount");
    let tight = json!([{ "feature": "inserts", "fit": "too_tight" },
                       { "feature": "seat", "fit": "too_tight" }]);
    report(&mut path, print, tight);
    let envelope = ok(
        &mut path,
        "propose_fit_correction",
        json!({ "part": "mount" }),
    );
    assert_eq!(envelope.measure["recommended"], "fit_table");
    assert_eq!(envelope.measure["this_part"].as_array().unwrap().len(), 2);
}

/// The table is not the place for a value the print shows to be right
/// elsewhere, and it never replaces a newer one of the user's.
#[test]
fn the_fit_table_stays_where_it_cannot_take_the_correction() {
    let (mut path, shared) = project(library(Vec::new()));
    let print = printed(&mut path, "mount");
    let split = json!([{ "feature": "inserts", "fit": "too_tight" },
                       { "feature": "seat", "fit": "fits" }]);
    report(&mut path, print, split);
    let propose = |path: &mut CommandPath| {
        let envelope = ok(path, "propose_fit_correction", json!({ "part": "mount" }));
        undo(path);
        envelope.measure
    };
    let measure = propose(&mut path);
    assert_eq!(measure.get("fit_table"), None);
    let why = measure["no_fit_table"].as_str().unwrap();
    assert!(
        why.contains("seat takes the same value from the table and fits"),
        "{why}"
    );
    assert_eq!(measure["recommended"], "this_part");

    let tight = json!([{ "feature": "seat", "fit": "too_tight" }]);
    report(&mut path, print, tight);
    assert!(propose(&mut path).contains_key("fit_table"));
    let mut newer = default_table("pla");
    newer.calibration = acw_rules::fit::Calibration::Calibrated;
    newer.hole_shrink_mm = 0.1;
    *shared.write().unwrap() = library(vec![newer]);
    let measure = propose(&mut path);
    let why = measure["no_fit_table"].as_str().unwrap();
    assert!(why.contains("the library holds another fit table"), "{why}");
}

/// ACW-230: before the steel pin was tried, the hole shrink is the room the
/// peg moves in. A print that corrects that room corrects the insert's hole
/// with it, and the answer lists both.
#[test]
fn an_estimated_hole_shrink_follows_the_corrected_clearance() {
    let mut peg_only = default_table("pla");
    peg_only.calibration = acw_rules::fit::Calibration::Calibrated;
    (peg_only.sliding_mm, peg_only.hole_shrink_mm) = (0.1, 0.1);
    peg_only.press_mm = 0.05;
    peg_only.not_measured = [(FitValue::HoleShrink, StandIn::PegRoom)].into();
    let (mut path, shared) = project(library(vec![peg_only.clone()]));
    let print = printed(&mut path, "mount");
    let tight = json!([{ "feature": "hinge", "fit": "too_tight" }]);
    report(&mut path, print, tight);
    let ask = json!({ "part": "mount" });
    let measure = ok(&mut path, "propose_fit_correction", ask.clone()).measure;
    let table = &measure["fit_table"];
    assert_eq!(
        table["values"],
        json!([{ "value": "sliding", "was_mm": 0.1, "now_mm": 0.15 },
               { "value": "hole_shrink", "was_mm": 0.1, "now_mm": 0.15 }])
    );
    let sizes = table["sizes"].as_array().unwrap();
    let moved = |feature: &str| sizes.iter().any(|s| s["feature"] == feature);
    assert!(moved("hinge") && moved("inserts"), "{sizes:?}");
    undo(&mut path);

    // A library that measured less than the project has nothing to move to.
    let mut pin_only = peg_only;
    let clearances = [FitValue::Press, FitValue::Sliding, FitValue::Loose];
    pin_only.not_measured = clearances.map(|v| (v, StandIn::Default)).into();
    *shared.write().unwrap() = library(vec![pin_only]);
    let measure = ok(&mut path, "propose_fit_correction", ask).measure;
    let why = measure["no_fit_table"].as_str().unwrap();
    assert!(why.contains("has measured less"), "{why}");
}

/// The corrected table reaches the project as a calibration does: the
/// library keeps it on the user's click, and `apply_calibration` moves the
/// targets it was corrected for (F-501, AD-13).
#[test]
fn a_corrected_table_moves_the_project_through_the_library() {
    let (mut path, shared) = project(library(Vec::new()));
    let print = printed(&mut path, "mount");
    let tight = json!([{ "feature": "inserts", "fit": "too_tight" },
                       { "feature": "seat", "fit": "too_tight" },
                       { "feature": "hinge", "fit": "fits" }]);
    report(&mut path, print, tight);
    let found = {
        let catalog = shared.read().unwrap();
        correction(state(&path), "mount", &catalog, &Context::user()).unwrap()
    };
    let table = found.table.unwrap();
    assert_eq!(table.targets, [PLA]);
    assert!(
        !table.correction.table.is_calibrated(),
        "one value measured"
    );
    *shared.write().unwrap() = library(vec![table.correction.table.clone()]);
    let moved = ok(
        &mut path,
        "apply_calibration",
        json!({ "targets": table.targets }),
    );
    assert_eq!(moved.measure["parts"], json!(["lid", "mount"]));
    assert_eq!(
        moved.measure["targets"][0]["fit_source"],
        "corrected:bambu-lab-p1s/pla"
    );
    let (now, own) = drawn(&path, "mount", "inserts");
    assert!((now - 4.504).abs() < 1e-9 && !own, "{now}");
    assert_eq!(drawn(&path, "mount", "hinge").0, 4.4);
    assert!(outdated(&path, print));
    // The library's table is the project's now.
    let (_, message) = refused(&mut path, "apply_calibration", json!({}));
    assert!(message.contains("holds no calibration"), "{message}");
}

/// A correction holds for the printer and the material of the print alone.
#[test]
fn a_print_in_another_material_corrects_nothing() {
    let (mut path, _) = project(library(Vec::new()));
    let print = printed(&mut path, "mount");
    // The vent is drawn the same in every material.
    let tight = json!([{ "feature": "vent", "fit": "too_tight" }]);
    report(&mut path, print, tight);
    ok(&mut path, "set_target", json!({ "material": "petg" }));
    let more = json!({ "record": print, "fits": [{ "feature": "vent", "fit": "fits" }] });
    let (field, message) = refused(&mut path, "report_fit", more);
    assert_eq!(field, "record");
    assert!(message.contains("in another material"), "{message}");
    let ask = json!({ "part": "mount" });
    let (_, message) = refused(&mut path, "propose_fit_correction", ask.clone());
    assert!(message.contains("on its printer and material"), "{message}");
    ok(&mut path, "set_target", json!({ "material": "pla" }));
    let measure = ok(&mut path, "propose_fit_correction", ask).measure;
    let why = measure["no_fit_table"].as_str().unwrap();
    assert!(why.contains("a plain hole"), "{why}");
    assert_eq!(drawn(&path, "mount", "vent"), (5.1, true));
}

/// Another kind, end or fit class is another fit: the correction goes.
/// Moving a hole keeps it.
#[test]
fn an_edit_of_the_fit_drops_its_correction() {
    let (mut path, _) = project(library(Vec::new()));
    let print = printed(&mut path, "mount");
    let tight = json!([{ "feature": "hinge", "fit": "too_tight" }]);
    report(&mut path, print, tight);
    ok(
        &mut path,
        "propose_fit_correction",
        json!({ "part": "mount" }),
    );
    let (corrected, own) = drawn(&path, "mount", "hinge");
    assert!(corrected > 4.4 && own);
    let set = |path: &mut CommandPath, set: Value| {
        ok(
            path,
            "set_feature",
            json!({ "part": "mount", "id": "hinge", "set": set }),
        );
    };
    set(
        &mut path,
        json!({ "length_mm": 7, "at": [{ "id": "a", "at_mm": [52, 10] }] }),
    );
    assert_eq!(drawn(&path, "mount", "hinge"), (corrected, true));
    set(&mut path, json!({ "fit": "loose" }));
    assert!(!drawn(&path, "mount", "hinge").1);
}

/// The warnings of `envelope` that say a correction no longer holds: the
/// feature of each, and what it says.
fn waits(envelope: &Envelope) -> Vec<(String, String)> {
    let of = envelope.warnings.iter();
    of.filter(|w| w.code == "CORRECTION_WAITS")
        .map(|w| (w.feature.clone().unwrap(), w.message.clone().unwrap()))
        .collect()
}

/// The features of `mount` whose correction waits, each with the size it was
/// made at.
fn waiting(path: &CommandPath) -> Vec<(String, f64)> {
    fit_feedback::waiting(state(path), "mount")
        .into_iter()
        .map(|p| (p.feature, p.waits_for_mm.unwrap()))
        .collect()
}

/// ACW-194: a corrected 5 mm hole moved to 8 mm by its parameter is drawn as
/// designed again, and says so. Moved back, or undone, it takes the
/// correction again.
#[test]
fn a_correction_holds_only_at_the_size_that_was_printed() {
    let (mut path, _) = project(library(Vec::new()));
    let bore = |path: &mut CommandPath, value: &str| {
        ok(
            path,
            "set_parameter",
            json!({ "name": "bore", "value": value }),
        )
    };
    bore(&mut path, "5 mm");
    let by_name = json!({ "part": "mount", "id": "vent",
                          "set": { "diameter_mm": { "expr": "bore" } } });
    ok(&mut path, "set_feature", by_name);
    let print = printed(&mut path, "mount");
    let tight = json!([{ "feature": "vent", "fit": "too_tight", "measured_mm": 4.7 }]);
    report(&mut path, print, tight);
    let mount = json!({ "part": "mount" });
    ok(&mut path, "propose_fit_correction", mount.clone());
    assert_eq!(drawn(&path, "mount", "vent"), (5.3, true));
    let vent = &state(&path).part("mount").unwrap()["features"][4];
    assert_eq!(vent["fit_correction"]["at_size"], "5 mm");
    let reprint = printed(&mut path, "mount");
    assert_eq!(waiting(&path), []);

    let moved = bore(&mut path, "8 mm");
    assert_eq!(drawn(&path, "mount", "vent"), (8.0, false));
    let [(feature, message)] = &waits(&moved)[..] else {
        panic!("{moved:?}");
    };
    assert_eq!(feature, "vent");
    assert_eq!(
        message,
        "the correction of vent is from a print of 5 mm and does not hold at 8 mm, so it is \
         drawn as designed again; print it to see how it fits (F-904)"
    );
    assert_eq!(waiting(&path), [("vent".to_string(), 5.0)]);
    // It waits already, so another size is no news.
    assert_eq!(waits(&bore(&mut path, "9 mm")), []);

    let back = bore(&mut path, "5 mm");
    assert_eq!(waits(&back), []);
    assert_eq!(drawn(&path, "mount", "vent"), (5.3, true));
    assert_eq!(waiting(&path), []);
    assert!(!outdated(&path, reprint), "the print is of this very part");

    bore(&mut path, "8 mm");
    undo(&mut path);
    assert_eq!(drawn(&path, "mount", "vent"), (5.3, true));

    // Once the user has said how the new size fits, nothing waits.
    bore(&mut path, "8 mm");
    let print = printed(&mut path, "mount");
    report(
        &mut path,
        print,
        json!([{ "feature": "vent", "fit": "fits" }]),
    );
    assert_eq!(waiting(&path), []);
    // A correction made there takes the place of the first. Back at 5 mm the
    // first print shows the hole again, and brings its correction back.
    report(
        &mut path,
        print,
        json!([{ "feature": "vent", "fit": "too_loose" }]),
    );
    ok(&mut path, "propose_fit_correction", mount.clone());
    assert_eq!(drawn(&path, "mount", "vent"), (7.9, true));
    let back = waits(&bore(&mut path, "5 mm"));
    assert_eq!(drawn(&path, "mount", "vent"), (5.0, false));
    // The hole is too tight again. The warning says so, though the row in
    // the Checks tab does not come: the window offers the correction.
    let said = "is drawn as designed again; print 1 showed that it is too tight there (F-904)";
    assert!(back[0].1.ends_with(said), "{back:?}");
    assert_eq!(waiting(&path), []);
    ok(&mut path, "propose_fit_correction", mount);
    assert_eq!(drawn(&path, "mount", "vent"), (5.3, true));

    // The size the correction gave the hole is another size too, though the
    // part is drawn the same.
    let same = bore(&mut path, "5.3 mm");
    assert_eq!(drawn(&path, "mount", "vent"), (5.3, false));
    assert_eq!(waits(&same).len(), 1, "{same:?}");
}

/// An edit by hand keeps the correction as a slider does: another size of
/// insert takes the fit table's number, and the first one its own again.
#[test]
fn another_size_by_hand_keeps_the_correction_for_the_first() {
    let (mut path, _) = project(library(Vec::new()));
    let print = printed(&mut path, "mount");
    report(
        &mut path,
        print,
        json!([{ "feature": "inserts", "fit": "too_tight" }]),
    );
    ok(
        &mut path,
        "propose_fit_correction",
        json!({ "part": "mount" }),
    );
    assert_eq!(drawn(&path, "mount", "inserts"), (4.504, true));
    let size = |path: &mut CommandPath, size: &str| {
        let set = json!({ "part": "mount", "id": "inserts", "set": { "size": size } });
        ok(path, "set_feature", set)
    };
    let (_, message) = waits(&size(&mut path, "M4")).remove(0);
    assert!(
        message.contains("does not hold at 5.6 mm, so it takes its number from the fit table"),
        "{message}"
    );
    let (now, own) = drawn(&path, "mount", "inserts");
    assert!(now > 5.6 && !own, "{now}");
    assert_eq!(waits(&size(&mut path, "M3")), []);
    assert_eq!(drawn(&path, "mount", "inserts"), (4.504, true));
}

/// A correction from before it kept its size does not know where it holds,
/// so another size takes it away, as it did.
#[test]
fn another_size_drops_a_correction_that_names_none() {
    let (mut path, _) = project(library(Vec::new()));
    let print = printed(&mut path, "mount");
    report(
        &mut path,
        print,
        json!([{ "feature": "vent", "fit": "too_tight" }]),
    );
    ok(
        &mut path,
        "propose_fit_correction",
        json!({ "part": "mount" }),
    );
    let mut graph = state(&path).part("mount").unwrap().clone();
    let own = graph["features"][4]["fit_correction"]
        .as_object_mut()
        .unwrap();
    own.remove("at_size").unwrap();
    let mut old = state(&path).clone();
    old.apply(&ChangeSet::default().set_part("mount", graph))
        .unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(LibraryExecutor::new(Arc::new(RwLock::new(library(
            Vec::new(),
        ))))),
        Box::new(Kernel),
        Transactions::new(old, 1),
    );
    assert_eq!(drawn(&path, "mount", "vent"), (5.1, true));
    let set = json!({ "part": "mount", "id": "vent", "set": { "diameter_mm": 8 } });
    ok(&mut path, "set_feature", set);
    assert_eq!(drawn(&path, "mount", "vent"), (8.0, false));
    let vent = &state(&path).part("mount").unwrap()["features"][4];
    assert_eq!(vent.get("fit_correction"), None);
}

/// F-904: how a print fits is the user's word. A model may propose the
/// correction, and its change waits for the user like any other.
#[test]
fn a_model_proposes_but_never_reports() {
    let registry = Registry::new();
    let agent = Context::agent(Phase::Act);
    let report = json!({ "record": 1, "fits": [{ "feature": "seat", "fit": "fits" }] });
    let err = registry.check(&agent, "report_fit", &report).unwrap_err();
    assert_eq!(err.code, ErrorCode::Denied);
    assert!(
        registry
            .check(
                &agent,
                "propose_fit_correction",
                &json!({ "part": "mount" })
            )
            .is_ok()
    );
    // It takes no number, so no model can pick one (AD-04).
    let sneaky = json!({ "part": "mount", "per_side_mm": 0.3 });
    let err = registry
        .check(&agent, "propose_fit_correction", &sneaky)
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(prints::next_id(&ProjectState::new()), 1);
}

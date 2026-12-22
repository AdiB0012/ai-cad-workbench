//! Holes by kind take their numbers from the fit table of the part's
//! manufacturing target, as `targets.lock` pins it (F-503, AD-04, AD-13).
//! The worker receives only the numbers.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use acw_core::fits::{FitSize, FitUse, Fits};
use acw_core::rebuild::{Build, part_build, part_request};
use acw_core::{ChangeSet, Error, Intent, ProjectState};
use acw_rules::fit::{Calibration, FitTable, default_table};
use acw_rules::hole::{FitValue, HoleKind, HoleSize};
use serde_json::{Value, json};

const TARGET: &str = "bambu_lab_p1s_pla";

/// A 60 x 40 x 10 mm plate, then `hole` on its top at point `a`: an M3
/// heat insert unless `hole` says otherwise.
fn graph(hole: Value) -> Value {
    let mut base = json!({
        "type": "hole", "id": "h", "intent": "i-3", "on": { "face": "plate.end" },
        "kind": "heat_insert", "size": "M3",
        "at": [{ "id": "a", "at": ["-15 mm", "5 mm"] }, { "id": "b", "at": ["15 mm", "5 mm"] }]
    });
    if let (Value::Object(b), Value::Object(patch)) = (&mut base, hole) {
        for (key, value) in patch {
            if value.is_null() {
                b.remove(&key);
            } else {
                b.insert(key, value);
            }
        }
    }
    json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"],
        "features": [
            { "type": "sketch", "id": "s", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [
                  { "id": "a", "line": { "from": ["-30 mm", "-20 mm"], "to": ["30 mm", "-20 mm"] } },
                  { "id": "b", "line": { "from": ["30 mm", "-20 mm"], "to": ["30 mm", "20 mm"] } },
                  { "id": "c", "line": { "from": ["30 mm", "20 mm"], "to": ["-30 mm", "20 mm"] } },
                  { "id": "d", "line": { "from": ["-30 mm", "20 mm"], "to": ["-30 mm", "-20 mm"] } }
              ] },
            { "type": "extrude", "id": "plate", "intent": "i-2", "profile": "s",
              "distance": "10 mm", "operation": "new" },
            base
        ]
    })
}

/// A target as `targets.lock` pins it, with the PLA material and `table`.
/// The core reads only the material and the fit table.
fn target(table: &FitTable) -> Value {
    let pla = acw_rules::builtin_material("pla").unwrap().unwrap();
    json!({
        "printer": { "id": "bambu-lab-p1s" },
        "material": pla,
        "fit_table": table,
    })
}

fn pla_default() -> FitTable {
    default_table("bambu-lab-p1s", "pla").unwrap().unwrap()
}

/// A state with the plate, its intent records, and `target` as the
/// project's default when given.
fn state(graph: Value, target: Option<Value>) -> ProjectState {
    let mut change = ChangeSet::default().set_part("plate", graph);
    for id in ["i-1", "i-2", "i-3"] {
        change = change.add_intent(
            id,
            Intent {
                part: Some("plate".into()),
                feature: None,
                text: format!("why {id}"),
                author: acw_core::Author::User,
                at: "2026-12-22T00:00:00Z".into(),
            },
        );
    }
    if let Some(target) = target {
        change = change
            .set_target(TARGET, target)
            .set_default_target(Some(TARGET));
    }
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    state
}

fn built(hole: Value, table: &FitTable) -> Build {
    let state = state(graph(hole), Some(target(table)));
    let values = state.params().evaluate();
    part_build(&state, "plate", &values).unwrap().unwrap()
}

/// The numbers a hole by kind took from the table.
fn hole_size(fit: &FitUse) -> &HoleSize {
    match &fit.size {
        FitSize::Hole(size) => size,
        other => panic!("not a hole by kind: {other:?}"),
    }
}

fn hole_request(build: &Build) -> &Value {
    &build.request["features"][2]
}

/// The feature, field and message of a refused request.
fn refused(state: &ProjectState) -> (String, String, String) {
    let values = state.params().evaluate();
    match part_request(state, "plate", &values).unwrap_err() {
        Error::Feature {
            feature,
            field,
            message,
            ..
        } => (feature, field, message),
        other => panic!("not a feature error: {other:?}"),
    }
}

#[test]
fn a_heat_insert_takes_the_inserts_hole_plus_the_hole_shrink() {
    // The CNC Kitchen M3x5.7 asks for a 4.0 mm hole, 6.7 mm deep; the
    // default PLA table of a P1S shrinks a 4 mm hole by 0.202 mm per side.
    let build = built(json!({}), &pla_default());
    let hole = hole_request(&build);
    assert_eq!(hole["kind"], "heat_insert");
    assert_eq!(hole["diameter_mm"], json!(4.404));
    assert_eq!(hole["depth_mm"], json!(6.7));
    assert_eq!(hole["through"], json!(false));
    assert!(hole.get("size").is_none(), "the worker gets numbers only");
    assert_eq!(build.fits.len(), 1);
    let fit = &build.fits[0];
    assert_eq!(fit.feature, "h");
    assert_eq!(fit.target, TARGET);
    assert_eq!(fit.fit_source, "default:bambu-lab-p1s/pla");
    assert!(!fit.calibrated);
    assert_eq!(hole_size(fit).kind, HoleKind::HeatInsert);
    assert_eq!(hole_size(fit).part, "M3x5.7");
    assert_eq!(fit.size.uses(), [FitValue::HoleShrink]);
}

#[test]
fn a_calibrated_table_changes_the_numbers_and_the_hash() {
    let default = built(json!({}), &pla_default());
    let mut table = pla_default();
    table.calibration = Calibration::Calibrated;
    table.hole_shrink_mm = 0.1;
    let calibrated = built(json!({}), &table);
    assert_eq!(hole_request(&calibrated)["diameter_mm"], json!(4.217));
    assert!(calibrated.fits[0].calibrated);
    assert_eq!(
        calibrated.fits[0].fit_source,
        "calibrated:bambu-lab-p1s/pla"
    );
    // A part's version covers the fit values (architecture, "Manufacturing,
    // printer and part lifecycle").
    assert_ne!(
        hole_request(&default)["hash"],
        hole_request(&calibrated)["hash"]
    );
}

#[test]
fn every_kind_sends_its_finished_numbers() {
    let table = pla_default();
    let clearance = built(json!({ "kind": "clearance" }), &table);
    let h = hole_request(&clearance);
    assert_eq!(h["diameter_mm"], json!(3.8));
    assert_eq!(h["through"], json!(true));
    assert!(h.get("depth_mm").is_none());

    let blind = built(json!({ "kind": "clearance", "depth": "4 mm" }), &table);
    assert_eq!(hole_request(&blind)["depth_mm"], json!(4.0));
    assert_eq!(hole_request(&blind)["through"], json!(false));

    let tapped = built(json!({ "kind": "tapped" }), &table);
    let h = hole_request(&tapped);
    assert_eq!(
        (h["diameter_mm"].clone(), h["depth_mm"].clone()),
        (json!(2.928), json!(6.0))
    );

    let nut = built(json!({ "kind": "captive_nut" }), &table);
    let h = hole_request(&nut);
    assert_eq!(h["diameter_mm"], json!(3.8));
    assert_eq!(h["through"], json!(true));
    assert_eq!(h["nut_flats_mm"], json!(5.88));
    assert_eq!(h["nut_depth_mm"], json!(2.4));
    assert!(h.get("depth_mm").is_none());

    let seat = built(json!({ "kind": "bearing_seat", "size": "608ZZ" }), &table);
    let h = hole_request(&seat);
    assert_eq!(h["diameter_mm"], json!(22.076));
    assert_eq!(h["depth_mm"], json!(7.0));
    assert_eq!(h["through"], json!(false));
    assert_eq!(h["opening_d_mm"], json!(19.776));
    assert_eq!(hole_size(&seat.fits[0]).part, "608");
    assert_eq!(seat.fits[0].size.uses(), [FitValue::HoleShrink]);
}

#[test]
fn a_plain_hole_needs_no_target() {
    let plain = json!({ "kind": "plain", "size": null, "diameter": "3 mm" });
    let state = state(graph(plain), None);
    let values = state.params().evaluate();
    let build = part_build(&state, "plate", &values).unwrap().unwrap();
    assert_eq!(build.request["features"][2]["diameter_mm"], json!(3.0));
    assert!(build.fits.is_empty());
}

#[test]
fn a_suppressed_hole_takes_nothing_from_the_table() {
    let build = built(json!({ "suppressed": true }), &pla_default());
    assert_eq!(build.request["features"].as_array().unwrap().len(), 2);
    assert!(build.fits.is_empty());
}

#[test]
fn a_hole_by_kind_without_a_usable_table_is_refused_at_its_kind() {
    let (feature, field, msg) = refused(&state(graph(json!({})), None));
    assert_eq!((feature.as_str(), field.as_str()), ("h", "kind"));
    assert!(
        msg.contains("takes its numbers from the part's fit table, and part \"plate\" has no manufacturing target"),
        "{msg}"
    );

    // The project names a target that targets.lock does not hold.
    let mut missing = state(graph(json!({})), None);
    missing
        .apply(&ChangeSet::default().set_default_target(Some("gone")))
        .unwrap();
    let (_, field, msg) = refused(&missing);
    assert_eq!(field, "kind");
    assert!(msg.contains("which targets.lock does not hold"), "{msg}");

    // A table edited by hand into one that breaks a rule is never used.
    let mut broken = pla_default();
    broken.press_mm = 0.5;
    let (_, field, msg) = refused(&state(graph(json!({})), Some(target(&broken))));
    assert_eq!(field, "kind");
    assert!(msg.contains("breaks a rule"), "{msg}");
    assert!(msg.contains("grow from press to sliding to loose"), "{msg}");

    // So is the table of another material.
    let petg = default_table("bambu-lab-p1s", "petg").unwrap().unwrap();
    let (_, _, msg) = refused(&state(graph(json!({})), Some(target(&petg))));
    assert!(
        msg.contains("its fit table is for petg, and its material builds with the tables of pla"),
        "{msg}"
    );

    // And the table of another printer.
    let p1p = default_table("bambu-lab-p1p", "pla").unwrap().unwrap();
    let (_, _, msg) = refused(&state(graph(json!({})), Some(target(&p1p))));
    assert!(
        msg.contains(
            "its fit table is for printer bambu-lab-p1p, and its printer is bambu-lab-p1s"
        ),
        "{msg}"
    );

    let mut no_table = target(&pla_default());
    no_table.as_object_mut().unwrap().remove("fit_table");
    let (_, _, msg) = refused(&state(graph(json!({})), Some(no_table)));
    assert!(msg.contains("it has no fit_table"), "{msg}");
}

#[test]
fn an_imported_printer_builds_with_the_tables_of_its_fit_printer() {
    // F-501, ACW-53: an imported printer names a built-in one in
    // fit_printer, and builds with that printer's default tables.
    let mut imported = target(&pla_default());
    imported["printer"] = json!({ "id": "user-my-p1s", "fit_printer": "bambu-lab-p1s" });
    let state = state(graph(json!({})), Some(imported));
    let values = state.params().evaluate();
    let build = part_build(&state, "plate", &values).unwrap().unwrap();
    assert_eq!(build.request["features"][2]["diameter_mm"], json!(4.404));

    // A table calibrated for the imported printer is its own.
    let mut table = pla_default();
    table.printer = "user-my-p1s".into();
    table.calibration = Calibration::Calibrated;
    let mut calibrated = target(&table);
    calibrated["printer"] = json!({ "id": "user-my-p1s", "fit_printer": "bambu-lab-p1s" });
    let state = self::state(graph(json!({})), Some(calibrated));
    let values = state.params().evaluate();
    let build = part_build(&state, "plate", &values).unwrap().unwrap();
    assert_eq!(build.fits[0].fit_source, "calibrated:user-my-p1s/pla");
}

#[test]
fn hole_by_kind_inputs_the_rules_engine_decides_are_refused() {
    let with_target = |hole: Value| state(graph(hole), Some(target(&pla_default())));
    for (hole, field, says) in [
        (
            json!({ "diameter": "4 mm" }),
            "diameter",
            "only a plain hole takes a diameter",
        ),
        (
            json!({ "size": null }),
            "size",
            "a heat_insert hole needs a size",
        ),
        (
            json!({ "depth": "5 mm" }),
            "depth",
            "takes its depth from the rules engine",
        ),
        (
            json!({ "kind": "captive_nut", "depth": "through" }),
            "depth",
            "takes its depth from the rules engine",
        ),
        (
            json!({ "size": "M7" }),
            "size",
            "there is no heat insert \"M7\"",
        ),
        (
            json!({ "kind": "bearing_seat", "size": "MR85ZZ" }),
            "size",
            "no shoulder for bearing MR85ZZ",
        ),
    ] {
        let (feature, got, msg) = refused(&with_target(hole.clone()));
        assert_eq!(
            (feature.as_str(), got.as_str()),
            ("h", field),
            "{hole}: {msg}"
        );
        assert!(msg.contains(says), "{hole}: {msg}");
    }
}

#[test]
fn a_part_reads_its_own_target_before_the_default() {
    let mut own = graph(json!({}));
    own["target"] = json!("own");
    let mut table = pla_default();
    table.calibration = Calibration::Calibrated;
    table.hole_shrink_mm = 0.0;
    let mut state = state(own, Some(target(&pla_default())));
    state
        .apply(&ChangeSet::default().set_target("own", target(&table)))
        .unwrap();
    let values = state.params().evaluate();
    let build = part_build(&state, "plate", &values).unwrap().unwrap();
    assert_eq!(build.request["features"][2]["diameter_mm"], json!(4.0));
    assert_eq!(build.fits[0].target, "own");
    assert!(
        matches!(Fits::of_part(&state, "plate"), Fits::Table { target, .. } if target == "own")
    );
}

#[test]
fn face_names_follow_the_kind() {
    let named = |hole: Value, name: &str| {
        let mut g = graph(hole);
        g["aliases"] = json!({ "probe": name });
        let state = state(g, Some(target(&pla_default())));
        let values = state.params().evaluate();
        part_request(&state, "plate", &values).map(|_| ())
    };
    named(json!({}), "h[a].wall").unwrap();
    named(json!({}), "h[b].floor").unwrap();
    named(json!({ "kind": "captive_nut" }), "h[a].nut").unwrap();
    named(
        json!({ "kind": "bearing_seat", "size": "608" }),
        "h[a].seat",
    )
    .unwrap();
    named(
        json!({ "kind": "bearing_seat", "size": "608" }),
        "h[a].opening",
    )
    .unwrap();
    for (hole, name, says) in [
        (
            json!({ "kind": "captive_nut" }),
            "h[a].floor",
            "a through hole has no floor",
        ),
        (
            json!({ "kind": "clearance" }),
            "h[a].floor",
            "a through hole has no floor",
        ),
        (
            json!({ "kind": "bearing_seat", "size": "608" }),
            "h[a].floor",
            "a bearing seat has no floor",
        ),
        (json!({}), "h[a].nut", "a hole makes"),
        (
            json!({ "kind": "captive_nut" }),
            "h[a].opening",
            "a hole makes",
        ),
        (json!({}), "h[a].seat", "a hole makes"),
    ] {
        match named(hole.clone(), name).unwrap_err() {
            Error::Feature { field, message, .. } => {
                assert_eq!(field, "aliases.probe", "{hole} {name}");
                assert!(message.contains(says), "{hole} {name}: {message}");
            }
            other => panic!("{hole} {name}: {other:?}"),
        }
    }
}

//! A feature's own fit correction, from the user's report on a print
//! (F-904): it stands in for the value of the fit table the feature's fit
//! rests on, for the printer and the material of that print (AD-04, AD-13).

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use acw_core::rebuild::{Build, part_build, version};
use acw_core::{ChangeSet, Error, Intent, ProjectState};
use acw_rules::fit::{FitTable, default_table};
use acw_rules::hole::FitValue;
use serde_json::{Value, json};

const TARGET: &str = "bambu_lab_p1s_pla";

/// A 60 x 40 x 10 mm plate, then `fit` on its top.
fn graph(fit: Value) -> Value {
    json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"],
        "features": [
            { "type": "sketch", "id": "s", "intent": "i", "on": { "plane": "XY" },
              "entities": [
                  { "id": "a", "line": { "from": ["-30 mm", "-20 mm"], "to": ["30 mm", "-20 mm"] } },
                  { "id": "b", "line": { "from": ["30 mm", "-20 mm"], "to": ["30 mm", "20 mm"] } },
                  { "id": "c", "line": { "from": ["30 mm", "20 mm"], "to": ["-30 mm", "20 mm"] } },
                  { "id": "d", "line": { "from": ["-30 mm", "20 mm"], "to": ["-30 mm", "-20 mm"] } }
              ] },
            { "type": "extrude", "id": "plate", "intent": "i", "profile": "s",
              "distance": "10 mm", "operation": "new" },
            fit
        ]
    })
}

fn patched(mut base: Value, patch: Value) -> Value {
    for (key, value) in patch.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

fn hole(patch: Value) -> Value {
    let base = json!({
        "type": "hole", "id": "h", "intent": "i", "on": { "face": "plate.end" },
        "at": [{ "id": "a", "at": ["-15 mm", "5 mm"] }]
    });
    patched(base, patch)
}

fn pin(patch: Value) -> Value {
    let base = json!({
        "type": "pin", "id": "h", "intent": "i", "on": { "face": "plate.end" },
        "at": [{ "id": "a", "at": ["-15 mm", "5 mm"] }],
        "end": "hole", "diameter": "4 mm", "length": "6 mm", "fit": "sliding"
    });
    patched(base, patch)
}

fn slot(patch: Value) -> Value {
    let base = json!({
        "type": "dovetail", "id": "h", "intent": "i", "on": { "face": "plate.end" },
        "from": ["-30 mm", "0 mm"], "to": ["30 mm", "0 mm"],
        "end": "slot", "depth": "3 mm", "fit": "sliding"
    });
    patched(base, patch)
}

/// A correction from a print of PLA on a P1S.
fn corrected(value: &str, per_side: &str) -> Value {
    json!({ "fit_correction": {
        "printer": "bambu-lab-p1s", "material": "pla", "value": value, "per_side": per_side
    } })
}

fn table(material: &str) -> FitTable {
    default_table("bambu-lab-p1s", material).unwrap().unwrap()
}

fn state(feature: Value, material: Option<&str>) -> ProjectState {
    let mut change = ChangeSet::default()
        .set_part("plate", graph(feature))
        .add_intent(
            "i",
            Intent {
                part: Some("plate".into()),
                feature: None,
                text: "why".into(),
                author: acw_core::Author::User,
                at: "2026-12-23T00:00:00Z".into(),
            },
        );
    if let Some(material) = material {
        let target = json!({
            "printer": { "id": "bambu-lab-p1s" },
            "material": acw_rules::builtin_material(material).unwrap().unwrap(),
            "fit_table": table(material),
        });
        change = change
            .set_target(TARGET, target)
            .set_default_target(Some(TARGET));
    }
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    state
}

fn built(feature: Value, material: &str) -> Build {
    let state = state(feature, Some(material));
    part_build(&state, "plate", &state.params().evaluate())
        .unwrap()
        .unwrap()
}

/// The field and message of a refused part.
fn refused(feature: Value, material: Option<&str>) -> (String, String) {
    let state = state(feature, material);
    match part_build(&state, "plate", &state.params().evaluate()).unwrap_err() {
        Error::Feature { field, message, .. } => (field, message),
        other => panic!("not a feature error: {other:?}"),
    }
}

fn number(build: &Build, name: &str) -> Value {
    build.request["features"][2][name].clone()
}

/// Every feature a print can be reported on, with what its fit rests on.
#[test]
fn a_part_names_the_holes_seats_and_joints_a_print_shows() {
    let insert = built(hole(json!({ "kind": "heat_insert", "size": "M3" })), "pla");
    let point = &insert.points[0];
    assert_eq!((point.feature.as_str(), point.kind), ("h", "heat_insert"));
    assert_eq!(point.size.as_deref(), Some("M3"));
    assert_eq!(point.basis.value, FitValue::HoleShrink);
    assert_eq!((point.basis.drawn_mm, point.own), (4.404, false));

    let plain = built(hole(json!({ "kind": "plain", "diameter": "5 mm" })), "pla");
    let point = &plain.points[0];
    assert_eq!((point.kind, point.basis.from_table), ("plain", false));
    assert_eq!(point.basis.drawn_mm, 5.0);
    assert!(plain.fits.is_empty(), "it takes nothing from the table");

    let hinge = built(pin(json!({})), "pla");
    assert_eq!(hinge.points[0].kind, "pin");
    assert_eq!(hinge.points[0].basis.value, FitValue::Sliding);
    let slot = built(slot(json!({})), "pla");
    assert_eq!(slot.points[0].kind, "dovetail");
    // The male end is built as the design gives it: the fit is the hole's.
    assert!(built(pin(json!({ "end": "pin" })), "pla").points.is_empty());
}

#[test]
fn a_correction_replaces_the_value_the_fit_rests_on() {
    let insert = json!({ "kind": "heat_insert", "size": "M3" });
    let before = built(hole(insert.clone()), "pla");
    let after = built(
        patched(hole(insert), corrected("hole_shrink", "0.252 mm")),
        "pla",
    );
    // The maker's 4 mm hole plus 2 x 0.252 mm.
    assert_eq!(number(&after, "diameter_mm"), json!(4.504));
    assert_eq!(number(&after, "depth_mm"), number(&before, "depth_mm"));
    let point = &after.points[0];
    assert!(point.own);
    assert_eq!(point.basis.per_side_mm, 0.252);
    // Its number is the user's own measure, so it is no default fit.
    assert_eq!(after.fits[0].fit_source, "fit_report:bambu-lab-p1s/pla");
    assert!(after.fits[0].calibrated);
    // AC-17: the part's version changes, so the old print is outdated.
    assert_ne!(version(&before.request), version(&after.request));

    let hinge = built(
        patched(pin(json!({})), corrected("sliding", "0.25 mm")),
        "pla",
    );
    assert_eq!(number(&hinge, "diameter_mm"), json!(4.5));
    assert_eq!(number(&hinge, "length_mm"), json!(6.25));
    let slot = built(
        patched(slot(json!({})), corrected("sliding", "0.25 mm")),
        "pla",
    );
    assert_eq!(number(&slot, "extend_mm"), json!(0.25));
}

#[test]
fn a_captive_nuts_correction_is_its_pockets() {
    let nut = json!({ "kind": "captive_nut", "size": "M3" });
    let after = built(
        patched(hole(nut), corrected("hole_shrink", "0.24 mm")),
        "pla",
    );
    assert_eq!(number(&after, "nut_flats_mm"), json!(5.98));
    assert_eq!(
        number(&after, "diameter_mm"),
        json!(3.8),
        "the screw's hole"
    );
    // The screw's hole still takes a default clearance.
    assert!(!after.fits[0].calibrated);
}

#[test]
fn a_plain_hole_is_drawn_larger_or_smaller_than_its_diameter() {
    let plain = json!({ "kind": "plain", "diameter": "5 mm" });
    for (per_side, drawn) in [("0.15 mm", 5.3), ("-0.05 mm", 4.9)] {
        let feature = patched(hole(plain.clone()), corrected("hole_shrink", per_side));
        let after = built(feature, "pla");
        assert_eq!(number(&after, "diameter_mm"), json!(drawn), "{per_side}");
        assert!(after.points[0].own);
    }
}

#[test]
fn a_correction_holds_for_its_printer_and_material_alone() {
    let insert = json!({ "kind": "heat_insert", "size": "M3" });
    let feature = patched(hole(insert.clone()), corrected("hole_shrink", "0.3 mm"));
    let petg = built(feature.clone(), "petg");
    let table_s = built(hole(insert), "petg");
    assert_eq!(
        number(&petg, "diameter_mm"),
        number(&table_s, "diameter_mm")
    );
    assert!(!petg.points[0].own);
    assert_eq!(petg.fits[0].fit_source, "default:bambu-lab-p1s/petg");
    // Back on PLA it holds again.
    assert_eq!(number(&built(feature, "pla"), "diameter_mm"), json!(4.6));
}

#[test]
fn a_correction_that_breaks_a_rule_is_refused_with_its_field() {
    let insert = || hole(json!({ "kind": "heat_insert", "size": "M3" }));
    let (field, message) = refused(patched(insert(), corrected("loose", "0.3 mm")), Some("pla"));
    assert_eq!(field, "fit_correction.value");
    assert_eq!(
        message,
        "it corrects the loose clearance of a feature whose fit rests on the hole shrink"
    );
    for bad in ["-0.01 mm", "0.6 mm"] {
        let (field, message) = refused(
            patched(insert(), corrected("hole_shrink", bad)),
            Some("pla"),
        );
        assert_eq!(field, "fit_correction.per_side");
        assert!(
            message.contains("not between 0 and 0.5 mm per side"),
            "{message}"
        );
    }
    let (field, message) = refused(
        patched(pin(json!({ "end": "pin" })), corrected("sliding", "0.2 mm")),
        Some("pla"),
    );
    assert_eq!(field, "fit_correction");
    assert!(message.contains("the other end takes the fit"), "{message}");
    // A corrected plain hole needs the target its correction holds for.
    let plain = hole(json!({ "kind": "plain", "diameter": "5 mm" }));
    let (field, message) = refused(patched(plain, corrected("hole_shrink", "0.1 mm")), None);
    assert_eq!(field, "fit_correction");
    assert!(message.contains("set_target"), "{message}");
}

/// A snap fit's catch is sized from the table, its hook from the material.
#[test]
fn a_snap_fits_catch_takes_a_correction_and_its_hook_does_not() {
    let snap = |patch: Value| {
        let base = json!({
            "type": "snap_fit", "id": "h", "intent": "i", "on": { "face": "plate.end" },
            "at": [{ "id": "a", "at": ["-15 mm", "5 mm"] }], "end": "catch", "toward": "0 deg",
            "length": "15 mm", "width": "6 mm", "undercut": "0.8 mm", "use": "once",
            "fit": "sliding"
        });
        patched(base, patch)
    };
    let before = built(snap(json!({})), "pla");
    let point = &before.points[0];
    assert_eq!(
        (point.kind, point.basis.value),
        ("snap_fit", FitValue::Sliding)
    );
    let sliding = table("pla").sliding_mm;
    assert_eq!(point.basis.drawn_mm, 6.0 + 2.0 * sliding);
    let after = built(snap(corrected("sliding", "0.3 mm")), "pla");
    assert_eq!(number(&after, "width_mm"), json!(6.6));
    assert_eq!(number(&after, "depth_mm"), json!(1.1));
    assert!(after.points[0].own);

    let hook = snap(json!({ "end": "hook" }));
    assert!(built(hook.clone(), "pla").points.is_empty());
    let (field, message) = refused(patched(hook, corrected("sliding", "0.3 mm")), Some("pla"));
    assert_eq!(field, "fit_correction");
    assert!(message.starts_with("a snap fit's hook"), "{message}");
}

/// An imported printer builds with the default table of the built-in one
/// it names, and a correction is its own: the two are different machines.
#[test]
fn a_correction_belongs_to_the_targets_own_printer() {
    let insert = json!({ "kind": "heat_insert", "size": "M3" });
    let mut feature = patched(hole(insert), corrected("hole_shrink", "0.3 mm"));
    feature["fit_correction"]["printer"] = json!("my-p1s");
    assert_eq!(
        built(feature.clone(), "pla").fits[0].fit_source,
        "default:bambu-lab-p1s/pla"
    );

    let mut state = state(feature, Some("pla"));
    let mut target = state.target(TARGET).unwrap().clone();
    target["printer"] = json!({ "id": "my-p1s", "fit_printer": "bambu-lab-p1s" });
    state
        .apply(&ChangeSet::default().set_target(TARGET, target))
        .unwrap();
    let build = part_build(&state, "plate", &state.params().evaluate())
        .unwrap()
        .unwrap();
    assert_eq!(number(&build, "diameter_mm"), json!(4.6));
    assert_eq!(build.fits[0].fit_source, "fit_report:my-p1s/pla");
}

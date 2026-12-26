//! Why a number is what it is (F-208): the rules engine's numbers of a part
//! as it is built now, taken apart into the standard part, the row of the
//! fit table and the correction of the user's own print.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use acw_core::explain::{Drawn, Rule, drawn};
use acw_core::rebuild::part_build;
use acw_core::{ChangeSet, Intent, ProjectState};
use acw_rules::fit::default_table;
use acw_rules::hole::{FitValue, HoleKind};
use acw_rules::worked::What;
use serde_json::{Value, json};

const TARGET: &str = "bambu_lab_p1s_pla";

/// A 60 x 40 x 10 mm plate with `features` on its top, for PLA on a P1S.
fn state(features: &[Value]) -> ProjectState {
    let mut all = vec![
        json!({ "type": "sketch", "id": "s", "intent": "i", "on": { "plane": "XY" },
          "entities": [{ "id": "r", "rect": { "centre": ["0 mm", "0 mm"],
              "length": "60 mm", "width": "40 mm" } }] }),
        json!({ "type": "extrude", "id": "plate", "intent": "i", "profile": "s",
          "distance": "10 mm", "operation": "new" }),
    ];
    for feature in features {
        let mut feature = feature.clone();
        feature["intent"] = json!("i");
        feature["on"] = json!({ "face": "plate.end" });
        if feature.get("at").is_none() && feature["type"] != "dovetail" {
            feature["at"] = json!([{ "id": "a", "at": ["0 mm", "0 mm"] }]);
        }
        all.push(feature);
    }
    let graph = json!({ "schema_version": 1, "part": "plate", "bodies": ["main"],
        "features": all });
    let target = json!({
        "printer": { "id": "bambu-lab-p1s" },
        "material": acw_rules::builtin_material("pla").unwrap().unwrap(),
        "fit_table": default_table("bambu-lab-p1s", "pla").unwrap().unwrap(),
    });
    let why = Intent {
        part: Some("plate".into()),
        feature: None,
        text: "why".into(),
        author: acw_core::Author::User,
        at: "2026-12-23T00:00:00Z".into(),
    };
    let change = ChangeSet::default()
        .set_part("plate", graph)
        .add_intent("i", why)
        .set_target(TARGET, target)
        .set_default_target(Some(TARGET));
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    state
}

fn explained(state: &ProjectState) -> Vec<Drawn> {
    drawn(state, "plate", &state.params().evaluate()).unwrap()
}

fn one(feature: Value) -> Drawn {
    let mut all = explained(&state(&[feature]));
    assert_eq!(all.len(), 1);
    all.remove(0)
}

fn correction(value: &str, per_side: &str) -> Value {
    json!({ "printer": "bambu-lab-p1s", "material": "pla", "value": value, "per_side": per_side })
}

/// The first number's terms: what, how often, and how much.
fn terms(drawn: &Drawn) -> Vec<(What, f64, f64)> {
    let terms = drawn.numbers[0].terms.iter();
    terms.map(|t| (t.what, t.times, t.value)).collect()
}

#[test]
fn an_inserts_hole_names_the_insert_the_row_and_the_default() {
    let hole = one(json!({ "type": "hole", "id": "h", "kind": "heat_insert", "size": "M3" }));
    assert_eq!(hole.rule, Rule::Hole(HoleKind::HeatInsert));
    assert_eq!(hole.standard.as_deref(), Some("M3x5.7"));
    assert_eq!(
        (hole.numbers[0].name, hole.numbers[0].value),
        ("diameter_mm", 4.404)
    );
    assert_eq!(
        terms(&hole),
        [(What::InsertHole, 1.0, 4.0), (What::HoleShrink, 2.0, 0.202)]
    );
    let fit = hole.fit.unwrap();
    assert_eq!(fit.source, "default:bambu-lab-p1s/pla");
    assert_eq!((fit.calibrated, fit.own), (false, false));
    let row = &hole.rows[0];
    assert_eq!(
        (row.value, row.table_mm, row.at_mm),
        (FitValue::HoleShrink, 0.186, Some(4.0))
    );
}

#[test]
fn a_correction_of_its_own_takes_the_rows_place() {
    let hole = one(
        json!({ "type": "hole", "id": "h", "kind": "heat_insert", "size": "M3",
        "fit_correction": correction("hole_shrink", "0.252 mm") }),
    );
    assert_eq!(hole.numbers[0].value, 4.504);
    assert_eq!(terms(&hole)[1], (What::HoleShrink, 2.0, 0.252));
    assert_eq!(hole.rows[0].per_side_mm, 0.252);
    assert!(hole.rows[0].sources.is_empty(), "nobody published it");
    let fit = hole.fit.unwrap();
    assert_eq!(fit.source, "fit_report:bambu-lab-p1s/pla");
    assert!(fit.own && fit.calibrated);

    // The design gives a plain hole its size, so it takes no row.
    let plain = json!({ "type": "hole", "id": "h", "kind": "plain", "diameter": "5 mm" });
    assert!(explained(&state(std::slice::from_ref(&plain))).is_empty());
    let mut corrected = plain;
    corrected["fit_correction"] = correction("hole_shrink", "0.05 mm");
    let hole = one(corrected);
    assert_eq!(hole.rule, Rule::CorrectedHole);
    assert_eq!(hole.numbers[0].value, 5.1);
    assert_eq!(
        terms(&hole),
        [(What::Given, 1.0, 5.0), (What::Correction, 2.0, 0.05)]
    );
    assert!(hole.rows.is_empty() && hole.fit.unwrap().own);
}

#[test]
fn a_joint_and_a_snap_fit_say_what_decides_them() {
    let pin = one(json!({ "type": "pin", "id": "h", "end": "hole",
        "diameter": "4 mm", "length": "6 mm", "fit": "sliding" }));
    assert_eq!(pin.rule, Rule::Pin);
    assert_eq!(
        terms(&pin),
        [(What::Given, 1.0, 4.0), (What::Sliding, 2.0, 0.2)]
    );
    assert_eq!(pin.rows[0].at_mm, None);

    let slot = one(
        json!({ "type": "dovetail", "id": "h", "end": "slot", "depth": "2 mm",
        "from": ["-30 mm", "0 mm"], "to": ["30 mm", "0 mm"], "fit": "sliding" }),
    );
    assert_eq!(slot.rule, Rule::Dovetail);
    assert!(slot.numbers.iter().all(|n| n.terms.is_empty()));
    assert_eq!(slot.rows.len(), 1);

    // The arm follows the material's strength, not the fit table.
    let hook = one(
        json!({ "type": "snap_fit", "id": "h", "end": "hook", "use": "once",
        "length": "15 mm", "width": "6 mm", "undercut": "1.2 mm", "toward": "0 deg", "fit": "loose" }),
    );
    assert_eq!(hook.rule, Rule::SnapHook);
    assert_eq!(hook.numbers[0].name, "thickness_mm");
    assert!(hook.fit.is_none() && hook.rows.is_empty());
    assert_eq!(hook.hook.unwrap().material, "pla");
}

/// The answer is about the part as it is built: the same numbers, in the
/// order of its features.
#[test]
fn the_numbers_are_the_ones_the_part_is_built_with() {
    let at = |x: &str| json!([{ "id": "a", "at": [x, "0 mm"] }]);
    let state = state(&[
        json!({ "type": "hole", "id": "nut", "kind": "captive_nut", "size": "M3", "at": at("-20 mm") }),
        json!({ "type": "hole", "id": "own", "kind": "plain", "diameter": "5 mm", "at": at("0 mm"),
                "fit_correction": correction("hole_shrink", "0.05 mm") }),
        json!({ "type": "hole", "id": "gone", "kind": "tapped", "size": "M3", "suppressed": true }),
        json!({ "type": "hole", "id": "seat", "kind": "bearing_seat", "size": "608", "at": at("17 mm") }),
    ]);
    let all = explained(&state);
    let ids: Vec<&str> = all.iter().map(|d| d.feature.as_str()).collect();
    assert_eq!(ids, ["nut", "own", "seat"]);
    let built = part_build(&state, "plate", &state.params().evaluate())
        .unwrap()
        .unwrap();
    for drawn in &all {
        let features = built.request["features"].as_array().unwrap();
        let feature = features.iter().find(|f| f["id"] == *drawn.feature).unwrap();
        for number in &drawn.numbers {
            assert_eq!(feature[number.name], json!(number.value), "{}", number.name);
        }
    }
    // A captive nut's screw has room, and its nut has none.
    let rows: Vec<FitValue> = all[0].rows.iter().map(|r| r.value).collect();
    assert_eq!(rows, [FitValue::Loose, FitValue::HoleShrink]);

    assert!(
        drawn(&state, "no_part", &state.params().evaluate())
            .unwrap()
            .is_empty()
    );
}

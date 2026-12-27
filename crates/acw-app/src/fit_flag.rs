//! The flag on parts built on default fits, and the one click that moves
//! them to the user's calibration (F-501; architecture, "Checks and
//! targets").
//!
//! A part is flagged when a hole by kind or a joint's female end (a pin's
//! hole, a dovetail's slot, a snap fit's catch, a split joint's socket)
//! takes its numbers from a default fit table, from another calibration
//! than the library's, or from a value its own calibration has not measured
//! yet. A part with no such feature is never flagged: no number of it comes
//! from a fit table. The flag says which targets the library holds a
//! calibration for, and `apply_calibration` moves those in one undoable
//! step. Everything here is derived from the model and the library on each
//! publish; nothing is stored.

use std::collections::BTreeMap;

use acw_core::ProjectState;
use acw_core::fits::{FitUse, Fits};
use acw_print::Catalog;
use acw_rules::hole::FitValue;
use acw_tools::calibration::movable;
use serde::Serialize;

/// Why a part's fit-table numbers are flagged.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FitFlag {
    /// The features whose numbers came from the fit table, by id, in the
    /// part's order.
    pub features: Vec<String>,
    /// Where they came from, such as `default:bambu-lab-p1s/pla`,
    /// `corrected:bambu-lab-p1s/pla` for a default table corrected from the
    /// user's prints, whose other values are not measured (F-904), or
    /// `estimated:bambu-lab-p1s/pla` for a calibration that has not measured
    /// `open` yet.
    pub fit_source: String,
    /// The values of the calibration the features use and the coupon has
    /// not measured, in the table's order. Empty on any other table.
    pub open: Vec<FitValue>,
    /// The material the fit table is for, by name: for a material the user
    /// added, the built-in one whose tables it builds with, which is the
    /// one to calibrate.
    pub material: String,
    /// The table was measured on the user's printer; the flag then says
    /// that the library holds another calibration.
    pub calibrated: bool,
    /// The targets to name to `apply_calibration`, in the order of
    /// `targets.lock`: the part's, and each other one that takes the same
    /// calibration, since the user moves a printer and a material, not a
    /// part. Empty while the library holds no calibration for the part, or
    /// its target breaks a rule.
    pub ready: Vec<String>,
    /// What they move to is a default table corrected from the user's
    /// prints, not a calibration (F-904).
    pub ready_corrected: bool,
}

/// A feature whose correction from the user's print waits (F-904): it was
/// made at another size than the feature has now. The feature is sized as if
/// nobody had printed it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WaitingCorrection {
    pub feature: String,
    /// The size the correction was made at, and the one the design gives the
    /// feature now, in mm.
    pub made_at_mm: f64,
    pub now_mm: f64,
    /// The feature takes the fit table's value meanwhile. A plain hole takes
    /// none and is drawn as designed.
    pub from_table: bool,
}

/// The corrections of `part` that wait, in the order of its features. One
/// is no longer listed once the user has reported on a print that shows the
/// feature at the size it has now.
pub fn waiting(model: &ProjectState, part: &str) -> Vec<WaitingCorrection> {
    acw_tools::fit_feedback::waiting(model, part)
        .into_iter()
        .filter_map(|point| {
            Some(WaitingCorrection {
                made_at_mm: point.waits_for_mm?,
                now_mm: point.design_mm?,
                from_table: point.basis.from_table,
                feature: point.feature,
            })
        })
        .collect()
}

/// The flag of each part that has one, by part.
pub fn flags(model: &ProjectState, catalog: &Catalog) -> BTreeMap<String, FitFlag> {
    let movable = movable(model, catalog);
    let mut flags = BTreeMap::new();
    for (part, uses) in acw_core::fits::uses(model) {
        // A feature with a correction of its own, from the user's print, has
        // nothing to take from another table (F-904).
        let uses: Vec<_> = uses
            .into_iter()
            .filter(|f| !(f.own && f.is_calibrated()))
            .collect();
        // A part builds with one target, so its features share a table.
        let (Some(first), Fits::Table { table, .. }) = (uses.first(), Fits::of_part(model, &part))
        else {
            continue;
        };
        let own = movable.iter().find(|m| m.name == first.target);
        let ready: Vec<String> = own.map_or_else(Vec::new, |own| {
            movable
                .iter()
                .filter(|m| m.table == own.table)
                .map(|m| m.name.clone())
                .collect()
        });
        let calibrated = uses.iter().all(FitUse::is_calibrated);
        if calibrated && ready.is_empty() {
            continue;
        }
        // A calibration that has not measured a value is only behind the
        // features that use it, unless the whole part has another to move to.
        let partly = table.is_calibrated() && !calibrated;
        let flagged = uses
            .iter()
            .filter(|f| !(partly && ready.is_empty() && f.is_calibrated()));
        let open: Vec<FitValue> = FitValue::ALL
            .into_iter()
            .filter(|value| partly && uses.iter().any(|f| f.open.contains(value)))
            .collect();
        let flag = FitFlag {
            features: flagged.map(|f| f.feature.clone()).collect(),
            // Not a feature's own source: one corrected for itself alone
            // names its print (F-904).
            fit_source: table.fit_source_of(&open),
            open,
            material: catalog
                .material(&table.material)
                .map_or_else(|| table.material.clone(), |m| m.name.clone()),
            calibrated,
            ready,
            ready_corrected: own.is_some_and(|own| !own.table.is_calibrated()),
        };
        flags.insert(part, flag);
    }
    flags
}

#[cfg(test)]
mod tests {
    use acw_core::{Author, ChangeSet, Intent};
    use serde_json::{Value, json};

    use super::*;

    const PLA: &str = "p1s_pla";

    fn catalog(calibrated: Vec<acw_rules::fit::FitTable>) -> Catalog {
        let builtin = Catalog::builtin().unwrap();
        Catalog::new(
            builtin.printers().to_vec(),
            builtin.materials().to_vec(),
            calibrated,
        )
    }

    fn pinned(catalog: &Catalog) -> Value {
        let selection = catalog.default_selection("bambu-lab-p1s").unwrap();
        serde_json::to_value(catalog.resolve(&selection).unwrap()).unwrap()
    }

    /// The P1S default for PLA, calibrated with a hole shrink of
    /// `shrink_mm`.
    fn calibration(shrink_mm: f64) -> acw_rules::fit::FitTable {
        let mut table = acw_rules::fit::default_table("bambu-lab-p1s", "pla")
            .unwrap()
            .unwrap();
        table.calibration = acw_rules::fit::Calibration::Calibrated;
        table.hole_shrink_mm = shrink_mm;
        table
    }

    /// `plate` with an M3 insert, `lid` with a plain hole, both made for
    /// PLA on a P1S with `target`.
    fn model(target: Value) -> ProjectState {
        let slab = json!([
            { "type": "sketch", "id": "s", "intent": "i", "on": { "plane": "XY" }, "entities": [
                { "id": "a", "line": { "from": ["0 mm", "0 mm"], "to": ["40 mm", "0 mm"] } },
                { "id": "b", "line": { "from": ["40 mm", "0 mm"], "to": ["40 mm", "40 mm"] } },
                { "id": "c", "line": { "from": ["40 mm", "40 mm"], "to": ["0 mm", "40 mm"] } },
                { "id": "d", "line": { "from": ["0 mm", "40 mm"], "to": ["0 mm", "0 mm"] } }
            ] },
            { "type": "extrude", "id": "slab", "intent": "i", "profile": "s",
              "distance": "10 mm", "operation": "new" }
        ]);
        let part = |id: &str, hole: Value| {
            let mut features = slab.as_array().unwrap().clone();
            features.push(hole);
            json!({ "schema_version": 1, "part": id, "bodies": ["main"], "features": features })
        };
        let at = json!([{ "id": "a", "at": ["10 mm", "10 mm"] }]);
        let change = ChangeSet::default()
            .add_intent(
                "i",
                Intent {
                    part: None,
                    feature: None,
                    text: "why".into(),
                    author: Author::User,
                    at: "2026-12-22T00:00:00Z".into(),
                },
            )
            .set_target(PLA, target)
            .set_default_target(Some(PLA))
            .set_part(
                "plate",
                part(
                    "plate",
                    json!({ "type": "hole", "id": "inserts", "intent": "i",
                            "on": { "face": "slab.end" }, "kind": "heat_insert", "size": "M3",
                            "at": at }),
                ),
            )
            .set_part(
                "lid",
                part(
                    "lid",
                    json!({ "type": "hole", "id": "vent", "intent": "i",
                            "on": { "face": "slab.end" }, "kind": "plain",
                            "diameter": "3 mm", "at": at }),
                ),
            );
        let mut model = ProjectState::new();
        model.apply(&change).unwrap();
        model
    }

    /// F-501: a part on default fits is flagged; one without a number from
    /// the table is not; the flag says when a calibration is ready.
    #[test]
    fn a_part_on_default_fits_is_flagged_until_it_moves() {
        let builtin = catalog(Vec::new());
        let model = model(pinned(&builtin));
        let shown = flags(&model, &builtin);
        assert_eq!(
            shown,
            BTreeMap::from([(
                "plate".to_string(),
                FitFlag {
                    features: vec!["inserts".into()],
                    fit_source: "default:bambu-lab-p1s/pla".into(),
                    open: Vec::new(),
                    material: "PLA".into(),
                    calibrated: false,
                    ready: Vec::new(),
                    ready_corrected: false,
                }
            )])
        );

        // Once the library holds a calibration, the flag offers it.
        let library = catalog(vec![calibration(0.1)]);
        let ready = flags(&model, &library);
        assert_eq!(ready["plate"].ready, [PLA]);

        // A project on that calibration has no flag; another one in the
        // library flags it again.
        let mut moved = model.clone();
        let mut target = pinned(&builtin);
        target["fit_table"] = serde_json::to_value(calibration(0.1)).unwrap();
        moved
            .apply(&ChangeSet::default().set_target(PLA, target))
            .unwrap();
        assert!(flags(&moved, &library).is_empty());
        let again = flags(&moved, &catalog(vec![calibration(0.12)]));
        assert!(again["plate"].calibrated);
        assert_eq!(again["plate"].fit_source, "calibrated:bambu-lab-p1s/pla");
        assert_eq!(again["plate"].ready, [PLA]);
    }

    /// ACW-230: a calibration without the steel pin leaves the insert's hole
    /// flagged, whose size needs the hole shrink, and says so. A pin's hole
    /// beside it takes only the clearance the peg measured.
    #[test]
    fn a_calibration_that_lacks_a_value_flags_the_features_that_use_it() {
        let builtin = catalog(Vec::new());
        let peg_only = {
            let mut table = calibration(0.05);
            let shrink = (FitValue::HoleShrink, acw_rules::fit::StandIn::PegRoom);
            table.not_measured = BTreeMap::from([shrink]);
            table
        };
        let mut target = pinned(&builtin);
        target["fit_table"] = serde_json::to_value(&peg_only).unwrap();
        let mut model = model(target);
        let mut plate = model.part("plate").unwrap().clone();
        plate["features"].as_array_mut().unwrap().push(json!({
            "type": "pin", "id": "pegs", "intent": "i", "on": { "face": "slab.end" },
            "end": "hole", "diameter": "4 mm", "length": "5 mm", "fit": "sliding",
            "at": [{ "id": "a", "at": ["25 mm", "25 mm"] }]
        }));
        model
            .apply(&ChangeSet::default().set_part("plate", plate))
            .unwrap();

        let flag = flags(&model, &catalog(vec![peg_only]))
            .remove("plate")
            .unwrap();
        assert_eq!(flag.features, ["inserts"]);
        assert_eq!(flag.open, [FitValue::HoleShrink]);
        assert_eq!(flag.fit_source, "estimated:bambu-lab-p1s/pla");
        assert!(!flag.calibrated && flag.ready.is_empty());

        // With the steel pin's row in the library, the part has a table to
        // move to, and with it all its fits.
        let ready = flags(&model, &catalog(vec![calibration(0.1)])).remove("plate");
        let ready = ready.unwrap();
        assert_eq!(ready.ready, [PLA]);
        assert_eq!(ready.features, ["inserts", "pegs"]);
    }

    /// F-501: the flag names every target that takes the same calibration,
    /// a material the user added included, and no target of another one.
    #[test]
    fn a_flag_names_each_target_of_its_calibration_and_the_table_s_material() {
        let builtin = catalog(Vec::new());
        let mut red = pinned(&builtin);
        red["material"]["id"] = json!("user-red-pla");
        red["material"]["name"] = json!("Red PLA");
        red["material"]["fit_material"] = json!("pla");
        let mut petg = pinned(&builtin);
        let table = acw_rules::fit::default_table("bambu-lab-p1s", "petg").unwrap();
        petg["material"] = serde_json::to_value(builtin.material("petg").unwrap()).unwrap();
        petg["fit_table"] = serde_json::to_value(table).unwrap();
        let mut model = model(pinned(&builtin));
        let made_for = |id: &str, target: &str| {
            let mut graph = model.part("plate").unwrap().clone();
            graph["part"] = json!(id);
            graph["target"] = json!(target);
            graph
        };
        let change = ChangeSet::default()
            .set_target("red", red)
            .set_target("petg", petg)
            .set_part("clip", made_for("clip", "red"))
            .set_part("tray", made_for("tray", "petg"));
        model.apply(&change).unwrap();

        let shown = flags(&model, &catalog(vec![calibration(0.1)]));
        assert_eq!(shown["plate"].ready, [PLA, "red"]);
        assert_eq!(shown["clip"].ready, [PLA, "red"]);
        assert_eq!(shown["clip"].material, "PLA");
        assert_eq!(shown["tray"].ready, [""; 0]);
        assert_eq!(shown["tray"].material, "PETG");
    }

    /// F-501: a target that breaks a rule has nothing to move to, whatever
    /// the library holds.
    #[test]
    fn a_part_whose_target_breaks_a_rule_has_no_calibration_to_move_to() {
        let mut target = pinned(&catalog(Vec::new()));
        target["plate"] = json!("no-such-plate");
        let model = model(target);
        let shown = flags(&model, &catalog(vec![calibration(0.1)]));
        assert!(!shown["plate"].calibrated);
        assert_eq!(shown["plate"].ready, [""; 0]);
    }

    /// F-904: a hole the user's print corrected takes nothing from another
    /// table, so it asks for no calibration. One corrected on another
    /// printer or material still builds on the default.
    #[test]
    fn a_hole_with_a_correction_of_its_own_is_not_flagged() {
        let builtin = catalog(Vec::new());
        let mut model = model(pinned(&builtin));
        let mut correct = |material: &str| {
            let mut plate = model.part("plate").unwrap().clone();
            plate["features"][2]["fit_correction"] = json!({ "printer": "bambu-lab-p1s",
                "material": material, "value": "hole_shrink", "per_side": "0.25 mm" });
            model
                .apply(&ChangeSet::default().set_part("plate", plate))
                .unwrap();
            flags(&model, &builtin)
        };
        assert!(correct("pla").is_empty());
        assert_eq!(correct("petg")["plate"].features, ["inserts"]);
    }

    /// F-904: a correction made at another size waits. The hole takes the
    /// fit table's value, so it is flagged as any other and has a note of
    /// its own.
    #[test]
    fn a_hole_whose_correction_waits_has_a_note() {
        let builtin = catalog(Vec::new());
        let mut model = model(pinned(&builtin));
        assert_eq!(waiting(&model, "plate"), []);
        let mut correct_at = |at_size: &str| {
            let mut plate = model.part("plate").unwrap().clone();
            plate["features"][2]["fit_correction"] = json!({ "printer": "bambu-lab-p1s",
                "material": "pla", "value": "hole_shrink", "per_side": "0.25 mm",
                "at_size": at_size });
            model
                .apply(&ChangeSet::default().set_part("plate", plate))
                .unwrap();
            (flags(&model, &builtin), waiting(&model, "plate"))
        };
        let (flags, waiting) = correct_at("4 mm");
        assert!(flags.is_empty() && waiting.is_empty());
        let (flags, waiting) = correct_at("5.6 mm");
        assert_eq!(flags["plate"].features, ["inserts"]);
        let inserts = WaitingCorrection {
            feature: "inserts".into(),
            made_at_mm: 5.6,
            now_mm: 4.0,
            from_table: true,
        };
        assert_eq!(waiting, [inserts]);
    }
}

//! The flag on parts built on default fits, and the one click that moves
//! them to the user's calibration (F-501; architecture, "Checks and
//! targets").
//!
//! A part is flagged when a hole by kind or a joint's female end (a pin's
//! hole, a dovetail's slot, a snap fit's catch) takes its numbers from a
//! default fit table, or from a calibration older than the library's. A part with no such feature is never flagged:
//! no number of it comes from a fit table. The flag says whether the
//! library holds a calibration to move to, which `apply_calibration` does
//! in one undoable step. Everything here is derived from the model and the
//! library on each publish; nothing is stored.

use std::collections::BTreeMap;

use acw_core::ProjectState;
use acw_print::Catalog;
use serde::Serialize;

/// Why a part's fit-table numbers are flagged.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FitFlag {
    /// The features whose numbers came from the fit table, by id, in the
    /// part's order.
    pub features: Vec<String>,
    /// Where they came from, such as `default:bambu-lab-p1s/pla`.
    pub fit_source: String,
    /// The table was measured on the user's printer; then the flag is for a
    /// newer calibration.
    pub calibrated: bool,
    /// Where `apply_calibration` takes them from, such as
    /// `calibrated:bambu-lab-p1s/pla`: the library's calibration for the
    /// target's printer and material. `None` while there is none to move
    /// to, so the user calibrates first.
    pub newer: Option<String>,
}

/// The flag of each part that has one, by part.
pub fn flags(model: &ProjectState, catalog: &Catalog) -> BTreeMap<String, FitFlag> {
    let mut flags = BTreeMap::new();
    for (part, uses) in acw_core::fits::uses(model) {
        // A part builds with one target, so its features share a table.
        let Some(first) = uses.first() else {
            continue;
        };
        let newer = acw_tools::target::pinned(model, &first.target)
            .ok()
            .and_then(|target| catalog.newer_calibration(&target).map(|t| t.fit_source()));
        let calibrated = uses.iter().all(|f| f.calibrated);
        if calibrated && newer.is_none() {
            continue;
        }
        let flag = FitFlag {
            features: uses.iter().map(|f| f.feature.clone()).collect(),
            fit_source: first.fit_source.clone(),
            calibrated,
            newer,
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
                    calibrated: false,
                    newer: None,
                }
            )])
        );

        // Once the library holds a calibration, the flag offers it.
        let library = catalog(vec![calibration(0.1)]);
        let ready = flags(&model, &library);
        assert_eq!(
            ready["plate"].newer.as_deref(),
            Some("calibrated:bambu-lab-p1s/pla")
        );

        // A project on that calibration has no flag; a newer one flags it
        // again.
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
        assert!(again["plate"].newer.is_some());
    }
}

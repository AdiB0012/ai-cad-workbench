//! Each part's print records as the window shows them (F-903). Whether a
//! record is outdated is derived here, from the part's version now, and
//! never stored (AD-14). What it was printed with comes from the record's
//! own pinned values: the target may have left `targets.lock` since.

use acw_core::prints::PrintResult;
use acw_core::rebuild::part_version;
use acw_core::{Evaluation, ProjectState};
use acw_print::Target;
use acw_tools::tools::export::VERSION_DIGITS;
use serde::Serialize;

use crate::target::TargetView;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PrintView {
    pub id: u64,
    /// The part version it was printed from, by its first digits, as the
    /// names of exported files show it.
    pub version: String,
    /// When the user recorded it, in UTC as the core stamped it.
    pub at: String,
    pub result: PrintResult,
    pub note: Option<String>,
    /// The target's name in `targets.lock` when it was recorded.
    pub target: String,
    /// What it was printed with, or `None` when the record's values do not
    /// read as a target.
    pub printed_with: Option<TargetView>,
    /// The part has changed since: its version now is another one, or it
    /// has none, because its features do not resolve.
    pub outdated: bool,
}

/// The print records of `part`, newest first. A part without records
/// costs nothing; one with records has its version worked out once.
pub fn of_part(model: &ProjectState, part: &str, values: &Evaluation) -> Vec<PrintView> {
    let mut records = model.prints_of(part).peekable();
    if records.peek().is_none() {
        return Vec::new();
    }
    let current = part_version(model, part, values).ok().flatten();
    let mut views: Vec<PrintView> = records
        .map(|(id, record)| PrintView {
            id,
            version: record.version.chars().take(VERSION_DIGITS).collect(),
            at: record.at.clone(),
            result: record.result,
            note: record.note.clone(),
            target: record.target.clone(),
            printed_with: Target::read(&record.target, &record.pinned)
                .ok()
                .map(|target| TargetView::of(&target)),
            outdated: record.is_outdated(current.as_deref()),
        })
        .collect();
    views.reverse();
    views
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use acw_core::{Author, ChangeSet, Intent, PrintRecord};
    use acw_print::Catalog;
    use serde_json::json;

    use super::*;

    const PLA: &str = "bambu_lab_p1s_0_4_stainless_steel_textured_pei_pla";

    fn plate(thickness: &str) -> ProjectState {
        let graph = json!({
            "schema_version": 1, "part": "plate", "bodies": ["main"], "aliases": {},
            "features": [
                { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
                  "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "20 mm" } }] },
                { "type": "extrude", "id": "body", "intent": "i-1", "profile": "outline",
                  "distance": "t", "operation": "new" },
            ]
        });
        let mut state = ProjectState::new();
        state
            .apply(
                &ChangeSet::default()
                    .set_parameter("t", thickness)
                    .set_part("plate", graph)
                    .set_part(
                        "lid",
                        json!({ "schema_version": 1, "bodies": [], "features": [] }),
                    )
                    .add_intent(
                        "i-1",
                        Intent {
                            part: Some("plate".into()),
                            feature: None,
                            text: "Why".into(),
                            author: Author::User,
                            at: "2026-12-22T09:00:00Z".into(),
                        },
                    ),
            )
            .unwrap();
        state
    }

    fn pinned() -> serde_json::Value {
        let catalog = Catalog::builtin().unwrap();
        let selection = catalog.default_selection("bambu-lab-p1s").unwrap();
        serde_json::to_value(catalog.resolve(&selection).unwrap()).unwrap()
    }

    fn record(version: &str, result: PrintResult, pinned: serde_json::Value) -> PrintRecord {
        PrintRecord {
            part: "plate".into(),
            version: version.into(),
            target: PLA.into(),
            pinned,
            result,
            note: None,
            at: "2026-12-22T10:00:00Z".into(),
            drawn_mm: BTreeMap::new(),
            fit: None,
        }
    }

    #[test]
    fn records_show_newest_first_and_outdated_once_the_part_changed() {
        let mut state = plate("4 mm");
        let values = state.params().evaluate();
        let now = part_version(&state, "plate", &values).unwrap().unwrap();
        let old = "0".repeat(64);
        state
            .apply(
                &ChangeSet::default()
                    .add_print(1, record(&old, PrintResult::Ok, pinned()))
                    .add_print(
                        2,
                        record(&now, PrintResult::Failed, json!({ "printer": 3 })),
                    ),
            )
            .unwrap();
        let views = of_part(&state, "plate", &state.params().evaluate());
        assert_eq!(views.iter().map(|v| v.id).collect::<Vec<_>>(), [2, 1]);
        assert_eq!(views[0].version, now[..8]);
        assert!(!views[0].outdated);
        assert_eq!(views[0].result, PrintResult::Failed);
        // Values that do not read as a target show no printer, and still show.
        assert_eq!(views[0].printed_with, None);
        assert_eq!(views[1].version, "00000000");
        assert!(views[1].outdated);
        let with = views[1].printed_with.as_ref().unwrap();
        assert_eq!(with.printer.name, "Bambu Lab P1S");
        assert_eq!(with.material.id, "pla");
        assert!(of_part(&state, "lid", &state.params().evaluate()).is_empty());
    }

    #[test]
    fn a_part_whose_features_do_not_resolve_has_every_record_outdated() {
        let mut state = plate("4 mm");
        let values = state.params().evaluate();
        let now = part_version(&state, "plate", &values).unwrap().unwrap();
        state
            .apply(&ChangeSet::default().add_print(1, record(&now, PrintResult::Ok, pinned())))
            .unwrap();
        // A thickness in degrees does not resolve as a distance.
        state
            .apply(&ChangeSet::default().set_parameter("t", "4 deg"))
            .unwrap();
        let views = of_part(&state, "plate", &state.params().evaluate());
        assert!(views[0].outdated);
    }
}

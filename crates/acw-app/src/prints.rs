//! Each part's print records as the window shows them (F-903). Whether a
//! record is outdated is derived here, from the part's version now, and
//! never stored (AD-14). What it was printed with comes from the record's
//! own pinned values: the target may have left `targets.lock` since.
//!
//! Each record also lists the holes, seats and joints it still shows, with
//! what the user said of them (F-904).

use acw_core::fits::FitPoint;
use acw_core::prints::{self, PrintRecord, PrintResult, Verdict};
use acw_core::rebuild::{self, part_build};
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
    /// The holes, seats and joints the print shows as the part is drawn
    /// now, in the part's order, for the user to report on (F-904). Empty
    /// for a failed print.
    pub fits: Vec<FitRow>,
    /// What the user reported on features that have changed since.
    pub past: Vec<PastFit>,
    /// The part has no hole by kind and no joint, so the user can say that
    /// it fits as a whole.
    pub whole: bool,
    /// The part is Fit confirmed by this print (F-900).
    pub confirmed: bool,
}

/// One hole, seat or joint of a print, and what the user said of it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FitRow {
    /// The feature's id.
    pub feature: String,
    /// A hole's kind, such as `heat_insert` or `plain`, or a joint's
    /// feature type, such as `pin`.
    pub kind: &'static str,
    /// The standard size a hole by kind names, such as `M3`.
    pub size: Option<String>,
    /// The size the user can measure, as it was drawn.
    pub drawn_mm: f64,
    /// Sized by the rules engine. A plain hole is not, and need not be
    /// reported.
    pub sized: bool,
    pub fit: Option<Verdict>,
    pub measured_mm: Option<f64>,
}

/// What the user said of a feature that is no longer drawn as printed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PastFit {
    pub feature: String,
    pub fit: Verdict,
    pub measured_mm: Option<f64>,
}

/// A part's print records, and what they say of its fits as they are drawn
/// now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PartPrints {
    /// Newest first.
    pub prints: Vec<PrintView>,
    /// The features that do not fit by the newest print that shows them, so
    /// a correction is due (F-904).
    pub off: Vec<String>,
}

/// The print records of `part`. A part without records costs nothing; one
/// with records is resolved once.
pub fn of_part(model: &ProjectState, part: &str, values: &Evaluation) -> PartPrints {
    let mut records = model.prints_of(part).peekable();
    if records.peek().is_none() {
        return PartPrints::default();
    }
    let build = part_build(model, part, values).ok().flatten();
    let current = build.as_ref().map(|b| rebuild::version(&b.request));
    let points = build.map(|b| b.points).unwrap_or_default();
    let mut views: Vec<PrintView> = records
        .map(|(id, record)| PrintView {
            fits: rows(record, &points),
            past: past(record, &points),
            whole: record.result == PrintResult::Ok
                && !record.is_outdated(current.as_deref())
                && !points.iter().any(|p| p.basis.from_table),
            confirmed: !record.is_outdated(current.as_deref())
                && prints::fit_confirmed(record, &points),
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
    PartPrints {
        prints: views,
        off: off(model, part, &points),
    }
}

/// The holes, seats and joints among `points` that `record` shows.
fn rows(record: &PrintRecord, points: &[FitPoint]) -> Vec<FitRow> {
    points
        .iter()
        .filter(|point| record.shows(point))
        .map(|point| {
            let said = record.fit.as_ref().and_then(|fit| fit.of(&point.feature));
            FitRow {
                feature: point.feature.clone(),
                kind: point.kind,
                size: point.size.clone(),
                drawn_mm: point.basis.drawn_mm,
                sized: point.basis.from_table,
                fit: said.map(|f| f.fit),
                measured_mm: said.and_then(|f| f.measured_mm),
            }
        })
        .collect()
}

/// What `record` says of features it no longer shows.
fn past(record: &PrintRecord, points: &[FitPoint]) -> Vec<PastFit> {
    let shown = |feature: &str| {
        points
            .iter()
            .any(|p| p.feature == feature && record.shows(p))
    };
    record
        .fit
        .iter()
        .flat_map(|fit| &fit.features)
        .filter(|f| !shown(&f.feature))
        .map(|f| PastFit {
            feature: f.feature.clone(),
            fit: f.fit,
            measured_mm: f.measured_mm,
        })
        .collect()
}

/// The features `propose_fit_correction` would correct: those that do not
/// fit, by the prints on the part's own printer and material.
fn off(model: &ProjectState, part: &str, points: &[FitPoint]) -> Vec<String> {
    let Some((_, Ok(target))) = acw_tools::target::made_for(model, part) else {
        return Vec::new();
    };
    let material = target.material.fit_key();
    prints::told(model, part, points, &target.printer.id, material)
        .into_iter()
        .filter(|told| told.fit.fit != Verdict::Fits)
        .map(|told| told.point.feature.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use acw_core::rebuild::part_version;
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
        let views = of_part(&state, "plate", &state.params().evaluate()).prints;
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
        assert!(
            of_part(&state, "lid", &state.params().evaluate())
                .prints
                .is_empty()
        );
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
        let views = of_part(&state, "plate", &state.params().evaluate()).prints;
        assert!(views[0].outdated);
    }
}

//! Each part's print records as the window shows them (F-903). Whether a
//! record is outdated is derived here, from the part's version now, and
//! never stored (AD-14). What it was printed with comes from the record's
//! own pinned values: the target may have left `targets.lock` since.
//!
//! Each record also lists the holes, seats and joints it still shows, with
//! what the user said of them (F-904). A test piece lists those it was cut
//! round (F-513). A failed print says what went wrong, and the next one names
//! the failed one it answers (F-907).

use std::collections::BTreeSet;

use acw_core::fits::FitPoint;
use acw_core::prints::{self, Cause, PrintRecord, PrintResult, Verdict};
use acw_core::rebuild::part_build;
use acw_core::{Evaluation, ProjectState};
use acw_print::Target;
use acw_tools::fit_feedback;
use acw_tools::tools::export::VERSION_DIGITS;
use serde::Serialize;

use crate::target::TargetView;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PrintView {
    pub id: u64,
    /// What the part was called when it was printed (D-03).
    pub name: String,
    /// The part version it was printed from, by its first digits, as the
    /// names of exported files show it.
    pub version: String,
    /// When the user recorded it, in UTC as the core stamped it.
    pub at: String,
    pub result: PrintResult,
    /// The holes, seats and joints of the part that were on the test piece
    /// it was (F-513). `None` for a print of the part.
    pub test_piece: Option<Vec<String>>,
    /// How many pieces of the part it was, where the user said so (F-511).
    pub pieces: Option<u32>,
    pub note: Option<String>,
    /// The target's name in `targets.lock` when it was recorded.
    pub target: String,
    /// What it was printed with, or `None` when the record's values do not
    /// read as a target.
    pub printed_with: Option<TargetView>,
    /// The part has changed since: its version now is another one, or it
    /// has none, because its features do not resolve. A test piece is
    /// outdated once nothing it shows is drawn at that size any more.
    pub outdated: bool,
    /// The edit that took the part away from the printed version, by the
    /// name the undo history gives it, for the reprint list (F-905). `None`
    /// for a current record, and for one no edit is known of.
    pub outdated_by: Option<String>,
    /// The user is asked to report on this print (F-904). Of the prints of
    /// the part, it is at most one: one of the part's version now before any
    /// other, then the newest that still shows a hole, a seat or a joint. Of
    /// the test pieces, it is the newest one of each hole or joint.
    pub asks: bool,
    /// It was made on another printer or in another material than the part
    /// is made for now. Its fits are not the part's, so the user cannot
    /// report on it.
    pub other_target: bool,
    /// The holes, seats and joints the print shows as the part is drawn
    /// now, in the part's order (F-904). Empty for a failed print.
    pub fits: Vec<FitRow>,
    /// What the user reported on features that have changed since.
    pub past: Vec<PastFit>,
    /// The part has no hole by kind and no joint, so the user can say that
    /// it fits as a whole.
    pub whole: bool,
    /// The part is Fit confirmed by this print (F-900).
    pub confirmed: bool,
    /// What went wrong, where the user said so (F-907).
    pub failure: Option<FailureView>,
    /// The failed print of the part it was the next try after.
    pub answers: Option<Answered>,
}

/// What went wrong with a print, as the user said it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FailureView {
    pub cause: Cause,
    pub photo: Option<PhotoView>,
}

/// The user's photo of a print.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PhotoView {
    /// Its file in the project, which the window gets as an image.
    pub file: String,
    /// The project's folder lacks it, as after a clone: git leaves photos
    /// out.
    pub missing: bool,
}

impl PhotoView {
    pub(crate) fn of(record: &PrintRecord, missing: &BTreeSet<String>) -> Option<Self> {
        let file = record.failure.as_ref()?.photo.clone()?;
        let missing = missing.contains(&file);
        Some(Self { file, missing })
    }
}

/// A failed print that a later one answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Answered {
    pub id: u64,
    pub at: String,
    /// `None` where the user did not say what went wrong.
    pub cause: Option<Cause>,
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
    /// Whether a measured size says how it fits; a lap's or a scarf's
    /// socket has one wall only.
    pub measurable: bool,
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
/// with records is resolved once. `missing` names the files the project's
/// folder lacks.
pub fn of_part(
    model: &ProjectState,
    part: &str,
    values: &Evaluation,
    missing: &BTreeSet<String>,
) -> PartPrints {
    let mut records = model.prints_of(part).peekable();
    if records.peek().is_none() {
        return PartPrints::default();
    }
    let build = part_build(model, part, values).ok().flatten();
    let current = build.as_ref().map(|b| b.version());
    let points = build.as_ref().map_or(&[][..], |b| &b.points);
    let mut views: Vec<PrintView> = records
        .map(|(id, record)| {
            let fits = rows(record, current, points);
            let outdated = if record.test_piece {
                fits.is_empty()
            } else {
                record.is_outdated(current)
            };
            PrintView {
                asks: false,
                other_target: !fit_feedback::on_target(model, record),
                past: past(record, current, points),
                whole: current.is_some_and(|version| record.is_of(version))
                    && !points.iter().any(|p| p.basis.from_table),
                confirmed: !outdated && fit_feedback::fit_confirmed(model, record, points),
                fits,
                id,
                name: record.called(),
                version: record.version.chars().take(VERSION_DIGITS).collect(),
                at: record.at.clone(),
                result: record.result,
                test_piece: record
                    .test_piece
                    .then(|| record.drawn_mm.keys().cloned().collect()),
                pieces: record.pieces,
                note: record.note.clone(),
                target: record.target.clone(),
                printed_with: Target::read(&record.target, &record.pinned)
                    .ok()
                    .map(|target| TargetView::of(&target)),
                outdated,
                outdated_by: record
                    .outdated_by
                    .clone()
                    .filter(|edit| !edit.is_empty() && outdated),
                failure: record.failure.as_ref().map(|failure| FailureView {
                    cause: failure.cause,
                    photo: PhotoView::of(record, missing),
                }),
                answers: record.answers.and_then(|answered| {
                    let before = model.print(answered)?;
                    Some(Answered {
                        id: answered,
                        at: before.at.clone(),
                        cause: before.failure.as_ref().map(|failure| failure.cause),
                    })
                }),
            }
        })
        .collect();
    ask(&mut views);
    views.reverse();
    PartPrints {
        prints: views,
        off: off(model, part, current, points),
    }
}

/// Marks the `views`, oldest first, that the user is asked to report on.
fn ask(views: &mut [PrintView]) {
    let asked = views
        .iter_mut()
        .filter(|v| v.test_piece.is_none() && !v.other_target && (v.whole || !v.fits.is_empty()))
        .max_by_key(|v| (!v.outdated, v.id));
    if let Some(view) = asked {
        view.asks = true;
    }
    // A test piece shows one hole or joint, and another one shows another.
    let mut tried: Vec<String> = Vec::new();
    for view in views.iter_mut().rev() {
        if view.test_piece.is_none() || view.other_target {
            continue;
        }
        view.asks = view.fits.iter().any(|fit| !tried.contains(&fit.feature));
        tried.extend(view.fits.iter().map(|fit| fit.feature.clone()));
    }
}

/// Whether `record` shows `point` of the part's version `current`. A part
/// that does not resolve has no version and no points.
fn shows(record: &PrintRecord, current: Option<&str>, point: &FitPoint) -> bool {
    current.is_some_and(|version| record.shows(point, version))
}

/// The holes, seats and joints among `points` that `record` shows.
fn rows(record: &PrintRecord, current: Option<&str>, points: &[FitPoint]) -> Vec<FitRow> {
    points
        .iter()
        .filter(|point| shows(record, current, point))
        .map(|point| {
            let said = record.fit.as_ref().and_then(|fit| fit.of(&point.feature));
            FitRow {
                feature: point.feature.clone(),
                kind: point.kind,
                size: point.size.clone(),
                drawn_mm: point.basis.drawn_mm,
                measurable: point.basis.two_walls,
                sized: point.basis.from_table,
                fit: said.map(|f| f.fit),
                measured_mm: said.and_then(|f| f.measured_mm),
            }
        })
        .collect()
}

/// What `record` says of features it no longer shows.
fn past(record: &PrintRecord, current: Option<&str>, points: &[FitPoint]) -> Vec<PastFit> {
    let shown = |feature: &str| {
        points
            .iter()
            .any(|p| p.feature == feature && shows(record, current, p))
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
fn off(
    model: &ProjectState,
    part: &str,
    current: Option<&str>,
    points: &[FitPoint],
) -> Vec<String> {
    let made_for = acw_tools::target::made_for(model, part);
    let (Some(current), Some((_, Ok(target)))) = (current, made_for) else {
        return Vec::new();
    };
    let material = target.material.fit_key();
    prints::told(model, part, current, points, &target.printer.id, material)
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
            name: None,
            version: version.into(),
            target: PLA.into(),
            pinned,
            result,
            note: None,
            at: "2026-12-22T10:00:00Z".into(),
            pieces: None,
            drawn_mm: BTreeMap::new(),
            fit: None,
            outdated_by: None,
            test_piece: false,
            failure: None,
            answers: None,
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
        let views = of_part(
            &state,
            "plate",
            &state.params().evaluate(),
            &BTreeSet::new(),
        )
        .prints;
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
            of_part(&state, "lid", &state.params().evaluate(), &BTreeSet::new())
                .prints
                .is_empty()
        );
    }

    /// F-904: after an undo back to the version of an older print, that
    /// print is the one that shows how the part fits.
    #[test]
    fn a_print_of_the_version_now_asks_before_a_newer_one() {
        let mut state = plate("4 mm");
        let values = state.params().evaluate();
        let now = part_version(&state, "plate", &values).unwrap().unwrap();
        let old = "0".repeat(64);
        let mut petg = pinned();
        petg["fit_table"]["material"] = json!("petg");
        state
            .apply(
                &ChangeSet::default()
                    .set_target(PLA, pinned())
                    .set_default_target(Some(PLA))
                    .add_print(1, record(&now, PrintResult::Ok, pinned()))
                    .add_print(2, record(&old, PrintResult::Ok, pinned()))
                    .add_print(3, record(&now, PrintResult::Ok, petg))
                    .add_print(4, record(&now, PrintResult::Failed, pinned())),
            )
            .unwrap();
        let views = of_part(
            &state,
            "plate",
            &state.params().evaluate(),
            &BTreeSet::new(),
        )
        .prints;
        let asks: Vec<u64> = views.iter().filter(|v| v.asks).map(|v| v.id).collect();
        assert_eq!(asks, [1]);
        let other: Vec<u64> = views
            .iter()
            .filter(|v| v.other_target)
            .map(|v| v.id)
            .collect();
        assert_eq!(other, [3]);
    }

    /// F-513: each hole or joint has its newest test piece to report on,
    /// beside the print of the part.
    #[test]
    fn the_newest_test_piece_of_each_hole_asks() {
        let mut state = plate("4 mm");
        let old = "0".repeat(64);
        state
            .apply(&ChangeSet::default().add_print(1, record(&old, PrintResult::Ok, pinned())))
            .unwrap();
        let view = of_part(
            &state,
            "plate",
            &state.params().evaluate(),
            &BTreeSet::new(),
        )
        .prints[0]
            .clone();
        let shows = |id: u64, test_piece: bool, features: &[&str]| PrintView {
            id,
            test_piece: test_piece.then(Vec::new),
            other_target: false,
            fits: features
                .iter()
                .map(|feature| FitRow {
                    feature: (*feature).into(),
                    kind: "bearing_seat",
                    size: None,
                    drawn_mm: 22.0,
                    measurable: true,
                    sized: true,
                    fit: None,
                    measured_mm: None,
                })
                .collect(),
            ..view.clone()
        };
        let mut views = [
            shows(1, true, &["seat"]),
            shows(2, true, &["hinge"]),
            shows(3, false, &["seat", "hinge"]),
            shows(4, true, &["seat"]),
            // The seat was corrected after it, so it shows nothing any more.
            shows(5, true, &[]),
            PrintView {
                other_target: true,
                ..shows(6, true, &["hinge"])
            },
        ];
        ask(&mut views);
        let asks: Vec<u64> = views.iter().filter(|v| v.asks).map(|v| v.id).collect();
        assert_eq!(asks, [2, 3, 4]);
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
        let views = of_part(
            &state,
            "plate",
            &state.params().evaluate(),
            &BTreeSet::new(),
        )
        .prints;
        assert!(views[0].outdated);
    }
}

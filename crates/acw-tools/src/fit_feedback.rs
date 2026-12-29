//! Fit feedback (F-904; Appendix A, 2.20): `report_fit@1` keeps what the
//! user says of a print on its record, and `propose_fit_correction@1`
//! turns that into a correction.
//!
//! A correction goes to one of two places. A change to the part writes the
//! corrected fit value into each feature that does not fit
//! ([`acw_core::graph::FitCorrection`]): it is a change set like any edit,
//! and the tool stages it. A change to the fit table is for every part of
//! that printer and material. The table is the user's, in the library, so
//! no tool writes it: the tool says what would change, and the window saves
//! the corrected table on the user's click and moves the project to it with
//! `apply_calibration@1`. [`correction`] works out both, for the tool and
//! for the window alike.
//!
//! Every number comes from the rules engine ([`acw_rules::feedback`]); the
//! call takes none, so no model can pick one (AD-04).

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::sync::Arc;

use acw_core::fits::FitPoint;
use acw_core::pieces;
use acw_core::prints::{self, FitReport, PrintRecord, Told};
use acw_core::rebuild::{Build, part_build};
use acw_core::{ChangeSet, Intent, ProjectState};
use acw_print::{Catalog, Target};
use acw_rules::feedback::{Reported, TableCorrection, Verdict, correct_table};
use acw_rules::fit::{self, FitTable};
use serde_json::{Map, Value};

use crate::add::fit_warning;
use crate::calibration::{Repinned, repin};
use crate::core_executor::author;
use crate::edit::{edit_record, plain_name, position};
use crate::envelope::{Outcome, Warning};
use crate::error::ToolError;
use crate::policy::Context;
use crate::target::{imported_printer, in_use, made_for, pinned};
use crate::tools::export::VERSION_DIGITS;
use crate::tools::propose_fit_correction::{
    CorrectionMeasure, CorrectionPlace, FeatureCorrection, FitTableCorrection, LeftOut,
    ProposeFitCorrectionInput, ValueCorrection,
};
use crate::tools::report_fit::{FeatureFit, FitReportMeasure, ReportFitInput};
use crate::types::Id;

/// Whether `record` was made on the printer and in the material its part
/// is made for now. Another pair has other fits (F-501), so the print then
/// says nothing of the part's: a default table of PETG may draw a hole at
/// the very size of PLA's.
pub fn on_target(model: &ProjectState, record: &PrintRecord) -> bool {
    match made_for(model, &record.part) {
        Some((_, Ok(target))) => record.is_made_with(&target.printer.id, target.material.fit_key()),
        _ => false,
    }
}

/// Whether `record`, a print of its part's version now with the fits
/// `points`, makes the part Fit confirmed (F-900).
pub fn fit_confirmed(model: &ProjectState, record: &PrintRecord, points: &[FitPoint]) -> bool {
    prints::fit_confirmed(record, points) && on_target(model, record)
}

/// The rebuild request of `part` as `model` has it now, with its holes,
/// seats and joints.
fn built(model: &ProjectState, part: &str) -> Result<Arc<Build>, ToolError> {
    let invalid = |message: String| ToolError::invalid("part", message).in_part(part);
    match part_build(model, part, &model.params().evaluate()) {
        Ok(Some(build)) => Ok(build),
        Ok(None) => Err(ToolError::invalid(
            "part",
            format!("there is no part {part:?}"),
        )),
        Err(err) => Err(invalid(format!(
            "the part's features do not resolve, so it has no fits to report on: {err}"
        ))),
    }
}

/// `report_fit@1` on `model`, the committed model the user sees.
pub fn report_fit(input: &ReportFitInput, model: &ProjectState) -> Result<Outcome, ToolError> {
    let id = input.record;
    let refuse = |message: String| ToolError::invalid("record", message);
    let record = model
        .print(id)
        .ok_or_else(|| refuse(format!("prints.jsonl holds no print {id}")))?;
    let part = record.part.as_str();
    if record.result == prints::PrintResult::Failed {
        return Err(refuse(format!(
            "print {id} of {part:?} failed, so there is nothing to try a fit on"
        )));
    }
    if !on_target(model, record) {
        return Err(refuse(format!(
            "print {id} was made on another printer or in another material than part {part:?} is \
             made for now, so it does not show how the part fits: print it again"
        )));
    }
    let build = built(model, part).map_err(|mut err| {
        err.field = Some("record".into());
        err
    })?;
    let now = build.version();
    let shown: Vec<FitPoint> = build
        .points
        .iter()
        .filter(|point| record.shows(point, now))
        .cloned()
        .collect();

    let before = record.fit.as_ref();
    if input.fits.is_empty() {
        if record.test_piece {
            return Err(ToolError::invalid(
                "fits",
                format!(
                    "print {id} is a test piece of part {part:?}, so it does not show how the \
                     whole part fits: name what fits, or does not"
                ),
            ));
        }
        // The whole part's word: only where no feature could give it.
        if record.is_outdated(Some(now)) {
            return Err(refuse(format!(
                "part {part:?} has changed since print {id}, so the print does not show how it \
                 fits now"
            )));
        }
        if let Some(open) = shown.iter().find(|p| p.basis.from_table) {
            return Err(ToolError::invalid(
                "fits",
                format!(
                    "part {part:?} has holes, seats or joints to report on, such as {}",
                    open.feature
                ),
            ));
        }
        let off = before.and_then(|fit| fit.features.iter().find(|f| f.fit != Verdict::Fits));
        if let Some(off) = off {
            let how = match off.fit {
                Verdict::TooLoose => "too loose",
                _ => "too tight",
            };
            return Err(ToolError::invalid(
                "fits",
                format!(
                    "{} was reported {how}, so part {part:?} does not fit as a whole: correct \
                     it, or report that it fits",
                    off.feature
                ),
            ));
        }
    }
    let mut report = FitReport {
        features: before.map(|fit| fit.features.clone()).unwrap_or_default(),
        // The command path stamps the time; a tool has no clock (NF-09).
        at: String::new(),
    };
    for (i, fit) in input.fits.iter().enumerate() {
        let feature = fit.feature.as_str();
        let at = |key: &str| format!("fits[{i}].{key}");
        let Some(point) = shown.iter().find(|p| p.feature == feature) else {
            return Err(ToolError::invalid(
                at("feature"),
                not_shown(&build.points, record, feature, id),
            )
            .in_part(part)
            .at_feature(feature));
        };
        if let Some(mm) = fit.measured_mm {
            point.basis.lost_mm(mm).map_err(|e| {
                ToolError::invalid(at("measured_mm"), e.to_string())
                    .in_part(part)
                    .at_feature(feature)
            })?;
        }
        let said = prints::FeatureFit {
            feature: feature.to_string(),
            fit: fit.fit.into(),
            measured_mm: fit.measured_mm,
        };
        match report.features.iter_mut().find(|f| f.feature == feature) {
            Some(kept) => *kept = said,
            None => report.features.push(said),
        }
    }
    // The part's order, whatever order the user clicked in. What the part
    // no longer has comes last, as it was.
    report.features.sort_by_key(|f| {
        build
            .points
            .iter()
            .position(|p| p.feature == f.feature)
            .unwrap_or(usize::MAX)
    });

    let mut reported = record.clone();
    let fits = report
        .features
        .iter()
        .map(|f| {
            Ok(FeatureFit {
                feature: Id::try_from(f.feature.as_str())
                    .map_err(|e| ToolError::denied(format!("the report cannot be read: {e}")))?,
                fit: f.fit.into(),
                measured_mm: f.measured_mm,
            })
        })
        .collect::<Result<Vec<_>, ToolError>>()?;
    let not_reported = report.missing(&shown).into_iter().map(str::to_string);
    let mut version = record.version.clone();
    version.truncate(VERSION_DIGITS);
    let mut measure = FitReportMeasure {
        record: id,
        part: part.to_string(),
        version,
        fits,
        not_reported: not_reported.collect(),
        confirmed: false,
    };
    reported.fit = Some(report);
    measure.confirmed =
        !record.is_outdated(Some(now)) && fit_confirmed(model, &reported, &build.points);
    let mut outcome = Outcome::measured(&measure);
    let change = ChangeSet::default().add_print(id, reported);
    outcome.change = serde_json::to_value(&change).ok();
    outcome.affected = vec![part.to_string()];
    Ok(outcome)
}

/// Why the user cannot report on `feature` of print `id`.
fn not_shown(points: &[FitPoint], record: &PrintRecord, feature: &str, id: u64) -> String {
    let part = &record.part;
    match points.iter().find(|p| p.feature == feature) {
        Some(_) if record.test_piece && !record.drawn_mm.contains_key(feature) => format!(
            "print {id} is a test piece of {}, and {feature} is not on it",
            record
                .drawn_mm
                .keys()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Some(_) if !record.drawn_mm.contains_key(feature) => format!(
            "print {id} is of another version of the part and holds no size for {feature}: \
             report on a print of the part as it is now"
        ),
        Some(point) => format!(
            "{feature} is drawn {} mm wide now, and not when print {id} was made: report on a \
             print of the part as it is now",
            point.basis.drawn_mm
        ),
        None => {
            let names: Vec<&str> = points.iter().map(|p| p.feature.as_str()).collect();
            let has = if names.is_empty() {
                "none".to_string()
            } else {
                names.join(", ")
            };
            format!(
                "part {part:?} has no hole, seat or joint {feature:?} to report on; it has {has}"
            )
        }
    }
}

/// A correction worked out from the user's reports on one part.
#[derive(Debug, Clone)]
pub struct Correction {
    /// The target the part is made for: the correction holds for its
    /// printer and material alone.
    pub target: Target,
    /// Each feature that does not fit, corrected for this part alone.
    pub this_part: Vec<FeatureCorrection>,
    /// The change that makes it.
    pub change: ChangeSet,
    /// The same correction in the fit table, or why the table cannot take
    /// it.
    pub table: Result<TableChange, String>,
}

/// A corrected fit table, and what it does to the project.
#[derive(Debug, Clone)]
pub struct TableChange {
    pub correction: TableCorrection,
    /// The targets that pin the table it corrects, by their names in
    /// `targets.lock`: those something is made for.
    pub targets: Vec<String>,
    /// The project with the corrected table pinned on them.
    pub repinned: Repinned,
}

/// Work out the correction of `part` from what the user reported on its
/// prints (F-904), with the user's fit tables in `catalog`. `actor` writes
/// the reasons of the change to the part (F-207).
pub fn correction(
    model: &ProjectState,
    part: &str,
    catalog: &Catalog,
    ctx: &Context,
) -> Result<Correction, ToolError> {
    let refuse = |message: String| ToolError::invalid("part", message).in_part(part);
    let build = built(model, part)?;
    let target = match made_for(model, part) {
        Some((_, Ok(target))) => target,
        Some((name, Err(err))) => {
            return Err(refuse(format!(
                "its target {name:?} cannot be used ({err}); set the target again first (F-800)"
            )));
        }
        None => {
            return Err(refuse(
                "the part is made for no printer and material yet; set a target first (F-800)"
                    .into(),
            ));
        }
    };
    let told = prints::told(
        model,
        part,
        build.version(),
        &build.points,
        &target.printer.id,
        target.material.fit_key(),
    );
    let off: Vec<&Told<'_>> = told.iter().filter(|t| t.fit.fit != Verdict::Fits).collect();
    if off.is_empty() {
        return Err(refuse(
            "no print of the part on its printer and material was reported too tight or too \
             loose at a hole, a seat or a joint as it is drawn now; the user reports it in the \
             part's print records"
                .into(),
        ));
    }

    // A part that follows another one has its features from there, so the
    // correction goes where the feature is, and both prints get it.
    let mut graphs: BTreeMap<&str, Value> = BTreeMap::new();
    let mut change = ChangeSet::default();
    let mut corrected = Vec::new();
    for told in &off {
        let basis = &told.point.basis;
        let feature = told.point.feature.as_str();
        let next = basis
            .corrected(told.fit.fit, told.fit.measured_mm)
            .map_err(|e| refuse(e.to_string()).at_feature(feature))?;
        let Some(per_side) = next else {
            continue;
        };
        let owner = pieces::owner(model, part, feature);
        let graph = match graphs.entry(owner) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(new) => new.insert(
                (model.part(owner).cloned())
                    .ok_or_else(|| refuse(format!("there is no part {owner:?}")))?,
            ),
        };
        write_correction(graph, told.point, &target, per_side)
            .ok_or_else(|| refuse(format!("part {part:?} has no feature {feature:?}")))?;
        change = change.add_intent(
            &edit_record(model, owner, feature),
            Intent {
                part: Some(owner.to_string()),
                feature: Some(feature.to_string()),
                text: reason(told, per_side),
                author: author(ctx.actor),
                at: String::new(),
            },
        );
        corrected.push((told, per_side));
    }
    for (owner, graph) in graphs {
        change = change.set_part(owner, graph);
    }
    let mut after = model.clone();
    after.apply(&change).map_err(|e| refuse(e.to_string()))?;
    let drawn = built(&after, part)?;
    let this_part = corrected
        .into_iter()
        .map(|(told, per_side)| {
            let point = told.point;
            let now = drawn.points.iter().find(|p| p.feature == point.feature);
            FeatureCorrection {
                feature: point.feature.clone(),
                fit: told.fit.fit.into(),
                measured_mm: told.fit.measured_mm,
                record: told.record,
                value: point.basis.value.name().to_string(),
                was_per_side_mm: point.basis.per_side_mm,
                now_per_side_mm: per_side,
                was_mm: point.basis.drawn_mm,
                now_mm: now.map_or(point.basis.drawn_mm, |p| p.basis.drawn_mm),
            }
        })
        .collect();
    let reports: Vec<Reported> = told
        .iter()
        .map(|t| Reported {
            feature: t.point.feature.clone(),
            basis: t.point.basis,
            verdict: t.fit.fit,
            measured_mm: t.fit.measured_mm,
            own: t.point.own,
        })
        .collect();
    let table = table_change(model, &target, &reports, catalog);
    Ok(Correction {
        target,
        this_part,
        change,
        table,
    })
}

/// Write the correction into the feature of `point` in a part's graph, in
/// place of an earlier one. It keeps the size the feature has now: the user
/// measured no other.
fn write_correction(
    graph: &mut Value,
    point: &FitPoint,
    target: &Target,
    per_side_mm: f64,
) -> Option<()> {
    let features = graph.get_mut("features")?.as_array_mut()?;
    let at = position(features, &point.feature)?;
    let mut correction = serde_json::json!({
        "printer": target.printer.id,
        "material": target.material.fit_key(),
        "value": point.basis.value.name(),
        "per_side": format!("{per_side_mm} mm"),
    });
    if let Some(size) = point.design_mm {
        correction[AT_SIZE] = format!("{size} mm").into();
    }
    features[at]
        .as_object_mut()?
        .insert(FIT_CORRECTION.into(), correction);
    Some(())
}

/// The field of a graph's feature that holds its own correction. Only
/// this module writes it.
pub(crate) const FIT_CORRECTION: &str = "fit_correction";

/// The correction's field for the size it was made at.
const AT_SIZE: &str = "at_size";

/// The fields that say what a hole, a seat or a joint fits. A joint's
/// layout, such as a slot's depth, may change under a correction.
const FIT_DECIDED_BY: [&str; 4] = ["kind", "shape", "end", "fit"];

/// The fields that say how large it is.
const FIT_SIZED_BY: [&str; 2] = ["size", "diameter"];

/// Whether `feature` holds a correction that does not say at which size it
/// was made, as those from before the field: it would go along to any
/// other size.
fn holds_at_any_size(feature: &Value) -> bool {
    feature
        .get(FIT_CORRECTION)
        .is_some_and(|c| c.get(AT_SIZE).is_none())
}

/// Whether the number at `path` of an add tool's input, such as
/// `diameter_mm`, must stay a number of its own under the correction of
/// `feature`, which a slider would take to a size that no print showed.
pub(crate) fn keeps_number(feature: &Value, path: &str) -> bool {
    holds_at_any_size(feature) && FIT_SIZED_BY.contains(&plain_name(path))
}

/// Takes the correction out of `after`, which an edit made of `before`,
/// when the edit gave the feature another fit: another kind, end or fit
/// class is sized from the table again. A feature of another size keeps it:
/// the correction waits for the size it was made at. One that does not know
/// that size goes.
pub(crate) fn keep_correction(before: &Value, after: &mut Map<String, Value>) {
    let changed = |keys: &[&str]| keys.iter().any(|key| before.get(*key) != after.get(*key));
    let another_fit =
        changed(&FIT_DECIDED_BY) || bore_fit(before.get("bore")) != bore_fit(after.get("bore"));
    if another_fit || (holds_at_any_size(before) && changed(&FIT_SIZED_BY)) {
        after.remove(FIT_CORRECTION);
    }
}

/// How a gear sits on its shaft, which stands with its bore: `sliding`
/// where the bore names no fit.
fn bore_fit(bore: Option<&Value>) -> Option<&str> {
    let bore = bore.filter(|bore| !bore.is_null())?;
    Some(bore.get("fit").and_then(Value::as_str).unwrap_or("sliding"))
}

/// The holes, seats and joints of `part` whose correction waits: it was
/// made at another size than the feature has now, so the feature takes the
/// fit table's value again (F-904). One that a print of the size it has now
/// was reported on is left out: the user knows how that one fits.
pub fn waiting(model: &ProjectState, part: &str) -> Vec<FitPoint> {
    let all = all_waiting(model, part).into_iter();
    all.filter(|waits| waits.said.is_none())
        .map(|waits| waits.point)
        .collect()
}

/// A feature whose correction waits.
struct Waits {
    point: FitPoint,
    /// The print that shows it at the size it has now, and what the user
    /// reported of it there.
    said: Option<(u64, Verdict)>,
}

/// Each feature of `part` whose correction waits, in the part's order.
fn all_waiting(model: &ProjectState, part: &str) -> Vec<Waits> {
    if !has_correction(model, part) {
        return Vec::new();
    }
    let (Ok(build), Some((_, Ok(target)))) = (built(model, part), made_for(model, part)) else {
        return Vec::new();
    };
    let (printer, material) = (&target.printer.id, target.material.fit_key());
    let said: BTreeMap<String, (u64, Verdict)> = prints::told(
        model,
        part,
        build.version(),
        &build.points,
        printer,
        material,
    )
    .into_iter()
    .map(|told| (told.point.feature.clone(), (told.record, told.fit.fit)))
    .collect();
    build
        .points
        .iter()
        .filter(|point| point.waits_for_mm.is_some())
        .map(|point| Waits {
            said: said.get(&point.feature).copied(),
            point: point.clone(),
        })
        .collect()
}

/// Whether a feature of `part` holds a correction, so the part needs no
/// look at its fits when none does.
fn has_correction(model: &ProjectState, part: &str) -> bool {
    let features = model.part(part).and_then(|graph| graph.get("features"));
    let mut features = features.and_then(Value::as_array).into_iter().flatten();
    features.any(|feature| feature.get(FIT_CORRECTION).is_some())
}

/// `CORRECTION_WAITS` for each feature of `part` whose correction held in
/// `before` and waits in `after`, since the feature has another size now
/// (F-904). The change goes through: the feature is as good as one without a
/// correction, and the warning says what a print of the size showed, if any.
pub(crate) fn waits_now(before: &ProjectState, after: &ProjectState, part: &str) -> Vec<Warning> {
    let waiting = all_waiting(after, part);
    if waiting.is_empty() {
        return Vec::new();
    }
    let was = built(before, part).ok();
    let was = was.iter().flat_map(|build| &build.points);
    let held = |feature: &str| was.clone().any(|p| p.feature == feature && p.own);
    waiting
        .iter()
        .filter(|waits| held(&waits.point.feature))
        .filter_map(|Waits { point, said }| {
            let (made_at, size) = (point.waits_for_mm?, point.design_mm?);
            let takes = if point.basis.from_table {
                "takes its number from the fit table again"
            } else {
                "is drawn as designed again"
            };
            let known = said.map_or_else(
                || "print it to see how it fits".to_string(),
                |(record, fit)| format!("print {record} showed that {} there", words(fit)),
            );
            let message = format!(
                "the correction of {} is from a print of {made_at} mm and does not hold at \
                 {size} mm, so it {takes}; {known} (F-904)",
                point.feature
            );
            Some(
                Warning::new("CORRECTION_WAITS")
                    .in_part(part)
                    .at_feature(&point.feature)
                    .saying(message),
            )
        })
        .collect()
}

/// What the user reported of a feature.
fn words(fit: Verdict) -> &'static str {
    match fit {
        Verdict::Fits => "it fits",
        Verdict::TooTight => "it is too tight",
        Verdict::TooLoose => "it is too loose",
    }
}

/// Why a feature is corrected, for its intent record (F-207).
fn reason(told: &Told<'_>, per_side_mm: f64) -> String {
    let basis = &told.point.basis;
    let said = words(told.fit.fit);
    let measured = told.fit.measured_mm.map_or_else(String::new, |mm| {
        format!(", measured {mm} mm where {} mm is drawn", basis.drawn_mm)
    });
    format!(
        "Print {} showed that {said}{measured}: {} {per_side_mm} mm per side here, not {} mm",
        told.record,
        basis.value.words(),
        basis.per_side_mm
    )
}

/// The same correction in the fit table `target` pins, for every target in
/// use that pins the same table, or why the table cannot take it.
fn table_change(
    model: &ProjectState,
    target: &Target,
    reports: &[Reported],
    catalog: &Catalog,
) -> Result<TableChange, String> {
    let base = &target.fit_table;
    // The corrected table replaces the library's for the pair, so a newer
    // one there would be lost.
    if catalog
        .calibration_for(target)
        .is_some_and(|kept| kept != base)
    {
        let what = "the library holds another fit table for this printer and material";
        let then = if catalog.other_calibration(target).is_some() {
            ": move the project to it first, then print again"
        } else {
            ", which has measured less than the one the project uses: enter the rest of the \
             fit-test coupon first (Settings, Printers and calibration)"
        };
        return Err(format!("{what}{then}"));
    }
    let mut correction = correct_table(base, reports).map_err(|e| e.to_string())?;
    if let Some(default) = fit::default_table(target.printer.fit_key(), target.material.fit_key())
        .map_err(|e| e.to_string())?
    {
        correction.estimate_hole_shrink(&default);
    }
    // An imported printer builds with a built-in one's default table; a
    // table corrected on it is its own (F-500).
    correction.table.printer.clone_from(&target.printer.id);
    let used = in_use(model);
    let targets: Vec<String> = model
        .targets()
        .map(|(name, _)| name)
        .filter(|name| used.contains(*name))
        .filter(|name| {
            pinned(model, name)
                .is_ok_and(|t| t.printer.id == target.printer.id && t.fit_table == *base)
        })
        .map(str::to_string)
        .collect();
    let tables = targets
        .iter()
        .map(|name| (name.as_str(), &correction.table));
    let repinned = repin(model, tables).map_err(|e| e.message.clone())?;
    Ok(TableChange {
        correction,
        targets,
        repinned,
    })
}

/// `propose_fit_correction@1`, with the user's fit tables in `catalog`.
/// The change it proposes is the one to the part. Its result quotes the
/// printer's name, so it quotes outside text for an imported one (NF-12).
pub fn propose_fit_correction(
    input: &ProposeFitCorrectionInput,
    ctx: &Context,
    model: &ProjectState,
    catalog: &Catalog,
) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    let quotes = model
        .target_of(part)
        .is_some_and(|name| imported_printer(model, name));
    let found = match correction(model, part, catalog, ctx) {
        Ok(found) => found,
        Err(err) if quotes => return Err(err.quoting_outside_text()),
        Err(err) => return Err(err),
    };
    let recommended = match &found.table {
        Ok(table) if table.correction.is_recommended() => CorrectionPlace::FitTable,
        _ => CorrectionPlace::ThisPart,
    };
    let (fit_table, no_fit_table) = match &found.table {
        Ok(table) => (Some(table_measure(&found.target.fit_table, table)), None),
        Err(why) => (None, Some(why.clone())),
    };
    // F-501: a captive nut's screw hole still takes a default clearance.
    let corrected: Vec<&str> = found.this_part.iter().map(|c| c.feature.as_str()).collect();
    let warning = corrected
        .first()
        .and_then(|first| fit_warning(model, part, first, &found.change, &corrected));
    let mut outcome = Outcome::measured(&CorrectionMeasure {
        part: part.to_string(),
        made_for: found.target.made_for(),
        this_part: found.this_part,
        fit_table,
        no_fit_table,
        recommended,
    });
    outcome.change = serde_json::to_value(&found.change).ok();
    outcome.affected = vec![part.to_string()];
    outcome.warnings = warning.into_iter().collect();
    outcome.quotes_outside_text = quotes;
    Ok(outcome)
}

fn table_measure(was: &FitTable, change: &TableChange) -> FitTableCorrection {
    let correction = &change.correction;
    FitTableCorrection {
        fit_source: correction.table.fit_source(),
        values: correction
            .values
            .iter()
            .map(|value| ValueCorrection {
                value: value.name().to_string(),
                was_mm: value.mm(was),
                now_mm: value.mm(&correction.table),
            })
            .collect(),
        corrects: correction.corrects.clone(),
        leaves: correction
            .leaves
            .iter()
            .map(|(feature, why)| LeftOut {
                feature: feature.clone(),
                why: why.clone(),
            })
            .collect(),
        targets: change.targets.clone(),
        parts: change.repinned.parts(),
        sizes: change.repinned.sizes(),
    }
}

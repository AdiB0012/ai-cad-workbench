//! `apply_calibration@1`: the project moves to the user's newer fit tables
//! (F-501, AD-13; Appendix A, 2.17).
//!
//! A target pins its fit table, so a calibration saved in the library
//! changes no project by itself. This tool is the explicit step: each
//! target it moves takes the library's calibrated table for its printer
//! and material, and nothing else. The printer profile and the material
//! keep the values they pinned, so an edited material comes along only
//! through `set_target` with `refresh`.
//!
//! The answer lists every number the move changes, from the core's rules
//! alone ([`acw_core::fits::changes`]), and the rebuild gate rebuilds the
//! parts whose numbers changed, as after any edit. The change holds the
//! tables it pinned, so undo, the journal and other machines never ask
//! the library.

use acw_core::fits::{self, FitChange};
use acw_core::{ChangeSet, ProjectState};
use acw_print::Catalog;

use crate::envelope::{Outcome, Warning};
use crate::error::ToolError;
use crate::target::{in_use, pinned};
use crate::tools::apply_calibration::{
    ApplyCalibrationInput, CalibrationMeasure, MovedTarget, SizeMeasure,
};

/// `apply_calibration@1`, with the calibrations of `catalog`.
pub fn apply_calibration(
    input: &ApplyCalibrationInput,
    model: &ProjectState,
    catalog: &Catalog,
) -> Result<Outcome, ToolError> {
    let refuse = |message: String| ToolError::invalid("target", message);
    let used = in_use(model);
    let names: Vec<String> = match &input.target {
        Some(name) if model.target(name).is_none() => {
            return Err(refuse(format!(
                "targets.lock holds no target {name:?}; it holds {}",
                listed(model.targets().map(|(name, _)| name))
            )));
        }
        Some(name) if !used.contains(name) => {
            return Err(refuse(format!(
                "nothing is made for target {name:?}, so it has nothing to move"
            )));
        }
        Some(name) => vec![name.clone()],
        None => model
            .targets()
            .map(|(name, _)| name.to_string())
            .filter(|name| used.contains(name))
            .collect(),
    };

    let mut change = ChangeSet::default();
    let mut targets = Vec::new();
    for name in &names {
        // A target that breaks a rule is never used; set_target mends it.
        let target = match pinned(model, name) {
            Ok(target) => target,
            Err(err) if input.target.is_some() => {
                return Err(refuse(format!("{err}; set_target sets it again")));
            }
            Err(_) => continue,
        };
        let Some(table) = catalog.newer_calibration(&target) else {
            if input.target.is_some() {
                return Err(refuse(nothing_newer(&target.fit_table.fit_source())));
            }
            continue;
        };
        // Only the fit table changes: every other value stays as pinned,
        // byte for byte.
        let mut value = model.target(name).cloned().unwrap_or_default();
        let fields = value
            .as_object_mut()
            .ok_or_else(|| refuse(format!("target {name:?} in targets.lock is not a table")))?;
        let written = serde_json::to_value(table)
            .map_err(|e| ToolError::denied(format!("the fit table cannot be written: {e}")))?;
        fields.insert("fit_table".into(), written);
        change = change.set_target(name, value);
        targets.push(MovedTarget {
            target: name.clone(),
            made_for: target.made_for(),
            was: target.fit_table.fit_source(),
            fit_source: table.fit_source(),
        });
    }
    if targets.is_empty() {
        return Err(refuse(
            "no target of the project has a newer calibration in the library: calibrate its \
             printer and material first (Settings, Printers and calibration)"
                .into(),
        ));
    }

    let mut after = model.clone();
    after
        .apply(&change)
        .map_err(|e| refuse(e.to_string()))?;
    let changes = fits::changes(model, &after);
    // Every part made for a moved target, as set_target lists the parts
    // whose target's values changed.
    let affected = after
        .part_ids()
        .filter(|part| {
            after
                .target_of(part)
                .is_some_and(|name| targets.iter().any(|t| t.target == name))
        })
        .map(str::to_string)
        .collect();
    let mut outcome = Outcome::measured(&CalibrationMeasure {
        parts: changed_parts(&after, &changes),
        sizes: sizes(&changes),
        targets,
    });
    outcome.affected = affected;
    outcome.warnings = still_uncalibrated(&after);
    outcome.change = serde_json::to_value(&change).ok();
    Ok(outcome)
}

/// Why a named target has nothing to move to.
fn nothing_newer(fit_source: &str) -> String {
    if fit_source.starts_with("calibrated:") {
        format!("its fit table ({fit_source}) is the library's calibration already")
    } else {
        format!(
            "the library holds no calibration for its printer and material ({fit_source}): \
             calibrate them first (Settings, Printers and calibration)"
        )
    }
}

/// The parts with a changed number, in the model's order.
fn changed_parts(after: &ProjectState, changes: &[FitChange]) -> Vec<String> {
    after
        .part_ids()
        .filter(|id| changes.iter().any(|c| c.part == *id))
        .map(str::to_string)
        .collect()
}

fn sizes(changes: &[FitChange]) -> Vec<SizeMeasure> {
    changes
        .iter()
        .flat_map(|change| {
            change.sizes().into_iter().map(|size| SizeMeasure {
                part: change.part.clone(),
                feature: change.now.feature.clone(),
                size: size.size.to_string(),
                was_mm: size.was_mm,
                now_mm: size.now_mm,
            })
        })
        .collect()
}

/// `FIT_UNCALIBRATED` for each part that still takes numbers from a
/// default table after the move, at its first such feature (F-501), as
/// every fit-critical tool warns.
fn still_uncalibrated(after: &ProjectState) -> Vec<Warning> {
    fits::uses(after)
        .into_iter()
        .filter_map(|(part, uses)| {
            let fit = uses.into_iter().find(|f| !f.calibrated)?;
            let message = format!(
                "{} takes its numbers from the default table of target {:?}: the library has \
                 no calibration for its printer and material yet (F-501)",
                fit.feature, fit.target
            );
            Some(
                Warning::new("FIT_UNCALIBRATED")
                    .in_part(part)
                    .at_feature(fit.feature)
                    .saying(message),
            )
        })
        .collect()
}

fn listed<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let names: Vec<&str> = names.collect();
    if names.is_empty() {
        "none".into()
    } else {
        names.join(", ")
    }
}

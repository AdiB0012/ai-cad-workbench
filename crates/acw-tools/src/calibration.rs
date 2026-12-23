//! `apply_calibration@1`: the project moves to the user's newer fit tables
//! (F-501, AD-13; Appendix A, 2.19).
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
//!
//! [`repin`] is the step itself, for any fit table: a target takes a
//! table, and the answer says which parts and numbers that changes.

use acw_core::fits::{self, FitChange};
use acw_core::{ChangeSet, ProjectState};
use acw_print::Catalog;
use acw_rules::fit::FitTable;

use crate::envelope::{Outcome, Warning};
use crate::error::ToolError;
use crate::target::{in_use, pinned};
use crate::tools::apply_calibration::{
    ApplyCalibrationInput, CalibrationMeasure, MovedTarget, SizeMeasure,
};

/// What pinning other fit tables does to a project.
#[derive(Debug, Clone)]
pub struct Repinned {
    /// Pins the tables, and changes nothing else.
    pub change: ChangeSet,
    /// The project with the change made.
    pub after: ProjectState,
    /// Each feature whose numbers changed, in the order of `after`.
    pub changes: Vec<FitChange>,
}

impl Repinned {
    /// The parts whose numbers changed, in the model's order: they rebuild
    /// with other numbers.
    pub fn parts(&self) -> Vec<String> {
        self.after
            .part_ids()
            .filter(|id| self.changes.iter().any(|c| c.part == *id))
            .map(str::to_string)
            .collect()
    }

    /// Each number that changed, as a tool's answer lists it.
    pub fn sizes(&self) -> Vec<SizeMeasure> {
        self.changes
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
}

/// Pin each fit table on its target, by the target's name in
/// `targets.lock` (AD-13). Only the fit table changes: every other value
/// stays as pinned, byte for byte. The whole is one change set, so one
/// undo step. The library is never asked: the caller picks the tables, a
/// calibration or one corrected from a print (F-501, F-904).
pub fn repin<'t>(
    model: &ProjectState,
    tables: impl IntoIterator<Item = (&'t str, &'t FitTable)>,
) -> Result<Repinned, ToolError> {
    let refuse = |message: String| ToolError::invalid("targets", message);
    let mut change = ChangeSet::default();
    for (name, table) in tables {
        let mut value = model
            .target(name)
            .cloned()
            .ok_or_else(|| refuse(no_target(model, name)))?;
        let fields = value
            .as_object_mut()
            .ok_or_else(|| refuse(format!("target {name:?} in targets.lock is not a table")))?;
        let written = serde_json::to_value(table)
            .map_err(|e| ToolError::denied(format!("the fit table cannot be written: {e}")))?;
        fields.insert("fit_table".into(), written);
        change = change.set_target(name, value);
    }
    let mut after = model.clone();
    after.apply(&change).map_err(|e| refuse(e.to_string()))?;
    let changes = fits::changes(model, &after);
    Ok(Repinned {
        change,
        after,
        changes,
    })
}

/// `apply_calibration@1`, with the calibrations of `catalog`.
pub fn apply_calibration(
    input: &ApplyCalibrationInput,
    model: &ProjectState,
    catalog: &Catalog,
) -> Result<Outcome, ToolError> {
    let refuse = |message: String| ToolError::invalid("targets", message);
    let used = in_use(model);
    let named = input.targets.as_deref().unwrap_or_default();
    for name in named {
        if model.target(name).is_none() {
            return Err(refuse(no_target(model, name)));
        }
        if !used.contains(name) {
            return Err(refuse(format!(
                "nothing is made for target {name:?}, so it has nothing to move"
            )));
        }
    }
    // Without names, every target in use may move.
    let names = model
        .targets()
        .map(|(name, _)| name)
        .filter(|name| used.contains(*name))
        .filter(|name| named.is_empty() || named.iter().any(|n| n == name));

    let mut tables = Vec::new();
    let mut targets = Vec::new();
    for name in names {
        // A target that breaks a rule is never used; set_target mends it.
        let target = match pinned(model, name) {
            Ok(target) => target,
            Err(err) if !named.is_empty() => {
                return Err(refuse(format!("{err}; set_target sets it again")));
            }
            Err(_) => continue,
        };
        let Some(table) = catalog.newer_calibration(&target) else {
            if !named.is_empty() {
                let why = nothing_newer(&target.fit_table.fit_source());
                return Err(refuse(format!(
                    "target {name:?} has nothing to move to: {why}"
                )));
            }
            continue;
        };
        tables.push((name, table));
        targets.push(MovedTarget {
            target: name.to_string(),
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

    let moved = repin(model, tables)?;
    // Every part made for a moved target, as set_target lists the parts
    // whose target's values changed.
    let affected = moved
        .after
        .part_ids()
        .filter(|part| {
            moved
                .after
                .target_of(part)
                .is_some_and(|name| targets.iter().any(|t| t.target == name))
        })
        .map(str::to_string)
        .collect();
    let mut outcome = Outcome::measured(&CalibrationMeasure {
        parts: moved.parts(),
        sizes: moved.sizes(),
        targets,
    });
    outcome.affected = affected;
    outcome.warnings = still_uncalibrated(&moved.after);
    outcome.change = serde_json::to_value(&moved.change).ok();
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

/// Why a name that is not in `targets.lock` moves nothing.
fn no_target(model: &ProjectState, name: &str) -> String {
    format!(
        "targets.lock holds no target {name:?}; it holds {}",
        listed(model.targets().map(|(name, _)| name))
    )
}

fn listed<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let names: Vec<&str> = names.collect();
    if names.is_empty() {
        "none".into()
    } else {
        names.join(", ")
    }
}

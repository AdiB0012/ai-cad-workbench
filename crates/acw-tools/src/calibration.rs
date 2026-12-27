//! `apply_calibration@1`: the project moves to the user's calibrated fit
//! tables (F-501, AD-13; Appendix A, 2.19).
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
//! [`movable`] says which targets have a calibration to move to.

use acw_core::fits::{self, FitChange};
use acw_core::{ChangeSet, ProjectState};
use acw_print::{Catalog, Target};
use acw_rules::fit::FitTable;

use crate::envelope::{Outcome, Warning};
use crate::error::ToolError;
use crate::target::{imported_printer, in_use, pinned, source_of};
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

/// A target that can move to the user's calibration.
#[derive(Debug, Clone)]
pub struct Movable<'c> {
    /// Its name in `targets.lock`.
    pub name: String,
    /// What it pins now.
    pub target: Target,
    /// The calibration of its printer and material in the library, which
    /// is not the table it pins.
    pub table: &'c FitTable,
}

/// Each target something is made for that can move to a calibration of
/// `catalog`, in the order of `targets.lock`. A target that breaks a rule
/// is not one: `set_target` mends it.
pub fn movable<'c>(model: &ProjectState, catalog: &'c Catalog) -> Vec<Movable<'c>> {
    let used = in_use(model);
    model
        .targets()
        .filter(|(name, _)| used.contains(*name))
        .filter_map(|(name, _)| {
            let target = pinned(model, name).ok()?;
            let table = catalog.other_calibration(&target)?;
            Some(Movable {
                name: name.to_string(),
                target,
                table,
            })
        })
        .collect()
}

/// `apply_calibration@1`, with the calibrations of `catalog`. The answer
/// and a refusal can quote the printer's name, so one that speaks of an
/// imported printer quotes outside text (NF-12).
pub fn apply_calibration(
    input: &ApplyCalibrationInput,
    model: &ProjectState,
    catalog: &Catalog,
) -> Result<Outcome, ToolError> {
    let mut moving = movable(model, catalog);
    if let Some(named) = &input.targets {
        if let Some(name) = named.iter().find(|n| moving.iter().all(|m| m.name != **n)) {
            return Err(stays(model, name, catalog));
        }
        moving.retain(|m| named.contains(&m.name));
    }
    if moving.is_empty() {
        return Err(nothing_moves(model));
    }

    let moved = repin(model, moving.iter().map(|m| (m.name.as_str(), m.table)))?;
    // Every part made for a moved target, as set_target lists the parts
    // whose target's values changed.
    let affected = moved
        .after
        .part_ids()
        .filter(|part| {
            let name = moved.after.target_of(part);
            moving.iter().any(|m| name == Some(m.name.as_str()))
        })
        .map(str::to_string)
        .collect();
    let targets = moving
        .iter()
        .map(|m| MovedTarget {
            target: m.name.clone(),
            made_for: m.target.made_for(),
            was: source_of(model, &m.name, &m.target.fit_table),
            fit_source: source_of(&moved.after, &m.name, m.table),
        })
        .collect();
    let mut outcome = Outcome::measured(&CalibrationMeasure {
        parts: moved.parts(),
        sizes: moved.sizes(),
        targets,
    });
    outcome.quotes_outside_text = moving.iter().any(|m| m.target.printer.imported.is_some());
    outcome.affected = affected;
    outcome.warnings = still_uncalibrated(&moved.after, catalog);
    outcome.change = serde_json::to_value(&moved.change).ok();
    Ok(outcome)
}

/// Why the target a call named does not move.
fn stays(model: &ProjectState, name: &str, catalog: &Catalog) -> ToolError {
    let refuse = |message: String| ToolError::invalid("targets", message);
    if model.target(name).is_none() {
        return refuse(no_target(model, name));
    }
    if !in_use(model).contains(name) {
        return refuse(format!(
            "nothing is made for target {name:?}, so it has nothing to move"
        ));
    }
    let err = match pinned(model, name) {
        Err(err) => refuse(format!("{err}; set_target sets it again")),
        Ok(target) => {
            let source = target.fit_table.fit_source();
            let kept = catalog.calibration_for(&target);
            let why = if target.fit_table.is_calibrated() {
                match kept.filter(|kept| **kept != target.fit_table) {
                    Some(_) => format!(
                        "only a fit table that has measured less than the one it pins ({source})"
                    ),
                    None => format!("no other calibration than the one it pins ({source})"),
                }
            } else {
                format!(
                    "no calibration for its printer and material ({source}): calibrate them \
                     first (Settings, Printers and calibration)"
                )
            };
            refuse(format!(
                "target {name:?} has nothing to move to: the library holds {why}"
            ))
        }
    };
    if imported_printer(model, name) {
        err.quoting_outside_text()
    } else {
        err
    }
}

/// Why a call that names no target moves none. It names each target that
/// breaks a rule: a calibration does not help that one.
fn nothing_moves(model: &ProjectState) -> ToolError {
    let used = in_use(model);
    let broken: Vec<String> = used
        .iter()
        .filter(|name| pinned(model, name).is_err())
        .map(|name| format!("{name:?}"))
        .collect();
    let mut message = String::new();
    if broken.len() < used.len() || used.is_empty() {
        message.push_str(
            "the library holds no calibration that the project's targets do not pin already: \
             calibrate their printer and material first (Settings, Printers and calibration)",
        );
    }
    if !broken.is_empty() {
        if !message.is_empty() {
            message.push_str("; ");
        }
        message.push_str(&format!(
            "set_target has to set {} again first: what targets.lock holds breaks a rule",
            broken.join(", ")
        ));
    }
    ToolError::invalid("targets", message)
}

/// `FIT_UNCALIBRATED` for each part that still takes numbers from a
/// default table after the move, or a value the calibration has not
/// measured, at its first such feature (F-501), as every fit-critical tool
/// warns. It says what the part waits for.
fn still_uncalibrated(after: &ProjectState, catalog: &Catalog) -> Vec<Warning> {
    let ready = movable(after, catalog);
    fits::uses(after)
        .into_iter()
        .filter_map(|(part, uses)| {
            let fit = uses.into_iter().find(|f| !f.is_calibrated())?;
            let why = if ready.iter().any(|m| m.name == fit.target) {
                "the library has a calibration for it, but the call did not name it"
            } else if pinned(after, &fit.target).is_err() {
                "it breaks a rule, so set_target has to set it again first"
            } else if fit.on_calibration {
                "trying that piece of the coupon gives it (Settings, Printers and calibration)"
            } else {
                "the library has no calibration for its printer and material yet"
            };
            let message = format!(
                "{} takes its numbers from target {:?}, {}: {why} (F-501)",
                fit.feature,
                fit.target,
                fit.why_open()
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

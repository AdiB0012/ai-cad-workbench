//! Files the user brings into a project (F-700, F-704, F-709, F-103;
//! Appendix A, 2.37): `keep_reference@1` keeps what is known of one,
//! `add_import@1` puts a model into a part, `set_blueprint@1` lays an image
//! on a plane, and `set_scale@1` says how large the project is beside the
//! real thing.
//!
//! - **Only the user runs them** (`never_ai`). A file, its source and its
//!   license are the user's to give, and a model could name any file.
//! - **A file is named by its hash.** The name it had, its source and its
//!   license are text from outside, so no result and no message here holds
//!   them (NF-12).
//! - **What nothing uses any more goes.** The change that takes away the
//!   last import or blueprint of a file, or the last sketch drawn over it, takes
//!   its entry in `references.lock` out too, so one undo brings both back.

use std::collections::BTreeSet;

use acw_core::blueprint::Blueprint;
use acw_core::reference::{Format, ReferenceFile};
use acw_core::{ChangeSet, ProjectState, carried, graph};
use serde_json::Value;

use crate::add::{added, rebuilt};
use crate::envelope::{Outcome, Warning};
use crate::error::ToolError;
use crate::policy::Context;
use crate::tools::add_import::AddImportInput;
use crate::tools::keep_reference::{KeepReferenceInput, ReferenceMeasure};
use crate::tools::set_blueprint::{BlueprintMeasure, Laid, SetBlueprintInput};
use crate::types::BasePlane;

/// A part holds a file that its license does not let the user pass on
/// (F-709).
pub const NOT_TO_SHARE: &str = "REFERENCE_LICENSE";

/// `keep_reference@1`: what is known of a file, in `references.lock`.
pub(crate) fn keep(input: &KeepReferenceInput, model: &ProjectState) -> Result<Outcome, ToolError> {
    let record = ReferenceFile {
        name: input.name.as_str().to_string(),
        bytes: input.bytes,
        pixels: input.size_px,
        source: input.source.as_ref().map(|t| t.as_str().to_string()),
        license: input.license.as_ref().map(|t| t.as_str().to_string()),
        may_share: input.may_share,
    };
    if let Some(why) = record.problem(&input.file) {
        return Err(ToolError::invalid("file", why));
    }
    let known = model.references().filter(|(file, _)| *file != input.file);
    let mut outcome = Outcome::measured(&ReferenceMeasure {
        file: input.file.clone(),
        file_count: known.count() + 1,
    });
    let change = ChangeSet::default().set_reference(&input.file, record);
    outcome.change = serde_json::to_value(change).ok();
    Ok(outcome)
}

/// `add_import@1`: the feature, of a file the project holds.
pub(crate) fn add(
    input: &AddImportInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    if model.reference(&input.file).is_none() {
        return Err(ToolError::invalid(
            "file",
            "the project holds no such file; keep_reference brings one in",
        ));
    }
    let mut outcome = rebuilt(added("import", input, ctx, model)?, false);
    if let Some(at) = &mut outcome.measure_from {
        at.faces_only = true;
    }
    Ok(outcome)
}

/// `set_blueprint@1`: where an image lies, or that it goes.
pub(crate) fn set_blueprint(
    input: &SetBlueprintInput,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let id = input.id.as_str();
    let Some(laid) = &input.blueprint else {
        if model.blueprint(id).is_none() {
            return Err(ToolError::invalid(
                "id",
                format!("the project has no blueprint {id:?}"),
            ));
        }
        let mut outcome = Outcome::measured(&BlueprintMeasure {
            id: id.to_string(),
            size_mm: None,
        });
        let change = without_unused(ChangeSet::default().remove_blueprint(id), model);
        outcome.change = serde_json::to_value(change).ok();
        return Ok(outcome);
    };
    let blueprint = blueprint_of(laid);
    let pixels = model.reference(&laid.file).and_then(|file| file.pixels);
    if let Some(why) = blueprint.problem(pixels) {
        return Err(ToolError::invalid("blueprint", why));
    }
    let mm_per_px = blueprint.sheet(model.scale()).mm_per_px;
    let mut outcome = Outcome::measured(&BlueprintMeasure {
        id: id.to_string(),
        size_mm: pixels.map(|size| size.map(|px| rounded(f64::from(px) * mm_per_px, 1000.0))),
    });
    let change = without_unused(ChangeSet::default().set_blueprint(id, blueprint), model);
    outcome.change = serde_json::to_value(change).ok();
    Ok(outcome)
}

/// A blueprint as the project keeps it. A click falls between two pixels
/// and a drag between two tenths of a millimetre: the digits past a
/// hundredth of a pixel and a tenth of a micrometre say nothing.
fn blueprint_of(laid: &Laid) -> Blueprint {
    let px = |point: [f64; 2]| point.map(|v| rounded(v, 100.0));
    let mm = |value: f64| rounded(value, 10_000.0);
    Blueprint {
        file: laid.file.clone(),
        plane: match laid.plane {
            BasePlane::Xy => graph::BasePlane::Xy,
            BasePlane::Xz => graph::BasePlane::Xz,
            BasePlane::Yz => graph::BasePlane::Yz,
        },
        offset_mm: mm(laid.offset_mm.unwrap_or_default()),
        reverse: laid.reverse.unwrap_or_default(),
        turn_deg: mm(laid.turn_deg.unwrap_or_default()),
        from_px: px(laid.from_px),
        to_px: px(laid.to_px),
        apart_mm: laid.apart_mm,
        full_size: laid.full_size.unwrap_or_default(),
        at_mm: laid.at_mm.unwrap_or_default().map(mm),
        opacity_pct: rounded(laid.opacity_pct, 1.0),
        locked: laid.locked.unwrap_or_default(),
    }
}

/// `value` to the nearest `1 / per`. Adding zero turns a negative zero into
/// a plain one.
fn rounded(value: f64, per: f64) -> f64 {
    (value * per).round() / per + 0.0
}

/// The parts that hold an import as large as the real thing, one entry for
/// each: the project's scale makes these smaller (F-103).
pub(crate) fn full_size_imports(model: &ProjectState) -> Vec<String> {
    features(model)
        .filter(|(_, feature)| {
            is_import(feature) && feature.get("full_size") == Some(&Value::Bool(true))
        })
        .map(|(part, _)| part.to_string())
        .collect()
}

fn is_import(feature: &Value) -> bool {
    feature.get("type").and_then(Value::as_str) == Some("import")
}

/// Every feature of the project, with its part, a suppressed one included.
fn features(model: &ProjectState) -> impl Iterator<Item = (&str, &Value)> {
    model
        .part_ids()
        .flat_map(|part| features_of(model, part).map(move |f| (part, f)))
}

/// Every feature of `part`, a suppressed one included.
fn features_of<'m>(model: &'m ProjectState, part: &str) -> impl Iterator<Item = &'m Value> {
    let list = model.part(part).and_then(|graph| graph.get("features"));
    list.and_then(Value::as_array).into_iter().flatten()
}

/// The file an import names, or the one a sketch was drawn over
/// (`add_body_over@1`): the license of the model goes with what is made of
/// its outlines.
fn file_of(feature: &Value) -> Option<&str> {
    let named = if is_import(feature) {
        "file"
    } else {
        "drawn_over"
    };
    feature.get(named).and_then(Value::as_str)
}

/// `change` to `model`, also taking out what is known of each file it
/// leaves without an import, a blueprint and a sketch drawn over it.
pub(crate) fn without_unused(mut change: ChangeSet, model: &ProjectState) -> ChangeSet {
    if model.references().next().is_none() && change.references.is_empty() {
        return change;
    }
    let mut after = model.clone();
    // A change that does not apply is refused by the gate, with its reason.
    if after.apply(&change).is_err() {
        return change;
    }
    let used: BTreeSet<&str> = features(&after)
        .filter_map(|(_, feature)| file_of(feature))
        .chain(after.blueprints().map(|(_, b)| b.file.as_str()))
        .collect();
    for (file, _) in after.references() {
        if !used.contains(file) {
            change = change.remove_reference(file);
        }
    }
    change
}

/// Whether a part or a plane shows `file`, so the project cannot do without
/// it. One that a sketch was only drawn over is known for its license alone.
pub fn is_shown(model: &ProjectState, file: &str) -> bool {
    let named = |feature: &Value| is_import(feature) && file_of(feature) == Some(file);
    features(model).any(|(_, feature)| named(feature))
        || model.blueprints().any(|(_, b)| b.file == file)
}

/// The files the imports of `part` name and those its sketches were drawn over,
/// a suppressed feature's too. Each once, by name.
pub fn imported<'m>(model: &'m ProjectState, part: &str) -> Vec<&'m str> {
    let files: BTreeSet<&str> = features_of(model, part).filter_map(file_of).collect();
    files.into_iter().collect()
}

/// Whether `part` holds files the user brought in and nothing of its own,
/// such as a motor to design around. Nothing of it is printed, so no list of
/// what to print, to weigh or to plan names it.
pub fn is_reference(model: &ProjectState, part: &str) -> bool {
    let mut built = features_of(model, part)
        .filter(|feature| feature.get("suppressed") != Some(&Value::Bool(true)))
        .map(is_import)
        .peekable();
    built.peek().is_some() && built.all(|import| import)
}

/// Whether `part` is one to make: neither a file to design around
/// ([`is_reference`]) nor a bought component that stands in the project by
/// itself ([`carried`]), nor one that the user marked as bought
/// ([`ProjectState::is_bought`]). Only such a part is printed, weighed as a
/// print, laid on a plate or missing from the project's plan.
pub fn is_made(model: &ProjectState, part: &str) -> bool {
    !is_reference(model, part)
        && carried::carried(model, part).is_none()
        && !model.is_bought(part)
}

/// Refuses what is about printing `part`, when the user marked it as bought.
pub(crate) fn to_print(model: &ProjectState, part: &str) -> Result<(), ToolError> {
    if !model.is_bought(part) {
        return Ok(());
    }
    let message = format!(
        "{part} is bought, so nobody prints it; set_target with bought false makes it a part to \
         print again"
    );
    Err(ToolError::invalid("part", message).in_part(part))
}

/// Those of them that may not be passed on (F-709), with their records.
pub fn not_to_share<'m>(model: &'m ProjectState, part: &str) -> Vec<(&'m str, &'m ReferenceFile)> {
    let files = imported(model, part);
    model
        .references()
        .filter(|(file, record)| files.contains(file) && !record.may_share)
        .collect()
}

/// The warning on an export of `part` that holds such a file (F-709). It
/// quotes nothing of the file's record, since a model may read it (NF-12).
pub(crate) fn license_warning(model: &ProjectState, part: &str) -> Option<Warning> {
    let files = not_to_share(model, part);
    let models = match files.len() {
        0 => return None,
        1 => "a file".to_string(),
        n => format!("{n} files"),
    };
    Some(Warning::new(NOT_TO_SHARE).in_part(part).saying(format!(
        "{part:?} is designed with {models} from outside that the user may not pass on (F-709). \
         The export holds nothing of it; what its license says of a part made after it is for \
         the user to check"
    )))
}

/// Whether `file` is a model a part can hold, or an image for a blueprint.
pub fn is_image(file: &str) -> bool {
    Format::of(file).is_some_and(Format::is_image)
}

#[cfg(test)]
mod tests;

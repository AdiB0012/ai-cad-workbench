//! `record_print@1`: the user's word that a part was printed (F-903,
//! F-900; Appendix A, 2.16).
//!
//! The record holds the part's version as the model has it now, the
//! target the part is made for with every value `targets.lock` pins, the
//! size each hole, seat and joint is drawn at, the result and the user's
//! note. The command path stamps when it was made.
//! It is a change set like any edit, so it is journaled and one undo step.
//! No model may call it: a print is the user's own statement
//! (`never_ai`).

use acw_core::prints::{self, PrintRecord};
use acw_core::rebuild::{part_build, version};
use acw_core::{ChangeSet, ProjectState};

use crate::envelope::Outcome;
use crate::error::ToolError;
use crate::target::made_for;
use crate::tools::export::VERSION_DIGITS;
use crate::tools::record_print::{PrintMeasure, RecordPrintInput};

/// `record_print@1` on `model`, the committed model the user sees.
pub fn record_print(input: &RecordPrintInput, model: &ProjectState) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    let invalid = |message: String| ToolError::invalid("part", message).in_part(part);
    let build = match part_build(model, part, &model.params().evaluate()) {
        Ok(Some(build)) => build,
        Ok(None) => {
            return Err(ToolError::invalid(
                "part",
                format!("there is no part {part:?}"),
            ));
        }
        // A part whose features do not resolve has no version a print
        // could match.
        Err(err) => {
            return Err(invalid(format!(
                "the part's features do not resolve, so it has no version to record: {err}"
            )));
        }
    };
    let version = version(&build.request);
    // F-904: the sizes the print is made at, for a report on its fits once
    // the part has changed elsewhere.
    let drawn_mm = build
        .points
        .iter()
        .map(|point| (point.feature.clone(), point.basis.drawn_mm))
        .collect();
    // F-903, AD-13: the record keeps the values it was printed with, so it
    // needs a target that can be read.
    let target = match made_for(model, part) {
        Some((name, Ok(_))) => name,
        Some((name, Err(err))) => {
            return Err(invalid(format!(
                "its target {name:?} cannot be used ({err}); set the target again first (F-800)"
            )));
        }
        None => {
            return Err(invalid(
                "the part is made for no printer and material yet; set a target first (F-800)"
                    .into(),
            ));
        }
    };
    let pinned = model.target(&target).cloned().ok_or_else(|| {
        invalid(format!(
            "its target {target:?} is not in targets.lock; set the target again first (F-800)"
        ))
    })?;
    let record = prints::next_id(model);
    if !prints::is_id(record) {
        return Err(invalid(format!(
            "prints.jsonl holds the highest record id, {}, already",
            prints::MAX_ID
        )));
    }
    let change = ChangeSet::default().add_print(
        record,
        PrintRecord {
            part: part.to_string(),
            name: Some(acw_core::display::of_part(model, part)),
            version: version.clone(),
            target: target.clone(),
            pinned,
            result: input.result.into(),
            note: input.note.as_ref().map(|n| n.as_str().to_string()),
            // The command path stamps the time; a tool has no clock (NF-09).
            at: String::new(),
            drawn_mm,
            fit: None,
            outdated_by: None,
        },
    );
    let mut short = version;
    short.truncate(VERSION_DIGITS);
    let mut outcome = Outcome::measured(&PrintMeasure {
        record,
        part: part.to_string(),
        version: short,
        target,
        result: input.result,
    });
    outcome.change = serde_json::to_value(&change).ok();
    outcome.affected = vec![part.to_string()];
    Ok(outcome)
}

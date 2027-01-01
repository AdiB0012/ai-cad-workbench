//! `record_print@1` and `record_plate@1`: the user's word that a part, or
//! every part on a build plate, was printed (F-903, F-900, F-511; Appendix A,
//! 2.16 and 2.39).
//!
//! The record holds the part's version as the model has it now, the
//! target the part is made for with every value `targets.lock` pins, the
//! size each hole, seat and joint is drawn at, the result, how many pieces
//! it was and the user's note. The command path stamps when it was made.
//! Where the last print of the part failed, the record names it as the one it
//! answers, and [`report_failure`] says of a print that is recorded what
//! went wrong with it (F-907; Appendix A, 2.51).
//! It is a change set like any edit, so it is journaled and one undo step.
//! No model may call it: a print is the user's own statement
//! (`never_ai`).

use std::collections::{BTreeMap, BTreeSet};

use acw_core::plates::PieceId;
use acw_core::prints::{self, Failure, PrintRecord};
use acw_core::rebuild::{part_build, version};
use acw_core::{ChangeSet, ProjectState, shopping};

use crate::envelope::Outcome;
use crate::error::ToolError;
use crate::target::made_for;
use crate::tools::change_plates::PieceRef;
use crate::tools::export::VERSION_DIGITS;
use crate::tools::record_plate::{PlateRecorded, RecordPlateInput};
use crate::tools::record_print::{Note, PrintMeasure, PrintResult, RecordPrintInput};
use crate::tools::report_failure::{FailureReported, ReportFailureInput, WentWrong};

/// `record_print@1` on `model`, the committed model the user sees.
pub fn record_print(input: &RecordPrintInput, model: &ProjectState) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    let id = prints::next_id(model);
    // How many the project needs may change later without a new version of
    // the part, such as by another place it stands at. So the record keeps
    // the number of now.
    let needed = || {
        let pieces = shopping::pieces(model, &model.params().evaluate());
        pieces.get(part).copied().unwrap_or(1)
    };
    let print = Print {
        part,
        result: input.result,
        pieces: input.piece_count.unwrap_or_else(needed),
        note: input.note.as_ref().map(Note::as_str),
    };
    let (mut record, measure) = print.record(model, id)?;
    record.failure = input.failure.as_ref().map(Failure::from);
    let change = ChangeSet::default().add_print(id, record);
    let mut outcome = Outcome::measured(&measure);
    outcome.change = serde_json::to_value(&change).ok();
    outcome.affected = vec![part.to_string()];
    Ok(outcome)
}

/// `report_failure@1` on `model` (F-907): what went wrong with a print that is
/// recorded. A part that came out and broke later no longer counts as
/// printed. One that does not fit did come out, so it does, and
/// `report_fit@1` takes what does not fit.
pub fn report_failure(
    input: &ReportFailureInput,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let id = input.record;
    let refuse = |message: String| ToolError::invalid("record", message);
    let mut record = model
        .print(id)
        .cloned()
        .ok_or_else(|| refuse(format!("prints.jsonl holds no print {id}")))?;
    if record.test_piece {
        return Err(refuse(format!(
            "print {id} is a test piece of part {:?} and not the part: say how it fits instead",
            record.part
        )));
    }
    (record.result, record.failure) = match input.cause.stored() {
        Some(cause) => {
            let photo = input.photo.clone();
            let failure = Failure { cause, photo };
            (acw_core::PrintResult::Failed, Some(failure))
        }
        None => (acw_core::PrintResult::Ok, None),
    };
    if let Some(note) = &input.note {
        record.note = Some(note.clone()).filter(|note| !note.trim().is_empty());
    }
    let measure = FailureReported {
        record: id,
        part: record.part.clone(),
        cause: input.cause,
        result: match input.cause {
            WentWrong::DoesNotFit => PrintResult::Ok,
            _ => PrintResult::Failed,
        },
    };
    let affected = vec![record.part.clone()];
    let change = ChangeSet::default().add_print(id, record);
    let mut outcome = Outcome::measured(&measure);
    outcome.change = serde_json::to_value(&change).ok();
    outcome.affected = affected;
    Ok(outcome)
}

/// `record_plate@1` on `model` (F-511): a record for each part that lies on
/// the plate, with how many of its pieces came out, and one for those that
/// did not. What came out leaves the plate, locked or not; what failed stays
/// there for the next try. All of it is one change, so one undo step.
///
/// The failed pieces of a part come first: what the user has of it since is
/// the later record.
pub fn record_plate(input: &RecordPlateInput, model: &ProjectState) -> Result<Outcome, ToolError> {
    let plates = model.plates();
    let standing = plates.standing(model);
    let plate = standing
        .iter()
        .find(|standing| standing.plate.number == input.plate)
        .ok_or_else(|| ToolError::invalid("plate", format!("there is no plate {}", input.plate)))?;
    let failed: BTreeSet<PieceId> = input
        .failed
        .iter()
        .flat_map(|failed| failed.iter().map(PieceRef::id))
        .collect();
    for (n, piece) in input.failed.iter().flat_map(|f| f.iter()).enumerate() {
        let id = piece.id();
        if !plate.pieces.iter().any(|piece| piece.is(&id)) {
            return Err(ToolError::invalid(
                format!("failed[{n}]"),
                format!(
                    "piece {} of {} does not lie on plate {}",
                    id.copy, id.part, input.plate
                ),
            )
            .in_part(id.part));
        }
    }
    let mut count: BTreeMap<&str, [u32; 2]> = BTreeMap::new();
    for piece in &plate.pieces {
        let came_out = usize::from(!failed.contains(&piece.id()));
        count.entry(&piece.part).or_default()[came_out] += 1;
    }
    let mut id = prints::next_id(model);
    let mut change = ChangeSet::default();
    let mut prints = Vec::new();
    for (part, pieces) in &count {
        let results = [PrintResult::Failed, PrintResult::Ok];
        for (result, pieces) in results.into_iter().zip(*pieces) {
            if pieces == 0 {
                continue;
            }
            let noted = result == PrintResult::Failed || failed.is_empty();
            let print = Print {
                part,
                result,
                pieces,
                note: input.note.as_ref().filter(|_| noted).map(Note::as_str),
            };
            let (record, measure) = print.record(model, id)?;
            change = change.add_print(id, record);
            prints.push(measure);
            id += 1;
        }
    }
    let number = input.plate;
    let gone: BTreeSet<PieceId> = plate
        .pieces
        .iter()
        .map(|piece| piece.id())
        .filter(|id| !failed.contains(id))
        .collect();
    change = change.set_plates(plates.without(|piece| gone.contains(&piece.id())));
    let affected = count.keys().map(|part| (*part).to_string()).collect();
    let mut outcome = Outcome::measured(&PlateRecorded {
        plate: number,
        prints,
    });
    outcome.change = serde_json::to_value(&change).ok();
    outcome.affected = affected;
    Ok(outcome)
}

/// What the user says of a print of one part.
pub(crate) struct Print<'a> {
    pub part: &'a str,
    pub result: PrintResult,
    pub pieces: u32,
    pub note: Option<&'a str>,
}

impl Print<'_> {
    /// The record `id` of it, with the part as `model` has it now, and what
    /// the tool answers about it.
    pub(crate) fn record(
        &self,
        model: &ProjectState,
        id: u64,
    ) -> Result<(PrintRecord, PrintMeasure), ToolError> {
        let part = self.part;
        let invalid = |message: String| ToolError::invalid("part", message).in_part(part);
        crate::references::to_print(model, part)?;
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
        // F-904: the sizes the print is made at, for a report on its fits
        // once the part has changed elsewhere.
        let drawn_mm = build
            .points
            .iter()
            .map(|point| (point.feature.clone(), point.basis.drawn_mm))
            .collect();
        // F-903, AD-13: the record keeps the values it was printed with, so
        // it needs a target that can be read.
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
        if !prints::is_id(id) {
            return Err(invalid(format!(
                "prints.jsonl holds the highest record id, {}, already",
                prints::MAX_ID
            )));
        }
        // F-907: the state before this go, so what came out of a plate does
        // not answer what failed on it.
        let answers = prints::answered(model, part);
        let mut short = version.clone();
        short.truncate(VERSION_DIGITS);
        let record = PrintRecord {
            part: part.to_string(),
            name: Some(acw_core::display::of_part(model, part)),
            version,
            target: target.clone(),
            pinned,
            result: self.result.into(),
            note: self.note.map(str::to_string),
            // The command path stamps the time; a tool has no clock (NF-09).
            at: String::new(),
            pieces: Some(self.pieces),
            test_piece: false,
            drawn_mm,
            fit: None,
            outdated_by: None,
            failure: None,
            answers,
        };
        let measure = PrintMeasure {
            record: id,
            part: part.to_string(),
            version: short,
            target,
            result: self.result,
            piece_count: self.pieces,
            answers,
        };
        Ok((record, measure))
    }
}

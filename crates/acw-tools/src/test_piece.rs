//! What a test piece tries, and its print record: `record_test_piece@1`
//! (F-513; Appendix A, 2.41; architecture, "Test pieces").
//!
//! A test piece is a block cut out of a part round one hole, seat or joint,
//! printed before the whole part. The user reports on it as on any print
//! (`report_fit@1`), and a correction follows from that report for the real
//! part or the fit table (`propose_fit_correction@1`). So its record is a
//! print record that names what is on it, and nothing of it is part of the
//! car.

use std::collections::BTreeMap;

use acw_core::fits::FitPoint;
use acw_core::prints;
use acw_core::rebuild::part_build;
use acw_core::test_piece::{self, Side};
use acw_core::{ChangeSet, ProjectState};

use crate::envelope::Outcome;
use crate::error::ToolError;
use crate::print_record::Print;
use crate::target::made_for;
use crate::tools::record_print::{Note, PrintResult};
use crate::tools::record_test_piece::{RecordTestPieceInput, TestPieceRecord, TestPieceRecorded};

/// What a test piece is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub side: Side,
    /// Which hole or place of the feature. Its first one without it.
    pub point: Option<String>,
    /// The other side of the joint, for one that could go into several. The
    /// likeliest without it.
    pub with: Option<Side>,
}

/// A hole, seat or joint that a print can be reported on.
#[derive(Debug, Clone, PartialEq)]
pub struct Tried {
    pub part: String,
    pub point: FitPoint,
}

/// What goes onto the plate for a test piece, and what it shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Trial {
    /// The blocks: the side that was asked for, then the other one.
    pub sides: Vec<Side>,
    /// The loose pin or the bow-tie key that goes with them, whole.
    pub holder: Option<String>,
    /// What the user can report on.
    pub tried: Vec<Tried>,
    /// Every feature that could be the other side, the likeliest first.
    pub others: Vec<Side>,
    /// The other side, where it is made for another target. It prints on a
    /// plate of its own, so it is no part of this test piece.
    pub left_out: Option<Side>,
}

/// What the test piece `asked` for is made of, in `model`.
pub fn trial(model: &ProjectState, asked: &Asked) -> Result<Trial, ToolError> {
    let side = &asked.side;
    let values = model.params().evaluate();
    let mut points: BTreeMap<String, Vec<FitPoint>> = BTreeMap::new();
    let mut point_of = |side: &Side| -> Result<Option<Tried>, ToolError> {
        if !points.contains_key(&side.part) {
            let build = part_build(model, &side.part, &values).map_err(|err| {
                ToolError::invalid(
                    "part",
                    format!("the features of part {:?} do not resolve: {err}", side.part),
                )
                .in_part(&side.part)
            })?;
            let found = build.map(|build| build.points).unwrap_or_default();
            points.insert(side.part.clone(), found);
        }
        let point = points[&side.part]
            .iter()
            .find(|p| p.feature == side.feature);
        Ok(point.map(|point| Tried {
            part: side.part.clone(),
            point: point.clone(),
        }))
    };
    let graph = model
        .part(&side.part)
        .ok_or_else(|| ToolError::invalid("part", format!("there is no part {:?}", side.part)))?;
    if feature(graph, &side.feature).is_none() {
        return Err(ToolError::invalid(
            "feature",
            format!("part {:?} has no feature {:?}", side.part, side.feature),
        )
        .in_part(&side.part));
    }
    let others = test_piece::others(model, &values, side);
    let chosen = match &asked.with {
        Some(with) if !others.contains(with) => {
            return Err(ToolError::invalid(
                "with",
                format!(
                    "{} of part {:?} is not the other side of {}: it is of another type or size",
                    with.feature, with.part, side.feature
                ),
            )
            .in_part(&side.part)
            .at_feature(&side.feature));
        }
        Some(with) => Some(with.clone()),
        None => others.first().cloned(),
    };
    let target = |part: &str| made_for(model, part).map(|(name, _)| name);
    let here = target(&side.part);
    let (other, left_out) = match chosen {
        Some(other) if target(&other.part) == here => (Some(other), None),
        other => (None, other),
    };
    let mut sides = vec![side.clone()];
    sides.extend(other);
    let mut tried = Vec::new();
    for side in &sides {
        tried.extend(point_of(side)?);
    }
    if tried.is_empty() {
        let why = match &left_out {
            Some(other) => format!(
                "{} takes its fit from {} of part {:?}, which is made for another printer or \
                 material: print a test piece of that side",
                side.feature, other.feature, other.part
            ),
            None => format!(
                "nothing of {} shows a fit: a test piece is of a hole, a bearing's seat, a nut's \
                 pocket, a gear's bore or a joint",
                side.feature
            ),
        };
        return Err(ToolError::invalid("feature", why)
            .in_part(&side.part)
            .at_feature(&side.feature));
    }
    let holder = test_piece::holder(model, side).filter(|part| target(part) == here);
    Ok(Trial {
        sides,
        holder,
        tried,
        others,
        left_out,
    })
}

/// The feature `id` in a part's graph.
pub(crate) fn feature<'a>(graph: &'a serde_json::Value, id: &str) -> Option<&'a serde_json::Value> {
    let features = graph.get("features")?.as_array()?;
    features.iter().find(|f| f["id"] == id)
}

/// `record_test_piece@1` on `model`: a record for each part with a hole, a
/// seat or a joint on the test piece, as the part is drawn now. All of it is
/// one change, so one undo step.
pub fn record_test_piece(
    input: &RecordTestPieceInput,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let trial = trial(model, &input.asked())?;
    let mut on_it: BTreeMap<&str, BTreeMap<String, f64>> = BTreeMap::new();
    for Tried { part, point } in &trial.tried {
        on_it
            .entry(part)
            .or_default()
            .insert(point.feature.clone(), point.basis.drawn_mm);
    }
    let mut id = prints::next_id(model);
    let mut change = ChangeSet::default();
    let mut records = Vec::new();
    for (part, drawn_mm) in &on_it {
        let print = Print {
            part,
            result: PrintResult::Ok,
            pieces: 1,
            note: input.note.as_ref().map(Note::as_str),
        };
        let (mut record, measure) = print.record(model, id)?;
        record.test_piece = true;
        // How many of the part there are says nothing of a block of it.
        record.pieces = None;
        record.drawn_mm = drawn_mm.clone();
        change = change.add_print(id, record);
        records.push(TestPieceRecord {
            record: id,
            part: (*part).to_string(),
            features: drawn_mm.keys().cloned().collect(),
            version: measure.version,
            target: measure.target,
        });
        id += 1;
    }
    let mut outcome = Outcome::measured(&TestPieceRecorded { records });
    outcome.change = serde_json::to_value(&change).ok();
    outcome.affected = on_it.keys().map(|part| (*part).to_string()).collect();
    Ok(outcome)
}

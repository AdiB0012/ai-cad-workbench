//! `record_plate@1`: the user marks a whole build plate as printed, with the
//! pieces that failed (F-511, F-903; Appendix A, 2.37).

use std::collections::BTreeSet;

use acw_core::plates;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::change_plates::PieceRef;
use crate::tools::record_print::{Note, PrintMeasure};
use crate::types::List;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecordPlateInput {
    #[schemars(range(min = 1, max = 99))]
    pub plate: u32,
    /// The pieces that did not come out. They stay on the plate, and the
    /// others leave it. Left out: all came out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<List<PieceRef, 1, { plates::MAX_PIECES }>>,
    /// It goes with what failed, or with every part when nothing did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<Note>,
}

impl Validate for RecordPlateInput {
    fn validate(&self) -> Result<(), Problem> {
        if self.plate == 0 || self.plate as usize > plates::MAX_PLATES {
            return Err(Problem::new(
                "plate",
                format!("1 to {}", plates::MAX_PLATES),
            ));
        }
        let mut seen = BTreeSet::new();
        for (n, piece) in self.failed.iter().flat_map(List::iter).enumerate() {
            if !seen.insert(piece.id()) {
                return Err(Problem::new(
                    format!("failed[{n}]"),
                    "the call names it twice",
                ));
            }
        }
        Ok(())
    }
}

/// What `record_plate@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlateRecorded {
    pub plate: u32,
    /// A record for each part, and a second one for a part of which some
    /// pieces failed.
    pub prints: Vec<PrintMeasure>,
}

pub struct RecordPlate;

impl Tool for RecordPlate {
    const SPEC: ToolSpec = ToolSpec {
        name: "record_plate",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        risk: Risk::NeverAi,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "The user marks a build plate as printed, with the pieces that failed (F-511).",
        requirements: &["F-511", "F-903", "F-900"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
        ],
    };
    type Input = RecordPlateInput;
    type Measure = PlateRecorded;

    fn example() -> Example {
        Example {
            input: json!({
                "plate": 1,
                "failed": [{ "part": "wheel", "copy": 3 }],
                "note": "Came loose at the front"
            }),
            measure: json!({
                "plate": 1,
                "prints": [
                    { "record": 4, "part": "wheel", "version": "1a2b3c4d", "target": "p1s_pla", "result": "failed", "piece_count": 1 },
                    { "record": 5, "part": "wheel", "version": "1a2b3c4d", "target": "p1s_pla", "result": "ok", "piece_count": 3 }
                ]
            }),
            warnings: vec![],
        }
    }
}

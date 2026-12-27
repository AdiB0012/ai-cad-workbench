//! `record_test_piece@1`: the user marks a test piece as printed, to report
//! how it fits (F-513, F-904; Appendix A, 2.43).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::test_piece::Asked;
use crate::tools::export_test_piece::{SideRef, asked, differs};
use crate::tools::record_print::Note;
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecordTestPieceInput {
    pub part: Id,
    /// The hole, the seat or the side of the joint it was cut round.
    pub feature: Id,
    /// The other side of the joint that lay on the plate, as in
    /// export_test_piece.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with: Option<SideRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<Note>,
}

impl RecordTestPieceInput {
    pub fn asked(&self) -> Asked {
        asked(&self.part, &self.feature, None, self.with.as_ref())
    }
}

impl Validate for RecordTestPieceInput {
    fn validate(&self) -> Result<(), Problem> {
        differs(&self.part, &self.feature, self.with.as_ref())
    }
}

/// The record of a test piece for one part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TestPieceRecord {
    /// The record's id in prints.jsonl, for report_fit.
    pub record: u64,
    pub part: String,
    /// The holes, seats and pockets of the part that are on it.
    pub features: Vec<String>,
    /// The version of the part it was cut from: the first digits of its
    /// geometry hash.
    pub version: String,
    /// The target it was made for, by its name in targets.lock.
    pub target: String,
}

/// What `record_test_piece@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TestPieceRecorded {
    /// One for each part with a hole, a seat or a pocket on the test piece.
    pub records: Vec<TestPieceRecord>,
}

pub struct RecordTestPiece;

impl Tool for RecordTestPiece {
    const SPEC: ToolSpec = ToolSpec {
        name: "record_test_piece",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        // A print is the user's own statement, as in record_print.
        risk: Risk::NeverAi,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "The user marks a test piece as printed, to report how it fits. It is no part of the project (F-513).",
        requirements: &["F-513", "F-904", "F-900"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
        ],
    };
    type Input = RecordTestPieceInput;
    type Measure = TestPieceRecorded;

    fn example() -> Example {
        Example {
            input: json!({ "part": "upright", "feature": "axle_bearing" }),
            measure: json!({
                "records": [{
                    "record": 3,
                    "part": "upright",
                    "features": ["axle_bearing"],
                    "version": "1a2b3c4d",
                    "target": "p1s_pla"
                }]
            }),
            warnings: vec![],
        }
    }
}

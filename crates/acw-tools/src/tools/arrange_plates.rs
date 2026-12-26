//! `arrange_plates@1`: lays several parts out on as few build plates as it
//! finds, one target per plate (F-511; Appendix A, 2.37).

use std::collections::BTreeSet;

use acw_core::plates;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::{Id, List};

/// The most different parts of one call.
pub const PARTS: usize = plates::MAX_PIECES;

/// How often a part lies on the plates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct PartCount {
    pub part: Id,
    #[schemars(range(min = 1, max = 300))]
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArrangePlatesInput {
    /// What to lay out, beside what lies on locked plates. The other plates
    /// are made anew, so a part that is left out leaves them.
    pub pieces: List<PartCount, 0, PARTS>,
    /// Leaves every plate as it is. The pieces go where a plate has room, and
    /// the rest go on new ones. False when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_plates: Option<bool>,
}

impl Validate for ArrangePlatesInput {
    fn validate(&self) -> Result<(), Problem> {
        let mut seen = BTreeSet::new();
        for (n, piece) in self.pieces.iter().enumerate() {
            if !seen.insert(piece.part.as_str()) {
                return Err(Problem::new(
                    format!("pieces[{n}].part"),
                    "the call names it twice",
                ));
            }
            if piece.count == 0 || piece.count as usize > plates::MAX_PIECES {
                return Err(Problem::new(
                    format!("pieces[{n}].count"),
                    format!("1 to {} pieces", plates::MAX_PIECES),
                ));
            }
        }
        Ok(())
    }
}

/// A plate and how much lies on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct PlateCount {
    pub plate: u32,
    /// The target its pieces are made for, by its name in targets.lock.
    pub target: String,
    pub piece_count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArrangedPlates {
    /// Every plate there is now, locked ones too.
    pub plates: Vec<PlateCount>,
    /// The pieces that fit no plate of their printer, not even alone.
    pub left: Vec<PartCount>,
}

pub struct ArrangePlates;

impl Tool for ArrangePlates {
    const SPEC: ToolSpec = ToolSpec {
        name: "arrange_plates",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        // The user prints, so the user says what lies on a plate (F-810).
        risk: Risk::NeverAi,
        executor: &[Runs::Worker, Runs::Core],
        fit_critical: false,
        summary: "Lays parts out on as few build plates as it finds, one printer and material per plate, as each part prints (F-511).",
        requirements: &["F-511", "F-506", "F-802"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::KernelFailed,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::CheckFailed,
        ],
    };
    type Input = ArrangePlatesInput;
    type Measure = ArrangedPlates;

    fn example() -> Example {
        Example {
            input: json!({
                "pieces": [
                    { "part": "wheel", "count": 4 },
                    { "part": "motor_mount", "count": 1 }
                ]
            }),
            measure: json!({
                "plates": [{ "plate": 1, "target": "p1s_pla", "piece_count": 5 }],
                "left": []
            }),
            warnings: vec![],
        }
    }
}

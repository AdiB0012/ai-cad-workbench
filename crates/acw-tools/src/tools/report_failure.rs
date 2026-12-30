//! `report_failure@1`: the user says what went wrong with a print that is
//! recorded (F-907; Appendix A, 2.51).

use acw_core::prints::Cause;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::record_print::{Note, PrintResult, known_photo};

/// What the user sees of the print.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum WentWrong {
    /// It came off the plate while it printed.
    CameOff,
    /// A corner lifted from the plate.
    CornerLifted,
    /// Something hung down.
    Sagged,
    /// Threads between its walls.
    Strings,
    /// It broke between two layers.
    BrokeAlongLayer,
    /// It broke somewhere else.
    BrokeElsewhere,
    /// It came out, and does not fit. The record then says that it came
    /// out, and report_fit takes what does not fit.
    DoesNotFit,
}

impl WentWrong {
    /// What the record keeps of it: nothing of a part that came out.
    pub(crate) fn stored(self) -> Option<Cause> {
        Some(match self {
            Self::CameOff => Cause::CameOff,
            Self::CornerLifted => Cause::CornerLifted,
            Self::Sagged => Cause::Sagged,
            Self::Strings => Cause::Strings,
            Self::BrokeAlongLayer => Cause::BrokeAlongLayer,
            Self::BrokeElsewhere => Cause::BrokeElsewhere,
            Self::DoesNotFit => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReportFailureInput {
    /// The print that went wrong, by its record's id in prints.jsonl.
    #[schemars(range(min = 1))]
    pub record: u64,
    /// What went wrong, as the user sees it.
    pub cause: WentWrong,
    /// The photo's file in the project: its SHA-256 and what it is. The
    /// app puts it there when the user picks one. Without it the record keeps
    /// none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("pattern" = r"^[0-9a-f]{64}\.(png|jpg|webp)$"))]
    pub photo: Option<String>,
    /// Takes the place of the record's note, and an empty one removes it.
    /// Without it that one stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 300))]
    pub note: Option<String>,
}

impl Validate for ReportFailureInput {
    fn validate(&self) -> Result<(), Problem> {
        if self.cause == WentWrong::DoesNotFit && self.photo.is_some() {
            return Err(Problem::new("photo", "only a print that failed keeps one"));
        }
        let chars = self.note.as_ref().map_or(0, |note| note.chars().count());
        if chars > Note::MAX_CHARS {
            let why = format!(
                "a note is up to {} characters, not {chars}",
                Note::MAX_CHARS
            );
            return Err(Problem::new("note", why));
        }
        known_photo("photo", self.photo.as_deref())
    }
}

/// What `report_failure@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FailureReported {
    pub record: u64,
    pub part: String,
    pub cause: WentWrong,
    /// What the record says of the print now.
    pub result: PrintResult,
}

pub struct ReportFailure;

impl Tool for ReportFailure {
    const SPEC: ToolSpec = ToolSpec {
        name: "report_failure",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        // What a print looks like is the user's own statement, as in
        // record_print.
        risk: Risk::NeverAi,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "The user says what went wrong with a print that is recorded, with a photo and a note.",
        requirements: &["F-907", "F-903", "F-900"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = ReportFailureInput;
    type Measure = FailureReported;

    fn example() -> Example {
        Example {
            input: json!({
                "record": 3,
                "cause": "broke_along_layer",
                "note": "At the foot of the arm, after a week in the car"
            }),
            measure: json!({
                "record": 3,
                "part": "motor_mount",
                "cause": "broke_along_layer",
                "result": "failed"
            }),
            warnings: vec![],
        }
    }
}

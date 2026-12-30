//! `record_print@1`: the user marks a part version as printed (F-903,
//! F-900).

use std::borrow::Cow;

use acw_core::plates::MAX_PIECES;
use acw_core::prints;
use acw_core::reference::Format;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, de};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

/// How the print came out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum PrintResult {
    /// The part came off the plate and can be used.
    Ok,
    /// The print failed. It is kept as history, and the part does not count
    /// as printed.
    Failed,
}

impl From<PrintResult> for acw_core::PrintResult {
    fn from(result: PrintResult) -> Self {
        match result {
            PrintResult::Ok => Self::Ok,
            PrintResult::Failed => Self::Failed,
        }
    }
}

/// What the user notes about a print, such as a warped corner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Note(String);

impl Note {
    pub const MIN_CHARS: usize = 1;
    pub const MAX_CHARS: usize = 300;

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for Note {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let chars = text.chars().count();
        if !(Self::MIN_CHARS..=Self::MAX_CHARS).contains(&chars) {
            return Err(de::Error::custom(format!(
                "a note is {} to {} characters, not {chars}",
                Self::MIN_CHARS,
                Self::MAX_CHARS
            )));
        }
        Ok(Self(text))
    }
}

impl JsonSchema for Note {
    fn schema_name() -> Cow<'static, str> {
        "print_note".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "What the user notes about the print, such as a warped corner.",
            "type": "string",
            "minLength": 1,
            "maxLength": 300
        })
    }
}

/// What the user sees of a print that went wrong (F-907).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum FailureCause {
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
}

impl From<FailureCause> for prints::Cause {
    fn from(cause: FailureCause) -> Self {
        match cause {
            FailureCause::CameOff => Self::CameOff,
            FailureCause::CornerLifted => Self::CornerLifted,
            FailureCause::Sagged => Self::Sagged,
            FailureCause::Strings => Self::Strings,
            FailureCause::BrokeAlongLayer => Self::BrokeAlongLayer,
            FailureCause::BrokeElsewhere => Self::BrokeElsewhere,
        }
    }
}

/// What went wrong with a print, and the user's photo of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrintFailure {
    pub cause: FailureCause,
    /// The photo's file in the project: its SHA-256 and what it is. The
    /// app puts it there when the user picks one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("pattern" = r"^[0-9a-f]{64}\.(png|jpg|webp)$"))]
    pub photo: Option<String>,
}

impl From<&PrintFailure> for prints::Failure {
    fn from(failure: &PrintFailure) -> Self {
        Self {
            cause: failure.cause.into(),
            photo: failure.photo.clone(),
        }
    }
}

/// A photo is an image the app staged, by the name it gave it.
pub(crate) fn known_photo(field: &str, photo: Option<&str>) -> Result<(), Problem> {
    match photo {
        Some(file) if !Format::of(file).is_some_and(Format::is_image) => {
            Err(Problem::new(field, "the name of an image of the project"))
        }
        _ => Ok(()),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecordPrintInput {
    /// The part that was printed. The record holds its version as the
    /// model has it now, and the target it is made for.
    pub part: Id,
    /// How the print came out.
    pub result: PrintResult,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<Note>,
    /// How many pieces of the part it was. Default: all the project needs
    /// now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 300))]
    pub piece_count: Option<u32>,
    /// What went wrong with a print that failed (F-907).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<PrintFailure>,
}

impl Validate for RecordPrintInput {
    fn validate(&self) -> Result<(), Problem> {
        if self
            .piece_count
            .is_some_and(|n| n == 0 || n as usize > MAX_PIECES)
        {
            return Err(Problem::new("piece_count", format!("1 to {MAX_PIECES}")));
        }
        if let Some(failure) = &self.failure {
            if self.result == PrintResult::Ok {
                return Err(Problem::new("failure", "only a failed print has one"));
            }
            known_photo("failure.photo", failure.photo.as_deref())?;
        }
        Ok(())
    }
}

/// What `record_print@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrintMeasure {
    /// The record's id in prints.jsonl.
    pub record: u64,
    pub part: String,
    /// The version printed: the first digits of the part's geometry hash,
    /// as an export's file name carries them (AD-14).
    pub version: String,
    /// The target the part was made for, by its name in targets.lock.
    pub target: String,
    pub result: PrintResult,
    /// How many pieces it was.
    pub piece_count: u32,
    /// The failed print of the part it is the next try after (F-907).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<u64>,
}

pub struct RecordPrint;

impl Tool for RecordPrint {
    const SPEC: ToolSpec = ToolSpec {
        name: "record_print",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        risk: Risk::NeverAi,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "The user marks a part version as printed, with target, material and result.",
        requirements: &["F-903", "F-900", "F-907"],
        errors: &[ErrorCode::InvalidInput, ErrorCode::Denied],
    };
    type Input = RecordPrintInput;
    type Measure = PrintMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "motor_mount",
                "result": "failed",
                "note": "The corner at the cable slot",
                "failure": { "cause": "corner_lifted" }
            }),
            measure: json!({
                "record": 3,
                "part": "motor_mount",
                "version": "1a2b3c4d",
                "target": "p1s_pla",
                "result": "failed",
                "piece_count": 1,
                "answers": 2
            }),
            warnings: vec![],
        }
    }
}

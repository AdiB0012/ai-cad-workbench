//! `start_print@1`: the sliced job the user looks at, handed to the program
//! that sends it to the printer (F-807, F-810; Appendix A, 2.55).
//!
//! Only the user starts a print. The call names the job that the print
//! dialog shows, so what the user saw is what goes on, and a job that a
//! change of the model made old is refused. Bambu Connect then opens it: the
//! user picks the printer there and sends it.

use acw_core::plates;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::envelope::{Outcome, Warning};
use crate::error::{ErrorCode, ToolError};
use crate::print_sender::{NotSent, PrintOf, PrintSender, Sent};
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::Id;

/// The warning on a job whose file was written, but that no program opened.
pub const NOT_SENT: &str = "PRINT_NOT_SENT";

/// How long the name of a job is.
pub const JOB_LEN: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartPrintInput {
    /// The part to print. This or plate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<Id>,
    /// The build plate to print. This or part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 99))]
    pub plate: Option<u32>,
    /// The sliced job, as the print dialog names it: 16 hex digits.
    #[schemars(regex(pattern = r"^[0-9a-f]{16}$"))]
    pub job: String,
}

impl Validate for StartPrintInput {
    fn validate(&self) -> Result<(), Problem> {
        if self.part.is_some() == self.plate.is_some() {
            return Err(Problem::new("plate", "name either a part or a plate"));
        }
        if self
            .plate
            .is_some_and(|n| n == 0 || n as usize > plates::MAX_PLATES)
        {
            return Err(Problem::new(
                "plate",
                format!("1 to {}", plates::MAX_PLATES),
            ));
        }
        let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        if self.job.len() != JOB_LEN || !self.job.bytes().all(hex) {
            return Err(Problem::new("job", "16 hex digits"));
        }
        Ok(())
    }
}

impl StartPrintInput {
    /// What is to be printed.
    pub fn of(&self) -> PrintOf {
        match (&self.part, self.plate) {
            (Some(part), _) => PrintOf::Part(part.to_string()),
            (None, plate) => PrintOf::Plate(plate.unwrap_or_default()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrintStarted {
    /// The program that opened the job. Left out, with a PRINT_NOT_SENT warning that says why, when the file was written but no program opened it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_to: Option<String>,
    /// The sliced job, from the project folder.
    pub file: String,
    pub bytes: u64,
    /// The printer it was sliced for, as the slicer calls it.
    pub printer: String,
    /// The filament, as the slicer calls it.
    pub filament: String,
    pub time_s: u64,
    pub grams: f64,
}

/// Hands the job `input` names to `sender`. Its file is `<stem>.gcode.3mf`,
/// and the other program shows it as `name`.
pub fn start(
    input: &StartPrintInput,
    stem: &str,
    name: &str,
    sender: &dyn PrintSender,
) -> Result<Outcome, ToolError> {
    let of = input.of();
    let sent = sender
        .send(&of, &input.job, stem, name)
        .map_err(|why| match why {
            NotSent::NotShown => ToolError::invalid(
                "job",
                "the print dialog does not show this job, or not any more; look at the dialog again",
            ),
            NotSent::NotWritten(kind) => {
                ToolError::invalid("job", format!("its file was not written: {kind}"))
            }
        })?;
    let Sent {
        file,
        bytes,
        to,
        printer,
        filament,
        time_s,
        grams,
    } = sent;
    let mut outcome = Outcome::measured(&PrintStarted {
        sent_to: to.as_ref().ok().cloned(),
        file,
        bytes,
        printer,
        filament,
        time_s,
        grams,
    });
    let part = match &of {
        PrintOf::Part(part) => Some(part.clone()),
        PrintOf::Plate(_) => None,
    };
    if let Err(why) = to {
        let mut warning = Warning::new(NOT_SENT).saying(format!(
            "the job is written, but no program opened it: {why}"
        ));
        warning.part = part.clone();
        outcome.warnings.push(warning);
    }
    outcome.affected = part.into_iter().collect();
    // NF-12: both names come from the slicer's own files.
    outcome.quotes_outside_text = true;
    Ok(outcome)
}

pub struct StartPrint;

impl Tool for StartPrint {
    const SPEC: ToolSpec = ToolSpec {
        name: "start_print",
        version: 1,
        group: Group::Export,
        effect: Effect::Io,
        // F-810: the AI never starts a print.
        risk: Risk::NeverAi,
        executor: &[Runs::Core, Runs::Program],
        fit_critical: false,
        summary: "The user starts a print: the sliced job of the print dialog goes to Bambu Connect, which sends it to the printer (F-807, F-810).",
        requirements: &["F-810", "F-807", "AC-15"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = StartPrintInput;
    type Measure = PrintStarted;

    fn example() -> Example {
        Example {
            input: json!({ "part": "motor_mount", "job": "7c1e2f903f9a2c1e" }),
            measure: json!({
                "sent_to": "Bambu Connect",
                "file": "exports/motor_mount-3f9a2c1e-print.gcode.3mf",
                "bytes": 412880,
                "printer": "Bambu Lab P1S 0.4 nozzle",
                "filament": "Bambu PLA Basic @BBL P1S 0.4 nozzle",
                "time_s": 5640,
                "grams": 21.4
            }),
            warnings: vec![],
        }
    }
}

//! The outside program that sends a sliced job to the printer (F-807,
//! F-810).
//!
//! The registry's tools never slice or print themselves. The app keeps the
//! job that its print dialog shows, and gives the command path a way to
//! hand over that job and no other
//! ([`CommandPath::with_sender`](crate::CommandPath::with_sender)). Without
//! one, as in a replay, a trial of a fix or a test, nothing is ever sent.

use serde::{Deserialize, Serialize};

/// What is printed at once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrintOf {
    Part(String),
    /// The build plate with this number (F-511).
    Plate(u32),
}

/// A job that was handed over.
#[derive(Debug, Clone, PartialEq)]
pub struct Sent {
    /// Its file, from the project folder. It stays there: the program may
    /// read it only when the user sends it to the printer.
    pub file: String,
    pub bytes: u64,
    /// The program that has it now, or why none opened it, in English and
    /// without a path of the user's (NF-13).
    pub to: Result<String, String>,
    /// The printer and the filament it was sliced for, by the names the
    /// slicer has for them.
    pub printer: String,
    pub filament: String,
    pub time_s: u64,
    pub grams: f64,
}

/// Why no job was handed over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotSent {
    /// The print dialog does not show this job, or not any more.
    NotShown,
    /// Its file could not be written: the kind of the error.
    NotWritten(String),
}

/// Hands a sliced job to the program that sends it to the printer.
pub trait PrintSender {
    /// Hands over the `job` of `of`, by the name the print dialog has for
    /// it, as the file `<stem>.gcode.3mf` of the project's `exports/`. The
    /// other program shows it as `name`.
    fn send(&self, of: &PrintOf, job: &str, stem: &str, name: &str) -> Result<Sent, NotSent>;
}

/// No sender: nothing is ever handed over.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoSender;

impl PrintSender for NoSender {
    fn send(&self, _: &PrintOf, _: &str, _: &str, _: &str) -> Result<Sent, NotSent> {
        Err(NotSent::NotShown)
    }
}

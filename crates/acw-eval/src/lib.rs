//! The agent evaluation suite's runner (spec section 10, "Agent evaluation
//! suite"; docs/architecture.md, "Evaluation"; ACW-74).
//!
//! The runner drives the app's own workbench, the conversation of
//! `acw-agent` over the command path of `acw-tools`, with the real
//! geometry worker and no window: the same agent and the same tools a
//! user gets. It plays the user of each task in `eval/tasks/`: it sends
//! the messages, answers the model's questions, approves or edits its plan
//! and accepts the build. After each round it measures the saved project
//! with the task's hidden checks, which the model never sees, in a command
//! path of its own over the project's files (AD-18).
//!
//! Per model it reports the pass rate, tool calls, tokens, cost and time
//! of each task, and compares the run with the last one of that model, so
//! a prompt or tool change that makes results worse is caught.
//!
//! - [`task`]: the task files, their rounds and hidden checks.
//! - [`harness`]: the headless app and the user it plays.
//! - [`hidden`]: the hidden checks, measured on the saved project.
//! - [`report`]: a run's results, its summary and the comparison.
//! - [`models`]: which model a run evaluates, and how it is connected.
//! - [`estimate`]: what a run costs, from the reference solutions.

pub mod estimate;
pub mod harness;
pub mod hidden;
pub mod models;
pub mod report;
pub mod task;

use std::fmt;
use std::path::Path;

/// Why the runner could not do what it was asked. A task the model fails
/// is a result, not an error.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The command line asked for something that does not exist.
    Usage(String),
    /// A file of the suite does not read or breaks a rule.
    Task { file: String, message: String },
    /// A file or folder could not be read or written.
    Io { path: String, message: String },
    /// The app could not be set up: the worker, the library or the model.
    Setup(String),
}

impl Error {
    pub fn io(path: &Path, err: &std::io::Error) -> Self {
        Self::Io {
            path: path.display().to_string(),
            message: err.to_string(),
        }
    }

    /// The exit code the command ends with: 2 for a run that could not
    /// start, such as without a key, so a release gate fails on it too.
    pub fn exit_code(&self) -> i32 {
        2
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(message) | Self::Setup(message) => f.write_str(message),
            Self::Task { file, message } => write!(f, "{file}: {message}"),
            Self::Io { path, message } => write!(f, "{path}: {message}"),
        }
    }
}

impl std::error::Error for Error {}

//! The one error type of `acw-workers` (.claude/rules/rust.md).

use std::fmt;
use std::time::Duration;

use serde_json::Value;

/// Why a call to a worker failed.
///
/// The tool layer maps these to its fixed codes: `Crashed` and `Protocol`
/// to `WORKER_CRASHED`, `TimedOut` to `LIMIT_EXCEEDED`, and `Rpc` to the
/// tool code the worker put in the error's `data` (architecture, "Error
/// codes").
#[derive(Debug)]
pub enum WorkerError {
    /// The supervisor has no worker of that name.
    Unknown { worker: String },
    /// The worker's program could not be started.
    Start {
        worker: String,
        source: std::io::Error,
    },
    /// The worker died before it answered.
    Crashed {
        worker: String,
        method: String,
        /// The exit code, when the process ended with one.
        code: Option<i32>,
        /// The signal that ended the process, on Unix: a segmentation fault
        /// in the kernel, or the out-of-memory killer.
        signal: Option<i32>,
    },
    /// The call ran past its time limit; the worker was killed.
    TimedOut {
        worker: String,
        method: String,
        limit: Duration,
    },
    /// The stop button or a newer edit cancelled the call; the worker was
    /// killed (architecture, "Runtime processes").
    Cancelled { worker: String, method: String },
    /// The worker broke the wire format or sent a reply that does not fit;
    /// the worker was killed.
    Protocol { worker: String, message: String },
    /// The worker answered with an error.
    Rpc {
        worker: String,
        method: String,
        code: i64,
        message: String,
        data: Option<Value>,
    },
    /// The supervisor has shut down.
    Stopped { worker: String },
}

impl WorkerError {
    /// True when the worker died or was killed for this call, so a retry
    /// runs on a fresh process.
    pub fn restarted(&self) -> bool {
        matches!(
            self,
            Self::Crashed { .. }
                | Self::TimedOut { .. }
                | Self::Cancelled { .. }
                | Self::Protocol { .. }
        )
    }
}

impl fmt::Display for WorkerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown { worker } => write!(f, "there is no worker {worker:?}"),
            Self::Start { worker, source } => {
                write!(f, "the {worker} worker could not start: {source}")
            }
            Self::Crashed {
                worker,
                method,
                code,
                signal,
            } => match (code, signal) {
                (Some(code), _) => write!(
                    f,
                    "the {worker} worker died during {method} (exit code {code})"
                ),
                (None, Some(signal)) => write!(
                    f,
                    "the {worker} worker died during {method} (signal {signal})"
                ),
                (None, None) => write!(f, "the {worker} worker died during {method}"),
            },
            Self::TimedOut {
                worker,
                method,
                limit,
            } => write!(
                f,
                "the {worker} worker took longer than {:.1} s for {method} and was stopped",
                limit.as_secs_f64()
            ),
            Self::Cancelled { worker, method } => {
                write!(f, "{method} on the {worker} worker was cancelled")
            }
            Self::Protocol { worker, message } => {
                write!(f, "the {worker} worker broke the protocol: {message}")
            }
            Self::Rpc {
                worker,
                method,
                message,
                ..
            } => write!(f, "the {worker} worker failed {method}: {message}"),
            Self::Stopped { worker } => write!(f, "the {worker} worker has been shut down"),
        }
    }
}

impl std::error::Error for WorkerError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Start { source, .. } => Some(source),
            _ => None,
        }
    }
}

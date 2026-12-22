//! The one error type of `acw-core` (.claude/rules/rust.md).
//!
//! Messages are plain English. They reach the user through guided recovery
//! (F-214), so each one says what is wrong and where.

use std::fmt;

use crate::transaction::Source;
use crate::units::Dimension;

/// Everything that can go wrong with a parameter, an expression or a
/// transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The text is not a valid expression. `at` is a byte offset into it.
    Parse {
        at: usize,
        message: String,
    },
    /// A parameter name is not allowed.
    BadName {
        name: String,
        reason: &'static str,
    },
    /// An expression names a parameter that does not exist.
    UnknownName {
        name: String,
    },
    /// Two sides of `+`, `-`, `min` or `max` have different units.
    UnitMismatch {
        op: &'static str,
        left: Dimension,
        right: Dimension,
    },
    /// A value has the wrong kind of unit for where it is used.
    WrongDimension {
        expected: Dimension,
        found: Dimension,
    },
    /// A function got the wrong number or kind of arguments.
    WrongArguments {
        function: &'static str,
        message: String,
    },
    /// An expression divides by zero.
    DivisionByZero,
    /// A result is not a finite number, such as the square root of a
    /// negative value or an overflow.
    NotFinite,
    /// A unit power is out of range, such as a length to the power 200.
    PowerOutOfRange,
    /// Parameters that depend on each other in a loop, in order:
    /// `["a", "b", "a"]` means a uses b and b uses a. A loop longer than
    /// `params::MAX_LOOP_SHOWN` names has `…` in place of the rest.
    Cycle {
        path: Vec<String>,
    },
    /// A parameter depends on another parameter that has an error.
    Upstream {
        failed: String,
    },
    /// A workspace is open: an AI turn, a script or an MCP session runs, or
    /// its preview waits. Accept or reject it first (AD-16).
    Busy {
        source: Source,
    },
    /// A part's feature graph is not allowed.
    BadPart {
        id: String,
        reason: &'static str,
    },
    /// A manufacturing target of `targets.lock` is not allowed (F-800).
    BadTarget {
        name: String,
        reason: &'static str,
    },
    /// A print record of `prints.jsonl` is not allowed (F-903).
    BadPrint {
        id: u64,
        reason: &'static str,
    },
    /// There is no open workspace to stage into, accept or reject.
    NoWorkspace,
    /// The command was based on an older revision than the current one.
    Stale {
        based_on: u64,
        current: u64,
    },
    NothingToUndo,
    NothingToRedo,
    /// The savepoint is not in the open workspace.
    UnknownSavepoint,
    /// The journal could not record the transaction, so it was not applied
    /// (NF-08).
    Journal {
        message: String,
    },
    /// A feature of a part's graph cannot be rebuilt as written: `field`
    /// names the input, such as `distance` or `entities[2].line.from`
    /// (Appendix B, section 6).
    Feature {
        part: String,
        feature: String,
        field: String,
        message: String,
    },
    /// A face reference names faces that do not exist at its feature: the
    /// feature that makes them is suppressed (Appendix B, section 5.4). The
    /// tool error is `REF_NOT_FOUND`.
    Reference {
        part: String,
        feature: String,
        field: String,
        reference: String,
        message: String,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse { at, message } => write!(f, "{message} (at character {})", at + 1),
            Self::BadName { name, reason } => {
                write!(f, "{name:?} cannot be a parameter name: {reason}")
            }
            Self::UnknownName { name } => write!(f, "there is no parameter named {name:?}"),
            Self::UnitMismatch { op, left, right } => {
                write!(
                    f,
                    "{op} needs the same units on both sides, not {left} and {right}"
                )
            }
            Self::WrongDimension { expected, found } => {
                write!(f, "this needs {expected}, but the value is {found}")
            }
            Self::WrongArguments { function, message } => write!(f, "{function}(): {message}"),
            Self::DivisionByZero => write!(f, "the expression divides by zero"),
            Self::NotFinite => write!(f, "the result is not a finite number"),
            Self::PowerOutOfRange => write!(f, "the unit power is out of range"),
            Self::Cycle { path } => {
                write!(f, "parameters depend on each other: {}", path.join(" → "))
            }
            Self::Upstream { failed } => write!(f, "it uses {failed:?}, which has an error"),
            Self::Busy { source } => {
                let what = match source {
                    Source::AiTurn => "an AI turn",
                    Source::Script => "a script",
                    Source::McpClient => "an MCP client",
                    Source::Recovery => "a recovery",
                    Source::Hand => "an edit",
                };
                write!(
                    f,
                    "{what} is open: stop it, or accept or reject its preview first"
                )
            }
            Self::BadPart { id, reason } => write!(f, "part {id:?}: {reason}"),
            Self::BadTarget { name, reason } => write!(f, "target {name:?}: {reason}"),
            Self::BadPrint { id, reason } => write!(f, "print record {id}: {reason}"),
            Self::NoWorkspace => write!(f, "nothing is staged"),
            Self::Stale { based_on, current } => write!(
                f,
                "the change was made on revision {based_on}, but the model is at {current} now"
            ),
            Self::NothingToUndo => write!(f, "there is nothing to undo"),
            Self::NothingToRedo => write!(f, "there is nothing to redo"),
            Self::UnknownSavepoint => write!(f, "that savepoint is not in the open workspace"),
            Self::Feature {
                part,
                feature,
                field,
                message,
            } => {
                write!(f, "part {part:?}")?;
                if !feature.is_empty() {
                    write!(f, ", feature {feature:?}")?;
                }
                if !field.is_empty() {
                    write!(f, ", {field}")?;
                }
                write!(f, ": {message}")
            }
            Self::Reference {
                part,
                feature,
                field,
                reference,
                message,
            } => write!(
                f,
                "part {part:?}, feature {feature:?}, {field}: {reference:?}: {message}"
            ),
            Self::Journal { message } => {
                write!(
                    f,
                    "the change was not saved to the journal, so it was not made: {message}"
                )
            }
        }
    }
}

impl std::error::Error for Error {}

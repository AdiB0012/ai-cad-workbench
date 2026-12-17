//! The one error type of `acw-core` (.claude/rules/rust.md).
//!
//! Messages are plain English. They reach the user through guided recovery
//! (F-214), so each one says what is wrong and where.

use std::fmt;

use crate::units::Dimension;

/// Everything that can go wrong with a parameter or an expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The text is not a valid expression. `at` is a byte offset into it.
    Parse { at: usize, message: String },
    /// A parameter name is not allowed.
    BadName { name: String, reason: &'static str },
    /// An expression names a parameter that does not exist.
    UnknownName { name: String },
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
    Cycle { path: Vec<String> },
    /// A parameter depends on another parameter that has an error.
    Upstream { failed: String },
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
        }
    }
}

impl std::error::Error for Error {}

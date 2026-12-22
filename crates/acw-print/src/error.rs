//! The one error type of `acw-print` (.claude/rules/rust.md).

use std::fmt;

/// Everything that can go wrong reading a printer profile or a
/// manufacturing target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The profile's TOML does not parse, or lacks a field.
    Parse { profile: String, message: String },
    /// The profile parses, but a value in it is not allowed.
    Invalid { profile: String, message: String },
    /// A choice of a target does not fit: a printer, nozzle, plate or
    /// material the catalog does not have, or one the printer does not
    /// take. `field` names the choice, as `set_target` names its input.
    Choice { field: String, message: String },
    /// A pinned target breaks a rule, such as a fit table of another
    /// material (F-800, AD-13).
    Target { target: String, message: String },
    /// The rules engine's data could not be read.
    Rules(acw_rules::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse { profile, message } => {
                write!(f, "printer profile {profile} does not parse: {message}")
            }
            Self::Invalid { profile, message } => {
                write!(f, "printer profile {profile}: {message}")
            }
            Self::Choice { message, .. } => f.write_str(message),
            Self::Target { target, message } => write!(f, "target {target}: {message}"),
            Self::Rules(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

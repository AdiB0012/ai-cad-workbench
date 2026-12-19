//! The one error type of `acw-print` (.claude/rules/rust.md).

use std::fmt;

/// Everything that can go wrong reading a printer profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The profile's TOML does not parse, or lacks a field.
    Parse { profile: String, message: String },
    /// The profile parses, but a value in it is not allowed.
    Invalid { profile: String, message: String },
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
        }
    }
}

impl std::error::Error for Error {}

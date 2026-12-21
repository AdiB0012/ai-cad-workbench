//! The one error type of `acw-rules` (.claude/rules/rust.md).

use std::fmt;

/// Everything that can go wrong reading the rules engine's data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// A material's TOML does not parse, or lacks a field.
    MaterialParse { material: String, message: String },
    /// A material parses, but a value in it is not allowed.
    Material { material: String, message: String },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MaterialParse { material, message } => {
                write!(f, "material {material} does not parse: {message}")
            }
            Self::Material { material, message } => write!(f, "material {material}: {message}"),
        }
    }
}

impl std::error::Error for Error {}

//! The one error type of `acw-rules` (.claude/rules/rust.md).

use std::fmt;

/// Everything that can go wrong reading the rules engine's data or
/// computing from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// A material's TOML does not parse, or lacks a field.
    MaterialParse { material: String, message: String },
    /// A material parses, but a value in it is not allowed.
    Material { material: String, message: String },
    /// A fit table, or a file of default tables, does not parse or holds
    /// a value that is not allowed.
    FitTable { table: String, message: String },
    /// A fit-test coupon report cannot give a fit table.
    Calibration { table: String, message: String },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MaterialParse { material, message } => {
                write!(f, "material {material} does not parse: {message}")
            }
            Self::Material { material, message } => write!(f, "material {material}: {message}"),
            Self::FitTable { table, message } => write!(f, "fit table {table}: {message}"),
            Self::Calibration { table, message } => {
                write!(f, "calibration of {table}: {message}")
            }
        }
    }
}

impl std::error::Error for Error {}

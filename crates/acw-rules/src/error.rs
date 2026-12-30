//! The one error type of `acw-rules` (.claude/rules/rust.md).

use std::fmt;

use crate::fit::Refusal;

/// Everything that can go wrong reading the rules engine's data or
/// computing from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// A material's TOML does not parse, or lacks a field.
    MaterialParse { material: String, message: String },
    /// A material parses, but a value in it is not allowed.
    Material { material: String, message: String },
    /// A component's spec does not parse as TOML, or holds a field the
    /// spec does not know. `component` names it, such as its file name.
    ComponentParse { component: String, message: String },
    /// A component's spec parses, but a value in it is not allowed.
    Component { component: String, message: String },
    /// A fit table, or a file of default tables, does not parse or holds
    /// a value that is not allowed.
    FitTable { table: String, message: String },
    /// A fit-test coupon report cannot give a fit table. `refusal` is the
    /// reason the window words.
    Calibration {
        table: String,
        refusal: Refusal,
        message: String,
    },
    /// A table of standard parts does not parse, or holds a value that is
    /// not allowed.
    StandardPart { table: String, message: String },
    /// The rules of the printability checks do not parse, or hold a value
    /// that is not allowed.
    Printability { file: String, message: String },
    /// The data of the snap fits' strain limits does not parse, or holds a
    /// value that is not allowed.
    SnapFit { file: String, message: String },
    /// What the filaments stand does not parse, or holds a value that is not
    /// allowed (ACW-155).
    Filament { file: String, message: String },
    /// The answers to a print that went wrong do not parse, or break a rule
    /// (F-907).
    PrintFailures { file: String, message: String },
    /// No standard part of this kind has this size. `known` lists the
    /// sizes there are.
    UnknownSize {
        kind: String,
        size: String,
        known: String,
    },
    /// The tables give no shoulder for this bearing, so it has no seat.
    /// `seated` lists the bearings that have one.
    NoSeat { bearing: String, seated: String },
    /// A joint's female end, or a snap fit's catch, grows by a fit table's
    /// clearance, and none was given. `what` names the end, such as a pin's
    /// hole.
    NoFitTable { what: String },
    /// A joint's or a snap fit's layout cannot be built: the message says
    /// why.
    Joint { message: String },
    /// A gear or a gear pair cannot be made (F-410): the message says why,
    /// and `field` which of the values asked for is wrong, by the name the
    /// feature graph and `gear_mesh` give it.
    Gear {
        field: &'static str,
        message: String,
    },
    /// A steering cannot be made (F-412): the message says why, and `field`
    /// which of the values asked for is wrong, by the name `set_steering`
    /// gives it. `lock` is what would do where the lock is what is wrong.
    Steering {
        field: &'static str,
        message: String,
        lock: Option<Lock>,
    },
    /// The app's letters do not read: a broken build (ACW-99).
    Lettering { message: String },
    /// A text cannot be drawn: the message says why.
    Text { message: String },
    /// The user's report of how a printed part fits cannot give a
    /// correction: the message says why (F-904).
    Feedback { message: String },
    /// A part's mass properties cannot be estimated from these values.
    Mass { message: String },
}

/// The nearest lock of the front wheels that a steering can have, in degrees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lock {
    AtLeast(String),
    AtMost(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MaterialParse { material, message } => {
                write!(f, "material {material} does not parse: {message}")
            }
            Self::Material { material, message } => write!(f, "material {material}: {message}"),
            Self::ComponentParse { component, message } => {
                write!(f, "component {component} does not parse: {message}")
            }
            Self::Component { component, message } => {
                write!(f, "component {component}: {message}")
            }
            Self::FitTable { table, message } => write!(f, "fit table {table}: {message}"),
            Self::Calibration { table, message, .. } => {
                write!(f, "calibration of {table}: {message}")
            }
            Self::StandardPart { table, message } => {
                write!(f, "standard parts {table}: {message}")
            }
            Self::Printability { file, message } => {
                write!(f, "printability rules {file}: {message}")
            }
            Self::SnapFit { file, message } => write!(f, "snap fit data {file}: {message}"),
            Self::Filament { file, message } => write!(f, "filament data {file}: {message}"),
            Self::PrintFailures { file, message } => {
                write!(f, "print failure data {file}: {message}")
            }
            Self::UnknownSize { kind, size, known } => {
                write!(f, "there is no {kind} {size:?}; the sizes are {known}")
            }
            Self::NoSeat { bearing, seated } => write!(
                f,
                "the tables give no shoulder for bearing {bearing}, so it has no seat; \
                 the bearings with a seat are {seated}"
            ),
            Self::Lettering { message } => write!(f, "lettering: {message}"),
            Self::Joint { message }
            | Self::Gear { message, .. }
            | Self::Steering { message, .. }
            | Self::Text { message }
            | Self::Feedback { message } => f.write_str(message),
            Self::NoFitTable { what } => {
                write!(
                    f,
                    "{what} grows by a fit table's clearance, and there is no table"
                )
            }
            Self::Mass { message } => write!(f, "mass properties: {message}"),
        }
    }
}

impl std::error::Error for Error {}

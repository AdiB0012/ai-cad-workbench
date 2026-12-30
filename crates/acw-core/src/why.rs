//! Why a typed value is refused, as data (F-107, NF-19).
//!
//! An [`Error`] says it in English, for the assistant and the logs. The
//! window says it in the user's language, so it gets the reason in parts and
//! never reads it out of the message.

use acw_rules::error::Lock;
use serde::Serialize;

use crate::error::Error;
use crate::graph::Traced;
use crate::units::Dimension;

/// What is wrong with a value. A number is written as the core reads it, in
/// millimetres or degrees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Why {
    /// A length that must be above zero is `value`, in mm.
    NotAboveZero { value: String },
    /// An angle that must be above 0 and at most 360 deg is `value`.
    NotATurn { value: String },
    /// A count is `value`, which is no whole number of 1 or more.
    NotACount { value: String },
    /// A polygon cannot have that many sides.
    NotSides { least: u32, most: u32 },
    /// A length is not between `least` and `most`, in mm.
    OutOfRange { least: String, most: String },
    /// An angle is not between `least` and `most` degrees.
    AngleOutOfRange { least: String, most: String },
    /// A ready-made part is not drawn for a steering whose `angle`, such as
    /// its `caster`, is not between `least` and `most` degrees (F-412).
    LeansTooFar {
        angle: String,
        least: String,
        most: String,
    },
    /// A corner radius does not fit its rectangle; `largest` does, in mm.
    RadiusTooLarge { largest: String },
    /// A wing's number is no NACA four-digit profile.
    NotAProfile,
    /// The text is no value and no expression.
    NotReadable,
    /// The expression names a parameter that does not exist.
    NoParameter { name: String },
    /// The value has the wrong unit for its place, which takes `needs`.
    WrongUnit { needs: Needs },
    /// The expression adds or compares values with different units.
    MixedUnits,
    /// A function got the wrong number or kind of values.
    BadArguments { function: String },
    /// A steering cannot turn its wheels that far; `largest` degrees is the
    /// most (F-412).
    LockTooLarge { largest: String },
    /// A front wheel turns by `smallest` degrees at least.
    LockTooSmall { smallest: String },
    /// No steering has these sizes.
    NoSteering,
    /// No number comes out, as after a division by zero.
    NoNumber,
    /// The parameters of `names` depend on each other, in a loop.
    Loop { names: Vec<String> },
    /// A field that takes one of a few words got another one.
    NotAChoice { choices: Vec<String> },
    /// The project has a parameter `name` that is not to be written over.
    Taken { name: String },
    /// It uses a parameter that has an error itself.
    Upstream { name: String },
    /// The build plate has no free place for the piece (F-511).
    PlateFull { plate: u32 },
    /// The part has no place on an empty plate of its printer, as it lies.
    FitsNoPlate,
    /// The build plate is locked.
    PlateLocked { plate: u32 },
    /// A body over a model has nothing to follow at `at` mm along the axis
    /// `along`: the model has no piece there that is `detail` mm thick (F-704).
    NothingThere {
        along: String,
        at: String,
        detail: String,
    },
    /// The body has no flat underside at `at`: the model stays above `level`.
    NoUnderside {
        along: String,
        at: String,
        level: String,
    },
    /// The body bends too tightly at `at` for a wall of `wall` mm. It bends
    /// less with a smallest detail above `detail` mm.
    TooTight {
        along: String,
        at: String,
        wall: String,
        detail: String,
    },
    /// The part is the mirror image of `original` and has its features from
    /// there (F-101).
    Follows { original: String },
    /// The part is a piece of `whole` and has its shape from there (F-803).
    PieceOf { whole: String },
    /// The part is printed as these pieces and not as itself.
    InPieces { pieces: Vec<String> },
    /// The part has a way to lie on the plate in one piece.
    FitsWhole,
    /// No cut leaves the part in pieces that fit and hold together.
    NoCut,
    /// The cut meets nothing of the part.
    CutMisses,
    /// The cut leaves a piece in lumps that nothing holds together.
    CutLoose,
    /// With the change the cuts of the part leave `piece` empty, or in lumps.
    CutsNoMore { piece: String },
    /// The part or the place `image` is its mirror image, and would have
    /// nothing to follow.
    HasImage { image: String },
    /// The part stands on both sides already, at two places.
    BothSides { first: String, second: String },
    /// The part stands at `place`, in the mirror image of the place `other`,
    /// and an image of an image is none.
    StillMirrored { place: String, other: String },
    /// A part stands at `place`, mirrored across the plane.
    MirroredAcross { place: String },
    /// The feature lies where the interface or the component `other` does,
    /// and no reference says where that is on the other side.
    LiesWith { other: String },
    /// A line for this edge of a body is traced in another view.
    OtherView { needs: View },
    /// A traced line turns round between two of its points, counted from 1
    /// along the body.
    TurnsRound { first: usize, second: usize },
    /// Half the outline in the front view does not start and end in the
    /// middle, or runs over to the other side.
    NotFromTheMiddle,
    /// No line says where this edge of the body runs.
    NoLine { edge: Traced },
    /// Several lines trace the same edge, and the call names none of them.
    SeveralLines { edge: Traced, lines: String },
    /// The traced lines do not run side by side anywhere.
    NoSharedStretch,
    /// Between the traced lines at `at` there is less than `least` mm.
    LinesTooClose {
        along: String,
        at: String,
        least: String,
    },
    /// The two lines for the sides lie on the same side.
    SameSide { first: String, second: String },
    /// A line drawn anew ends before a section of the body along it.
    SectionBeyond { section: String },
}

/// How one looks at a body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    Side,
    Top,
    Front,
}

/// What a place takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Needs {
    Length,
    Angle,
    /// A number without a unit.
    Number,
}

impl Why {
    /// What an expression's error says about the value it was typed for.
    /// `None` for an error that is about no value.
    pub fn of(err: &Error) -> Option<Self> {
        Some(match err {
            Error::Feature { why, .. }
            | Error::Skeleton { why, .. }
            | Error::Interface { why, .. }
            | Error::Placement { why, .. }
            | Error::Joint { why, .. } => return why.as_deref().cloned(),
            Error::Parse { .. } => Self::NotReadable,
            Error::UnknownName { name } => Self::NoParameter { name: name.clone() },
            Error::UnitMismatch { .. } => Self::MixedUnits,
            Error::WrongDimension { expected, .. } => Self::WrongUnit {
                needs: match *expected {
                    Dimension::LENGTH => Needs::Length,
                    Dimension::ANGLE => Needs::Angle,
                    Dimension::NONE => Needs::Number,
                    _ => return None,
                },
            },
            Error::WrongArguments { function, .. } => Self::BadArguments {
                function: (*function).to_string(),
            },
            Error::Steering(why) => match &**why {
                acw_rules::Error::Steering {
                    lock: Some(lock), ..
                } => match lock.clone() {
                    Lock::AtMost(largest) => Self::LockTooLarge { largest },
                    Lock::AtLeast(smallest) => Self::LockTooSmall { smallest },
                },
                _ => Self::NoSteering,
            },
            Error::DivisionByZero | Error::NotFinite | Error::PowerOutOfRange => Self::NoNumber,
            Error::Cycle { path } => Self::Loop {
                names: path.clone(),
            },
            Error::Follows { original, .. } => Self::Follows {
                original: original.clone(),
            },
            Error::Upstream { failed } => Self::Upstream {
                name: failed.clone(),
            },
            _ => return None,
        })
    }
}

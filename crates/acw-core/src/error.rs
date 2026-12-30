//! The one error type of `acw-core` (.claude/rules/rust.md).
//!
//! Messages are plain English. They reach the user through guided recovery
//! (F-214), so each one says what is wrong and where.

use std::fmt;

use crate::transaction::Source;
use crate::units::Dimension;
use crate::why::Why;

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
    /// A steering of these sizes cannot be made (F-412): the rules engine
    /// says why.
    Steering(Box<acw_rules::Error>),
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
    /// A part that is the mirror image of another one was given features of
    /// its own.
    Follows {
        part: String,
        original: String,
    },
    /// A piece of a split part was given other features than the whole
    /// part's (F-803).
    Piece {
        part: String,
        whole: String,
    },
    /// A part and a piece of it would each have a feature of one id.
    PieceHas {
        piece: String,
        whole: String,
        feature: String,
    },
    /// A manufacturing target of `targets.lock` is not allowed (F-800).
    BadTarget {
        name: String,
        reason: &'static str,
    },
    /// A component of `components.lock` is not allowed (F-402).
    BadComponent {
        id: String,
        reason: &'static str,
    },
    /// A print record of `prints.jsonl` is not allowed (F-903).
    BadPrint {
        id: u64,
        reason: &'static str,
    },
    /// An element of the skeleton is not allowed (F-117).
    BadElement {
        name: String,
        reason: &'static str,
    },
    /// A placement of a part is not allowed (F-111).
    BadPlacement {
        id: String,
        reason: &'static str,
    },
    /// An interface is not allowed (F-118).
    BadInterface {
        name: String,
        reason: String,
    },
    /// A moving joint is not allowed (F-111).
    BadJoint {
        name: String,
        reason: String,
    },
    /// A cable is not allowed (F-406).
    BadCable {
        name: String,
        reason: String,
    },
    /// The air asked for between the placed parts is no length above zero
    /// (F-112).
    BadClearance,
    /// The project plan of `plan.json` is not allowed (F-901).
    BadPlan {
        reason: String,
    },
    /// The layout of `layout.json` is not allowed (F-413).
    BadLayout {
        reason: String,
    },
    /// The project's scale is out of range (F-103).
    BadScale,
    /// What `references.lock` would hold of a file is not allowed (F-709).
    BadReference {
        reason: &'static str,
    },
    /// A blueprint of `blueprints.json` is not allowed (F-704).
    BadBlueprint {
        id: String,
        reason: &'static str,
    },
    /// The decisions of `decisions.json` are not allowed (F-212).
    BadDecisions {
        reason: String,
    },
    /// The prices of `prices.json` are not allowed (F-409).
    BadPrices {
        reason: String,
    },
    /// The build plates of `plates.json` are not allowed (F-511).
    BadPlates {
        reason: String,
    },
    /// The variants of `variants.json` are not allowed (F-114).
    BadVariants {
        reason: String,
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
        /// The value is wrong as it stands there, whatever the rest of the
        /// model is: an angle for a length, zero typed for a thickness, a
        /// screw size or a sketch that does not exist. Only another value
        /// mends it, so a refused edit that wrote it starts no search for
        /// fixes (F-107, F-214).
        slip: bool,
        /// What is wrong with the value, for the window to say in the
        /// user's language. `None` where only `message` says it.
        why: Option<Box<Why>>,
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
    /// An element of the skeleton does not resolve to numbers: `field`
    /// names the input, such as `through[1]` (F-117).
    Skeleton {
        name: String,
        field: String,
        message: String,
        /// The same as data, for the window to word (NF-19).
        why: Option<Box<Why>>,
    },
    /// An interface does not resolve as written: `field` names the input,
    /// such as `holes[1].at[0]` (F-118).
    Interface {
        name: String,
        field: String,
        message: String,
        /// The element of the skeleton it lies on, when that is not there:
        /// `REF_NOT_FOUND`.
        gone: Option<String>,
        /// The same as data, for the window to word (NF-19).
        why: Option<Box<Why>>,
    },
    /// A placement does not resolve as written: `field` names the input,
    /// such as `offset[1]` (F-111).
    Placement {
        id: String,
        part: String,
        field: String,
        message: String,
        /// The same as data, for the window to word (NF-19).
        why: Option<Box<Why>>,
    },
    /// The element or the face a placement names cannot be used. The part
    /// is then placed nowhere, never at the nearest place (F-106).
    PlacementReference {
        id: String,
        part: String,
        reference: String,
        fault: Fault,
        message: String,
    },
    /// A moving joint does not resolve as written: `field` names the input,
    /// such as `lowest` (F-111). `part` is the part it moves, if there is
    /// one.
    Joint {
        name: String,
        part: Option<String>,
        field: String,
        message: String,
        /// The same as data, for the window to word (NF-19).
        why: Option<Box<Why>>,
    },
    /// A place, an element, an interface or a face a moving joint names
    /// cannot be used. The joint then moves nothing (F-106).
    JointReference {
        name: String,
        /// A boxed one, or an error would be larger than it should be.
        part: Option<Box<str>>,
        field: &'static str,
        reference: String,
        fault: Fault,
        message: String,
    },
}

/// What is wrong with a name a placement or a moving joint uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// The skeleton has no such element: `REF_NOT_FOUND`.
    NoElement,
    /// The project has no such interface: `REF_NOT_FOUND`.
    NoInterface,
    /// No part stands at a place of this name: `REF_NOT_FOUND`.
    NoPlace,
    /// No part stands at the place a mirrored one mirrors: `REF_NOT_FOUND`.
    Mirrored,
    /// The skeleton has no such plane to mirror across: `REF_NOT_FOUND`.
    Across,
    /// The part has no such face: `REF_NOT_FOUND`.
    NoFace,
    /// The name stands for several faces: `REF_AMBIGUOUS`.
    SeveralFaces,
}

impl Fault {
    /// The input of a placement that holds the name.
    pub fn field(self) -> &'static str {
        match self {
            Self::NoElement => "on.skeleton",
            Self::NoInterface => "on.interface",
            Self::NoPlace => "place",
            Self::Mirrored => "on.mirrored",
            Self::Across => "on.across",
            Self::NoFace | Self::SeveralFaces => "anchor.face",
        }
    }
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
            Self::Steering(why) => write!(f, "{why}"),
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
            Self::Follows { part, original } => write!(
                f,
                "part {part:?} is the mirror image of {original:?} and follows it: change \
                 {original:?}, or let {part:?} go its own way first"
            ),
            Self::Piece { part, whole } => write!(
                f,
                "part {part:?} is a piece of {whole:?} and takes its shape from there: change \
                 {whole:?}"
            ),
            Self::PieceHas {
                piece,
                whole,
                feature,
            } => write!(
                f,
                "{piece:?}, a piece of {whole:?}, has a feature {feature:?} of its own; pick \
                 another id"
            ),
            Self::BadTarget { name, reason } => write!(f, "target {name:?}: {reason}"),
            Self::BadComponent { id, reason } => write!(f, "component {id:?}: {reason}"),
            Self::BadPrint { id, reason } => write!(f, "print record {id}: {reason}"),
            Self::BadElement { name, reason } => write!(f, "skeleton element {name:?}: {reason}"),
            Self::BadPlacement { id, reason } => write!(f, "placement {id:?}: {reason}"),
            Self::BadInterface { name, reason } => write!(f, "interface {name:?}: {reason}"),
            Self::BadJoint { name, reason } => write!(f, "moving joint {name:?}: {reason}"),
            Self::BadCable { name, reason } => write!(f, "cable {name:?}: {reason}"),
            Self::BadClearance => {
                write!(f, "the clearance between parts is a length above 0 mm")
            }
            Self::BadPlan { reason } => write!(f, "the project plan cannot be kept: {reason}"),
            Self::BadLayout { reason } => {
                write!(f, "the project's layout cannot be kept: {reason}")
            }
            Self::BadScale => write!(f, "a project's scale is 1:1000 to 100:1"),
            Self::BadReference { reason } => write!(f, "a reference file: {reason}"),
            Self::BadBlueprint { id, reason } => write!(f, "blueprint {id:?}: {reason}"),
            Self::BadDecisions { reason } => {
                write!(f, "the project's decisions cannot be kept: {reason}")
            }
            Self::BadPrices { reason } => write!(f, "the prices cannot be kept: {reason}"),
            Self::BadPlates { reason } => write!(f, "the plates cannot be kept: {reason}"),
            Self::BadVariants { reason } => write!(f, "the variants cannot be kept: {reason}"),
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
                ..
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
            Self::Skeleton {
                name,
                field,
                message,
                ..
            } => write!(f, "skeleton element {name:?}, {field}: {message}"),
            Self::Interface {
                name,
                field,
                message,
                ..
            } => write!(f, "interface {name:?}, {field}: {message}"),
            Self::Placement {
                id,
                part,
                field,
                message,
                ..
            } => write!(f, "placement {id:?} of part {part:?}, {field}: {message}"),
            Self::PlacementReference {
                id,
                part,
                reference,
                message,
                ..
            } => write!(
                f,
                "placement {id:?} of part {part:?} on {reference:?}: {message}"
            ),
            Self::Joint {
                name,
                field,
                message,
                ..
            } => write!(f, "moving joint {name:?}, {field}: {message}"),
            Self::JointReference {
                name,
                reference,
                message,
                ..
            } => write!(f, "moving joint {name:?} at {reference:?}: {message}"),
            Self::Journal { message } => {
                write!(
                    f,
                    "the change was not saved to the journal, so it was not made: {message}"
                )
            }
        }
    }
}

impl Error {
    /// The same error with its reason as data, when it is one of a feature.
    #[must_use]
    pub(crate) fn because(mut self, reason: Why) -> Self {
        if let Self::Feature { why, .. } = &mut self {
            *why = Some(Box::new(reason));
        }
        self
    }
}

impl std::error::Error for Error {}

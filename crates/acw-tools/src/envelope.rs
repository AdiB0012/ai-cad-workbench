//! The one result shape every tool returns (architecture, "Result shape").

use serde::Serialize;
use serde_json::{Map, Value};

use crate::error::ToolError;
use crate::swap::SwapAt;

/// A warning that does not stop the call, such as `FIT_UNCALIBRATED`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Warning {
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feature: Option<String>,
    /// The face name the warning is about, as for an error.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// How far something is off, in mm, where one length says it: how much
    /// too long a screw is, or how wide a hole.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl Warning {
    pub fn new(code: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            part: None,
            feature: None,
            reference: None,
            mm: None,
            message: None,
        }
    }

    pub fn in_part(mut self, part: impl Into<String>) -> Self {
        self.part = Some(part.into());
        self
    }

    pub fn at_feature(mut self, feature: impl Into<String>) -> Self {
        self.feature = Some(feature.into());
        self
    }

    pub fn at_reference(mut self, reference: impl Into<String>) -> Self {
        self.reference = Some(reference.into());
        self
    }

    pub fn of(mut self, mm: f64) -> Self {
        self.mm = Some((mm * 100.0).round() / 100.0);
        self
    }

    pub fn saying(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }
}

/// A feature whose measurements come from the rebuild that checks the
/// change: its part's volume and box, and the faces it made (Appendix A,
/// 2.2). The core proposes the change; the geometry worker measures it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeatureAt {
    pub part: String,
    pub feature: String,
    /// `faces_made` lists every name new to the part, not only the
    /// feature's: an edit of a sketch makes its names in the features that
    /// use the sketch.
    pub whole_part: bool,
    /// Only `faces_made` is measured. A standard part is in no body, so the
    /// part's size says nothing about it, and the part may have no body yet
    /// (F-401).
    pub faces_only: bool,
}

/// A place whose part stands elsewhere, or otherwise turned, after a
/// change that keeps what the part is (F-119). The rebuild gate finds them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Moved {
    /// The placement's id, such as `wheel_fl`.
    pub place: String,
    pub part: String,
}

/// What an executor returns when a call works.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Outcome {
    /// The proposed change set. None for `read` and `io` tools. Tools
    /// propose; only the transaction manager commits (F-105).
    pub change: Option<Value>,
    /// The measurements the tool's result schema names, with units in
    /// their field names.
    pub measure: Map<String, Value>,
    pub warnings: Vec<Warning>,
    /// What went along with a component put in the place of another, a line
    /// each: a parameter, or a feature as `part/feature`, and what it has
    /// now (F-405).
    pub followed: Vec<String>,
    /// The parts the call changes or reads.
    pub affected: Vec<String>,
    /// Set when the measurements come from the rebuild: the command path
    /// fills them in once the change has passed the rebuild gate.
    pub measure_from: Option<FeatureAt>,
    /// Set to a placement's id when the measurements say where its part
    /// stands: that needs the part's rebuild, so the command path fills them
    /// in as it does for `measure_from`.
    pub measure_place: Option<String>,
    /// Set to a moving joint's name when the measurements say where it is, for
    /// the same reason.
    pub measure_joint: Option<String>,
    /// Set when the call put one component in the place of another: what of
    /// the project no longer fits is measured on the rebuilt parts, so the
    /// command path says it (F-405).
    pub swapped: Option<SwapAt>,
    /// The part the call lays on a face: the command path refuses the change
    /// when the part cannot lie there (F-506).
    pub lays: Option<String>,
    /// The change brings parts back as a kept version has them (F-114): one
    /// that does not rebuild comes back broken, as it was kept, with a
    /// `KEPT_BROKEN` warning.
    pub as_kept: bool,
    /// The result quotes text from outside: from an imported file, such as
    /// a printer profile read from a slicer. Once a turn has such a result,
    /// its `io` calls wait for the user's click (NF-12).
    pub quotes_outside_text: bool,
}

impl Outcome {
    /// An outcome whose measurements come from a typed value, so they have
    /// the shape the tool's result schema says. A value that does not
    /// serialise to an object is an executor bug: the outcome then carries
    /// no measurements and a `MEASURE_MISSING` warning, which Verify treats
    /// as an unmet assertion (AD-18).
    pub fn measured<M: Serialize>(measure: &M) -> Self {
        match serde_json::to_value(measure) {
            Ok(Value::Object(measure)) => Self {
                measure,
                ..Self::default()
            },
            Ok(_) | Err(_) => Self {
                warnings: vec![Warning::new("MEASURE_MISSING")],
                ..Self::default()
            },
        }
    }
}

/// The envelope: `ok`, `change`, `measure`, `warnings`, `affected`, `moves`
/// when the change moves parts, `followed` when it swaps a component, and
/// `error` when `ok` is false.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Envelope {
    pub ok: bool,
    pub change: Option<Value>,
    pub measure: Map<String, Value>,
    pub warnings: Vec<Warning>,
    /// Sorted, each part once, so the same call gives the same bytes
    /// (NF-09).
    pub affected: Vec<String>,
    /// The places the change moves, by id. Their parts stay what they are:
    /// none is rebuilt for it, and none gets a new version (F-119, AD-14).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<Moved>,
    /// What followed a component that another one took the place of, see
    /// [`Outcome::followed`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub followed: Vec<String>,
    /// The parts of `affected` that the change rebuilds: the others keep
    /// their shape, such as one that only moves with its interface. The
    /// window says so before Apply (F-119); not part of the result a model
    /// sees.
    #[serde(skip)]
    pub rebuilt: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ToolError>,
    /// The feature whose measurements the rebuild gives; not part of the
    /// result a caller sees.
    #[serde(skip)]
    pub measure_from: Option<FeatureAt>,
    /// The placement whose measurements the part's rebuild gives; not part
    /// of the result a caller sees.
    #[serde(skip)]
    pub measure_place: Option<String>,
    /// The moving joint whose measurements the part's rebuild gives; not part
    /// of the result a caller sees.
    #[serde(skip)]
    pub measure_joint: Option<String>,
    /// The component the call swapped, see [`Outcome::swapped`].
    #[serde(skip)]
    pub swapped: Option<SwapAt>,
    /// The part the call lays on a face, see [`Outcome::lays`].
    #[serde(skip)]
    pub lays: Option<String>,
    /// The call brings back a kept version, see [`Outcome::as_kept`].
    #[serde(skip)]
    pub as_kept: bool,
    /// The result, or its error, quotes text from outside (NF-12). The
    /// command path holds the turn to the gate's rule for outside text from
    /// here on; the caller never sees the flag.
    #[serde(skip)]
    pub quotes_outside_text: bool,
}

impl From<Result<Outcome, ToolError>> for Envelope {
    fn from(result: Result<Outcome, ToolError>) -> Self {
        match result {
            Ok(outcome) => {
                let mut affected = outcome.affected;
                affected.sort();
                affected.dedup();
                Self {
                    ok: true,
                    change: outcome.change,
                    measure: outcome.measure,
                    warnings: outcome.warnings,
                    affected,
                    moves: Vec::new(),
                    followed: outcome.followed,
                    rebuilt: Vec::new(),
                    error: None,
                    measure_from: outcome.measure_from,
                    measure_place: outcome.measure_place,
                    measure_joint: outcome.measure_joint,
                    swapped: outcome.swapped,
                    lays: outcome.lays,
                    as_kept: outcome.as_kept,
                    quotes_outside_text: outcome.quotes_outside_text,
                }
            }
            Err(error) => Self {
                ok: false,
                change: None,
                measure: Map::new(),
                warnings: Vec::new(),
                affected: error.part.iter().cloned().collect(),
                quotes_outside_text: error.quotes_outside_text,
                error: Some(error),
                moves: Vec::new(),
                followed: Vec::new(),
                rebuilt: Vec::new(),
                measure_from: None,
                measure_place: None,
                measure_joint: None,
                swapped: None,
                lays: None,
                as_kept: false,
            },
        }
    }
}

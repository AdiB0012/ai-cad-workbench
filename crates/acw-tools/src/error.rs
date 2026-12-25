//! The fixed error codes and the one error type of `acw-tools`
//! (architecture, "Error codes"; F-214).

use std::fmt;

use acw_core::Why;
use serde::Serialize;
use serde_json::Value;

use crate::recovery::Fix;

/// The failure codes every tool shares. No tool invents its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    InvalidInput,
    RefNotFound,
    RefAmbiguous,
    KernelFailed,
    CheckFailed,
    LimitExceeded,
    WorkerCrashed,
    Denied,
}

impl ErrorCode {
    pub const ALL: [ErrorCode; 8] = [
        Self::InvalidInput,
        Self::RefNotFound,
        Self::RefAmbiguous,
        Self::KernelFailed,
        Self::CheckFailed,
        Self::LimitExceeded,
        Self::WorkerCrashed,
        Self::Denied,
    ];

    /// The code as it appears in results, such as `INVALID_INPUT`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidInput => "INVALID_INPUT",
            Self::RefNotFound => "REF_NOT_FOUND",
            Self::RefAmbiguous => "REF_AMBIGUOUS",
            Self::KernelFailed => "KERNEL_FAILED",
            Self::CheckFailed => "CHECK_FAILED",
            Self::LimitExceeded => "LIMIT_EXCEEDED",
            Self::WorkerCrashed => "WORKER_CRASHED",
            Self::Denied => "DENIED",
        }
    }

    /// What the code means.
    pub fn meaning(self) -> &'static str {
        match self {
            Self::InvalidInput => "Schema, range or unit check failed before dispatch",
            Self::RefNotFound => "A named face or edge resolves to none",
            Self::RefAmbiguous => "A named face or edge resolves to several",
            Self::KernelFailed => "An OpenCascade operation failed at a named feature",
            Self::CheckFailed => "The rebuild worked but a size, clearance or print check failed",
            Self::LimitExceeded => "A turn budget or a worker time limit was reached",
            Self::WorkerCrashed => "The worker died; it restarts with the last committed state",
            Self::Denied => "Policy refused the call, e.g. an AI asking to start a print",
        }
    }

    /// The recovery the app offers.
    pub fn recovery(self) -> &'static str {
        match self {
            Self::InvalidInput => "Corrected input",
            Self::RefNotFound | Self::RefAmbiguous => "Re-pick the face, or remove the feature",
            Self::KernelFailed => "Smaller value, other feature order, remove the feature",
            Self::CheckFailed => "Fix suggestions or accept with a warning",
            Self::LimitExceeded => "Stop, or raise the limit",
            Self::WorkerCrashed => {
                "One automatic retry; after a second crash at the same feature, the fixes for KERNEL_FAILED"
            }
            Self::Denied => "None; the user acts",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The most fixes an error carries (F-214).
pub const MAX_FIXES: usize = 3;

/// A failed call. It names where it happened and carries up to
/// [`MAX_FIXES`] fixes. The details sit behind one box, so a `Result` that
/// carries a `ToolError` stays small. The fixes come from the core's own
/// trials ([`crate::recovery`]), never from the tool that failed.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(transparent)]
pub struct ToolError(Box<ErrorDetail>);

/// What a [`ToolError`] says; reach it through the error itself.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ErrorDetail {
    pub code: ErrorCode,
    pub message: String,
    /// The tool, as `name@version`, when the call got as far as naming one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feature: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// For `INVALID_INPUT`: the input field at fault, such as
    /// `at[1].at_mm`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// For a model: a right value for the place at fault, to copy. The user
    /// has no use for it, so no window shows it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub example: Option<Value>,
    pub fixes: Vec<Fix>,
    /// The message quotes text from outside, such as an imported printer's
    /// name (NF-12). It is never serialised: the command path reads it.
    #[serde(skip)]
    pub quotes_outside_text: bool,
    /// The value is wrong as it was typed, so only another value mends it:
    /// a refused edit then starts no search for fixes, whose only offer
    /// would be to remove the feature (F-107, F-214). It is never serialised.
    #[serde(skip)]
    pub slip: bool,
    /// The message without the ids of the place before it, where it has
    /// some: the window names the place itself (D-03). It is never
    /// serialised, so the assistant reads `message` alone.
    #[serde(skip)]
    pub bare: Option<String>,
    /// What is wrong with a value, as data: the window says it in the
    /// user's language (NF-19). It is never serialised.
    #[serde(skip)]
    pub why: Option<Why>,
}

impl std::ops::Deref for ToolError {
    type Target = ErrorDetail;
    fn deref(&self) -> &ErrorDetail {
        &self.0
    }
}

impl std::ops::DerefMut for ToolError {
    fn deref_mut(&mut self) -> &mut ErrorDetail {
        &mut self.0
    }
}

impl ToolError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self(Box::new(ErrorDetail {
            code,
            message: message.into(),
            tool: None,
            part: None,
            feature: None,
            reference: None,
            field: None,
            example: None,
            fixes: Vec::new(),
            quotes_outside_text: false,
            slip: false,
            bare: None,
            why: None,
        }))
    }

    pub fn invalid(field: impl Into<String>, message: impl Into<String>) -> Self {
        let mut err = Self::new(ErrorCode::InvalidInput, message);
        err.field = Some(field.into());
        err
    }

    /// The value of `field` is refused for `err`, an expression's error.
    pub fn invalid_value(field: impl Into<String>, err: &acw_core::Error) -> Self {
        let mut out = Self::invalid(field, err.to_string());
        out.why = Why::of(err);
        out
    }

    pub fn denied(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Denied, message)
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

    /// Mark the error as quoting text from outside, such as an imported
    /// printer's name (NF-12).
    pub fn quoting_outside_text(mut self) -> Self {
        self.quotes_outside_text = true;
        self
    }

    /// Add a fix. Past [`MAX_FIXES`] the fix is dropped: the first ones are
    /// the best.
    pub fn with_fix(mut self, fix: Fix) -> Self {
        if self.fixes.len() < MAX_FIXES {
            self.fixes.push(fix);
        }
        self
    }
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.code)?;
        let place: Vec<String> = [
            self.tool.as_deref(),
            self.part.as_deref(),
            self.feature.as_deref(),
            self.reference.as_deref(),
            self.field.as_deref(),
        ]
        .into_iter()
        .flatten()
        .map(str::to_string)
        .collect();
        if !place.is_empty() {
            write!(f, " at {}", place.join(" / "))?;
        }
        write!(f, ": {}", self.message)
    }
}

impl std::error::Error for ToolError {}

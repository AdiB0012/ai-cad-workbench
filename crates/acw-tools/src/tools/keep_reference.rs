//! `keep_reference@1`: a file the user brought into the project, with its
//! source and its license (F-700, F-709; Appendix A, 2.37).
//!
//! The app has read the file by then, and puts it in the project's
//! `references/` folder as it runs the call. `add_import`, `add_drawing` and
//! `set_blueprint` name the file by its hash.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::Text;

/// The most characters of a name, a source or a license.
const TEXT: usize = acw_core::reference::MAX_TEXT_CHARS;

/// A file in the examples: the SHA-256 of nothing anybody has.
pub(crate) const EXAMPLE_MODEL: &str =
    "3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855a.step";
pub(crate) const EXAMPLE_IMAGE: &str =
    "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeepReferenceInput {
    /// The file in references/: the SHA-256 of its bytes, and what it is.
    #[schemars(extend("pattern" = r"^[0-9a-f]{64}\.(step|stl|3mf|obj|svg|dxf|png|jpg|webp)$"))]
    pub file: String,
    /// What it was called when the user picked it.
    pub name: Text<1, TEXT>,
    #[schemars(extend("minimum" = 1, "maximum" = 67_108_864))]
    pub bytes: u64,
    /// An image's width and height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_px: Option<[u32; 2]>,
    /// Where the user got it. Left out: nobody said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Text<1, TEXT>>,
    /// Its license, in the user's words. Left out: nobody said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<Text<1, TEXT>>,
    /// Whether the license lets the user pass the file on.
    pub may_share: bool,
}

impl Validate for KeepReferenceInput {}

/// What `keep_reference@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReferenceMeasure {
    pub file: String,
    /// How many files the project holds now.
    pub file_count: usize,
}

pub struct KeepReference;

impl Tool for KeepReference {
    const SPEC: ToolSpec = ToolSpec {
        name: "keep_reference",
        version: 1,
        group: Group::Component,
        effect: Effect::Propose,
        risk: Risk::NeverAi,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "The user brings a file into the project, or says more of one it holds: its source, its license, and whether it may be passed on.",
        requirements: &["F-700", "F-709"],
        errors: &[ErrorCode::InvalidInput, ErrorCode::Denied],
    };
    type Input = KeepReferenceInput;
    type Measure = ReferenceMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "file": EXAMPLE_MODEL,
                "name": "motor.step",
                "bytes": 482_113,
                "source": "The maker's download page",
                "license": "For own use only",
                "may_share": false
            }),
            measure: json!({ "file": EXAMPLE_MODEL, "file_count": 1 }),
            warnings: vec![],
        }
    }
}

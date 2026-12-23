//! `report_fit@1`: the user says how a print fits, for each hole, seat or
//! joint (F-904, F-900).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

/// How a hole, a seat or a joint fits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Fit {
    /// It fits as the design means it to.
    Fits,
    /// The part that goes in does not, or only with too much force.
    TooTight,
    /// The part that goes in has play, or falls out.
    TooLoose,
}

impl From<Fit> for acw_core::prints::Verdict {
    fn from(fit: Fit) -> Self {
        match fit {
            Fit::Fits => Self::Fits,
            Fit::TooTight => Self::TooTight,
            Fit::TooLoose => Self::TooLoose,
        }
    }
}

impl From<acw_core::prints::Verdict> for Fit {
    fn from(fit: acw_core::prints::Verdict) -> Self {
        use acw_core::prints::Verdict;
        match fit {
            Verdict::Fits => Self::Fits,
            Verdict::TooTight => Self::TooTight,
            Verdict::TooLoose => Self::TooLoose,
        }
    }
}

/// How one feature of the print fits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FeatureFit {
    /// The hole, the seat, or the end of a joint that takes the other in:
    /// a pin's hole, a dovetail's slot, a snap fit's catch, a split joint's
    /// socket. The copies of a pattern or a mirror are reported with the
    /// feature they copy.
    pub feature: Id,
    pub fit: Fit,
    /// The size measured on the print, if known: a hole's or a seat's
    /// diameter, a nut pocket's width across flats, a slot's or a socket's
    /// width at its face, or a catch's width across the arm. None for the
    /// socket of a lap or a scarf, which has one wall only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub measured_mm: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReportFitInput {
    /// The print reported on, by its record's id in prints.jsonl.
    #[schemars(range(min = 1))]
    pub record: u64,
    /// Each feature reported now. What was reported on the print before
    /// stays for the others. An empty list says that a part without holes
    /// by kind and joints fits as a whole.
    pub fits: Vec<FeatureFit>,
}

impl Validate for ReportFitInput {
    fn validate(&self) -> Result<(), Problem> {
        for (i, fit) in self.fits.iter().enumerate() {
            if self.fits[..i].iter().any(|f| f.feature == fit.feature) {
                return Err(Problem::new(
                    format!("fits[{i}].feature"),
                    "a feature is reported once per call",
                ));
            }
            if fit
                .measured_mm
                .is_some_and(|mm| !mm.is_finite() || mm <= 0.0)
            {
                return Err(Problem::new(
                    format!("fits[{i}].measured_mm"),
                    "a measured size is above zero",
                ));
            }
        }
        Ok(())
    }
}

/// What `report_fit@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FitReportMeasure {
    pub record: u64,
    pub part: String,
    /// The version printed: the first digits of the part's geometry hash.
    pub version: String,
    /// All the user reported on the print so far.
    pub fits: Vec<FeatureFit>,
    /// The holes by kind and joints the print shows and the user has not
    /// reported on yet.
    pub not_reported: Vec<String>,
    /// The part is Fit confirmed: the print is of the part as it is now,
    /// every one of them is reported, and everything reported fits.
    pub confirmed: bool,
}

pub struct ReportFit;

impl Tool for ReportFit {
    const SPEC: ToolSpec = ToolSpec {
        name: "report_fit",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        risk: Risk::NeverAi,
        executor: &[Runs::Core, Runs::Rules],
        fit_critical: false,
        summary: "The user reports for each hole, seat or joint of a print: fits, too tight or too loose, with the measured size if known.",
        requirements: &["F-904", "F-900"],
        errors: &[ErrorCode::InvalidInput, ErrorCode::Denied],
    };
    type Input = ReportFitInput;
    type Measure = FitReportMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "record": 3,
                "fits": [
                    { "feature": "inserts", "fit": "too_tight", "measured_mm": 3.9 },
                    { "feature": "bearing_seat", "fit": "fits" }
                ]
            }),
            measure: json!({
                "record": 3,
                "part": "motor_mount",
                "version": "1a2b3c4d",
                "fits": [
                    { "feature": "inserts", "fit": "too_tight", "measured_mm": 3.9 },
                    { "feature": "bearing_seat", "fit": "fits" }
                ],
                "not_reported": ["screw_holes"],
                "confirmed": false
            }),
            warnings: vec![],
        }
    }
}

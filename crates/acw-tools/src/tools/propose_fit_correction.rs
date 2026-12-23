//! `propose_fit_correction@1`: from what the user reported on a part's
//! prints, a change to the part's own fits or to the fit table, with the
//! parts a table change affects (F-904, F-501).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::tools::apply_calibration::SizeMeasure;
use crate::tools::report_fit::Fit;
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProposeFitCorrectionInput {
    /// The printed part whose reports are turned into a correction.
    pub part: Id,
}

impl Validate for ProposeFitCorrectionInput {}

/// Where a correction goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum CorrectionPlace {
    /// Into this part's own features: the change the call stages.
    ThisPart,
    /// Into the fit table, for every part that uses it: the user's click
    /// in the window.
    FitTable,
}

/// The correction of one feature.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FeatureCorrection {
    pub feature: String,
    /// What the user reported, on which print.
    pub fit: Fit,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured_mm: Option<f64>,
    pub record: u64,
    /// The value its fit rests on: press, sliding, loose or hole_shrink.
    pub value: String,
    /// That value for this feature before and after, in mm per side.
    pub was_per_side_mm: f64,
    pub now_per_side_mm: f64,
    /// The size it is drawn at before and after.
    pub was_mm: f64,
    pub now_mm: f64,
}

/// One value of a fit table, in mm per side.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ValueCorrection {
    /// press, sliding, loose or hole_shrink.
    pub value: String,
    pub was_mm: f64,
    pub now_mm: f64,
}

/// A feature that does not fit and a table change does not correct.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LeftOut {
    pub feature: String,
    pub why: String,
}

/// The same correction in the fit table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FitTableCorrection {
    /// Where the corrected table's numbers would come from, such as
    /// corrected:bambu-lab-p1s/pla.
    pub fit_source: String,
    pub values: Vec<ValueCorrection>,
    /// The reported features it corrects.
    pub corrects: Vec<String>,
    /// The ones it does not, and why.
    pub leaves: Vec<LeftOut>,
    /// The targets that would move to it, by their names in targets.lock.
    pub targets: Vec<String>,
    /// The parts whose numbers it changes, this one included.
    pub parts: Vec<String>,
    /// Each number it changes.
    pub sizes: Vec<SizeMeasure>,
}

/// What `propose_fit_correction@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CorrectionMeasure {
    pub part: String,
    /// The printer, nozzle, material and plate the correction holds for,
    /// as a line of text.
    pub made_for: String,
    /// The change the call stages: each reported feature that does not
    /// fit, corrected for this part alone.
    pub this_part: Vec<FeatureCorrection>,
    /// The same correction in the fit table, for every part that uses it.
    /// The call only reports it: the user makes it in the window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit_table: Option<FitTableCorrection>,
    /// Why the fit table cannot take it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_fit_table: Option<String>,
    /// The better place for it: the fit table when two or more features
    /// show the same and it corrects them all, otherwise this part.
    pub recommended: CorrectionPlace,
}

pub struct ProposeFitCorrection;

impl Tool for ProposeFitCorrection {
    const SPEC: ToolSpec = ToolSpec {
        name: "propose_fit_correction",
        version: 1,
        group: Group::Manufacturing,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Rules],
        // It takes no number: the rules engine works every value out.
        fit_critical: true,
        summary: "From the user's fit reports on a part's prints, correct this part's holes, seats and joints that do not fit, and report the same correction in the fit table with the parts it affects.",
        requirements: &["F-904", "F-501"],
        errors: &FEATURE_ERRORS,
    };
    type Input = ProposeFitCorrectionInput;
    type Measure = CorrectionMeasure;

    fn example() -> Example {
        Example {
            input: json!({ "part": "motor_mount" }),
            measure: json!({
                "part": "motor_mount",
                "made_for": "Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate",
                "this_part": [{
                    "feature": "inserts", "fit": "too_tight", "measured_mm": 3.9, "record": 3,
                    "value": "hole_shrink", "was_per_side_mm": 0.202, "now_per_side_mm": 0.252,
                    "was_mm": 4.404, "now_mm": 4.504
                }],
                "fit_table": {
                    "fit_source": "corrected:bambu-lab-p1s/pla",
                    "values": [{ "value": "hole_shrink", "was_mm": 0.186, "now_mm": 0.236 }],
                    "corrects": ["inserts"],
                    "leaves": [],
                    "targets": ["bambu_lab_p1s_0_4_stainless_steel_textured_pei_pla"],
                    "parts": ["motor_mount", "lid"],
                    "sizes": [
                        { "part": "motor_mount", "feature": "inserts", "size": "diameter_mm",
                          "was_mm": 4.404, "now_mm": 4.513 },
                        { "part": "lid", "feature": "nut", "size": "nut_flats_mm",
                          "was_mm": 5.88, "now_mm": 5.982 }
                    ]
                },
                "recommended": "this_part"
            }),
            warnings: vec![],
        }
    }
}

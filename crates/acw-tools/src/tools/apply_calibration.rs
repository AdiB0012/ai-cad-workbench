//! `apply_calibration@1`: move the project to the user's calibrated fit
//! tables and list what that changes (F-501, AD-13; Appendix A, 2.19).

use acw_core::fits::MovedSizes;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApplyCalibrationInput {
    /// The targets to move, by their names in targets.lock, each once.
    /// Leave it out to move every target the project uses whose printer and
    /// material the library holds another calibration for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1), inner(length(min = 1)))]
    pub targets: Option<Vec<String>>,
}

impl Validate for ApplyCalibrationInput {
    fn validate(&self) -> Result<(), Problem> {
        let Some(targets) = &self.targets else {
            return Ok(());
        };
        if targets.is_empty() || targets.iter().any(String::is_empty) {
            return Err(Problem::new(
                "targets",
                "name a target, or leave targets out",
            ));
        }
        let twice = targets
            .iter()
            .enumerate()
            .find(|(i, name)| targets[..*i].contains(name));
        match twice {
            Some((_, name)) => Err(Problem::new("targets", format!("{name:?} is named twice"))),
            None => Ok(()),
        }
    }
}

/// What `apply_calibration@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CalibrationMeasure {
    /// Each target that moved, in the order of targets.lock.
    pub targets: Vec<MovedTarget>,
    /// The parts whose numbers changed, in the model's order: they rebuild
    /// with the new numbers.
    pub parts: Vec<String>,
    /// Each number that changed.
    pub sizes: Vec<SizeMeasure>,
}

/// A target that took the library's calibration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MovedTarget {
    /// The target's name in targets.lock.
    pub target: String,
    /// The printer, nozzle, material and plate, as a line of text.
    pub made_for: String,
    /// Where the fit table came from before, such as
    /// default:bambu-lab-p1s/pla.
    pub was: String,
    /// Where it comes from now (F-501).
    pub fit_source: String,
}

/// One number a new fit table or a new target moved: of a hole by kind, a
/// joint's female end, or a snap-fit hook's arm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SizeMeasure {
    pub part: String,
    pub feature: String,
    /// The number's name in the rebuild, such as diameter_mm.
    pub size: String,
    pub was_mm: f64,
    pub now_mm: f64,
}

impl SizeMeasure {
    /// Each number of `moved`, as a tool's answer and the window list it.
    pub fn of(moved: &[MovedSizes]) -> Vec<Self> {
        moved
            .iter()
            .flat_map(|feature| {
                feature.sizes.iter().map(|size| Self {
                    part: feature.part.clone(),
                    feature: feature.feature.clone(),
                    size: size.size.to_string(),
                    was_mm: size.was_mm,
                    now_mm: size.now_mm,
                })
            })
            .collect()
    }
}

pub struct ApplyCalibration;

impl Tool for ApplyCalibration {
    const SPEC: ToolSpec = ToolSpec {
        name: "apply_calibration",
        version: 1,
        // A sibling of set_target: it changes what targets.lock pins, and
        // takes no number (AD-04).
        group: Group::Project,
        effect: Effect::Propose,
        risk: Risk::Confirm,
        executor: &[Runs::Core, Runs::Rules],
        fit_critical: false,
        summary: "Move the project to the user's calibration: each target takes the library's calibrated fit table for its printer and material. Lists the parts and the numbers it changes.",
        requirements: &["F-501", "AD-13"],
        // A part whose numbers change rebuilds, so it can fail as any edit
        // can.
        errors: &FEATURE_ERRORS,
    };
    type Input = ApplyCalibrationInput;
    type Measure = CalibrationMeasure;

    fn example() -> Example {
        Example {
            input: json!({}),
            measure: json!({
                "targets": [{
                    "target": "bambu_lab_p1s_0_4_stainless_steel_textured_pei_pla",
                    "made_for": "Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate",
                    "was": "default:bambu-lab-p1s/pla",
                    "fit_source": "calibrated:bambu-lab-p1s/pla"
                }],
                "parts": ["motor_mount"],
                "sizes": [{
                    "part": "motor_mount", "feature": "inserts", "size": "diameter_mm",
                    "was_mm": 4.404, "now_mm": 4.217
                }]
            }),
            warnings: vec![],
        }
    }
}

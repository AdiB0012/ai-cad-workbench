//! `set_target@1`: what the project or one part is made for (F-800,
//! F-805), or that nobody prints the part, since it is bought (F-404).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::tools::apply_calibration::SizeMeasure;
use crate::types::*;

/// What a nozzle is made of. Abrasive filaments need hardened steel or
/// tungsten carbide. An imported printer's nozzle is `unknown` where the
/// slicer does not say (F-500).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum NozzleMaterial {
    StainlessSteel,
    HardenedSteel,
    Brass,
    TungstenCarbide,
    Unknown,
}

impl From<NozzleMaterial> for acw_print::NozzleMaterial {
    fn from(material: NozzleMaterial) -> Self {
        match material {
            NozzleMaterial::StainlessSteel => Self::StainlessSteel,
            NozzleMaterial::HardenedSteel => Self::HardenedSteel,
            NozzleMaterial::Brass => Self::Brass,
            NozzleMaterial::TungstenCarbide => Self::TungstenCarbide,
            NozzleMaterial::Unknown => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetTargetInput {
    /// The part that gets a target of its own. Default: the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<Id>,
    /// The printer profile's id, such as bambu-lab-p1s. A choice left out,
    /// here and below, stays as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub printer: Option<String>,
    /// The diameter of one of the printer's nozzles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub nozzle_mm: Option<f64>,
    /// Which nozzle of that diameter, where the printer takes two.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nozzle_material: Option<NozzleMaterial>,
    /// The id of one of the printer's plates, such as textured_pei.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plate: Option<String>,
    /// The material's id, such as petg.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    /// true: the part follows the project's default again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow_default: Option<bool>,
    /// true: the part is bought, such as a steel rod, not printed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bought: Option<bool>,
    /// true: take its values from the library again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<bool>,
}

impl SetTargetInput {
    /// Whether the call names a printer, nozzle, plate or material.
    pub(crate) fn names_a_choice(&self) -> bool {
        self.printer.is_some()
            || self.nozzle_mm.is_some()
            || self.nozzle_material.is_some()
            || self.plate.is_some()
            || self.material.is_some()
    }
}

impl Validate for SetTargetInput {
    fn validate(&self) -> Result<(), Problem> {
        if let Some(diameter) = self.nozzle_mm
            && !(diameter.is_finite() && diameter > 0.0)
        {
            return Err(Problem::new(
                "nozzle_mm",
                format!("{diameter} mm must be above 0"),
            ));
        }
        if self.bought.is_some() && self.part.is_none() {
            return Err(Problem::new("part", "name the part that is bought or not"));
        }
        if self.bought == Some(true)
            && (self.names_a_choice()
                || self.follow_default == Some(true)
                || self.refresh == Some(true))
        {
            return Err(Problem::new(
                "bought",
                "nobody prints a part that is bought, so it takes no printer and no material",
            ));
        }
        if self.follow_default == Some(true) {
            if self.part.is_none() {
                return Err(Problem::new(
                    "part",
                    "name the part that follows the project's default again",
                ));
            }
            if self.names_a_choice() || self.refresh == Some(true) {
                return Err(Problem::new(
                    "follow_default",
                    "a part that follows the project's default takes no choice of its own",
                ));
            }
            return Ok(());
        }
        if !self.names_a_choice() && self.refresh != Some(true) && self.bought.is_none() {
            return Err(Problem::new(
                "printer",
                "name what changes: a printer, nozzle, plate or material",
            ));
        }
        Ok(())
    }
}

/// What `set_target@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TargetMeasure {
    /// Whether nobody prints the part. The fields on a target are then left
    /// out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bought: Option<bool>,
    /// The target's name in targets.lock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// The printer, nozzle, material and plate, as a line of text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_for: Option<String>,
    /// The line before the call; none when there was no target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
    /// Where the fit table comes from (F-501).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit_source: Option<String>,
    /// The parts whose target, or its values, the call changed.
    pub parts: Vec<String>,
    /// Each size the new target moved: the holes and joints that take a
    /// fit, and the arms of snap-fit hooks, as thick as the material allows
    /// (F-805).
    pub sizes: Vec<SizeMeasure>,
}

pub struct SetTarget;

impl Tool for SetTarget {
    const SPEC: ToolSpec = ToolSpec {
        name: "set_target",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        risk: Risk::Confirm,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "Change what the project or a part is made for: printer, nozzle, plate and material.",
        requirements: &["F-800", "F-805", "F-404"],
        // A part whose holes take their size from the fit table rebuilds
        // for a new target (F-503), so it can fail as any edit can.
        errors: &FEATURE_ERRORS,
    };
    type Input = SetTargetInput;
    type Measure = TargetMeasure;

    fn example() -> Example {
        Example {
            input: json!({ "part": "motor_mount", "material": "petg" }),
            measure: json!({
                "target": "bambu_lab_p1s_0_4_stainless_steel_textured_pei_petg",
                "made_for": "Bambu Lab P1S · 0.4 mm nozzle · PETG · Bambu Textured PEI Plate",
                "was": "Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate",
                "fit_source": "default:bambu-lab-p1s/petg",
                "parts": ["motor_mount"],
                "sizes": [{
                    "part": "motor_mount", "feature": "clip", "size": "thickness_mm",
                    "was_mm": 1.704, "now_mm": 1.724
                }]
            }),
            warnings: vec![json!({ "code": "FIT_UNCALIBRATED", "part": "motor_mount" })],
        }
    }
}

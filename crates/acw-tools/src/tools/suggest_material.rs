//! `suggest_material@1`: which filament suits a part, and why (F-502;
//! Appendix A, 2.41). It changes nothing; `set_target@1` gives the part the
//! filament the user picks.

use acw_rules::filament as rule;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::set_target::NozzleMaterial;
use crate::types::Id;

// Something a part has to stand. Neither this nor the needs' own comments
// are doc comments, so the model's tool list holds the names alone and
// stays short. Appendix A, 2.41 describes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Need {
    // Heat, such as beside a motor.
    Heat,
    // Knocks and crashes.
    Knocks,
    // Weight and pull.
    Load,
    // It must not bend.
    Stiff,
    // It has to bend, such as a tyre.
    Flexible,
    // Rubbing and sliding.
    Rubbing,
    // Sunlight, outdoors.
    Sun,
    // It has to weigh little itself.
    Lightweight,
}

impl Need {
    /// The need as the rules engine has it.
    pub fn rule(self) -> rule::Need {
        match self {
            Self::Heat => rule::Need::Heat,
            Self::Knocks => rule::Need::Knocks,
            Self::Load => rule::Need::Load,
            Self::Stiff => rule::Need::Stiff,
            Self::Flexible => rule::Need::Flexible,
            Self::Rubbing => rule::Need::Rubbing,
            Self::Sun => rule::Need::Sun,
            Self::Lightweight => rule::Need::Lightweight,
        }
    }
}

impl From<rule::Need> for Need {
    fn from(need: rule::Need) -> Self {
        match need {
            rule::Need::Heat => Self::Heat,
            rule::Need::Knocks => Self::Knocks,
            rule::Need::Load => Self::Load,
            rule::Need::Stiff => Self::Stiff,
            rule::Need::Flexible => Self::Flexible,
            rule::Need::Rubbing => Self::Rubbing,
            rule::Need::Sun => Self::Sun,
            rule::Need::Lightweight => Self::Lightweight,
        }
    }
}

/// How well a filament stands a need.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Grade {
    Good,
    Fair,
    Poor,
    /// No maker publishes the value.
    Unknown,
}

impl From<rule::Grade> for Grade {
    fn from(grade: rule::Grade) -> Self {
        match grade {
            rule::Grade::Good => Self::Good,
            rule::Grade::Fair => Self::Fair,
            rule::Grade::Poor => Self::Poor,
            rule::Grade::Unknown => Self::Unknown,
        }
    }
}

/// Something to see to before a filament prints well.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Care {
    /// It prints in a closed chamber.
    ClosedChamber,
    /// It has to be dried first.
    Dry,
    /// It wears a soft nozzle down.
    HardNozzle,
}

impl From<rule::Care> for Care {
    fn from(care: rule::Care) -> Self {
        match care {
            rule::Care::ClosedChamber => Self::ClosedChamber,
            rule::Care::Dry => Self::Dry,
            rule::Care::HardNozzle => Self::HardNozzle,
        }
    }
}

/// Why the printer cannot print a filament.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Obstacle {
    /// The nozzle is too soft: it takes hardened steel.
    HardNozzle,
    /// The nozzle is narrower than `least_nozzle_mm`.
    WiderNozzle,
    /// The printer has no closed chamber.
    ClosedChamber,
}

impl From<rule::Obstacle> for Obstacle {
    fn from(obstacle: rule::Obstacle) -> Self {
        match obstacle {
            rule::Obstacle::HardNozzle => Self::HardNozzle,
            rule::Obstacle::WiderNozzle => Self::WiderNozzle,
            rule::Obstacle::ClosedChamber => Self::ClosedChamber,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SuggestMaterialInput {
    /// What it has to stand; stiff must not bend, flexible has to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<Need>,
    /// How hot it gets, only when the user says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0, "maximum" = 400))]
    pub temperature_c: Option<f64>,
    /// A part whose own target counts, not the project's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<Id>,
    /// Another printer than the target's, as the target picker asks before
    /// it is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub printer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub nozzle_mm: Option<f64>,
    /// Hardened steel or tungsten carbide for abrasive filaments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nozzle_material: Option<NozzleMaterial>,
}

impl SuggestMaterialInput {
    /// What the part has to stand, as the rules engine takes it.
    pub(crate) fn wanted(&self) -> Result<rule::Wanted, Problem> {
        rule::Wanted::new(self.needs.iter().map(|n| n.rule()), self.temperature_c)
            .map_err(|(field, message)| Problem::new(field, message))
    }
}

impl Validate for SuggestMaterialInput {
    fn validate(&self) -> Result<(), Problem> {
        if let Some(diameter) = self.nozzle_mm
            && !(diameter.is_finite() && diameter > 0.0)
        {
            return Err(Problem::new(
                "nozzle_mm",
                format!("{diameter} mm must be above 0"),
            ));
        }
        self.wanted().map(|_| ())
    }
}

/// How a filament stands one need, with the value that says so.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct NeedReason {
    pub need: Need,
    pub grade: Grade,
    /// The heat limit, for heat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub softens_at_c: Option<f64>,
    /// The impact strength of a bar without a notch, for knocks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub impact_kj_per_m2: Option<f64>,
    /// The strength across the layers, for load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strength_mpa: Option<f64>,
    /// The modulus along the layers, for stiff and flexible.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stiffness_mpa: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density_g_per_cm3: Option<f64>,
    /// The strength or stiffness once it took up water, where that costs it
    /// a grade.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wet_mpa: Option<f64>,
}

impl From<&rule::Reason> for NeedReason {
    fn from(reason: &rule::Reason) -> Self {
        let only = |needs: &[rule::Need]| reason.value.filter(|_| needs.contains(&reason.need));
        Self {
            need: reason.need.into(),
            grade: reason.grade.into(),
            softens_at_c: only(&[rule::Need::Heat]),
            impact_kj_per_m2: only(&[rule::Need::Knocks]),
            strength_mpa: only(&[rule::Need::Load]),
            stiffness_mpa: only(&[rule::Need::Stiff, rule::Need::Flexible]),
            density_g_per_cm3: only(&[rule::Need::Lightweight]),
            wet_mpa: reason.wet,
        }
    }
}

/// A filament the printer prints.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct SuitedMaterial {
    /// The id, as set_target takes it.
    pub material: String,
    pub name: String,
    /// The one to take. None is recommended when none stands all of it.
    pub recommended: bool,
    /// One for each need.
    pub reasons: Vec<NeedReason>,
    /// It bends like rubber, which nobody asked for.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flexes: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub care: Vec<Care>,
}

/// A filament the printer cannot print.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct UnprintableMaterial {
    pub material: String,
    pub name: String,
    pub why: Vec<Obstacle>,
    /// The narrowest nozzle it prints from, when this one is narrower.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub least_nozzle_mm: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SuggestedMaterials {
    /// The library's filaments, the best one first.
    pub materials: Vec<SuitedMaterial>,
    pub left_out: Vec<UnprintableMaterial>,
}

pub struct SuggestMaterial;

impl Tool for SuggestMaterial {
    const SPEC: ToolSpec = ToolSpec {
        name: "suggest_material",
        version: 1,
        group: Group::Manufacturing,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Rules],
        fit_critical: false,
        summary: "Which filament suits a part, best first, and why (F-502). Ask it before you plan a part that has something to stand, such as a motor's heat, if the user named no filament. Plan set_target for the one it recommends, and say why.",
        requirements: &["F-502", "F-800"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = SuggestMaterialInput;
    type Measure = SuggestedMaterials;

    fn example() -> Example {
        Example {
            input: json!({ "needs": ["heat", "stiff"], "part": "motor_mount" }),
            measure: json!({
                "materials": [
                    {
                        "material": "asa", "name": "ASA", "recommended": true,
                        "reasons": [
                            { "need": "heat", "grade": "good", "softens_at_c": 100.0 },
                            { "need": "stiff", "grade": "fair", "stiffness_mpa": 1920.0 }
                        ],
                        "care": ["closed_chamber", "dry"]
                    },
                    {
                        "material": "pla", "name": "PLA", "recommended": false,
                        "reasons": [
                            { "need": "heat", "grade": "poor", "softens_at_c": 57.0 },
                            { "need": "stiff", "grade": "good", "stiffness_mpa": 2750.0 }
                        ]
                    }
                ],
                "left_out": [
                    { "material": "pa-cf", "name": "PA-CF", "why": ["hard_nozzle"] }
                ]
            }),
            warnings: vec![],
        }
    }
}

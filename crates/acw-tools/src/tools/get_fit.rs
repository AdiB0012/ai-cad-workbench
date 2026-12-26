//! `get_fit@1`: what a hole kind and size, or a fit class, comes to for a
//! part, before a feature uses it (F-501, F-503; Appendix A, 2.35).

use acw_rules::hole;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::Size;
use crate::tools::add_pin::FitClass;
use crate::tools::explain_value::{FitRow, WorkedNumber};
use crate::types::Id;

// The kinds of `add_hole` that take their numbers from the fit table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum FittedHole {
    Clearance,
    HeatInsert,
    Tapped,
    CaptiveNut,
    BearingSeat,
}

impl From<FittedHole> for hole::HoleKind {
    fn from(kind: FittedHole) -> Self {
        match kind {
            FittedHole::Clearance => Self::Clearance,
            FittedHole::HeatInsert => Self::HeatInsert,
            FittedHole::Tapped => Self::Tapped,
            FittedHole::CaptiveNut => Self::CaptiveNut,
            FittedHole::BearingSeat => Self::BearingSeat,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetFitInput {
    pub part: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<FittedHole>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Size>,
    /// In place of kind and size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<FitClass>,
}

/// What a call asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FitFor<'a> {
    Hole(FittedHole, &'a Size),
    Class(FitClass),
}

impl GetFitInput {
    pub fn wanted(&self) -> Result<FitFor<'_>, Problem> {
        match (self.kind, &self.size, self.fit) {
            (Some(kind), Some(size), None) => Ok(FitFor::Hole(kind, size)),
            (None, None, Some(fit)) => Ok(FitFor::Class(fit)),
            (Some(_), None, None) => Err(Problem::new("size", "a kind of hole needs a size")),
            _ => Err(Problem::new(
                "kind",
                "give a kind of hole with its size, or a fit class",
            )),
        }
    }
}

impl Validate for GetFitInput {
    fn validate(&self) -> Result<(), Problem> {
        self.wanted().map(|_| ())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FoundFit {
    /// The printer, the nozzle and the material the fit is for.
    pub made_for: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard_part: Option<String>,
    /// The hole's own numbers. None for a fit class.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub numbers: Vec<WorkedNumber>,
    pub fits: Vec<FitRow>,
    pub fit_source: String,
    /// False: a published default, not the user's own print.
    pub calibrated: bool,
}

pub struct GetFit;

impl Tool for GetFit {
    const SPEC: ToolSpec = ToolSpec {
        name: "get_fit",
        version: 1,
        group: Group::Manufacturing,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Rules],
        fit_critical: false,
        summary: "What a hole kind and size, or a fit class, comes to in the part's fit table, before it is used (F-501).",
        requirements: &["F-501", "F-503", "F-208"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = GetFitInput;
    type Measure = FoundFit;

    fn example() -> Example {
        Example {
            input: json!({ "part": "lid", "kind": "clearance", "size": "M3" }),
            measure: json!({
                "made_for": "Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate",
                "standard_part": "M3",
                "numbers": [{
                    "name": "diameter_mm",
                    "value_resolved": 3.8,
                    "from": [
                        {
                            "what": "thread",
                            "value_resolved": 3.0,
                            "sources": ["DIN EN ISO 4762, dimensions of hexagon socket head cap screws (fasten.it): d, P, dk max plain, k max, s nom, t min"]
                        },
                        { "what": "loose", "times": 2.0, "value_resolved": 0.4 }
                    ]
                }],
                "fits": [{
                    "value": "loose",
                    "table_mm": 0.4,
                    "per_side_mm": 0.4,
                    "sources": ["3D Printing Tolerances Explained: How to Design Parts That Actually Fit (Snapmaker)"]
                }],
                "fit_source": "default:bambu-lab-p1s/pla",
                "calibrated": false
            }),
            warnings: vec![],
        }
    }
}

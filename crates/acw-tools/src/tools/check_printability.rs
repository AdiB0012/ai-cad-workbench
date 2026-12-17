//! `check_printability@1`: overhangs, minimum wall, smallest feature and build volume against the part's target (F-504, F-802).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

/// A printability check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum PrintCheck {
    Overhang,
    MinWall,
    SmallestFeature,
    BuildVolume,
}

/// Which way up the part is checked or exported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Orientation {
    AsModeled,
    /// The orientation the check scores best.
    Best,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckPrintabilityInput {
    pub part: Id,
    /// Every check when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks: Option<Vec<PrintCheck>>,
    /// best: the orientation the check scores best
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orientation: Option<Orientation>,
}

impl Validate for CheckPrintabilityInput {
    fn validate(&self) -> Result<(), Problem> {
        let Some(checks) = &self.checks else {
            return Ok(());
        };
        if checks.is_empty() {
            return Err(Problem::new(
                "checks",
                "name at least one check, or leave checks out to run them all",
            ));
        }
        for (i, check) in checks.iter().enumerate() {
            if checks[..i].contains(check) {
                return Err(Problem::new(
                    format!("checks[{i}]"),
                    "a check is listed twice",
                ));
            }
        }
        Ok(())
    }
}

/// How a check came out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum CheckStatus {
    Pass,
    Warn,
    Fail,
}

/// One check's result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CheckResult {
    pub check: String,
    pub status: CheckStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faces: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excess_mm: Option<Vec<f64>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Printability {
    /// The target the part was checked against.
    pub target: String,
    pub results: Vec<CheckResult>,
}

pub struct CheckPrintability;

impl Tool for CheckPrintability {
    const SPEC: ToolSpec = ToolSpec {
        name: "check_printability",
        version: 1,
        group: Group::Manufacturing,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Worker, Runs::Rules],
        fit_critical: false,
        summary: "R1 print checks against the part's target: overhangs, minimum wall and smallest feature against the nozzle (F-504), and the fit in the usable build volume (F-802).",
        requirements: &["F-504", "F-802", "F-801"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::CheckFailed,
        ],
    };
    type Input = CheckPrintabilityInput;
    type Measure = Printability;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "checks": [
                    "min_wall",
                    "build_volume"
                ]
            }),
            measure: json!({
                "target": "P1S/0.4/PETG",
                "results": [
                    {
                        "check": "min_wall",
                        "status": "pass",
                        "value_mm": 1.6,
                        "limit_mm": 0.8
                    },
                    {
                        "check": "build_volume",
                        "status": "pass",
                        "excess_mm": [
                            0.0,
                            0.0,
                            0.0
                        ]
                    }
                ]
            }),
            warnings: vec![],
        }
    }
}

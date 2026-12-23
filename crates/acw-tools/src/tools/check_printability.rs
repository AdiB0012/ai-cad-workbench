//! `check_printability@1`: what hangs over, minimum wall, smallest feature,
//! sharp corners and build volume against the part's target (F-504, F-802).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

/// A printability check, its status and one result are `acw-checks`' own:
/// the rebuild gate and the issues panel read the same type.
pub use acw_checks::{Check as PrintCheck, CheckResult, NotChecked, Status as CheckStatus};

/// Which way up the part is checked or exported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Orientation {
    AsModeled,
    /// As laid down; if it was not, the way score_orientations puts first.
    Best,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckPrintabilityInput {
    pub part: Id,
    /// Every check when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks: Option<Vec<PrintCheck>>,
    /// Default: as set_orientation laid the part down, or as modeled.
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Printability {
    /// The target the part was checked against.
    pub target: String,
    /// The version of the part that was checked: its geometry hash (AD-14).
    pub version: String,
    /// One result for each check that ran, in the order of the check list.
    pub results: Vec<CheckResult>,
    /// The checks whose warning the user accepted: it holds the part no
    /// more.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accepted: Vec<PrintCheck>,
    /// The checks asked for that could not run, because the target lacks
    /// what they measure against, each with the reason.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_checked: Vec<NotChecked>,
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
        summary: "Print checks of a part against its target, as it lies on the plate (F-504, F-802).",
        requirements: &["F-504", "F-802", "F-801", "F-506"],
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
                "part": "chassis"
            }),
            measure: json!({
                "target": "bambu_lab_p1s_0_4_stainless_steel_textured_pei_petg",
                "version": "3f9a1c2e7b4d8f6a0c5e9b1d3a7f2c8e4b6d0a9f1e3c5b7d9f2a4c6e8b0d1f3a",
                "results": [
                    {
                        "check": "overhang",
                        "status": "warn",
                        "angle_deg": 90.0,
                        "limit_deg": 45.0,
                        "faces": [
                            "bridge.start"
                        ]
                    },
                    {
                        "check": "horizontal_hole",
                        "status": "warn",
                        "value_mm": 13.0,
                        "limit_mm": 6.35,
                        "faces": [
                            "bore.side[c]"
                        ]
                    },
                    {
                        "check": "island",
                        "status": "pass",
                        "count": 0,
                        "faces": []
                    },
                    {
                        "check": "min_wall",
                        "status": "warn",
                        "value_mm": 0.6,
                        "limit_mm": 0.84,
                        "faces": [
                            "rib.side[a]",
                            "rib.side[c]"
                        ]
                    },
                    {
                        "check": "smallest_feature",
                        "status": "pass",
                        "value_mm": 0.6,
                        "limit_mm": 0.4,
                        "faces": []
                    },
                    {
                        "check": "build_volume",
                        "status": "fail",
                        "excess_mm": [54.0, 0.0, 0.0],
                        "size_mm": [310.0, 120.0, 45.0],
                        "usable_mm": [256.0, 256.0, 250.0]
                    }
                ]
            }),
            warnings: vec![],
        }
    }
}

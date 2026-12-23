//! `score_orientations@1`: the ways to lay a part on the plate, the best first (F-506).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

pub use acw_checks::orientation::Way;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

/// How many of the best ways an answer holds.
pub const SHOWN: usize = 4;

/// The ways worth showing of `ways`, which come the best first: the best
/// few, the part as modeled, and the way it lies now.
pub fn few(ways: Vec<Way>) -> Vec<Way> {
    ways.into_iter()
        .enumerate()
        .filter(|(i, way)| *i < SHOWN || way.as_modeled() || way.chosen)
        .map(|(_, way)| way)
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScoreOrientationsInput {
    pub part: Id,
}

impl Validate for ScoreOrientationsInput {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScoredOrientations {
    /// The target whose printer and material the scores hold for.
    pub target: String,
    /// The version of the part that was measured: its geometry hash (AD-14).
    pub version: String,
    /// The axis named as the main load; none while the part's shape says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<String>,
    /// The best few ways, the part as modeled and the way it lies now, the
    /// best first.
    pub ways: Vec<Way>,
    /// Why the part cannot lie on the face it was laid on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lost: Option<String>,
}

pub struct ScoreOrientations;

impl Tool for ScoreOrientations {
    const SPEC: ToolSpec = ToolSpec {
        name: "score_orientations",
        version: 1,
        group: Group::Manufacturing,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Worker, Runs::Rules],
        fit_critical: false,
        summary: "The best ways to lay a part on the plate, scored on support, strength along the layers, surface and hold on the plate (F-506). Lay it down with set_orientation: the way's face when it has one, else its up.",
        requirements: &["F-506"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::CheckFailed,
        ],
    };
    type Input = ScoreOrientationsInput;
    type Measure = ScoredOrientations;

    fn example() -> Example {
        Example {
            input: json!({ "part": "front_wing" }),
            measure: json!({
                "target": "bambu_lab_p1s_0_4_stainless_steel_textured_pei_pla",
                "version": "3f9a1c2e7b4d8f6a0c5e9b1d3a7f2c8e4b6d0a9f1e3c5b7d9f2a4c6e8b0d1f3a",
                "ways": [
                    {
                        "face": "wing.end",
                        "up": "+Y",
                        "score": 84.4,
                        "support_score": 100.0,
                        "strength_score": 89.8,
                        "surface_score": 100.0,
                        "bed_score": 32.2,
                        "overhang_deg": 0.0,
                        "support_mm3": 0.0,
                        "contact_mm2": 292.0,
                        "size_mm": [60.0, 10.3, 180.0],
                        "fits": true,
                        "chosen": false
                    },
                    {
                        "up": "+Z",
                        "score": 40.7,
                        "support_score": 48.1,
                        "strength_score": 99.9,
                        "surface_score": 7.4,
                        "bed_score": 0.0,
                        "overhang_deg": 88.2,
                        "support_mm3": 14210.0,
                        "contact_mm2": 0.0,
                        "size_mm": [60.0, 180.0, 10.3],
                        "fits": true,
                        "chosen": true
                    }
                ]
            }),
            warnings: vec![],
        }
    }
}

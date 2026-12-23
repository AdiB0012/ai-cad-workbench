//! `add_loft@1`: loft through two or more sketches (F-101; Appendix B,
//! 4.3).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddLoftInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    /// The sketches the loft runs through, in order. The sides are named
    /// after the entities of the first.
    pub profiles: List<Id, 2, ANY>,
    /// Straight sides between the profiles instead of smooth ones. Default
    /// false.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ruled: Option<bool>,
    pub operation: Operation,
}

impl Validate for AddLoftInput {
    fn validate(&self) -> Result<(), Problem> {
        let mut seen = std::collections::BTreeSet::new();
        for (i, profile) in self.profiles.iter().enumerate() {
            if !seen.insert(profile.as_str()) {
                return Err(Problem::new(
                    format!("profiles[{i}]"),
                    format!("{:?} is listed twice", profile.as_str()),
                ));
            }
        }
        Ok(())
    }
}

/// What `add_loft@1` measures: what every feature tool does and, for smooth
/// sides through three or more profiles, how far they swing out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct LoftMeasure {
    /// Volume of the part's body after the change
    pub volume_mm3: f64,
    pub volume_change_mm3: f64,
    pub bbox_mm: BBox,
    /// Names the feature made (Appendix B, 5.1)
    pub faces_made: Vec<String>,
    /// How far the smooth sides stray from the calm shape the profiles
    /// draw, where they do so most for the loft's thickness. Past 5 % of it
    /// the call warns with LOFT_SWINGS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stray_mm: Option<f64>,
    /// The two profiles it happens between
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stray_between: Option<[Id; 2]>,
}

pub struct AddLoft;

impl Tool for AddLoft {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_loft",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Loft through two or more sketches; sides are named after the first sketch's entities.",
        requirements: &["F-101"],
        errors: &FEATURE_ERRORS,
    };
    type Input = AddLoftInput;
    type Measure = LoftMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "id": "nose",
                "intent": "The nose tapers from the bumper outline to its tip",
                "profiles": ["nose_base", "nose_tip"],
                "operation": "add"
            }),
            measure: json!({
                "volume_mm3": 66410.0,
                "volume_change_mm3": 4560.0,
                "bbox_mm": {
                    "min": [-150.0, -50.0, 0.0],
                    "max": [120.0, 50.0, 11.0],
                    "size": [270.0, 100.0, 11.0]
                },
                "faces_made": [
                    "nose.end", "nose.side[n_bottom]", "nose.side[n_left]",
                    "nose.side[n_right]", "nose.side[n_top]", "nose.start"
                ]
            }),
            warnings: vec![],
        }
    }
}

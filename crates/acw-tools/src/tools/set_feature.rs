//! `set_feature@1`: change a feature's inputs, suppress it or move it (F-107).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetFeatureInput {
    pub part: Id,
    pub id: Id,
    /// Input fields of the feature's add tool, with their new values. The
    /// core merges them into the feature's current inputs and checks the
    /// result with that add tool (`Registry::read`), so every rule of the
    /// add tool holds: units, bounds, and no raw diameter or table depth on
    /// a fit-critical hole. A refusal is INVALID_INPUT. A field set to null
    /// is left out of the feature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("minProperties" = 1))]
    pub set: Option<serde_json::Map<String, serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suppressed: Option<bool>,
    /// The feature id this one moves behind, or "start"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub move_after: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<Intent>,
}

impl Validate for SetFeatureInput {
    fn validate(&self) -> Result<(), Problem> {
        if let Some(set) = &self.set {
            if set.is_empty() {
                return Err(Problem::new("set", "set names at least one field"));
            }
            // A feature's part and id are its name; changing them would
            // break every reference to it (F-106).
            for key in ["part", "id"] {
                if set.contains_key(key) {
                    return Err(Problem::new(
                        format!("set.{key}"),
                        format!("set cannot change the feature's {key}"),
                    ));
                }
            }
        }
        if self.move_after.as_ref() == Some(&self.id) {
            return Err(Problem::new(
                "move_after",
                "a feature cannot move after itself",
            ));
        }
        if self.set.is_none()
            && self.suppressed.is_none()
            && self.move_after.is_none()
            && self.intent.is_none()
        {
            return Err(Problem::new(
                "",
                "the call changes nothing: give set, suppressed, move_after or intent",
            ));
        }
        Ok(())
    }
}

/// What `set_feature@1` measures: what every edit does and, for a smooth
/// loft, how far it strays, as `add_loft@1` says it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct SetFeatureMeasure {
    /// Volume of the part's body after the change
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_mm3: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_change_mm3: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox_mm: Option<BBox>,
    /// Names the feature made (Appendix B, 5.1)
    pub faces_made: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stray_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stray_between: Option<[Id; 2]>,
}

pub struct SetFeature;

impl Tool for SetFeature {
    const SPEC: ToolSpec = ToolSpec {
        name: "set_feature",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Change inputs of an existing feature, suppress it or move it (F-107). Fields the call leaves out keep their value.",
        requirements: &["F-107"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::RefNotFound,
            ErrorCode::RefAmbiguous,
            ErrorCode::KernelFailed,
        ],
    };
    type Input = SetFeatureInput;
    type Measure = SetFeatureMeasure;
    // A null in `set` leaves the field out of the feature (Appendix A, 2.1).
    const NULL_ENTRIES: &'static [&'static str] = &["set"];

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "id": "floor",
                "set": {
                    "distance_mm": 3.5
                },
                "intent": "Floor flexed in the first print"
            }),
            measure: json!({
                "volume_mm3": 70100.0,
                "volume_change_mm3": 8250.0,
                "bbox_mm": {
                    "min": [
                        -120.0,
                        -50.0,
                        0.0
                    ],
                    "max": [
                        120.0,
                        50.0,
                        3.5
                    ],
                    "size": [
                        240.0,
                        100.0,
                        3.5
                    ]
                },
                "faces_made": []
            }),
            warnings: vec![],
        }
    }
}

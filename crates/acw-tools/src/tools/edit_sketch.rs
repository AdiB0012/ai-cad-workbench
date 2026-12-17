//! `edit_sketch@1`: add, change or delete a sketch's entities by id (F-107).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditSketchInput {
    pub part: Id,
    pub id: Id,
    /// Entities to add, or to replace when their id exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upsert: Option<Vec<Entity>>,
    /// Ids of entities to delete.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete: Option<Vec<Id>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<Intent>,
}

impl Validate for EditSketchInput {
    fn validate(&self) -> Result<(), Problem> {
        let upsert = self.upsert.as_deref().unwrap_or_default();
        let delete = self.delete.as_deref().unwrap_or_default();
        if upsert.is_empty() && delete.is_empty() {
            return Err(Problem::new(
                "",
                "the call changes nothing: give upsert or delete",
            ));
        }
        crate::tools::add_sketch::unique_entity_ids("upsert", upsert.iter())?;
        let mut deleted = std::collections::BTreeSet::new();
        for (i, id) in delete.iter().enumerate() {
            if !deleted.insert(id.as_str()) {
                return Err(Problem::new(
                    format!("delete[{i}]"),
                    format!("{:?} is deleted twice", id.as_str()),
                ));
            }
            if upsert.iter().any(|e| e.id == *id) {
                return Err(Problem::new(
                    format!("delete[{i}]"),
                    format!("{:?} is both upserted and deleted", id.as_str()),
                ));
            }
        }
        Ok(())
    }
}

pub struct EditSketch;

impl Tool for EditSketch {
    const SPEC: ToolSpec = ToolSpec {
        name: "edit_sketch",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Add, change or delete entities of a sketch. A changed entity keeps its id; a new one needs a new id (Appendix B, 5.1 rule 1).",
        requirements: &["F-101", "F-106", "F-107"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::RefNotFound,
            ErrorCode::RefAmbiguous,
            ErrorCode::KernelFailed,
        ],
    };
    type Input = EditSketchInput;
    type Measure = FeatureMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "id": "rail_sketch",
                "upsert": [
                    {
                        "id": "r_front",
                        "line": {
                            "from_mm": [
                                75,
                                -30
                            ],
                            "to_mm": [
                                75,
                                -38
                            ]
                        }
                    }
                ]
            }),
            measure: json!({
                "volume_mm3": 62210.0,
                "volume_change_mm3": 360.0,
                "bbox_mm": {
                    "min": [
                        -120.0,
                        -50.0,
                        0.0
                    ],
                    "max": [
                        120.0,
                        50.0,
                        3.0
                    ],
                    "size": [
                        240.0,
                        100.0,
                        3.0
                    ]
                },
                "faces_made": []
            }),
            warnings: vec![],
        }
    }
}

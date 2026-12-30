//! `add_sketch@1`: a sketch of lines, arcs, circles, points, smooth curves
//! and shapes by their sizes on a plane, also a tilted one, or a face (F-101; Appendix B, 4.2).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddSketchInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    pub on: SketchOn,
    pub entities: List<Entity, 1, ANY>,
}

impl Validate for AddSketchInput {
    fn validate(&self) -> Result<(), Problem> {
        unique_entity_ids("entities", self.entities.iter())
    }
}

/// Entity ids name faces, so each is used once in a sketch.
pub(crate) fn unique_entity_ids<'a>(
    field: &str,
    entities: impl Iterator<Item = &'a Entity>,
) -> Result<(), Problem> {
    let mut seen = std::collections::BTreeSet::new();
    for (i, entity) in entities.enumerate() {
        if !seen.insert(entity.id.as_str()) {
            return Err(Problem::new(
                format!("{field}[{i}].id"),
                format!("the entity id {:?} is used twice", entity.id.as_str()),
            ));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SketchMeasure {
    pub closed_loops: u32,
    pub open_chains: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area_mm2: Option<f64>,
}

pub struct AddSketch;

impl Tool for AddSketch {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_sketch",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "A sketch on a base plane or a planar face. Draw a rect, slot, polygon, circle, wing or closed spline as one entity, and other outlines from lines and arcs (Appendix B, 4.2).",
        requirements: &["F-101", "F-106"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::RefNotFound,
            ErrorCode::RefAmbiguous,
        ],
    };
    type Input = AddSketchInput;
    type Measure = SketchMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "id": "rail_sketch",
                "intent": "Footprint of the right servo rail",
                "on": {
                    "face": "floor.end"
                },
                "entities": [
                    {
                        "id": "r_in",
                        "line": {
                            "from_mm": [
                                20,
                                -30
                            ],
                            "to_mm": [
                                70,
                                -30
                            ]
                        }
                    },
                    {
                        "id": "r_front",
                        "line": {
                            "from_mm": [
                                70,
                                -30
                            ],
                            "to_mm": [
                                70,
                                -38
                            ]
                        }
                    },
                    {
                        "id": "r_out",
                        "line": {
                            "from_mm": [
                                70,
                                -38
                            ],
                            "to_mm": [
                                20,
                                -38
                            ]
                        }
                    },
                    {
                        "id": "r_rear",
                        "line": {
                            "from_mm": [
                                20,
                                -38
                            ],
                            "to_mm": [
                                20,
                                -30
                            ]
                        }
                    }
                ]
            }),
            measure: json!({
                "closed_loops": 1,
                "open_chains": 0,
                "area_mm2": 400.0
            }),
            warnings: vec![],
        }
    }
}

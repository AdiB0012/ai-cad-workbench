//! `add_fillet@1`: round named edges (F-101, F-106).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddFilletInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    pub edges: List<NamedEdgeRef, 1, ANY>,
    pub radius_mm: PositiveLength,
}

impl Validate for AddFilletInput {
    fn validate(&self) -> Result<(), Problem> {
        unique_edge_ids(self.edges.iter())
    }
}

/// Edge ids name the faces a fillet or chamfer makes, so each is used once.
pub(crate) fn unique_edge_ids<'a>(
    edges: impl Iterator<Item = &'a NamedEdgeRef>,
) -> Result<(), Problem> {
    let mut seen = std::collections::BTreeSet::new();
    for (i, edge) in edges.enumerate() {
        if !seen.insert(edge.id.as_str()) {
            return Err(Problem::new(
                format!("edges[{i}].id"),
                format!("the edge id {:?} is used twice", edge.id.as_str()),
            ));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FilletMeasure {
    /// Volume of the part's body after the change
    pub volume_mm3: f64,
    pub volume_change_mm3: f64,
    pub bbox_mm: BBox,
    /// Names the feature made (Appendix B, 5.1)
    pub faces_made: Vec<String>,
    /// The largest radius the kernel accepts on these edges
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_radius_mm: Option<f64>,
}

pub struct AddFillet;

impl Tool for AddFillet {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_fillet",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Round edges named by the two faces they lie between. Each edge reference has an id that names its faces (Appendix B, 4.3).",
        requirements: &["F-101", "F-106"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::RefNotFound,
            ErrorCode::RefAmbiguous,
            ErrorCode::KernelFailed,
        ],
    };
    type Input = AddFilletInput;
    type Measure = FilletMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "id": "nose_round",
                "intent": "Round the nose edge so it does not chip",
                "edges": [
                    {
                        "id": "nose",
                        "edge": [
                            "floor.end",
                            "floor.side[e_nose]"
                        ]
                    }
                ],
                "radius_mm": 1.5
            }),
            measure: json!({
                "volume_mm3": 61810.0,
                "volume_change_mm3": -40.0,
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
                "faces_made": [
                    "nose_round.face",
                    "nose_round.face[nose]"
                ],
                "max_radius_mm": 2.9
            }),
            warnings: vec![],
        }
    }
}

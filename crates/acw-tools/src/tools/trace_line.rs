//! `trace_line@1`: one edge of a body, drawn as a smooth line through points
//! the user clicks on a blueprint (F-700, F-101; Appendix A, 2.53).
//!
//! The points are the user's own. The core works out where they lie in the
//! project, and `add_traced_body` builds along the lines.

use acw_core::graph;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::{Id, Intent, List};

/// The edge of a body that a line traces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Edge {
    /// The upper one, on a side view.
    Top,
    /// The lower one, on a side view.
    Bottom,
    /// One side, on a top view. The other is its mirror image.
    Side,
    /// The other side, where it is no mirror image.
    OtherSide,
    /// Half the outline on a front view, from the middle of the top to the
    /// middle of the bottom.
    Front,
}

impl From<Edge> for graph::Traced {
    fn from(edge: Edge) -> Self {
        match edge {
            Edge::Top => Self::Top,
            Edge::Bottom => Self::Bottom,
            Edge::Side => Self::Side,
            Edge::OtherSide => Self::OtherSide,
            Edge::Front => Self::Front,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TraceLineInput {
    pub part: Id,
    /// A new line, or one traced before, which is drawn anew.
    pub id: Id,
    pub intent: Intent,
    /// The blueprint the points lie on.
    pub blueprint: Id,
    pub edge: Edge,
    /// Places on the image, in pixels from its left and top edge. Points of
    /// a line along the body may come in any order.
    pub points_px: List<[f64; 2], 2, 100>,
}

impl Validate for TraceLineInput {
    fn validate(&self) -> Result<(), Problem> {
        if self.edge == Edge::Front && self.points_px.len() < 3 {
            return Err(Problem::new(
                "points_px",
                "half an outline takes three points at least",
            ));
        }
        Ok(())
    }
}

/// What `trace_line@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LineMeasure {
    pub edge: Edge,
    pub point_count: usize,
    /// From where to where the line reaches along the two axes of its plane
    pub span_mm: [[f64; 2]; 2],
}

pub struct TraceLine;

impl Tool for TraceLine {
    const SPEC: ToolSpec = ToolSpec {
        name: "trace_line",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::NeverAi,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "The user traces an edge of a body on a blueprint: a smooth line through the points clicked, at the project's scale. add_traced_body builds along the lines.",
        requirements: &["F-700", "F-101", "F-103"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::RefNotFound,
            ErrorCode::RefAmbiguous,
            ErrorCode::KernelFailed,
            ErrorCode::Denied,
        ],
    };
    type Input = TraceLineInput;
    type Measure = LineMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "nose",
                "id": "upper_edge",
                "intent": "The upper edge of the nose, as the side view shows it",
                "blueprint": "side_view",
                "edge": "top",
                "points_px": [[212, 431], [240, 402], [330, 371], [512, 340], [700, 318]]
            }),
            measure: json!({
                "edge": "top",
                "point_count": 5,
                "span_mm": [[0.0, 195.2], [14.0, 59.2]]
            }),
            warnings: vec![],
        }
    }
}

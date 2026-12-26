//! One end of a joint between split parts, as `set_feature@1` reads it
//! (Appendix B, 4.3, `split_joint`). No tool adds one end alone:
//! `add_joint@1` writes both, so they always match.

use serde::{Deserialize, Serialize};

use acw_core::graph::{RunEnd, SplitEnd, SplitShape};

use crate::registry::{Problem, Validate};
use crate::tools::add_pin::FitClass;
use crate::types::{Angle, FaceRef, Id, Intent, Point, PositiveLength};

/// A point of the joint, and the way it points in the face's frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JointPoint {
    pub id: Id,
    pub at_mm: Point,
    pub toward_deg: Angle,
    /// The end of a lug's or a tab's run that leans into its wall.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sloped: Option<RunEnd>,
}

/// The joint's fields. The core checks which of them its shape takes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SplitJointInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    pub shape: SplitShape,
    pub end: SplitEnd,
    pub on: FaceRef,
    pub at: Vec<JointPoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_mm: Option<PositiveLength>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_mm: Option<PositiveLength>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_mm: Option<PositiveLength>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_mm: Option<PositiveLength>,
    /// How thick the tip of a V, a scarf or a catch is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip_mm: Option<PositiveLength>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<FitClass>,
}

impl Validate for SplitJointInput {
    fn validate(&self) -> Result<(), Problem> {
        for (i, point) in self.at.iter().enumerate() {
            if self.at[..i].iter().any(|p| p.id == point.id) {
                return Err(Problem::new(
                    format!("at[{i}].id"),
                    format!("another point has id {:?}", point.id.as_str()),
                ));
            }
        }
        Ok(())
    }
}

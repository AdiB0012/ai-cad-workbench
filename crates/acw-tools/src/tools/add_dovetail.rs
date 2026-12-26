//! `add_dovetail@1`: dovetails (F-503). A dovetail has two ends, each a
//! call of its own on its own part: the tail, a rail standing on a face,
//! and the slot it slides into. Both take the run, the depth, the width at
//! the face and the fit class. The tail is built as the call gives it, its
//! flanks at 60 degrees to the face; the rules engine sizes the slot from
//! the part's fit table in `targets.lock` (AD-04, AD-13).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::tools::add_pin::FitClass;
use crate::types::{BBox, FaceRef, Id, Intent, Point, PositiveLength};

pub struct AddDovetail;

/// Which end of the dovetail the call builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum DovetailEnd {
    // No texts for the model: the tool's summary says them (F-307).
    Tail,
    Slot,
}

/// An end of the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum RunEnd {
    Start,
    End,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddDovetailInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    /// The planar face the tail stands on, or the slot is cut into.
    pub on: FaceRef,
    /// Where the run starts, in the face's frame.
    pub from_mm: Point,
    /// Where the run ends, in the face's frame.
    pub to_mm: Point,
    pub end: DovetailEnd,
    /// The tail's height.
    pub depth_mm: PositiveLength,
    /// The width at the face; 4 times the depth when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_mm: Option<PositiveLength>,
    /// The end that leans at 45 degrees, `start` at `from_mm`, so that a
    /// slot that stops inside its part prints without support.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sloped: Option<RunEnd>,
    pub fit: FitClass,
}

impl Validate for AddDovetailInput {
    fn validate(&self) -> Result<(), Problem> {
        if self.from_mm == self.to_mm {
            return Err(Problem::new(
                "to_mm",
                "a dovetail runs from one point to another; to_mm is from_mm",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DovetailMeasure {
    /// Volume of the part's body after the change
    pub volume_mm3: f64,
    pub volume_change_mm3: f64,
    pub bbox_mm: BBox,
    /// Names the feature made (Appendix B, 5.1)
    pub faces_made: Vec<String>,
    /// The width at the face: the tail's own, or its slot's from the fit
    /// table
    pub neck_mm: f64,
    /// The width at the tail's top, or at the slot's floor
    pub wide_mm: f64,
    /// The tail's height, or the slot's depth
    pub depth_mm: f64,
    /// How far the slot runs past each end of the tail; 0 for a tail
    pub extend_mm: f64,
    /// Where the numbers came from: input for a tail, whose numbers the
    /// call gives, or the fit table for a slot, such as
    /// default:bambu-lab-p1s/petg
    pub fit_source: String,
}

impl Tool for AddDovetail {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_dovetail",
        version: 1,
        group: Group::Manufacturing,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Rules, Runs::Worker],
        fit_critical: true,
        summary: "A dovetail joint by size and fit class (F-503). Each end is a call on its own part, with the same run, depth, width and fit: end tail builds a rail standing on the face, widening along 60 degree flanks; end slot cuts the slot it slides into, larger by the fit.",
        requirements: &["F-503", "F-501", "F-101"],
        errors: &FEATURE_ERRORS,
    };
    type Input = AddDovetailInput;
    type Measure = DovetailMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "id": "cover_rail",
                "intent": "Rail the battery cover slides onto",
                "on": { "face": "floor.end" },
                "from_mm": [-90, 32],
                "to_mm": [10, 32],
                "end": "tail",
                "depth_mm": 2,
                "fit": "sliding"
            }),
            measure: json!({
                "volume_mm3": 63680.9,
                "volume_change_mm3": 1830.9,
                "bbox_mm": {
                    "min": [-120.0, -50.0, 0.0],
                    "max": [120.0, 50.0, 5.0],
                    "size": [240.0, 100.0, 5.0]
                },
                "faces_made": [
                    "cover_rail.top", "cover_rail.side[left]", "cover_rail.side[right]",
                    "cover_rail.start", "cover_rail.end"
                ],
                "neck_mm": 8.0,
                "wide_mm": 10.309,
                "depth_mm": 2.0,
                "extend_mm": 0.0,
                "fit_source": "input"
            }),
            warnings: vec![],
        }
    }
}

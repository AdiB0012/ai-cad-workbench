//! `apply_interface@1`: give a part its side of an interface (F-118).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::types::*;

// The side of an interface a part takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Side {
    Base,
    Attached,
}

// What of the interface the feature makes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Item {
    #[default]
    Holes,
    Outline,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApplyInterfaceInput {
    pub part: Id,
    pub interface: Id,
    /// base: what joins them goes through or into it. attached: it holds
    /// that.
    pub side: Side,
    /// holes when left out; outline is a sketch to extrude.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<Item>,
    pub id: Id,
    pub intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    /// The face that meets the other part. An outline also takes a plane.
    pub on: PlaneRef,
    /// For a part that stands nowhere yet: its point at the interface's
    /// middle. Default: an attached part's origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_mm: Option<[Length; 3]>,
}

impl ApplyInterfaceInput {
    pub fn item(&self) -> Item {
        self.item.unwrap_or_default()
    }
}

impl Validate for ApplyInterfaceInput {
    fn validate(&self) -> Result<(), Problem> {
        if self.item() == Item::Holes && matches!(self.on, PlaneRef::Plane(_)) {
            return Err(Problem::new(
                "on",
                "holes go into a face of the part, such as {\"face\": \"plate.end\"}; only an \
                 outline is drawn on a plane",
            ));
        }
        Ok(())
    }
}

/// What `apply_interface@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SideMeasure {
    /// What the feature is: hole, pin, snap_fit, dovetail, split_joint or
    /// sketch.
    pub made: String,
    /// A second feature the joint needs: the ridge of a slide_catch, or its
    /// groove.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with: Option<String>,
    /// The ids of the interface's holes it has.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<String>,
    /// The kind of the holes, such as heat_insert.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The diameter built, by the fit table for a hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub d_mm: Option<f64>,
    /// How deep a blind hole, a slot or a catch goes, or how far a pin, a
    /// tail or a hook's arm stands out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_mm: Option<f64>,
    /// How thick a hook's arm is, by the part's material.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness_mm: Option<f64>,
    /// Where the numbers came from, such as default:bambu-lab-p1s/petg.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit_source: Option<String>,
    /// The area of the outline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area_mm2: Option<f64>,
    /// The place the call made for the part, on the interface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// Volume of the part's body after the change; none for an outline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_mm3: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_change_mm3: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox_mm: Option<BBox>,
    /// Names the feature made (Appendix B, 5.1).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faces_made: Vec<String>,
}

pub struct ApplyInterface;

impl Tool for ApplyInterface {
    const SPEC: ToolSpec = ToolSpec {
        name: "apply_interface",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Rules, Runs::Worker],
        fit_critical: true,
        summary: "Give a part its side of an interface (F-118): what its joint needs, sized by the part's fit table, or its outline as a sketch. The app works out where they lie, and both follow set_interface.",
        requirements: &["F-118", "F-503"],
        errors: &FEATURE_ERRORS,
    };
    type Input = ApplyInterfaceInput;
    type Measure = SideMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "mount",
                "interface": "motor_mount",
                "side": "attached",
                "id": "deck_inserts",
                "intent": "Heat inserts for the screws from the deck",
                "on": { "face": "base.start" }
            }),
            measure: json!({
                "made": "hole",
                "holes": ["a", "b", "c", "d"],
                "kind": "heat_insert",
                "d_mm": 4.404,
                "depth_mm": 6.7,
                "fit_source": "default:bambu-lab-p1s/petg",
                "place": "mount",
                "volume_mm3": 11591.8,
                "volume_change_mm3": -408.2,
                "bbox_mm": {
                    "min": [-20.0, -15.0, 0.0],
                    "max": [20.0, 15.0, 10.0],
                    "size": [40.0, 30.0, 10.0]
                },
                "faces_made": [
                    "deck_inserts[a].wall", "deck_inserts[a].floor",
                    "deck_inserts[b].wall", "deck_inserts[b].floor",
                    "deck_inserts[c].wall", "deck_inserts[c].floor",
                    "deck_inserts[d].wall", "deck_inserts[d].floor"
                ]
            }),
            warnings: vec![json!({
                "code": "FIT_UNCALIBRATED", "part": "mount", "feature": "deck_inserts"
            })],
        }
    }
}

//! `add_text@1`: text on a flat face, cut into it or raised on it (ACW-99).
//! The call gives the words and their size. The letters are the app's own,
//! drawn by the rules engine, so a project rebuilds the same everywhere
//! (AD-04, NF-09).

use acw_rules::lettering;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::types::{Angle, BBox, FaceRef, Id, Intent, Point, PositiveLength, Text};

pub struct AddText;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum TextStyle {
    Engraved,
    Raised,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddTextInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    pub on: FaceRef,
    /// One line. ← ↑ → ↓ are arrows.
    pub text: Text<1, { lettering::MAX_CHARS }>,
    pub style: TextStyle,
    /// A capital's height.
    pub height_mm: PositiveLength,
    /// Into the face, or out of it.
    pub depth_mm: PositiveLength,
    /// In the face's frame, at half a capital's height.
    pub at_mm: Point,
    /// What of the text is at `at_mm`. Default: center.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<TextAlign>,
    /// Counter-clockwise. At 0, text stands upright on a wall, and runs
    /// along the frame's x axis elsewhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle_deg: Option<Angle>,
}

impl Validate for AddTextInput {
    fn validate(&self) -> Result<(), Problem> {
        lettering::builtin()
            .and_then(|letters| letters.check(self.text.as_str()))
            .map_err(|err| Problem::new("text", err.to_string()))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TextMeasure {
    /// Volume of the part's body after the change
    pub volume_mm3: f64,
    pub volume_change_mm3: f64,
    pub bbox_mm: BBox,
    /// Names the feature made (Appendix B, 5.1)
    pub faces_made: Vec<String>,
    /// From the left edge of the first letter to the right edge of the last
    pub width_mm: f64,
    /// The thinnest stroke or hole of its letters
    pub detail_mm: f64,
}

impl Tool for AddText {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_text",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Rules, Runs::Worker],
        fit_critical: false,
        summary: "Engraves or raises a label, a number or an arrow on a flat face (ACW-99). All of it must lie on the face. A mirror refuses text: give the other side its own.",
        requirements: &["F-101", "F-902"],
        errors: &FEATURE_ERRORS,
    };
    type Input = AddTextInput;
    type Measure = TextMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "bracket_left",
                "id": "side",
                "intent": "Tells the left bracket from the right one",
                "on": { "face": "plate.end" },
                "text": "L",
                "style": "engraved",
                "height_mm": 6,
                "depth_mm": 0.6,
                "at_mm": [0, 10]
            }),
            measure: json!({
                "volume_mm3": 14394.3,
                "volume_change_mm3": -5.7,
                "bbox_mm": {
                    "min": [-30.0, -20.0, 0.0],
                    "max": [30.0, 20.0, 6.0],
                    "size": [60.0, 40.0, 6.0]
                },
                "faces_made": ["side.wall", "side.floor"],
                "width_mm": 3.8304,
                "detail_mm": 0.9522
            }),
            warnings: vec![],
        }
    }
}

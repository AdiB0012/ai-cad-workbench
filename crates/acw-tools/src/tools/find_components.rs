//! `find_components@1`: the components of the user's library, such as
//! motors, servos and batteries (F-400; Appendix A, 2.31). The model finds
//! one here and never makes up a size (AD-04).

use acw_rules::component::Category;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};

/// The longest search text.
const MAX_TEXT: usize = 100;

// The categories of F-400 that are no standard part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum ComponentCategory {
    MotorBrushless,
    MotorBrushed,
    Esc,
    Servo,
    Receiver,
    Battery,
    Wheel,
    Gear,
    Spring,
    Shock,
    BallJoint,
    Differential,
    DriveShaft,
    Other,
}

impl From<Category> for ComponentCategory {
    fn from(category: Category) -> Self {
        match category {
            Category::MotorBrushless => Self::MotorBrushless,
            Category::MotorBrushed => Self::MotorBrushed,
            Category::Esc => Self::Esc,
            Category::Servo => Self::Servo,
            Category::Receiver => Self::Receiver,
            Category::Battery => Self::Battery,
            Category::Wheel => Self::Wheel,
            Category::Gear => Self::Gear,
            Category::Spring => Self::Spring,
            Category::Shock => Self::Shock,
            Category::BallJoint => Self::BallJoint,
            Category::Differential => Self::Differential,
            Category::DriveShaft => Self::DriveShaft,
            Category::Other => Self::Other,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindComponentsInput {
    /// Words of its kind, maker or model, such as servo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 100))]
    pub text: Option<String>,
}

impl Validate for FindComponentsInput {
    fn validate(&self) -> Result<(), Problem> {
        match &self.text {
            Some(text) if text.trim().is_empty() || text.chars().count() > MAX_TEXT => Err(
                Problem::new("text", format!("text is 1 to {MAX_TEXT} characters")),
            ),
            _ => Ok(()),
        }
    }
}

/// One component of the library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FoundComponent {
    /// What `add_component` takes it by.
    pub id: String,
    pub name: String,
    pub category: ComponentCategory,
    pub body: String,
    /// The mounting holes. None when the component has none, or nobody
    /// knows them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shaft: Option<String>,
    /// How a shock, a ball joint or a drive shaft goes from one end to the
    /// other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends: Option<String>,
    /// The hex a wheel is turned by, across its flats.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hex_mm: Option<f64>,
    /// The bearings it turns in, one on each side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bearings: Option<String>,
    /// The room it needs free around it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keeps_free: Vec<String>,
    /// The sizes nobody has checked on the real part yet.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_measured: Vec<String>,
    /// What it has though nobody knows the size.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_known: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FoundComponents {
    /// The best match first, 20 at most.
    pub components: Vec<FoundComponent>,
    /// How many more match.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub more_count: usize,
}

fn is_zero(count: &usize) -> bool {
    *count == 0
}

pub struct FindComponents;

impl Tool for FindComponents {
    const SPEC: ToolSpec = ToolSpec {
        name: "find_components",
        version: 1,
        group: Group::Component,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Rules],
        fit_critical: false,
        summary: "Bought parts in the user's library, with their sizes (F-400).",
        requirements: &["F-400", "F-402"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = FindComponentsInput;
    type Measure = FoundComponents;

    fn example() -> Example {
        Example {
            input: json!({ "text": "brushless motor" }),
            measure: json!({
                "components": [{
                    "id": "hobbywing-quicrun-3652sl-g2",
                    "name": "Hobbywing QuicRun 3652SL G2 4000KV",
                    "category": "motor_brushless",
                    "body": "36 mm round, 52 mm long",
                    "holes": "6 x M3, threaded, 5.5 mm deep",
                    "shaft": "3.175 mm round, 15 mm long",
                    "not_measured": ["the body", "the shaft", "the mounting holes"],
                    "not_known": ["the boss round the shaft"]
                }]
            }),
            warnings: vec![],
        }
    }
}

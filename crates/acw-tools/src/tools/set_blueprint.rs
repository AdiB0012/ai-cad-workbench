//! `set_blueprint@1`: an image laid on a plane at true scale, to design
//! along (F-700, F-704, F-103; Appendix A, 2.36).
//!
//! The user clicks two points on the image and gives their real distance.
//! The core works out where the image lies ([`acw_core::blueprint`]).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::keep_reference::EXAMPLE_IMAGE;
use crate::types::{BasePlane, Id};

/// Where the image lies, and what makes its size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Laid {
    /// An image the project holds (keep_reference).
    #[schemars(extend("pattern" = r"^[0-9a-f]{64}\.(png|jpg|webp)$"))]
    pub file: String,
    pub plane: BasePlane,
    /// Along the way the plane faces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_mm: Option<f64>,
    /// It is read from behind the plane, such as the left side of a car.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverse: Option<bool>,
    /// Counter-clockwise as it is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_deg: Option<f64>,
    /// The two points that give it its size, in pixels from the image's
    /// left and top edge.
    pub from_px: [f64; 2],
    pub to_px: [f64; 2],
    /// How far apart they are.
    #[schemars(extend("exclusiveMinimum" = 0, "maximum" = 1e7))]
    pub apart_mm: f64,
    /// That is the distance on the real thing, so the project's scale makes
    /// it smaller.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_size: Option<bool>,
    /// Where the first point lies in the plane's frame. Default: the origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_mm: Option<[f64; 2]>,
    /// 100 for an image nothing shows through.
    #[schemars(range(min = 5.0, max = 100.0))]
    pub opacity_pct: f64,
    /// A click in the view goes through it, and it cannot be moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetBlueprintInput {
    pub id: Id,
    /// Left out: the blueprint goes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blueprint: Option<Laid>,
}

impl Validate for SetBlueprintInput {}

/// What `set_blueprint@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BlueprintMeasure {
    pub id: String,
    /// The image's width and height in the project; none once it is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_mm: Option<[f64; 2]>,
}

pub struct SetBlueprint;

impl Tool for SetBlueprint {
    const SPEC: ToolSpec = ToolSpec {
        name: "set_blueprint",
        version: 1,
        group: Group::Component,
        effect: Effect::Propose,
        risk: Risk::NeverAi,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "The user lays an image of the project on a plane at true scale, moves it, or takes it away. It is a picture to design along, and in no part.",
        requirements: &["F-700", "F-704", "F-103"],
        errors: &[ErrorCode::InvalidInput, ErrorCode::Denied],
    };
    type Input = SetBlueprintInput;
    type Measure = BlueprintMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "id": "side_view",
                "blueprint": {
                    "file": EXAMPLE_IMAGE,
                    "plane": "XZ",
                    "from_px": [300, 420],
                    "to_px": [1300, 420],
                    "apart_mm": 3600,
                    "full_size": true,
                    "opacity_pct": 50
                }
            }),
            measure: json!({ "id": "side_view", "size_mm": [822.857, 308.571] }),
            warnings: vec![],
        }
    }
}

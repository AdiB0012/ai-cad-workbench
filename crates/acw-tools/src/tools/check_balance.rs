//! `check_balance@1`: what the whole car weighs, where, and on which axle
//! (F-406).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// Some providers refuse an input without the list of its fields.
#[schemars(extend("properties" = {}))]
pub struct CheckBalanceInput {}

impl Validate for CheckBalanceInput {}

/// Something the sum leaves out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct NotCounted {
    pub why: NotCountedWhy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    /// The bought part, such as `M3 × 8 screw`; left out for the part itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    pub count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum NotCountedWhy {
    /// Nobody said what it weighs.
    Unknown,
    /// Made for no printer and material yet.
    NoTarget,
    NotBuilt,
    /// Its rebuild is still to come.
    Waits,
    /// No body yet.
    Empty,
    /// No estimate can be made with its target.
    Refused,
    /// It has no place in the project, or fewer than there are pieces.
    Nowhere,
    /// A hole asks for it, and nobody drew it.
    NotDrawn,
}

/// What each axle carries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct AxlesMeasure {
    pub front_g: f64,
    pub rear_g: f64,
    pub front_pct: f64,
    /// How far that may be off, since the masses are estimates.
    pub off_points: f64,
    /// What the parameter front_weight_pct wants.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wanted_pct: Option<f64>,
    /// The centre of mass, ahead of the rear axle.
    pub ahead_mm: f64,
    pub above_ground_mm: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct BatteryMeasure {
    pub place: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// How many points the front axle gains when it goes 10 mm ahead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points_per_10_mm: Option<f64>,
    /// How far ahead it goes for the wanted split. Left out when it would
    /// pass an axle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ahead_to_wanted_mm: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct CableLength {
    pub name: String,
    /// With its margin. Left out while an end is not in the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_mm: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BalanceMeasure {
    /// Nothing is missing from the sum.
    pub complete: bool,
    /// All that is weighed.
    pub mass_g: f64,
    /// How far that may be off.
    pub off_g: f64,
    pub printed_g: f64,
    pub components_g: f64,
    /// Screws, nuts, inserts, bearings and shafts.
    pub standard_g: f64,
    /// In the project's space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centre_of_mass_mm: Option<[f64; 3]>,
    /// Left out for a project without two axles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axles: Option<AxlesMeasure>,
    /// What is missing from it.
    pub not_counted: Vec<NotCounted>,
    pub batteries: Vec<BatteryMeasure>,
    pub cables: Vec<CableLength>,
}

pub struct CheckBalance;

impl Tool for CheckBalance {
    const SPEC: ToolSpec = ToolSpec {
        name: "check_balance",
        version: 1,
        group: Group::Analysis,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker, Runs::Rules],
        fit_critical: false,
        summary: "The car's weight, axle split and cable lengths (F-406).",
        requirements: &["F-406"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = CheckBalanceInput;
    type Measure = BalanceMeasure;

    fn example() -> Example {
        Example {
            input: json!({}),
            measure: json!({
                "complete": false,
                "mass_g": 1184.6,
                "off_g": 31.2,
                "printed_g": 298.4,
                "components_g": 861.0,
                "standard_g": 25.2,
                "centre_of_mass_mm": [-16.4, 0.8, 41.7],
                "axles": {
                    "front_g": 521.2,
                    "rear_g": 663.4,
                    "front_pct": 44.0,
                    "off_points": 0.7,
                    "wanted_pct": 45.0,
                    "ahead_mm": 118.6,
                    "above_ground_mm": 41.7
                },
                "not_counted": [
                    { "why": "unknown", "part": "receiver", "item": "Example R4 receiver", "count": 1 }
                ],
                "batteries": [
                    { "place": "battery", "points_per_10_mm": 1.1, "ahead_to_wanted_mm": 9.1 }
                ],
                "cables": [{ "name": "battery_lead", "cut_mm": 145.0 }]
            }),
            warnings: vec![],
        }
    }
}

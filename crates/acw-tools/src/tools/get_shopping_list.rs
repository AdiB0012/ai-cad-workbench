//! `get_shopping_list@1`: what to print and what to buy (F-706).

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
pub struct GetShoppingListInput {}

impl Validate for GetShoppingListInput {}

/// A part to print.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct PrintedLine {
    pub part: String,
    pub count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    /// The estimated grams of all pieces together. None while the part has
    /// no shape, no target, or does not rebuild.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_g: Option<f64>,
}

/// Something to buy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct BuyLine {
    /// Such as `M3 × 8 screw`, or a component's maker and model.
    pub item: String,
    pub count: u32,
    /// The parts that need it.
    pub parts: Vec<String>,
    /// What one pack costs, as the user typed it in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<f64>,
    /// How many pieces a pack holds. None: one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supplier: Option<String>,
    /// What the packs for `count` cost.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShoppingMeasure {
    /// Each part, counted once for each place it stands at.
    pub printed: Vec<PrintedLine>,
    pub to_buy: Vec<BuyLine>,
    pub currency: String,
    /// What everything with a price costs. Filament is not in it.
    pub total_cost: f64,
    /// What is missing from the list, and what to look at.
    pub notes: Vec<String>,
}

pub struct GetShoppingList;

impl Tool for GetShoppingList {
    const SPEC: ToolSpec = ToolSpec {
        name: "get_shopping_list",
        version: 1,
        group: Group::Query,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "What to print and buy, with counts and prices (F-706).",
        requirements: &["F-706", "F-409"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = GetShoppingListInput;
    type Measure = ShoppingMeasure;

    fn example() -> Example {
        Example {
            input: json!({}),
            measure: json!({
                "printed": [
                    { "part": "motor_mount", "count": 1, "material": "PETG", "total_g": 18.4 },
                    { "part": "wheel", "count": 4, "material": "PLA", "total_g": 96.8 }
                ],
                "to_buy": [
                    { "item": "M3 × 5.7 heat insert", "count": 4, "parts": ["motor_mount"] },
                    { "item": "M3 × 8 screw", "count": 4, "parts": ["motor_mount"],
                      "price": 4.35, "pack_count": 50, "supplier": "Screw shop", "cost": 4.35 }
                ],
                "currency": "EUR",
                "total_cost": 4.35,
                "notes": ["Without a price: M3 × 5.7 heat insert."]
            }),
            warnings: vec![],
        }
    }
}

//! `set_prices@1`: what the user typed in about price and supplier
//! (F-409). The app looks no price up and buys nothing.

use std::collections::BTreeSet;

use acw_core::prices;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::{List, Text};

/// The most prices of one call.
pub const ITEMS: usize = prices::MAX_ITEMS;

/// What is noted for one thing on the list, in place of what was.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct ItemPrice {
    /// The key the shopping list gives it, such as screw.M3.8.
    pub item: Text<1, { prices::MAX_KEY_CHARS }>,
    /// What one pack costs, to the hundredth. 0 for what is there already;
    /// left out while nobody knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0, max = 1_000_000))]
    pub price: Option<f64>,
    /// How many pieces a pack holds. Default: 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 100_000))]
    pub pack_count: Option<u32>,
    /// Who sells it: a name or a link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supplier: Option<Text<1, { prices::MAX_SUPPLIER_CHARS }>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetPricesInput {
    /// Three capital letters for every price of the project, such as EUR. A
    /// change converts none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex(pattern = "^[A-Z]{3}$"))]
    pub currency: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<List<ItemPrice, 1, ITEMS>>,
}

impl Validate for SetPricesInput {
    fn validate(&self) -> Result<(), Problem> {
        if self.currency.is_none() && self.items.is_none() {
            return Err(Problem::new("items", "give prices or a currency"));
        }
        if self
            .currency
            .as_deref()
            .is_some_and(|code| !prices::is_currency(code))
        {
            return Err(Problem::new(
                "currency",
                "a currency is three capital letters, such as EUR",
            ));
        }
        let mut seen = BTreeSet::new();
        for (n, item) in self.items.iter().flat_map(List::iter).enumerate() {
            if !seen.insert(item.item.as_str()) {
                return Err(Problem::new(
                    format!("items[{n}].item"),
                    "the call names it twice",
                ));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PricesMeasure {
    pub currency: String,
    /// How many things have a price, also those that left the list.
    pub priced_count: usize,
}

pub struct SetPrices;

impl Tool for SetPrices {
    const SPEC: ToolSpec = ToolSpec {
        name: "set_prices",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        // A price is what the user knows, and no model may make one up
        // (AD-04).
        risk: Risk::NeverAi,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "The user types in what things on the shopping list cost and who sells them, or the currency.",
        requirements: &["F-409"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = SetPricesInput;
    type Measure = PricesMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "items": [
                    { "item": "screw.M3.8", "price": 4.35, "pack_count": 50, "supplier": "Screw shop" }
                ]
            }),
            measure: json!({ "currency": "EUR", "priced_count": 1 }),
            warnings: vec![],
        }
    }
}

//! What the things on the shopping list cost and where to buy them, as the
//! user types it in (F-409; architecture, "Shopping list"). The app looks no
//! price up and buys nothing.
//!
//! [`Prices`] is what `prices.json` holds. A price is kept under the key of
//! what it is for ([`crate::gist::Item::key`]), so it is still there when an
//! edit takes the last M3 screw out of the model and another brings it back.
//! A change replaces the prices whole, so undo brings back exactly the ones
//! before.
//!
//! Money is counted in hundredths ([`Price::cost`]), so a sum is exact.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::display;

/// The schema version of `prices.json` this module reads and writes.
pub const SCHEMA_VERSION: u32 = 1;

/// The currency of a project that names none.
pub const DEFAULT_CURRENCY: &str = "EUR";

/// The most things with a price.
pub const MAX_ITEMS: usize = 1000;

/// The longest key: a component's id is the longest part of one.
pub const MAX_KEY_CHARS: usize = 200;

/// The most characters of a supplier. A link to a shop fits.
pub const MAX_SUPPLIER_CHARS: usize = 200;

/// The highest price of one pack.
pub const MAX_PRICE: f64 = 1_000_000.0;

/// The most pieces in one pack.
pub const MAX_PACK: u32 = 100_000;

/// The project's prices.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prices {
    /// Three capital letters, such as `EUR`, for every price. Without it,
    /// [`DEFAULT_CURRENCY`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    /// By [`crate::gist::Item::key`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub items: BTreeMap<String, Price>,
}

/// What the user noted for one thing on the list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Price {
    /// What one pack costs. 0 for what is there already.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<f64>,
    /// How many pieces are in a pack.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub pack: u32,
    /// Who sells it: a name or a link, as text (NF-12).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supplier: Option<String>,
}

fn one() -> u32 {
    1
}

// serde hands a field over by reference.
#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_one(pack: &u32) -> bool {
    *pack == 1
}

impl Default for Price {
    fn default() -> Self {
        Self {
            price: None,
            pack: 1,
            supplier: None,
        }
    }
}

/// `amount` in hundredths.
pub fn cents(amount: f64) -> i64 {
    // The bounds of a price keep it far below what an i64 holds.
    (amount * 100.0).round() as i64
}

/// An amount of hundredths as the number a file and the window hold.
pub fn amount(cents: i64) -> f64 {
    cents as f64 / 100.0
}

/// Whether `code` is written as a currency is: three capital letters.
pub fn is_currency(code: &str) -> bool {
    code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase())
}

impl Price {
    /// Whether it says nothing.
    pub fn is_empty(&self) -> bool {
        self.price.is_none() && self.supplier.is_none() && self.pack == 1
    }

    /// How many packs `count` pieces take: a pack is bought whole.
    pub fn packs(&self, count: u32) -> u32 {
        count.div_ceil(self.pack.max(1))
    }

    /// What `count` pieces cost, in hundredths. `None` without a price.
    pub fn cost(&self, count: u32) -> Option<i64> {
        let price = cents(self.price?);
        Some(price.saturating_mul(i64::from(self.packs(count))))
    }

    /// What is wrong with it, in a sentence, or `None` when it can be kept.
    pub fn problem(&self) -> Option<String> {
        if let Some(price) = self.price {
            if !(price.is_finite() && (0.0..=MAX_PRICE).contains(&price)) {
                return Some(format!("a price is from 0 to {MAX_PRICE}"));
            }
            if (price * 100.0 - (price * 100.0).round()).abs() > 1e-6 {
                return Some("a price has at most two digits after the point".into());
            }
        }
        if !(1..=MAX_PACK).contains(&self.pack) {
            return Some(format!("a pack holds 1 to {MAX_PACK} pieces"));
        }
        let supplier = self.supplier.as_deref()?;
        if supplier.trim() != supplier || supplier.is_empty() {
            return Some("a supplier's name does not begin or end with a space".into());
        }
        if supplier.chars().any(display::unseen) {
            return Some("a supplier is one line of plain text".into());
        }
        (supplier.chars().count() > MAX_SUPPLIER_CHARS)
            .then(|| format!("a supplier has at most {MAX_SUPPLIER_CHARS} characters"))
    }
}

impl Prices {
    /// Whether nothing was typed in.
    pub fn is_empty(&self) -> bool {
        self.currency.is_none() && self.items.is_empty()
    }

    pub fn currency(&self) -> &str {
        self.currency.as_deref().unwrap_or(DEFAULT_CURRENCY)
    }

    /// What is wrong with the prices, in a sentence, or `None` when they can
    /// be kept.
    pub fn problem(&self) -> Option<String> {
        if self.currency.as_deref().is_some_and(|c| !is_currency(c)) {
            return Some("a currency is three capital letters, such as EUR".into());
        }
        if self.items.len() > MAX_ITEMS {
            return Some(format!(
                "there are {} of them, and at most {MAX_ITEMS} fit",
                self.items.len()
            ));
        }
        self.items.iter().find_map(|(key, price)| {
            if key.is_empty() || key.chars().count() > MAX_KEY_CHARS {
                return Some(format!("a key has 1 to {MAX_KEY_CHARS} characters"));
            }
            price.problem().map(|why| format!("{key:?}: {why}"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pack_is_bought_whole_and_the_cost_is_exact() {
        let screws = Price {
            price: Some(4.35),
            pack: 50,
            supplier: None,
        };
        assert_eq!((screws.packs(1), screws.cost(1)), (1, Some(435)));
        assert_eq!((screws.packs(50), screws.cost(50)), (1, Some(435)));
        assert_eq!((screws.packs(51), screws.cost(51)), (2, Some(870)));
        assert_eq!((screws.packs(0), screws.cost(0)), (0, Some(0)));
        // As f64, 0.1 three times is 0.30000000000000004.
        let one = Price {
            price: Some(0.1),
            ..Price::default()
        };
        assert_eq!(amount(one.cost(3).unwrap_or_default()), 0.3);
        assert_eq!(Price::default().cost(3), None);
    }

    #[test]
    fn a_price_that_cannot_be_kept_says_why() {
        let price = |price: f64, pack: u32, supplier: Option<&str>| Price {
            price: Some(price),
            pack,
            supplier: supplier.map(str::to_owned),
        };
        for (bad, why) in [
            (price(-0.01, 1, None), "from 0 to"),
            (price(f64::NAN, 1, None), "from 0 to"),
            (price(1_000_001.0, 1, None), "from 0 to"),
            (price(0.005, 1, None), "two digits"),
            (price(1.0, 0, None), "a pack holds"),
            (price(1.0, 100_001, None), "a pack holds"),
            (price(1.0, 1, Some("")), "a space"),
            (price(1.0, 1, Some(" shop")), "a space"),
            (price(1.0, 1, Some("a\nb")), "one line"),
            (price(1.0, 1, Some("shop\u{202e}moc")), "plain text"),
            (price(1.0, 1, Some(&"x".repeat(201))), "at most 200"),
        ] {
            let said = bad.problem().unwrap_or_default();
            assert!(said.contains(why), "{bad:?}: {said:?}");
        }
        for good in [price(0.0, 1, None), price(19.99, 100, Some("Shop, Köln"))] {
            assert_eq!(good.problem(), None, "{good:?}");
        }
        let one = |currency: &str| Prices {
            currency: Some(currency.into()),
            items: BTreeMap::new(),
        };
        assert_eq!(one("CHF").problem(), None);
        assert!(one("€").problem().is_some() && one("eur").problem().is_some());
        assert_eq!(Prices::default().currency(), "EUR");
    }

    #[test]
    fn a_file_says_only_what_was_typed() {
        let prices: Prices = serde_json::from_str(
            r#"{"items":{"screw.M3.8":{"price":4.35,"pack":50},"bearing.608":{"supplier":"Shop"}}}"#,
        )
        .unwrap_or_default();
        assert_eq!(prices.items["bearing.608"].pack, 1);
        assert_eq!(
            serde_json::to_string(&prices).unwrap_or_default(),
            r#"{"items":{"bearing.608":{"supplier":"Shop"},"screw.M3.8":{"price":4.35,"pack":50}}}"#
        );
    }
}

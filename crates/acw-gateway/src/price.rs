//! What a model's tokens cost, so a turn can stop at its cost limit and
//! the ledger can count it (F-209, F-305; docs/architecture.md,
//! "Gateway" and "Guardrails").
//!
//! The built-in prices are the provider's list prices in US dollars per
//! million tokens, as its pricing page gave them on the date [`SOURCE`]
//! names. Usage comes from the provider's own report of each reply
//! ([`Usage`]). The user's own price for a model, from Settings, goes over
//! the built-in one; the app keeps those. A model with neither has no
//! known cost: its turns keep their other limits.

use crate::Usage;

/// Where the Claude prices come from, and when they were read.
pub const SOURCE: &str = "https://platform.claude.com/docs/en/about-claude/pricing, 2026-12-19";

/// What a million tokens of a model cost, in US dollars.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Price {
    pub input_usd_per_mtok: f64,
    pub output_usd_per_mtok: f64,
    /// Higher prices for a request whose prompt is longer than a
    /// threshold, as Haiku 5.5 has them. Each request is priced on its
    /// own.
    pub long_prompt: Option<LongPrompt>,
}

/// The prices of a request whose prompt has more than `over_tokens`
/// input tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LongPrompt {
    pub over_tokens: u64,
    pub input_usd_per_mtok: f64,
    pub output_usd_per_mtok: f64,
}

impl Price {
    /// A model that costs nothing per token, such as one on the user's
    /// own computer.
    pub const FREE: Self = Self::flat(0.0, 0.0);

    /// One input and one output price for every request, such as a price
    /// the user sets.
    pub const fn flat(input_usd_per_mtok: f64, output_usd_per_mtok: f64) -> Self {
        Self {
            input_usd_per_mtok,
            output_usd_per_mtok,
            long_prompt: None,
        }
    }

    /// What one reply's tokens cost, in US dollars.
    pub fn cost_usd(&self, usage: Usage) -> f64 {
        let (input, output) = match self.long_prompt {
            Some(long) if usage.input_tokens > long.over_tokens => {
                (long.input_usd_per_mtok, long.output_usd_per_mtok)
            }
            _ => (self.input_usd_per_mtok, self.output_usd_per_mtok),
        };
        (usage.input_tokens as f64 * input + usage.output_tokens as f64 * output) / 1_000_000.0
    }
}

/// The list price of a Claude model on the Messages API, by its id. A
/// model the table does not name has no known price.
pub fn claude(model: &str) -> Option<Price> {
    match model {
        "claude-sonnet-5-5" => Some(Price::flat(2.0, 10.0)),
        "claude-opus-5-5" => Some(Price::flat(4.0, 20.0)),
        "claude-haiku-5-5" => Some(Price {
            input_usd_per_mtok: 0.10,
            output_usd_per_mtok: 0.50,
            long_prompt: Some(LongPrompt {
                over_tokens: 100_000,
                input_usd_per_mtok: 0.50,
                output_usd_per_mtok: 2.50,
            }),
        }),
        "claude-fable-5-2" => Some(Price::flat(8.0, 40.0)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(input_tokens: u64, output_tokens: u64) -> Usage {
        Usage {
            input_tokens,
            output_tokens,
        }
    }

    #[test]
    fn a_reply_costs_its_tokens_at_the_model_s_prices() {
        let sonnet = claude("claude-sonnet-5-5").unwrap();
        // 100,000 input tokens at $2 and 10,000 output tokens at $10 per
        // million: $0.20 and $0.10.
        let cost = sonnet.cost_usd(usage(100_000, 10_000));
        assert!((cost - 0.30).abs() < 1e-12, "{cost}");
        assert_eq!(Price::FREE.cost_usd(usage(1_000_000, 1_000_000)), 0.0);
    }

    #[test]
    fn a_long_prompt_pays_the_higher_prices_for_the_whole_request() {
        let haiku = claude("claude-haiku-5-5").unwrap();
        let short = haiku.cost_usd(usage(100_000, 1_000_000));
        assert!((short - (0.01 + 0.50)).abs() < 1e-12, "{short}");
        let long = haiku.cost_usd(usage(100_001, 1_000_000));
        assert!(
            (long - (100_001.0 * 0.50 / 1e6 + 2.50)).abs() < 1e-12,
            "{long}"
        );
    }

    #[test]
    fn every_model_of_the_menu_has_a_price_and_others_have_none() {
        for (id, _) in crate::anthropic::MODELS {
            assert!(claude(id).is_some(), "{id} has no price");
        }
        assert_eq!(claude("claude-sonnet-5-5[1m]"), None);
        assert_eq!(claude("gpt-5"), None);
    }
}

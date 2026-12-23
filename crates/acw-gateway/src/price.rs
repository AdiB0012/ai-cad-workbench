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
pub const SOURCE: &str = "https://platform.claude.com/docs/en/about-claude/pricing, 2026-12-23";

/// What a million tokens of a model cost, in US dollars.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Price {
    pub input_usd_per_mtok: f64,
    pub output_usd_per_mtok: f64,
    /// An input token the provider read from its prompt cache.
    pub cache_read_usd_per_mtok: f64,
    /// An input token the provider wrote to its prompt cache, for the 5
    /// minutes the Anthropic adapter asks for.
    pub cache_write_usd_per_mtok: f64,
    /// Higher prices for a request whose prompt is longer than a
    /// threshold, as Haiku 5.5 has them. Each request is priced on its
    /// own.
    pub long_prompt: Option<LongPrompt>,
}

/// The prices of a request whose prompt has more than `over_tokens`
/// input tokens, cached ones included.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LongPrompt {
    pub over_tokens: u64,
    pub input_usd_per_mtok: f64,
    pub output_usd_per_mtok: f64,
    pub cache_read_usd_per_mtok: f64,
    pub cache_write_usd_per_mtok: f64,
}

impl Price {
    /// A model that costs nothing per token, such as one on the user's
    /// own computer.
    pub const FREE: Self = Self::flat(0.0, 0.0);

    /// One input and one output price for every request, such as a price
    /// the user sets. A cached token costs what any input token does.
    pub const fn flat(input_usd_per_mtok: f64, output_usd_per_mtok: f64) -> Self {
        Self {
            input_usd_per_mtok,
            output_usd_per_mtok,
            cache_read_usd_per_mtok: input_usd_per_mtok,
            cache_write_usd_per_mtok: input_usd_per_mtok,
            long_prompt: None,
        }
    }

    /// The same price with prices of its own for cached tokens.
    pub const fn cached(mut self, read_usd_per_mtok: f64, write_usd_per_mtok: f64) -> Self {
        self.cache_read_usd_per_mtok = read_usd_per_mtok;
        self.cache_write_usd_per_mtok = write_usd_per_mtok;
        self
    }

    /// A price the user set for the Claude model `model`: its cached
    /// tokens keep the share of the input price that the list price gives
    /// them. A model the list does not name takes [`CACHE_READ_SHARE`] and
    /// [`CACHE_WRITE_SHARE`].
    pub fn cached_as_claude(self, model: &str) -> Self {
        let (read, write) = claude(model).map_or((CACHE_READ_SHARE, CACHE_WRITE_SHARE), |list| {
            (
                list.cache_read_usd_per_mtok / list.input_usd_per_mtok,
                list.cache_write_usd_per_mtok / list.input_usd_per_mtok,
            )
        });
        let input = self.input_usd_per_mtok;
        self.cached(input * read, input * write)
    }

    /// What one reply's tokens cost, in US dollars.
    pub fn cost_usd(&self, usage: Usage) -> f64 {
        let (input, output, read, write) = match self.long_prompt {
            Some(long) if usage.input_tokens > long.over_tokens => (
                long.input_usd_per_mtok,
                long.output_usd_per_mtok,
                long.cache_read_usd_per_mtok,
                long.cache_write_usd_per_mtok,
            ),
            _ => (
                self.input_usd_per_mtok,
                self.output_usd_per_mtok,
                self.cache_read_usd_per_mtok,
                self.cache_write_usd_per_mtok,
            ),
        };
        let plain = usage
            .input_tokens
            .saturating_sub(usage.cache_read_tokens)
            .saturating_sub(usage.cache_write_tokens);
        (plain as f64 * input
            + usage.cache_read_tokens as f64 * read
            + usage.cache_write_tokens as f64 * write
            + usage.output_tokens as f64 * output)
            / 1_000_000.0
    }
}

/// What a token read from the cache costs on most Claude models, as a share
/// of the input price. The newest models cost less.
pub const CACHE_READ_SHARE: f64 = 0.1;

/// What a token written to the 5-minute cache costs on every Claude model,
/// as a share of the input price.
pub const CACHE_WRITE_SHARE: f64 = 1.25;

/// The list price of a Claude model on the Messages API, by its id. A
/// model the table does not name has no known price.
pub fn claude(model: &str) -> Option<Price> {
    match model {
        "claude-sonnet-5-6" | "claude-sonnet-5-5" => {
            Some(Price::flat(2.0, 10.0).cached(0.10, 2.50))
        }
        "claude-opus-5-6" | "claude-opus-5-5" => Some(Price::flat(4.0, 20.0).cached(0.20, 5.0)),
        "claude-haiku-5-5" => Some(Price {
            long_prompt: Some(LongPrompt {
                over_tokens: 100_000,
                input_usd_per_mtok: 0.50,
                output_usd_per_mtok: 2.50,
                cache_read_usd_per_mtok: 0.05,
                cache_write_usd_per_mtok: 0.625,
            }),
            ..Price::flat(0.10, 0.50).cached(0.01, 0.125)
        }),
        "claude-fable-5-2" => Some(Price::flat(8.0, 40.0).cached(0.20, 10.0)),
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
            ..Usage::default()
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
    fn cached_tokens_cost_their_own_prices() {
        let sonnet = claude("claude-sonnet-5-5").unwrap();
        // A million input tokens: 700,000 read at $0.10, 200,000 written at
        // $2.50 and 100,000 at $2.
        let cached = Usage {
            cache_read_tokens: 700_000,
            cache_write_tokens: 200_000,
            ..usage(1_000_000, 0)
        };
        let cost = sonnet.cost_usd(cached);
        assert!((cost - (0.07 + 0.50 + 0.20)).abs() < 1e-12, "{cost}");
        // A price without cache prices counts them as any input token.
        let cost = Price::flat(2.0, 10.0).cost_usd(cached);
        assert!((cost - 2.0).abs() < 1e-12, "{cost}");
        // Cached tokens count towards the long-prompt threshold.
        let haiku = claude("claude-haiku-5-5").unwrap();
        let cost = haiku.cost_usd(Usage {
            cache_read_tokens: 150_000,
            ..usage(150_000, 0)
        });
        assert!((cost - 150_000.0 * 0.05 / 1e6).abs() < 1e-12, "{cost}");
    }

    #[test]
    fn a_price_the_user_sets_keeps_the_share_of_cached_tokens() {
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-12, "{a} is not {b}");
        // Half the list price of Sonnet 5.5.
        let half = Price::flat(1.0, 5.0).cached_as_claude("claude-sonnet-5-5");
        near(half.cache_read_usd_per_mtok, 0.05);
        near(half.cache_write_usd_per_mtok, 1.25);
        let other = Price::flat(3.0, 15.0).cached_as_claude("claude-sonnet-4-6");
        near(other.cache_read_usd_per_mtok, 0.30);
        near(other.cache_write_usd_per_mtok, 3.75);
    }

    #[test]
    fn every_model_of_the_menu_has_a_price_and_others_have_none() {
        for (id, _) in crate::anthropic::MODELS {
            assert!(claude(id).is_some(), "{id} has no price");
        }
        // The 5.6 models cost what the 5.5 ones do.
        for line in ["sonnet", "opus"] {
            let price = |version: &str| claude(&format!("claude-{line}-{version}")).unwrap();
            assert_eq!(price("5-6"), price("5-5"), "{line}");
        }
        assert_eq!(claude("claude-sonnet-5-5[1m]"), None);
        assert_eq!(claude("gpt-5"), None);
    }
}

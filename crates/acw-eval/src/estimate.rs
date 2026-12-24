//! What a run of the suite costs on each Claude model, before anyone pays
//! for one (ACW-74: the owner decides on the first full run and on a
//! nightly schedule).
//!
//! A run of the reference solutions sends the requests a real model's run
//! would send, through the same agent: the instructions, the tool lists,
//! the model summary and the growing conversation. Its replies report the
//! tokens the context builder estimates (F-307). Two factors turn that into
//! dollars: [`COUNTED`], what Claude counts for the same text, gives the
//! least a run costs; [`MORE_REPLIES`], what a real model does beyond the
//! reference solution, gives the figure to plan with. A real run's own
//! results say what it did cost.

use std::fmt::Write as _;

use acw_gateway::Price;
use acw_gateway::anthropic::MODELS;

use crate::report::RunResult;

/// How many tokens Claude counts for one the context builder estimates. The
/// live check of 2026-12-21 sent Act's tool list: Claude Sonnet 5.5 counted
/// 17,532 tokens, and the estimate for its 36,620 bytes is about 12,500.
pub const COUNTED: f64 = 1.4;

/// How many times the reference run's requests a real model is taken to
/// send: it reads the model before it builds, thinks, takes smaller steps
/// and repairs failed calls. It held for the 20 tasks of R1: planned at
/// about $2.40 on Claude Sonnet 5.5, the two runs of 2026-12-23 cost $2.63
/// and $2.42. The harder tasks may take more; their first run will show it.
pub const MORE_REPLIES: f64 = 2.0;

/// The cost of one run on one model.
#[derive(Debug, Clone, PartialEq)]
pub struct Cost {
    pub model: &'static str,
    /// The reference run's tokens as Claude counts them: the least a run
    /// costs.
    pub least_usd: f64,
    /// [`MORE_REPLIES`] times that.
    pub planning_usd: f64,
}

/// The cost of a run like `reference` on each Claude model of the app's
/// menu, at its list price (`acw_gateway::price`). Each request is far
/// below a long-prompt threshold, so the base prices apply.
pub fn costs(reference: &RunResult) -> Vec<Cost> {
    let u = &reference.usage;
    let tokens = acw_gateway::Usage {
        input_tokens: u.input_tokens,
        cache_read_tokens: u.cache_read_tokens,
        cache_write_tokens: u.cache_write_tokens,
        output_tokens: u.output_tokens,
    };
    MODELS
        .iter()
        .filter_map(|(id, _)| {
            let price = Price {
                long_prompt: None,
                ..acw_gateway::price::claude(id)?
            };
            let least = COUNTED * price.cost_usd(tokens);
            Some(Cost {
                model: id,
                least_usd: least,
                planning_usd: least * MORE_REPLIES,
            })
        })
        .collect()
}

/// The estimate as Markdown: per run and per month of nightly runs.
pub fn render(reference: &RunResult, runs_per_month: u32) -> String {
    let mut out = String::new();
    let u = &reference.usage;
    let _ = writeln!(out, "# What a run of the evaluation suite costs");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "From a run of the {} reference solutions ({} replies, {} tool calls): \
         {} input tokens, {:.0}% of them read from the prompt cache, and {} output \
         tokens by the context builder's estimate. \
         The largest request was about {} tokens.",
        reference.total.tasks,
        u.requests,
        u.tool_calls,
        u.input_tokens,
        u.cached_share() * 100.0,
        u.output_tokens,
        u.largest_input
    );
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "Claude counts about {COUNTED} tokens for one of these (measured), which \
         gives the least a run costs. A real model also reads before it builds, \
         thinks and repairs failed calls: the planning column takes \
         {MORE_REPLIES} times as many, as the two real runs of 2026-12-23 did on \
         the 20 tasks of R1. Harder tasks may take more. \
         Prices: `acw_gateway::price`, with the prompt cache's own prices for what \
         it reads and writes."
    );
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "| Model | One run, at least | One run, planning | Nightly for a month ({runs_per_month} runs), planning |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- |");
    for cost in costs(reference) {
        let _ = writeln!(
            out,
            "| {} | ${:.2} | ${:.2} | ${:.2} |",
            cost.model,
            cost.least_usd,
            cost.planning_usd,
            cost.planning_usd * f64::from(runs_per_month)
        );
    }
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "Claude on the plan (claude-code:) and a local model (openai-compatible: on \
         this computer) cost nothing per token. GitHub Actions minutes come on top \
         for a run in CI: the reference run took {:.0} s here, a real run waits for \
         the model as well.",
        u.seconds
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::{TaskResult, Usage};
    use crate::task::Group;

    #[test]
    fn a_run_costs_its_tokens_at_each_model_s_list_price() {
        let task = TaskResult {
            id: "a".into(),
            group: Group::Simple,
            title: "a".into(),
            passed: true,
            rounds: vec![],
            usage: Usage {
                requests: 10,
                input_tokens: 1_000_000,
                cache_read_tokens: 700_000,
                cache_write_tokens: 200_000,
                output_tokens: 100_000,
                largest_input: 180_000,
                ..Usage::default()
            },
            error: None,
        };
        let run = RunResult::new("reference".into(), "t".into(), None, true, None, vec![task]);
        let costs = costs(&run);
        let sonnet = costs
            .iter()
            .find(|c| c.model == "claude-sonnet-5-5")
            .unwrap();
        // 0.7M input read from the cache at $0.10, 0.2M written to it at
        // $2.50, 0.1M at $2, and 0.1M output at $10, as Claude counts them.
        let usd = 0.07 + 0.50 + 0.20 + 1.0;
        assert!(
            (sonnet.least_usd - usd * COUNTED).abs() < 1e-9,
            "{sonnet:?}"
        );
        assert!((sonnet.planning_usd - usd * COUNTED * MORE_REPLIES).abs() < 1e-9);
        let haiku = costs
            .iter()
            .find(|c| c.model == "claude-haiku-5-5")
            .unwrap();
        // The base prices, though the run's total is past the long-prompt
        // threshold: each request is far below it.
        assert!(
            (haiku.least_usd - (0.007 + 0.025 + 0.01 + 0.05) * COUNTED).abs() < 1e-9,
            "{haiku:?}"
        );
        let text = render(&run, 30);
        assert!(
            text.contains("| claude-sonnet-5-5 | $2.48 | $4.96 | $148.68 |"),
            "{text}"
        );
        assert!(text.contains("about 180000 tokens"), "{text}");
    }
}

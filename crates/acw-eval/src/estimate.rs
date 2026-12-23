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
//! reference solution, gives the figure to plan with. A real run's results
//! replace both.

use std::fmt::Write as _;

use acw_gateway::anthropic::MODELS;

use crate::report::RunResult;

/// How many tokens Claude counts for one the context builder estimates. The
/// live check of 2026-12-21 sent Act's tool list: Claude Sonnet 5.5 counted
/// 17,532 tokens, and the estimate for its 36,620 bytes is about 12,500.
pub const COUNTED: f64 = 1.4;

/// How many times the reference run's requests a real model is taken to
/// send: it reads the model before it builds, thinks, takes smaller steps
/// and repairs failed calls. A guess until the first real run.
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
    let input = reference.usage.input_tokens as f64;
    let output = reference.usage.output_tokens as f64;
    MODELS
        .iter()
        .filter_map(|(id, _)| {
            let price = acw_gateway::price::claude(id)?;
            let least = COUNTED
                * (input * price.input_usd_per_mtok + output * price.output_usd_per_mtok)
                / 1_000_000.0;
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
         {} input and {} output tokens by the context builder's estimate. \
         The largest request was about {} tokens.",
        reference.total.tasks,
        u.requests,
        u.tool_calls,
        u.input_tokens,
        u.output_tokens,
        largest_request(reference)
    );
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "Claude counts about {COUNTED} tokens for one of these (measured), which \
         gives the least a run costs. A real model also reads before it builds, \
         thinks and repairs failed calls: the planning column takes \
         {MORE_REPLIES} times as many, a guess until a real run measures it. \
         Prices: `acw_gateway::price`, without prompt caching, which the app does \
         not use yet."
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

/// The tokens of the largest request, estimated from the run's tasks: the
/// mean request of the task with the largest one.
fn largest_request(run: &RunResult) -> u64 {
    run.tasks
        .iter()
        .filter(|t| t.usage.requests > 0)
        .map(|t| t.usage.input_tokens / t.usage.requests)
        .max()
        .unwrap_or(0)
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
                output_tokens: 100_000,
                ..Usage::default()
            },
            error: None,
        };
        let run = RunResult::new("reference".into(), "t".into(), None, None, vec![task]);
        let costs = costs(&run);
        let sonnet = costs
            .iter()
            .find(|c| c.model == "claude-sonnet-5-5")
            .unwrap();
        // 1M input at $2 and 0.1M output at $10, as Claude counts them.
        assert!(
            (sonnet.least_usd - 3.0 * COUNTED).abs() < 1e-9,
            "{sonnet:?}"
        );
        assert!((sonnet.planning_usd - 3.0 * COUNTED * MORE_REPLIES).abs() < 1e-9);
        let haiku = costs
            .iter()
            .find(|c| c.model == "claude-haiku-5-5")
            .unwrap();
        // The base prices, though the run's total is past the long-prompt
        // threshold: each request is far below it.
        assert!(
            (haiku.least_usd - (0.10 + 0.05) * COUNTED).abs() < 1e-9,
            "{haiku:?}"
        );
        let text = render(&run, 30);
        assert!(
            text.contains("| claude-sonnet-5-5 | $4.20 | $8.40 | $252.00 |"),
            "{text}"
        );
        assert!(text.contains("about 100000 tokens"), "{text}");
    }
}

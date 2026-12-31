//! What a run of tasks takes before anyone starts it: its cost and its time
//! (F-305, F-312; ACW-74: the owner decides on each run that costs money).
//!
//! A run of the reference solutions sends the requests a real model's run
//! would send, through the same agent: the instructions, the tool lists,
//! the model summary and the growing conversation. Its replies report the
//! tokens the context builder estimates (F-307). [`Needs`] keeps them for
//! each task in `eval/needs.json`, so the app can say what a run costs
//! without running anything. Two factors turn them into dollars:
//! [`COUNTED`], what Claude counts for the same text, gives the least a run
//! costs; [`MORE_REPLIES`], what a real model does beyond the reference
//! solution, gives the figure to plan with. A real run's own results say
//! what it did cost.

use std::collections::BTreeMap;
use std::path::Path;

use acw_gateway::Price;
use serde::{Deserialize, Serialize};

use super::Error;
use super::report::Usage;
use super::task::Task;

/// The file of the suite's folder that holds what each task takes.
pub const FILE: &str = "needs.json";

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

/// How long a real model takes for each of its replies, with the geometry
/// worker's part: 4.7 s in the run of 2026-12-24 on Claude Sonnet 5.5 (259
/// replies in 1213 s).
pub const SECONDS_A_REPLY: f64 = 5.0;

/// The same for a model on this computer, as a first guess: an 8 billion
/// parameter model on a graphics card with 12 GB took about 13 s for each
/// tool call on 2026-12-25. Another computer takes another time.
pub const SECONDS_A_REPLY_HERE: f64 = 15.0;

/// What one task takes, by its reference solution.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Need {
    /// The model's replies.
    pub replies: u64,
    /// By the context builder's estimate, with what a prompt cache holds.
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub output_tokens: u64,
}

impl Need {
    /// What a run of the reference solution used.
    pub fn of(usage: &Usage) -> Self {
        Self {
            replies: usage.requests,
            input_tokens: usage.input_tokens,
            cache_read_tokens: usage.cache_read_tokens,
            cache_write_tokens: usage.cache_write_tokens,
            output_tokens: usage.output_tokens,
        }
    }

    fn add(self, other: Self) -> Self {
        Self {
            replies: self.replies + other.replies,
            input_tokens: self.input_tokens + other.input_tokens,
            cache_read_tokens: self.cache_read_tokens + other.cache_read_tokens,
            cache_write_tokens: self.cache_write_tokens + other.cache_write_tokens,
            output_tokens: self.output_tokens + other.output_tokens,
        }
    }

    /// The least it costs at `price`, in US dollars. Each request is far
    /// below a long-prompt threshold, so the base prices apply.
    pub fn least_usd(&self, price: Price) -> f64 {
        let price = Price {
            long_prompt: None,
            ..price
        };
        COUNTED
            * price.cost_usd(acw_gateway::Usage {
                input_tokens: self.input_tokens,
                cache_read_tokens: self.cache_read_tokens,
                cache_write_tokens: self.cache_write_tokens,
                output_tokens: self.output_tokens,
            })
    }

    /// What to plan with at `price`, in US dollars.
    pub fn planning_usd(&self, price: Price) -> f64 {
        self.least_usd(price) * MORE_REPLIES
    }

    /// How long it takes a model that needs `a_reply` seconds for a reply.
    pub fn seconds(&self, a_reply: f64) -> f64 {
        self.replies as f64 * MORE_REPLIES * a_reply
    }
}

/// What each task of the suite takes, by its id.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Needs(pub BTreeMap<String, Need>);

impl Needs {
    /// Reads [`FILE`] in the suite's folder `root`.
    pub fn read(root: &Path) -> Result<Self, Error> {
        let path = root.join(FILE);
        let text = std::fs::read_to_string(&path).map_err(|e| Error::io(&path, &e))?;
        serde_json::from_str(&text).map_err(|e| Error::Task {
            file: path.display().to_string(),
            message: e.to_string(),
        })
    }

    /// What `tasks` take together. A task the file does not know counts as
    /// the average of the others.
    pub fn sum(&self, tasks: &[&Task]) -> Need {
        let known: Vec<Need> = tasks
            .iter()
            .filter_map(|task| self.0.get(&task.id).copied())
            .collect();
        let sum = known.iter().copied().fold(Need::default(), Need::add);
        if known.is_empty() || known.len() == tasks.len() {
            return sum;
        }
        let all = |n: u64| n * tasks.len() as u64 / known.len() as u64;
        Need {
            replies: all(sum.replies),
            input_tokens: all(sum.input_tokens),
            cache_read_tokens: all(sum.cache_read_tokens),
            cache_write_tokens: all(sum.cache_write_tokens),
            output_tokens: all(sum.output_tokens),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evaluation::task::Suite;

    fn need(replies: u64) -> Need {
        Need {
            replies,
            input_tokens: 100_000 * replies,
            cache_read_tokens: 80_000 * replies,
            cache_write_tokens: 10_000 * replies,
            output_tokens: 1_000 * replies,
        }
    }

    #[test]
    fn a_run_costs_the_tokens_of_its_tasks_and_lasts_as_long_as_their_replies() {
        let price = Price {
            input_usd_per_mtok: 2.0,
            output_usd_per_mtok: 10.0,
            cache_read_usd_per_mtok: 0.1,
            cache_write_usd_per_mtok: 2.5,
            long_prompt: None,
        };
        let need = need(10);
        // 0.1M input at $2, 0.8M read at $0.10, 0.1M written at $2.50 and
        // 0.01M output at $10, as Claude counts them.
        let usd = (0.2 + 0.08 + 0.25 + 0.1) * COUNTED;
        assert!((need.least_usd(price) - usd).abs() < 1e-9);
        assert!((need.planning_usd(price) - usd * MORE_REPLIES).abs() < 1e-9);
        assert!((need.seconds(5.0) - 50.0 * MORE_REPLIES).abs() < 1e-9);
    }

    #[test]
    fn a_task_the_file_does_not_know_counts_as_the_average_of_the_others() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval");
        let suite = Suite::load(&root).unwrap();
        let tasks: Vec<&Task> = suite.tasks.iter().take(3).collect();
        let mut needs = Needs::default();
        assert_eq!(needs.sum(&tasks), Need::default());
        needs.0.insert(tasks[0].id.clone(), need(10));
        needs.0.insert(tasks[1].id.clone(), need(20));
        assert_eq!(needs.sum(&tasks[..2]), need(30));
        assert_eq!(needs.sum(&tasks), need(45));
        assert_eq!(needs.sum(&[]), Need::default());
    }
}

//! A run's results: per task and in total, as JSON for the next run to
//! compare with, and as a summary a person reads (spec section 10: "Each
//! run is compared with the last").

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::Error;
use crate::task::Group;

/// The version of the results file. A file of another version is not
/// compared with.
pub const SCHEMA: u32 = 1;

/// One expectation of a round and whether it held: a hidden check, or how
/// the model went about the round.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    /// What was checked, such as `hole clearance M3` or `questions`.
    pub name: String,
    pub passed: bool,
    /// What was measured, or why it failed.
    pub detail: String,
}

impl Finding {
    pub fn pass(name: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            passed: true,
            detail: detail.into(),
        }
    }

    pub fn fail(name: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            passed: false,
            detail: detail.into(),
        }
    }
}

/// One round of a task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoundResult {
    /// The user's message.
    pub say: String,
    /// How the round ended: `accepted`, or why nothing was.
    pub ended: String,
    /// How the model went about it: questions, plan, Verify.
    pub behaviour: Vec<Finding>,
    /// The hidden checks of the saved project.
    pub checks: Vec<Finding>,
    pub passed: bool,
}

/// What a task used.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    /// The model's replies.
    pub requests: u64,
    /// The tool calls the model made, run or not.
    pub tool_calls: u64,
    /// The calls that failed or did not run.
    pub failed_calls: u64,
    /// Input and output tokens, as the provider reported them; estimated
    /// for the reference solutions.
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// What the tokens cost, in US dollars; `None` when the model's price
    /// is unknown.
    pub cost_usd: Option<f64>,
    /// The time the task took, the kernel's included.
    pub seconds: f64,
}

impl Usage {
    pub fn add(&mut self, other: &Usage) {
        self.requests += other.requests;
        self.tool_calls += other.tool_calls;
        self.failed_calls += other.failed_calls;
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
        self.cost_usd = match (self.cost_usd, other.cost_usd) {
            (Some(a), Some(b)) => Some(a + b),
            _ => None,
        };
        self.seconds += other.seconds;
    }
}

/// One task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskResult {
    pub id: String,
    pub group: Group,
    pub title: String,
    pub passed: bool,
    pub rounds: Vec<RoundResult>,
    pub usage: Usage,
    /// Why the task could not run at all, such as a setup step the app
    /// refused: the suite's fault, not the model's.
    pub error: Option<String>,
}

/// A group's share of the passed tasks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Tally {
    pub tasks: usize,
    pub passed: usize,
}

/// A whole run of the suite on one model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunResult {
    pub schema: u32,
    /// The model, such as `anthropic:claude-sonnet-5-5`.
    pub model: String,
    /// When the run started, RFC 3339 in UTC.
    pub started: String,
    /// The context window the turns went by, in tokens (F-307); `None`
    /// while it was unknown, which turns sizing off.
    pub window_tokens: Option<u32>,
    /// The git commit the run was built from, when known.
    pub commit: Option<String>,
    pub tasks: Vec<TaskResult>,
    pub total: Tally,
    pub groups: BTreeMap<String, Tally>,
    pub usage: Usage,
}

impl RunResult {
    /// The run's results from its tasks.
    pub fn new(
        model: String,
        started: String,
        window_tokens: Option<u32>,
        commit: Option<String>,
        tasks: Vec<TaskResult>,
    ) -> Self {
        let mut groups = BTreeMap::new();
        let mut usage = Usage {
            cost_usd: Some(0.0),
            ..Usage::default()
        };
        for group in Group::ALL {
            let of: Vec<_> = tasks.iter().filter(|t| t.group == group).collect();
            if !of.is_empty() {
                groups.insert(
                    group.name().to_string(),
                    Tally {
                        tasks: of.len(),
                        passed: of.iter().filter(|t| t.passed).count(),
                    },
                );
            }
        }
        for task in &tasks {
            usage.add(&task.usage);
        }
        let total = Tally {
            tasks: tasks.len(),
            passed: tasks.iter().filter(|t| t.passed).count(),
        };
        Self {
            schema: SCHEMA,
            model,
            started,
            window_tokens,
            commit,
            tasks,
            total,
            groups,
            usage,
        }
    }

    /// The share of passed tasks, from 0 to 1.
    pub fn pass_rate(&self) -> f64 {
        rate(self.total)
    }

    pub fn read(path: &Path) -> Result<Self, Error> {
        let text = std::fs::read_to_string(path).map_err(|e| Error::io(path, &e))?;
        serde_json::from_str(&text).map_err(|e| Error::Task {
            file: path.display().to_string(),
            message: e.to_string(),
        })
    }

    pub fn write(&self, path: &Path) -> Result<(), Error> {
        let text = serde_json::to_string_pretty(self).map_err(|e| Error::Io {
            path: path.display().to_string(),
            message: e.to_string(),
        })?;
        std::fs::write(path, text + "\n").map_err(|e| Error::io(path, &e))
    }
}

fn rate(tally: Tally) -> f64 {
    if tally.tasks == 0 {
        0.0
    } else {
        tally.passed as f64 / tally.tasks as f64
    }
}

fn pct(share: f64) -> String {
    format!("{:.0}%", share * 100.0)
}

fn usd(cost: Option<f64>) -> String {
    cost.map_or_else(|| "unknown".into(), |c| format!("${c:.2}"))
}

/// How a run differs from the one before it on the same model.
#[derive(Debug, Clone, PartialEq)]
pub struct Comparison {
    /// The earlier run's start.
    pub before: String,
    /// The change in pass rate, in points of 1.
    pub pass_rate: f64,
    /// Tasks that passed before and fail now.
    pub worse: Vec<String>,
    /// Tasks that failed before and pass now.
    pub better: Vec<String>,
    /// Tasks of this run that the earlier one did not have.
    pub new: Vec<String>,
    pub tokens_before: u64,
    pub tokens_now: u64,
}

impl Comparison {
    /// `now` against `before`, task by task. `None` when `before` is of
    /// another results version.
    pub fn of(before: &RunResult, now: &RunResult) -> Option<Self> {
        if before.schema != SCHEMA {
            return None;
        }
        let passed =
            |run: &RunResult, id: &str| run.tasks.iter().find(|t| t.id == id).map(|t| t.passed);
        let mut worse = Vec::new();
        let mut better = Vec::new();
        let mut new = Vec::new();
        for task in &now.tasks {
            match passed(before, &task.id) {
                Some(true) if !task.passed => worse.push(task.id.clone()),
                Some(false) if task.passed => better.push(task.id.clone()),
                None => new.push(task.id.clone()),
                _ => {}
            }
        }
        let tokens = |run: &RunResult| run.usage.input_tokens + run.usage.output_tokens;
        Some(Self {
            before: before.started.clone(),
            pass_rate: now.pass_rate() - before.pass_rate(),
            worse,
            better,
            new,
            tokens_before: tokens(before),
            tokens_now: tokens(now),
        })
    }

    /// Whether the run got worse: a task that passed fails now.
    pub fn regressed(&self) -> bool {
        !self.worse.is_empty()
    }
}

/// The run's summary in Markdown, with the comparison when there is one.
pub fn summary(run: &RunResult, comparison: Option<&Comparison>, min_pass: Option<f64>) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Agent evaluation: {}", run.model);
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "Started {}{}. Context window: {}.",
        run.started,
        run.commit
            .as_ref()
            .map(|c| format!(" on commit {c}"))
            .unwrap_or_default(),
        run.window_tokens
            .map_or_else(|| "unknown, no sizing".into(), |w| format!("{w} tokens"))
    );
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "**Pass rate: {} ({} of {} tasks).**{}",
        pct(run.pass_rate()),
        run.total.passed,
        run.total.tasks,
        min_pass
            .map(|m| {
                let verdict = if run.pass_rate() + 1e-9 >= m {
                    "meets"
                } else {
                    "misses"
                };
                format!(" It {verdict} the bar of {}.", pct(m))
            })
            .unwrap_or_default()
    );
    let groups: Vec<String> = run
        .groups
        .iter()
        .map(|(g, t)| format!("{g} {} of {}", t.passed, t.tasks))
        .collect();
    let _ = writeln!(out, "By group: {}.", groups.join(", "));
    let u = &run.usage;
    let _ = writeln!(
        out,
        "Used {} replies, {} tool calls ({} failed), {} input and {} output tokens, {} and {:.0} s.",
        u.requests,
        u.tool_calls,
        u.failed_calls,
        u.input_tokens,
        u.output_tokens,
        usd(u.cost_usd),
        u.seconds
    );
    if let Some(c) = comparison {
        let _ = writeln!(out);
        let _ = writeln!(out, "## Against the run of {}", c.before);
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "Pass rate {:+.0} points. Tokens {} before, {} now.",
            c.pass_rate * 100.0,
            c.tokens_before,
            c.tokens_now
        );
        let list = |ids: &[String]| {
            if ids.is_empty() {
                "none".to_string()
            } else {
                ids.join(", ")
            }
        };
        let _ = writeln!(out, "- Passed before, fail now: {}", list(&c.worse));
        let _ = writeln!(out, "- Failed before, pass now: {}", list(&c.better));
        if !c.new.is_empty() {
            let _ = writeln!(out, "- New tasks: {}", list(&c.new));
        }
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "## Tasks");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "| Task | Group | Result | Replies | Calls | Tokens | Cost | Time |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- | --- | --- |");
    for t in &run.tasks {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} | {} | {:.0} s |",
            t.id,
            t.group.name(),
            if t.passed { "pass" } else { "fail" },
            t.usage.requests,
            t.usage.tool_calls,
            t.usage.input_tokens + t.usage.output_tokens,
            usd(t.usage.cost_usd),
            t.usage.seconds
        );
    }
    let failed: Vec<&TaskResult> = run.tasks.iter().filter(|t| !t.passed).collect();
    if !failed.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "## Why tasks failed");
        for t in failed {
            let _ = writeln!(out);
            let _ = writeln!(out, "**{}** ({})", t.id, t.title);
            if let Some(error) = &t.error {
                let _ = writeln!(out, "- The task did not run: {error}");
            }
            for (n, round) in t.rounds.iter().enumerate() {
                for f in round.behaviour.iter().chain(&round.checks) {
                    if !f.passed {
                        let _ = writeln!(out, "- Round {}: {}: {}", n + 1, f.name, f.detail);
                    }
                }
                if round.ended != "accepted" {
                    let _ = writeln!(out, "- Round {}: ended {}", n + 1, round.ended);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: &str, group: Group, passed: bool, tokens: u64) -> TaskResult {
        TaskResult {
            id: id.into(),
            group,
            title: id.into(),
            passed,
            rounds: vec![],
            usage: Usage {
                requests: 3,
                tool_calls: 4,
                input_tokens: tokens,
                cost_usd: Some(0.01),
                ..Usage::default()
            },
            error: None,
        }
    }

    fn run(tasks: Vec<TaskResult>) -> RunResult {
        RunResult::new("m".into(), "2026-12-22T00:00:00Z".into(), None, None, tasks)
    }

    #[test]
    fn a_run_counts_its_tasks_by_group_and_adds_up_their_use() {
        let r = run(vec![
            task("a", Group::Simple, true, 100),
            task("b", Group::Simple, false, 50),
            task("c", Group::Fits, true, 10),
        ]);
        assert_eq!((r.total.tasks, r.total.passed), (3, 2));
        assert_eq!(
            r.groups["simple"],
            Tally {
                tasks: 2,
                passed: 1
            }
        );
        assert_eq!(
            r.groups["fits"],
            Tally {
                tasks: 1,
                passed: 1
            }
        );
        assert!(!r.groups.contains_key("print_fix"));
        assert_eq!(r.usage.input_tokens, 160);
        assert_eq!(r.usage.requests, 9);
        assert!((r.usage.cost_usd.unwrap() - 0.03).abs() < 1e-12);
        assert!((r.pass_rate() - 2.0 / 3.0).abs() < 1e-12);
        let mut unknown = task("d", Group::Fits, true, 0);
        unknown.usage.cost_usd = None;
        assert_eq!(
            run(vec![unknown]).usage.cost_usd,
            None,
            "an unknown price stays unknown"
        );
    }

    #[test]
    fn the_comparison_names_the_tasks_that_got_worse_or_better() {
        let before = run(vec![
            task("a", Group::Simple, true, 100),
            task("b", Group::Simple, false, 100),
            task("c", Group::Fits, true, 100),
        ]);
        let now = run(vec![
            task("a", Group::Simple, false, 100),
            task("b", Group::Simple, true, 100),
            task("c", Group::Fits, true, 100),
            task("d", Group::Fits, true, 100),
        ]);
        let c = Comparison::of(&before, &now).unwrap();
        assert_eq!(c.worse, ["a"]);
        assert_eq!(c.better, ["b"]);
        assert_eq!(c.new, ["d"]);
        assert!(c.regressed());
        assert!((c.pass_rate - (0.75 - 2.0 / 3.0)).abs() < 1e-12);
        let mut old = before.clone();
        old.schema = SCHEMA + 1;
        assert!(Comparison::of(&old, &now).is_none());
        let text = summary(&now, Some(&c), Some(0.7));
        assert!(
            text.contains("**Pass rate: 75% (3 of 4 tasks).** It meets the bar of 70%."),
            "{text}"
        );
        assert!(text.contains("Passed before, fail now: a"), "{text}");
        assert!(text.contains("**a** (a)"), "{text}");
    }

    #[test]
    fn results_survive_a_write_and_a_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("results.json");
        let r = run(vec![task("a", Group::PrintFix, true, 7)]);
        r.write(&path).unwrap();
        assert_eq!(RunResult::read(&path).unwrap(), r);
    }
}

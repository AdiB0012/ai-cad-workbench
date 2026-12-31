//! A run's results: per task and in total, as JSON for the next run to
//! compare with, and as a summary a person reads (spec section 10: "Each
//! run is compared with the last").

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::Error;
use super::task::Group;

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
    /// Told, but never a reason to fail the round.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub note: bool,
}

impl Finding {
    pub fn pass(name: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            passed: true,
            detail: detail.into(),
            note: false,
        }
    }

    pub fn fail(name: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            passed: false,
            detail: detail.into(),
            note: false,
        }
    }

    /// The finding as a note: told, but it fails nothing.
    pub fn as_note(mut self) -> Self {
        self.note = true;
        self
    }
}

/// How a round ends whose build or project plan the user accepted.
pub const ACCEPTED: &str = "accepted";

/// How a round ends that changes nothing, with the model's answer.
pub const ANSWERED: &str = "answered";

/// How a round ends whose build left the model as it was, so the user had
/// nothing to accept (F-205). The hidden checks say whether it was right to.
pub const UNCHANGED: &str = "unchanged";

/// Whether a round that ended with `ended` got to its end.
pub fn done(ended: &str) -> bool {
    [ACCEPTED, ANSWERED, UNCHANGED].contains(&ended)
}

/// One round of a task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoundResult {
    /// The user's message.
    pub say: String,
    /// How the round ended: [`ACCEPTED`], [`ANSWERED`], [`UNCHANGED`], or
    /// why none of them.
    pub ended: String,
    /// How the model went about it: questions, plan, Verify.
    pub behaviour: Vec<Finding>,
    /// The hidden checks of the saved project.
    pub checks: Vec<Finding>,
    pub passed: bool,
}

impl RoundResult {
    /// Whether the round got to its end, right or wrong.
    pub fn done(&self) -> bool {
        done(&self.ended)
    }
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
    /// for the reference solutions. Input counts cached tokens too.
    pub input_tokens: u64,
    /// The input tokens read from the provider's prompt cache and written
    /// to it, where it prices them apart (F-305).
    #[serde(default)]
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub cache_write_tokens: u64,
    pub output_tokens: u64,
    /// The input tokens of the largest request, for the context window a
    /// model needs (F-307).
    #[serde(default)]
    pub largest_input: u64,
    /// What the tokens cost, in US dollars; `None` when the model's price
    /// is unknown.
    pub cost_usd: Option<f64>,
    /// The time the task took, the kernel's included.
    pub seconds: f64,
}

impl Usage {
    /// Counts one reply's tokens.
    pub fn count(&mut self, reply: acw_gateway::Usage) {
        self.input_tokens += reply.input_tokens;
        self.cache_read_tokens += reply.cache_read_tokens;
        self.cache_write_tokens += reply.cache_write_tokens;
        self.output_tokens += reply.output_tokens;
        self.largest_input = self.largest_input.max(reply.input_tokens);
    }

    /// The share of the input tokens that came from the prompt cache.
    pub fn cached_share(&self) -> f64 {
        if self.input_tokens == 0 {
            0.0
        } else {
            self.cache_read_tokens as f64 / self.input_tokens as f64
        }
    }

    pub fn add(&mut self, other: &Usage) {
        self.requests += other.requests;
        self.tool_calls += other.tool_calls;
        self.failed_calls += other.failed_calls;
        self.input_tokens += other.input_tokens;
        self.cache_read_tokens += other.cache_read_tokens;
        self.cache_write_tokens += other.cache_write_tokens;
        self.output_tokens += other.output_tokens;
        self.largest_input = self.largest_input.max(other.largest_input);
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
    /// Why the task says nothing about the model: a setup step the app
    /// refused, or a provider that gave no reply. It counts as failed.
    pub error: Option<String>,
    /// The error is the app's own: the provider did not fail.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_app: bool,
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
    /// Whether the model got pictures of what it built (F-206); no run
    /// before them did.
    #[serde(default)]
    pub pictures: bool,
    /// The git commit the run was built from, when known.
    pub commit: Option<String>,
    /// Why the run is not whole, if it is not: it ended before its last
    /// task, or a task did not run. Its pass rate is then no verdict.
    #[serde(default)]
    pub stopped: Option<String>,
    /// The tasks the model has no part in, since the app starts no run of
    /// several stages with it (F-215).
    #[serde(default)]
    pub left_out: Vec<String>,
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
        pictures: bool,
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
            pictures,
            commit,
            stopped: None,
            left_out: Vec::new(),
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

    /// The tasks a bar counts: those of R1, which AC-01 and AC-02 name, so
    /// a group of a later release neither lifts nor sinks them. A run
    /// without any counts what it has.
    pub fn counted(&self) -> Tally {
        let tally = |of: &[&TaskResult]| Tally {
            tasks: of.len(),
            passed: of.iter().filter(|t| t.passed).count(),
        };
        let r1: Vec<_> = self.tasks.iter().filter(|t| t.group.counts()).collect();
        if r1.is_empty() {
            self.total
        } else {
            tally(&r1)
        }
    }

    /// Whether the run passes the bar `min_pass`, from 0 to 1.
    pub fn meets(&self, min_pass: f64) -> bool {
        rate(self.counted()) + 1e-9 >= min_pass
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
    /// The change in pass rate, in points of 1, over the tasks both runs
    /// have.
    pub pass_rate: f64,
    /// Tasks that passed before and fail now.
    pub worse: Vec<String>,
    /// Tasks that failed before and pass now.
    pub better: Vec<String>,
    /// Tasks of this run that the earlier one did not have.
    pub new: Vec<String>,
    /// The tokens of the tasks both runs have.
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
        let mut worse = Vec::new();
        let mut better = Vec::new();
        let mut new = Vec::new();
        let (mut tokens_before, mut tokens_now) = (0, 0);
        let mut both = 0;
        for task in &now.tasks {
            // A task that did not run says nothing about the model.
            if task.error.is_some() {
                continue;
            }
            let Some(earlier) = before.tasks.iter().find(|t| t.id == task.id) else {
                new.push(task.id.clone());
                continue;
            };
            both += 1;
            tokens_before += earlier.usage.input_tokens + earlier.usage.output_tokens;
            tokens_now += task.usage.input_tokens + task.usage.output_tokens;
            match (earlier.passed, task.passed) {
                (true, false) => worse.push(task.id.clone()),
                (false, true) => better.push(task.id.clone()),
                _ => {}
            }
        }
        let pass_rate = if both == 0 {
            0.0
        } else {
            (better.len() as f64 - worse.len() as f64) / f64::from(both)
        };
        Some(Self {
            before: before.started.clone(),
            pass_rate,
            worse,
            better,
            new,
            tokens_before,
            tokens_now,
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
        "Started {}{}. Context window: {}. Pictures of the result: {}.",
        run.started,
        run.commit
            .as_ref()
            .map(|c| format!(" on commit {c}"))
            .unwrap_or_default(),
        run.window_tokens
            .map_or_else(|| "unknown, no sizing".into(), |w| format!("{w} tokens")),
        if run.pictures { "on" } else { "off" }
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
                let verdict = if run.meets(m) { "meets" } else { "misses" };
                let of = run.counted();
                let which = if of.tasks == run.total.tasks {
                    String::new()
                } else {
                    format!(
                        " with {} of the {} tasks of R1, which it counts",
                        of.passed, of.tasks
                    )
                };
                format!(" It {verdict} the bar of {}{which}.", pct(m))
            })
            .unwrap_or_default()
    );
    if let Some(why) = &run.stopped {
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "**The run is not whole, so its pass rate is no verdict: {why}**"
        );
        let _ = writeln!(out);
    }
    let groups: Vec<String> = run
        .groups
        .iter()
        .map(|(g, t)| format!("{g} {} of {}", t.passed, t.tasks))
        .collect();
    let _ = writeln!(out, "By group: {}.", groups.join(", "));
    if !run.left_out.is_empty() {
        let _ = writeln!(
            out,
            "Left out, since the app starts no run of several stages with this model: {}.",
            run.left_out.join(", ")
        );
    }
    let u = &run.usage;
    let _ = writeln!(
        out,
        "Used {} replies, {} tool calls ({} failed), {} input{} and {} output tokens, {} and {:.0} s.",
        u.requests,
        u.tool_calls,
        u.failed_calls,
        u.input_tokens,
        // Only Claude on the API counts cached tokens apart. For any other
        // provider 0% would be wrong, since it may well cache.
        if u.cache_read_tokens + u.cache_write_tokens > 0 {
            format!(
                " ({} of it read from the prompt cache)",
                pct(u.cached_share())
            )
        } else {
            String::new()
        },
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
                let _ = writeln!(out, "- Not the model's work: {error}");
            }
            for (n, round) in t.rounds.iter().enumerate() {
                for f in round.behaviour.iter().chain(&round.checks) {
                    if !f.passed && !f.note {
                        let _ = writeln!(out, "- Round {}: {}: {}", n + 1, f.name, f.detail);
                    }
                }
                if !round.done() {
                    let _ = writeln!(out, "- Round {}: ended with {}", n + 1, round.ended);
                }
            }
        }
    }
    let notes: Vec<String> = run
        .tasks
        .iter()
        .flat_map(|t| t.rounds.iter().enumerate().map(move |(n, r)| (t, n, r)))
        .flat_map(|(t, n, r)| {
            let noted = r
                .behaviour
                .iter()
                .chain(&r.checks)
                .filter(|f| f.note && !f.passed);
            noted.map(move |f| format!("- {}, round {}: {}: {}", t.id, n + 1, f.name, f.detail))
        })
        .collect();
    if !notes.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "## Notes that fail nothing");
        let _ = writeln!(out);
        let _ = writeln!(out, "{}", notes.join("\n"));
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
            by_app: false,
        }
    }

    fn run(tasks: Vec<TaskResult>) -> RunResult {
        RunResult::new(
            "m".into(),
            "2026-12-22T00:00:00Z".into(),
            None,
            true,
            None,
            tasks,
        )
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
        // The bar counts the tasks of R1 (AC-01), not a later group's.
        let later = run(vec![
            task("a", Group::Simple, true, 1),
            task("b", Group::Fits, false, 1),
            task("c", Group::Assembly, false, 1),
        ]);
        assert!(later.meets(0.5) && !later.meets(0.51));
        let said = summary(&later, None, Some(0.5));
        assert!(
            said.contains("It meets the bar of 50% with 1 of the 2 tasks of R1, which it counts."),
            "{said}"
        );
        assert!(!run(vec![task("c", Group::Assembly, false, 1)]).meets(0.5));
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
            task("d", Group::Fits, true, 900),
        ]);
        let c = Comparison::of(&before, &now).unwrap();
        assert_eq!(c.worse, ["a"]);
        assert_eq!(c.better, ["b"]);
        assert_eq!(c.new, ["d"]);
        assert!(c.regressed());
        // Over the three tasks both runs have: one worse, one better. The
        // new task neither lifts the rate nor adds its tokens.
        assert!(c.pass_rate.abs() < 1e-12);
        assert_eq!((c.tokens_before, c.tokens_now), (300, 300));
        let only_b = run(vec![task("b", Group::Simple, true, 100)]);
        let better = Comparison::of(&before, &only_b).unwrap();
        assert!((better.pass_rate - 1.0).abs() < 1e-12);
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
    fn a_note_is_told_and_fails_nothing() {
        let mut t = task("a", Group::Fits, true, 1);
        t.rounds = vec![RoundResult {
            say: "x".into(),
            ended: ACCEPTED.into(),
            behaviour: vec![Finding::fail("plan_first_try", "refused 1 plan(s)").as_note()],
            checks: vec![Finding::pass("box", "ok")],
            passed: true,
        }];
        let text = summary(&run(vec![t]), None, None);
        assert!(
            text.contains("- a, round 1: plan_first_try: refused 1 plan(s)"),
            "{text}"
        );
        assert!(!text.contains("Why tasks failed"), "{text}");
        // A provider that counts no cached tokens apart gets no share.
        assert!(text.contains(" 1 input and 0 output tokens"), "{text}");
    }

    #[test]
    fn a_run_that_stopped_says_that_its_rate_means_nothing() {
        let mut r = run(vec![task("a", Group::Fits, true, 1)]);
        r.stopped = Some("no credit".into());
        assert!(summary(&r, None, None).contains("not whole"));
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

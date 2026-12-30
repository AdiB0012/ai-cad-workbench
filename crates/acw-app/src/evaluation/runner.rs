//! The tasks of a run, one after the other, and what ends it early. The
//! command line and the window's test of a model run the same tasks through
//! [`run`], so a model has one score (F-312).

use std::fmt;

use super::harness::Harness;
use super::report::TaskResult;
use super::task::{Suite, Task};

/// Two tasks in a row without a reply from the provider: a used-up credit,
/// a wrong key or an outage. The others would end the same way.
const FAILED_IN_A_ROW: usize = 2;

/// Why a run is not whole. Its pass rate is then no verdict.
#[derive(Debug, Clone, PartialEq)]
pub enum Stopped {
    /// It cost what it may.
    Cost { spent_usd: f64, max_usd: f64 },
    /// This many tasks in a row did not run. The provider gave no reply, or
    /// the app itself failed (`by_app`).
    NoReply {
        tasks: usize,
        why: String,
        by_app: bool,
    },
    /// It reached its end, but these tasks say nothing about the model.
    NotRun {
        ids: Vec<String>,
        why: String,
        by_app: bool,
    },
    /// It was told to end ([`Harness::halted`]). The task under way is not
    /// in the results.
    Halted,
}

impl fmt::Display for Stopped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cost { spent_usd, max_usd } => {
                write!(f, "it cost ${spent_usd:.2}, and --max-usd is ${max_usd:.2}")
            }
            Self::NoReply { tasks, why, .. } => {
                write!(f, "{tasks} tasks in a row did not run: {why}")
            }
            Self::NotRun { ids, why, .. } => write!(f, "{} did not run: {why}", ids.join(", ")),
            Self::Halted => f.write_str("it was stopped"),
        }
    }
}

/// What a run tells while it goes on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step<'a> {
    /// The tasks that this model has no part in ([`Harness::can_run`]).
    LeftOut(&'a [String]),
    /// Task `n` of `of` starts, the first being 1.
    Starts { n: usize, of: usize, task: &'a Task },
    /// Task `n` of `of` ended.
    Ended {
        n: usize,
        of: usize,
        result: &'a TaskResult,
    },
}

/// What a run gave.
#[derive(Debug, Clone, PartialEq)]
pub struct Ran {
    pub results: Vec<TaskResult>,
    pub left_out: Vec<String>,
    pub stopped: Option<Stopped>,
}

/// Runs `tasks` on the harness's model. No further task starts once they
/// have cost `max_usd`, once the provider is gone, or once the run is told
/// to end.
pub fn run(
    harness: &mut Harness,
    suite: &Suite,
    tasks: Vec<&Task>,
    max_usd: Option<f64>,
    mut tell: impl FnMut(Step<'_>),
) -> Ran {
    let can_run = harness.can_run();
    let (tasks, others): (Vec<_>, Vec<_>) = tasks.into_iter().partition(|t| can_run || !t.runs());
    let left_out: Vec<String> = others.iter().map(|t| t.id.clone()).collect();
    if !left_out.is_empty() {
        tell(Step::LeftOut(&left_out));
    }
    let mut ran = Ran {
        results: Vec::new(),
        left_out,
        stopped: None,
    };
    let of = tasks.len();
    for (at, task) in tasks.into_iter().enumerate() {
        let n = at + 1;
        tell(Step::Starts { n, of, task });
        let result = harness.run_task(suite, task);
        if harness.halted() {
            ran.stopped = Some(Stopped::Halted);
            return ran;
        }
        let result = {
            ran.results.push(result);
            &ran.results[at]
        };
        tell(Step::Ended { n, of, result });
        if n < of {
            ran.stopped = stop(&ran.results, max_usd);
            if ran.stopped.is_some() {
                return ran;
            }
        }
    }
    ran.stopped = not_run(&ran.results);
    ran
}

/// Why the run should end after `results`: its cost, or a provider that
/// does not answer.
fn stop(results: &[TaskResult], max_usd: Option<f64>) -> Option<Stopped> {
    let last: Vec<(&str, bool)> = results
        .iter()
        .rev()
        .map_while(|t| Some((t.error.as_deref()?, t.by_app)))
        .collect();
    if last.len() >= FAILED_IN_A_ROW {
        return Some(Stopped::NoReply {
            tasks: last.len(),
            why: last[0].0.to_string(),
            by_app: last[0].1,
        });
    }
    let spent_usd: f64 = results.iter().filter_map(|t| t.usage.cost_usd).sum();
    max_usd
        .filter(|max| spent_usd >= *max)
        .map(|max_usd| Stopped::Cost { spent_usd, max_usd })
}

/// Which tasks of a run that reached its end say nothing about the model,
/// because the provider gave no reply or the app failed. Such a run gives no
/// verdict.
fn not_run(results: &[TaskResult]) -> Option<Stopped> {
    let of = || {
        results
            .iter()
            .filter_map(|t| Some((t.id.clone(), t.error.clone()?, t.by_app)))
    };
    let (_, why, by_app) = of().next()?;
    Some(Stopped::NotRun {
        ids: of().map(|(id, ..)| id).collect(),
        why,
        by_app,
    })
}

#[cfg(test)]
mod tests {
    use super::super::report::Usage;
    use super::super::task::Group;
    use super::*;

    fn result(cost_usd: Option<f64>, error: Option<&str>) -> TaskResult {
        TaskResult {
            id: "t".into(),
            group: Group::Simple,
            title: "t".into(),
            passed: error.is_none(),
            rounds: vec![],
            usage: Usage {
                cost_usd,
                ..Default::default()
            },
            error: error.map(str::to_string),
            by_app: false,
        }
    }

    #[test]
    fn a_run_ends_at_its_cost_or_when_the_provider_is_gone() {
        let said = |stopped: Option<Stopped>| stopped.unwrap().to_string();
        let paid = [result(Some(0.6), None), result(Some(0.5), None)];
        assert_eq!(stop(&paid, None), None);
        assert_eq!(stop(&paid, Some(2.0)), None);
        assert!(said(stop(&paid, Some(1.0))).contains("$1.10"));
        let once = [result(None, None), result(None, Some("no credit"))];
        assert_eq!(stop(&once, None), None);
        let twice = [once[1].clone(), once[1].clone()];
        assert!(said(stop(&twice, None)).contains("no credit"));
        // One such task leaves the run without a verdict, also the last or
        // the only one.
        assert_eq!(not_run(&paid), None);
        assert_eq!(said(not_run(&once)), "t did not run: no credit");
    }

    #[test]
    fn a_run_tells_the_app_s_own_failure_from_a_provider_that_is_gone() {
        let gone = result(None, Some("no credit"));
        let mut refused = result(None, Some("setup step add_hole"));
        refused.by_app = true;
        let by_app = |stopped| match stopped {
            Some(Stopped::NoReply { by_app, .. } | Stopped::NotRun { by_app, .. }) => by_app,
            other => panic!("{other:?}"),
        };
        // The last one says why the run ends early.
        assert!(by_app(stop(&[gone.clone(), refused.clone()], None)));
        assert!(!by_app(stop(&[refused.clone(), gone.clone()], None)));
        assert!(by_app(not_run(&[refused])));
        assert!(!by_app(not_run(&[gone])));
    }
}

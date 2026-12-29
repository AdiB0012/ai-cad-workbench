//! `acw-eval`: the agent evaluation suite from the command line (spec
//! section 10; `eval/README.md`).
//!
//! ```text
//! acw-eval list
//! acw-eval run --model anthropic:claude-sonnet-5-5 --min-pass 0.70
//! acw-eval run --model reference --task plate-two-holes
//! acw-eval estimate --group car
//! ```
//!
//! Exit codes: 0 when the run worked and met `--min-pass`, 1 when it
//! missed it, 2 when it could not run to its end (a missing key, worker or
//! task file, a provider that does not answer, or `--max-usd` reached).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use acw_app::clock;
use acw_app::report::{line, say};
use acw_eval::Error;
use acw_eval::harness::{Harness, Setup, Window};
use acw_eval::models::{ANTHROPIC_KEY_VAR, ModelSpec, OPENAI_KEY_VAR};
use acw_eval::report::{Comparison, RunResult, TaskResult, summary};
use acw_eval::task::{Group, Suite, Task};

const USAGE: &str = "\
acw-eval: the agent evaluation suite (spec section 10)

  acw-eval list                    the tasks and their groups
  acw-eval run [options]           run the suite on one model
  acw-eval estimate [options]      what a run costs, from the reference solutions

Options:
  --model M         reference (default), anthropic:<model>, claude-code:<model>,
                    or openai-compatible:<model>@<base url>
  --task ID         only this task; give it again for more
  --group NAME      only the tasks of this group; give it again for more. The
                    tasks of the reference car run only with --group car
  --suite DIR       the suite's folder (default: eval)
  --out DIR         where runs go (default: target/eval)
  --python FILE     the geometry worker's Python (default: ACW_PYTHON, or
                    target/python-runtime)
  --window W        the context window the turns go by: detected (default),
                    unknown (no sizing), or a number of tokens
  --pictures P      whether the model gets pictures of what it built: on
                    (default, as in the app) or off
  --min-pass R      fail the run below this pass rate, from 0 to 1
  --max-usd N       start no further task once the run has cost this much
  --compare FILE    compare with this results file (default: the model's last run)
  --runs N          estimate: nightly runs a month (default 30)

Keys come from the environment: ACW_LIVE_ANTHROPIC_KEY for anthropic:,
ACW_EVAL_OPENAI_KEY for a server that takes one.";

#[derive(Debug, Default)]
struct Args {
    command: String,
    model: Option<String>,
    tasks: Vec<String>,
    groups: Vec<Group>,
    suite: Option<PathBuf>,
    out: Option<PathBuf>,
    python: Option<PathBuf>,
    window: Option<String>,
    pictures: Option<String>,
    min_pass: Option<f64>,
    max_usd: Option<f64>,
    compare: Option<PathBuf>,
    runs: Option<u32>,
}

fn parse(args: impl Iterator<Item = String>) -> Result<Args, Error> {
    let mut parsed = Args::default();
    let mut args = args.peekable();
    parsed.command = args.next().ok_or_else(|| Error::Usage(USAGE.to_string()))?;
    while let Some(flag) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| Error::Usage(format!("{flag} needs a value")))
        };
        match flag.as_str() {
            "--model" => parsed.model = Some(value()?),
            "--task" => parsed.tasks.push(value()?),
            "--group" => {
                let name = value()?;
                let group = Group::named(&name).ok_or_else(|| {
                    let all = Group::ALL.map(Group::name).join(", ");
                    Error::Usage(format!("--group {name}: the groups are {all}"))
                })?;
                parsed.groups.push(group);
            }
            "--suite" => parsed.suite = Some(value()?.into()),
            "--out" => parsed.out = Some(value()?.into()),
            "--python" => parsed.python = Some(value()?.into()),
            "--window" => parsed.window = Some(value()?),
            "--pictures" => parsed.pictures = Some(value()?),
            "--compare" => parsed.compare = Some(value()?.into()),
            "--min-pass" => {
                let text = value()?;
                let rate: f64 = text
                    .parse()
                    .ok()
                    .filter(|r: &f64| (0.0..=1.0).contains(r))
                    .ok_or_else(|| {
                        Error::Usage(format!("--min-pass {text}: give a rate from 0 to 1"))
                    })?;
                parsed.min_pass = Some(rate);
            }
            "--max-usd" => {
                let text = value()?;
                let usd: f64 = text
                    .parse()
                    .ok()
                    .filter(|u: &f64| u.is_finite() && *u > 0.0)
                    .ok_or_else(|| {
                        Error::Usage(format!("--max-usd {text}: give an amount above 0"))
                    })?;
                parsed.max_usd = Some(usd);
            }
            "--runs" => {
                let text = value()?;
                parsed.runs =
                    Some(text.parse().map_err(|_| {
                        Error::Usage(format!("--runs {text}: give a whole number"))
                    })?);
            }
            "--help" | "-h" => return Err(Error::Usage(USAGE.to_string())),
            other => return Err(Error::Usage(format!("{other}: no such option\n\n{USAGE}"))),
        }
    }
    if !parsed.tasks.is_empty() && !parsed.groups.is_empty() {
        return Err(Error::Usage("give --task or --group, not both".into()));
    }
    parsed.groups.sort_unstable();
    parsed.groups.dedup();
    Ok(parsed)
}

fn main() -> ExitCode {
    acw_app::report::redact_panics();
    let outcome = parse(std::env::args().skip(1)).and_then(|args| match args.command.as_str() {
        "list" => list(&args),
        "run" => run(&args),
        "estimate" => estimate(&args),
        "--help" | "-h" | "help" => Err(Error::Usage(USAGE.to_string())),
        other => Err(Error::Usage(format!("{other}: no such command\n\n{USAGE}"))),
    });
    match outcome {
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            line(&err.to_string());
            ExitCode::from(u8::try_from(err.exit_code()).unwrap_or(2))
        }
    }
}

fn suite(args: &Args) -> Result<Suite, Error> {
    Suite::load(args.suite.as_deref().unwrap_or(Path::new("eval")))
}

fn list(args: &Args) -> Result<u8, Error> {
    let suite = suite(args)?;
    let tasks = if args.tasks.is_empty() && args.groups.is_empty() {
        suite.tasks.iter().collect()
    } else {
        chosen(&suite, args)?
    };
    for task in &tasks {
        say(&format!(
            "{:<10} {:<28} {} ({} round(s))",
            task.group.name(),
            task.id,
            task.title,
            task.rounds.len()
        ));
    }
    let apart = tasks.iter().filter(|t| t.group.apart()).count();
    say(&if apart == 0 || apart == tasks.len() {
        format!("{} tasks", tasks.len())
    } else {
        format!(
            "{} tasks, {apart} of them a set of its own that runs only when --group names it",
            tasks.len()
        )
    });
    Ok(0)
}

/// The tasks a run takes: those of `--task` or `--group`, or the suite
/// without the sets of their own.
fn chosen<'a>(suite: &'a Suite, args: &Args) -> Result<Vec<&'a Task>, Error> {
    if args.tasks.is_empty() {
        Ok(suite.of_groups(&args.groups))
    } else {
        suite.select(&args.tasks)
    }
}

/// The file the next run of the same choice is compared with. A run of some
/// groups has its own, so the car's tasks compare with the car's, and a run
/// of them never stands for the suite. A run of single tasks leaves none.
fn latest_name(args: &Args) -> Option<String> {
    if !args.tasks.is_empty() {
        return None;
    }
    let groups: Vec<_> = args.groups.iter().map(|g| g.name()).collect();
    Some(if groups.is_empty() {
        "latest.json".into()
    } else {
        format!("latest-{}.json", groups.join("-"))
    })
}

/// The file of the last whole run that holds these tasks: the suite's, or
/// that of the set of its own they are all from.
fn set_name(tasks: &[TaskResult]) -> String {
    match tasks {
        [first, others @ ..]
            if first.group.apart() && others.iter().all(|t| t.group == first.group) =>
        {
            format!("latest-{}.json", first.group.name())
        }
        _ => "latest.json".into(),
    }
}

/// The worker's Python: `--python`, `ACW_PYTHON`, or the runtime that
/// `workers/stage_runtime.py` stages in `target/python-runtime`.
fn python(args: &Args) -> PathBuf {
    if let Some(path) = &args.python {
        return path.clone();
    }
    if let Some(path) = std::env::var_os("ACW_PYTHON").filter(|p| !p.is_empty()) {
        return path.into();
    }
    let runtime = Path::new("target").join("python-runtime").join("python");
    if cfg!(windows) {
        runtime.join("python.exe")
    } else {
        runtime.join("bin").join("python3")
    }
}

fn window(args: &Args) -> Result<Window, Error> {
    match args.window.as_deref() {
        None | Some("detected") => Ok(Window::Detected),
        Some("unknown") => Ok(Window::Unknown),
        Some(text) => text
            .parse()
            .ok()
            .filter(|t| *t > 0)
            .map(Window::Tokens)
            .ok_or_else(|| {
                Error::Usage(format!(
                    "--window {text}: give detected, unknown or a number of tokens"
                ))
            }),
    }
}

fn pictures(args: &Args) -> Result<bool, Error> {
    match args.pictures.as_deref() {
        None | Some("on") => Ok(true),
        Some("off") => Ok(false),
        Some(text) => Err(Error::Usage(format!("--pictures {text}: give on or off"))),
    }
}

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

/// Two tasks in a row without a reply from the provider: a used-up credit,
/// a wrong key or an outage. The others would end the same way.
const FAILED_IN_A_ROW: usize = 2;

/// Why the run should end after `results`: its cost, or a provider that
/// does not answer.
fn stop(results: &[TaskResult], max_usd: Option<f64>) -> Option<String> {
    let last: Vec<&str> = results
        .iter()
        .rev()
        .map_while(|t| t.error.as_deref())
        .collect();
    if last.len() >= FAILED_IN_A_ROW {
        return Some(format!(
            "{} tasks in a row did not run: {}",
            last.len(),
            last[0]
        ));
    }
    let spent: f64 = results.iter().filter_map(|t| t.usage.cost_usd).sum();
    max_usd
        .filter(|max| spent >= *max)
        .map(|max| format!("it cost ${spent:.2}, and --max-usd is ${max:.2}"))
}

/// Which tasks of a run that reached its end say nothing about the model,
/// because the provider gave no reply. Such a run gives no verdict.
fn not_run(results: &[TaskResult]) -> Option<String> {
    let of: Vec<_> = results
        .iter()
        .filter_map(|t| Some((t.id.as_str(), t.error.as_deref()?)))
        .collect();
    let (_, why) = of.first()?;
    let ids: Vec<_> = of.iter().map(|(id, _)| *id).collect();
    Some(format!("{} did not run: {why}", ids.join(", ")))
}

/// Runs the suite on `model` and writes its results in a folder of its
/// own under `out`.
fn run_suite(args: &Args, model: ModelSpec) -> Result<(RunResult, PathBuf), Error> {
    let suite = suite(args)?;
    let tasks = chosen(&suite, args)?;
    let started = clock::now();
    let out = args
        .out
        .clone()
        .unwrap_or_else(|| Path::new("target").join("eval"));
    let folder = out.join(model.slug()).join(started.replace(':', "-"));
    std::fs::create_dir_all(&folder).map_err(|e| Error::io(&folder, &e))?;
    let setup = Setup {
        python: python(args),
        out: folder.clone(),
        model: model.clone(),
        window: window(args)?,
        pictures: pictures(args)?,
        anthropic_key: var(ANTHROPIC_KEY_VAR),
        openai_key: var(OPENAI_KEY_VAR),
    };
    let mut harness = Harness::start(&setup)?;
    let can_run = harness.can_run();
    let (tasks, others): (Vec<_>, Vec<_>) = tasks.into_iter().partition(|t| can_run || !t.runs());
    let left_out: Vec<String> = others.iter().map(|t| t.id.clone()).collect();
    if !left_out.is_empty() {
        say(&format!(
            "left out, since the app starts no run of several stages with this model: {}",
            left_out.join(", ")
        ));
    }
    if tasks.is_empty() {
        harness.shutdown();
        return Err(Error::Usage("this model can do none of the tasks".into()));
    }
    let mut results = Vec::new();
    let mut stopped = None;
    for (n, task) in tasks.iter().enumerate() {
        say(&format!("[{}/{}] {} ...", n + 1, tasks.len(), task.id));
        let result = harness.run_task(&suite, task);
        say(&format!(
            "[{}/{}] {}: {} ({} replies, {} calls, {} tokens, {:.0} s)",
            n + 1,
            tasks.len(),
            task.id,
            if result.passed { "pass" } else { "fail" },
            result.usage.requests,
            result.usage.tool_calls,
            result.usage.input_tokens + result.usage.output_tokens,
            result.usage.seconds
        ));
        results.push(result);
        if results.len() < tasks.len()
            && let Some(why) = stop(&results, args.max_usd)
        {
            stopped = Some(why);
            break;
        }
    }
    let stopped = stopped.or_else(|| not_run(&results));
    let window_tokens = harness.window_tokens();
    harness.shutdown();
    let mut run = RunResult::new(
        model.label(),
        started,
        window_tokens,
        setup.pictures,
        var("GITHUB_SHA"),
        results,
    );
    run.stopped = stopped;
    run.left_out = left_out;
    run.write(&folder.join("results.json"))?;
    Ok((run, out.join(model.slug())))
}

fn run(args: &Args) -> Result<u8, Error> {
    let model = ModelSpec::parse(args.model.as_deref().unwrap_or("reference"))?;
    let (run, folder) = run_suite(args, model)?;
    let latest = latest_name(args).map(|name| folder.join(name));
    // Single tasks, and the first run of a group, find their tasks in the
    // last whole run of the set they belong to.
    let before = args.compare.clone().unwrap_or_else(|| {
        latest
            .clone()
            .filter(|own| own.exists())
            .unwrap_or_else(|| folder.join(set_name(&run.tasks)))
    });
    let comparison = if before.exists() {
        match RunResult::read(&before) {
            Ok(earlier) => Comparison::of(&earlier, &run),
            Err(err) => {
                line(&format!("not compared: {err}"));
                None
            }
        }
    } else {
        None
    };
    let text = summary(&run, comparison.as_ref(), args.min_pass);
    let stamp = run.started.replace(':', "-");
    let summary_path = folder.join(&stamp).join("summary.md");
    std::fs::write(&summary_path, &text).map_err(|e| Error::io(&summary_path, &e))?;
    // The next run compares with this one, so only a whole run counts.
    if let Some(latest) = latest.filter(|_| run.stopped.is_none()) {
        run.write(&latest)?;
    }
    say(&text);
    say(&format!("Results: {}", folder.join(&stamp).display()));
    if run.stopped.is_some() {
        return Ok(2);
    }
    let missed = args.min_pass.is_some_and(|m| !run.meets(m));
    Ok(u8::from(missed))
}

fn estimate(args: &Args) -> Result<u8, Error> {
    let (run, folder) = run_suite(args, ModelSpec::Reference)?;
    if run.total.passed != run.total.tasks {
        line(&format!(
            "{} of {} reference solutions failed their hidden checks; the estimate counts them anyway",
            run.total.tasks - run.total.passed,
            run.total.tasks
        ));
    }
    let text = acw_eval::estimate::render(&run, args.runs.unwrap_or(30));
    let path = folder
        .join(run.started.replace(':', "-"))
        .join("estimate.md");
    std::fs::write(&path, &text).map_err(|e| Error::io(&path, &e))?;
    say(&text);
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(text: &str) -> Result<Args, Error> {
        parse(text.split_whitespace().map(str::to_string))
    }

    fn result(cost_usd: Option<f64>, error: Option<&str>) -> TaskResult {
        TaskResult {
            id: "t".into(),
            group: acw_eval::task::Group::Simple,
            title: "t".into(),
            passed: error.is_none(),
            rounds: vec![],
            usage: acw_eval::report::Usage {
                cost_usd,
                ..Default::default()
            },
            error: error.map(str::to_string),
        }
    }

    #[test]
    fn a_run_ends_at_its_cost_or_when_the_provider_is_gone() {
        let paid = [result(Some(0.6), None), result(Some(0.5), None)];
        assert_eq!(stop(&paid, None), None);
        assert_eq!(stop(&paid, Some(2.0)), None);
        assert!(stop(&paid, Some(1.0)).unwrap().contains("$1.10"));
        let once = [result(None, None), result(None, Some("no credit"))];
        assert_eq!(stop(&once, None), None);
        let twice = [once[1].clone(), once[1].clone()];
        assert!(stop(&twice, None).unwrap().contains("no credit"));
        // One such task leaves the run without a verdict, also the last or
        // the only one.
        assert_eq!(not_run(&paid), None);
        assert_eq!(not_run(&once).unwrap(), "t did not run: no credit");
    }

    #[test]
    fn the_command_line_reads_its_options() {
        let a = args("run --model anthropic:claude-sonnet-5-5 --task a --task b --min-pass 0.7 --window 32768")
            .unwrap();
        assert_eq!(a.command, "run");
        assert_eq!(a.model.as_deref(), Some("anthropic:claude-sonnet-5-5"));
        assert_eq!(a.tasks, ["a", "b"]);
        assert_eq!(a.min_pass, Some(0.7));
        assert_eq!(window(&a).unwrap(), Window::Tokens(32768));
        assert_eq!(window(&args("run").unwrap()).unwrap(), Window::Detected);
        assert_eq!(
            window(&args("run --window unknown").unwrap()).unwrap(),
            Window::Unknown
        );
        for wrong in [
            "",
            "run --min-pass 1.5",
            "run --min-pass",
            "run --max-usd 0",
            "run --colour",
            "run --runs many",
        ] {
            assert!(args(wrong).is_err(), "{wrong}");
        }
        assert!(window(&args("run --window 0").unwrap()).is_err());
        assert!(pictures(&args("run").unwrap()).unwrap());
        assert!(!pictures(&args("run --pictures off").unwrap()).unwrap());
        assert!(pictures(&args("run --pictures few").unwrap()).is_err());
    }

    #[test]
    fn a_run_of_a_group_compares_with_the_last_one_of_that_group() {
        let latest = |text: &str| latest_name(&args(text).unwrap());
        assert_eq!(latest("run").unwrap(), "latest.json");
        assert_eq!(latest("run --group car").unwrap(), "latest-car.json");
        let either = [
            "run --group car --group fits",
            "run --group fits --group car",
        ];
        assert_eq!(
            either.map(latest),
            [(); 2].map(|()| Some("latest-fits-car.json".into()))
        );
        // Single tasks leave no file, and are compared with their set's.
        assert_eq!(latest("run --task a"), None);
        let of = |group| TaskResult {
            group,
            ..result(None, None)
        };
        let car = [of(Group::Car), of(Group::Car)];
        assert_eq!(set_name(&car), "latest-car.json");
        assert_eq!(set_name(&[of(Group::Fits)]), "latest.json");
        assert_eq!(set_name(&[of(Group::Car), of(Group::Fits)]), "latest.json");
        assert!(args("run --group cars").is_err());
        assert!(args("run --group car --task a").is_err());
    }
}

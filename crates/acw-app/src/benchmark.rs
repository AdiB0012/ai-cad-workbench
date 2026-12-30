//! "Test this model" (F-312; docs/architecture.md, "Evaluation"): the tasks
//! of the evaluation suite on a model the user set up, started from the
//! settings.
//!
//! The test is the command line's: the same tasks through the same
//! [`runner`](crate::evaluation::runner), with a workbench, a worker and a
//! folder of its own, so it touches nothing of the user's. It shares what
//! guards the user: the egress guard with its connection log, the keychain,
//! the cost ledger and the monthly budget.
//!
//! Before it starts, an [`Offer`] says what it costs and how long it takes.
//! The click names both back, and [`Benchmark::begin`] starts nothing that
//! costs more than the click said. After each reply the core looks at the
//! cost again, and after each task the library keeps what the test gave.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use acw_gateway::{Price, Usage as ReplyUsage};
use acw_net::{Keychain, Net};
use acw_store::{BenchmarkRow, Library};
use serde::{Deserialize, Serialize};

use crate::costs::Costs;
use crate::evaluation::estimate::{Needs, SECONDS_A_REPLY, SECONDS_A_REPLY_HERE};
use crate::evaluation::harness::{Harness, Setup, Subject, Window};
use crate::evaluation::report::{TaskResult, Usage};
use crate::evaluation::runner::{self, Step, Stopped};
use crate::evaluation::task::{Group, Suite, Task};
use crate::keys::KeyStatus;
use crate::models::ClaudeCodeFound;
use crate::settings::{ModelSettings, ProviderKind};
use crate::turn::Halt;
use crate::workbench::Failure;

/// The suite's folder among the app's resources.
pub const FOLDER: &str = "eval";

/// What the ledger names in place of a project for the replies of a test.
pub const LEDGER_NAME: &str = "model test";

/// How many times its planned cost a test may cost before it stops. A model
/// that goes in circles costs more than the plan, and never more than this.
const STOP_AT: f64 = 2.0;

/// The folder of the app's cache that the tests work in.
const WORK_FOLDER: &str = "model-test";

/// After this long, a test's folder is one that a crash left behind.
const LEFT_BEHIND: Duration = Duration::from_secs(2 * 24 * 60 * 60);

/// Which tasks a test runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskSet {
    /// Five tasks that take minutes ([`Suite::short`]).
    Short,
    /// The whole suite, as `acw-eval run` runs it.
    Whole,
}

/// The slice.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct BenchmarkView {
    /// What a test of each provider's model takes; empty until the app has
    /// read the tasks.
    pub offers: Vec<Offer>,
    /// The test under way.
    pub running: Option<RunningView>,
    /// What the tests before it gave, the newest first.
    pub runs: Vec<RunView>,
    /// Why the last test gave nothing, or why the library cannot keep one.
    pub error: Option<Failure>,
}

/// What a test of one provider's model takes.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Offer {
    pub provider: &'static str,
    pub model: String,
    /// Why no test of it can start now.
    pub blocked: Option<Failure>,
    /// Each set of tasks, the short one first.
    pub sets: Vec<SetOffer>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SetOffer {
    pub set: TaskSet,
    pub tasks: usize,
    /// What it costs, to plan with; `None` while the model's price is
    /// unknown.
    pub about_usd: Option<f64>,
    /// The cost it stops at: [`STOP_AT`] times the planned cost, or what the
    /// month's budget has left. `None` for a model that costs nothing.
    pub stop_at_usd: Option<f64>,
    pub seconds: f64,
    /// Whether the time is a guess, since no test of this model is kept.
    pub guess: bool,
}

/// The test under way.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunningView {
    pub provider: &'static str,
    pub model: String,
    pub set: TaskSet,
    /// How many of its tasks ended, and how many of them passed.
    pub done: usize,
    pub passed: usize,
    pub of: usize,
    /// The title of the task it works on; `None` while it gets ready.
    pub task: Option<String>,
    /// What its replies cost so far.
    pub cost_usd: f64,
    pub stop_at_usd: Option<f64>,
    pub seconds_left: f64,
    /// It was told to stop, and ends with the call under way.
    pub stopping: bool,
}

/// A test that ended.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunView {
    pub id: i64,
    pub started: String,
    pub provider: String,
    pub model: String,
    pub passed: usize,
    /// The groups of its tasks, in the suite's order.
    pub groups: Vec<GroupView>,
    #[serde(flatten)]
    pub gave: Gave,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GroupView {
    pub group: Group,
    pub passed: usize,
    pub tasks: usize,
}

/// What a test gave, as the library keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Gave {
    pub set: TaskSet,
    /// The app's version: another one may have other tasks.
    pub app: String,
    /// How many tasks the set has for the model. The test is whole when all
    /// of them ran.
    pub of: usize,
    pub tasks: Vec<TaskLine>,
    /// What the tasks used together.
    pub usage: Usage,
    /// What the test cost, with the task under way when it stopped.
    pub spent_usd: f64,
    /// Why it is not whole.
    pub stopped: Option<Stop>,
}

/// One task of a test.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskLine {
    pub id: String,
    pub title: String,
    pub group: Group,
    /// Why it did not pass; `None` for one that did.
    pub why: Option<Why>,
    pub seconds: f64,
}

impl TaskLine {
    /// Whether the model worked on it, so its time says how fast that is.
    fn ran(&self) -> bool {
        !matches!(self.why, Some(Why::NoReply | Why::NotRun))
    }
}

/// Why a task did not pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// The result is not what was asked for: a hidden check measured it.
    Wrong,
    /// The result is right, but the way there was not, such as a question
    /// that was not asked.
    Way,
    /// The model got to no result.
    Unfinished,
    /// The provider gave no reply, so the task says nothing about the model.
    NoReply,
    /// The app could not run the task, so it says nothing about the model.
    NotRun,
}

/// Why a test is not whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stop {
    /// The user stopped it.
    User,
    /// It cost what it may.
    Cost,
    /// The month's budget of the provider is used up (F-305).
    Budget,
    /// The provider gave no reply.
    NoReply,
    /// The app ended first, also by a crash: a test under way is kept so.
    AppClosed,
    /// The test itself failed.
    Failed,
}

/// The suite as the app carries it, with what each task takes.
#[derive(Debug)]
pub struct Installed {
    suite: Suite,
    needs: Needs,
}

impl Installed {
    /// Reads the suite in the app's folder of `resources`.
    pub fn read(resources: &Path) -> Result<Self, Failure> {
        let root = resources.join(FOLDER);
        let read = || {
            let (suite, needs) = (Suite::installed(&root)?, Needs::read(&root)?);
            suite.short()?;
            Ok(Self { suite, needs })
        };
        read().map_err(|err: crate::evaluation::Error| {
            Failure::new("benchmark_missing", err.to_string())
        })
    }

    /// The tasks of `set` for a model of `kind`. Claude Code runs its own
    /// tools, so the app starts no run of several stages with it (F-215). A
    /// model with a small window leaves them out too, which shows once the
    /// test asked it ([`Step::LeftOut`]).
    fn tasks(&self, set: TaskSet, kind: ProviderKind) -> Vec<&Task> {
        let tasks = match set {
            TaskSet::Short => self.suite.short().unwrap_or_default(),
            TaskSet::Whole => self.suite.of_groups(&[]),
        };
        tasks
            .into_iter()
            .filter(|task| kind != ProviderKind::ClaudeCode || !task.runs())
            .collect()
    }
}

/// What an offer goes by.
#[derive(Clone, Copy)]
pub struct Facts<'a> {
    pub models: &'a ModelSettings,
    pub keys: &'a KeyStatus,
    pub claude_code: &'a ClaudeCodeFound,
    pub local_only: bool,
    /// What the month has cost, for the budget.
    pub costs: &'a Costs,
}

impl Facts<'_> {
    /// What tokens of `kind`'s model cost.
    fn price(&self, kind: ProviderKind) -> Option<Price> {
        crate::turn::price_at(self.models, kind)
    }

    /// Whether `kind`'s model runs on this computer.
    fn here(&self, kind: ProviderKind) -> bool {
        kind == ProviderKind::OpenaiCompatible
            && acw_net::endpoint(&self.models.openai_compatible.base_url)
                .is_ok_and(|e| e.this_computer)
    }

    /// What is left of the month's budget; `None` without one, and for a
    /// model that costs nothing.
    pub fn left_usd(&self, kind: ProviderKind) -> Option<f64> {
        let allowed = self.models.monthly_budget_usd(kind)?;
        (self.price(kind) != Some(Price::FREE))
            .then(|| (allowed - self.costs.month(kind.name()).cost_usd).max(0.0))
    }

    /// Why no test of `kind`'s model can start.
    fn blocked(&self, kind: ProviderKind) -> Option<Failure> {
        let says = |code: &'static str, why: &str| Some(Failure::new(code, why));
        if self.models.model(kind).trim().is_empty() {
            return says("benchmark_no_model", "no model is named");
        }
        if self.local_only && !self.here(kind) {
            return says("local_only", "the model is not on this computer");
        }
        match kind {
            ProviderKind::Anthropic if self.keys.saved.get(kind.name()) == Some(&false) => {
                return says("benchmark_no_key", "no key is saved");
            }
            ProviderKind::ClaudeCode => {
                if self.claude_code.looked && self.claude_code.program.is_none() {
                    return says("benchmark_no_program", "Claude Code is not installed");
                }
                let status = self
                    .claude_code
                    .status
                    .as_ref()
                    .and_then(|s| s.as_ref().ok());
                if status.is_some_and(|status| status.signed_in == Some(false)) {
                    return says("benchmark_signed_out", "Claude Code is not signed in");
                }
            }
            _ => {}
        }
        if self.price(kind).is_none() {
            return says("benchmark_no_price", "the model's price is unknown");
        }
        if self.left_usd(kind) == Some(0.0) {
            return says("budget_reached", "the month's budget is used up");
        }
        None
    }
}

/// Where the tests run, and what stops the one under way without waiting for
/// the workbench.
#[derive(Default)]
pub struct Tester {
    /// The worker's Python and the app's cache folder; `None` until the app
    /// has set it up.
    place: Option<(PathBuf, PathBuf)>,
    under_way: Option<(Halt, JoinHandle<()>)>,
}

impl Tester {
    pub fn set_place(&mut self, python: PathBuf, cache: PathBuf) {
        self.place = Some((python, cache));
    }

    /// Runs `order` on a thread of its own.
    pub fn start(
        &mut self,
        order: Order,
        tell: impl Fn(Heard) + Clone + Send + 'static,
    ) -> Result<(), Failure> {
        let (python, cache) = self.place.clone().ok_or_else(|| {
            Failure::new(
                "benchmark_failed",
                "the app has no geometry worker or no cache folder in this session",
            )
        })?;
        let halt = order.halt();
        let thread = std::thread::Builder::new()
            .name("model test".into())
            .spawn(move || order.play(python, &cache, tell))
            .map_err(|err| Failure::new("io", format!("no thread for the test: {err}")))?;
        self.under_way = Some((halt, thread));
        Ok(())
    }

    /// Ends the test under way with the app.
    pub fn end(&self) {
        if let Some((halt, _)) = &self.under_way {
            halt.hold();
        }
    }

    /// Whether no test is under way any more, once `wait` is over at the
    /// latest.
    pub fn gone(&self, wait: Duration) -> bool {
        let Some((_, thread)) = &self.under_way else {
            return true;
        };
        let until = Instant::now() + wait;
        while !thread.is_finished() {
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        true
    }
}

/// What the click on Start says: what the window showed.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Asked {
    pub provider: String,
    pub model: String,
    pub set: TaskSet,
    pub about_usd: f64,
    /// `None` for a model that costs nothing.
    pub stop_at_usd: Option<f64>,
}

/// A test to run on a thread of its own ([`Order::play`]).
pub struct Order {
    /// Which test [`Heard`] is of.
    pub id: u64,
    installed: Arc<Installed>,
    tasks: Vec<String>,
    subject: Subject,
    net: Arc<Net>,
    halt: Halt,
}

/// What a test tells while it goes on.
#[derive(Debug)]
pub enum Heard {
    /// These tasks are not for the model.
    LeftOut(Vec<String>),
    /// The task with this title starts.
    Starts(String),
    /// A reply ended.
    Replied(ReplyUsage),
    Ended(Box<TaskResult>),
    /// The test is over, or could not start.
    Over(Result<Option<Stopped>, Failure>),
}

impl Order {
    /// What stops the test at once.
    pub fn halt(&self) -> Halt {
        self.halt.clone()
    }

    /// Runs the test in a new folder of `cache`, with the worker's `python`,
    /// and removes the folder again. Call it on a thread of its own: it takes
    /// minutes to hours.
    pub fn play(
        self,
        python: PathBuf,
        cache: &Path,
        tell: impl Fn(Heard) + Clone + Send + 'static,
    ) {
        let id = self.id;
        let over = work_folder(cache, id).and_then(|folder| {
            let ran = catch_unwind(AssertUnwindSafe(|| self.run(python, &folder, &tell)));
            if let Err(err) = std::fs::remove_dir_all(&folder) {
                crate::report!("the folder of a model test stays: {err}");
            }
            ran.unwrap_or_else(|_| {
                Err(Failure::new(
                    "benchmark_failed",
                    "the test ended by a fault of the app",
                ))
            })
        });
        tell(Heard::Over(over));
    }

    fn run(
        self,
        python: PathBuf,
        folder: &Path,
        tell: &(impl Fn(Heard) + Clone + Send + 'static),
    ) -> Result<Option<Stopped>, Failure> {
        let failed =
            |err: crate::evaluation::Error| Failure::new("benchmark_failed", err.to_string());
        let reply = tell.clone();
        let mut harness = Harness::start(Setup {
            python,
            hidden_env: Vec::new(),
            out: folder.to_path_buf(),
            subject: self.subject,
            net: self.net,
            window: Window::Detected,
            pictures: true,
            halt: self.halt,
            on_reply: Some(Box::new(move |usage, _| reply(Heard::Replied(usage)))),
        })
        .map_err(failed)?;
        let suite = &self.installed.suite;
        let tasks = suite.select(&self.tasks).map_err(failed)?;
        let ran = runner::run(&mut harness, suite, tasks, None, |step| match step {
            Step::LeftOut(ids) => tell(Heard::LeftOut(ids.to_vec())),
            Step::Starts { task, .. } => tell(Heard::Starts(task.title.clone())),
            Step::Ended { result, .. } => tell(Heard::Ended(Box::new(result.clone()))),
        });
        harness.shutdown();
        Ok(ran.stopped)
    }
}

/// A new folder for the test `id`, and none left of a test that a crash
/// ended.
fn work_folder(cache: &Path, id: u64) -> Result<PathBuf, Failure> {
    let all = cache.join(WORK_FOLDER);
    let old = |entry: &std::fs::DirEntry| {
        let changed = entry.metadata().and_then(|m| m.modified()).ok()?;
        let age = SystemTime::now().duration_since(changed).ok()?;
        (age > LEFT_BEHIND).then(|| entry.path())
    };
    for entry in std::fs::read_dir(&all).into_iter().flatten().flatten() {
        if let Some(folder) = old(&entry) {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
    let folder = all.join(format!("{}-{id}", std::process::id()));
    let made = match std::fs::remove_dir_all(&folder) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
        _ => std::fs::create_dir_all(&folder),
    };
    made.map_err(|err| Failure::new("io", format!("{}: {err}", folder.display())))?;
    Ok(folder)
}

/// A test that the app remembers.
#[derive(Debug, Clone, PartialEq)]
struct Kept {
    /// Its row in the library; below zero while the library has none.
    id: i64,
    started: String,
    provider: String,
    model: String,
    gave: Gave,
}

/// The test under way.
struct Running {
    order: u64,
    halt: Halt,
    kind: ProviderKind,
    price: Price,
    kept: Kept,
    /// The replies each task takes by its reference solution, for the time
    /// that is left.
    replies: Vec<(String, u64)>,
    task: Option<String>,
    stop_at_usd: Option<f64>,
    /// How long the whole test takes, by the offer.
    seconds: f64,
    /// Why it was told to stop.
    why: Option<Stop>,
}

/// The tests of the user's models: the one under way and what the others
/// gave.
#[derive(Default)]
pub struct Benchmark {
    /// The suite, once the app has read it.
    installed: Option<Result<Arc<Installed>, Failure>>,
    /// The tests that ended, the newest first.
    runs: Vec<Kept>,
    running: Option<Running>,
    /// Why the last test gave nothing.
    error: Option<Failure>,
    /// Why the library did not take or give a test.
    library_error: Option<Failure>,
    /// How many tests this session started.
    started: u64,
}

fn library_failed(why: impl std::fmt::Display) -> Failure {
    Failure::new(
        "library",
        format!("the library database cannot keep the model tests: {why}"),
    )
}

impl Benchmark {
    /// Takes in the suite, or why the app has none.
    pub fn set_installed(&mut self, installed: Result<Installed, Failure>) {
        self.installed = Some(installed.map(Arc::new));
    }

    /// Reads the tests that the library keeps. One whose result this app
    /// cannot read stays in the library and is not shown.
    pub fn load(&mut self, library: Result<&Library, &str>) {
        let rows = library
            .map_err(library_failed)
            .and_then(|library| library.benchmark_runs().map_err(library_failed));
        match rows {
            Ok(rows) => {
                self.library_error = None;
                self.runs = rows
                    .into_iter()
                    .filter_map(|(id, row)| {
                        Some(Kept {
                            id,
                            started: row.started,
                            provider: row.provider,
                            model: row.model,
                            gave: serde_json::from_str(&row.result).ok()?,
                        })
                    })
                    .collect();
            }
            Err(err) => self.library_error = Some(err),
        }
    }

    /// What a test of each provider's model takes, by `facts`; nothing until
    /// the app has read the tasks.
    fn offers(&self, facts: Facts<'_>) -> Vec<Offer> {
        let Some(installed) = &self.installed else {
            return Vec::new();
        };
        [
            ProviderKind::ClaudeCode,
            ProviderKind::Anthropic,
            ProviderKind::OpenaiCompatible,
        ]
        .into_iter()
        .map(|kind| {
            let sets = installed.as_ref().map(|installed| {
                [TaskSet::Short, TaskSet::Whole]
                    .map(|set| self.offer(installed, set, kind, facts))
                    .into()
            });
            Offer {
                provider: kind.name(),
                model: facts.models.model(kind).to_owned(),
                blocked: match installed {
                    Ok(_) => facts.blocked(kind),
                    Err(why) => Some(why.clone()),
                },
                sets: sets.unwrap_or_default(),
            }
        })
        .collect()
    }

    fn offer(
        &self,
        installed: &Installed,
        set: TaskSet,
        kind: ProviderKind,
        facts: Facts<'_>,
    ) -> SetOffer {
        let tasks = installed.tasks(set, kind);
        let need = installed.needs.sum(&tasks);
        let price = facts.price(kind);
        let about_usd = price.map(|price| need.planning_usd(price));
        let stop_at_usd = about_usd
            .filter(|_| price != Some(Price::FREE))
            .map(|about| {
                let most = about * STOP_AT;
                facts.left_usd(kind).map_or(most, |left| most.min(left))
            });
        let measured = self.pace(installed, kind, facts.models.model(kind));
        let guess = if facts.here(kind) {
            SECONDS_A_REPLY_HERE
        } else {
            SECONDS_A_REPLY
        };
        SetOffer {
            set,
            tasks: tasks.len(),
            about_usd,
            stop_at_usd,
            seconds: measured
                .map_or_else(|| need.seconds(guess), |pace| pace * need.replies as f64),
            guess: measured.is_none(),
        }
    }

    /// How long the model took for each reply of the reference solutions to
    /// the tasks it worked on, in the last test with any: a model that takes
    /// more steps than they do, or fewer, will do so again.
    fn pace(&self, installed: &Installed, kind: ProviderKind, model: &str) -> Option<f64> {
        let of_model = |kept: &&Kept| kept.provider == kind.name() && kept.model == model;
        let known = |id: &str| Some(installed.needs.0.get(id)?.replies);
        let mut tests = self.runs.iter().filter(of_model);
        tests.find_map(|kept| kept.gave.pace(known))
    }

    /// Starts the test that the user's click asks for, once it is what the
    /// window showed: the same model, at no higher cost. `net` and `keychain`
    /// are the app's own.
    pub fn begin(
        &mut self,
        asked: &Asked,
        facts: Facts<'_>,
        net: Option<Arc<Net>>,
        keychain: Option<Keychain>,
        at: &str,
    ) -> Result<Order, Failure> {
        if self.running.is_some() {
            return Err(Failure::new(
                "benchmark_running",
                "a test of a model is under way",
            ));
        }
        let kind = ProviderKind::named(&asked.provider).ok_or_else(|| {
            Failure::new(
                "model_invalid",
                format!("\"{}\" is not a provider", asked.provider),
            )
        })?;
        let installed = match &self.installed {
            Some(Ok(installed)) => Arc::clone(installed),
            Some(Err(why)) => return Err(why.clone()),
            None => {
                return Err(Failure::new(
                    "benchmark_missing",
                    "the app has not read the tasks yet",
                ));
            }
        };
        if let Some(why) = facts.blocked(kind) {
            return Err(why);
        }
        let offer = self.offer(&installed, asked.set, kind, facts);
        let (about, Some(price)) = (offer.about_usd.unwrap_or(0.0), facts.price(kind)) else {
            return Err(Failure::new(
                "benchmark_no_price",
                "the model's price is unknown",
            ));
        };
        // A cent of rounding is no other price.
        let dearer = about > asked.about_usd + 0.01;
        let unlimited = price != Price::FREE && asked.stop_at_usd.is_none();
        if asked.model != facts.models.model(kind) || dearer || unlimited {
            return Err(Failure::new(
                "benchmark_changed",
                "the model or its cost is no longer what the window showed",
            ));
        }
        let (Some(net), Some(keychain)) = (net, keychain) else {
            return Err(Failure::new(
                "network_client",
                "nothing can go online in this session, so no model can be reached",
            ));
        };
        let stop_at_usd = offer
            .stop_at_usd
            .map(|most| asked.stop_at_usd.map_or(most, |said| most.min(said)));
        // The app's budget is held here after each reply, over all that the
        // month cost. The test's own workbench knows only its own replies.
        let mut models = facts.models.clone();
        models.provider = Some(kind);
        models.set_monthly_budget_usd(kind, None);
        let tasks = installed.tasks(asked.set, kind);
        let replies = tasks
            .iter()
            .map(|task| (task.id.clone(), installed.needs.sum(&[*task]).replies))
            .collect();
        let ids: Vec<String> = tasks.iter().map(|task| task.id.clone()).collect();
        self.started += 1;
        self.error = None;
        let halt = Halt::default();
        self.running = Some(Running {
            order: self.started,
            halt: halt.clone(),
            kind,
            price,
            kept: Kept {
                id: -i64::try_from(self.started).unwrap_or(i64::MAX),
                started: at.to_owned(),
                provider: kind.name().to_owned(),
                model: asked.model.clone(),
                gave: Gave {
                    set: asked.set,
                    app: env!("CARGO_PKG_VERSION").to_owned(),
                    of: ids.len(),
                    tasks: Vec::new(),
                    usage: Usage {
                        cost_usd: Some(0.0),
                        ..Usage::default()
                    },
                    spent_usd: 0.0,
                    // Until it ends by itself.
                    stopped: Some(Stop::AppClosed),
                },
            },
            replies,
            task: None,
            stop_at_usd,
            seconds: offer.seconds,
            why: None,
        });
        Ok(Order {
            id: self.started,
            installed,
            tasks: ids,
            subject: Subject::Model {
                models: Box::new(models),
                keychain,
            },
            net,
            halt,
        })
    }

    /// Stops the test under way: it keeps the tasks that ended.
    pub fn stop(&mut self) {
        if let Some(running) = &mut self.running {
            running.stop(Stop::User);
        }
    }

    /// The model of the test `order` and what its tokens cost, for the
    /// ledger. `None` once it is over.
    pub fn bill(&self, order: u64) -> Option<(ProviderKind, &str, Price)> {
        let running = self.running.as_ref().filter(|r| r.order == order)?;
        Some((running.kind, &running.kept.model, running.price))
    }

    /// Takes in what the test `order` tells. `budget_left` says whether the
    /// month's budget has anything left, once the reply is in the ledger.
    pub fn heard(
        &mut self,
        order: u64,
        heard: Heard,
        budget_left: bool,
        library: Result<&Library, &str>,
    ) {
        let Some(running) = self.running.as_mut().filter(|r| r.order == order) else {
            return;
        };
        match heard {
            Heard::LeftOut(ids) => {
                running.replies.retain(|(id, _)| !ids.contains(id));
                running.kept.gave.of = running.replies.len();
            }
            Heard::Starts(title) => running.task = Some(title),
            Heard::Replied(usage) => {
                let spent = &mut running.kept.gave.spent_usd;
                *spent += running.price.cost_usd(usage);
                let spent = *spent;
                // What the budget has left can be the limit of the test too:
                // then the budget is the reason.
                if !budget_left {
                    running.stop(Stop::Budget);
                } else if running.stop_at_usd.is_some_and(|most| spent >= most) {
                    running.stop(Stop::Cost);
                }
            }
            Heard::Ended(result) => {
                running.kept.gave.add(&result);
                self.library_error = running.kept.keep(library).err();
            }
            Heard::Over(over) => self.over(over, library),
        }
    }

    /// The test is over: it joins the others, unless no task ended and it
    /// cost nothing.
    fn over(&mut self, over: Result<Option<Stopped>, Failure>, library: Result<&Library, &str>) {
        let Some(mut running) = self.running.take() else {
            return;
        };
        running.kept.gave.stopped = match &over {
            Ok(None) => None,
            Ok(Some(Stopped::Halted)) => running.why.or(Some(Stop::AppClosed)),
            Err(_)
            | Ok(Some(
                Stopped::NoReply { by_app: true, .. } | Stopped::NotRun { by_app: true, .. },
            )) => Some(Stop::Failed),
            Ok(Some(Stopped::NoReply { .. } | Stopped::NotRun { .. })) => Some(Stop::NoReply),
            Ok(Some(Stopped::Cost { .. })) => Some(Stop::Cost),
        };
        self.error = match over {
            Err(why) => Some(why),
            Ok(Some(
                Stopped::NoReply { why, by_app, .. } | Stopped::NotRun { why, by_app, .. },
            )) => {
                let code = if by_app {
                    "benchmark_failed"
                } else {
                    "benchmark_no_reply"
                };
                Some(Failure::new(code, why))
            }
            Ok(_) => None,
        };
        let gave = &running.kept.gave;
        if gave.tasks.is_empty() && gave.spent_usd == 0.0 {
            return;
        }
        self.library_error = running.kept.keep(library).err();
        self.runs.insert(0, running.kept);
    }

    /// Removes what the test `id` gave.
    pub fn remove(&mut self, id: i64, library: Result<&Library, &str>) -> Result<(), Failure> {
        if id >= 0 {
            library
                .map_err(library_failed)?
                .remove_benchmark_run(id)
                .map_err(library_failed)?;
        }
        self.runs.retain(|kept| kept.id != id);
        Ok(())
    }

    /// The slice.
    pub fn view(&self, facts: Facts<'_>) -> BenchmarkView {
        BenchmarkView {
            offers: self.offers(facts),
            running: self.running.as_ref().map(Running::view),
            runs: self.runs.iter().map(Kept::view).collect(),
            error: self.error.as_ref().or(self.library_error.as_ref()).cloned(),
        }
    }
}

impl Running {
    /// Tells it to stop. The first reason stays.
    fn stop(&mut self, why: Stop) {
        self.why.get_or_insert(why);
        self.halt.hold();
    }

    fn view(&self) -> RunningView {
        let gave = &self.kept.gave;
        RunningView {
            provider: self.kind.name(),
            model: self.kept.model.clone(),
            set: gave.set,
            done: gave.tasks.len(),
            passed: gave.passed(),
            of: gave.of,
            task: self.task.clone(),
            cost_usd: gave.spent_usd,
            stop_at_usd: self.stop_at_usd,
            seconds_left: self.seconds_left(),
            stopping: self.why.is_some(),
        }
    }

    /// The time for the tasks that did not end yet: by the pace of those that
    /// did, and by the offer before the first one.
    fn seconds_left(&self) -> f64 {
        let gave = &self.kept.gave;
        let sum = |left: bool| -> u64 {
            let ended = |id: &String| gave.tasks.iter().any(|task| task.id == *id);
            let of = self.replies.iter().filter(|(id, _)| !left || !ended(id));
            of.map(|(_, replies)| replies).sum()
        };
        let known = |id: &str| Some(self.replies.iter().find(|(of, _)| of == id)?.1);
        let pace = gave.pace(known);
        pace.unwrap_or_else(|| self.seconds / sum(false).max(1) as f64) * sum(true) as f64
    }
}

impl Kept {
    /// Writes it to the library, as a new row the first time.
    fn keep(&mut self, library: Result<&Library, &str>) -> Result<(), Failure> {
        let library = library.map_err(library_failed)?;
        let result = serde_json::to_string(&self.gave).map_err(library_failed)?;
        // A row that the user removed in another window of the app comes
        // back as a new one.
        if self.id >= 0
            && library
                .set_benchmark_result(self.id, &result)
                .map_err(library_failed)?
        {
            return Ok(());
        }
        self.id = library
            .add_benchmark_run(&BenchmarkRow {
                started: self.started.clone(),
                provider: self.provider.clone(),
                model: self.model.clone(),
                result,
            })
            .map_err(library_failed)?;
        Ok(())
    }

    fn view(&self) -> RunView {
        let gave = &self.gave;
        let groups = Group::ALL.into_iter().filter_map(|group| {
            let of = gave.tasks.iter().filter(|task| task.group == group);
            let tasks = of.clone().count();
            (tasks > 0).then(|| GroupView {
                group,
                passed: of.filter(|task| task.why.is_none()).count(),
                tasks,
            })
        });
        RunView {
            id: self.id,
            started: self.started.clone(),
            provider: self.provider.clone(),
            model: self.model.clone(),
            passed: gave.passed(),
            groups: groups.collect(),
            gave: gave.clone(),
        }
    }
}

impl Gave {
    fn add(&mut self, result: &TaskResult) {
        self.tasks.push(TaskLine {
            id: result.id.clone(),
            title: result.title.clone(),
            group: result.group,
            why: why(result),
            seconds: result.usage.seconds,
        });
        self.usage.add(&result.usage);
    }

    /// How long the model took for a reply, by the replies that `known` gives
    /// for a task's id; `None` until it worked on one of them.
    fn pace(&self, known: impl Fn(&str) -> Option<u64>) -> Option<f64> {
        let ran = self.tasks.iter().filter(|task| task.ran());
        let (replies, seconds) = ran
            .filter_map(|task| Some((known(&task.id)?, task.seconds)))
            .fold((0, 0.0), |all, task| (all.0 + task.0, all.1 + task.1));
        (replies > 0).then(|| seconds / replies as f64)
    }

    fn passed(&self) -> usize {
        self.tasks.iter().filter(|task| task.why.is_none()).count()
    }
}

/// Why `result` did not pass, by its first round that did not.
fn why(result: &TaskResult) -> Option<Why> {
    if result.passed {
        return None;
    }
    if result.error.is_some() {
        return Some(if result.by_app {
            Why::NotRun
        } else {
            Why::NoReply
        });
    }
    let round = result.rounds.iter().find(|round| !round.passed);
    Some(match round {
        Some(round) if !round.done() => Why::Unfinished,
        Some(round)
            if round
                .checks
                .iter()
                .any(|check| !check.passed && !check.note) =>
        {
            Why::Wrong
        }
        Some(_) => Why::Way,
        None => Why::Unfinished,
    })
}

#[cfg(test)]
mod tests {
    use crate::evaluation::task::SHORT;
    use acw_gateway::claude_code::Status;

    use super::*;
    use crate::evaluation::report::{ACCEPTED, Finding, RoundResult};
    use crate::settings::PriceSettings;

    const AT: &str = "2026-12-30T12:00:00Z";
    const HERE: &str = "http://127.0.0.1:11434/v1";
    const THERE: &str = "https://models.example.org/v1";

    /// What the app knows, for an offer.
    struct Known {
        models: ModelSettings,
        keys: KeyStatus,
        claude_code: ClaudeCodeFound,
        local_only: bool,
        costs: Costs,
    }

    impl Known {
        fn new() -> Self {
            let mut models = ModelSettings::default();
            models.anthropic.model = "claude-sonnet-5-6".into();
            models.openai_compatible.model = "qwen3-vl:8b".into();
            models.openai_compatible.base_url = HERE.into();
            Self {
                models,
                keys: KeyStatus {
                    saved: [("anthropic".to_owned(), true)].into(),
                    error: None,
                },
                claude_code: ClaudeCodeFound {
                    looked: true,
                    program: Some("claude".into()),
                    status: None,
                },
                local_only: false,
                costs: Costs::default(),
            }
        }

        fn facts(&self) -> Facts<'_> {
            Facts {
                models: &self.models,
                keys: &self.keys,
                claude_code: &self.claude_code,
                local_only: self.local_only,
                costs: &self.costs,
            }
        }

        /// The month has cost `usd` with Claude on the API.
        fn spent(&mut self, usd: f64) {
            let row = acw_store::LedgerRow {
                at: AT.into(),
                provider: "anthropic".into(),
                model: "claude-sonnet-5-6".into(),
                project: "/car".into(),
                input_tokens: 1,
                output_tokens: 1,
                cost_usd: Some(usd),
            };
            self.costs.record(Err("not open"), row, None);
        }
    }

    fn benchmark() -> Benchmark {
        let mut benchmark = Benchmark::default();
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        benchmark.set_installed(Installed::read(&repository));
        benchmark
    }

    fn offer(benchmark: &Benchmark, known: &Known, provider: &str) -> Offer {
        let offers = benchmark.view(known.facts()).offers;
        offers.into_iter().find(|o| o.provider == provider).unwrap()
    }

    fn click(offer: &Offer, set: TaskSet) -> Asked {
        let of = offer.sets.iter().find(|s| s.set == set).unwrap();
        Asked {
            provider: offer.provider.into(),
            model: offer.model.clone(),
            set,
            about_usd: of.about_usd.unwrap_or(0.0),
            stop_at_usd: of.stop_at_usd,
        }
    }

    fn begin(
        benchmark: &mut Benchmark,
        known: &Known,
        asked: &Asked,
    ) -> Result<Order, &'static str> {
        let store = acw_net::keychain::testing::MemoryStore::default();
        let keychain = Keychain::with_store(Arc::new(store));
        let net = Net::new(false, crate::clock::now).unwrap();
        benchmark
            .begin(
                asked,
                known.facts(),
                Some(Arc::new(net)),
                Some(keychain),
                AT,
            )
            .map_err(|why| why.code)
    }

    /// The result of the task `id`, which took ten replies in 100 s.
    /// A task that did not run, by the app's fault or for want of a reply.
    fn not_run(id: &str, by_app: bool) -> Heard {
        let Heard::Ended(mut result) = ended(id, false) else {
            unreachable!();
        };
        result.rounds.clear();
        result.usage.seconds = 0.8;
        result.error = Some("refused".into());
        result.by_app = by_app;
        Heard::Ended(result)
    }

    fn ended(id: &str, passed: bool) -> Heard {
        Heard::Ended(Box::new(TaskResult {
            id: id.into(),
            group: Group::Simple,
            title: id.into(),
            passed,
            rounds: vec![RoundResult {
                say: String::new(),
                ended: ACCEPTED.into(),
                behaviour: Vec::new(),
                checks: vec![if passed {
                    Finding::pass("box", "")
                } else {
                    Finding::fail("box", "too long")
                }],
                passed,
            }],
            usage: Usage {
                requests: 10,
                tool_calls: 5,
                failed_calls: 1,
                seconds: 100.0,
                cost_usd: Some(0.0),
                ..Usage::default()
            },
            error: None,
            by_app: false,
        }))
    }

    #[test]
    fn an_offer_names_the_cost_the_stop_and_the_time() {
        let (benchmark, mut known) = (benchmark(), Known::new());
        let paid = offer(&benchmark, &known, "anthropic");
        assert_eq!(
            (paid.model.as_str(), &paid.blocked),
            ("claude-sonnet-5-6", &None)
        );
        let [short, whole] = paid.sets.as_slice() else {
            panic!("{paid:?}")
        };
        assert_eq!((short.set, short.tasks), (TaskSet::Short, 5));
        assert_eq!((whole.set, whole.tasks), (TaskSet::Whole, 69));
        let about = short.about_usd.unwrap();
        // The whole suite cost Claude Sonnet about $7 in the estimate of
        // 2026-12-27; five tasks cost less than a tenth of it.
        assert!((0.2..1.5).contains(&about), "{about}");
        assert!(whole.about_usd.unwrap() > 8.0 * about);
        assert_eq!(short.stop_at_usd, Some(about * STOP_AT));
        assert!(short.guess && (120.0..1200.0).contains(&short.seconds));

        // Nothing per token: Claude on the plan, and a model on this
        // computer, which takes longer for a reply.
        let plan = offer(&benchmark, &known, "claude_code");
        let local = offer(&benchmark, &known, "openai_compatible");
        for free in [&plan, &local] {
            assert_eq!(free.sets[0].about_usd, Some(0.0));
            assert_eq!(free.sets[0].stop_at_usd, None);
        }
        assert_eq!(local.sets[0].seconds, 3.0 * short.seconds);
        // The app starts no run of several stages with Claude Code.
        assert_eq!((plan.sets[1].tasks, local.sets[1].tasks), (69, 70));

        // The month's budget stops it sooner.
        known
            .models
            .set_monthly_budget_usd(ProviderKind::Anthropic, Some(10.0));
        known.spent(9.9);
        let held = offer(&benchmark, &known, "anthropic");
        let left = held.sets[0].stop_at_usd.unwrap();
        assert!((left - 0.1).abs() < 1e-9, "{left}");
        assert_eq!(held.blocked, None);
        known.spent(0.2);
        let used = offer(&benchmark, &known, "anthropic").blocked.unwrap();
        assert_eq!(used.code, "budget_reached");
    }

    #[test]
    fn an_offer_says_why_no_test_can_start() {
        let benchmark = benchmark();
        let blocked = |known: &Known, provider: &str| {
            offer(&benchmark, known, provider)
                .blocked
                .map(|why| why.code)
        };
        let mut known = Known::new();
        known.local_only = true;
        assert_eq!(blocked(&known, "claude_code"), Some("local_only"));
        assert_eq!(blocked(&known, "anthropic"), Some("local_only"));
        assert_eq!(blocked(&known, "openai_compatible"), None);

        let mut known = Known::new();
        known.keys.saved.insert("anthropic".into(), false);
        known.claude_code.status = Some(Ok(Status {
            version: "2.1.0".into(),
            signed_in: Some(false),
        }));
        known.models.openai_compatible.model = " ".into();
        assert_eq!(blocked(&known, "anthropic"), Some("benchmark_no_key"));
        assert_eq!(blocked(&known, "claude_code"), Some("benchmark_signed_out"));
        assert_eq!(
            blocked(&known, "openai_compatible"),
            Some("benchmark_no_model")
        );
        known.claude_code.program = None;
        assert_eq!(blocked(&known, "claude_code"), Some("benchmark_no_program"));

        // A model on another computer: its price is the user's to say, also
        // that it is nothing.
        let mut known = Known::new();
        known.models.openai_compatible.base_url = THERE.into();
        assert_eq!(
            blocked(&known, "openai_compatible"),
            Some("benchmark_no_price")
        );
        let price = PriceSettings {
            input_usd_per_mtok: 0.0,
            output_usd_per_mtok: 0.0,
        };
        let prices = &mut known.models.openai_compatible.prices;
        prices.insert("qwen3-vl:8b".into(), price);
        assert_eq!(blocked(&known, "openai_compatible"), None);

        let mut without = Benchmark::default();
        without.set_installed(Installed::read(Path::new("/nowhere")));
        let offer = offer(&without, &Known::new(), "anthropic");
        assert_eq!(offer.blocked.unwrap().code, "benchmark_missing");
        assert_eq!(offer.sets, []);
    }

    /// F-312: a paid model never runs without the click that names the cost.
    #[test]
    fn a_click_starts_only_what_it_named() {
        let (mut benchmark, mut known) = (benchmark(), Known::new());
        let asked = click(&offer(&benchmark, &known, "anthropic"), TaskSet::Short);
        let mut refused = |known: &Known, asked: &Asked| {
            let why = begin(&mut benchmark, known, asked).err();
            assert!(benchmark.running.is_none());
            why
        };
        // Free, by a window that shows another model or an old price.
        let free = Asked {
            about_usd: 0.0,
            stop_at_usd: None,
            ..asked.clone()
        };
        assert_eq!(refused(&known, &free), Some("benchmark_changed"));
        let unlimited = Asked {
            stop_at_usd: None,
            ..asked.clone()
        };
        assert_eq!(refused(&known, &unlimited), Some("benchmark_changed"));
        known.models.anthropic.model = "claude-opus-5-6".into();
        assert_eq!(refused(&known, &asked), Some("benchmark_changed"));
        let renamed = Asked {
            model: "claude-opus-5-6".into(),
            ..asked.clone()
        };
        assert_eq!(refused(&known, &renamed), Some("benchmark_changed"));

        let mut known = Known::new();
        // It never costs more than the click said, also when the budget
        // was raised since.
        let little = Asked {
            stop_at_usd: Some(0.05),
            ..asked.clone()
        };
        begin(&mut benchmark, &known, &little).unwrap();
        let running = benchmark.view(known.facts()).running.unwrap();
        assert_eq!(running.stop_at_usd, Some(0.05));
        assert_eq!((running.of, running.done, running.task), (5, 0, None));
        // One at a time.
        assert_eq!(
            begin(&mut benchmark, &known, &asked).err(),
            Some("benchmark_running")
        );
        known.local_only = true;
        let mut other = self::benchmark();
        assert_eq!(begin(&mut other, &known, &asked).err(), Some("local_only"));
    }

    #[test]
    fn a_test_stops_at_its_cost_and_keeps_the_tasks_that_ended() {
        let library = Library::in_memory().unwrap();
        let (mut benchmark, known) = (benchmark(), Known::new());
        let asked = click(&offer(&benchmark, &known, "anthropic"), TaskSet::Short);
        let order = begin(&mut benchmark, &known, &asked).unwrap();
        let halt = order.halt();
        benchmark.heard(order.id, ended("plate-two-holes", true), true, Ok(&library));
        // From the first task on, a crash loses none that ended.
        let kept = library.benchmark_runs().unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(
            (kept[0].1.model.as_str(), kept[0].1.started.as_str()),
            ("claude-sonnet-5-6", AT)
        );
        assert!(
            kept[0].1.result.contains("app_closed"),
            "{}",
            kept[0].1.result
        );
        benchmark.heard(order.id, ended("insert-block", false), true, Ok(&library));

        // A million output tokens cost Claude Sonnet $10.
        let reply = |output_tokens| {
            Heard::Replied(ReplyUsage {
                output_tokens,
                ..ReplyUsage::default()
            })
        };
        benchmark.heard(order.id, reply(1_000), true, Ok(&library));
        assert!(!halt.held());
        benchmark.heard(order.id, reply(1_000_000), true, Ok(&library));
        assert!(halt.held(), "it goes on over its cost");
        let running = benchmark.view(known.facts()).running.unwrap();
        assert!(running.stopping);
        assert_eq!((running.done, running.passed), (2, 1));
        assert!((running.cost_usd - 10.01).abs() < 1e-9);

        benchmark.heard(
            order.id,
            Heard::Over(Ok(Some(Stopped::Halted))),
            true,
            Ok(&library),
        );
        let view = benchmark.view(known.facts());
        assert_eq!((view.running, view.error), (None, None));
        let run = &view.runs[0];
        assert_eq!((run.passed, run.gave.tasks.len(), run.gave.of), (1, 2, 5));
        assert_eq!(run.gave.stopped, Some(Stop::Cost));
        assert_eq!(run.gave.tasks[1].why, Some(Why::Wrong));
        assert_eq!(
            (run.gave.usage.tool_calls, run.gave.usage.failed_calls),
            (10, 2)
        );
        assert_eq!(
            run.groups,
            [GroupView {
                group: Group::Simple,
                passed: 1,
                tasks: 2
            }]
        );

        // The library gives the same after a restart, and the next offer
        // goes by the model's own pace: it took 200 s for two of the tasks.
        let mut again = self::benchmark();
        again.load(Ok(&library));
        let view = again.view(known.facts());
        assert_eq!(view.runs, std::slice::from_ref(run));
        let offer = offer(&again, &known, "anthropic");
        let needs = Needs::read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval")).unwrap();
        let replies = |ids: &[&str]| ids.iter().map(|id| needs.0[*id].replies).sum::<u64>() as f64;
        let pace = 200.0 / replies(&["plate-two-holes", "insert-block"]);
        assert!(!offer.sets[0].guess);
        assert!((offer.sets[0].seconds - pace * replies(&SHORT)).abs() < 1e-6);
        again.remove(run.id, Ok(&library)).unwrap();
        assert_eq!(again.view(known.facts()).runs, []);
        assert_eq!(library.benchmark_runs().unwrap(), []);
    }

    #[test]
    fn a_test_says_why_it_is_not_whole() {
        let known = Known::new();
        let run = |over: Result<Option<Stopped>, Failure>, before: &dyn Fn(&mut Benchmark)| {
            let library = Library::in_memory().unwrap();
            let mut benchmark = benchmark();
            let asked = click(&offer(&benchmark, &known, "claude_code"), TaskSet::Short);
            let order = begin(&mut benchmark, &known, &asked).unwrap();
            benchmark.heard(order.id, ended("plate-two-holes", true), true, Ok(&library));
            before(&mut benchmark);
            benchmark.heard(order.id, Heard::Over(over), true, Ok(&library));
            let view = benchmark.view(known.facts());
            (view.runs[0].gave.stopped, view.error.map(|why| why.code))
        };
        let nothing = |_: &mut Benchmark| {};
        assert_eq!(run(Ok(None), &nothing), (None, None));
        let halted = || Ok(Some(Stopped::Halted));
        assert_eq!(run(halted(), &Benchmark::stop), (Some(Stop::User), None));
        // Nobody told it to stop but the app's end.
        assert_eq!(run(halted(), &nothing), (Some(Stop::AppClosed), None));
        let gone = |by_app| {
            Ok(Some(Stopped::NoReply {
                tasks: 2,
                why: "no credit".into(),
                by_app,
            }))
        };
        assert_eq!(
            run(gone(false), &nothing),
            (Some(Stop::NoReply), Some("benchmark_no_reply"))
        );
        assert_eq!(
            run(gone(true), &nothing),
            (Some(Stop::Failed), Some("benchmark_failed")),
            "the app's own failure is not the model's"
        );
        let broken = Err(Failure::new("benchmark_failed", "no worker"));
        assert_eq!(
            run(broken, &nothing),
            (Some(Stop::Failed), Some("benchmark_failed"))
        );
        // The month's budget is used up, also by the assistant's own turns.
        let used_up = |benchmark: &mut Benchmark| {
            let reply = Heard::Replied(ReplyUsage::default());
            benchmark.heard(benchmark.started, reply, false, Err("not open"));
        };
        assert_eq!(run(halted(), &used_up), (Some(Stop::Budget), None));
    }

    #[test]
    fn a_test_without_a_task_leaves_no_result() {
        let library = Library::in_memory().unwrap();
        let (mut benchmark, known) = (benchmark(), Known::new());
        let asked = click(
            &offer(&benchmark, &known, "openai_compatible"),
            TaskSet::Whole,
        );
        let order = begin(&mut benchmark, &known, &asked).unwrap();
        // A model with a small window has no part in some tasks.
        let left_out = Heard::LeftOut(vec!["rover-built-alone".into()]);
        benchmark.heard(order.id, left_out, true, Ok(&library));
        assert_eq!(benchmark.view(known.facts()).running.unwrap().of, 69);
        benchmark.stop();
        benchmark.heard(
            order.id,
            Heard::Over(Ok(Some(Stopped::Halted))),
            true,
            Ok(&library),
        );
        let view = benchmark.view(known.facts());
        assert_eq!((view.running, view.runs.len(), view.error), (None, 0, None));
        assert_eq!(library.benchmark_runs().unwrap(), []);
        // What a test before it tells late changes nothing.
        begin(&mut benchmark, &known, &asked).unwrap();
        benchmark.heard(order.id, ended("plate-two-holes", true), true, Ok(&library));
        assert_eq!(benchmark.view(known.facts()).running.unwrap().done, 0);
    }

    /// What was paid for shows, with the reason: a budget that has less left
    /// than the test may cost is the limit of the test and its reason.
    #[test]
    fn a_test_that_cost_something_is_kept_though_no_task_ended() {
        let library = Library::in_memory().unwrap();
        let (mut benchmark, known) = (benchmark(), Known::new());
        let mut asked = click(&offer(&benchmark, &known, "anthropic"), TaskSet::Short);
        asked.stop_at_usd = Some(0.05);
        let order = begin(&mut benchmark, &known, &asked).unwrap();
        let reply = Heard::Replied(ReplyUsage {
            output_tokens: 10_000,
            ..ReplyUsage::default()
        });
        benchmark.heard(order.id, reply, false, Ok(&library));
        let over = Heard::Over(Ok(Some(Stopped::Halted)));
        benchmark.heard(order.id, over, true, Ok(&library));
        let view = benchmark.view(known.facts());
        let run = &view.runs[0];
        assert_eq!((run.gave.tasks.len(), run.gave.of), (0, 5));
        assert_eq!(run.gave.stopped, Some(Stop::Budget));
        assert!((run.gave.spent_usd - 0.1).abs() < 1e-9);
        assert_eq!(library.benchmark_runs().unwrap().len(), 1);
        assert!(offer(&benchmark, &known, "anthropic").sets[0].guess);
    }

    #[test]
    fn a_task_that_did_not_run_says_nothing_of_the_model_s_pace() {
        let library = Library::in_memory().unwrap();
        let (mut benchmark, known) = (benchmark(), Known::new());
        let seconds = |benchmark: &Benchmark| {
            let set = offer(benchmark, &known, "claude_code").sets[1].clone();
            (set.seconds, set.guess)
        };
        let guess = seconds(&benchmark);
        let asked = click(&offer(&benchmark, &known, "claude_code"), TaskSet::Short);
        let test = |benchmark: &mut Benchmark, tasks: [Heard; 2]| {
            let order = begin(benchmark, &known, &asked).unwrap();
            for heard in tasks.into_iter().chain([Heard::Over(Ok(None))]) {
                benchmark.heard(order.id, heard, true, Ok(&library));
            }
        };
        let gone = || {
            [
                not_run("plate-two-holes", false),
                not_run("insert-block", true),
            ]
        };
        test(&mut benchmark, gone());
        assert_eq!(seconds(&benchmark), guess);
        let one = [
            ended("plate-two-holes", true),
            not_run("insert-block", false),
        ];
        test(&mut benchmark, one);
        let measured = seconds(&benchmark);
        assert!(!measured.1);
        // One that did not run hides no earlier test.
        test(&mut benchmark, gone());
        assert_eq!(seconds(&benchmark), measured);
    }

    #[test]
    fn a_test_the_library_cannot_keep_stays_until_the_app_ends() {
        let (mut benchmark, known) = (benchmark(), Known::new());
        let asked = click(&offer(&benchmark, &known, "claude_code"), TaskSet::Short);
        let order = begin(&mut benchmark, &known, &asked).unwrap();
        let closed = || Err("the disk is full");
        benchmark.heard(order.id, ended("plate-two-holes", true), true, closed());
        benchmark.heard(order.id, Heard::Over(Ok(None)), true, closed());
        let view = benchmark.view(known.facts());
        assert_eq!(view.error.unwrap().code, "library");
        assert_eq!(view.runs.len(), 1);
        benchmark.remove(view.runs[0].id, closed()).unwrap();
        assert_eq!(benchmark.view(known.facts()).runs, []);
    }

    #[test]
    fn a_task_that_fails_says_what_was_missing() {
        let Heard::Ended(result) = ended("t", false) else {
            unreachable!()
        };
        assert_eq!(why(&result), Some(Why::Wrong));
        let with = |change: &dyn Fn(&mut TaskResult)| {
            let mut result = (*result).clone();
            change(&mut result);
            why(&result)
        };
        assert_eq!(with(&|r| r.passed = true), None);
        assert_eq!(
            with(&|r| r.error = Some("no credit".into())),
            Some(Why::NoReply)
        );
        let Heard::Ended(refused) = not_run("t", true) else {
            unreachable!()
        };
        assert_eq!(why(&refused), Some(Why::NotRun));
        assert_eq!(
            with(&|r| r.rounds[0].ended = "no plan".into()),
            Some(Why::Unfinished)
        );
        assert_eq!(with(&|r| r.rounds.clear()), Some(Why::Unfinished));
        assert_eq!(
            with(&|r| r.rounds[0].checks = vec![Finding::fail("a note", "").as_note()]),
            Some(Why::Way)
        );
    }

    #[test]
    fn a_test_works_in_a_folder_of_its_own() {
        let cache = tempfile::tempdir().unwrap();
        let folder = work_folder(cache.path(), 7).unwrap();
        std::fs::write(folder.join("left"), "").unwrap();
        // The same test again starts with an empty one.
        assert_eq!(work_folder(cache.path(), 7).unwrap(), folder);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        let other = work_folder(cache.path(), 8).unwrap();
        assert!(folder.exists() && other.exists() && folder != other);
    }
}

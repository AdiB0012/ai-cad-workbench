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
    /// What a test of each provider's model takes.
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskLine {
    pub id: String,
    pub title: String,
    pub group: Group,
    /// Why it did not pass; `None` for one that did.
    pub why: Option<Why>,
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

    /// What a test of each provider's model takes, by `facts`.
    fn offers(&self, facts: Facts<'_>) -> Vec<Offer> {
        [
            ProviderKind::ClaudeCode,
            ProviderKind::Anthropic,
            ProviderKind::OpenaiCompatible,
        ]
        .into_iter()
        .map(|kind| {
            let sets = match &self.installed {
                Some(Ok(installed)) => [TaskSet::Short, TaskSet::Whole]
                    .map(|set| self.offer(installed, set, kind, facts))
                    .into(),
                _ => Vec::new(),
            };
            let missing = match &self.installed {
                Some(Err(why)) => Some(why.clone()),
                _ => None,
            };
            Offer {
                provider: kind.name(),
                model: facts.models.model(kind).to_owned(),
                blocked: missing.or_else(|| facts.blocked(kind)),
                sets,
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
        let measured = self.seconds_a_reply(kind, facts.models.model(kind));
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
            seconds: need.seconds(measured.unwrap_or(guess)),
            guess: measured.is_none(),
        }
    }

    /// How long the model took for a reply in its last test.
    fn seconds_a_reply(&self, kind: ProviderKind, model: &str) -> Option<f64> {
        let of_model = |kept: &&Kept| kept.provider == kind.name() && kept.model == model;
        let usage = &self.runs.iter().find(of_model)?.gave.usage;
        (usage.requests > 0).then(|| usage.seconds / usage.requests as f64)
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
            subject: Subject::Model { models, keychain },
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
                if running.stop_at_usd.is_some_and(|most| spent >= most) {
                    running.stop(Stop::Cost);
                } else if !budget_left {
                    running.stop(Stop::Budget);
                }
            }
            Heard::Ended(result) => {
                running.kept.gave.add(&result);
                self.library_error = running.kept.keep(library).err();
            }
            Heard::Over(over) => self.over(over, library),
        }
    }

    /// The test is over: it joins the others, unless not one task ended.
    fn over(&mut self, over: Result<Option<Stopped>, Failure>, library: Result<&Library, &str>) {
        let Some(mut running) = self.running.take() else {
            return;
        };
        running.kept.gave.stopped = match &over {
            Ok(None) => None,
            Ok(Some(Stopped::Halted)) => running.why.or(Some(Stop::AppClosed)),
            Ok(Some(Stopped::NoReply { .. } | Stopped::NotRun { .. })) => Some(Stop::NoReply),
            Ok(Some(Stopped::Cost { .. })) => Some(Stop::Cost),
            Err(_) => Some(Stop::Failed),
        };
        self.error = match over {
            Err(why) => Some(why),
            Ok(Some(Stopped::NoReply { why, .. } | Stopped::NotRun { why, .. })) => {
                Some(Failure::new("benchmark_no_reply", why))
            }
            Ok(_) => None,
        };
        if running.kept.gave.tasks.is_empty() {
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
        let all: u64 = self.replies.iter().map(|(_, replies)| replies).sum();
        let done = |id: &String| self.kept.gave.tasks.iter().any(|task| task.id == *id);
        let past: u64 = self
            .replies
            .iter()
            .filter(|(id, _)| done(id))
            .map(|(_, replies)| replies)
            .sum();
        if past == 0 {
            return self.seconds;
        }
        self.kept.gave.usage.seconds * all.saturating_sub(past) as f64 / past as f64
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
        });
        self.usage.add(&result.usage);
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
        return Some(Why::NoReply);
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

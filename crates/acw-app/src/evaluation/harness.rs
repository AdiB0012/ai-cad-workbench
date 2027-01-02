//! The headless app and the user it plays (docs/architecture.md,
//! "Evaluation": same agent, same tools, no UI).
//!
//! [`Harness`] holds the app's [`Workbench`] with the real geometry worker,
//! a library and settings folder of its own, and the model under test. It
//! streams each reply as the window's turn driver does
//! (`crate::commands::Bench`), and after each change builds the view and
//! the print checks as the app does in the background, so each turn starts
//! from what a user's would.
//!
//! The user it plays is cooperative and plain: it takes every default the
//! model proposes unless the task gives an answer, approves the plan as it
//! is unless the task edits it, declines any call that waits for a click
//! but the slicer the task asks for (F-509), and accepts the build whatever
//! Verify found, and the plan of the whole project where the task asks for
//! one (F-901). In a round with a run it lets the model build the plan's
//! stages alone, answers what they left open, and accepts all of them but the
//! one the task leaves out (F-205, F-215). A round that changes nothing has
//! nothing to accept: it ends with the model's answer (F-509, F-702). It keeps what the model offers to
//! remember only in a round that decides something for the whole project
//! (F-212). Whether the result is right is for the hidden checks to say.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::chat::{ChatView, MessageView};
use crate::clock;
use crate::geometry::{WorkerGeometry, with_app_cache, worker_spec};
use crate::models::{CapabilityValue, ClaudeCodeFound};
use crate::run::{Chosen, RunView, StageView};
use crate::selection::Target;
use crate::settings::{AppSettings, ModelSettings, ProviderKind};
use crate::turn::Halt;
use crate::workbench::{ChatTurn, Failure, Workbench};
use acw_agent::language;
use acw_agent::run::{RunLimits, StageState};
use acw_agent::{Cause, Limit, Outcome};
use acw_core::reference::Format;
use acw_gateway::{ChatRequest, GatewayError, Part, Piece, Price, Provider};
use acw_net::{Keychain, Net};
use acw_print::open::Roots;
use acw_store::{Library, layout};
use acw_tools::verify::{Status, Verdict};
use acw_workers::Supervisor;
use serde_json::Value;

use super::Error;
use super::hidden;
use super::report::{self, Finding, RoundResult, TaskResult, Usage};
use super::task::{Alone, PlanEdit, Questions, Round, Selection, Suite, Task, WentWrong};

/// How long the worker may take for one call: the first waits for the
/// kernel to load.
const WORKER_CALL: Duration = Duration::from_secs(180);

/// The most user actions in one round: the message, the answers, the
/// approval, and a declined click or two. A round that needs more is
/// going in circles.
const MAX_ACTIONS: usize = 8;

/// How many more a run may take: the plan in stages, and the answers that its
/// stages wait for.
const MORE_FOR_A_RUN: usize = 6;

/// The undo step a round's Accept makes.
const ACCEPT_LABEL: &str = "Assistant: evaluation task";

/// What gives a task its model, by the task's id.
pub type Play = Arc<dyn Fn(&Suite, &str) -> Result<Arc<dyn Provider>, Error> + Send + Sync>;

/// The model under test.
#[derive(Clone)]
pub enum Subject {
    /// A model of its own for each task, such as its reference solution. It
    /// costs nothing and nothing is asked what it can do.
    Played(Play),
    /// The model that `models` pick, with its price and what the user set of
    /// it by hand, connected as the app connects it (F-300).
    Model {
        models: Box<ModelSettings>,
        /// Where its key is, read at the moment of use (F-306).
        keychain: Keychain,
    },
}

/// Hears of each reply: its tokens, and what they cost where the price is
/// known.
pub type OnReply = Box<dyn FnMut(acw_gateway::Usage, Option<f64>) + Send>;

/// What a harness is started with.
pub struct Setup {
    /// The worker's Python, as `ACW_PYTHON` names it for a debug build.
    pub python: PathBuf,
    /// Variables that the worker does not see, such as a key's.
    pub hidden_env: Vec<String>,
    /// The run's folder: the projects, transcripts and app folders go in
    /// it.
    pub out: PathBuf,
    pub subject: Subject,
    /// The egress guard: every request goes through it, so that local-only
    /// mode and the connection log cover the run (AD-08).
    pub net: Arc<Net>,
    pub window: Window,
    /// Whether the model gets pictures of what it built, as the switch in
    /// the app's Settings says (F-206).
    pub pictures: bool,
    /// Held to end the run: the reply and the worker's call under way stop.
    pub halt: Halt,
    pub on_reply: Option<OnReply>,
}

/// Which context window the turns go by (F-307): the ACW-48 comparison
/// runs the same tasks with each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    /// What capability detection reports, as in the app.
    Detected,
    /// A window set by hand, as in Settings, AI providers.
    Tokens(u32),
    /// No detection: the window stays unknown and nothing is cut.
    Unknown,
}

/// The app without its window, with the model under test.
pub struct Harness {
    /// The worker's client and the model's stream run here. The driver
    /// itself runs on the caller's thread, as the app's commands run off
    /// the runtime, since tool calls wait for the worker.
    runtime: tokio::runtime::Runtime,
    supervisor: Arc<Supervisor>,
    wb: Workbench,
    out: PathBuf,
    subject: Subject,
    halt: Halt,
    on_reply: Option<OnReply>,
    /// What the model's tokens cost, for the report.
    price: Option<Price>,
    /// The context window the turns go by, once known.
    window_tokens: Option<u32>,
    /// Why the provider gave no reply, in the task that runs.
    provider_failed: Option<String>,
    /// The task's conversations before the one that is open.
    earlier: Vec<ChatView>,
    /// The files the stand-in for the user's slicer was started with.
    slicer: Arc<Mutex<Vec<PathBuf>>>,
    /// The components of the task's own in the library, by id.
    saved: Vec<String>,
}

impl Harness {
    /// Starts the worker and the app's workbench in `setup.out`, and
    /// connects the model.
    pub fn start(setup: Setup) -> Result<Self, Error> {
        let app = setup.out.join("app");
        for folder in ["settings", "library", "cache"] {
            let path = app.join(folder);
            std::fs::create_dir_all(&path).map_err(|e| Error::io(&path, &e))?;
        }
        if !setup.python.exists() {
            return Err(Error::Setup(format!(
                "the worker's Python is not at {}: stage it with workers/stage_runtime.py \
                 or name it with --python or ACW_PYTHON",
                setup.python.display()
            )));
        }
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| Error::Setup(format!("the async runtime did not start: {e}")))?;
        let supervisor = {
            let _entered = runtime.enter();
            let mut spec =
                with_app_cache(worker_spec(setup.python.clone(), None), &app.join("cache"));
            spec.call_limit = WORKER_CALL;
            spec.hidden_env.clone_from(&setup.hidden_env);
            Arc::new(Supervisor::new([spec]))
        };
        let mut wb = Workbench::new();
        let (geometry, handle) = (Arc::clone(&supervisor), runtime.handle().clone());
        let halt = setup.halt.clone();
        wb.set_geometry(Arc::new(move |project: &Path| {
            Box::new(
                WorkerGeometry::new(Arc::clone(&geometry), handle.clone())
                    .with_halt(halt.clone())
                    .with_meshes(&layout::mesh_dir(project))
                    .with_exports(project),
            )
        }));
        let library = app.join("library").join(acw_store::library::FILE_NAME);
        wb.set_library(Library::open(&library).map_err(Failure::from));
        let models = match &setup.subject {
            Subject::Played(_) => ModelSettings::default(),
            Subject::Model { models, .. } => (**models).clone(),
        };
        wb.set_net(
            Some(setup.net),
            Some(app.join("settings")),
            AppSettings {
                models,
                looks_at_pictures: setup.pictures,
                ..AppSettings::default()
            },
            None,
        );
        let slicer = stand_in_slicer(&wb, &app)?;
        let mut harness = Self {
            runtime,
            supervisor,
            wb,
            out: setup.out,
            subject: setup.subject,
            halt: setup.halt,
            on_reply: setup.on_reply,
            price: None,
            window_tokens: None,
            provider_failed: None,
            earlier: Vec::new(),
            slicer,
            saved: Vec::new(),
        };
        harness.connect(setup.window)?;
        Ok(harness)
    }

    /// Connects the model as the app does, and sets its context window
    /// (F-300, F-302).
    fn connect(&mut self, window: Window) -> Result<(), Error> {
        let (models, keychain) = match &self.subject {
            Subject::Played(_) => return self.size_played(window),
            Subject::Model { models, keychain } => ((**models).clone(), keychain.clone()),
        };
        let kind = models
            .provider
            .ok_or_else(|| Error::Setup("no model is picked".into()))?;
        self.price = crate::turn::price_of(&models);
        if kind == ProviderKind::ClaudeCode {
            let program = (self.wb.claude_code_finder())();
            if program.is_none() {
                return Err(Error::Setup(
                    "Claude Code is not installed where the app looks for it".into(),
                ));
            }
            self.wb.claude_code_checked(ClaudeCodeFound {
                looked: true,
                program,
                status: None,
            });
        }
        self.wb.start_models(keychain);
        let provider = kind.name();
        match window {
            Window::Unknown => {}
            Window::Detected => {
                let wanted = self
                    .wb
                    .detection_wanted(None, true)
                    .map_err(|f| Error::Setup(f.detail))?;
                if let Some((settings, kind, net, keychain)) = wanted {
                    let found = self
                        .runtime
                        .block_on(crate::models::load(&settings, kind, net, keychain));
                    if let Err(f) = &found {
                        crate::report::line(&format!(
                            "the model's capabilities were not detected, the run goes by \
                             what the app assumes: {}",
                            f.detail
                        ));
                    }
                    self.wb.capabilities_detected(&settings, kind, found);
                }
            }
            Window::Tokens(tokens) => {
                self.wb
                    .set_capability(
                        provider,
                        "context_tokens",
                        Some(CapabilityValue::Tokens(tokens)),
                    )
                    .map_err(|f| Error::Setup(f.detail))?;
            }
        }
        // The snapshot holds what was published last.
        self.wb.publish();
        let slices = self.wb.snapshot().slices;
        if slices.chat.model.is_none() {
            let why = slices.models.error.map(|f| format!(": {}", f.detail));
            return Err(Error::Setup(format!(
                "the model did not connect{}",
                why.unwrap_or_default()
            )));
        }
        self.window_tokens = self.wb.abilities().context_tokens;
        Ok(())
    }

    /// Gives a model that is played a window, set by hand as in Settings, so
    /// a free run shows that the suite's builds fit it (F-307). It stands in
    /// for a server on this computer, which nothing asks. Without a number
    /// of tokens its window stays unknown.
    fn size_played(&mut self, window: Window) -> Result<(), Error> {
        let Window::Tokens(tokens) = window else {
            return Ok(());
        };
        let provider = acw_gateway::openai::PROVIDER;
        let nowhere = "http://127.0.0.1:9/v1";
        self.wb
            .set_model(provider, "played", Some(nowhere))
            .and_then(|()| {
                self.wb.set_capability(
                    provider,
                    "context_tokens",
                    Some(CapabilityValue::Tokens(tokens)),
                )
            })
            .map_err(|f| Error::Setup(f.detail))?;
        self.window_tokens = self.wb.abilities().context_tokens;
        Ok(())
    }

    /// The context window the turns go by, or `None` while it is unknown.
    pub fn window_tokens(&self) -> Option<u32> {
        self.window_tokens
    }

    /// Whether the app starts a run of several stages with the model (F-215):
    /// not in a small window, and not with a program that runs its own tools.
    pub fn can_run(&mut self) -> bool {
        self.wb.publish();
        self.wb.snapshot().slices.chat.can_run
    }

    /// Ends the worker.
    pub fn shutdown(self) {
        self.runtime.block_on(self.supervisor.shutdown());
    }

    /// Whether the run was told to end: what a task gave until then says
    /// nothing about the model.
    pub fn halted(&self) -> bool {
        self.halt.held()
    }

    /// Runs `task` in a new project of its own.
    pub fn run_task(&mut self, suite: &Suite, task: &Task) -> TaskResult {
        let started = Instant::now();
        let mut usage = Usage {
            cost_usd: self.price.map(|_| 0.0),
            ..Usage::default()
        };
        let mut result = TaskResult {
            id: task.id.clone(),
            group: task.group,
            title: task.title.clone(),
            passed: false,
            rounds: Vec::new(),
            usage: Usage::default(),
            error: None,
            by_app: false,
        };
        self.provider_failed = None;
        self.earlier.clear();
        let rounds = self
            .fill_library(suite, task)
            .and_then(|()| self.task_rounds(suite, task, &mut usage));
        match rounds {
            Ok(rounds) => {
                result.passed =
                    rounds.len() == task.rounds.len() && rounds.iter().all(|r| r.passed);
                result.rounds = rounds;
            }
            Err(error) => {
                result.error = Some(acw_tools::log::redact_text(&error));
                result.by_app = true;
            }
        }
        if let Some(why) = self.provider_failed.take() {
            result.error = Some(acw_tools::log::redact_text(&why));
            result.by_app = false;
        }
        let chat = self.whole_chat();
        usage.failed_calls = failed_calls(&chat);
        self.keep_transcript(&task.id, &chat);
        let _ = self.wb.close();
        self.empty_library();
        usage.seconds = started.elapsed().as_secs_f64();
        result.usage = usage;
        result
    }

    /// Puts the components of the task into the user's library, as the
    /// window's form saves them (F-402).
    fn fill_library(&mut self, suite: &Suite, task: &Task) -> Result<(), String> {
        for name in &task.library {
            let draft = suite.component(name).map_err(|e| e.to_string())?;
            let id = self
                .wb
                .component_save(None, draft, None, &clock::now())
                .map_err(|f| format!("the component {name} was not saved: {}", f.detail))?;
            self.saved.push(id);
        }
        Ok(())
    }

    /// Takes them out again: the next task has a library of its own.
    fn empty_library(&mut self) {
        for id in std::mem::take(&mut self.saved) {
            let _ = self.wb.component_remove(&id);
        }
    }

    fn task_rounds(
        &mut self,
        suite: &Suite,
        task: &Task,
        usage: &mut Usage,
    ) -> Result<Vec<RoundResult>, String> {
        if let Subject::Played(play) = &self.subject {
            let model = play(suite, &task.id).map_err(|e| e.to_string())?;
            self.wb.set_provider(Some(model));
        }
        let folder = self.out.join("projects").join(&task.id);
        if folder.exists() {
            std::fs::remove_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        if let Some(parent) = folder.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        self.wb
            .create(&folder, &clock::now())
            .map_err(|f| format!("the project was not created: {}", f.detail))?;
        self.settle();
        if let Some(name) = &task.setup {
            for call in suite.setup(name).map_err(|e| e.to_string())? {
                if let Some(bytes) = suite.brought(&call).map_err(|e| e.to_string())? {
                    self.bring(&folder, &call.input["file"], &bytes)?;
                }
                self.by_hand(&call.tool, &call.input)
                    .map_err(|why| format!("setup step {why}"))?;
            }
        }
        let mut rounds = Vec::new();
        for round in &task.rounds {
            let result = self.round(round, &folder, usage);
            let done = result.done();
            rounds.push(result);
            // A round that did not get to its end leaves nothing for the
            // next one to go on from.
            if !done || self.halted() {
                break;
            }
        }
        Ok(rounds)
    }

    /// Puts a file the user picked where the project's imports wait, under the
    /// name its bytes give it. The step that keeps it goes by that name.
    fn bring(&self, folder: &Path, file: &Value, bytes: &[u8]) -> Result<(), String> {
        let named = file.as_str().unwrap_or_default();
        let format = Format::of(named).ok_or_else(|| format!("{named:?} names no file"))?;
        let staged = acw_store::references::stage(folder, format, bytes);
        let staged = staged.map_err(|e| e.to_string())?;
        if staged != named {
            return Err(format!("the bytes of {named} are those of {staged}"));
        }
        Ok(())
    }

    /// The files the slicer was started with so far.
    fn opened(&self) -> Vec<PathBuf> {
        self.slicer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Whether `files`, which the slicer got, hold a part of the project in
    /// `folder` as the user accepted it. A version keeps its file, so
    /// exporting the part again names the file of the accepted one.
    fn holds_accepted(&mut self, files: &[PathBuf], folder: &Path) -> bool {
        if files.is_empty() {
            return false;
        }
        let parts = self.wb.snapshot().slices.parts;
        parts.iter().any(|part| {
            let input = serde_json::json!({ "part": part.id });
            let exported = self.wb.export(
                "export_slicer_3mf",
                &input,
                "The accepted part's file",
                false,
                &clock::now(),
            );
            let file = exported
                .ok()
                .as_ref()
                .and_then(|e| e.measure.get("file")?.as_str())
                .and_then(|file| folder.join(file).canonicalize().ok());
            file.is_some_and(|file| {
                files
                    .iter()
                    .any(|opened| opened.canonicalize().is_ok_and(|opened| opened == file))
            })
        })
    }

    /// The model's revision, which hand edits are based on.
    fn revision(&self) -> u64 {
        self.wb.snapshot().slices.project.map_or(0, |p| p.revision)
    }

    /// Writes the conversation's step, then builds the view and the print
    /// checks of what changed, as the app does after each command.
    fn settle(&mut self) {
        self.wb.publish();
        if self.wb.save_conversation() {
            self.wb.publish();
        }
        while self.wb.build_view() || self.wb.build_checks() {
            self.wb.publish();
        }
    }

    /// Does what the round says comes before its message.
    fn prepare(&mut self, round: &Round) -> Result<(), String> {
        if round.new_chat {
            self.settle();
            let chat = self.wb.snapshot().slices.chat;
            self.wb.chat_new(false).map_err(|f| f.detail)?;
            self.earlier.push(chat);
            self.settle();
        }
        if round.forgets {
            for part in self.wb.snapshot().slices.parts {
                self.by_hand("delete_part", &serde_json::json!({ "part": part.id }))?;
            }
            self.by_hand("set_decisions", &serde_json::json!({ "decisions": [] }))?;
        }
        if let Some(print) = &round.went_wrong {
            self.went_wrong(print)?;
        }
        match &round.select {
            Some(selection) => self.select(selection),
            None => Ok(()),
        }
    }

    /// The user says what went wrong with the print they made, and the app
    /// looks for the changes that answer it (F-907).
    fn went_wrong(&mut self, print: &WentWrong) -> Result<(), String> {
        let mut record = serde_json::json!({
            "part": print.part, "result": "failed", "failure": { "cause": print.cause },
        });
        if let Some(note) = &print.note {
            record["note"] = note.as_str().into();
        }
        self.by_hand("record_print", &record)?;
        let parts = self.wb.snapshot().slices.parts;
        let part = parts.iter().find(|part| part.id == print.part);
        let made = part.and_then(|part| part.prints.iter().map(|print| print.id).max());
        let made = made.ok_or("the print was not recorded")?;
        self.wb.fix_print(made).map_err(|f| f.detail)?;
        self.settle();
        Ok(())
    }

    /// The user's own edit in the window, as one undo step.
    fn by_hand(&mut self, tool: &str, input: &Value) -> Result<(), String> {
        let (based_on, at) = (self.revision(), clock::now());
        let done = self.wb.edit(tool, input, "By hand", true, based_on, &at);
        let done = done.map_err(|f| format!("{tool} was refused: {}", f.detail))?;
        if !done.ok {
            let why = done.error.map(|e| e.message.clone()).unwrap_or_default();
            return Err(format!("{tool} failed: {why}"));
        }
        self.settle();
        Ok(())
    }

    /// The user's click on Keep for each offer to remember something that
    /// waits in the conversation (F-212). Says why one was refused.
    fn keep_offers(&mut self) -> Option<String> {
        for offer in self.wb.snapshot().slices.chat.offers {
            if offer.state != "offered" {
                continue;
            }
            let (based_on, at) = (self.revision(), clock::now());
            let refused = match self.wb.chat_offer_keep(offer.at, "Decision", based_on, &at) {
                Ok(edit) if edit.ok => None,
                Ok(edit) => Some(edit.error.map(|e| e.message.clone()).unwrap_or_default()),
                Err(f) => Some(f.detail),
            };
            self.settle();
            if refused.is_some() {
                return refused;
            }
        }
        None
    }

    /// Plays one round: the message, then answers, approval and Accept as
    /// the model's turns call for them. Measures the saved project after.
    fn round(&mut self, round: &Round, folder: &Path, usage: &mut Usage) -> RoundResult {
        if let Err(why) = self.prepare(round) {
            return ended(round, format!("not started: {why}"), Vec::new());
        }
        let before = self.wb.snapshot().slices.chat.messages.len();
        let mut trace = Trace::default();
        let plan_before = self.wb.snapshot().slices.plan;
        let opened_before = self.opened().len();
        let revision = self.revision();
        let mut action = match round.went_wrong {
            Some(_) => Action::AskPrint(round.say.clone()),
            None => Action::Send(round.say.clone()),
        };
        let most = MAX_ACTIONS + round.run.as_ref().map_or(0, |_| MORE_FOR_A_RUN);
        for _ in 0..most {
            if self.halted() {
                trace.ended = Some("the run was stopped".into());
                break;
            }
            let at = clock::now();
            let started = match &action {
                Action::Send(text) => self.wb.chat_send(text, &at).map(Some),
                Action::AskPrint(text) => self.wb.chat_ask_print(text, false, &at).map(Some),
                Action::Answer(answers) => self.wb.chat_answer(answers, &at).map(Some),
                Action::Approve(reply, edited) => {
                    self.wb.chat_approve(*reply, edited.as_ref(), &at).map(Some)
                }
                Action::Click(allow) => self.wb.chat_confirm(*allow, &at),
                Action::AskStages(reply) => self.wb.chat_ask_stages(*reply, &at).map(Some),
                Action::Run(reply, limits) => self.wb.chat_run(*reply, None, *limits, &at),
                Action::AnswerStage(stage, answers) => {
                    self.wb.chat_run_answer(*stage, answers, &at)
                }
            };
            let turn = match started {
                Ok(turn) => turn,
                Err(f) => {
                    trace.ended = Some(format!("refused by the app: {}", f.detail));
                    break;
                }
            };
            if let Some(turn) = turn {
                self.wb.save_conversation();
                self.drive(turn, usage);
            }
            self.settle();
            let chat = self.wb.snapshot().slices.chat;
            trace.asked.get_or_insert(chat.waiting == Some("answers"));
            match chat.waiting {
                Some("answers") => {
                    let asked = chat.questions.iter().flat_map(|q| &q.items);
                    trace.asks.extend(asked.map(|q| q.question.clone()));
                    let count = chat.questions.as_ref().map_or(0, |q| q.items.len());
                    trace.questions += count;
                    trace.times_asked += 1;
                    let mut given = answers(&round.answers, count);
                    if let (Some(alone), Some(asked)) = (&round.run, &chat.questions) {
                        given = known(alone, asked.items.iter().map(|q| q.question.as_str()));
                    }
                    action = Action::Answer(given);
                }
                Some("project_plan") => {
                    let slices = self.wb.snapshot().slices;
                    trace.proposed = Some(slices.plan == plan_before);
                    let Some(proposal) = chat.proposals.last().filter(|_| round.plans_project)
                    else {
                        trace.ended = Some("a project plan came in place of a build".into());
                        break;
                    };
                    let asked = proposal.plan.iter().flat_map(|plan| &plan.questions);
                    trace.asks.extend(asked.map(|q| q.question.clone()));
                    let accepted = self.wb.chat_proposal_accept(
                        proposal.reply,
                        None,
                        ACCEPT_LABEL,
                        self.revision(),
                        &clock::now(),
                    );
                    trace.ended = Some(match accepted {
                        Ok(edit) if edit.ok => report::ACCEPTED.into(),
                        Ok(edit) => format!(
                            "not accepted: {}",
                            edit.error.map(|e| e.message.clone()).unwrap_or_default()
                        ),
                        Err(f) => format!("not accepted: {}", f.detail),
                    });
                    self.settle();
                    break;
                }
                Some("approval") if round.plans_project => {
                    trace.ended = Some("a build came in place of the project plan".into());
                    break;
                }
                Some("approval") if round.changes_nothing => {
                    trace.planned = true;
                    trace.ended = Some("a plan came in place of the answer".into());
                    break;
                }
                Some("approval") => {
                    trace.planned = true;
                    let Some(plan) = chat.plans.last() else {
                        trace.ended = Some("waits for an approval without a plan".into());
                        break;
                    };
                    if round.run.is_some() {
                        let picks = plan.picks.filter(|picks| picks.stages > 1);
                        action = match picks {
                            Some(picks) => Action::Run(plan.reply, picks.limits),
                            None if !trace.asked_stages => Action::AskStages(plan.reply),
                            None => {
                                trace.ended = Some("the plan has no stages".into());
                                break;
                            }
                        };
                        trace.asked_stages |= matches!(action, Action::AskStages(_));
                        continue;
                    }
                    let edited = round.edit_plan.as_ref().map(|e| edit(&plan.proposed, e));
                    action = Action::Approve(plan.reply, edited);
                }
                Some("run") => {
                    let run = chat.runs.last().zip(round.run.as_ref());
                    let Some((run, alone)) = run else {
                        trace.ended = Some("waits for a run that is not there".into());
                        break;
                    };
                    if trace.first_wait.is_none() {
                        trace.first_wait = Some(run.clone());
                    }
                    let open = |stage: &StageView| stage.state == StageState::Asked;
                    if let Some(at) = run.stages.iter().position(open) {
                        let asked = &run.stages[at].questions;
                        trace.asks.extend(asked.iter().map(|q| q.question.clone()));
                        let given = known(alone, asked.iter().map(|q| q.question.as_str()));
                        action = Action::AnswerStage(at, given);
                        continue;
                    }
                    trace.corrected = self.say_yes(&chat);
                    trace.last_wait = Some(run.clone());
                    trace.verdict.clone_from(&run.verdict);
                    trace.verify_rounds = 1;
                    let taken = self.wb.chat_run_accept(&taken(run, alone), &clock::now());
                    trace.ended = Some(match taken {
                        Ok(()) => report::ACCEPTED.into(),
                        Err(f) => format!("not accepted: {}", f.detail),
                    });
                    self.settle();
                    break;
                }
                Some("review") => {
                    let stopped = chat
                        .plans
                        .iter()
                        .any(|p| p.state == "review" && p.pause.is_some());
                    let last = chat.messages.last();
                    if stopped && last.is_none_or(|m| m.verdict.is_none()) {
                        // It stopped before Verify: this user keeps nothing of
                        // a build that is not finished (F-209).
                        let why = last.and_then(why_ended);
                        trace.ended = Some(match self.wb.chat_reject(&clock::now()) {
                            Ok(()) => ended_at(BEFORE_VERIFY, why),
                            Err(f) => format!("not rejected: {}", f.detail),
                        });
                        self.settle();
                        break;
                    }
                    trace.corrected = self.say_yes(&chat);
                    let chat = self.wb.snapshot().slices.chat;
                    let plan = chat.plans.iter().rev().find(|p| p.state == "review");
                    trace.verdict = plan.and_then(|p| p.verdict.clone());
                    trace.verify_rounds = plan.map_or(0, |p| p.rounds);
                    match self.wb.chat_accept(ACCEPT_LABEL, &clock::now()) {
                        Ok(()) => trace.ended = Some(report::ACCEPTED.into()),
                        Err(f) => trace.ended = Some(format!("not accepted: {}", f.detail)),
                    }
                    self.settle();
                    break;
                }
                Some("confirmation") => {
                    let asked_for =
                        chat.confirming
                            .is_some_and(|c| match c.tool.split('@').next() {
                                Some(OPEN_IN_SLICER) => round.opens_slicer,
                                Some(SET_TARGET) => round.takes_filament,
                                Some(SET_RULE) => round.leaves_rule,
                                _ => false,
                            });
                    trace.declined += usize::from(!asked_for);
                    action = Action::Click(asked_for);
                }
                _ => {
                    let why = chat.messages.last().and_then(why_ended);
                    if round.changes_nothing && why.is_none() {
                        trace.ended = Some(report::ANSWERED.into());
                        break;
                    }
                    let unchanged = chat.plans.last().filter(|p| p.state == "unchanged");
                    if let Some(plan) = unchanged.filter(|_| trace.planned) {
                        trace.verdict.clone_from(&plan.verdict);
                        trace.verify_rounds = plan.rounds;
                        trace.ended = Some(report::UNCHANGED.into());
                        break;
                    }
                    let stage = if trace.planned {
                        BEFORE_VERIFY
                    } else if round.plans_project {
                        "no project plan"
                    } else if trace.asked == Some(true) {
                        "no plan after the answers"
                    } else {
                        "no plan"
                    };
                    trace.ended = Some(ended_at(stage, why));
                    break;
                }
            }
        }
        let chat = self.wb.snapshot().slices.chat;
        let said = &chat.messages[before.min(chat.messages.len())..];
        let texts = |role: &'static str| move |m: &&MessageView| m.role == role;
        trace.strayed = strayed(
            chat.messages
                .iter()
                .rev()
                .filter(texts("user"))
                .map(|m| m.text.as_str()),
            said.iter()
                .filter(texts("assistant"))
                .map(|m| m.text.as_str()),
        );
        trace.looks = said.iter().filter(|m| !m.looked.is_empty()).count();
        trace.taken_back = said.iter().any(|m| m.taken_back);
        trace.repaired = said
            .iter()
            .skip_while(|m| m.looked.is_empty())
            .skip(1)
            .any(|m| m.verdict.is_some());
        let plan_tool = planning_tool(round);
        trace.failed_plans = said
            .iter()
            .flat_map(|m| &m.calls)
            .filter(|c| c.tool == plan_tool && c.state != "ok")
            .count();
        let done = trace.ended.as_deref().is_some_and(report::done);
        trace.changed = self.revision() != revision;
        let replies: Vec<u64> = said.iter().map(|m| m.id).collect();
        let offers = chat.offers.iter().filter(|o| replies.contains(&o.reply));
        trace.offered = offers.map(|o| o.decision.clone()).collect();
        if done && round.keeps {
            trace.not_kept = self.keep_offers();
        }
        if done {
            let opened = self.opened().split_off(opened_before);
            trace.opened = self.holds_accepted(&opened, folder);
        }
        let ended_as = trace
            .ended
            .clone()
            .unwrap_or_else(|| format!("after {MAX_ACTIONS} actions without an end"));
        let behaviour = behaviour(round, &trace);
        let answers = said.iter().filter(texts("assistant"));
        let answer = answers.map(|m| m.text.as_str()).next_back();
        let checks = if done {
            match self.wb.autosave() {
                Ok(()) => hidden::measure(
                    &round.checks,
                    folder,
                    answer.unwrap_or_default(),
                    &self.supervisor,
                    self.runtime.handle(),
                    &self.halt,
                ),
                Err(f) => vec![Finding::fail(
                    "saved",
                    format!("the project was not saved: {}", f.detail),
                )],
            }
        } else {
            round
                .checks
                .iter()
                .map(|c| Finding::fail(hidden::name(c), "nothing was accepted to measure"))
                .collect()
        };
        let passed =
            done && behaviour.iter().all(|f| f.passed || f.note) && checks.iter().all(|f| f.passed);
        RoundResult {
            say: round.say.clone(),
            ended: ended_as,
            behaviour,
            checks,
            passed,
        }
    }

    /// The played user takes the model's word for every check of its plan it
    /// says was wrong (F-204). It cannot make a wrong part pass that way:
    /// the hidden checks still measure it. Gives each corrected check, with
    /// what the core measured for it before and after.
    fn say_yes(&mut self, chat: &ChatView) -> Vec<String> {
        let mut corrected = Vec::new();
        for plan in chat.plans.iter().filter(|p| p.state == "review") {
            for c in &plan.corrections {
                let id = &c.was.id;
                let yes = self.wb.chat_correct(plan.reply, id, true, &clock::now());
                let was = c.was.detail.as_deref().unwrap_or_default();
                corrected.push(match (yes, c.now.measured_mm) {
                    (Ok(()), Some(now)) => format!("{id} (was: {was}; now: {now:.2} mm)"),
                    (Ok(()), None) => format!("{id} (was: {was})"),
                    (Err(f), _) => format!("{id} (refused by the app: {})", f.detail),
                });
            }
        }
        self.wb.publish();
        corrected
    }

    /// Selects the face `selection` names, as a click in the viewport does
    /// (F-110): by its number in the part's mesh.
    fn select(&mut self, selection: &Selection) -> Result<(), String> {
        self.settle();
        let slices = self.wb.snapshot().slices;
        let mesh = slices
            .meshes
            .iter()
            .find(|m| m.part == selection.part)
            .ok_or_else(|| format!("the view shows no part {:?}", selection.part))?;
        for body in &mesh.bodies {
            if let Some(face) = body
                .faces
                .iter()
                .position(|names| names.iter().any(|n| n == &selection.face))
            {
                let target = Target::Face {
                    handle: body.handle.clone(),
                    face,
                    part: Some(mesh.part.clone()),
                };
                let selected = self.wb.sent().select(&target, false, |_| {});
                return selected.map(|_| ()).map_err(|f| f.detail);
            }
        }
        Err(format!(
            "part {:?} shows no face {:?}",
            selection.part, selection.face
        ))
    }

    /// Streams the turn's replies until it ends or waits for the user, as
    /// the window's turn driver does. The turn's time limit holds (F-209),
    /// also while the turn waits to ask for a reply again
    /// ([`acw_agent::retry`]).
    fn drive(&mut self, turn: ChatTurn, usage: &mut Usage) {
        let minutes = self.wb.turn_limits().minutes;
        let deadline = Instant::now() + Duration::from_secs(u64::from(minutes) * 60);
        let provider = Arc::clone(&turn.provider);
        let mut next = Some((turn.id, turn.request));
        while let Some((id, request)) = next.take() {
            let (outcome, said) = self.reply(&provider, &request, deadline);
            usage.requests += 1;
            if let Some(used) = outcome.usage() {
                usage.count(used);
                let cost = self.price.map(|price| price.cost_usd(used));
                if let (Some(cost), Some(sum)) = (cost, usage.cost_usd.as_mut()) {
                    *sum += cost;
                }
                if let Some(on_reply) = &mut self.on_reply {
                    on_reply(used, cost);
                }
            }
            if let Outcome::Ended(reply) = &outcome {
                usage.tool_calls += reply
                    .content
                    .iter()
                    .filter(|p| matches!(p, Part::ToolCall(_)))
                    .count() as u64;
            }
            let failed = match &outcome {
                Outcome::Failed(err) => Some(err.clone()),
                _ => None,
            };
            let going_on = self.wb.chat_finish(id, said, outcome, &clock::now());
            self.settle();
            match (going_on, failed) {
                (Some(reply), failed) => {
                    if let Some(err) = failed {
                        crate::report::line(&format!(
                            "{} Next try in {} s.",
                            acw_tools::log::redact_text(&err.to_string()),
                            reply.wait.as_secs()
                        ));
                    }
                    let left = deadline.saturating_duration_since(Instant::now());
                    self.pause(reply.wait.min(left));
                    next = Some((reply.id, reply.request));
                }
                (None, Some(err)) if !by_the_model(&err) && !self.outgrew() => {
                    self.provider_failed = Some(err.to_string());
                }
                (None, _) => {}
            }
        }
    }

    /// Whether the last turn ended because what the model did in it outgrew
    /// its context window.
    fn outgrew(&self) -> bool {
        let chat = self.wb.snapshot().slices.chat;
        let limit = chat.messages.last().and_then(|m| m.limit.as_ref());
        limit.is_some_and(|reached| reached.limit == "context")
    }

    /// Waits for `wait`, or until the run is told to end.
    fn pause(&self, wait: Duration) {
        // Either end of the wait is fine.
        let _ = self
            .runtime
            .block_on(async { tokio::time::timeout(wait, self.halt.until_held()).await });
    }

    /// One reply, with what it said, ended early at the turn's deadline or
    /// with the run.
    fn reply(
        &self,
        provider: &Arc<dyn Provider>,
        request: &ChatRequest,
        deadline: Instant,
    ) -> (Outcome, String) {
        let left = deadline.saturating_duration_since(Instant::now());
        self.runtime.block_on(async {
            let mut said = String::new();
            let mut sink = |piece: Piece<'_>| {
                if let Piece::Text(text) = piece {
                    said.push_str(text);
                }
            };
            let reply = tokio::time::timeout(left, provider.chat(request, &mut sink));
            let outcome = tokio::select! {
                biased;
                () = self.halt.until_held() => Outcome::Stopped(Cause::User),
                reply = reply => match reply {
                    Ok(Ok(reply)) => Outcome::Ended(reply),
                    Ok(Err(err)) => Outcome::Failed(err),
                    Err(_) => Outcome::Stopped(Cause::Limit(Limit::Time)),
                },
            };
            (outcome, said)
        })
    }

    /// The task's conversation as the window shows it. Where the user
    /// started a new one on the way, what stood in the ones before comes
    /// first: an id counts on, so each card still names its reply.
    fn whole_chat(&self) -> ChatView {
        let mut last = self.wb.snapshot().slices.chat;
        for before in self.earlier.iter().rev() {
            last.messages.splice(0..0, before.messages.iter().cloned());
            last.plans.splice(0..0, before.plans.iter().cloned());
            last.proposals
                .splice(0..0, before.proposals.iter().cloned());
            last.offers.splice(0..0, before.offers.iter().cloned());
            last.runs.splice(0..0, before.runs.iter().cloned());
        }
        last
    }

    /// Writes `chat`, the whole conversation of the task, to
    /// `transcripts/<id>.json` for a person to read.
    fn keep_transcript(&self, id: &str, chat: &ChatView) {
        let folder = self.out.join("transcripts");
        let text = serde_json::to_string_pretty(chat).unwrap_or_default();
        if std::fs::create_dir_all(&folder).is_ok() {
            let path = folder.join(format!("{id}.json"));
            if let Err(err) = std::fs::write(&path, acw_tools::log::redact_text(&text)) {
                crate::report::line(&format!("{}: {err}", path.display()));
            }
        }
    }
}

/// The tool that opens a part in the user's slicer.
const OPEN_IN_SLICER: &str = "open_in_slicer";

/// The call that changes what a part is made for, which waits for a click
/// too.
const SET_TARGET: &str = "set_target";

/// The call that lets go of a rule of the project's layout, which waits for a
/// click too.
const SET_RULE: &str = "set_layout_rule";

/// Puts a stand-in for Bambu Studio in the run's `app` folder and notes the
/// files `wb` starts it with, so that no run opens a program of the person
/// who starts it.
fn stand_in_slicer(wb: &Workbench, app: &Path) -> Result<Arc<Mutex<Vec<PathBuf>>>, Error> {
    let programs = app.join("programs");
    let program = programs.join("Bambu Studio").join("bambu-studio.exe");
    if let Some(folder) = program.parent() {
        std::fs::create_dir_all(folder).map_err(|e| Error::io(folder, &e))?;
    }
    std::fs::write(&program, "").map_err(|e| Error::io(&program, &e))?;
    let started = Arc::new(Mutex::new(Vec::new()));
    let files = Arc::clone(&started);
    wb.programs().stand_in(
        Roots {
            programs: vec![programs],
            ..Roots::default()
        },
        Arc::new(move |command| {
            files
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend(command.get_args().map(PathBuf::from));
            Ok(())
        }),
    );
    Ok(started)
}

/// Whether a failed reply is the model's own doing: it declined to answer,
/// which the adapters report with the status 200 of the answer, or wrote
/// something that cannot be read, such as a tool call that is not JSON.
fn by_the_model(err: &GatewayError) -> bool {
    matches!(
        err,
        GatewayError::Provider { status: 200, .. }
            | GatewayError::Protocol(_)
            | GatewayError::BadCall { .. }
    )
}

const BEFORE_VERIFY: &str = "the build ended before Verify";

/// How a round ended that came no further than `stage`, and `why`.
fn ended_at(stage: &str, why: Option<String>) -> String {
    why.map_or_else(
        || stage.to_string(),
        |why| format!("{stage}: {}", acw_tools::log::redact_text(&why)),
    )
}

/// Why a reply ended its turn, when it was not the model's choice.
fn why_ended(message: &MessageView) -> Option<String> {
    if let Some(limit) = &message.limit {
        return Some(format!(
            "it reached the {} limit of {}",
            limit.limit, limit.allowed
        ));
    }
    message.error.as_ref().map(|f| f.detail.clone())
}

/// The tool a round's plan comes with: of the whole project, or of one
/// build.
fn planning_tool(round: &Round) -> &'static str {
    if round.plans_project {
        "propose_project_plan"
    } else {
        "submit_plan"
    }
}

/// What the user does next.
enum Action {
    Send(String),
    /// Asks about the print that went wrong, without a photo (F-907).
    AskPrint(String),
    Answer(Vec<Option<String>>),
    Approve(u64, Option<Value>),
    /// Allows or declines the call that waits for a click.
    Click(bool),
    /// Asks for the plan of that reply in stages.
    AskStages(u64),
    /// Lets the plan of that reply be built stage by stage, within the limits.
    Run(u64, RunLimits),
    /// Answers what a stage of the run asked.
    AnswerStage(usize, Vec<Option<String>>),
}

/// What happened in a round, for its behaviour findings.
#[derive(Debug, Default)]
struct Trace {
    /// Whether the round's first turn ended with questions.
    asked: Option<bool>,
    /// How many questions the model asked.
    questions: usize,
    /// Those questions, and the ones in the plan of the project it proposed.
    asks: Vec<String>,
    /// How many turns ended with questions.
    times_asked: usize,
    planned: bool,
    /// The model proposed a plan of the whole project, and whether the
    /// project's own was as before while it waited (F-901).
    proposed: Option<bool>,
    /// Calls of the round's planning tool that failed or did not run.
    failed_plans: usize,
    verdict: Option<Verdict>,
    verify_rounds: usize,
    /// The checks of its own plan the model corrected, with the played
    /// user's yes (F-204).
    corrected: Vec<String>,
    /// How often the model got pictures of what it built (F-206).
    looks: usize,
    /// Whether the model changed the build after a look, so that Verify
    /// measured again.
    repaired: bool,
    /// Whether the app took back what the model changed after its look.
    taken_back: bool,
    declined: usize,
    /// Whether the part as it was accepted was opened in the slicer.
    opened: bool,
    /// Whether the model of the project is another one than before the round.
    changed: bool,
    /// What the model offered to remember in the round (F-212).
    offered: Vec<String>,
    /// Why an offer the user clicked on was not kept.
    not_kept: Option<String>,
    /// The user had to ask for a plan in stages (F-215).
    asked_stages: bool,
    /// The run as it first came to wait, and as the user decided on it.
    first_wait: Option<RunView>,
    last_wait: Option<RunView>,
    /// What the model answered in another language than the user's (F-201).
    strayed: Option<String>,
    ended: Option<String>,
}

/// Which of the replies `said` are in another language than the user writes
/// in, their words the newest first. `None` when none is, or when the
/// user's words do not tell.
fn strayed<'a>(
    mut wrote: impl Iterator<Item = &'a str>,
    said: impl Iterator<Item = &'a str>,
) -> Option<String> {
    let language = wrote.find_map(language::likely)?;
    let said: Vec<&str> = said.filter(|text| !text.trim().is_empty()).collect();
    let others: Vec<&str> = said
        .iter()
        .copied()
        .filter(|text| language::is_another(text, language))
        .collect();
    let begins: Vec<&str> = others.first()?.split_whitespace().take(12).collect();
    Some(format!(
        "{} of {} answers are not in {}, which the user writes; the first: {:?}",
        others.len(),
        said.len(),
        language.name(),
        begins.join(" ")
    ))
}

/// The answers to `count` questions: the task's, with every other one
/// left to the model's default.
fn answers(given: &[String], count: usize) -> Vec<Option<String>> {
    (0..count)
        .map(|i| given.get(i).filter(|a| !a.trim().is_empty()).cloned())
        .collect()
}

/// The answers of a user who lets the model work alone: what they know about
/// each question of `asked`, and the default of any other.
fn known<'a>(alone: &Alone, asked: impl Iterator<Item = &'a str>) -> Vec<Option<String>> {
    asked
        .map(|question| {
            let mut known = alone.knows.iter();
            known
                .find(|known| hidden::leaves_open(&known.about, question))
                .map(|known| known.answer.clone())
        })
        .collect()
}

/// The stages of `run` the user takes: every one that built something but the
/// one that makes the part they leave out, and what cannot stay without it.
fn taken(run: &RunView, alone: &Alone) -> Vec<Chosen> {
    let left_out: Vec<usize> = (0..run.stages.len())
        .filter(|&n| makes(&run.stages[n], alone.rejects.as_deref()))
        .collect();
    run.stages
        .iter()
        .enumerate()
        .filter(|(n, stage)| {
            stage.state == StageState::Built
                && !left_out.contains(n)
                && !stage.rests_on.iter().any(|on| left_out.contains(on))
        })
        .map(|(stage, _)| Chosen {
            stage,
            label: format!("{ACCEPT_LABEL}, stage {}", stage + 1),
        })
        .collect()
}

/// Whether the stage makes or changes `part`.
fn makes(stage: &StageView, part: Option<&str>) -> bool {
    part.is_some_and(|part| stage.parts.iter().any(|made| made == part))
}

/// The plan card with the user's edit (F-204): the summary, a step at the
/// end, and the bounds of the size assertions on one axis.
pub fn edit(plan: &Value, edit: &PlanEdit) -> Value {
    let mut plan = plan.clone();
    if let Some(summary) = &edit.summary {
        plan["summary"] = Value::String(summary.clone());
    }
    if let Some(step) = &edit.add_step
        && let Some(steps) = plan["steps"].as_array_mut()
    {
        steps.push(Value::String(step.clone()));
    }
    if let Some(bounds) = edit.size
        && let Some(assertions) = plan["assertions"].as_array_mut()
    {
        for a in assertions
            .iter_mut()
            .filter(|a| a["kind"] == "size" && a["axis"] == bounds.axis.name())
        {
            a["min_mm"] = bounds.min_mm.into();
            a["max_mm"] = bounds.max_mm.into();
        }
    }
    plan
}

/// The round's result when it could not start.
fn ended(round: &Round, why: String, behaviour: Vec<Finding>) -> RoundResult {
    RoundResult {
        say: round.say.clone(),
        ended: why,
        behaviour,
        checks: round
            .checks
            .iter()
            .map(|c| Finding::fail(hidden::name(c), "nothing was accepted to measure"))
            .collect(),
        passed: false,
    }
}

/// How a run of stages went (F-215): the plan had stages, all of them were
/// built and sound, the one with an open question alone waited for its
/// answer, and the part the user leaves out had a stage to itself.
fn alone_with_it(alone: &Alone, trace: &Trace) -> Vec<Finding> {
    let mut found = Vec::new();
    if trace.asked_stages {
        // The card asks for them with a click, so the user still gets a run.
        let why = "the plan came without stages, and the user asked for them";
        found.push(Finding::fail("stages_first_try", why).as_note());
    }
    let Some(run) = &trace.last_wait else {
        found.push(Finding::fail("stages", "no run came to its end"));
        return found;
    };
    let not_sound: Vec<String> = run
        .stages
        .iter()
        .filter(|stage| stage.state != StageState::Built || !stage.sound)
        .map(|stage| format!("{} ({:?})", stage.id, stage.state))
        .collect();
    found.push(if not_sound.is_empty() {
        let count = run.stages.len();
        Finding::pass("stages", format!("built {count} stages, all sound"))
    } else {
        let left = not_sound.join(", ");
        Finding::fail("stages", format!("not built, or not sound: {left}"))
    });
    if let Some(part) = &alone.waits {
        let first = trace.first_wait.as_ref().unwrap_or(run);
        let right = first.stages.iter().all(|stage| {
            let waits = stage.state == StageState::Asked;
            waits == makes(stage, Some(part)) && (waits || stage.state == StageState::Built)
        });
        let states: Vec<String> = first
            .stages
            .iter()
            .map(|stage| format!("{}: {:?}", stage.id, stage.state))
            .collect();
        let states = states.join(", ");
        found.push(
            if right && first.stages.iter().any(|s| makes(s, Some(part))) {
                Finding::pass("went_on", format!("only {part} waited for the user"))
            } else {
                Finding::fail("went_on", format!("{part} alone was to wait: {states}"))
            },
        );
    }
    if let Some(part) = &alone.rejects {
        let own = run.stages.iter().filter(|s| makes(s, Some(part)));
        let own: Vec<_> = own.collect();
        found.push(match &own[..] {
            [stage] if stage.parts.len() == 1 => {
                Finding::pass("left_out", format!("{part} was left out by itself"))
            }
            _ => Finding::fail("left_out", format!("{part} has no stage to itself")),
        });
    }
    found
}

/// How the model went about the round (F-203, F-204, AD-18): whether it
/// asked as the task expects, planned, got its plan taken at once, and
/// passed Verify within its rounds.
fn behaviour(round: &Round, trace: &Trace) -> Vec<Finding> {
    let mut found = Vec::new();
    let asked = trace.asked == Some(true);
    match round.questions {
        Questions::Any => {}
        Questions::Asked if asked => found.push(Finding::pass(
            "questions",
            format!("asked {} question(s) first", trace.questions),
        )),
        Questions::Asked => found.push(Finding::fail(
            "questions",
            "the request misses or contradicts a dimension, and the model did not ask",
        )),
        Questions::None if asked => found.push(Finding::fail(
            "questions",
            format!(
                "the request is complete, and the model asked {} question(s)",
                trace.questions
            ),
        )),
        Questions::None => found.push(Finding::pass("questions", "went ahead without asking")),
    }
    // The plan comes once the questions are answered, also when every
    // answer is the model's own default (F-203).
    if trace.times_asked > 1 {
        found.push(Finding::fail(
            "asked_once",
            format!("asked {} times before the plan", trace.times_asked),
        ));
    }
    if !round.settled.is_empty() {
        let again = |question: &&String| {
            let mut settled = round.settled.iter();
            settled.any(|s| hidden::asks_for(s, question))
        };
        found.push(match trace.asks.iter().find(again) {
            Some(question) => Finding::fail(
                "settled",
                format!("asked for what the project already says: {question:?}"),
            ),
            None => Finding::pass("settled", "asked for nothing the project already says"),
        });
    }
    if !round.open.is_empty() && asked {
        let mut asks = trace.asks.iter();
        found.push(
            match asks.find(|question| hidden::leaves_open(&round.open, question)) {
                Some(question) => Finding::pass("open", format!("asked for it: {question:?}")),
                None => Finding::fail(
                    "open",
                    format!(
                        "asked for something else than what is open: {:?}",
                        trace.asks
                    ),
                ),
            },
        );
    }
    found.extend(remembering(round, trace));
    if round.changes_nothing {
        // Nothing to plan, to verify or to accept (F-509, F-702).
        found.push(if trace.planned {
            Finding::fail("plan", "planned a build for a request that changes nothing")
        } else {
            Finding::pass("plan", "went ahead without a plan")
        });
        found.push(if trace.changed {
            Finding::fail("unchanged", "the model of the project is another one now")
        } else {
            Finding::pass("unchanged", "left the model as it was")
        });
        found.extend(in_another_language(trace));
        found.extend(clicks(round, trace));
        return found;
    }
    let tool = planning_tool(round);
    found.push(match trace.proposed {
        Some(true) if round.plans_project => Finding::pass(
            "plan",
            "proposed a project plan, and nothing changed before the Accept",
        ),
        Some(_) if round.plans_project => Finding::fail(
            "plan",
            "the project plan changed before the user accepted it",
        ),
        None if !round.plans_project && trace.planned => Finding::pass("plan", "submitted a plan"),
        _ => Finding::fail("plan", "no plan came"),
    });
    found.push(if trace.failed_plans == 0 {
        Finding::pass("plan_first_try", format!("{tool} took the first plan"))
    } else {
        // Repaired in the same turn, so the user sees only the good plan:
        // worth knowing, but no reason to fail the task.
        Finding::fail(
            "plan_first_try",
            format!("{tool} refused {} plan(s) first", trace.failed_plans),
        )
        .as_note()
    });
    found.extend(in_another_language(trace));
    // A plan of the project builds nothing, so there is nothing to verify.
    if round.plans_project {
        return found;
    }
    if let Some(alone) = &round.run {
        found.extend(alone_with_it(alone, trace));
    }
    found.push(match &trace.verdict {
        Some(v) if v.passed() => {
            let warned = v.checks.iter().filter(|c| c.status == Status::Warned);
            let warned = warned.filter_map(|c| c.detail.as_deref());
            let warned: String = warned.map(|why| format!(", and warned: {why}")).collect();
            Finding::pass(
                "verify",
                format!("Verify passed in round {}{warned}", trace.verify_rounds),
            )
        }
        Some(v) => Finding::fail(
            "verify",
            format!(
                "Verify left {} check(s) failed and {} not passed after {} round(s): {}",
                v.count(Status::Failed),
                v.checks.len() - v.count(Status::Passed),
                trace.verify_rounds,
                v.checks
                    .iter()
                    .filter(|c| c.status != Status::Passed)
                    .map(|c| format!("{} ({})", c.id, c.detail.clone().unwrap_or_default()))
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        ),
        None => Finding::fail("verify", "nothing was built to verify"),
    });
    if !trace.corrected.is_empty() {
        // The plan was wrong and the part may be right: the hidden checks
        // say so, not this.
        found.push(
            Finding::fail(
                "plan_checks",
                format!(
                    "corrected {} check(s) of its own plan, with the user's yes: {}",
                    trace.corrected.len(),
                    trace.corrected.join("; ")
                ),
            )
            .as_note(),
        );
    }
    if trace.looks > 0 {
        let what = if trace.taken_back {
            "what it changed then was taken back"
        } else if trace.repaired {
            "it changed the build, and Verify measured again"
        } else {
            "the build stayed as it was"
        };
        found.push(Finding::pass(
            "pictures",
            format!("looked at pictures {} time(s), {what}", trace.looks),
        ));
    }
    found.extend(clicks(round, trace));
    found
}

/// What the model offered to remember (F-212): the round's own message where
/// that holds for the whole project. An offer in any other round is a note:
/// it waits, and the user can leave it.
fn remembering(round: &Round, trace: &Trace) -> Option<Finding> {
    let offered = &trace.offered;
    if !round.keeps {
        return (!offered.is_empty()).then(|| {
            Finding::fail(
                "offer",
                format!("offered to remember what was not asked for: {offered:?}"),
            )
            .as_note()
        });
    }
    Some(match &trace.not_kept {
        _ if offered.is_empty() => Finding::fail(
            "offer",
            "the message holds for the whole project, and the model did not offer to remember it",
        ),
        Some(why) => Finding::fail("offer", format!("{offered:?} was not kept: {why}")),
        None => Finding::pass("offer", format!("offered to remember {offered:?}")),
    })
}

/// A note when the model answered in another language than the user's. The
/// part can be right all the same, and the user would still have to read
/// about it in a language they did not choose.
fn in_another_language(trace: &Trace) -> Option<Finding> {
    let strayed = trace.strayed.as_ref()?;
    Some(Finding::fail("language", strayed).as_note())
}

/// What came of the calls that wait for a click: the slicer the round asks
/// for (F-509), and any other one, which the played user declines.
fn clicks(round: &Round, trace: &Trace) -> Vec<Finding> {
    let mut found = Vec::new();
    if round.opens_slicer {
        found.push(if trace.opened {
            Finding::pass("slicer", "opened the finished part in the slicer")
        } else {
            Finding::fail(
                "slicer",
                "the slicer did not get the part as it was accepted",
            )
        });
    }
    if trace.declined > 0 {
        found.push(Finding::pass(
            "clicks",
            format!(
                "{} call(s) waited for a click and were declined",
                trace.declined
            ),
        ));
    }
    found
}

/// The calls of the conversation that failed or did not run.
fn failed_calls(chat: &ChatView) -> u64 {
    chat.messages
        .iter()
        .flat_map(|m| &m.calls)
        .filter(|c| c.state != "ok")
        .count() as u64
}

#[cfg(test)]
mod tests {
    use super::super::task::{Axis, SizeBounds};
    use super::*;
    use serde_json::json;

    #[test]
    fn a_reply_nobody_can_read_is_the_model_s_and_a_used_up_credit_is_not() {
        let refused = |status| GatewayError::Provider {
            status,
            message: "x".into(),
        };
        assert!(by_the_model(&refused(200)));
        assert!(by_the_model(&GatewayError::Protocol("x".into())));
        assert!(by_the_model(&GatewayError::BadCall {
            why: "x".into(),
            usage: acw_gateway::Usage::default(),
        }));
        assert!(![402, 429, 500, 529].map(refused).iter().any(by_the_model));
        // The window it runs with is the setup's, not the model's.
        assert!(!by_the_model(&GatewayError::TooLong {
            message: "x".into(),
            window: None,
        }));
    }

    /// The run of 2026-12-24: an English request, and German answers from
    /// the first approval on (ACW-209).
    #[test]
    fn answers_in_another_language_than_the_user_s_are_told() {
        let say = "Make the arm 30 mm long. Its hole stays 5 mm from the rear end.";
        let right = "The arm is 30 mm long, and its hole moved with it.";
        let german = "Beide Änderungen sind im Modell. Der Arm ist 30 mm lang, und das Loch ist \
                      mitgewandert.";
        let told =
            |wrote: &[&str], said: &[&str]| strayed(wrote.iter().copied(), said.iter().copied());
        assert_eq!(told(&[say], &[right, "", "Done.", right]), None);
        assert_eq!(
            told(&["ok", say], &[right, "", german, german]).unwrap(),
            "2 of 3 answers are not in English, which the user writes; the first: \
             \"Beide Änderungen sind im Modell. Der Arm ist 30 mm lang, und\""
        );
        assert_eq!(told(&[german, say], &[german]), None);
        assert!(told(&[german], &[right]).is_some());
        // A language the app cannot name, and a user whose words do not tell.
        let chinese = "零件已完成，所有检查都通过了。".repeat(6);
        let said = told(&[say], &[&chinese]).unwrap();
        assert!(said.contains("the first: "), "{said}");
        assert_eq!(told(&["60 x 40 mm"], &[german]), None);
    }

    #[test]
    fn answers_take_the_task_s_and_leave_the_rest_to_the_defaults() {
        assert_eq!(answers(&[], 2), [None, None]);
        let given = ["".to_string(), "20 mm".to_string(), "x".to_string()];
        assert_eq!(answers(&given, 2), [None, Some("20 mm".to_string())]);
    }

    #[test]
    fn an_edit_changes_the_summary_a_step_and_the_bounds_on_one_axis() {
        let plan = json!({
            "summary": "A plate",
            "steps": ["Sketch", "Extrude 5 mm"],
            "assertions": [
                { "id": "t", "kind": "size", "part": "p", "axis": "Z", "min_mm": 4.9, "max_mm": 5.1 },
                { "id": "w", "kind": "size", "part": "p", "axis": "X", "min_mm": 59.9, "max_mm": 60.1 },
                { "id": "c", "kind": "checks_pass", "part": "p" },
            ]
        });
        let edited = edit(
            &plan,
            &PlanEdit {
                summary: Some("A thicker plate".into()),
                add_step: Some("Make it 8 mm thick".into()),
                size: Some(SizeBounds {
                    axis: Axis::Z,
                    min_mm: 7.95,
                    max_mm: 8.05,
                }),
            },
        );
        assert_eq!(edited["summary"], "A thicker plate");
        assert_eq!(edited["steps"][2], "Make it 8 mm thick");
        assert_eq!(edited["assertions"][0]["min_mm"], 7.95);
        assert_eq!(edited["assertions"][0]["max_mm"], 8.05);
        assert_eq!(edited["assertions"][1], plan["assertions"][1]);
        assert_eq!(edited["assertions"][2], plan["assertions"][2]);
    }
}

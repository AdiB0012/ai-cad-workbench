//! A longer piece of work the assistant does alone (F-215, AD-27).
//!
//! The user approves one plan of several stages, with a limit on cost and
//! time for all of it. Then the turns of the stages follow one another
//! without a click:
//!
//! - Each stage is asked, planned, built and measured as any request is
//!   ([`Conversation::finish`]). Its plan needs no click of its own, since it
//!   is held to what the user approved: the stage's words, the run's limits,
//!   and Verify.
//! - All stages stay in the one staged workspace, so a later one is built on
//!   the earlier ones and measured against them. Each stage has its own part
//!   of the workspace's calls ([`Stage::calls`]), so the user can accept some
//!   and not others.
//! - A stage that asks a question only the user can answer waits with it, and
//!   so do the stages that need it. The others go on. An open question of the
//!   project plan ([`Asked`]) holds every stage whose parts wait for it, and
//!   one of them asks it.
//! - A stage that stops before its end, such as at a limit of its own, keeps
//!   what it built and waits for the user, who lets it go on, keeps it or
//!   rejects it. The stages that need it wait with it, and the others go on
//!   ([`StageState::Paused`]).
//! - A stage the model has no plan for is over. The stages that need it are
//!   left out.
//! - The run waits for the user when nothing is left to do, when they stop
//!   it, when it reaches a limit of its own, and when the provider fails.
//! - It waits for them too once the project is opened again after it closed
//!   in the middle of a run: with the stages that were built, and the one
//!   under way to start anew ([`crate::saved`]).
//!
//! What a stage said stays in the conversation for the user, marked as the
//! stage's own ([`StageOf`]). The requests of the other stages leave it out,
//! and so does the conversation afterwards: a long run makes no request
//! longer (F-307). The model reads what came of the run instead.

use std::collections::BTreeSet;
use std::ops::Range;

use acw_gateway::{ChatRequest, Role};
use serde::{Deserialize, Serialize};

use crate::correction;
use crate::saved::Origin;
use crate::{
    AgentError, Answer, Approval, Check, Conversation, Depth, Entry, Finished, Host, Limit, Limits,
    Mode, Phase, Plan, PlanInput, PlanState, Question, Reached, Selected, State, Status, Verdict,
    Waiting,
};

/// The smallest context window a run is offered in, in tokens. A stage is
/// planned with the whole plan before it, and a small window has no room for
/// the list of stages (F-307).
pub const RUN_WINDOW: u32 = 64_000;

/// The stage a message of the conversation belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageOf {
    /// The run, by the reply that proposed its plan.
    pub run: u64,
    /// Its place among the run's stages, from 0.
    pub stage: usize,
}

/// What the user allows a whole run, besides the tool calls, tokens and cost
/// one request may take (F-209).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunLimits {
    /// How long it may work alone from one click of the user to the next: the
    /// one clock of all its stages.
    pub minutes: u32,
    /// In US dollars. It holds only a model whose price is known.
    pub cost_usd: f64,
}

/// The most a run may take: a day, and a sum nobody types by accident.
pub const MAX_RUN_MINUTES: u32 = 24 * 60;
pub const MAX_RUN_COST_USD: f64 = 1_000.0;

impl RunLimits {
    /// What a run of `stages` stages starts with on its card: for each stage
    /// what one request may take.
    pub fn for_stages(limits: Limits, stages: usize) -> Self {
        let count = u32::try_from(stages).unwrap_or(u32::MAX);
        Self {
            minutes: limits.minutes.saturating_mul(count).min(MAX_RUN_MINUTES),
            cost_usd: (limits.cost_usd * f64::from(count)).min(MAX_RUN_COST_USD),
        }
    }

    /// Whether a run can go by them.
    pub fn is_valid(self) -> bool {
        (1..=MAX_RUN_MINUTES).contains(&self.minutes)
            && self.cost_usd > 0.0
            && self.cost_usd <= MAX_RUN_COST_USD
    }
}

/// Where a stage of a run stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageState {
    /// Its turn has not come yet.
    Waiting,
    /// It is planned or built now.
    Working,
    /// It asked the user something first.
    Asked,
    /// It stopped before its end, at a limit of its own or with the run. What
    /// it built stays, and it waits for the user to let it go on, or to keep
    /// that or not ([`Stage::failure`] says why it stopped).
    Paused,
    /// Built and measured: it waits for the user's word.
    Built,
    /// It could not be built: nothing of it was kept.
    Failed,
    /// A stage it needs is not there, or the user ended the run before it.
    LeftOut,
    Accepted,
    Rejected,
}

/// Why a stage could not be built, or not to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    /// It reached a limit one request has (F-209).
    Limit,
    /// The model's reply was cut off.
    CutOff,
    /// The model gave no plan for it.
    NoPlan,
    /// The run stopped in the middle of it: [`Run::pause`] said why.
    Stopped,
}

/// One stage of a run.
#[derive(Debug, Clone, PartialEq)]
pub struct Stage {
    /// The id the plan gives it.
    pub id: String,
    /// What it builds, in the plan's words for the user.
    pub builds: String,
    /// The parts it makes or changes, as the plan says.
    pub parts: Vec<String>,
    /// The earlier stages it builds on, by their places.
    pub needs: Vec<usize>,
    pub state: StageState,
    /// Its own plan's card, by the reply that proposed it.
    pub plan: Option<u64>,
    /// The calls of the staged workspace that are its own.
    pub calls: Range<usize>,
    /// Its own calls before those, when it went on after other stages had
    /// been built: in their order, none empty. The first are where it began.
    pub earlier: Vec<Range<usize>>,
    /// Every check of its plan held, or failed only where a correction of it
    /// holds and waits for the user (AD-18). Another stage builds on nothing
    /// less.
    pub sound: bool,
    /// What it asked, while it waits for answers (F-203).
    pub questions: Vec<Question>,
    /// What the user answered.
    pub answers: Vec<Answer>,
    /// Why it could not be built, or not to its end.
    pub failure: Option<Failure>,
    /// The user lets it go on, and it has not had its turn yet.
    pub(crate) goes_on: bool,
}

impl Stage {
    fn is_built(&self) -> bool {
        matches!(self.state, StageState::Built | StageState::Accepted)
    }

    /// Its calls of the staged workspace, in their order. One that went on
    /// after others were built has them in several pieces.
    pub fn pieces(&self) -> impl Iterator<Item = &Range<usize>> {
        let last = Some(&self.calls).filter(|calls| self.earlier.is_empty() || !calls.is_empty());
        self.earlier.iter().chain(last)
    }

    /// It changed something that is staged.
    pub(crate) fn has_work(&self) -> bool {
        self.pieces().any(|calls| !calls.is_empty())
    }
}

/// Why a run waits for the user before all of its stages had their turn, or
/// a build before it came to its end ([`Plan::pause`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pause {
    /// The user stopped it.
    Stopped,
    /// It reached one of its limits, or the provider's budget for the month.
    Limit(Reached),
    /// The provider failed: the last reply says how.
    Failed,
    /// The model's reply was cut off at its token limit. It stops a build
    /// alone: a run goes on without the stage.
    CutOff,
    /// The project closed while a stage worked.
    Closed,
}

/// Where a run stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    /// A stage is planned or built.
    Working,
    /// It waits for the user: for answers, to go on, or for their word on
    /// what it built.
    Waiting,
    /// The user decided on each stage.
    Decided,
    /// The project closed before they did: nothing of it was kept.
    Lost,
    /// As `Lost`, for now: the project's files are other ones than its stages
    /// were built on. It comes back when the project is opened with the files
    /// as they were, unless the conversation goes on before.
    Outdated,
}

/// A run: the stages of one approved plan and what came of them.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// Its plan's card, by the reply that proposed it.
    pub plan: u64,
    pub stages: Vec<Stage>,
    /// The questions of the project plan that its stages wait for, or waited
    /// for.
    pub asked: Vec<Asked>,
    /// What the user approved.
    pub approved: RunLimits,
    /// What it may take by now: the user let it go on after a limit.
    pub limits: RunLimits,
    /// What its replies used.
    pub tokens: u64,
    /// `None` while no reply of it had a known price.
    pub cost_usd: Option<f64>,
    pub state: RunState,
    pub pause: Option<Pause>,
    /// How the checks of the whole plan stood once nothing was left to do, no
    /// answer to wait for either.
    pub verdict: Option<Verdict>,
}

impl Run {
    fn new(plan: u64, input: &PlanInput, limits: RunLimits, asked: &[Asked]) -> Self {
        let ids: Vec<&str> = input.staged().map(|stage| stage.id.as_str()).collect();
        let place = |id: &str| ids.iter().position(|other| *other == id);
        let stages = input
            .staged()
            .map(|stage| Stage {
                id: stage.id.as_str().to_string(),
                builds: stage.builds.as_str().to_string(),
                parts: stage.makes().map(str::to_string).collect(),
                needs: stage.builds_on().filter_map(place).collect(),
                state: StageState::Waiting,
                plan: None,
                calls: 0..0,
                earlier: Vec::new(),
                sound: false,
                questions: Vec::new(),
                answers: Vec::new(),
                failure: None,
                goes_on: false,
            })
            .collect();
        let mut stages: Vec<Stage> = stages;
        // What the user has answered before the run is not asked again.
        for open in asked {
            for &n in &open.stages {
                stages[n].answers.extend(open.answer.clone());
            }
        }
        let mut run = Self {
            plan,
            stages,
            asked: asked.to_vec(),
            approved: limits,
            limits,
            tokens: 0,
            cost_usd: None,
            state: RunState::Working,
            pause: None,
            verdict: None,
        };
        run.ask();
        run
    }

    /// Has a stage ask each open question of the project plan: the first one
    /// that waits for it. When that one is left out, the next one asks.
    fn ask(&mut self) {
        for open in self.asked.iter().filter(|open| open.answer.is_none()) {
            let asks = |stage: &Stage| {
                stage.state == StageState::Asked && stage.questions.contains(&open.question)
            };
            if self.stages.iter().any(asks) {
                continue;
            }
            let to_come =
                |stage: &Stage| matches!(stage.state, StageState::Waiting | StageState::Asked);
            let first = open.stages.iter().find(|&&n| to_come(&self.stages[n]));
            if let Some(&n) = first {
                self.stages[n].state = StageState::Asked;
                self.stages[n].questions.push(open.question.clone());
            }
        }
    }

    /// The stage `n` waits for an answer to a question of the project plan
    /// that another stage asks.
    fn is_held(&self, n: usize) -> bool {
        let mut open = self.asked.iter().filter(|open| open.answer.is_none());
        open.any(|open| open.stages.contains(&n))
    }

    /// The user answered the question `id` of the project plan for the stage
    /// `n`: the others that waited for it are built with the same answer.
    fn answer_planned(&mut self, id: &str, n: usize, answer: &Answer) {
        let Some(open) = self.asked.iter_mut().find(|open| open.id() == Some(id)) else {
            return;
        };
        open.answer = Some(answer.clone());
        for &other in open.stages.iter().filter(|&&other| other != n) {
            self.stages[other].answers.push(answer.clone());
        }
    }

    /// The questions of the project plan the stage `n` was built with an
    /// answer to: their ids there, and the answers.
    pub fn planned_answers(&self, n: usize) -> impl Iterator<Item = (&str, &Answer)> {
        let its = self.asked.iter().filter(move |a| a.stages.contains(&n));
        its.filter_map(|asked| Some((asked.id()?, asked.answer.as_ref()?)))
    }

    /// The stage that can start now, by its place. One that goes on comes
    /// first, while it is the last that was built.
    fn next(&self) -> Option<usize> {
        let goes_on = |stage: &Stage| stage.state == StageState::Paused && stage.goes_on;
        self.stages.iter().position(goes_on).or_else(|| {
            let mut stages = self.stages.iter().enumerate();
            let next = stages.find(|(n, stage)| {
                stage.state == StageState::Waiting
                    && !self.is_held(*n)
                    && stage.needs.iter().all(|&at| {
                        self.stages
                            .get(at)
                            .is_some_and(|need| need.is_built() && need.sound)
                    })
            });
            next.map(|(n, _)| n)
        })
    }

    /// The stages that stopped before their end and wait for the user.
    fn paused(&self) -> impl Iterator<Item = &Stage> {
        let stages = self.stages.iter();
        stages.filter(|stage| stage.state == StageState::Paused)
    }

    /// Leaves out each stage that waits for one that will not be there. A
    /// stage needs earlier ones alone, so one pass finds them all. What such a
    /// stage asked of the project plan, another one asks then.
    fn leave_out(&mut self) {
        for n in 0..self.stages.len() {
            let gone = |at: &usize| {
                self.stages.get(*at).is_none_or(|need| match need.state {
                    StageState::Failed | StageState::LeftOut | StageState::Rejected => true,
                    StageState::Built | StageState::Accepted => !need.sound,
                    StageState::Waiting
                    | StageState::Working
                    | StageState::Asked
                    | StageState::Paused => false,
                })
            };
            let waits = matches!(
                self.stages[n].state,
                StageState::Waiting | StageState::Asked
            );
            if waits && self.stages[n].needs.iter().any(gone) {
                self.stages[n].state = StageState::LeftOut;
            }
        }
        self.ask();
    }

    /// Whether "Go on" has a stage to start.
    pub fn can_go_on(&self) -> bool {
        let starts = self.next().is_some() || self.paused().next().is_some();
        self.state == RunState::Waiting && starts
    }

    /// The stages the user can accept, by their places: those that are built,
    /// and those that stopped with something built.
    pub fn built(&self) -> impl Iterator<Item = usize> {
        let stages = self.stages.iter().enumerate();
        stages.filter_map(|(n, stage)| {
            let paused = stage.state == StageState::Paused && stage.has_work();
            (stage.state == StageState::Built || paused).then_some(n)
        })
    }

    /// The calls of these stages in the order they were made, each with the
    /// place of its stage. One that waited for an answer comes after later
    /// stages that did not, and one that went on after others were built is
    /// there more than once.
    pub fn pieces_in_order(&self) -> Vec<(usize, Range<usize>)> {
        let of = |n: usize| self.stages[n].pieces().map(move |calls| (n, calls.clone()));
        let mut pieces: Vec<_> = self.built().flat_map(of).collect();
        pieces.sort_by_key(|(_, calls)| (calls.start, calls.end));
        pieces
    }

    /// Whether it has used what the user allows it.
    fn is_over_cost(&self) -> bool {
        self.cost_usd
            .is_some_and(|cost| cost >= self.limits.cost_usd)
    }

    /// Holds what the user is asked to let it take to what this user allows,
    /// `own`: a file from elsewhere says what somebody else approved (NF-12).
    fn hold_to(&mut self, own: RunLimits) {
        let used = self.cost_usd.unwrap_or(0.0);
        self.approved.minutes = self.approved.minutes.min(own.minutes);
        self.approved.cost_usd = self.approved.cost_usd.min(own.cost_usd);
        self.limits.minutes = self.limits.minutes.min(self.approved.minutes);
        self.limits.cost_usd = self.limits.cost_usd.min(used + self.approved.cost_usd);
    }

    /// What the model reads of the run in place of its replies: what each
    /// stage came to (F-307).
    fn report(&self) -> String {
        let mut text = String::from(
            "The app had you build your plan alone, one stage after the other. What came of it:",
        );
        for (n, stage) in self.stages.iter().enumerate() {
            let came = match stage.state {
                StageState::Accepted if stage.failure.is_some() => {
                    "begun, and the user kept what was built of it: that is in the model, and the \
                     rest is not built"
                }
                StageState::Accepted => "built, and the user accepted it: it is in the model",
                StageState::Rejected => "built, and the user rejected it: it is not in the model",
                StageState::Failed => "could not be built",
                StageState::Asked => "not built: it had questions for the user",
                StageState::Built if matches!(self.state, RunState::Lost | RunState::Outdated) => {
                    "built, but the project was closed before the user accepted it: it is not in \
                     the model"
                }
                StageState::Built => "built: the user has not decided on it",
                StageState::Waiting
                | StageState::Working
                | StageState::Paused
                | StageState::LeftOut => "not built",
            };
            text.push_str(&format!("\n{}. {} {came}.", n + 1, stage.id));
        }
        text
    }
}

/// A question of the project plan that keeps stages from their start (F-901):
/// the app knows of it before the run does. The user answers it once, for all
/// of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// The stages that make what it holds up, by their places.
    pub stages: Vec<usize>,
    /// With its id in the project plan.
    pub question: Question,
    pub answer: Option<Answer>,
}

impl Asked {
    fn id(&self) -> Option<&str> {
        self.question.planned.as_deref()
    }
}

/// The user's approval of the plan `input` as a run, as the model reads it:
/// in the run's own requests, and with what came of it afterwards.
pub(crate) fn approval_text(edited: bool, input: Option<&PlanInput>, run: &Run) -> String {
    let mut text = match (edited, input) {
        (true, Some(input)) => format!(
            "The user edited your plan and approved it. This version holds:\n{}\n",
            serde_json::to_string(input).unwrap_or_default()
        ),
        _ => "The user approved your plan as it is. ".to_string(),
    };
    match run.state {
        RunState::Working | RunState::Waiting => text.push_str(
            "They let you build it alone: the app starts one stage after the other, each with a \
             note. They review all stages together at the end.",
        ),
        RunState::Decided | RunState::Lost | RunState::Outdated => text.push_str(&run.report()),
    }
    text
}

/// What the app asks for when the user wants a plan without stages built
/// alone (F-215).
pub(crate) const ASK_FOR_STAGES: &str = "The user wants you to build this plan alone, one stage \
after the other, and to review it at the end. Submit the plan again with its stages. Change \
nothing else about it.";

/// The note on a request of a user who picked Agent.
pub(crate) const AS_AGENT: &str = "The user wants you to do this alone, and to review it at the \
end: give the plan stages.";

impl Conversation {
    /// How the user wants the plans of the next turns built (F-215).
    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Whether the model of the next turn can do a run: it calls tools, and
    /// its context window is large enough. A program from outside brings
    /// plans of its own (F-310).
    pub fn can_run(&self) -> bool {
        self.abilities.tools
            && self.program.is_none()
            && self
                .abilities
                .context_tokens
                .is_none_or(|tokens| tokens >= RUN_WINDOW)
    }

    /// Whether the turn under way offers the plan a list of stages.
    pub(crate) fn offers_stages(&self) -> bool {
        self.stage.is_none()
            && self.turn_mode != Mode::Assistant
            && self.turn_program.is_none()
            && self
                .turn_abilities
                .context_tokens
                .is_none_or(|tokens| tokens >= RUN_WINDOW)
    }

    /// The runs of the conversation, in their order.
    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    /// The run that works or waits for the user.
    pub fn run(&self) -> Option<&Run> {
        self.runs
            .last()
            .filter(|run| matches!(run.state, RunState::Working | RunState::Waiting))
    }

    /// The run that waits for the user, once no stage works.
    pub fn run_waiting(&self) -> Option<&Run> {
        self.run().filter(|_| self.waiting() == Some(Waiting::Run))
    }

    /// The stage that works.
    pub fn stage(&self) -> Option<StageOf> {
        self.stage
    }

    pub(crate) fn run_mut(&mut self) -> Option<&mut Run> {
        let plan = self.run()?.plan;
        self.run_changed(plan);
        self.runs.last_mut()
    }

    fn stage_mut(&mut self, n: usize) -> Option<&mut Stage> {
        self.run_mut()?.stages.get_mut(n)
    }

    /// The model reads the entry at `at` in this turn. Outside a run, that
    /// is all but what the stages of runs said. In a stage, it is the request
    /// the plan came from with the plan, and the stage's own messages since
    /// it started last.
    pub(crate) fn in_view(&self, at: usize) -> bool {
        match (self.entries[at].stage, self.stage) {
            (None, _) => true,
            (Some(_), None) => false,
            // Other stages may have been built before it went on.
            (Some(of), Some(now)) => of == now && at >= self.stage_from,
        }
    }

    /// Approves the plan card of the reply `plan` as a run within `limits`
    /// (F-215), and starts its first stage. `asked`: the questions of the
    /// project plan that keep a stage waiting from the start. `None` when no
    /// stage can start before the user answers.
    pub fn approve_run(
        &mut self,
        plan: u64,
        edited: Option<PlanInput>,
        limits: RunLimits,
        asked: &[Asked],
        selection: Vec<Selected>,
        host: &mut impl Host,
    ) -> Result<Option<(u64, ChatRequest)>, AgentError> {
        if self.turn.is_some() {
            return Err(AgentError::TurnRunning);
        }
        if self.waiting() != Some(Waiting::Approval) {
            return Err(AgentError::NoPlan);
        }
        if !self.can_run() || !limits.is_valid() {
            return Err(AgentError::NoRun);
        }
        let Some(card) = self
            .plans
            .last_mut()
            .filter(|p| p.reply == plan && p.state == PlanState::Proposed)
        else {
            return Err(AgentError::NoPlan);
        };
        let edited = edited
            .or_else(|| card.approved.clone())
            .filter(|e| *e != card.proposed);
        let input = edited.clone().unwrap_or_else(|| card.proposed.clone());
        if input.staged().count() < 2 {
            return Err(AgentError::NoStages);
        }
        let run = Run::new(plan, &input, limits, asked);
        card.state = PlanState::Running;
        card.approved = Some(input);
        self.plan_changed(plan);
        let mut entry = Entry::new(self.take_id(), Role::User);
        entry.approval = Some(Approval {
            plan,
            edited: edited.is_some(),
        });
        entry.selection = selection;
        self.entry_changed(entry.id);
        self.entries.push(entry);
        self.waiting = None;
        self.runs.push(run);
        self.run_changed(plan);
        Ok(self.next_stage(true, host))
    }

    /// Asks the model for the plan of the reply `plan` once more, with
    /// stages: the user wants it built alone, and it has none (F-215).
    pub fn ask_for_stages(&mut self, plan: u64) -> Result<(u64, ChatRequest), AgentError> {
        if self.turn.is_some() {
            return Err(AgentError::TurnRunning);
        }
        let waits = self.waiting() == Some(Waiting::Approval)
            && self.plans.last().is_some_and(|p| p.reply == plan);
        if !waits {
            return Err(AgentError::NoPlan);
        }
        if !self.can_run() {
            return Err(AgentError::NoRun);
        }
        let before = self.clone();
        let mut entry = Entry::new(self.take_id(), Role::User);
        entry.asks_stages = true;
        self.mode = Mode::Agent;
        let started = self.start_or_restore(entry, Phase::Plan, before.clone());
        self.mode = before.mode;
        started
    }

    /// The user answers what the stage `n` asked, one answer each in their
    /// order; one left out or blank takes the question's default (F-203). The
    /// stage gets its turn: at once when the run waits for nothing else, and
    /// otherwise after the stage under way. A run that was stopped or is at a
    /// limit starts again with [`Conversation::go_on`] alone.
    pub fn answer_stage(
        &mut self,
        n: usize,
        answers: &[Option<String>],
        host: &mut impl Host,
    ) -> Result<Option<(u64, ChatRequest)>, AgentError> {
        let resumes = self.run_waiting().is_some_and(|run| run.pause.is_none());
        let stage = self
            .stage_mut(n)
            .filter(|stage| stage.state == StageState::Asked)
            .ok_or(AgentError::NoQuestions)?;
        if answers.len() != stage.questions.len() {
            return Err(AgentError::AnswersMismatch {
                questions: stage.questions.len(),
                answers: answers.len(),
            });
        }
        let questions = std::mem::take(&mut stage.questions);
        let planned: Vec<_> = questions.iter().map(|q| q.planned.clone()).collect();
        let given = crate::answered(questions, answers);
        stage.answers.extend(given.iter().cloned());
        stage.state = StageState::Waiting;
        if let Some(run) = self.run_mut() {
            for (id, answer) in planned.iter().zip(&given) {
                if let Some(id) = id {
                    run.answer_planned(id, n, answer);
                }
            }
        }
        if !resumes {
            return Ok(None);
        }
        Ok(self.resume(host))
    }

    /// The user lets a run that waits go on: with the stages that stopped
    /// before their end, or the next one. It has the approved minutes anew,
    /// and once the approved sum is used up, that sum once more. `None` when
    /// it waits again at once.
    pub fn go_on(
        &mut self,
        host: &mut impl Host,
    ) -> Result<Option<(u64, ChatRequest)>, AgentError> {
        if self.turn.is_some() {
            return Err(AgentError::TurnRunning);
        }
        if !self.run_waiting().is_some_and(Run::can_go_on) {
            return Err(AgentError::NoRun);
        }
        if let Some(run) = self.run_mut()
            && run.is_over_cost()
        {
            // The last reply may have cost more than was left.
            let used = run.cost_usd.unwrap_or(0.0);
            run.limits.cost_usd = used + run.approved.cost_usd;
        }
        if let Some(run) = self.run_mut() {
            for stage in &mut run.stages {
                stage.goes_on = stage.state == StageState::Paused;
            }
        }
        Ok(self.resume(host))
    }

    fn resume(&mut self, host: &mut impl Host) -> Option<(u64, ChatRequest)> {
        let elsewhere = self.origin != Origin::Own;
        let limits = self.limits;
        let run = self.run_mut()?;
        if elsewhere {
            run.hold_to(RunLimits::for_stages(limits, run.stages.len()));
        }
        run.pause = None;
        run.state = RunState::Working;
        run.verdict = None;
        self.waiting = None;
        self.next_stage(true, host)
    }

    /// The user accepted the stages at the places `accepted` of the run that
    /// waits, and rejected the others it built; the app has committed them
    /// (F-205).
    pub fn decide_run(&mut self, accepted: &[usize]) -> Result<(), AgentError> {
        if self.run_waiting().is_none() {
            return Err(AgentError::NoReview);
        }
        let Some(run) = self.run_mut() else {
            return Err(AgentError::NoReview);
        };
        let mut cards = Vec::new();
        for (n, stage) in run.stages.iter_mut().enumerate() {
            let built = match stage.state {
                StageState::Built => true,
                StageState::Paused => stage.has_work(),
                _ => false,
            };
            let (state, card) = match stage.state {
                _ if built && accepted.contains(&n) => (StageState::Accepted, PlanState::Accepted),
                _ if built => (StageState::Rejected, PlanState::Rejected),
                StageState::Paused => {
                    stage.state = StageState::Failed;
                    continue;
                }
                StageState::Waiting | StageState::Asked => {
                    stage.state = StageState::LeftOut;
                    continue;
                }
                _ => continue,
            };
            stage.state = state;
            cards.extend(stage.plan.map(|plan| (plan, card)));
        }
        run.state = RunState::Decided;
        let whole = if accepted.is_empty() {
            PlanState::Rejected
        } else {
            PlanState::Accepted
        };
        cards.push((run.plan, whole));
        for (reply, state) in cards {
            let card = self.plans.iter_mut().find(|p| p.reply == reply);
            if let Some(card) = card
                && matches!(card.state, PlanState::Review | PlanState::Running)
            {
                // No stage is to come that could use a size any more. What a
                // build that stopped had not come to stays open.
                if card.pause.is_none() {
                    let checks = card.verdict.iter_mut().flat_map(|v| &mut v.checks);
                    checks
                        .filter(|c| c.status == Status::Pending)
                        .for_each(Check::left_unused);
                }
                card.state = state;
                self.plan_changed(reply);
            }
        }
        self.waiting = None;
        self.stage = None;
        self.unsaved.any = true;
        Ok(())
    }

    /// Starts the next stage that can start. Without one, the run waits for
    /// the user, with the checks of the whole plan measured once. So it does
    /// at the limit of what it may cost, or of the month's budget. `clicked`:
    /// the user's click starts it, so it takes the model, the price and the
    /// budget that hold now; a stage that follows another keeps them.
    fn next_stage(&mut self, clicked: bool, host: &mut impl Host) -> Option<(u64, ChatRequest)> {
        let mut clicked = clicked;
        loop {
            self.run_mut()?.leave_out();
            let Some(n) = self.run().and_then(Run::next) else {
                self.end_run(None, host);
                return None;
            };
            if let Some(pause) = self.over_run(clicked) {
                self.end_run(Some(pause), host);
                return None;
            }
            self.take_summary(host);
            if self.stage_mut(n)?.has_work() {
                if let Some(started) = self.stage_goes_on(n, clicked, host) {
                    return Some(started);
                }
                continue;
            }
            let from = host.mark();
            let run = self.run()?;
            let of = StageOf {
                run: run.plan,
                stage: n,
            };
            let answers = run.stages[n].answers.clone();
            // One round of questions is for a stage's own ones (F-203). What
            // the project plan asked took none of it.
            let phase = if answers.len() > run.planned_answers(n).count() {
                Phase::Plan
            } else {
                Phase::Clarify
            };
            let mut entry = Entry::new(self.next_id, Role::User);
            entry.text = brief(run, n, &self.sizes_waiting());
            if let Some(why) = self.stopped_at(of).map(|at| self.why_stopped(at)) {
                entry.text.push_str(&format!(
                    "\nYou tried this stage before, and nothing was built. {why}"
                ));
            }
            entry.answers = answers;
            entry.stage = Some(of);
            self.next_id += 1;
            let stage = self.stage_mut(n)?;
            stage.state = StageState::Working;
            stage.calls = from..from;
            stage.plan = None;
            stage.failure = None;
            stage.goes_on = false;
            self.stage = Some(of);
            self.stage_from = self.entries.len();
            self.turn_base = from;
            if clicked {
                self.chain = entry.id;
            }
            if let Some(started) = self.start_turn_of(entry, phase, clicked) {
                self.left = None;
                return Some(started);
            }
            // F-307: not even the note on the stage fits the window.
            clicked = false;
            let stage = self.stage_mut(n)?;
            stage.state = StageState::Failed;
            stage.failure = Some(Failure::Limit);
        }
    }

    /// The last reply of the stage `of`, when it stopped there before its end
    /// and the user lets it start anew.
    fn stopped_at(&self, of: StageOf) -> Option<usize> {
        let stage = self.run()?.stages.get(of.stage)?;
        stage.failure.filter(|_| stage.goes_on)?;
        let last = |e: &Entry| e.stage == Some(of) && e.role == Role::Assistant;
        self.entries.iter().rposition(last)
    }

    /// Lets the build of the stage `n` go on that stopped before its end
    /// (F-209), as [`Conversation::go_on_build`] does for a build alone. Its
    /// calls follow on those it made, or are another piece of its own where
    /// other stages were built since. `None` when its request does not fit the
    /// model's window: then it waits as before, and its card says so.
    fn stage_goes_on(
        &mut self,
        n: usize,
        clicked: bool,
        host: &mut impl Host,
    ) -> Option<(u64, ChatRequest)> {
        let mark = host.mark();
        let run = self.run()?.plan;
        let of = StageOf { run, stage: n };
        let stage = self.stage_mut(n)?;
        stage.goes_on = false;
        let plan = stage.plan?;
        let before = self.clone();
        let stage = self.stage_mut(n)?;
        stage.state = StageState::Working;
        stage.failure = None;
        if stage.calls.end != mark {
            if !stage.calls.is_empty() {
                stage.earlier.push(stage.calls.clone());
            }
            stage.calls = mark..mark;
        }
        self.turn_base = stage.calls.start;
        let mut entry = self.going_on(plan);
        entry.stage = Some(of);
        // The note that started the stage, and what it said since.
        let starts = |e: &Entry| {
            e.stage == Some(of)
                && e.role == Role::User
                && e.approval.is_none()
                && e.goes_on.is_none()
        };
        let starts = self.entries.iter().rposition(starts);
        self.stage = Some(of);
        self.stage_from = starts.unwrap_or(self.entries.len());
        if clicked {
            self.chain = entry.id;
        }
        if let Some(started) = self.start_turn_of(entry, Phase::Act, clicked) {
            self.left = None;
            return Some(started);
        }
        let reached = self.reached(Limit::Window);
        *self = before;
        if let Some(card) = self.plans.iter_mut().find(|p| p.reply == plan) {
            card.pause = Some(Pause::Limit(reached));
            self.plan_changed(plan);
        }
        None
    }

    /// The calls the stage under way made before others were built, when it
    /// went on after them. None for a build alone.
    pub(crate) fn earlier_pieces(&self) -> &[Range<usize>] {
        let stage = self.stage.and_then(|of| self.run()?.stages.get(of.stage));
        stage.map_or(&[], |stage| &stage.earlier)
    }

    /// The turn of a stage ended with the reply `id`, or waits: what the
    /// run does next. A call that waits for a click keeps the stage where it
    /// is (F-209).
    pub(crate) fn after_stage(
        &mut self,
        id: u64,
        finished: Finished,
        host: &mut impl Host,
    ) -> Finished {
        if finished != Finished::Idle || self.turn.is_some() {
            return finished;
        }
        let Some(StageOf { stage: n, .. }) = self.stage else {
            return finished;
        };
        let waiting = self.waiting.take();
        let next = match waiting {
            Some(Waiting::Confirmation) => {
                self.waiting = waiting;
                return finished;
            }
            Some(Waiting::Approval) => self.build_stage(n, id, host),
            Some(Waiting::Answers) => {
                let questions = self
                    .asked_before(self.entries.len())
                    .map_or(Vec::new(), |asked| asked.items);
                if let Some(stage) = self.stage_mut(n) {
                    stage.state = StageState::Asked;
                    stage.questions = questions;
                }
                self.next_stage(false, host)
            }
            _ => {
                let pause = self.stage_ended(n, id, host);
                match pause {
                    Some(pause) => {
                        self.end_run(Some(pause), host);
                        None
                    }
                    None => self.next_stage(false, host),
                }
            }
        };
        match next {
            Some((id, request)) => Finished::Next { id, request },
            None => Finished::Idle,
        }
    }

    /// Builds the plan the stage `n` submitted with the reply `id`: the user
    /// approved the whole. At a limit of the run, the stage starts anew once
    /// it goes on. One whose plan leaves no room to build it is over, and the
    /// run goes on without it (F-307).
    fn build_stage(
        &mut self,
        n: usize,
        id: u64,
        host: &mut impl Host,
    ) -> Option<(u64, ChatRequest)> {
        if let Some(pause) = self.over_run(false) {
            self.card_ends(id, PlanState::SetAside);
            self.stage_mut(n)?.state = StageState::Waiting;
            self.end_run(Some(pause), host);
            return None;
        }
        if let Some(started) = self.start_build(n, id) {
            return Some(started);
        }
        self.card_ends(id, PlanState::Stopped);
        let stage = self.stage_mut(n)?;
        stage.state = StageState::Failed;
        stage.failure = Some(Failure::Limit);
        self.next_stage(false, host)
    }

    /// The card of a stage's plan, from the reply `id`, stands as `state`:
    /// nothing was built from it.
    fn card_ends(&mut self, id: u64, state: PlanState) {
        if let Some(card) = self.plans.iter_mut().find(|p| p.reply == id) {
            card.state = state;
            self.plan_changed(id);
        }
    }

    fn start_build(&mut self, n: usize, id: u64) -> Option<(u64, ChatRequest)> {
        let card = self.plans.last_mut().filter(|p| p.reply == id)?;
        card.state = PlanState::Building;
        card.approved = Some(card.proposed.clone());
        self.plan_changed(id);
        self.stage_mut(n)?.plan = Some(id);
        let mut entry = Entry::new(self.take_id(), Role::User);
        entry.approval = Some(Approval {
            plan: id,
            edited: false,
        });
        entry.stage = self.stage;
        self.start_turn_of(entry, Phase::Act, false)
    }

    /// The stage `n` ended with the reply `id`: built, or stopped before its
    /// end. Answers why the run stops there, if it does.
    fn stage_ended(&mut self, n: usize, id: u64, host: &mut impl Host) -> Option<Pause> {
        let entry = self.entries.iter().find(|e| e.id == id);
        let (state, limit) = entry.map_or((State::Done, None), |e| (e.state, e.limit));
        let pause = match (state, limit) {
            (State::Stopped, _) => Some(Pause::Stopped),
            (State::Failed, _) => Some(Pause::Failed),
            (State::Limit, Some(reached))
                if matches!(reached.limit, Limit::RunCost | Limit::Time | Limit::Budget) =>
            {
                Some(Pause::Limit(reached))
            }
            _ => None,
        };
        let plan = self.stage_mut(n)?.plan;
        let card = plan.and_then(|plan| self.plans.iter().find(|p| p.reply == plan));
        let ended = card.filter(|c| matches!(c.state, PlanState::Review | PlanState::Unchanged));
        let kept = ended.is_some();
        let built = ended.filter(|card| card.pause.is_none());
        if let Some(card) = built {
            let sound = is_sound(card);
            let checks = card.verdict.iter().flat_map(|verdict| &verdict.checks);
            let used: Vec<Check> = checks.filter(|c| c.size().is_some()).cloned().collect();
            let end = host.mark();
            let stage = self.stage_mut(n)?;
            stage.state = StageState::Built;
            stage.sound = sound;
            stage.calls.end = end.max(stage.calls.start);
            self.settle_sizes(&used);
            return pause;
        }
        let stopped = match (pause, state) {
            (Some(_), _) => Some(Failure::Stopped),
            (None, State::Limit) => Some(Failure::Limit),
            (None, State::CutOff) => Some(Failure::CutOff),
            (None, _) => None,
        };
        let end = host.mark();
        let from = self.stage_mut(n)?.calls.start;
        if !kept && end != from {
            // It changed nothing in the end: no stage has these calls.
            host.back_to(&self.context(), from);
        }
        let stage = self.stage_mut(n)?;
        stage.sound = false;
        stage.calls.end = if kept { end.max(from) } else { from };
        (stage.state, stage.failure) = match stopped {
            // With nothing built it starts anew once the run goes on.
            Some(Failure::Stopped) if !kept => (StageState::Waiting, None),
            // The stages that need it wait with it for the user.
            Some(why) => (StageState::Paused, Some(why)),
            None => (StageState::Failed, Some(Failure::NoPlan)),
        };
        pause
    }

    /// How the build that ended is measured: in a stage with others still to
    /// come, a key size may wait for one that uses it.
    pub(crate) fn depth(&self) -> Depth {
        let to_come = |run: &Run| {
            let mut stages = run.stages.iter();
            stages.any(|s| {
                let waits = matches!(s.state, StageState::Waiting | StageState::Asked);
                waits || s.state == StageState::Paused
            })
        };
        match self.stage.and(self.run()) {
            Some(run) if to_come(run) => Depth::Stage,
            _ => Depth::Full,
        }
    }

    /// The cards of the stages that are built, in the plan's order. One that
    /// stopped before its end is measured anew when it goes on.
    fn built_cards(&self) -> Vec<u64> {
        let Some(run) = self.run() else {
            return Vec::new();
        };
        let built = run.stages.iter().filter(|s| s.state == StageState::Built);
        built.filter_map(|stage| stage.plan).collect()
    }

    /// The key sizes the built stages set and nothing uses yet, by name.
    fn sizes_waiting(&self) -> Vec<String> {
        let built = self.built_cards();
        let cards = self.plans.iter().filter(|p| built.contains(&p.reply));
        let checks = cards.filter_map(|p| p.verdict.as_ref());
        let names: BTreeSet<&str> = checks
            .flat_map(|verdict| &verdict.checks)
            .filter(|c| c.status == Status::Pending)
            .filter_map(Check::size)
            .collect();
        names.into_iter().map(str::to_string).collect()
    }

    /// Adds to the verdict on a stage the key sizes that an earlier one set
    /// and this one is the first to use: whether they can be changed is
    /// settled by what it built, so it is the one to mend it.
    pub(crate) fn measure_sizes(&self, verdict: &mut Verdict, host: &mut impl Host) {
        if self.stage.is_none() {
            return;
        }
        let own: BTreeSet<&str> = verdict.checks.iter().filter_map(Check::size).collect();
        let mut names = self.sizes_waiting();
        names.retain(|name| !own.contains(name.as_str()));
        if names.is_empty() {
            return;
        }
        let used = host.sizes(&names, Depth::Stage).into_iter();
        verdict
            .checks
            .extend(used.filter(|c| matches!(c.status, Status::Passed | Status::Failed)));
    }

    /// Puts what was measured of the key sizes that waited on the cards of
    /// the stages that set them, so that none of them waits any more. A size
    /// that cannot be changed is a warning there: the stage that is the first
    /// to use it was measured with it, and has the failure on its own card.
    fn settle_sizes(&mut self, measured: &[Check]) {
        for reply in self.built_cards() {
            let Some(card) = self.plans.iter_mut().find(|p| p.reply == reply) else {
                continue;
            };
            let checks = card.verdict.iter_mut().flat_map(|v| &mut v.checks);
            let mut settled = false;
            for check in checks.filter(|c| c.status == Status::Pending) {
                let new = measured.iter().find(|new| new.id == check.id);
                if let Some(new) = new.filter(|new| new.status != Status::Pending) {
                    *check = new.clone();
                    if check.status == Status::Failed {
                        check.status = Status::Warned;
                    }
                    settled = true;
                }
            }
            if settled {
                self.plan_changed(reply);
            }
        }
    }

    /// The run waits for the user, for `pause` or since nothing is left to
    /// do.
    fn end_run(&mut self, pause: Option<Pause>, host: &mut impl Host) {
        self.stage = None;
        let Some(run) = self.run_mut() else {
            return;
        };
        run.leave_out();
        run.state = RunState::Waiting;
        run.pause = pause;
        let (plan, built) = (run.plan, run.built().next().is_some());
        // A plan with a piece still to come would fail for that alone.
        let to_come = |s: &Stage| matches!(s.state, StageState::Asked | StageState::Paused);
        let to_come = run.stages.iter().any(to_come);
        self.waiting = Some(Waiting::Run);
        if pause.is_some() || to_come || !built || host.stopped().is_some() {
            return;
        }
        let waiting = self.sizes_waiting();
        if !waiting.is_empty() {
            let left = host.sizes(&waiting, Depth::Full);
            self.settle_sizes(&left);
        }
        let card = self.plans.iter().find(|p| p.reply == plan);
        if let Some(input) = card.map(|card| card.current().clone()) {
            let verdict = host.verify(&input, Depth::Full, None);
            if let Some(run) = self.run_mut() {
                run.verdict = Some(verdict);
            }
        }
    }

    /// Adds a reply's tokens and cost to the run it belongs to (F-305).
    pub(crate) fn spend_in_run(&mut self, tokens: u64, cost: Option<f64>) {
        if self.stage.is_none() {
            return;
        }
        if let Some(run) = self.run_mut() {
            run.tokens = run.tokens.saturating_add(tokens);
            if let Some(cost) = cost {
                *run.cost_usd.get_or_insert(0.0) += cost;
            }
        }
    }

    /// The run has cost what the user allows it.
    pub(crate) fn run_over_cost(&self) -> bool {
        self.run().is_some_and(Run::is_over_cost)
    }

    /// What keeps the run from its next request: its own sum, or the month's
    /// budget (F-305). The limits of a stage end that stage alone. `clicked`:
    /// the app looked at the budget when the user clicked.
    fn over_run(&self, clicked: bool) -> Option<Pause> {
        let limit = if self.run_over_cost() {
            Limit::RunCost
        } else if !clicked && self.over_month() {
            Limit::Budget
        } else {
            return None;
        };
        Some(Pause::Limit(self.reached(limit)))
    }

    /// What the run may cost, and what it has.
    pub(crate) fn run_reached(&self) -> (f64, f64) {
        self.run().map_or((0.0, 0.0), |run| {
            (run.limits.cost_usd, run.cost_usd.unwrap_or(0.0))
        })
    }
}

/// Whether nothing failed that a correction the user can say yes to does not
/// mend (AD-18).
fn is_sound(card: &Plan) -> bool {
    let Some(verdict) = &card.verdict else {
        return false;
    };
    let mut corrections = card.corrections.clone();
    correction::settle(&mut corrections, verdict);
    verdict
        .checks
        .iter()
        .filter(|check| check.status == Status::Failed)
        .all(|check| corrections.iter().any(|c| c.id() == check.id))
}

/// The note that starts the stage `n` of `run`: what to build, what is there,
/// with the key `sizes` nothing uses yet, and what is not.
fn brief(run: &Run, n: usize, sizes: &[String]) -> String {
    let stage = &run.stages[n];
    let mut text = format!(
        "[A note of the app] Stage {} of {}, {}: {}",
        n + 1,
        run.stages.len(),
        stage.id,
        stage.builds
    );
    if !stage.parts.is_empty() {
        text.push_str(&format!("\nIts parts: {}.", stage.parts.join(", ")));
    }
    text.push_str(
        "\nPlan and build this stage alone: submit a plan for it now, with the checks that prove \
         it, and that it fits what the earlier stages built. The app approves that plan.",
    );
    let named = |wanted: fn(&Stage) -> bool| -> String {
        let named: Vec<&str> = run
            .stages
            .iter()
            .enumerate()
            .filter(|(at, stage)| *at != n && wanted(stage))
            .map(|(_, stage)| stage.id.as_str())
            .collect();
        named.join(", ")
    };
    let built = named(Stage::is_built);
    if !built.is_empty() {
        text.push_str(&format!(
            "\nBuilt before it, and in the summary of the model: {built}. Build on them, and \
             change them only where this stage needs it."
        ));
    }
    if !sizes.is_empty() {
        text.push_str(&format!(
            "\nSizes they set for the later stages, and nothing uses yet: {}. Write the sizes of \
             this stage with those that are meant for it.",
            sizes.join(", ")
        ));
    }
    let to_come = named(|stage| {
        matches!(
            stage.state,
            StageState::Waiting | StageState::Working | StageState::Asked
        )
    });
    if !to_come.is_empty() {
        text.push_str(&format!(
            "\nStill to come, and not yours to build now: {to_come}."
        ));
    }
    let begun = named(|stage| stage.state == StageState::Paused);
    if !begun.is_empty() {
        text.push_str(&format!(
            "\nBegun, and waiting for the user: {begun}. Leave their parts as they are."
        ));
    }
    let gone = named(|stage| matches!(stage.state, StageState::Failed | StageState::LeftOut));
    if !gone.is_empty() {
        text.push_str(&format!(
            "\nNot there, since it could not be built: {gone}."
        ));
    }
    text.push_str(
        "\nThe user is away. Decide yourself what is easy to change later, and say so in the \
         plan's summary. Ask only what they alone can decide: then this stage waits for them, and \
         the app goes on with the others. Export nothing.",
    );
    text
}

//! The conversation in its file (D-11): what the app writes after each
//! change, and how it reads a conversation back.
//!
//! A conversation is one JSON Lines file. Each line is a step: the messages
//! and cards that changed since the line before, whole, and where the
//! conversation stands after them. A later line replaces what an earlier
//! one said of the same message or card. A line is written at once, so a
//! crash loses at most the reply under way (NF-08).
//!
//! What stays out of the file: secrets, which the log's redaction filter
//! replaces (NF-13); the pixels of attached images, of which the history
//! keeps the name and size; the pictures the model looked at, of which it
//! keeps the names of the parts (F-206); and a provider's opaque pieces, such as
//! thinking blocks, which go back only within the turn that made them.
//!
//! What was under way when the project closed is over once the conversation is
//! read back: the reply says so, a call that waited did not run, and a
//! build that was not accepted kept nothing, since the staged workspace is
//! gone. Questions, a plan and a project plan that waited still wait. So does
//! a run (F-215): the app keeps what its stages built in a file of its own
//! ([`Conversation::unfinished`]) and stages it again
//! ([`Conversation::restore_with`]).
//!
//! The marks on outside text come back with the messages, so a call that
//! needed the user's click needs it still (NF-12). A file this app did not
//! write is outside text as a whole ([`Origin`]).
//!
//! The ids in a file count from 1. In the app they go on from the
//! conversation before, so a reply that ends late never names a message of
//! another conversation ([`Conversation::starting_at`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::Range;

use acw_gateway::{GatewayError, MediaType, Part, Role, ToolCall, Usage};
use acw_tools::log::{redact, redact_text};
use acw_tools::verify::{Check, Verdict};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::run::{Asked, Failure, Pause, Run, RunLimits, RunState, Stage, StageOf, StageState};
use crate::{
    Answer, Approval, Attached, Called, Conversation, Correction, Entry, Limit, Offer, OfferState,
    Phase, Plan, PlanInput, PlanState, Proposal, ProposalInput, ProposalState, Question, Ran,
    Reached, Retry, Selected, Spent, State, Tally, Unsaved, Waiting,
};

/// The version of the file's lines.
pub const CHAT_SCHEMA_VERSION: u32 = 1;

/// The largest id a file may hold: far more than a conversation makes, and
/// small enough that the window's numbers hold every id exactly.
const MAX_ID: u64 = 1 << 40;

/// Why a call did not run, for the model, when the project closed first.
const CLOSED: &str = "The project was closed before this call ran.";

/// Why a conversation's file cannot be read back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable(String);

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the conversation cannot be read: {}", self.0)
    }
}

impl std::error::Error for Unreadable {}

/// Who wrote the file a conversation came from (NF-12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// This app, or there is no file yet.
    Own,
    /// Nobody can tell yet. The conversation counts as outside text until
    /// somebody can. The file does not keep this answer.
    Unknown,
    /// Someone else, such as whoever shared the project. All of the
    /// conversation counts as outside text, also in every later session.
    Elsewhere,
}

/// What has to outlive the app of a run that has not ended (F-215): the calls
/// of the staged workspace up to the last stage that is built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unfinished {
    /// The run, by its plan's id in the conversation's file.
    pub run: u64,
    /// How many of the workspace's calls.
    pub calls: usize,
}

/// Why a run does not come back with its conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gone {
    /// What its stages built is not there any more.
    Lost,
    /// They were built on another model than the project holds now.
    Outdated,
}

/// What a list of conversations shows of one, from the first and the last
/// line of its file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    /// When it last changed, as RFC 3339 in UTC.
    pub at: String,
    /// The text of its first message.
    pub first: String,
    /// How many images that message carried.
    pub images: usize,
}

/// One line of the file.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    schema_version: u32,
    at: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    entries: Vec<SavedEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    plans: Vec<SavedPlan>,
    /// The project plans the model proposed (F-901).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    proposals: Vec<SavedProposal>,
    /// The decisions the model offered to remember (F-212).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    offers: Vec<SavedOffer>,
    /// The runs of several stages (F-215).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    runs: Vec<SavedRun>,
    state: SavedState,
}

/// Where the conversation stands after a line.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedState {
    next_id: u64,
    phase: Phase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    waiting: Option<SavedWaiting>,
    /// The reply under way: it is not in the file until it ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    running: Option<u64>,
    /// The model the last turn ran on, by its provider and id.
    model: String,
    /// What the last turn used, and the whole conversation (F-305).
    turn: SavedSpent,
    total: SavedTally,
    /// The conversation came from a file this app did not write (NF-12).
    #[serde(default, skip_serializing_if = "is_false")]
    foreign: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedSpent {
    tool_calls: u32,
    tokens: u64,
    cost_usd: Option<f64>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedTally {
    tokens: u64,
    cost_usd: f64,
    unpriced_tokens: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SavedWaiting {
    Answers,
    Approval,
    ProjectPlan,
    Review,
    Confirmation,
    Run,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SavedRole {
    User,
    Assistant,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SavedEnd {
    Done,
    CutOff,
    Stopped,
    Failed,
    Retried,
    Limit,
    Interrupted,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedEntry {
    id: u64,
    role: SavedRole,
    state: SavedEnd,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    images: Vec<SavedImage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    selection: Vec<SavedSelected>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<SavedError>,
    /// The try that followed a reply that failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retry: Option<SavedRetry>,
    /// The reply's text and calls in the order the model gave them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    content: Vec<SavedPart>,
    /// What came of the calls in `content`, in their order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    results: Vec<SavedResult>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    answers: Vec<SavedAnswer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    approval: Option<SavedApproval>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    verdict: Option<Verdict>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    corrected: Vec<Check>,
    /// The parts whose pictures the model looked at, not the pictures: the
    /// app can draw them again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    looked: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    taken_back: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    limit: Option<SavedReached>,
    #[serde(default, skip_serializing_if = "is_false")]
    thought: bool,
    /// The model that gave the reply, by its provider and id. A file of an
    /// app that did not keep it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    /// The program from outside that wrote the message (F-310).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    by: Option<String>,
    /// The stage of a run it belongs to (F-215).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stage: Option<StageOf>,
    /// The user wanted the plan before it in stages.
    #[serde(default, skip_serializing_if = "is_false")]
    asks_stages: bool,
    /// What the app told the model with it (F-907).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    facts: Option<String>,
    /// The plan whose build the user let go on with it (F-209).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    goes_on: Option<u64>,
}

/// An attached image: that there was one, not its pixels.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedImage {
    id: u64,
    name: String,
    media_type: String,
    bytes: usize,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedSelected {
    part: String,
    kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reference: Option<Value>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedError {
    kind: SavedErrorKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    status: Option<u16>,
    /// The context window a request was too long for, in tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    window: Option<u32>,
    detail: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedRetry {
    number: u32,
    of: u32,
    wait_s: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SavedErrorKind {
    Network,
    Provider,
    Protocol,
    BadCall,
    TooLong,
    Setup,
    Left,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SavedPart {
    Text(String),
    Call(SavedCall),
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedCall {
    id: String,
    name: String,
    input: Value,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedResult {
    ran: SavedRan,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    check: Option<Verdict>,
    /// The result quotes outside text (NF-12).
    #[serde(default, skip_serializing_if = "is_false")]
    outside_text: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SavedRan {
    /// The call's envelope.
    Answered(Value),
    /// Why it did not run.
    NotRun(String),
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedAnswer {
    question: String,
    answer: String,
    #[serde(default, skip_serializing_if = "is_false")]
    default: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedApproval {
    plan: u64,
    #[serde(default, skip_serializing_if = "is_false")]
    edited: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedReached {
    limit: SavedLimit,
    allowed: f64,
    used: f64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SavedLimit {
    ToolCalls,
    Stalled,
    Repeated,
    Time,
    Tokens,
    Cost,
    RunCost,
    Budget,
    Context,
    Window,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedPlan {
    reply: u64,
    state: SavedPlanState,
    proposed: PlanInput,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    approved: Option<PlanInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    verdict: Option<Verdict>,
    /// Why its build stopped before its end (F-209).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pause: Option<SavedPause>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    corrections: Vec<Correction>,
    rounds: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ended: Option<u64>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SavedPlanState {
    Proposed,
    SetAside,
    Building,
    Running,
    Review,
    Accepted,
    Rejected,
    Unchanged,
    Stopped,
    Lost,
}

/// A run of several stages (F-215). What it built is in a file of its own.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedRun {
    /// The reply that proposed its plan.
    plan: u64,
    state: RunState,
    stages: Vec<SavedStage>,
    approved: RunLimits,
    limits: RunLimits,
    tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pause: Option<SavedPause>,
    /// The questions of the project plan that hold its stages (F-901).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    asked: Vec<SavedAsked>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    verdict: Option<Verdict>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SavedPause {
    Stopped,
    Limit(SavedReached),
    Failed,
    CutOff,
    Closed,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedAsked {
    stages: Vec<usize>,
    question: SavedQuestion,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    answer: Option<SavedAnswer>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedStage {
    id: String,
    builds: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    parts: Vec<String>,
    /// The earlier stages it builds on, by their places.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    needs: Vec<usize>,
    state: StageState,
    /// The reply that proposed its own plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plan: Option<u64>,
    /// Its calls of the staged workspace.
    #[serde(default, skip_serializing_if = "is_unset")]
    calls: Range<usize>,
    /// Those before them, when it went on after other stages were built.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    earlier: Vec<Range<usize>>,
    #[serde(default, skip_serializing_if = "is_false")]
    sound: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    questions: Vec<SavedQuestion>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    answers: Vec<SavedAnswer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    failure: Option<Failure>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedQuestion {
    question: String,
    default: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    options: Vec<String>,
    /// Its id in the project plan, when it is one of that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    planned: Option<String>,
}

impl SavedAnswer {
    fn all(answers: &[Answer]) -> Vec<Self> {
        answers.iter().map(Self::from).collect()
    }
}

impl From<&Answer> for SavedAnswer {
    fn from(answer: &Answer) -> Self {
        Self {
            question: answer.question.clone(),
            answer: answer.answer.clone(),
            default: answer.default,
        }
    }
}

impl From<&Question> for SavedQuestion {
    fn from(question: &Question) -> Self {
        Self {
            question: question.question.clone(),
            default: question.default.clone(),
            options: question.options.clone(),
            planned: question.planned.clone(),
        }
    }
}

impl From<SavedQuestion> for Question {
    fn from(saved: SavedQuestion) -> Self {
        Self {
            question: saved.question,
            default: saved.default,
            options: saved.options,
            planned: saved.planned,
        }
    }
}

impl From<&Reached> for SavedReached {
    fn from(reached: &Reached) -> Self {
        Self {
            limit: reached.limit.into(),
            allowed: reached.allowed,
            used: reached.used,
        }
    }
}

impl From<SavedReached> for Reached {
    fn from(saved: SavedReached) -> Self {
        Self {
            limit: saved.limit.into(),
            allowed: saved.allowed,
            used: saved.used,
        }
    }
}

impl From<&Pause> for SavedPause {
    fn from(pause: &Pause) -> Self {
        match pause {
            Pause::Stopped => Self::Stopped,
            Pause::Limit(reached) => Self::Limit(SavedReached::from(reached)),
            Pause::Failed => Self::Failed,
            Pause::CutOff => Self::CutOff,
            Pause::Closed => Self::Closed,
        }
    }
}

impl From<SavedPause> for Pause {
    fn from(saved: SavedPause) -> Self {
        match saved {
            SavedPause::Stopped => Self::Stopped,
            SavedPause::Limit(reached) => Self::Limit(reached.into()),
            SavedPause::Failed => Self::Failed,
            SavedPause::CutOff => Self::CutOff,
            SavedPause::Closed => Self::Closed,
        }
    }
}

impl From<SavedAnswer> for Answer {
    fn from(saved: SavedAnswer) -> Self {
        Self {
            question: saved.question,
            answer: saved.answer,
            default: saved.default,
        }
    }
}

/// A run as the file holds it, its ids counted from `before`.
fn save_run(run: &Run, before: u64) -> SavedRun {
    let stage = |stage: &Stage| SavedStage {
        id: stage.id.clone(),
        builds: stage.builds.clone(),
        parts: stage.parts.clone(),
        needs: stage.needs.clone(),
        state: stage.state,
        plan: stage.plan.map(|id| id - before),
        calls: stage.calls.clone(),
        earlier: stage.earlier.clone(),
        sound: stage.sound,
        questions: stage.questions.iter().map(SavedQuestion::from).collect(),
        answers: SavedAnswer::all(&stage.answers),
        failure: stage.failure,
    };
    let asked = |asked: &Asked| SavedAsked {
        stages: asked.stages.clone(),
        question: SavedQuestion::from(&asked.question),
        answer: asked.answer.as_ref().map(SavedAnswer::from),
    };
    SavedRun {
        plan: run.plan - before,
        state: match run.state {
            // The conversation goes on without it.
            RunState::Outdated => RunState::Lost,
            state => state,
        },
        stages: run.stages.iter().map(stage).collect(),
        approved: run.approved,
        limits: run.limits,
        tokens: run.tokens,
        cost_usd: run.cost_usd,
        pause: run.pause.as_ref().map(SavedPause::from),
        asked: run.asked.iter().map(asked).collect(),
        verdict: run.verdict.clone(),
    }
}

/// A run read back, as the file says it stood.
fn read_run(saved: SavedRun, ids: &Ids) -> Result<Run, Unreadable> {
    let count = saved.stages.len();
    let mut held = saved.asked.iter().flat_map(|asked| &asked.stages);
    if held.any(|&at| at >= count) || !saved.approved.is_valid() {
        return Err(Unreadable("its run does not hold together".into()));
    }
    let stage = |(n, saved): (usize, SavedStage)| -> Result<Stage, Unreadable> {
        if saved.needs.iter().any(|&at| at >= n) {
            return Err(Unreadable(format!(
                "stage {:?} builds on none before it",
                saved.id
            )));
        }
        Ok(Stage {
            id: saved.id,
            builds: saved.builds,
            parts: saved.parts,
            needs: saved.needs,
            state: saved.state,
            plan: saved.plan.map(|id| ids.of(id)).transpose()?,
            calls: saved.calls,
            earlier: saved.earlier,
            sound: saved.sound,
            questions: saved.questions.into_iter().map(Question::from).collect(),
            answers: saved.answers.into_iter().map(Answer::from).collect(),
            failure: saved.failure,
            goes_on: false,
        })
    };
    let stages = saved.stages.into_iter().enumerate().map(stage);
    let asked = |saved: SavedAsked| Asked {
        stages: saved.stages,
        question: saved.question.into(),
        answer: saved.answer.map(Answer::from),
    };
    Ok(Run {
        plan: ids.of(saved.plan)?,
        stages: stages.collect::<Result<_, _>>()?,
        asked: saved.asked.into_iter().map(asked).collect(),
        approved: saved.approved,
        limits: saved.limits,
        tokens: saved.tokens,
        cost_usd: saved.cost_usd,
        state: saved.state,
        pause: saved.pause.map(Pause::from),
        verdict: saved.verdict,
    })
}

/// A project plan the model proposed. What the user made of it is in the
/// project once they accepted it.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedProposal {
    reply: u64,
    state: SavedProposalState,
    input: ProposalInput,
    #[serde(default, skip_serializing_if = "is_false")]
    edited: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SavedProposalState {
    Proposed,
    SetAside,
    Accepted,
    Declined,
}

/// A decision the model offered to remember. Once the user kept it, the
/// project has it too.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedOffer {
    /// Its place among the offers, from 0.
    at: usize,
    reply: u64,
    state: SavedOfferState,
    decision: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    why: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replaces: Option<String>,
    /// It was made after outside text (NF-12).
    #[serde(default, skip_serializing_if = "is_false")]
    outside: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SavedOfferState {
    Offered,
    Kept,
    Declined,
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_unset(calls: &Range<usize>) -> bool {
    *calls == (0..0)
}

/// Pairs of a type of the conversation and its name in the file, both ways.
macro_rules! pairs {
    ($ours:ident, $saved:ident: $($name:ident),+ $(,)?) => {
        impl From<$ours> for $saved {
            fn from(value: $ours) -> Self {
                match value {
                    $($ours::$name => Self::$name,)+
                }
            }
        }
        impl From<$saved> for $ours {
            fn from(value: $saved) -> Self {
                match value {
                    $($saved::$name => Self::$name,)+
                }
            }
        }
    };
}

pairs!(Waiting, SavedWaiting: Answers, Approval, ProjectPlan, Review, Confirmation, Run);
pairs!(Role, SavedRole: User, Assistant);
pairs!(Limit, SavedLimit: ToolCalls, Stalled, Repeated, Time, Tokens, Cost, RunCost, Budget, Context,
    Window);
pairs!(PlanState, SavedPlanState:
    Proposed, SetAside, Building, Running, Review, Accepted, Rejected, Unchanged, Stopped, Lost);

pairs!(ProposalState, SavedProposalState: Proposed, SetAside, Accepted, Declined);
pairs!(OfferState, SavedOfferState: Offered, Kept, Declined);

impl SavedEnd {
    /// How `state` is written; a reply that streams is not.
    fn of(state: State) -> Option<Self> {
        Some(match state {
            State::Done => Self::Done,
            State::Streaming => return None,
            State::CutOff => Self::CutOff,
            State::Stopped => Self::Stopped,
            State::Failed => Self::Failed,
            State::Retried => Self::Retried,
            State::Limit => Self::Limit,
            State::Interrupted => Self::Interrupted,
        })
    }

    fn state(self) -> State {
        match self {
            Self::Done => State::Done,
            Self::CutOff => State::CutOff,
            Self::Stopped => State::Stopped,
            Self::Failed => State::Failed,
            Self::Retried => State::Retried,
            Self::Limit => State::Limit,
            Self::Interrupted => State::Interrupted,
        }
    }
}

impl From<&GatewayError> for SavedError {
    fn from(error: &GatewayError) -> Self {
        let (kind, status, detail) = match error {
            GatewayError::Network(detail) => (SavedErrorKind::Network, None, detail),
            GatewayError::Provider { status, message } => {
                (SavedErrorKind::Provider, Some(*status), message)
            }
            GatewayError::Protocol(detail) => (SavedErrorKind::Protocol, None, detail),
            GatewayError::BadCall { why, .. } => (SavedErrorKind::BadCall, None, why),
            GatewayError::TooLong { message, .. } => (SavedErrorKind::TooLong, None, message),
            GatewayError::Setup(detail) => (SavedErrorKind::Setup, None, detail),
            GatewayError::Left(program) => (SavedErrorKind::Left, None, program),
        };
        let window = match error {
            GatewayError::TooLong { window, .. } => *window,
            _ => None,
        };
        Self {
            kind,
            status,
            window,
            detail: detail.clone(),
        }
    }
}

impl From<SavedError> for GatewayError {
    fn from(saved: SavedError) -> Self {
        match saved.kind {
            SavedErrorKind::Network => Self::Network(saved.detail),
            SavedErrorKind::Provider => Self::Provider {
                status: saved.status.unwrap_or(0),
                message: saved.detail,
            },
            SavedErrorKind::Protocol => Self::Protocol(saved.detail),
            // Its tokens are in the turn's and the conversation's sums.
            SavedErrorKind::BadCall => Self::BadCall {
                why: saved.detail,
                usage: Usage::default(),
            },
            SavedErrorKind::TooLong => Self::TooLong {
                message: saved.detail,
                window: saved.window,
            },
            SavedErrorKind::Setup => Self::Setup(saved.detail),
            SavedErrorKind::Left => Self::Left(saved.detail),
        }
    }
}

/// A value with the secrets in its fields and words replaced (NF-13).
fn without_secrets(value: &Value) -> Value {
    let mut value = value.clone();
    redact(&mut value);
    value
}

/// Replaces credential-shaped words in every string of a whole line. The
/// line's own field names say `tokens`, so the names are not asked here;
/// [`without_secrets`] asks them where a tool or a model chose them.
fn redact_words(value: &mut Value) {
    match value {
        Value::String(text) => *text = redact_text(text),
        Value::Array(items) => items.iter_mut().for_each(redact_words),
        Value::Object(fields) => fields.values_mut().for_each(redact_words),
        _ => {}
    }
}

/// One entry as the file holds it, its ids counted from `before`. A reply
/// that still streams has none.
fn save_entry(entry: &Entry, before: u64) -> Option<SavedEntry> {
    Some(SavedEntry {
        id: entry.id - before,
        role: entry.role.into(),
        state: SavedEnd::of(entry.state)?,
        text: entry.text.clone(),
        images: entry
            .images
            .iter()
            .map(|image| SavedImage {
                id: image.id - before,
                name: image.name.clone(),
                media_type: image.media_type.mime().to_string(),
                bytes: image.bytes,
            })
            .collect(),
        selection: entry
            .selection
            .iter()
            .map(|s| SavedSelected {
                part: s.part.clone(),
                kind: s.kind.clone(),
                reference: s.reference.as_ref().map(without_secrets),
            })
            .collect(),
        error: entry.error.as_ref().map(SavedError::from),
        retry: entry.retry.map(|r| SavedRetry {
            number: r.number,
            of: r.of,
            wait_s: r.wait_s,
        }),
        content: entry
            .content
            .iter()
            .filter_map(|part| match part {
                Part::Text(text) => Some(SavedPart::Text(text.clone())),
                Part::ToolCall(call) => Some(SavedPart::Call(SavedCall {
                    id: call.id.clone(),
                    name: call.name.clone(),
                    input: without_secrets(&call.input),
                })),
                // An opaque piece goes back only within its turn; a reply
                // holds no image and no result.
                Part::Opaque(_) | Part::Image(_) | Part::ToolResult(_) => None,
            })
            .collect(),
        results: entry
            .calls
            .iter()
            .map(|called| SavedResult {
                ran: match &called.ran {
                    Ran::Answered(envelope) => SavedRan::Answered(without_secrets(envelope)),
                    Ran::NotRun(why) => SavedRan::NotRun(why.clone()),
                },
                check: called.check.clone(),
                outside_text: called.quotes_outside_text,
            })
            .collect(),
        answers: SavedAnswer::all(&entry.answers),
        approval: entry.approval.as_ref().map(|a| SavedApproval {
            plan: a.plan - before,
            edited: a.edited,
        }),
        verdict: entry.verdict.clone(),
        corrected: entry.corrected.clone(),
        looked: entry.looked.clone(),
        taken_back: entry.taken_back,
        limit: entry.limit.as_ref().map(SavedReached::from),
        thought: entry.thought,
        model: entry.model.clone(),
        by: entry.by.clone(),
        stage: entry.stage.map(|of| StageOf {
            run: of.run - before,
            ..of
        }),
        asks_stages: entry.asks_stages,
        facts: entry.facts.clone(),
        goes_on: entry.goes_on.map(|id| id - before),
    })
}

/// The ids of a file, moved to where the app counts on.
struct Ids {
    /// The id before the conversation's first.
    before: u64,
    /// The file's next id: every id in it is smaller.
    next: u64,
}

impl Ids {
    fn of(&self, id: u64) -> Result<u64, Unreadable> {
        if id == 0 || id >= self.next {
            return Err(Unreadable(format!("the id {id} is out of range")));
        }
        Ok(self.before + id)
    }
}

fn read_entry(saved: SavedEntry, ids: &Ids) -> Result<Entry, Unreadable> {
    let mut entry = Entry::new(ids.of(saved.id)?, saved.role.into());
    entry.state = saved.state.state();
    entry.text = saved.text;
    for image in saved.images {
        let media_type = MediaType::named(&image.media_type)
            .ok_or_else(|| Unreadable(format!("\"{}\" is no image format", image.media_type)))?;
        entry.images.push(Attached {
            id: ids.of(image.id)?,
            name: image.name,
            media_type,
            bytes: image.bytes,
            image: None,
        });
    }
    entry.selection = saved
        .selection
        .into_iter()
        .map(|s| Selected {
            part: s.part,
            kind: s.kind,
            reference: s.reference,
        })
        .collect();
    entry.error = saved.error.map(GatewayError::from);
    entry.retry = saved.retry.map(|r| Retry {
        number: r.number,
        of: r.of,
        wait_s: r.wait_s,
    });
    let mut calls = Vec::new();
    for part in saved.content {
        entry.content.push(match part {
            SavedPart::Text(text) => Part::Text(text),
            SavedPart::Call(call) => {
                let call = ToolCall {
                    id: call.id,
                    name: call.name,
                    input: call.input,
                };
                calls.push(crate::toolbox::unwrapped(call.clone()));
                Part::ToolCall(call)
            }
        });
    }
    if saved.results.len() > calls.len() {
        return Err(Unreadable(format!(
            "message {} has more results than calls",
            saved.id
        )));
    }
    // Every call needs its result: a provider refuses a request where one
    // is missing. A call without one waited when the project closed.
    let mut results = saved.results.into_iter();
    entry.calls = calls
        .into_iter()
        .map(|call| match results.next() {
            Some(result) => Called {
                call,
                ran: match result.ran {
                    SavedRan::Answered(envelope) => Ran::Answered(envelope),
                    SavedRan::NotRun(why) => Ran::NotRun(why),
                },
                check: result.check,
                quotes_outside_text: result.outside_text,
            },
            None => Called {
                call,
                ran: Ran::NotRun(CLOSED.into()),
                check: None,
                quotes_outside_text: false,
            },
        })
        .collect();
    entry.answers = saved.answers.into_iter().map(Answer::from).collect();
    entry.approval = match saved.approval {
        Some(approval) => Some(Approval {
            plan: ids.of(approval.plan)?,
            edited: approval.edited,
        }),
        None => None,
    };
    entry.verdict = saved.verdict;
    entry.corrected = saved.corrected;
    entry.looked = saved.looked;
    entry.taken_back = saved.taken_back;
    entry.limit = saved.limit.map(Reached::from);
    entry.thought = saved.thought;
    entry.model = saved.model;
    // It comes from a file, and goes to a model in a note of the app's own.
    entry.by = saved.by.map(|by| crate::driven::shown_name(&by));
    entry.stage = match saved.stage {
        Some(of) => Some(StageOf {
            run: ids.of(of.run)?,
            ..of
        }),
        None => None,
    };
    entry.asks_stages = saved.asks_stages;
    entry.facts = saved.facts;
    entry.goes_on = saved.goes_on.map(|id| ids.of(id)).transpose()?;
    Ok(entry)
}

/// Line `number` of a file, counted from 1.
fn read_step(line: &str, number: usize) -> Result<Step, Unreadable> {
    /// The version comes first, so a line of a newer app is named as such.
    #[derive(Deserialize)]
    struct Version {
        schema_version: u32,
    }
    let bad = |why: String| Unreadable(format!("line {number}: {why}"));
    let version: Version = serde_json::from_str(line).map_err(|e| bad(e.to_string()))?;
    if version.schema_version != CHAT_SCHEMA_VERSION {
        return Err(bad(format!(
            "schema version {} is not {CHAT_SCHEMA_VERSION}, the version this app reads",
            version.schema_version
        )));
    }
    serde_json::from_str(line).map_err(|e| bad(e.to_string()))
}

/// What a list shows of the conversation whose file starts with the line
/// `first` and ends with the line `last`.
pub fn head(first: &str, last: &str) -> Result<Head, Unreadable> {
    let start = read_step(first, 1)?;
    let asked = start
        .entries
        .into_iter()
        .find(|e| e.role == SavedRole::User)
        .ok_or_else(|| Unreadable("it does not start with a message".into()))?;
    let end = read_step(last, 1).map_err(|_| Unreadable("its last line".into()))?;
    Ok(Head {
        at: end.at,
        first: asked.text,
        images: asked.images.len(),
    })
}

impl Conversation {
    /// Whether something changed that its file does not hold yet.
    pub fn is_unsaved(&self) -> bool {
        self.unsaved.any
    }

    /// The line that brings the conversation's file up to date, ending in a
    /// newline, or `None` when the file holds everything. `at` is the time
    /// now, as RFC 3339 in UTC. Once the line is written, say so with
    /// [`Conversation::step_saved`]; until then the next line holds the
    /// same changes again.
    pub fn unsaved_step(&self, at: &str) -> Option<String> {
        if !self.unsaved.any {
            return None;
        }
        let before = self.before;
        let step = Step {
            schema_version: CHAT_SCHEMA_VERSION,
            at: at.to_string(),
            entries: self
                .entries
                .iter()
                .filter(|e| self.unsaved.entries.contains(&e.id))
                .filter_map(|e| save_entry(e, before))
                .collect(),
            plans: self
                .plans
                .iter()
                .filter(|p| self.unsaved.plans.contains(&p.reply))
                .map(|p| SavedPlan {
                    reply: p.reply - before,
                    state: p.state.into(),
                    proposed: p.proposed.clone(),
                    approved: p.approved.clone(),
                    verdict: p.verdict.clone(),
                    pause: p.pause.as_ref().map(SavedPause::from),
                    corrections: p.corrections.clone(),
                    rounds: p.rounds,
                    ended: p.ended.map(|id| id - before),
                })
                .collect(),
            proposals: self
                .proposals
                .iter()
                .filter(|p| self.unsaved.proposals.contains(&p.reply))
                .map(|p| SavedProposal {
                    reply: p.reply - before,
                    state: p.state.into(),
                    input: p.input.clone(),
                    edited: p.edited,
                })
                .collect(),
            offers: self
                .unsaved
                .offers
                .iter()
                .filter_map(|at| Some((*at, self.offers.get(*at)?)))
                .map(|(at, offer)| SavedOffer {
                    at,
                    reply: offer.reply - before,
                    state: offer.state.into(),
                    decision: offer.decision.clone(),
                    why: offer.why.clone(),
                    replaces: offer.replaces.clone(),
                    outside: offer.outside,
                })
                .collect(),
            runs: self
                .runs
                .iter()
                .filter(|run| self.unsaved.runs.contains(&run.plan))
                .map(|run| save_run(run, before))
                .collect(),
            state: SavedState {
                next_id: self.next_id - before,
                phase: self.phase,
                waiting: self.waiting.map(SavedWaiting::from),
                running: self.turn.map(|id| id - before),
                model: self.model.clone(),
                turn: SavedSpent {
                    tool_calls: self.spent.tool_calls,
                    tokens: self.spent.tokens,
                    cost_usd: self.spent.cost_usd,
                },
                total: SavedTally {
                    tokens: self.session.tokens,
                    cost_usd: self.session.cost_usd,
                    unpriced_tokens: self.session.unpriced_tokens,
                },
                foreign: self.origin == Origin::Elsewhere,
            },
        };
        // Plain data: it serialises.
        let mut line = serde_json::to_value(&step).unwrap_or_default();
        redact_words(&mut line);
        let mut line = line.to_string();
        line.push('\n');
        Some(line)
    }

    /// The file holds what [`Conversation::unsaved_step`] gave.
    pub fn step_saved(&mut self) {
        self.unsaved = Unsaved::default();
        for run in &mut self.runs {
            if run.state == RunState::Outdated {
                run.state = RunState::Lost;
            }
        }
    }

    /// What the app has to keep beside the conversation's file while a run
    /// has not ended: written before the line that tells of it, and handed to
    /// [`Conversation::restore_with`] in a later session.
    pub fn unfinished(&self) -> Option<Unfinished> {
        let run = self.run()?;
        // One that goes on has what it built before it stopped.
        let pieces = run.stages.iter().flat_map(Stage::pieces);
        let ends = pieces.filter(|calls| !calls.is_empty()).map(|c| c.end);
        Some(Unfinished {
            run: run.plan - self.before,
            calls: ends.max().unwrap_or(0),
        })
    }

    /// The file is gone: the next line holds the whole conversation.
    pub fn save_again(&mut self) {
        self.unsaved = Unsaved {
            any: !self.entries.is_empty(),
            entries: self.entries.iter().map(|e| e.id).collect(),
            plans: self.plans.iter().map(|p| p.reply).collect(),
            proposals: self.proposals.iter().map(|p| p.reply).collect(),
            offers: (0..self.offers.len()).collect(),
            runs: self.runs.iter().map(|run| run.plan).collect(),
        };
    }

    /// Says who wrote the file the conversation came from (NF-12).
    pub fn set_origin(&mut self, origin: Origin) {
        self.origin = origin;
    }

    pub fn origin(&self) -> Origin {
        self.origin
    }

    /// Reads a conversation back from its file's complete lines. Its ids go
    /// on from `next_id`, as for [`Conversation::starting_at`]. What was
    /// under way when the file was last written is over (see the module), a
    /// run too; that change is unsaved until the conversation goes on.
    pub fn restore(text: &str, next_id: u64) -> Result<Self, Unreadable> {
        Self::restore_with(text, next_id, |_| Err(Gone::Lost))
    }

    /// As [`Conversation::restore`], for an app that kept what a run built.
    /// `stage_again` opens the staged workspace with that, as it was, or says
    /// why it cannot. It is asked once at most, when all else is read. Then
    /// the run waits for the user, and a stage that was under way starts anew
    /// once it goes on.
    pub fn restore_with(
        text: &str,
        next_id: u64,
        stage_again: impl FnOnce(Unfinished) -> Result<(), Gone>,
    ) -> Result<Self, Unreadable> {
        let mut entries = BTreeMap::new();
        let mut plans = BTreeMap::new();
        let mut proposals = BTreeMap::new();
        let mut offers = BTreeMap::new();
        let mut runs = BTreeMap::new();
        let mut state = None;
        for (i, line) in text.lines().enumerate() {
            let step = read_step(line, i + 1)?;
            entries.extend(step.entries.into_iter().map(|e| (e.id, e)));
            plans.extend(step.plans.into_iter().map(|p| (p.reply, p)));
            proposals.extend(step.proposals.into_iter().map(|p| (p.reply, p)));
            offers.extend(step.offers.into_iter().map(|o| (o.at, o)));
            runs.extend(step.runs.into_iter().map(|run| (run.plan, run)));
            state = Some(step.state);
        }
        let state = state.ok_or_else(|| Unreadable("it is empty".into()))?;
        if state.next_id == 0 || state.next_id > MAX_ID {
            return Err(Unreadable("its next id is out of range".into()));
        }
        let mut chat = Self::starting_at(next_id);
        let ids = Ids {
            before: chat.before,
            next: state.next_id,
        };
        chat.next_id = ids.before + state.next_id;
        for saved in entries.into_values() {
            chat.entries.push(read_entry(saved, &ids)?);
        }
        // The window lists messages and images by id.
        let mut seen = BTreeSet::new();
        let named = chat
            .entries
            .iter()
            .flat_map(|e| std::iter::once(e.id).chain(e.images.iter().map(|i| i.id)));
        if let Some(twice) = named.into_iter().find(|id| !seen.insert(*id)) {
            return Err(Unreadable(format!(
                "the id {} is there twice",
                twice - ids.before
            )));
        }
        for saved in plans.into_values() {
            chat.plans.push(Plan {
                reply: ids.of(saved.reply)?,
                proposed: saved.proposed,
                approved: saved.approved,
                state: saved.state.into(),
                verdict: saved.verdict,
                pause: saved.pause.map(Pause::from),
                corrections: saved.corrections,
                rounds: saved.rounds,
                seen: None,
                ended: saved.ended.map(|id| ids.of(id)).transpose()?,
            });
        }
        for saved in proposals.into_values() {
            chat.proposals.push(Proposal {
                reply: ids.of(saved.reply)?,
                input: saved.input,
                state: saved.state.into(),
                edited: saved.edited,
            });
        }
        for (at, saved) in offers.into_values().enumerate() {
            if saved.at != at {
                return Err(Unreadable(format!("its offer {at} is missing")));
            }
            chat.offers.push(Offer {
                reply: ids.of(saved.reply)?,
                decision: saved.decision,
                why: saved.why,
                replaces: saved.replaces,
                outside: saved.outside,
                state: saved.state.into(),
            });
        }
        for saved in runs.into_values() {
            chat.runs.push(read_run(saved, &ids)?);
        }
        chat.phase = state.phase;
        chat.waiting = state.waiting.map(Waiting::from);
        chat.model = state.model;
        chat.spent = Spent {
            tool_calls: state.turn.tool_calls,
            // Only a turn under way counts them, and none outlives the app.
            idle_calls: 0,
            tokens: state.turn.tokens,
            cost_usd: state.turn.cost_usd,
        };
        chat.session = Tally {
            tokens: state.total.tokens,
            cost_usd: state.total.cost_usd,
            unpriced_tokens: state.total.unpriced_tokens,
        };
        if state.foreign {
            chat.origin = Origin::Elsewhere;
        }
        let running = state.running.map(|id| ids.of(id)).transpose()?;
        if let Some(reply) = running {
            if seen.contains(&reply) {
                return Err(Unreadable("its reply under way had ended".into()));
            }
            // It ran on the model of the last turn.
            let mut lost = Entry::reply(reply, &chat.model);
            lost.state = State::Interrupted;
            lost.stage = chat.stage_under_way();
            chat.entries.push(lost);
            chat.entries.sort_by_key(|e| e.id);
            chat.entry_changed(reply);
        }
        let back = chat
            .unfinished()
            .map(stage_again)
            .is_some_and(|staged| chat.run_after_restart(staged));
        chat.end_what_was_under_way();
        if back {
            chat.waiting = Some(Waiting::Run);
        }
        Ok(chat)
    }

    /// The stage that worked when the file was last written.
    fn stage_under_way(&self) -> Option<StageOf> {
        let run = self.run()?;
        let mut stages = run.stages.iter();
        let stage = stages.position(|stage| stage.state == StageState::Working)?;
        Some(StageOf {
            run: run.plan,
            stage,
        })
    }

    /// The runs that had not ended: the last one waits for the user again if
    /// what it built is `staged`, and is over otherwise, as an earlier one
    /// always is. Answers whether one waits.
    fn run_after_restart(&mut self, staged: Result<(), Gone>) -> bool {
        let last = self.runs.last().map(|run| run.plan);
        for at in 0..self.runs.len() {
            let run = &mut self.runs[at];
            let worked = run.state == RunState::Working;
            if !worked && run.state != RunState::Waiting {
                continue;
            }
            run.state = match staged {
                Ok(()) if Some(run.plan) == last => RunState::Waiting,
                Err(Gone::Outdated) if Some(run.plan) == last => RunState::Outdated,
                _ => RunState::Lost,
            };
            run.pause = match run.state {
                RunState::Waiting if worked => Some(Pause::Closed),
                RunState::Waiting => run.pause,
                _ => None,
            };
            let mut went_on = Vec::new();
            for stage in &mut run.stages {
                if stage.state != StageState::Working {
                    continue;
                }
                // One that went on after it had stopped has what it built
                // until then. Any other starts anew.
                if stage.has_work() {
                    stage.state = StageState::Paused;
                    stage.failure = Some(Failure::Stopped);
                    went_on.extend(stage.plan);
                } else {
                    stage.state = StageState::Waiting;
                }
            }
            let plan = run.plan;
            self.run_changed(plan);
            for card in went_on {
                self.stopped_again(card);
            }
        }
        staged.is_ok()
    }

    /// The project closed while the build of the card `plan` went on: what it
    /// had made before that waits again.
    fn stopped_again(&mut self, plan: u64) {
        if let Some(card) = self.plans.iter_mut().find(|p| p.reply == plan) {
            card.state = PlanState::Review;
            card.pause = Some(Pause::Closed);
            // A Verify since then measured more than is there.
            if card.rounds > 0 {
                card.verdict = None;
                card.corrections.clear();
            }
            self.plan_changed(plan);
        }
    }

    /// The project closed while the conversation's turn ran or its change
    /// waited: neither goes on, since the staged workspace is gone. A run that
    /// waits again keeps its card, and those of the stages it built.
    fn end_what_was_under_way(&mut self) {
        let kept: Vec<u64> = self.run().map_or(Vec::new(), |run| {
            let built = run.built().filter_map(|n| run.stages[n].plan);
            built.chain([run.plan]).collect()
        });
        let last_reply = self
            .entries
            .iter()
            .rev()
            .find(|e| e.role == Role::Assistant)
            .map(|e| e.id);
        match self.waiting {
            // The call that waited for a click did not run: read_entry said
            // so for it and the calls after it.
            Some(Waiting::Confirmation) => {
                if let Some(entry) = last_reply.and_then(|id| self.entry_mut(id)) {
                    entry.state = State::Interrupted;
                }
                self.waiting = None;
            }
            Some(Waiting::Review | Waiting::Run) => self.waiting = None,
            Some(Waiting::Answers) if self.questions().is_none() => self.waiting = None,
            Some(Waiting::ProjectPlan) if self.proposal_waiting().is_none() => self.waiting = None,
            Some(Waiting::Answers | Waiting::Approval | Waiting::ProjectPlan) | None => {}
        }
        for plan in &mut self.plans {
            if matches!(
                plan.state,
                PlanState::Building | PlanState::Running | PlanState::Review
            ) && !kept.contains(&plan.reply)
            {
                // Only a build that ended left the corrections that hold.
                if plan.state == PlanState::Building {
                    plan.corrections.clear();
                }
                // A run's own card has no last reply: its stages have.
                if plan.state != PlanState::Running {
                    plan.ended = plan.ended.or(last_reply);
                }
                plan.state = PlanState::Lost;
                self.unsaved.any = true;
                self.unsaved.plans.insert(plan.reply);
            }
        }
    }
}

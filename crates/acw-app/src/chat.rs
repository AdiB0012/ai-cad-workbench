//! The assistant panel's conversation as the window shows it (F-200), and
//! the pieces of a reply as they stream (F-309). The core owns the
//! conversation (AD-01): the window sends a message, and gets the
//! conversation back in a patch and each piece of the reply as an event.

use acw_agent::memory::{Offer, OfferState};
use acw_agent::proposal::{Proposal, ProposalInput, ProposalState};
use acw_agent::saved::Origin;
use acw_agent::{
    Answer, Attached, Called, Check, Confirm, Conversation, Entry, Limit, Limits, Mode, Pause,
    Plan, PlanState, Question, Ran, Reached, StageOf, State, Verdict, Waiting,
};
use acw_core::project_plan::ProjectPlan;
use acw_gateway::{Abilities, Role};
use serde::Serialize;
use serde_json::Value;

use crate::costs::TotalView;
use crate::run::{self, PickView, RunView, Ties};
use crate::selection::{Kind, Selected};
use crate::target::TargetChange;
use crate::workbench::Failure;

/// The event that carries each piece of a reply (architecture, "Talking to
/// the core").
pub const AGENT_STREAM: &str = "agent:stream";

/// The conversation slice.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChatView {
    /// The connected model's name, or `None` while no model is connected.
    pub model: Option<String>,
    /// The program from outside whose turn runs, or that waits for the user
    /// (F-310): what the user answers now goes to it, and not to the model.
    pub program: Option<String>,
    pub messages: Vec<MessageView>,
    /// The images attached to the next message.
    pub draft: Vec<ImageView>,
    /// The reply under way: its message's id.
    pub turn: Option<u64>,
    /// The model's questions, while they wait for the user's answers
    /// (F-203).
    pub questions: Option<QuestionsView>,
    /// The plan cards, oldest first, each under the reply that proposed
    /// it (F-204).
    pub plans: Vec<PlanView>,
    /// The project plans the model proposed, oldest first, each under its
    /// reply (F-901).
    pub proposals: Vec<ProposalView>,
    /// The decisions the model offered to remember, oldest first, each under
    /// its reply (F-212). They hold nothing up.
    pub offers: Vec<OfferView>,
    /// The runs of several stages, oldest first, each under the reply that
    /// proposed its plan (F-215).
    pub runs: Vec<RunView>,
    /// How the user wants plans built: `auto`, `assistant` or `agent`.
    pub mode: Mode,
    /// The model in use can build in stages alone. Without, the switch says
    /// why, and every plan is one build.
    pub can_run: bool,
    /// What the conversation waits for from the user: `answers`,
    /// `approval`, `review`, `confirmation`, `project_plan` or `run`: the
    /// stages of a run (F-215).
    pub waiting: Option<&'static str>,
    /// The tool call that waits for the user's click, while it waits
    /// (F-209, NF-12).
    pub confirming: Option<ConfirmingView>,
    /// The limits the next turn takes (F-209).
    pub limits: LimitsView,
    /// Whether the assistant looks at pictures of what it built, from the
    /// next turn on (F-206).
    pub looks: bool,
    /// Whether the cost limit counts the connected model: its price is
    /// known. A model without one is held to the other limits only.
    pub priced: bool,
    /// What the turn under way, or the last one, has used (F-305).
    pub spent: SpentView,
    /// What the conversation's replies have used: the session's cost
    /// (F-305).
    pub session: TotalView,
    /// The cost and token limits the turn under way nears: the panel warns
    /// before one stops the turn (F-305).
    pub nearing: Vec<ReachedView>,
    /// What the model in use can do, as the panel needs it (F-302).
    pub abilities: AbilitiesView,
}

/// An empty conversation of a new app, which looks at its pictures.
impl Default for ChatView {
    fn default() -> Self {
        Self {
            model: None,
            program: None,
            messages: Vec::new(),
            draft: Vec::new(),
            turn: None,
            questions: None,
            plans: Vec::new(),
            proposals: Vec::new(),
            offers: Vec::new(),
            runs: Vec::new(),
            mode: Mode::default(),
            can_run: true,
            waiting: None,
            confirming: None,
            limits: LimitsView::default(),
            looks: true,
            priced: false,
            spent: SpentView::default(),
            session: TotalView::default(),
            nearing: Vec::new(),
            abilities: AbilitiesView::default(),
        }
    }
}

/// What a turn has used so far (F-305).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct SpentView {
    pub tokens: u64,
    /// `None` when the model's price is unknown.
    pub cost_usd: Option<f64>,
}

/// A tool call that waits for the user's click before it runs.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ConfirmingView {
    /// The reply that made the call.
    pub reply: u64,
    /// The call's id, as the model named it.
    pub id: String,
    /// The tool, as the model called it.
    pub tool: String,
    /// The call's input, as the model gave it: the window shows it as text.
    pub input: Value,
    /// `risky`: the tool deletes, overwrites or leaves the project.
    /// `after_outside_text`: the turn read outside content, such as an
    /// attached image, and the tool acts outside the model.
    pub why: &'static str,
    /// What the call would do to targets, worked out on the model it runs
    /// on, so that the card can name the old and the new filament (F-800).
    /// Empty for a call that moves none, and for one its tool refuses.
    pub targets: Vec<TargetChange>,
}

/// The limits of an AI turn (F-209).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct LimitsView {
    pub tool_calls: u32,
    pub minutes: u32,
    pub tokens: u64,
    pub cost_usd: f64,
}

impl Default for LimitsView {
    fn default() -> Self {
        Self::from(Limits::DEFAULT)
    }
}

impl From<Limits> for LimitsView {
    fn from(limits: Limits) -> Self {
        Self {
            tool_calls: limits.tool_calls,
            minutes: limits.minutes,
            tokens: limits.tokens,
            cost_usd: limits.cost_usd,
        }
    }
}

/// The limit a turn reached at a reply: which, what it allows and what the
/// turn had used. Time is in minutes, cost in US dollars.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ReachedView {
    /// `tool_calls`, `stalled`: so many of them got the build no further,
    /// `repeated`: so many replies had a call refused for the same reason,
    /// `time`, `tokens`, `cost`, `run_cost`: that of all stages (F-215),
    /// `budget`: the provider's budget for the
    /// month (F-305), or `context`: the model's window (F-307).
    pub limit: &'static str,
    pub allowed: f64,
    pub used: f64,
}

/// What the model in use can do, as the panel shows it (F-302).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct AbilitiesView {
    /// It reads images: the paperclip takes them, and the images of
    /// earlier messages go with the conversation.
    pub images: bool,
    /// It calls tools: without, it only talks and changes nothing.
    pub tools: bool,
    /// It reasons before it answers.
    pub thinking: bool,
}

impl Default for AbilitiesView {
    fn default() -> Self {
        Self::from(Abilities::default())
    }
}

impl From<Abilities> for AbilitiesView {
    fn from(abilities: Abilities) -> Self {
        Self {
            images: abilities.images,
            tools: abilities.tools,
            thinking: abilities.thinking,
        }
    }
}

/// A plan card: the model's plan, the user's edit of it, and what came of
/// its build (F-204).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlanView {
    /// The reply that proposed it.
    pub reply: u64,
    /// `proposed`, `set_aside`, `building`, `running`: its stages are built
    /// one after the other (F-215), `review`, `accepted`, `rejected`, `unchanged`: the build left the model as it was, so
    /// nothing waits, `stopped` or `lost`: the project closed before the
    /// user accepted the change.
    pub state: &'static str,
    /// The plan as the model submitted it: `submit_plan`'s input.
    pub proposed: Value,
    /// The plan the user approved, with their edits: the one built and
    /// measured.
    pub approved: Option<Value>,
    /// What its build may use beyond the user's limits per request, while
    /// the plan waits for approval: the card says so before (F-209).
    /// `None` when the plan fits them.
    pub raises: Option<RaisesView>,
    /// How the card proposes to build it, while it waits for approval
    /// (F-215).
    pub picks: Option<PickView>,
    /// The last Verify of the build: what the core measured, not what the
    /// model said (AD-18). A check whose correction the user said yes to
    /// stands as the correction was measured.
    pub verdict: Option<Verdict>,
    /// Why the build stopped before its end, while what it made waits for the
    /// user and once they decided (F-209): `limit`, with the limit in
    /// `limit`, `stopped`, `failed`, `cut_off` or `closed`. `None` for one
    /// that came to its end.
    pub pause: Option<&'static str>,
    pub limit: Option<ReachedView>,
    /// The checks of the plan the model says were wrong, not the part, once
    /// the change waits for the user: they decide on each (F-204).
    pub corrections: Vec<CorrectionView>,
    /// How many times Verify measured the build.
    pub rounds: usize,
    /// Whether the assistant looked at pictures of the build as it stands
    /// now (F-206): `false` when it changed the build afterwards, `None`
    /// when it looked at none.
    pub seen: Option<bool>,
    /// The reply the build ended with.
    pub ended: Option<u64>,
}

/// A check of the plan and what it is to be instead, side by side. The
/// model gives the new range or face and its reason; the numbers are the
/// core's (AD-18).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CorrectionView {
    /// The check as the user approved it, and what the core measured for it.
    pub planned: Value,
    pub was: Check,
    /// The check as the model would have it, and what the core measured.
    pub corrected: Value,
    pub now: Check,
    /// What was wrong with it, in the model's words.
    pub reason: String,
    /// The user said yes: the plan's check counts as corrected.
    pub accepted: bool,
}

/// A project plan the model proposed, or a change to the one there is
/// (F-901, UC-10).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProposalView {
    /// The reply that proposed it.
    pub reply: u64,
    /// `proposed`, `set_aside`, `accepted` or `declined`.
    pub state: &'static str,
    /// The user changed it before they accepted it.
    pub edited: bool,
    /// How many entries and questions it names.
    pub entries: usize,
    pub questions: usize,
    /// The whole project plan as it would be, while the proposal waits:
    /// what the user edits and accepts.
    pub plan: Option<ProjectPlan>,
}

/// A decision the model offered to remember (F-212).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OfferView {
    /// Its place among the conversation's offers: how the window names it.
    pub at: usize,
    /// The reply that offered it.
    pub reply: u64,
    /// `offered`, `kept` or `declined`.
    pub state: &'static str,
    pub decision: String,
    pub why: Option<String>,
    /// The words of the decision it changes.
    pub replaces: Option<String>,
    /// It may come from a picture or a file, so the card asks whether the
    /// user decided it (NF-12).
    pub outside: bool,
}

/// The limits a plan raises for its own build, once approved (F-209).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RaisesView {
    /// About how many tool calls the plan takes.
    pub calls: u32,
    /// The tool calls the build may make, with room for repairs, where that
    /// is more than the user's limit.
    pub tool_calls: Option<u32>,
    /// The tokens it may use, where that is more than the user's limit.
    pub tokens: Option<u64>,
}

/// The questions a reply asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QuestionsView {
    /// The reply that asked them.
    pub reply: u64,
    pub items: Vec<QuestionView>,
}

/// One question, with the answer the model proposes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QuestionView {
    pub question: String,
    pub default: String,
    /// Answers to pick from; empty when the model named none.
    pub options: Vec<String>,
    /// It is one of the project plan, which takes the answer too (F-901).
    pub planned: bool,
}

/// The user's answer to one question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnswerView {
    pub question: String,
    pub answer: String,
    /// The user took the model's default.
    pub default: bool,
}

/// One message. A reply under way holds the text it had when the slice was
/// sent; the pieces since then come as [`Piece`] events.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MessageView {
    pub id: u64,
    /// `user` or `assistant`.
    pub role: &'static str,
    pub text: String,
    pub images: Vec<ImageView>,
    /// What the user had selected when sending it, as the model got it.
    pub selection: Vec<SelectedView>,
    /// `done`, `streaming`, `cut_off`, `stopped`, `failed`, `retried`,
    /// `limit` or `interrupted`: the project closed before the reply ended.
    pub state: &'static str,
    /// Why a reply failed.
    pub error: Option<Failure>,
    /// The try that followed a reply that failed; the state is then
    /// `retried`.
    pub retry: Option<RetryView>,
    /// The reply's tool calls, in order (F-202).
    pub calls: Vec<CallView>,
    /// The user's answers to the model's questions (F-203).
    pub answers: Vec<AnswerView>,
    /// The plan card this message approved, and whether the user edited
    /// it first (F-204).
    pub approval: Option<ApprovalView>,
    /// What Verify measured after this reply ended the build (AD-18).
    pub verdict: Option<Verdict>,
    /// The parts whose pictures the assistant got after that (F-206).
    pub looked: Vec<String>,
    /// What the build changed after the assistant looked was taken back at
    /// this reply (F-206).
    pub taken_back: bool,
    /// The limit the turn reached at this reply (F-209).
    pub limit: Option<ReachedView>,
    /// The model reasoned for this reply. A reply cut off with no text
    /// spent its tokens on that.
    pub thought: bool,
    /// The id of the model that gave the reply; `None` for the user's
    /// message. The user can switch models in mid-conversation (UC-08).
    pub model: Option<String>,
    /// The program from outside that wrote the message where the user's
    /// would stand (F-310).
    pub by: Option<String>,
    /// The stage of a run it belongs to (F-215). The app wrote the message
    /// that starts one.
    pub stage: Option<StageOf>,
    /// The user wanted the plan before it in stages.
    pub asks_stages: bool,
    /// What the app told the assistant with the message (F-907).
    pub facts: Option<String>,
    /// The user let the build of this plan go on with it, by the reply that
    /// proposed the plan (F-209). The app wrote the text, for the model.
    pub goes_on: Option<u64>,
}

/// Which try of a reply came after one that failed (F-309).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RetryView {
    /// 1 for the first.
    pub number: u32,
    /// How many there are at most.
    pub of: u32,
    /// How long the app waited before it, in seconds.
    pub wait_s: u64,
}

/// The user's approval of a plan card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApprovalView {
    /// The reply that proposed the plan.
    pub plan: u64,
    pub edited: bool,
}

/// A tool call of a reply, and what came of it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CallView {
    /// The call's id, as the model named it.
    pub id: String,
    /// The tool, as the model called it.
    pub tool: String,
    pub input: Value,
    /// `ok`, `failed` or `not_run`.
    pub state: &'static str,
    /// The tool's error code, such as `DENIED`, for a call that failed.
    pub code: Option<String>,
    /// Why the call failed or did not run.
    pub detail: Option<String>,
    /// Where the call failed, when the error says (F-214).
    pub place: Option<PlaceView>,
    /// The fixes the model was offered with the error (F-214): each as
    /// data, which the window words in the user's language (NF-19).
    pub fixes: Vec<Value>,
}

/// Where a call failed: the part, and the feature or reference in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlaceView {
    pub part: Option<String>,
    pub feature: Option<String>,
    pub reference: Option<String>,
}

/// An attached image: the window shows its name, not its pixels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImageView {
    pub id: u64,
    pub name: String,
    pub media_type: &'static str,
    pub bytes: usize,
    /// The image still goes with the conversation. One of a conversation
    /// read back from its file does not: the file names it only (D-11).
    pub kept: bool,
}

/// A selected thing as a message carried it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SelectedView {
    pub part: String,
    pub kind: String,
    pub reference: Option<Value>,
}

/// One piece of a reply's text, or word that the model has started to
/// reason or that the reply's calls run now, with no text. `seq` counts the
/// turn's pieces from 0, so the window can tell whether it missed one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Piece {
    pub turn: u64,
    pub seq: u64,
    pub text: String,
    /// The model reasons now; text that follows ends it.
    pub thinking: bool,
    /// The tools the reply called, which run now: a split of a large part
    /// takes a minute, and the reply shows only once all of them are done.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
}

/// The selection as the conversation takes it.
pub fn to_agent(selected: &Selected) -> acw_agent::Selected {
    let kind = match selected.kind {
        Kind::Face => "face",
        Kind::Edge => "edge",
        Kind::Part => "part",
        Kind::Feature => "feature",
    };
    acw_agent::Selected {
        part: selected.part.clone(),
        kind: kind.to_string(),
        reference: selected.reference.clone(),
    }
}

/// The slice for `chat`, with the connected model's name and what it can
/// do. `planned` is the open project's plan, which a proposal adds to, and
/// `ties` says which stages of the run that waits go together.
pub fn view(
    chat: &Conversation,
    model: Option<&str>,
    program: Option<&str>,
    abilities: Abilities,
    planned: Option<&ProjectPlan>,
    ties: &Ties,
) -> ChatView {
    ChatView {
        model: model.map(str::to_string),
        program: program.map(str::to_string),
        messages: chat.entries().iter().map(message).collect(),
        draft: chat.draft().iter().map(image).collect(),
        turn: chat.turn(),
        questions: chat.questions().map(|q| QuestionsView {
            reply: q.reply,
            items: q.items.iter().map(question).collect(),
        }),
        plans: chat.plans().iter().map(|p| plan(p, chat)).collect(),
        proposals: chat
            .proposals()
            .iter()
            .map(|p| proposal(p, planned))
            .collect(),
        offers: offers(chat),
        runs: chat
            .runs()
            .iter()
            .map(|r| run::view(r, chat, ties))
            .collect(),
        mode: chat.mode(),
        can_run: chat.can_run(),
        waiting: chat.waiting().map(|w| match w {
            Waiting::Answers => "answers",
            Waiting::Approval => "approval",
            Waiting::Review => "review",
            Waiting::Confirmation => "confirmation",
            Waiting::ProjectPlan => "project_plan",
            Waiting::Run => "run",
        }),
        confirming: chat.confirming().map(|c| ConfirmingView {
            reply: c.reply,
            id: c.call.id,
            tool: c.call.name,
            input: c.call.input,
            why: match c.why {
                Confirm::Risky => "risky",
                Confirm::AfterOutsideText => "after_outside_text",
            },
            targets: Vec::new(),
        }),
        limits: chat.limits().into(),
        looks: chat.looks(),
        priced: chat.price().is_some(),
        spent: SpentView {
            tokens: chat.spent().tokens,
            cost_usd: chat.spent().cost_usd,
        },
        session: chat.session().into(),
        nearing: chat.nearing().iter().map(reached).collect(),
        abilities: abilities.into(),
    }
}

/// The limit that had a run or a build wait before its end, if one did.
pub(crate) fn paused(pause: &Pause) -> Option<ReachedView> {
    match pause {
        Pause::Limit(limit) => Some(reached(limit)),
        Pause::Stopped | Pause::Failed | Pause::CutOff | Pause::Closed => None,
    }
}

pub(crate) fn reached(reached: &Reached) -> ReachedView {
    ReachedView {
        limit: match reached.limit {
            Limit::ToolCalls => "tool_calls",
            Limit::Stalled => "stalled",
            Limit::Repeated => "repeated",
            Limit::Time => "time",
            Limit::Tokens => "tokens",
            Limit::Cost => "cost",
            Limit::RunCost => "run_cost",
            Limit::Budget => "budget",
            Limit::Context => "context",
            Limit::Window => "window",
        },
        allowed: reached.allowed,
        used: reached.used,
    }
}

/// What the build of `card` may use beyond `limits`, the user's own.
fn raises(card: &Plan, limits: Limits) -> Option<RaisesView> {
    if card.state != PlanState::Proposed {
        return None;
    }
    let build = limits.for_plan(&card.proposed);
    let raises = RaisesView {
        calls: card.proposed.calls_needed(),
        tool_calls: (build.tool_calls > limits.tool_calls).then_some(build.tool_calls),
        tokens: (build.tokens > limits.tokens).then_some(build.tokens),
    };
    (raises.tool_calls.is_some() || raises.tokens.is_some()).then_some(raises)
}

fn plan(card: &Plan, chat: &Conversation) -> PlanView {
    // A plan is plain data; it serialises.
    let json = |p| serde_json::to_value(p).unwrap_or_default();
    PlanView {
        reply: card.reply,
        state: match card.state {
            PlanState::Proposed => "proposed",
            PlanState::SetAside => "set_aside",
            PlanState::Building => "building",
            PlanState::Running => "running",
            PlanState::Review => "review",
            PlanState::Accepted => "accepted",
            PlanState::Rejected => "rejected",
            PlanState::Unchanged => "unchanged",
            PlanState::Stopped => "stopped",
            PlanState::Lost => "lost",
        },
        proposed: json(&card.proposed),
        approved: card.approved.as_ref().map(json),
        raises: raises(card, chat.limits()),
        picks: (card.state == PlanState::Proposed).then(|| run::picks(chat, card.current())),
        verdict: card.result(),
        pause: card.pause.as_ref().map(run::why),
        limit: card.pause.as_ref().and_then(paused),
        corrections: corrections(card),
        rounds: card.rounds,
        seen: card.seen,
        ended: card.ended,
    }
}

/// The corrections the user decides on, or did. A build that goes on can
/// still mend the part instead, so its card has none yet.
fn corrections(card: &Plan) -> Vec<CorrectionView> {
    let (PlanState::Review | PlanState::Accepted | PlanState::Rejected | PlanState::Lost) =
        card.state
    else {
        return Vec::new();
    };
    let planned = card.approved.as_ref().unwrap_or(&card.proposed);
    let was = card.verdict.iter().flat_map(|verdict| &verdict.checks);
    let json = |check| serde_json::to_value(check).unwrap_or_default();
    card.corrections
        .iter()
        .filter_map(|correction| {
            let own = planned
                .assertions
                .iter()
                .find(|check| check.id.as_str() == correction.id())?;
            Some(CorrectionView {
                planned: json(own),
                was: was.clone().find(|c| c.id == correction.id())?.clone(),
                corrected: json(&correction.check),
                now: correction.measured.clone(),
                reason: correction.reason.clone(),
                accepted: correction.accepted,
            })
        })
        .collect()
}

/// The project plan `planned` with what `input` proposes, as the card shows
/// it and as accepting it unchanged keeps it. The plan may have changed
/// since: what the proposal names and is gone by now is left out.
pub fn proposed(planned: &ProjectPlan, input: &ProposalInput) -> ProjectPlan {
    let mut plan = acw_tools::project_plan::merged(planned, input);
    plan.prune();
    plan
}

fn proposal(card: &Proposal, planned: Option<&ProjectPlan>) -> ProposalView {
    let waits = card.state == ProposalState::Proposed;
    ProposalView {
        reply: card.reply,
        state: match card.state {
            ProposalState::Proposed => "proposed",
            ProposalState::SetAside => "set_aside",
            ProposalState::Accepted => "accepted",
            ProposalState::Declined => "declined",
        },
        edited: card.edited,
        entries: card.input.items.as_ref().map_or(0, |items| items.len()),
        questions: card.input.questions.as_ref().map_or(0, |list| list.len()),
        plan: planned
            .filter(|_| waits)
            .map(|planned| proposed(planned, &card.input)),
    }
}

fn offers(chat: &Conversation) -> Vec<OfferView> {
    let elsewhere = chat.origin() != Origin::Own;
    let view = |(at, offer): (usize, &Offer)| OfferView {
        at,
        reply: offer.reply,
        state: match offer.state {
            OfferState::Offered => "offered",
            OfferState::Kept => "kept",
            OfferState::Declined => "declined",
        },
        decision: offer.decision.clone(),
        why: offer.why.clone(),
        replaces: offer.replaces.clone(),
        outside: offer.outside || elsewhere,
    };
    chat.offers().iter().enumerate().map(view).collect()
}

pub(crate) fn answer(given: &Answer) -> AnswerView {
    AnswerView {
        question: given.question.clone(),
        answer: given.answer.clone(),
        default: given.default,
    }
}

pub(crate) fn question(item: &Question) -> QuestionView {
    QuestionView {
        question: item.question.clone(),
        default: item.default.clone(),
        options: item.options.clone(),
        planned: item.planned.is_some(),
    }
}

fn message(entry: &Entry) -> MessageView {
    MessageView {
        id: entry.id,
        role: match entry.role {
            Role::User => "user",
            Role::Assistant => "assistant",
        },
        text: entry.text.clone(),
        images: entry.images.iter().map(image).collect(),
        selection: entry
            .selection
            .iter()
            .map(|s| SelectedView {
                part: s.part.clone(),
                kind: s.kind.clone(),
                reference: s.reference.clone(),
            })
            .collect(),
        state: match entry.state {
            State::Done => "done",
            State::Streaming => "streaming",
            State::CutOff => "cut_off",
            State::Stopped => "stopped",
            State::Failed => "failed",
            State::Retried => "retried",
            State::Limit => "limit",
            State::Interrupted => "interrupted",
        },
        error: entry
            .error
            .as_ref()
            .map(|e| Failure::new(e.code(), e.to_string())),
        retry: entry.retry.map(|retry| RetryView {
            number: retry.number,
            of: retry.of,
            wait_s: retry.wait_s,
        }),
        calls: entry.calls.iter().map(call).collect(),
        answers: entry.answers.iter().map(answer).collect(),
        approval: entry.approval.as_ref().map(|a| ApprovalView {
            plan: a.plan,
            edited: a.edited,
        }),
        verdict: entry.verdict.clone(),
        looked: entry.looked.clone(),
        taken_back: entry.taken_back,
        limit: entry.limit.as_ref().map(reached),
        thought: entry.thought,
        // The conversation names it by its provider and id.
        model: entry.model.as_deref().map(|named| {
            let id = named.split_once('/').map_or(named, |(_, id)| id);
            id.to_string()
        }),
        by: entry.by.clone(),
        stage: entry.stage,
        asks_stages: entry.asks_stages,
        facts: entry.facts.clone(),
        goes_on: entry.goes_on,
    }
}

fn call(called: &Called) -> CallView {
    let (state, code, detail) = match &called.ran {
        Ran::Answered(_) if called.ok() => ("ok", None, None),
        Ran::Answered(envelope) => (
            "failed",
            envelope["error"]["code"].as_str().map(str::to_string),
            envelope["error"]["message"].as_str().map(str::to_string),
        ),
        Ran::NotRun(why) => ("not_run", None, Some(why.clone())),
    };
    let error = match &called.ran {
        Ran::Answered(envelope) if !called.ok() => &envelope["error"],
        _ => &Value::Null,
    };
    let named = |key: &str| error[key].as_str().map(str::to_string);
    let place = PlaceView {
        part: named("part"),
        feature: named("feature"),
        reference: named("reference"),
    };
    let fixes = error["fixes"].as_array().into_iter().flatten().map(|fix| {
        let mut fix = fix.clone();
        // The calls are the model's to make; the window names the fix.
        if let Some(fields) = fix.as_object_mut() {
            fields.remove("calls");
            fields.remove("label");
        }
        fix
    });
    CallView {
        id: called.call.id.clone(),
        tool: called.call.name.clone(),
        input: called.call.input.clone(),
        state,
        code,
        detail,
        place: (place.part.is_some() || place.feature.is_some()).then_some(place),
        fixes: fixes.collect(),
    }
}

fn image(attached: &Attached) -> ImageView {
    ImageView {
        id: attached.id,
        name: attached.name.clone(),
        media_type: attached.media_type.mime(),
        bytes: attached.bytes,
        kept: attached.image.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use acw_gateway::ToolCall;
    use serde_json::json;

    use super::*;

    fn called(envelope: Value) -> CallView {
        call(&Called {
            call: ToolCall {
                id: "a".into(),
                name: "set_feature".into(),
                input: json!({}),
            },
            ran: Ran::Answered(envelope),
            check: None,
            quotes_outside_text: false,
        })
    }

    #[test]
    fn a_failed_call_shows_its_place_and_the_fixes_as_data() {
        let sizes = json!([{ "part": "box", "feature": "rounds", "field": "radius",
                             "was_mm": 20.0, "value_mm": 11.5 }]);
        let view = called(json!({ "ok": false, "error": {
            "code": "KERNEL_FAILED", "message": "too large", "part": "box", "feature": "rounds",
            "fixes": [{
                "label": "Set rounds's radius to 11.5 mm instead of 20 mm",
                "kind": "smaller", "sizes": sizes, "change": "corrected",
                "calls": [{ "tool": "set_feature", "input": {} }],
            }],
        }}));
        let place = view.place.unwrap();
        assert_eq!(place.part.as_deref(), Some("box"));
        assert_eq!(place.feature.as_deref(), Some("rounds"));
        assert_eq!(place.reference, None);
        // The window words the fix, and only the model makes its calls.
        assert_eq!(
            view.fixes,
            [json!({ "kind": "smaller", "sizes": sizes, "change": "corrected" })]
        );
    }

    #[test]
    fn a_call_that_worked_or_names_no_part_has_no_place() {
        for envelope in [
            json!({ "ok": true, "measure": {} }),
            json!({ "ok": false, "error": { "code": "DENIED", "message": "no", "fixes": [] } }),
        ] {
            let view = called(envelope);
            assert!(view.place.is_none() && view.fixes.is_empty(), "{view:?}");
        }
    }
}

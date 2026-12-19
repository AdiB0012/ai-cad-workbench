//! The assistant panel's conversation as the window shows it (F-200), and
//! the pieces of a reply as they stream (F-309). The core owns the
//! conversation (AD-01): the window sends a message, and gets the
//! conversation back in a patch and each piece of the reply as an event.

use acw_agent::{Attached, Called, Conversation, Entry, Question, Ran, State};
use acw_gateway::Role;
use serde::Serialize;
use serde_json::Value;

use crate::selection::{Kind, Selected};
use crate::workbench::Failure;

/// The event that carries each piece of a reply (architecture, "Talking to
/// the core").
pub const AGENT_STREAM: &str = "agent:stream";

/// The conversation slice.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ChatView {
    /// The connected model's name, or `None` while no model is connected.
    pub model: Option<String>,
    pub messages: Vec<MessageView>,
    /// The images attached to the next message.
    pub draft: Vec<ImageView>,
    /// The reply under way: its message's id.
    pub turn: Option<u64>,
    /// The model's questions, while they wait for the user's answers
    /// (F-203).
    pub questions: Option<QuestionsView>,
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
    /// `done`, `streaming`, `cut_off`, `stopped`, `failed` or
    /// `step_limit`.
    pub state: &'static str,
    /// Why a reply failed.
    pub error: Option<Failure>,
    /// The reply's tool calls, in order (F-202).
    pub calls: Vec<CallView>,
    /// The user's answers to the model's questions (F-203).
    pub answers: Vec<AnswerView>,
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
}

/// An attached image: the window shows its name, not its pixels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImageView {
    pub id: u64,
    pub name: String,
    pub media_type: &'static str,
    pub bytes: usize,
}

/// A selected thing as a message carried it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SelectedView {
    pub part: String,
    pub kind: String,
    pub reference: Option<Value>,
}

/// One piece of a reply's text. `seq` counts the turn's pieces from 0, so
/// the window can tell whether it missed one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Piece {
    pub turn: u64,
    pub seq: u64,
    pub text: String,
}

/// The selection as the conversation takes it.
pub fn to_agent(selected: &Selected) -> acw_agent::Selected {
    let kind = match selected.kind {
        Kind::Face => "face",
        Kind::Edge => "edge",
        Kind::Part => "part",
    };
    acw_agent::Selected {
        part: selected.part.clone(),
        kind: kind.to_string(),
        reference: selected.reference.clone(),
    }
}

/// The slice for `chat`, with the connected model's name.
pub fn view(chat: &Conversation, model: Option<&str>) -> ChatView {
    ChatView {
        model: model.map(str::to_string),
        messages: chat.entries().iter().map(message).collect(),
        draft: chat.draft().iter().map(image).collect(),
        turn: chat.turn(),
        questions: chat.questions().map(|q| QuestionsView {
            reply: q.reply,
            items: q.items.iter().map(question).collect(),
        }),
    }
}

fn question(item: &Question) -> QuestionView {
    QuestionView {
        question: item.question.clone(),
        default: item.default.clone(),
        options: item.options.clone(),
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
            State::StepLimit => "step_limit",
        },
        error: entry
            .error
            .as_ref()
            .map(|e| Failure::new(e.code(), e.to_string())),
        calls: entry.calls.iter().map(call).collect(),
        answers: entry
            .answers
            .iter()
            .map(|a| AnswerView {
                question: a.question.clone(),
                answer: a.answer.clone(),
                default: a.default,
            })
            .collect(),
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
    CallView {
        id: called.call.id.clone(),
        tool: called.call.name.clone(),
        input: called.call.input.clone(),
        state,
        code,
        detail,
    }
}

fn image(attached: &Attached) -> ImageView {
    ImageView {
        id: attached.id,
        name: attached.name.clone(),
        media_type: attached.image.media_type.mime(),
        bytes: attached.image.bytes.len(),
    }
}

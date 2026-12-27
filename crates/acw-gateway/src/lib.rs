//! The model gateway: one trait for every provider (docs/architecture.md,
//! "AI agent and model gateway", "Gateway"; F-300, F-309).
//!
//! A provider streams its reply: each piece of text goes to a sink as it
//! arrives, and the call ends with the [`Reply`]. A reply is cancelled by
//! dropping its future, which stops the provider's stream at once (F-309).
//!
//! A request can offer the model tools ([`ToolDef`]). The model calls them
//! in its reply ([`ToolCall`]), and the agent answers each call in the
//! next message ([`ToolResult`]). What a provider needs back unchanged,
//! such as Claude's thinking blocks, rides along as an [`Opaque`] part that
//! only that provider reads (F-202).
//!
//! The R1 adapters reach real models through `acw-net`, so local-only
//! mode and the connection log cover every request (AD-07, AD-08):
//! [`Anthropic`] for the Messages API, and [`OpenAiCompatible`] for OpenAI,
//! OpenRouter, Ollama, LM Studio, llama.cpp server and vLLM (F-300). Each
//! reads its API key from the OS keychain at the moment of use (F-306).
//! [`ClaudeCode`] reaches Claude on the user's own plan through the Claude
//! Code they installed; that program makes its own connection, which the
//! connection log records for each reply (F-313, AD-22). It takes the
//! tools of a request over an MCP server the adapter starts, and waits for
//! their results between two replies of a turn (AD-23); [`Provider::end_turn`]
//! ends it.
//! Each provider also says what its model can do ([`Capabilities`]):
//! tool calling, image input, structured output, streaming, thinking and
//! its token limits, as far as the provider can detect them (F-302).
//! The `testing` feature adds a provider that answers from a script.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use serde_json::Value;

pub mod anthropic;
pub mod capabilities;
pub mod claude_code;
mod http;
pub mod openai;
pub mod price;
mod sse;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use anthropic::Anthropic;
pub use capabilities::{Abilities, Capabilities, Detection, Source};
pub use claude_code::ClaudeCode;
pub use http::{IDLE_TIMEOUT, Keys};
pub use openai::OpenAiCompatible;
pub use price::Price;

/// What a provider's `chat` call returns: the reply, once it has ended.
pub type Chat<'a> = Pin<Box<dyn Future<Output = Result<Reply, GatewayError>> + Send + 'a>>;

/// What a provider's `capabilities` call returns: what detection found.
pub type Detect<'a> = Pin<Box<dyn Future<Output = Result<Detection, GatewayError>> + Send + 'a>>;

/// Where a provider sends each piece of the reply as it arrives.
pub type Sink<'a> = dyn FnMut(Piece<'_>) + Send + 'a;

/// A piece of a reply as it streams.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece<'a> {
    /// A piece of the reply's text.
    Text(&'a str),
    /// The model is thinking: it streams reasoning that the reply's text
    /// does not hold. Sent when it starts to reason, and again when it
    /// reasons after more text; not for each piece of the reasoning.
    Thinking,
}

impl<'a> Piece<'a> {
    /// The piece's text: none for thinking.
    pub fn text(self) -> &'a str {
        match self {
            Self::Text(text) => text,
            Self::Thinking => "",
        }
    }
}

/// One model, reached through one provider.
pub trait Provider: Send + Sync {
    /// The model's name, as the assistant panel shows it.
    fn model(&self) -> &str;

    /// Streams the reply to `request`. Each piece of text goes to `sink` in
    /// order; the pieces together are the reply's text. Dropping the future
    /// cancels the reply.
    fn chat<'a>(&'a self, request: &'a ChatRequest, sink: &'a mut Sink<'_>) -> Chat<'a>;

    /// The turn has ended, or waits for the user: no request brings the
    /// results of the last reply's calls. A provider that keeps something
    /// running for them between two replies stops it now (F-309). Most
    /// keep nothing.
    fn end_turn(&self) {}

    /// What the model can do, as far as the provider can tell (F-302).
    fn capabilities(&self) -> Detect<'_>;

    /// As [`Provider::capabilities`], for a model about to be used: a server
    /// that says the context window only of a loaded model loads it first
    /// (F-307). That may take as long as a reply; dropping the future stops
    /// it.
    fn load(&self) -> Detect<'_> {
        self.capabilities()
    }

    /// Whether the provider has tried again by itself before it reports a
    /// failure, so that asking it once more helps nobody.
    fn tries_again(&self) -> bool {
        false
    }
}

/// Who wrote a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

/// A piece of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Text(String),
    Image(Image),
    /// A call the model made: in an assistant message.
    ToolCall(ToolCall),
    /// The answer to a call: in the user message after the call's.
    ToolResult(ToolResult),
    /// A piece the provider that wrote it needs back unchanged, such as a
    /// thinking block. Every other provider leaves it out.
    Opaque(Opaque),
}

/// A tool the request offers the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolDef {
    /// The name the model calls it by.
    pub name: String,
    /// What it does, for the model.
    pub description: String,
    /// The JSON Schema of its input: an object.
    pub input_schema: Value,
}

/// A call the model made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    /// The provider's id for the call; its result names it.
    pub id: String,
    /// The tool's name.
    pub name: String,
    /// The input the model gave. A model that wrote no valid JSON gives
    /// the text it wrote, as a string, so the tool can refuse it and the
    /// model can try again.
    pub input: Value,
}

/// The answer to a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolResult {
    /// The id of the call it answers.
    pub call_id: String,
    /// What the model reads: the tool's result, as JSON text.
    pub content: String,
    /// The call failed: the content says why.
    pub is_error: bool,
}

/// A piece of a reply that only its provider reads, kept as that provider
/// gave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opaque {
    /// The provider that wrote it, as its adapter names itself, such as
    /// `anthropic`.
    pub provider: String,
    pub data: Value,
}

/// An image as providers take it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub media_type: MediaType,
    /// The file's bytes, shared: a conversation sends its images again
    /// with every message.
    pub bytes: Arc<[u8]>,
}

/// The image formats every R1 provider takes (F-300).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaType {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl MediaType {
    /// The format the bytes start with, or `None` for any other file. The
    /// file's name is not asked: its contents decide.
    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            Some(Self::Jpeg)
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            Some(Self::Gif)
        } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
            Some(Self::Webp)
        } else {
            None
        }
    }

    /// The MIME type, as providers name it.
    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
        }
    }

    /// The format with this MIME type.
    pub fn named(mime: &str) -> Option<Self> {
        [Self::Png, Self::Jpeg, Self::Gif, Self::Webp]
            .into_iter()
            .find(|format| format.mime() == mime)
    }
}

/// One message of the conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub role: Role,
    pub parts: Vec<Part>,
}

/// What a `chat` call sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatRequest {
    /// The instructions that come before the conversation.
    pub system: String,
    /// The conversation, oldest first. It starts and ends with the user,
    /// and the roles take turns.
    pub messages: Vec<Message>,
    /// The most tokens the reply may take.
    pub max_tokens: u32,
    /// The tools the model may call; none for a plain chat.
    pub tools: Vec<ToolDef>,
}

/// Why a reply ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stop {
    /// The model ended its reply.
    #[default]
    End,
    /// The reply reached `max_tokens`. A tool call it holds may be cut
    /// off, so none of its calls is run.
    MaxTokens,
    /// The model called tools and waits for their results.
    ToolUse,
}

/// Tokens a call used, as the provider reports them (F-305).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Usage {
    /// Every input token of the request, whether the provider read it from
    /// its prompt cache, wrote it there or neither.
    pub input_tokens: u64,
    /// Those of `input_tokens` that came from the provider's prompt cache.
    /// An adapter fills this only where its provider prices them apart.
    pub cache_read_tokens: u64,
    /// Those of `input_tokens` the provider wrote to its prompt cache.
    pub cache_write_tokens: u64,
    pub output_tokens: u64,
}

/// How a reply ended, and what it said.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reply {
    pub stop: Stop,
    pub usage: Usage,
    /// The reply's text, tool calls and opaque pieces, in the order the
    /// model gave them. Its text parts together are the text the sink got.
    pub content: Vec<Part>,
    /// The model reasoned before or between its answers, whether or not
    /// the reasoning came back: it counts against the token limit.
    pub thought: bool,
}

impl Reply {
    /// The calls the reply holds, in order.
    pub fn calls(&self) -> impl Iterator<Item = &ToolCall> {
        self.content.iter().filter_map(|part| match part {
            Part::ToolCall(call) => Some(call),
            _ => None,
        })
    }
}

/// Why a `chat` call failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GatewayError {
    /// The provider could not be reached: no connection, a refused
    /// connection or no answer in time.
    Network(String),
    /// The provider answered with an error: its HTTP status and message.
    Provider { status: u16, message: String },
    /// The provider's answer could not be read.
    Protocol(String),
    /// The model wrote a tool call that nobody can read, such as one that
    /// is no valid JSON. The reply is lost, and none of its calls ran. `why`
    /// says what was wrong with it, and `usage` holds the tokens the
    /// provider reported for it all the same, and bills (F-305).
    BadCall { why: String, usage: Usage },
    /// The request is longer than the model's context window (F-307).
    /// `window` is the one the server runs the model with now, in tokens,
    /// where it says so.
    TooLong {
        message: String,
        window: Option<u32>,
    },
    /// The model is not set up to be reached: no API key, or an address
    /// that cannot be used. Nothing was sent.
    Setup(String),
    /// The program from outside that did the work disconnected from the app:
    /// its name (F-310).
    Left(String),
}

impl GatewayError {
    /// The code the window names the failure by.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Network(_) => "model_unreachable",
            Self::Provider { .. } => "model_refused",
            Self::Protocol(_) => "model_garbled",
            Self::BadCall { .. } => "model_bad_call",
            Self::TooLong { .. } => "model_too_long",
            Self::Setup(_) => "model_setup",
            Self::Left(_) => "program_left",
        }
    }
}

impl fmt::Display for GatewayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network(detail) => write!(f, "the model could not be reached: {detail}"),
            Self::Provider { status, message } => {
                write!(f, "the model refused the request ({status}): {message}")
            }
            Self::Protocol(detail) => write!(f, "the model's answer could not be read: {detail}"),
            Self::BadCall { why, .. } => {
                write!(f, "the model wrote a tool call that cannot be read: {why}")
            }
            Self::TooLong { message, .. } => write!(
                f,
                "the request is longer than the model's context window: {message}"
            ),
            Self::Setup(detail) => write!(f, "the model is not set up: {detail}"),
            Self::Left(program) => write!(f, "{program} disconnected from the app"),
        }
    }
}

impl std::error::Error for GatewayError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_is_known_by_its_first_bytes_not_its_name() {
        assert_eq!(
            MediaType::sniff(b"\x89PNG\r\n\x1a\n...."),
            Some(MediaType::Png)
        );
        assert_eq!(
            MediaType::sniff(&[0xff, 0xd8, 0xff, 0xe0]),
            Some(MediaType::Jpeg)
        );
        assert_eq!(MediaType::sniff(b"GIF89a..."), Some(MediaType::Gif));
        assert_eq!(
            MediaType::sniff(b"RIFF\x10\0\0\0WEBPVP8 "),
            Some(MediaType::Webp)
        );
        // A RIFF file that is not WebP, such as a WAV, is no image.
        assert_eq!(MediaType::sniff(b"RIFF\x10\0\0\0WAVEfmt "), None);
        assert_eq!(MediaType::sniff(b"<svg xmlns="), None);
        assert_eq!(MediaType::sniff(b""), None);
        assert_eq!(MediaType::Webp.mime(), "image/webp");
    }

    #[test]
    fn each_failure_has_a_code_and_says_what_happened() {
        let refused = GatewayError::Provider {
            status: 429,
            message: "rate limited".into(),
        };
        assert_eq!(refused.code(), "model_refused");
        assert_eq!(
            refused.to_string(),
            "the model refused the request (429): rate limited"
        );
        assert_eq!(
            GatewayError::Network("timed out".into()).code(),
            "model_unreachable"
        );
        assert_eq!(GatewayError::Protocol("bad".into()).code(), "model_garbled");
        let bad = GatewayError::BadCall {
            why: "bad".into(),
            usage: Usage::default(),
        };
        assert_eq!(bad.code(), "model_bad_call");
        let long = GatewayError::TooLong {
            message: "too long".into(),
            window: Some(4096),
        };
        assert_eq!(long.code(), "model_too_long");
        let setup = GatewayError::Setup("no API key".into());
        assert_eq!(setup.code(), "model_setup");
        assert_eq!(setup.to_string(), "the model is not set up: no API key");
    }
}

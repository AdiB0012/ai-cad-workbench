//! The Anthropic Messages API (F-300, AD-07): a streaming request to
//! `/v1/messages`, read as server-sent events.
//!
//! The request carries the model, the token limit, the instructions, the
//! tools and the conversation, and nothing the provider may reject on some
//! models: no sampling settings, no thinking settings and no effort. So a
//! model thinks as much as it does by default, which is less on Sonnet 5.6
//! (`medium`) than on Sonnet 5.5 (`high`).
//!
//! A model that thinks by default streams thinking blocks. They come back
//! in the reply as [`Opaque`] parts, exactly as the API gave them, with
//! their signatures, and go back unchanged in later requests: the API
//! needs them during a tool loop, and checks that nothing before a block
//! changed since the model wrote it. They carry no text the window shows.
//!
//! A tool call is a `tool_use` block, its result a `tool_result` block at
//! the start of the next user message, as the API asks.
//!
//! What a model can do comes from the Models API (`GET /v1/models/{id}`),
//! which names its context window, its reply limit, and whether it reads
//! images, keeps to a schema and thinks (F-302). Without a key, or when
//! the API cannot be reached, the app's own list of Claude models stands
//! in for the models it names.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use acw_net::{Header, Net};
use base64::Engine;
use serde_json::{Value, json};

use crate::capabilities::{self, Capabilities, Detection, Source};
use crate::http::{self, Flow, Keys};
use crate::{
    Chat, ChatRequest, Detect, GatewayError, Opaque, Part, Piece, Provider, Reply, Role, Sink,
    Stop, ToolCall, ToolDef, Usage,
};

/// The provider's name, as the keychain files its key and the connection
/// log names its requests.
pub const PROVIDER: &str = "anthropic";

/// Where the API lives.
pub const BASE_URL: &str = "https://api.anthropic.com";

/// The API version every request names.
pub const API_VERSION: &str = "2026-10-21";

/// The keywords the API refuses at the top of a tool's `input_schema`.
const TOP_LEVEL_REFUSED: [&str; 3] = ["allOf", "anyOf", "oneOf"];

/// A tool as the API takes it. The API refuses `allOf`, `anyOf` and
/// `oneOf` at the top of an input schema, so they move out of the schema
/// and into the description, as JSON, where the model still reads the
/// rule. Every other part of the schema goes as it is. The rules still
/// hold: before a tool runs, the core reads the input into the tool's
/// typed input and the tool's own validation checks the same rules
/// (`add_hole` and `add_pattern` among them).
pub fn tool_json(tool: &ToolDef) -> Value {
    let mut schema = tool.input_schema.clone();
    let mut moved = serde_json::Map::new();
    if let Some(top) = schema.as_object_mut() {
        for keyword in TOP_LEVEL_REFUSED {
            if let Some(rule) = top.remove(keyword) {
                moved.insert(keyword.to_string(), rule);
            }
        }
    }
    let description = if moved.is_empty() {
        tool.description.clone()
    } else {
        format!(
            "{}\n\nThe input must also follow these JSON Schema rules: {}",
            tool.description,
            Value::Object(moved)
        )
    };
    json!({
        "name": tool.name,
        "description": description,
        "input_schema": schema,
    })
}

/// The model the settings start with. Sonnet, not Opus: it costs half as
/// much and is enough for the agent's steps; Opus is one pick away in the
/// model menu (the owner's choice, ACW-81).
pub const DEFAULT_MODEL: &str = "claude-sonnet-5-5";

/// The Claude models the model picker offers, by id and name: the default
/// first, then the newest of each line, then the ones before them. Both
/// Claude adapters take these ids (F-300, F-313); the settings take any
/// other the user names.
pub const MODELS: &[(&str, &str)] = &[
    ("claude-sonnet-5-5", "Sonnet 5.5"),
    ("claude-sonnet-5-6", "Sonnet 5.6"),
    ("claude-opus-5-6", "Opus 5.6"),
    ("claude-haiku-5-5", "Haiku 5.5"),
    ("claude-fable-5-2", "Fable 5.2"),
    ("claude-opus-5-5", "Opus 5.5"),
];

/// The models of [`MODELS`] that Anthropic serves only while it may keep
/// their requests and replies for 30 days ("Covered Models" in
/// <https://platform.claude.com/docs/en/manage-claude/api-and-data-retention>,
/// read on 2026-12-23). An organization with zero data retention allows
/// that for a workspace, or has Anthropic's approval to use them without it;
/// otherwise the API refuses them.
const RETAINED: &[&str] = &["claude-opus-5-6", "claude-fable-5-2"];

/// Whether Anthropic keeps the requests to `model`, and its replies, for 30
/// days, unless it approved the organization to use the model without that.
pub fn retained(model: &str) -> bool {
    RETAINED.contains(&model)
}

/// What the Claude models the app knows can do, by id: the context window
/// and the reply limit in tokens (Anthropic's model list, December 2026).
/// Every one calls tools, reads images, keeps to a schema and thinks. The
/// Models API answers for any other, given a key.
const KNOWN: &[(&str, u32, u32)] = &[
    ("claude-fable-5-2", 1_000_000, 128_000),
    ("claude-fable-5-1", 1_000_000, 128_000),
    ("claude-fable-5", 1_000_000, 128_000),
    ("claude-opus-5-6", 1_000_000, 128_000),
    ("claude-opus-5-5", 1_000_000, 128_000),
    ("claude-opus-5", 1_000_000, 128_000),
    ("claude-opus-4-8", 1_000_000, 128_000),
    ("claude-opus-4-7", 1_000_000, 128_000),
    ("claude-opus-4-6", 1_000_000, 128_000),
    ("claude-sonnet-5-6", 1_000_000, 128_000),
    ("claude-sonnet-5-5", 1_000_000, 128_000),
    ("claude-sonnet-5", 1_000_000, 128_000),
    ("claude-sonnet-4-6", 1_000_000, 128_000),
    ("claude-haiku-5-5", 1_000_000, 128_000),
    ("claude-haiku-4-5", 200_000, 64_000),
];

/// What the Claude model `model` can do, if the app's list names it.
pub fn known(model: &str) -> Option<Capabilities> {
    KNOWN
        .iter()
        .find(|(id, _, _)| *id == model)
        .map(|&(_, context, output)| Capabilities {
            tools: Some(true),
            images: Some(true),
            structured_output: Some(true),
            streaming: Some(true),
            thinking: Some(true),
            context_tokens: Some(context),
            output_tokens: Some(output),
        })
}

/// What this adapter decides, whatever the user sets: it always streams.
pub const FIXED: Capabilities = Capabilities {
    tools: None,
    images: None,
    structured_output: None,
    streaming: Some(true),
    thinking: None,
    context_tokens: None,
    output_tokens: None,
};

/// What the Models API says of a model: its token limits, and whether it
/// reads images, keeps to a schema and thinks. Every Claude model calls
/// tools and streams.
pub fn from_model(answer: &Value) -> Capabilities {
    let supported = |name: &str| answer["capabilities"][name]["supported"].as_bool();
    Capabilities {
        tools: Some(true),
        images: supported("image_input"),
        structured_output: supported("structured_outputs"),
        streaming: Some(true),
        thinking: supported("thinking"),
        context_tokens: capabilities::tokens(&answer["max_input_tokens"]),
        output_tokens: capabilities::tokens(&answer["max_tokens"]),
    }
}

/// Asks the API to keep the request up to here in its prompt cache for 5
/// minutes, counted from the last request that used it (F-305). A turn's
/// requests follow each other faster than that. The hour the API also
/// offers costs twice the input price to write.
fn cache_mark() -> Value {
    json!({ "type": "ephemeral" })
}

/// One Claude model, reached through the Messages API.
#[derive(Debug, Clone)]
pub struct Anthropic {
    net: Arc<Net>,
    keys: Keys,
    base_url: String,
    model: String,
    wait: Duration,
}

impl Anthropic {
    /// `model` at [`BASE_URL`], with the key `keys` reads.
    pub fn new(net: Arc<Net>, keys: Keys, model: &str) -> Self {
        Self {
            net,
            keys,
            base_url: BASE_URL.to_string(),
            model: model.to_string(),
            wait: http::IDLE_TIMEOUT,
        }
    }

    /// Waits at most `wait` for the answer and for each new piece of it,
    /// in place of [`IDLE_TIMEOUT`](crate::IDLE_TIMEOUT).
    pub fn idle_timeout(mut self, wait: Duration) -> Self {
        self.wait = wait;
        self
    }

    /// The same model at another address, such as a recording's replay
    /// server in the contract tests.
    pub fn at(mut self, base_url: &str) -> Self {
        self.base_url = base_url.trim_end_matches('/').to_string();
        self
    }

    /// Where the requests go.
    pub fn url(&self) -> String {
        format!("{}/v1/messages", self.base_url)
    }

    /// The request's JSON body for `request`.
    pub fn body(&self, request: &ChatRequest) -> Value {
        let messages: Vec<Value> = request
            .messages
            .iter()
            .map(|message| {
                let mut content: Vec<Value> = message.parts.iter().filter_map(block).collect();
                if message.role == Role::User {
                    // The API takes a user message's tool results first.
                    let (results, rest): (Vec<Value>, Vec<Value>) = content
                        .into_iter()
                        .partition(|b| b["type"] == "tool_result");
                    content = results.into_iter().chain(rest).collect();
                }
                json!({ "role": role(message.role), "content": content })
            })
            .collect();
        let mut body = json!({
            "model": self.model,
            "max_tokens": request.max_tokens,
            "messages": messages,
            "stream": true,
            // The conversation up to its last block: a turn's next request
            // starts with all of this one.
            "cache_control": cache_mark(),
        });
        // The API puts the tools before the instructions, so a mark on the
        // instructions covers both. Every request of a phase shares them,
        // also after a cut or a new message changed the conversation.
        if !request.tools.is_empty() {
            let mut tools: Vec<Value> = request.tools.iter().map(tool_json).collect();
            if request.system.is_empty()
                && let Some(last) = tools.last_mut()
            {
                last["cache_control"] = cache_mark();
            }
            body["tools"] = json!(tools);
        }
        if !request.system.is_empty() {
            body["system"] = json!([{
                "type": "text",
                "text": request.system,
                "cache_control": cache_mark(),
            }]);
        }
        body
    }

    /// What the model can do (F-302): the Models API's answer, or the
    /// app's list of Claude models without a key, a connection or an
    /// answer, as when the API is overloaded. A model or a key the API
    /// refuses is a failure; a model that neither knows, without an
    /// answer, has nothing detected.
    pub async fn detect(&self) -> Result<Detection, GatewayError> {
        let listed = || Detection {
            found: known(&self.model).unwrap_or_default(),
            source: known(&self.model).map(|_| Source::ClaudeList),
        };
        let key = match self.keys.read().await {
            Ok(Some(key)) => key,
            Ok(None) | Err(_) => return Ok(listed()),
        };
        let headers = [
            Header::Secret("x-api-key", key.expose()),
            Header::Plain("anthropic-version", API_VERSION),
        ];
        let url = format!("{}/v1/models/{}", self.base_url, path_segment(&self.model));
        let call = http::Call {
            net: &self.net,
            purpose: PROVIDER,
            url: &url,
            key: Some(key.expose()),
            wait: self.wait.min(DETECT_TIMEOUT),
            message_of: error_message,
        };
        match http::get_json(&call, &headers).await {
            Ok(answer) => Ok(Detection {
                found: from_model(&answer),
                source: Some(Source::AnthropicApi),
            }),
            // Anthropic said: it does not know this model, or this key.
            Err(err @ GatewayError::Provider { status, .. }) if !busy(status) => Err(err),
            Err(err) if known(&self.model).is_none() => Err(err),
            // No answer, such as in local-only mode, or one that says
            // nothing of the model, such as overloaded: the list stands in.
            Err(_) => Ok(listed()),
        }
    }

    async fn stream(
        &self,
        request: &ChatRequest,
        sink: &mut Sink<'_>,
    ) -> Result<Reply, GatewayError> {
        let key = self
            .keys
            .read()
            .await
            .map_err(|err| GatewayError::Setup(format!("the key could not be read: {err}")))?
            .ok_or_else(|| {
                GatewayError::Setup(
                    "no API key is saved for Anthropic; save one in the settings, under AI providers"
                        .into(),
                )
            })?;
        let body = serde_json::to_vec(&self.body(request))
            .map_err(|err| GatewayError::Setup(err.to_string()))?;
        let headers = [
            Header::Secret("x-api-key", key.expose()),
            Header::Plain("anthropic-version", API_VERSION),
        ];
        let url = self.url();
        let call = http::Call {
            net: &self.net,
            purpose: PROVIDER,
            url: &url,
            key: Some(key.expose()),
            wait: self.wait,
            message_of: error_message,
        };
        let mut reply = http::open(&call, &headers, body).await?;
        let mut read = Read::default();
        let done = http::read_events(&call, &mut reply, |event| {
            read.event(&event.event, &event.data, sink)
        })
        .await?;
        if !done {
            return Err(http::cut_short());
        }
        Ok(Reply {
            stop: read.stop,
            usage: read.usage,
            thought: read.thought,
            content: read.content()?,
        })
    }
}

/// How long the Models API may take to say what a model can do.
const DETECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Whether an error status says only that the API cannot answer now:
/// too many requests, overloaded, or a fault of its own. It says nothing
/// of the model or the key.
fn busy(status: u16) -> bool {
    status == 429 || status >= 500
}

/// `text` as one segment of a URL's path: every byte but a letter, a digit
/// and `-._~` is percent-encoded, so a model's name cannot leave it.
pub(crate) fn path_segment(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

impl Provider for Anthropic {
    fn model(&self) -> &str {
        &self.model
    }

    fn chat<'a>(&'a self, request: &'a ChatRequest, sink: &'a mut Sink<'_>) -> Chat<'a> {
        http::boxed(self.stream(request, sink))
    }

    fn capabilities(&self) -> Detect<'_> {
        Box::pin(self.detect())
    }
}

/// A part as the API takes it, or `None` for a part it does not get: an
/// empty text, or another provider's opaque piece.
fn block(part: &Part) -> Option<Value> {
    match part {
        // The API refuses an empty text block.
        Part::Text(text) if text.is_empty() => None,
        Part::Text(text) => Some(json!({ "type": "text", "text": text })),
        Part::Image(image) => Some(json!({
            "type": "image",
            "source": {
                "type": "base64",
                "media_type": image.media_type.mime(),
                "data": base64::engine::general_purpose::STANDARD.encode(&image.bytes),
            },
        })),
        Part::ToolCall(call) => Some(json!({
            "type": "tool_use",
            "id": call.id,
            "name": call.name,
            "input": call.input,
        })),
        Part::ToolResult(result) => {
            let mut block = json!({
                "type": "tool_result",
                "tool_use_id": result.call_id,
                "content": result.content,
            });
            if result.is_error {
                block["is_error"] = json!(true);
            }
            Some(block)
        }
        Part::Opaque(opaque) if opaque.provider == PROVIDER => Some(opaque.data.clone()),
        Part::Opaque(_) => None,
    }
}

fn role(role: Role) -> &'static str {
    match role {
        Role::User => "user",
        Role::Assistant => "assistant",
    }
}

/// The message of an error answer: `{"type":"error","error":{"type",
/// "message"}}`.
fn error_message(answer: &Value) -> Option<String> {
    answer["error"]["message"].as_str().map(str::to_string)
}

/// The HTTP status the API gives each error type, for an error that comes
/// inside a stream that started with 200.
fn error_status(kind: &str) -> u16 {
    match kind {
        "invalid_request_error" => 400,
        "authentication_error" => 401,
        "billing_error" => 402,
        "permission_error" => 403,
        "not_found_error" => 404,
        "request_too_large" => 413,
        "rate_limit_error" => 429,
        "timeout_error" => 504,
        "overloaded_error" => 529,
        _ => 500,
    }
}

/// A content block as the stream builds it.
enum Block {
    Text(String),
    /// A tool call; its input arrives as pieces of JSON.
    Tool {
        id: String,
        name: String,
        json: String,
    },
    Thinking {
        thinking: String,
        signature: String,
    },
    /// A block that goes back whole, as it started: `redacted_thinking`.
    Whole(Value),
}

/// What the stream said so far.
#[derive(Default)]
struct Read {
    stop: Stop,
    usage: Usage,
    /// The input tokens that have to do with no cache.
    plain_input: u64,
    /// The content blocks by their index.
    blocks: BTreeMap<u64, Block>,
    /// A thinking block came: the model reasoned.
    thought: bool,
}

impl Read {
    fn event(
        &mut self,
        event: &str,
        data: &str,
        sink: &mut Sink<'_>,
    ) -> Result<Flow, GatewayError> {
        match event {
            "message_start" => {
                let usage = &http::json(data)?["message"]["usage"];
                self.take_usage(usage);
            }
            "content_block_start" => {
                let value = http::json(data)?;
                let index = value["index"].as_u64().unwrap_or(0);
                let start = &value["content_block"];
                let text = |key: &str| start[key].as_str().unwrap_or("").to_string();
                let block = match start["type"].as_str() {
                    Some("text") => Block::Text(text("text")),
                    Some("tool_use") => Block::Tool {
                        id: text("id"),
                        name: text("name"),
                        json: String::new(),
                    },
                    Some("thinking") => Block::Thinking {
                        thinking: text("thinking"),
                        signature: text("signature"),
                    },
                    Some("redacted_thinking") => Block::Whole(start.clone()),
                    // Blocks of features the request does not use.
                    _ => return Ok(Flow::More),
                };
                if matches!(block, Block::Thinking { .. } | Block::Whole(_)) {
                    // The window shows that the model thinks; the text of
                    // the block, if any, is not the reply's.
                    self.thought = true;
                    sink(Piece::Thinking);
                }
                self.blocks.insert(index, block);
            }
            "content_block_delta" => {
                let value = http::json(data)?;
                let index = value["index"].as_u64().unwrap_or(0);
                let delta = &value["delta"];
                let piece = |key: &str| delta[key].as_str().unwrap_or("");
                match delta["type"].as_str() {
                    Some("text_delta") => {
                        let text = piece("text");
                        if !text.is_empty() {
                            sink(Piece::Text(text));
                        }
                        match self
                            .blocks
                            .entry(index)
                            .or_insert(Block::Text(String::new()))
                        {
                            Block::Text(all) => all.push_str(text),
                            _ => return Err(mixed(index)),
                        }
                    }
                    Some("input_json_delta") => match self.blocks.get_mut(&index) {
                        Some(Block::Tool { json, .. }) => json.push_str(piece("partial_json")),
                        _ => return Err(mixed(index)),
                    },
                    Some("thinking_delta") => match self.blocks.get_mut(&index) {
                        Some(Block::Thinking { thinking, .. }) => {
                            thinking.push_str(piece("thinking"));
                        }
                        _ => return Err(mixed(index)),
                    },
                    Some("signature_delta") => match self.blocks.get_mut(&index) {
                        Some(Block::Thinking { signature, .. }) => {
                            signature.push_str(piece("signature"));
                        }
                        _ => return Err(mixed(index)),
                    },
                    // Deltas added later.
                    _ => {}
                }
            }
            "message_delta" => {
                let value = http::json(data)?;
                self.take_usage(&value["usage"]);
                match value["delta"]["stop_reason"].as_str() {
                    Some("max_tokens" | "model_context_window_exceeded") => {
                        self.stop = Stop::MaxTokens;
                    }
                    Some("tool_use") => self.stop = Stop::ToolUse,
                    Some("refusal") => {
                        // The message is cleaned once the stream ends
                        // (`http::read_events`), like every provider message.
                        let category = value["delta"]["stop_details"]["category"]
                            .as_str()
                            .map(|c| format!(" ({c})"))
                            .unwrap_or_default();
                        return Err(GatewayError::Provider {
                            status: 200,
                            message: format!("the model declined to answer{category}"),
                        });
                    }
                    // Its tool calls may be cut short, so none may run.
                    Some(OFF_SCHEMA) => return Err(off_schema()),
                    Some(_) => self.stop = Stop::End,
                    None => {}
                }
            }
            "message_stop" => return Ok(Flow::Done),
            "error" => {
                let value = http::json(data)?;
                let error = &value["error"];
                return Err(GatewayError::Provider {
                    status: error_status(error["type"].as_str().unwrap_or("")),
                    message: error["message"].as_str().unwrap_or("").to_string(),
                });
            }
            // ping, content_block_stop and events added later.
            _ => {}
        }
        Ok(Flow::More)
    }

    /// Takes the counts a usage object gives; the later counts of a
    /// stream are the totals so far. The API's `input_tokens` leaves out
    /// what was read from the cache or written to it.
    fn take_usage(&mut self, usage: &Value) {
        if let Some(plain) = usage["input_tokens"].as_u64() {
            self.plain_input = plain;
        }
        if let Some(read) = usage["cache_read_input_tokens"].as_u64() {
            self.usage.cache_read_tokens = read;
        }
        if let Some(written) = usage["cache_creation_input_tokens"].as_u64() {
            self.usage.cache_write_tokens = written;
        }
        self.usage.input_tokens = self
            .plain_input
            .saturating_add(self.usage.cache_read_tokens)
            .saturating_add(self.usage.cache_write_tokens);
        if let Some(output) = usage["output_tokens"].as_u64() {
            self.usage.output_tokens = output;
        }
    }

    /// The reply's parts, in the order of their blocks. A tool's input that
    /// is not JSON makes the answer unreadable, unless the reply was cut
    /// off at its limit: then the input was cut off too, and it stays as
    /// text. The agent runs no call of a cut-off reply. The reply it was
    /// is lost, but its tokens are billed: the failure names them.
    fn content(self) -> Result<Vec<Part>, GatewayError> {
        let cut_off = self.stop == Stop::MaxTokens;
        let usage = self.usage;
        let mut parts = Vec::new();
        for block in self.blocks.into_values() {
            parts.push(match block {
                Block::Text(text) if text.is_empty() => continue,
                Block::Text(text) => Part::Text(text),
                Block::Tool { id, name, json } => {
                    // A call without input streams no JSON at all.
                    let input = if json.trim().is_empty() {
                        json!({})
                    } else {
                        match serde_json::from_str(&json) {
                            Ok(input) => input,
                            Err(_) if cut_off => Value::String(json),
                            Err(err) => {
                                return Err(GatewayError::BadCall {
                                    why: format!("the input of {name} is not JSON: {err}"),
                                    usage,
                                });
                            }
                        }
                    };
                    Part::ToolCall(ToolCall { id, name, input })
                }
                Block::Thinking {
                    thinking,
                    signature,
                } => opaque(json!({
                    "type": "thinking",
                    "thinking": thinking,
                    "signature": signature,
                })),
                Block::Whole(block) => opaque(block),
            });
        }
        Ok(parts)
    }
}

/// A block this provider reads back.
fn opaque(data: Value) -> Part {
    Part::Opaque(Opaque {
        provider: PROVIDER.to_string(),
        data,
    })
}

/// The stop reason of a reply in which the model could not keep to a schema
/// it was given, as Opus 5.6 and Sonnet 5.6 give it.
pub(crate) const OFF_SCHEMA: &str = "schema_enforcement_failed";

/// The failure a reply that stopped with [`OFF_SCHEMA`] is: nothing of it
/// counts, and the same request may work the next time.
pub(crate) fn off_schema() -> GatewayError {
    GatewayError::Protocol(
        "it does not match the schema the model was given; send the message again".into(),
    )
}

/// A delta for a block of another kind, or for none.
fn mixed(index: u64) -> GatewayError {
    GatewayError::Protocol(format!("a delta does not fit content block {index}"))
}

#[cfg(test)]
mod tests {
    use acw_net::Keychain;
    use acw_net::keychain::testing::MemoryStore;

    use super::*;
    use crate::Message;

    #[test]
    fn a_top_level_schema_rule_moves_into_the_description() {
        let rule = json!([{ "required": ["linear"] }, { "required": ["polar"] }]);
        let tool = ToolDef {
            name: "add_pattern".into(),
            description: "Patterns features.".into(),
            input_schema: json!({
                "type": "object",
                "properties": { "linear": { "type": "object" }, "polar": { "type": "object" } },
                "required": ["features"],
                "oneOf": rule,
                "allOf": [{ "if": {}, "then": {} }],
            }),
        };
        let sent = tool_json(&tool);
        for keyword in TOP_LEVEL_REFUSED {
            assert!(
                sent["input_schema"].get(keyword).is_none(),
                "{keyword} stayed"
            );
        }
        assert_eq!(sent["input_schema"]["required"], json!(["features"]));
        assert_eq!(
            sent["input_schema"]["properties"],
            tool.input_schema["properties"]
        );
        let description = sent["description"].as_str().unwrap();
        assert!(description.starts_with("Patterns features.\n\n"));
        let moved = json!({ "allOf": [{ "if": {}, "then": {} }], "oneOf": rule });
        assert!(description.ends_with(&moved.to_string()), "{description}");
    }

    /// The request body itself, so inlining the raw schema again in
    /// `body()` would fail a test that runs on every commit.
    #[test]
    fn the_request_body_carries_each_tool_in_the_form_the_api_takes() {
        let net = Arc::new(Net::new(true, String::new).unwrap());
        let keys = Keys::new(
            Keychain::with_store(Arc::new(MemoryStore::default())),
            PROVIDER,
        );
        let adapter = Anthropic::new(net, keys, "claude-opus-5-5");
        let body = adapter.body(&ChatRequest {
            system: String::new(),
            messages: vec![Message {
                role: Role::User,
                parts: vec![Part::Text("a".into())],
            }],
            max_tokens: 10,
            tools: vec![ToolDef {
                name: "add_pattern".into(),
                description: "Patterns features.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {},
                    "oneOf": [{ "required": ["linear"] }, { "required": ["polar"] }],
                }),
            }],
        });
        let schema = &body["tools"][0]["input_schema"];
        assert_eq!(schema["type"], "object");
        assert!(schema.get("oneOf").is_none(), "{schema}");
        assert!(
            body["tools"][0]["description"]
                .as_str()
                .unwrap()
                .contains("oneOf")
        );
    }

    /// F-305: the marks follow the part that later requests repeat: the
    /// tools and the instructions, then the conversation.
    #[test]
    fn the_request_asks_the_api_to_cache_what_the_next_one_repeats() {
        let net = Arc::new(Net::new(true, String::new).unwrap());
        let keys = Keys::new(
            Keychain::with_store(Arc::new(MemoryStore::default())),
            PROVIDER,
        );
        let adapter = Anthropic::new(net, keys, "claude-opus-5-5");
        let tool = |name: &str| ToolDef {
            name: name.into(),
            description: String::new(),
            input_schema: json!({ "type": "object" }),
        };
        let mut request = ChatRequest {
            system: "Lengths are in millimetres.".into(),
            messages: vec![Message {
                role: Role::User,
                parts: vec![Part::Text("a".into())],
            }],
            max_tokens: 10,
            tools: vec![tool("measure"), tool("add_hole")],
        };
        let mark = json!({ "type": "ephemeral" });
        let body = adapter.body(&request);
        assert_eq!(body["cache_control"], mark);
        assert_eq!(body["system"][0]["cache_control"], mark);
        assert_eq!(body["tools"][1].get("cache_control"), None);
        // Without instructions, the last tool carries the mark.
        request.system.clear();
        let body = adapter.body(&request);
        assert_eq!(body["tools"][0].get("cache_control"), None);
        assert_eq!(body["tools"][1]["cache_control"], mark);
    }

    #[test]
    fn a_tool_without_such_a_rule_goes_as_it_is() {
        let tool = ToolDef {
            name: "measure".into(),
            description: "Measures.".into(),
            input_schema: json!({ "type": "object", "properties": { "a": { "oneOf": [] } } }),
        };
        assert_eq!(
            tool_json(&tool),
            json!({ "name": "measure", "description": "Measures.", "input_schema": tool.input_schema })
        );
    }

    #[test]
    fn a_request_without_instructions_or_text_leaves_them_out() {
        let net = Arc::new(Net::new(true, String::new).unwrap());
        let keys = Keys::new(
            Keychain::with_store(Arc::new(MemoryStore::default())),
            PROVIDER,
        );
        let adapter = Anthropic::new(net, keys, "claude-opus-5-5").at("http://127.0.0.1:9/");
        assert_eq!(adapter.url(), "http://127.0.0.1:9/v1/messages");
        let body = adapter.body(&ChatRequest {
            system: String::new(),
            messages: vec![Message {
                role: Role::User,
                parts: vec![Part::Text(String::new()), Part::Text("a".into())],
            }],
            max_tokens: 10,
            tools: Vec::new(),
        });
        assert!(body.get("system").is_none());
        assert!(body.get("tools").is_none());
        assert_eq!(
            body["messages"],
            json!([{ "role": "user", "content": [{ "type": "text", "text": "a" }] }])
        );
        assert_eq!(adapter.model(), "claude-opus-5-5");
    }

    #[test]
    fn an_opaque_piece_of_another_provider_stays_behind() {
        let net = Arc::new(Net::new(true, String::new).unwrap());
        let keys = Keys::new(
            Keychain::with_store(Arc::new(MemoryStore::default())),
            PROVIDER,
        );
        let adapter = Anthropic::new(net, keys, "claude-opus-5-5");
        let thinking = json!({ "type": "thinking", "thinking": "", "signature": "MadeUp" });
        let body = adapter.body(&ChatRequest {
            system: String::new(),
            messages: vec![
                Message {
                    role: Role::User,
                    parts: vec![Part::Text("a".into())],
                },
                Message {
                    role: Role::Assistant,
                    parts: vec![
                        Part::Opaque(crate::Opaque {
                            provider: "openai_compatible".into(),
                            data: json!({ "reasoning": "elsewhere" }),
                        }),
                        Part::Opaque(crate::Opaque {
                            provider: PROVIDER.into(),
                            data: thinking.clone(),
                        }),
                        Part::Text("b".into()),
                    ],
                },
            ],
            max_tokens: 10,
            tools: Vec::new(),
        });
        assert_eq!(
            body["messages"][1]["content"],
            json!([thinking, { "type": "text", "text": "b" }])
        );
    }

    #[test]
    fn an_error_in_a_stream_gets_the_status_its_type_has() {
        assert_eq!(error_status("overloaded_error"), 529);
        assert_eq!(error_status("rate_limit_error"), 429);
        assert_eq!(error_status("something_new"), 500);
    }

    #[test]
    fn the_models_api_says_what_a_model_can_do() {
        // Shaped like Anthropic's answer to GET /v1/models/{id}.
        let answer = json!({
            "id": "claude-sonnet-5-5",
            "display_name": "Claude Sonnet 5.5",
            "max_input_tokens": 1_000_000,
            "max_tokens": 128_000,
            "capabilities": {
                "image_input": { "supported": true },
                "structured_outputs": { "supported": false },
                "thinking": { "supported": true, "types": { "adaptive": { "supported": true } } }
            }
        });
        let found = from_model(&answer);
        assert_eq!(found.tools, Some(true));
        assert_eq!(found.images, Some(true));
        assert_eq!(found.structured_output, Some(false));
        assert_eq!(found.streaming, Some(true));
        assert_eq!(found.thinking, Some(true));
        assert_eq!(found.context_tokens, Some(1_000_000));
        assert_eq!(found.output_tokens, Some(128_000));
        // An answer without capabilities leaves them open.
        let bare = from_model(&json!({ "id": "claude-new" }));
        assert_eq!((bare.images, bare.context_tokens), (None, None));
    }

    #[test]
    fn the_app_knows_the_claude_models_it_offers() {
        for (id, _) in MODELS {
            let known = known(id).unwrap_or_else(|| panic!("{id} is not in the list"));
            assert_eq!(known.tools, Some(true), "{id}");
            assert_eq!(known.images, Some(true), "{id}");
            assert_eq!(known.context_tokens, Some(1_000_000), "{id}");
        }
        assert_eq!(MODELS[0].0, DEFAULT_MODEL, "the default comes first");
        for id in RETAINED {
            assert!(
                MODELS.iter().any(|(offered, _)| offered == id),
                "{id} is not in the menu"
            );
        }
        assert!(retained("claude-opus-5-6") && !retained("claude-sonnet-5-6"));
        assert_eq!(
            known("claude-haiku-4-5").and_then(|k| k.output_tokens),
            Some(64_000)
        );
        assert_eq!(known("claude-unknown"), None);
        assert_eq!(FIXED.streaming, Some(true));
    }

    #[test]
    fn a_model_s_name_stays_one_segment_of_the_path() {
        assert_eq!(path_segment("claude-opus-5-5"), "claude-opus-5-5");
        assert_eq!(path_segment("a/b?c#d e"), "a%2Fb%3Fc%23d%20e");
        assert_eq!(path_segment("ü"), "%C3%BC");
    }

    #[test]
    fn without_a_key_the_list_says_what_a_model_can_do() {
        let net = Arc::new(Net::new(true, String::new).unwrap());
        let keys = Keys::new(
            Keychain::with_store(Arc::new(MemoryStore::default())),
            PROVIDER,
        );
        let run = |model: &str| {
            let adapter = Anthropic::new(Arc::clone(&net), keys.clone(), model);
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(adapter.detect())
        };
        let listed = run("claude-opus-5-5").unwrap();
        assert_eq!(listed.source, Some(Source::ClaudeList));
        assert_eq!(listed.found.output_tokens, Some(128_000));
        let unknown = run("claude-unknown").unwrap();
        assert_eq!(unknown, Detection::default());
        assert!(net.log().connections.is_empty(), "nothing went out");
    }
}

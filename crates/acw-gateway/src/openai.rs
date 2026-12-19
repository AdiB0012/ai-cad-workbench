//! One adapter for every server that speaks OpenAI's chat completions:
//! OpenAI, OpenRouter, Ollama, LM Studio, llama.cpp server and vLLM
//! (F-300, AD-07).
//!
//! The request is the part of the API all of them take: the model, the
//! messages, a token limit and `stream`, with `stream_options` asking for
//! the token counts, and the tools as functions. A server that does not
//! report the counts gives zero counts. A user message with images goes as
//! a list of parts; one without goes as plain text, which older local
//! servers need.
//!
//! A tool call goes back in the assistant message's `tool_calls`, its
//! input as the JSON text the model wrote. Each result is a message of its
//! own, with role `tool`, before the rest of the user's message. Another
//! provider's opaque pieces are left out.
//!
//! The API key is optional, since local servers take none. It goes only
//! over HTTPS, or to this computer: never in clear text across the
//! network (F-306).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use acw_net::{Header, Net};
use base64::Engine;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::http::{self, Flow, Keys};
use crate::{
    Chat, ChatRequest, GatewayError, Message, Part, Provider, Reply, Role, Sink, Stop, ToolCall,
    Usage,
};

/// The provider's name, as the keychain files its key and the connection
/// log names its requests.
pub const PROVIDER: &str = "openai_compatible";

/// The address the settings start with: Ollama on this computer.
pub const DEFAULT_BASE_URL: &str = "http://localhost:11434/v1";

/// The most model names [`OpenAiCompatible::models`] answers. A local
/// server has a handful; a cloud service such as OpenRouter has hundreds,
/// more than a menu can show.
pub const MAX_MODELS: usize = 100;

/// The models a server offers: the first [`MAX_MODELS`] names by name,
/// and how many it offers in all, so the menu can say when it shows only
/// some.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelList {
    pub names: Vec<String>,
    pub total: usize,
}

/// How long a server may take to list its models.
const LIST_TIMEOUT: Duration = Duration::from_secs(10);

/// OpenAI's own API, which names the token limit `max_completion_tokens`
/// and refuses `max_tokens` for its reasoning models. Every other server
/// takes `max_tokens`.
const OPENAI_HOST: &str = "api.openai.com";

/// One model on an OpenAI-compatible server.
#[derive(Debug, Clone)]
pub struct OpenAiCompatible {
    net: Arc<Net>,
    keys: Keys,
    base_url: String,
    model: String,
    wait: Duration,
}

impl OpenAiCompatible {
    /// `model` on the server at `base_url`, such as
    /// `http://localhost:11434/v1`, with the key `keys` reads, if any.
    pub fn new(net: Arc<Net>, keys: Keys, base_url: &str, model: &str) -> Self {
        Self {
            net,
            keys,
            base_url: base_url.trim_end_matches('/').to_string(),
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

    /// Checks that `base_url` is an address the adapter can use: http or
    /// https, with a host, and without a user name, a password, a query or
    /// a fragment. Answers it without a trailing slash.
    pub fn check_base_url(base_url: &str) -> Result<String, GatewayError> {
        let trimmed = base_url.trim().trim_end_matches('/');
        acw_net::endpoint(trimmed).map_err(http::net_failure)?;
        if trimmed.contains(['?', '#']) {
            return Err(GatewayError::Setup(format!(
                "{trimmed} has a query or a fragment; give the address up to its version, such as /v1"
            )));
        }
        Ok(trimmed.to_string())
    }

    /// Where the requests go.
    pub fn url(&self) -> String {
        format!("{}/chat/completions", self.base_url)
    }

    /// The request's JSON body for `request`.
    pub fn body(&self, request: &ChatRequest) -> Value {
        let mut messages = Vec::new();
        if !request.system.is_empty() {
            messages.push(json!({ "role": "system", "content": request.system }));
        }
        for message in &request.messages {
            match message.role {
                Role::User => user_messages(message, &mut messages),
                Role::Assistant => messages.push(assistant_message(message)),
            }
        }
        let limit = if self.is_openai() {
            "max_completion_tokens"
        } else {
            "max_tokens"
        };
        let mut body = json!({
            "model": self.model,
            "messages": messages,
            "stream": true,
            "stream_options": { "include_usage": true },
        });
        body[limit] = json!(request.max_tokens);
        if !request.tools.is_empty() {
            let tools: Vec<Value> = request
                .tools
                .iter()
                .map(|tool| {
                    json!({
                        "type": "function",
                        "function": {
                            "name": tool.name,
                            "description": tool.description,
                            "parameters": tool.input_schema,
                        },
                    })
                })
                .collect();
            body["tools"] = json!(tools);
        }
        body
    }

    /// The names of the models the server offers (`GET {base_url}/models`,
    /// which Ollama, LM Studio, llama.cpp server, vLLM, OpenAI and
    /// OpenRouter all answer), sorted, at most [`MAX_MODELS`], for the
    /// model picker, with how many it offers in all. The key goes as for a
    /// chat, if this adapter's [`Keys`] has one. A name with spaces or
    /// control characters is left out.
    pub async fn models(&self) -> Result<ModelList, GatewayError> {
        let endpoint = acw_net::endpoint(&self.base_url).map_err(http::net_failure)?;
        let key = match self.keys.read().await {
            Ok(Some(key)) if may_carry_key(&endpoint) => Some(key),
            // A local server takes no key; one that wants it says so.
            _ => None,
        };
        let bearer = key
            .as_ref()
            .map(|k| Zeroizing::new(format!("Bearer {}", k.expose())));
        let mut headers = Vec::new();
        if let Some(bearer) = &bearer {
            headers.push(Header::Secret("authorization", bearer.as_str()));
        }
        let url = format!("{}/models", self.base_url);
        let call = http::Call {
            net: &self.net,
            purpose: PROVIDER,
            url: &url,
            key: key.as_ref().map(|k| k.expose()),
            wait: self.wait.min(LIST_TIMEOUT),
            message_of: error_message,
        };
        let answer = http::get_json(&call, &headers).await?;
        let Some(data) = answer["data"].as_array() else {
            return Err(GatewayError::Protocol(
                "the server's list of models has no data".into(),
            ));
        };
        let mut names: Vec<String> = data
            .iter()
            .filter_map(|m| m["id"].as_str())
            .filter(|id| {
                !id.is_empty()
                    && id.chars().count() <= 256
                    && !id.chars().any(|c| c.is_whitespace() || c.is_control())
            })
            .map(str::to_string)
            .collect();
        names.sort();
        names.dedup();
        let total = names.len();
        names.truncate(MAX_MODELS);
        Ok(ModelList { names, total })
    }

    fn is_openai(&self) -> bool {
        acw_net::endpoint(&self.base_url).is_ok_and(|e| e.host.eq_ignore_ascii_case(OPENAI_HOST))
    }

    async fn stream(
        &self,
        request: &ChatRequest,
        sink: &mut Sink<'_>,
    ) -> Result<Reply, GatewayError> {
        let endpoint = acw_net::endpoint(&self.base_url).map_err(http::net_failure)?;
        // A local server takes no key, so a keychain that cannot be read
        // does not stop the request; it is named if the server asks for a
        // key.
        let (key, unsent) = match self.keys.read().await {
            Ok(Some(key)) if may_carry_key(&endpoint) => (Some(key), None),
            Ok(Some(_)) => (
                None,
                Some("an API key goes only over https or to this computer".to_string()),
            ),
            Ok(None) => (None, None),
            Err(err) => (None, Some(format!("the key could not be read: {err}"))),
        };
        let bearer = key
            .as_ref()
            .map(|k| Zeroizing::new(format!("Bearer {}", k.expose())));
        let mut headers = Vec::new();
        if let Some(bearer) = &bearer {
            headers.push(Header::Secret("authorization", bearer.as_str()));
        }
        let body = serde_json::to_vec(&self.body(request))
            .map_err(|err| GatewayError::Setup(err.to_string()))?;
        let url = self.url();
        let call = http::Call {
            net: &self.net,
            purpose: PROVIDER,
            url: &url,
            key: key.as_ref().map(|k| k.expose()),
            wait: self.wait,
            message_of: error_message,
        };
        let opened = http::open(&call, &headers, body).await;
        drop(headers);
        drop(bearer);
        let mut reply = match opened {
            Ok(reply) => reply,
            // A server that wants a key says why none came with the request.
            Err(GatewayError::Provider {
                status: status @ (401 | 403),
                message,
            }) => {
                let message = match unsent {
                    Some(why) => format!("{message} (no key was sent: {why})"),
                    None => message,
                };
                return Err(GatewayError::Provider { status, message });
            }
            Err(err) => return Err(err),
        };
        let mut read = Read::default();
        let done =
            http::read_events(&call, &mut reply, |event| read.event(&event.data, sink)).await?;
        // Some servers end the stream after the last choice without the
        // closing [DONE].
        let Some(stop) = read.stop.or(done.then_some(Stop::End)) else {
            return Err(http::cut_short());
        };
        Ok(Reply {
            stop,
            usage: read.usage,
            content: read.content(),
        })
    }
}

impl Provider for OpenAiCompatible {
    fn model(&self) -> &str {
        &self.model
    }

    fn chat<'a>(&'a self, request: &'a ChatRequest, sink: &'a mut Sink<'_>) -> Chat<'a> {
        http::boxed(self.stream(request, sink))
    }
}

/// A user message as the API takes it: a `tool` message for each result,
/// then the text and images, if any.
fn user_messages(message: &Message, out: &mut Vec<Value>) {
    for part in &message.parts {
        if let Part::ToolResult(result) = part {
            out.push(json!({
                "role": "tool",
                "tool_call_id": result.call_id,
                "content": result.content,
            }));
        }
    }
    let shown: Vec<&Part> = message
        .parts
        .iter()
        .filter(|part| match part {
            Part::Text(text) => !text.is_empty(),
            Part::Image(_) => true,
            _ => false,
        })
        .collect();
    if shown.is_empty() {
        return;
    }
    let content = if shown.iter().any(|p| matches!(p, Part::Image(_))) {
        let parts: Vec<Value> = shown
            .iter()
            .filter_map(|part| match part {
                Part::Text(text) => Some(json!({ "type": "text", "text": text })),
                Part::Image(image) => Some(json!({
                    "type": "image_url",
                    "image_url": {
                        "url": format!(
                            "data:{};base64,{}",
                            image.media_type.mime(),
                            base64::engine::general_purpose::STANDARD.encode(&image.bytes)
                        ),
                    },
                })),
                _ => None,
            })
            .collect();
        json!(parts)
    } else {
        json!(texts(message))
    };
    out.push(json!({ "role": "user", "content": content }));
}

/// An assistant message as the API takes it: its text, and its calls with
/// their input as JSON text. A message of calls alone has no text.
fn assistant_message(message: &Message) -> Value {
    let calls: Vec<Value> = message
        .parts
        .iter()
        .filter_map(|part| match part {
            Part::ToolCall(call) => Some(json!({
                "id": call.id,
                "type": "function",
                "function": {
                    "name": call.name,
                    "arguments": match &call.input {
                        // Text that was no JSON goes back as it came.
                        Value::String(text) => text.clone(),
                        input => input.to_string(),
                    },
                },
            })),
            _ => None,
        })
        .collect();
    let text = texts(message);
    let mut out = json!({ "role": "assistant", "content": text });
    if !calls.is_empty() {
        if text.is_empty() {
            out["content"] = Value::Null;
        }
        out["tool_calls"] = json!(calls);
    }
    out
}

/// A message's texts, joined; empty ones drop out.
fn texts(message: &Message) -> String {
    let texts: Vec<&str> = message
        .parts
        .iter()
        .filter_map(|part| match part {
            Part::Text(text) if !text.is_empty() => Some(text.as_str()),
            _ => None,
        })
        .collect();
    texts.join("\n\n")
}

/// Whether a request to `endpoint` may carry the key: over HTTPS, or to
/// this computer, where it crosses no network (F-306).
fn may_carry_key(endpoint: &acw_net::Endpoint) -> bool {
    endpoint.secure || endpoint.this_computer
}

/// The message of an error answer. Servers put it in different places:
/// `{"error":{"message"}}` (OpenAI, Ollama, llama.cpp, OpenRouter),
/// `{"error":"…"}` (LM Studio), `{"message"}` (vLLM) or `{"detail"}`.
fn error_message(answer: &Value) -> Option<String> {
    [
        &answer["error"]["message"],
        &answer["error"],
        &answer["message"],
        &answer["detail"],
    ]
    .into_iter()
    .find_map(|v| v.as_str().map(str::to_string))
}

/// A tool call as the stream builds it.
#[derive(Default)]
struct Pending {
    id: String,
    name: String,
    arguments: String,
}

/// What the stream said so far.
#[derive(Default)]
struct Read {
    /// Why the reply ended, once a choice says so.
    stop: Option<Stop>,
    usage: Usage,
    text: String,
    /// The tool calls by their index.
    calls: BTreeMap<u64, Pending>,
}

impl Read {
    fn event(&mut self, data: &str, sink: &mut Sink<'_>) -> Result<Flow, GatewayError> {
        if data.trim() == "[DONE]" {
            return Ok(Flow::Done);
        }
        let chunk = http::json(data)?;
        if !chunk["error"].is_null() {
            let error = &chunk["error"];
            let status = error["code"]
                .as_u64()
                .and_then(|c| u16::try_from(c).ok())
                .filter(|c| (400..600).contains(c))
                .unwrap_or(500);
            // Cleaned once the stream ends, like every provider message.
            let message = error_message(&chunk).unwrap_or_default();
            return Err(GatewayError::Provider { status, message });
        }
        if let Some(choice) = chunk["choices"].get(0) {
            if let Some(text) = choice["delta"]["content"].as_str()
                && !text.is_empty()
            {
                sink(text);
                self.text.push_str(text);
            }
            if let Some(calls) = choice["delta"]["tool_calls"].as_array() {
                for call in calls {
                    self.take_call(call);
                }
            }
            match choice["finish_reason"].as_str() {
                Some("length") => self.stop = Some(Stop::MaxTokens),
                Some("tool_calls" | "function_call") => self.stop = Some(Stop::ToolUse),
                Some("content_filter") => {
                    return Err(GatewayError::Provider {
                        status: 200,
                        message: "the provider's content filter stopped the reply".into(),
                    });
                }
                Some(_) => self.stop = Some(Stop::End),
                None => {}
            }
        }
        let usage = &chunk["usage"];
        if let Some(input) = usage["prompt_tokens"].as_u64() {
            self.usage.input_tokens = input;
        }
        if let Some(output) = usage["completion_tokens"].as_u64() {
            self.usage.output_tokens = output;
        }
        Ok(Flow::More)
    }

    /// Takes a piece of a tool call. OpenAI sends the id and the name once
    /// and the arguments in pieces; some local servers send each call
    /// whole, and some without an index.
    fn take_call(&mut self, piece: &Value) {
        let id = piece["id"].as_str().filter(|id| !id.is_empty());
        let index = piece["index"].as_u64().unwrap_or_else(|| {
            let last = self.calls.last_key_value();
            match (last, id) {
                (Some((&index, _)), None) => index,
                (Some((&index, call)), Some(id)) if call.id == id => index,
                (Some((&index, _)), Some(_)) => index + 1,
                (None, _) => 0,
            }
        });
        let call = self.calls.entry(index).or_default();
        if call.id.is_empty()
            && let Some(id) = id
        {
            call.id = id.to_string();
        }
        let function = &piece["function"];
        if call.name.is_empty()
            && let Some(name) = function["name"].as_str()
        {
            call.name = name.to_string();
        }
        if let Some(arguments) = function["arguments"].as_str() {
            call.arguments.push_str(arguments);
        }
    }

    /// The reply's parts: the text, then the calls.
    fn content(self) -> Vec<Part> {
        let mut parts = Vec::new();
        if !self.text.is_empty() {
            parts.push(Part::Text(self.text));
        }
        for (index, call) in self.calls {
            let input = if call.arguments.trim().is_empty() {
                json!({})
            } else {
                serde_json::from_str(&call.arguments).unwrap_or(Value::String(call.arguments))
            };
            parts.push(Part::ToolCall(ToolCall {
                // A server that names no id gets one, so the result can
                // name the call.
                id: if call.id.is_empty() {
                    format!("call_{index}")
                } else {
                    call.id
                },
                name: call.name,
                input,
            }));
        }
        parts
    }
}

#[cfg(test)]
mod tests {
    use acw_net::Keychain;
    use acw_net::keychain::testing::MemoryStore;

    use super::*;
    use crate::Message;

    fn adapter(base_url: &str) -> OpenAiCompatible {
        let net = Arc::new(Net::new(true, String::new).unwrap());
        let keys = Keys::new(
            Keychain::with_store(Arc::new(MemoryStore::default())),
            PROVIDER,
        );
        OpenAiCompatible::new(net, keys, base_url, "m")
    }

    fn request() -> ChatRequest {
        ChatRequest {
            system: String::new(),
            messages: vec![Message {
                role: Role::User,
                parts: vec![
                    Part::Text("a".into()),
                    Part::Text(String::new()),
                    Part::Text("b".into()),
                ],
            }],
            max_tokens: 100,
            tools: Vec::new(),
        }
    }

    #[test]
    fn openai_itself_gets_max_completion_tokens_and_other_servers_max_tokens() {
        let body = adapter("https://api.openai.com/v1/").body(&request());
        assert_eq!(body["max_completion_tokens"], 100);
        assert!(body.get("max_tokens").is_none());
        let body = adapter("https://openrouter.ai/api/v1").body(&request());
        assert_eq!(body["max_tokens"], 100);
        assert!(body.get("max_completion_tokens").is_none());
        // No instructions, no system message; text parts join, empty ones
        // drop out.
        assert_eq!(
            body["messages"],
            json!([{ "role": "user", "content": "a\n\nb" }])
        );
        assert_eq!(
            adapter("http://localhost:11434/v1/").url(),
            "http://localhost:11434/v1/chat/completions"
        );
    }

    #[test]
    fn a_base_url_is_checked_and_loses_its_trailing_slash() {
        assert_eq!(
            OpenAiCompatible::check_base_url(" http://localhost:11434/v1/ "),
            Ok("http://localhost:11434/v1".into())
        );
        for bad in [
            "localhost:11434",
            "ftp://example.com/v1",
            "https://example.com/v1?key=1",
            "https://example.com/v1#x",
            "https://user:secret@example.com/v1",
        ] {
            let err = OpenAiCompatible::check_base_url(bad).unwrap_err();
            assert_eq!(err.code(), "model_setup", "{bad}");
            assert!(!err.to_string().contains("secret"), "{err}");
        }
    }

    #[test]
    fn a_key_crosses_the_network_only_encrypted() {
        let goes = |url: &str| may_carry_key(&acw_net::endpoint(url).unwrap());
        assert!(goes("https://api.openai.com/v1"));
        assert!(goes("http://localhost:11434/v1"));
        assert!(goes("http://127.0.0.1:1234/v1"));
        assert!(!goes("http://192.168.1.20:11434/v1"));
        assert!(!goes("http://gpu-box.local:8000/v1"));
    }

    #[test]
    fn an_error_message_is_found_wherever_a_server_puts_it() {
        for (answer, message) in [
            (json!({ "error": { "message": "a" } }), Some("a")),
            (json!({ "error": "b" }), Some("b")),
            (json!({ "object": "error", "message": "c" }), Some("c")),
            (json!({ "detail": "d" }), Some("d")),
            (json!({ "error": { "code": 1 } }), None),
        ] {
            assert_eq!(error_message(&answer).as_deref(), message, "{answer}");
        }
    }
}

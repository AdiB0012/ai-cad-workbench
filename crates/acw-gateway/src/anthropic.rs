//! The Anthropic Messages API (F-300, AD-07): a streaming request to
//! `/v1/messages`, read as server-sent events.
//!
//! The request carries the model, the token limit, the instructions and
//! the conversation, and nothing the provider may reject on some models:
//! no sampling settings and no thinking settings. A model that thinks by
//! default streams its thinking blocks, which are read and dropped. The
//! conversation goes back as text: the agent keeps no thinking blocks, so
//! a later request carries none to check.

use std::sync::Arc;
use std::time::Duration;

use acw_net::{Header, Net};
use base64::Engine;
use serde_json::{Value, json};

use crate::http::{self, Flow, Keys};
use crate::{Chat, ChatRequest, GatewayError, Part, Provider, Reply, Role, Sink, Stop, Usage};

/// The provider's name, as the keychain files its key and the connection
/// log names its requests.
pub const PROVIDER: &str = "anthropic";

/// Where the API lives.
pub const BASE_URL: &str = "https://api.anthropic.com";

/// The API version every request names.
pub const API_VERSION: &str = "2026-10-21";

/// The model the settings start with.
pub const DEFAULT_MODEL: &str = "claude-opus-5-5";

/// The Claude models the model picker offers, by id and name, the default
/// first. Both Claude adapters take these ids (F-300, F-313); the settings
/// take any other the user names.
pub const MODELS: &[(&str, &str)] = &[
    ("claude-opus-5-5", "Opus 5.5"),
    ("claude-sonnet-5-5", "Sonnet 5.5"),
    ("claude-haiku-5-5", "Haiku 5.5"),
    ("claude-fable-5-2", "Fable 5.2"),
];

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
                let content: Vec<Value> = message
                    .parts
                    .iter()
                    .filter_map(|part| match part {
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
                    })
                    .collect();
                json!({ "role": role(message.role), "content": content })
            })
            .collect();
        let mut body = json!({
            "model": self.model,
            "max_tokens": request.max_tokens,
            "messages": messages,
            "stream": true,
        });
        if !request.system.is_empty() {
            body["system"] = json!(request.system);
        }
        body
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
        })
    }
}

impl Provider for Anthropic {
    fn model(&self) -> &str {
        &self.model
    }

    fn chat<'a>(&'a self, request: &'a ChatRequest, sink: &'a mut Sink<'_>) -> Chat<'a> {
        http::boxed(self.stream(request, sink))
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

/// What the stream said so far.
#[derive(Default)]
struct Read {
    stop: Stop,
    usage: Usage,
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
            "content_block_delta" => {
                let value = http::json(data)?;
                let delta = &value["delta"];
                // Thinking, signatures and anything later added are not
                // the reply's text.
                if delta["type"] == "text_delta"
                    && let Some(text) = delta["text"].as_str()
                    && !text.is_empty()
                {
                    sink(text);
                }
            }
            "message_delta" => {
                let value = http::json(data)?;
                self.take_usage(&value["usage"]);
                match value["delta"]["stop_reason"].as_str() {
                    Some("max_tokens" | "model_context_window_exceeded") => {
                        self.stop = Stop::MaxTokens;
                    }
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
            // ping, content_block_start, content_block_stop and events
            // added later.
            _ => {}
        }
        Ok(Flow::More)
    }

    /// Takes the counts a usage object gives; the later counts of a
    /// stream are the totals so far.
    fn take_usage(&mut self, usage: &Value) {
        if let Some(input) = usage["input_tokens"].as_u64() {
            self.usage.input_tokens = input;
        }
        if let Some(output) = usage["output_tokens"].as_u64() {
            self.usage.output_tokens = output;
        }
    }
}

#[cfg(test)]
mod tests {
    use acw_net::Keychain;
    use acw_net::keychain::testing::MemoryStore;

    use super::*;
    use crate::Message;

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
        });
        assert!(body.get("system").is_none());
        assert_eq!(
            body["messages"],
            json!([{ "role": "user", "content": [{ "type": "text", "text": "a" }] }])
        );
        assert_eq!(adapter.model(), "claude-opus-5-5");
    }

    #[test]
    fn an_error_in_a_stream_gets_the_status_its_type_has() {
        assert_eq!(error_status("overloaded_error"), 529);
        assert_eq!(error_status("rate_limit_error"), 429);
        assert_eq!(error_status("something_new"), 500);
    }
}

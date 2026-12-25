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
//!
//! A thinking model streams its reasoning apart from the text, as
//! `reasoning` (Ollama, OpenRouter) or `reasoning_content` (llama.cpp
//! server, vLLM). The reasoning is not the reply's text: the window only
//! hears that the model thinks.
//!
//! What a model can do is asked of the server (F-302): first its entry in
//! the server's list of models, which OpenRouter, vLLM and llama.cpp
//! server fill in, then what Ollama, LM Studio or llama.cpp server say of
//! it on their own endpoints. A server that does not stream can be told
//! so: the request then asks for the whole answer at once.
//!
//! Two refusals of a local server have a name of their own. One is a tool
//! call the model wrote wrongly: Ollama and llama.cpp server read the calls
//! themselves, and answer one they cannot read with status 500
//! ([`GatewayError::BadCall`]). The other is a request that is longer than
//! the context window the server runs the model with
//! ([`GatewayError::TooLong`]); the adapter then asks which one that is.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use acw_net::{Header, Net, Secret};
use base64::Engine;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::capabilities::{self, Capabilities, Detection, Source};
use crate::http::{self, Flow, Keys};
use crate::{
    Chat, ChatRequest, Detect, GatewayError, Message, Part, Piece, Provider, Reply, Role, Sink,
    Stop, ToolCall, Usage,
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

/// How long a server may take to list its models, or to say what one can
/// do.
const LIST_TIMEOUT: Duration = Duration::from_secs(10);

/// What detection found, or the server's refusal of the key when no
/// source answered: a key that is missing or wrong is named, not hidden
/// as a model that says nothing (F-302).
fn answered(
    detection: Detection,
    refused: Option<GatewayError>,
) -> Result<Detection, GatewayError> {
    match refused {
        Some(err) if detection.source.is_none() => Err(err),
        _ => Ok(detection),
    }
}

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
    /// Whether the request asks for a stream, or for the whole answer.
    streaming: bool,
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
            streaming: true,
        }
    }

    /// Asks for the reply as a stream, or, for a server that cannot
    /// stream, as one answer (F-302).
    pub fn streaming(mut self, streaming: bool) -> Self {
        self.streaming = streaming;
        self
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
            "stream": self.streaming,
        });
        if self.streaming {
            body["stream_options"] = json!({ "include_usage": true });
        }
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
        let key = self.key_to_ask().await?;
        let url = format!("{}/models", self.base_url);
        let answer = self.ask(key.as_ref(), &url, None, LIST_TIMEOUT).await?;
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

    /// As [`OpenAiCompatible::detect`], with the context window of a model
    /// Ollama has not loaded yet (F-307). Ollama picks the window as it
    /// loads the model and says it only then, so the model is loaded first,
    /// as its next request would do. That may take as long as a reply.
    /// Every other server, and a model Ollama says the window of, is only
    /// asked.
    pub async fn load(&self) -> Result<Detection, GatewayError> {
        let before = self.detect().await?;
        if before.source != Some(Source::Ollama) || before.found.context_tokens.is_some() {
            return Ok(before);
        }
        let Some(root) = self.base_url.strip_suffix("/v1") else {
            return Ok(before);
        };
        // Without a prompt, Ollama loads the model and writes nothing.
        let key = self.key_to_ask().await?;
        let body = json!({ "model": self.model });
        let url = format!("{root}/api/generate");
        self.ask(key.as_ref(), &url, Some(body), self.wait).await?;
        self.detect().await
    }

    /// What the model can do, as the server says (F-302). The server's
    /// list of models goes first; while it leaves image input, tool
    /// calling or the context window open, Ollama's, LM Studio's and
    /// llama.cpp server's own endpoints are asked in turn, under the
    /// address without its `/v1`, until one answers. A server that cannot
    /// be reached is a failure, and so is one that refused the key and
    /// said nothing; one that says nothing has nothing detected.
    pub async fn detect(&self) -> Result<Detection, GatewayError> {
        let key = self.key_to_ask().await?;
        let ask = |url: &str, body: Option<Value>| {
            let (url, key) = (url.to_string(), key.as_ref());
            async move { self.ask(key, &url, body, LIST_TIMEOUT).await }
        };
        let mut detection = Detection::default();
        // The first refusal of the key, named when nothing else answers.
        let mut refused = None;
        let mut keep_refusal = |err: GatewayError| {
            if refused.is_none()
                && matches!(
                    err,
                    GatewayError::Provider {
                        status: 401 | 403,
                        ..
                    }
                )
            {
                refused = Some(err);
            }
        };
        match ask(&format!("{}/models", self.base_url), None).await {
            Ok(list) => {
                let entry = list["data"]
                    .as_array()
                    .and_then(|data| data.iter().find(|m| m["id"].as_str() == Some(&self.model)));
                if let Some(entry) = entry {
                    let found = from_listed(entry);
                    if found != Capabilities::default() {
                        detection = Detection {
                            found,
                            source: Some(Source::ModelList),
                        };
                    }
                }
            }
            // A server without the list may still answer on its own
            // endpoints.
            Err(err @ GatewayError::Provider { .. }) => keep_refusal(err),
            Err(err) => return Err(err),
        }
        let open = |found: &Capabilities| {
            found.images.is_none() || found.tools.is_none() || found.context_tokens.is_none()
        };
        // OpenAI's own API has none of the local servers' endpoints.
        let root = self
            .base_url
            .strip_suffix("/v1")
            .filter(|_| !self.is_openai());
        let Some(root) = root.filter(|_| open(&detection.found)) else {
            return answered(detection, refused);
        };
        let probes: [(Source, String, Option<Value>); 3] = [
            (
                Source::Ollama,
                format!("{root}/api/show"),
                Some(json!({ "model": self.model })),
            ),
            (Source::LmStudio, format!("{root}/api/v1/models"), None),
            (Source::LlamaCpp, format!("{root}/props"), None),
        ];
        for (source, url, body) in probes {
            let answer = match ask(&url, body).await {
                Ok(answer) => answer,
                // Not this kind of server.
                Err(err @ GatewayError::Provider { .. }) => {
                    keep_refusal(err);
                    continue;
                }
                Err(GatewayError::Protocol(_)) => continue,
                // The server went away: what it said so far stands.
                Err(_) => break,
            };
            let found = match source {
                Source::Ollama => from_ollama(&answer),
                Source::LmStudio => from_lm_studio(&answer, &self.model),
                _ => from_llama_cpp(&answer),
            };
            let Some(mut found) = found else { continue };
            // Ollama runs a model with a window of its own choosing unless
            // the model sets one; a loaded model says which (F-302).
            if source == Source::Ollama
                && found.context_tokens.is_none()
                && let Ok(running) = ask(&format!("{root}/api/ps"), None).await
            {
                found.context_tokens = ollama_running_context(&running, &self.model);
            }
            // The server's own word goes over its list's: llama.cpp
            // server lists the context its model was trained for, and says
            // here the one it runs it with.
            detection = Detection {
                found: found.or(detection.found),
                source: Some(source),
            };
            break;
        }
        answered(detection, refused)
    }

    /// The key for a question to the server beside a chat, if this
    /// adapter's [`Keys`] has one that may go there. A local server takes
    /// none, and one that wants a key says so.
    async fn key_to_ask(&self) -> Result<Option<Secret>, GatewayError> {
        let endpoint = acw_net::endpoint(&self.base_url).map_err(http::net_failure)?;
        Ok(match self.keys.read().await {
            Ok(Some(key)) if may_carry_key(&endpoint) => Some(key),
            _ => None,
        })
    }

    /// The JSON answer to a GET of `url`, or to a POST of `body`, which may
    /// take `wait`, or the adapter's own wait where that is shorter.
    async fn ask(
        &self,
        key: Option<&Secret>,
        url: &str,
        body: Option<Value>,
        wait: Duration,
    ) -> Result<Value, GatewayError> {
        let bearer = key.map(|k| Zeroizing::new(format!("Bearer {}", k.expose())));
        let mut headers = Vec::new();
        if let Some(bearer) = &bearer {
            headers.push(Header::Secret("authorization", bearer.as_str()));
        }
        let call = http::Call {
            net: &self.net,
            purpose: PROVIDER,
            url,
            key: key.map(|k| k.expose()),
            wait: self.wait.min(wait),
            message_of: error_message,
        };
        match body {
            Some(body) => {
                let body = serde_json::to_vec(&body)
                    .map_err(|err| GatewayError::Setup(err.to_string()))?;
                http::post_json(&call, &headers, body).await
            }
            None => http::get_json(&call, &headers).await,
        }
    }

    fn is_openai(&self) -> bool {
        acw_net::endpoint(&self.base_url).is_ok_and(|e| e.host.eq_ignore_ascii_case(OPENAI_HOST))
    }

    /// The reply, or a failure that names a broken tool call and a request
    /// that is too long as what they are.
    async fn reply(
        &self,
        request: &ChatRequest,
        sink: &mut Sink<'_>,
    ) -> Result<Reply, GatewayError> {
        match self.stream(request, sink).await {
            Err(GatewayError::Provider { status, message }) if is_too_long(status, &message) => {
                // The server has the model loaded now, so it can say the
                // window that was too small.
                let window = if self.is_openai() {
                    None
                } else {
                    let asked = self.detect().await.ok();
                    asked.and_then(|answer| answer.found.context_tokens)
                };
                Err(GatewayError::TooLong { message, window })
            }
            Err(GatewayError::Provider { status, message })
                if !request.tools.is_empty() && is_bad_call(status, &message) =>
            {
                // Such an answer names no tokens.
                Err(GatewayError::BadCall {
                    why: message,
                    usage: Usage::default(),
                })
            }
            other => other,
        }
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
        if !self.streaming {
            let answered = http::post_json(&call, &headers, body).await;
            drop(headers);
            drop(bearer);
            let answer = answered.map_err(|err| with_unsent(err, unsent))?;
            return whole(&answer, sink);
        }
        let opened = http::open(&call, &headers, body).await;
        drop(headers);
        drop(bearer);
        let mut reply = match opened {
            Ok(reply) => reply,
            Err(err) => return Err(with_unsent(err, unsent)),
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
            thought: read.thought,
            content: read.content(),
        })
    }
}

/// Whether a server's error says that the request is longer than the
/// model's context window, as each server words it: "the prompt is longer
/// than the context length currently available to the model" (Ollama), "the
/// request exceeds the available context size" (llama.cpp server), "this
/// model's maximum context length is 4096 tokens" (vLLM, OpenAI), "greater
/// than the context length" (LM Studio, inside the stream).
fn is_too_long(status: u16, message: &str) -> bool {
    let message = message.to_lowercase();
    matches!(status, 400 | 413 | 422 | 500)
        && ["context length", "context size", "context window"]
            .iter()
            .any(|words| message.contains(words))
        && !of_the_server(&message)
}

/// Whether a server's error says that it could not read the tool call the
/// model wrote. Ollama has a parser for each family of models, and answers
/// with what the parser says, such as "invalid character ':' after array
/// element". llama.cpp server says "Failed to parse input at pos 12". Any
/// other 500 is the server's own trouble, such as too little memory.
fn is_bad_call(status: u16, message: &str) -> bool {
    /// What the parsers of Ollama 0.40 and llama.cpp server say, in lower
    /// case.
    const SAYS: [&str; 23] = [
        "invalid character",
        "unexpected end of json input",
        "cannot unmarshal",
        "json: ",
        "xml syntax error",
        "failed to parse",
        "tool call",
        "tool invocation",
        "tool name",
        "tool argument",
        "tool parameter",
        "function call",
        "function name",
        // Not alone: a graphics card's driver says "invalid argument" too.
        "invalid argument: ",
        "invalid argument format",
        "invalid arguments in call",
        "argument name",
        "arg_key",
        "is not declared",
        "undeclared",
        "malformed",
        "unterminated",
        "tool '",
    ];
    let message = message.to_lowercase();
    status == 500 && SAYS.iter().any(|words| message.contains(words)) && !of_the_server(&message)
}

/// Whether an error in lower case is about the program that runs the model,
/// such as one that ended, and not about what the model wrote.
fn of_the_server(message: &str) -> bool {
    [
        "llama-server",
        "runner",
        "running the model",
        "memory",
        "cuda",
        "vulkan",
        "ggml",
    ]
    .iter()
    .any(|words| message.contains(words))
}

/// `err`, and for a server that wants a key, why none came with the
/// request.
fn with_unsent(err: GatewayError, unsent: Option<String>) -> GatewayError {
    match (err, unsent) {
        (
            GatewayError::Provider {
                status: status @ (401 | 403),
                message,
            },
            Some(why),
        ) => GatewayError::Provider {
            status,
            message: format!("{message} (no key was sent: {why})"),
        },
        (err, _) => err,
    }
}

/// The reply a server gave in one answer, for a request that asked for no
/// stream: read as one piece of a stream, so it ends as a streamed reply
/// does. Its text goes to `sink` at once.
fn whole(answer: &Value, sink: &mut Sink<'_>) -> Result<Reply, GatewayError> {
    let Some(choice) = answer["choices"].get(0) else {
        return Err(GatewayError::Protocol("the answer has no choice".into()));
    };
    let mut message = choice["message"].clone();
    // Each call of a whole message is whole: its place is its index.
    if let Some(calls) = message["tool_calls"].as_array_mut() {
        for (index, call) in calls.iter_mut().enumerate() {
            call["index"] = json!(index);
        }
    }
    let chunk = json!({
        "choices": [{ "delta": message, "finish_reason": choice["finish_reason"] }],
        "usage": answer["usage"],
    });
    let mut read = Read::default();
    read.event(&chunk.to_string(), sink)?;
    Ok(Reply {
        stop: read.stop.unwrap_or(Stop::End),
        usage: read.usage,
        thought: read.thought,
        content: read.content(),
    })
}

/// What a server's list says of the model in `entry`: OpenRouter names its
/// context window, reply limit, input kinds and the request settings it
/// takes; vLLM its context window; llama.cpp server its input kinds and
/// the context it was trained for.
pub fn from_listed(entry: &Value) -> Capabilities {
    let parameters = &entry["supported_parameters"];
    let reasoning = capabilities::lists(parameters, "reasoning")
        .zip(capabilities::lists(parameters, "include_reasoning"))
        .map(|(a, b)| a || b);
    Capabilities {
        tools: capabilities::lists(parameters, "tools"),
        images: capabilities::lists(&entry["architecture"]["input_modalities"], "image"),
        structured_output: capabilities::lists(parameters, "structured_outputs"),
        streaming: None,
        thinking: reasoning,
        context_tokens: capabilities::tokens(&entry["context_length"])
            .or_else(|| capabilities::tokens(&entry["max_model_len"]))
            .or_else(|| capabilities::tokens(&entry["meta"]["n_ctx_train"])),
        output_tokens: capabilities::tokens(&entry["top_provider"]["max_completion_tokens"]),
    }
}

/// What Ollama says of a model (`POST /api/show`): its capabilities, such
/// as `vision`, `tools` and `thinking`, and its context window when its
/// parameters set `num_ctx` or the server says the one it serves. The
/// length the model was trained for is not the window: Ollama runs a
/// model with a smaller one unless told otherwise. Only a model that runs
/// in Ollama's cloud has all of it, and is never loaded here. Every Ollama
/// model that completes text takes a schema and streams. `None` for an
/// answer that is not Ollama's.
pub fn from_ollama(show: &Value) -> Option<Capabilities> {
    let listed = &show["capabilities"];
    listed.as_array()?;
    let has = |name: &str| capabilities::lists(listed, name);
    let serving = capabilities::tokens(&show["serving_context_length"]);
    let set = show["parameters"].as_str().and_then(|text| {
        text.lines().find_map(|line| {
            let mut words = line.split_whitespace();
            (words.next() == Some("num_ctx"))
                .then(|| words.next()?.parse::<u32>().ok())
                .flatten()
                .filter(|n| *n > 0)
        })
    });
    let remote = show["remote_host"].as_str().filter(|h| !h.is_empty());
    let trained = remote.and_then(|_| {
        let info = &show["model_info"];
        let family = info["general.architecture"].as_str()?;
        capabilities::tokens(&info[format!("{family}.context_length")])
    });
    let completes = has("completion") == Some(true);
    Some(Capabilities {
        tools: has("tools"),
        images: has("vision"),
        structured_output: Some(completes),
        streaming: Some(true),
        thinking: has("thinking"),
        context_tokens: set.or(serving).or(trained),
        output_tokens: None,
    })
}

/// The context window Ollama runs `model` with, while it is loaded
/// (`GET /api/ps`). A name without a tag is Ollama's `latest`.
pub fn ollama_running_context(running: &Value, model: &str) -> Option<u32> {
    let tagged = if model.contains(':') {
        model.to_string()
    } else {
        format!("{model}:latest")
    };
    running["models"]
        .as_array()?
        .iter()
        .find(|m| {
            [&m["name"], &m["model"]]
                .iter()
                .any(|name| name.as_str().is_some_and(|n| n == model || n == tagged))
        })
        .and_then(|m| capabilities::tokens(&m["context_length"]))
}

/// What LM Studio says of `model` (`GET /api/v1/models`): whether it reads
/// images, was trained for tools and reasons, and its context window as
/// loaded. The most it takes is not the window: LM Studio loads a model
/// with a smaller one unless told otherwise. LM Studio holds every
/// language model to a schema on request, and streams. `None` when the
/// answer does not name the model.
pub fn from_lm_studio(list: &Value, model: &str) -> Option<Capabilities> {
    let entry = list["models"].as_array()?.iter().find(|m| {
        m["key"].as_str() == Some(model)
            || m["loaded_instances"]
                .as_array()
                .is_some_and(|loaded| loaded.iter().any(|i| i["id"].as_str() == Some(model)))
    })?;
    let caps = &entry["capabilities"];
    let loaded = entry["loaded_instances"].as_array().and_then(|loaded| {
        loaded
            .iter()
            .find(|i| i["id"].as_str() == Some(model))
            .or_else(|| loaded.first())
            .and_then(|i| capabilities::tokens(&i["config"]["context_length"]))
    });
    let language = entry["type"].as_str() == Some("llm");
    Some(Capabilities {
        tools: caps["trained_for_tool_use"].as_bool(),
        images: caps["vision"].as_bool(),
        structured_output: Some(language),
        streaming: Some(true),
        thinking: caps.is_object().then(|| caps["reasoning"].is_object()),
        context_tokens: loaded,
        output_tokens: None,
    })
}

/// What llama.cpp server says of its model (`GET /props`): whether it reads
/// images, its context window, and from its chat template whether it calls
/// tools. It holds the reply to a schema on request, and streams. `None`
/// for an answer that is not llama.cpp server's.
pub fn from_llama_cpp(props: &Value) -> Option<Capabilities> {
    let settings = &props["default_generation_settings"];
    if !settings.is_object() && !props["modalities"].is_object() {
        return None;
    }
    let template = &props["chat_template_caps"];
    Some(Capabilities {
        tools: template["supports_tool_calls"]
            .as_bool()
            .or_else(|| template["supports_tools"].as_bool()),
        images: props["modalities"]["vision"].as_bool(),
        structured_output: Some(true),
        streaming: Some(true),
        thinking: None,
        context_tokens: capabilities::tokens(&settings["n_ctx"]),
        output_tokens: None,
    })
}

impl Provider for OpenAiCompatible {
    fn model(&self) -> &str {
        &self.model
    }

    fn chat<'a>(&'a self, request: &'a ChatRequest, sink: &'a mut Sink<'_>) -> Chat<'a> {
        http::boxed(self.reply(request, sink))
    }

    fn capabilities(&self) -> Detect<'_> {
        Box::pin(self.detect())
    }

    fn load(&self) -> Detect<'_> {
        Box::pin(OpenAiCompatible::load(self))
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
    /// Reasoning came: the model thought.
    thought: bool,
    /// The last piece was reasoning, so the window heard that the model
    /// thinks.
    thinking: bool,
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
            let delta = &choice["delta"];
            let reasoning = [&delta["reasoning"], &delta["reasoning_content"]]
                .into_iter()
                .any(|r| r.as_str().is_some_and(|r| !r.is_empty()));
            if reasoning {
                self.thought = true;
                if !self.thinking {
                    self.thinking = true;
                    sink(Piece::Thinking);
                }
            }
            if let Some(text) = delta["content"].as_str()
                && !text.is_empty()
            {
                self.thinking = false;
                sink(Piece::Text(text));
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
    fn a_broken_tool_call_is_told_from_the_servers_own_trouble() {
        for broken in [
            "invalid character ':' after array element",
            "unexpected end of JSON input",
            "json: cannot unmarshal string into Go value of type parsers.call",
            "failed to parse JSON: invalid character '}' looking for beginning of value",
            "invalid tool call: no matching closing parenthesis",
            "tool \"add_hole@1\" is not declared",
            "mismatched arg_key and arg_value counts: 2 keys, 1 values",
            "XML syntax error on line 3: element <parameter> closed by </function>",
            "Failed to parse input at pos 118: <tool_call>",
            "invalid argument: missing value",
            "invalid arguments in call to tool \"add_hole\": unexpected end of JSON input",
        ] {
            assert!(is_bad_call(500, broken), "{broken}");
            assert!(!is_bad_call(400, broken), "{broken}");
            assert!(!is_too_long(500, broken), "{broken}");
        }
        for other in [
            "model requires more system memory (6.1 GiB) than is available (3.2 GiB)",
            "llama-server process has terminated: signal: killed",
            "llama-server completion error: invalid character in grammar",
            "model runner has unexpectedly stopped, this may be due to resource limitations",
            "an error was encountered while running the model: unexpected EOF",
            "error unmarshalling llama-server response: invalid character 'e'",
            "CUDA error: invalid argument",
            "ggml_metal_graph_compute: invalid argument: buffer is nil",
            "no message",
        ] {
            assert!(!is_bad_call(500, other), "{other}");
            assert!(!is_too_long(500, other), "{other}");
        }
    }

    #[test]
    fn a_request_over_the_window_is_known_in_every_servers_words() {
        for long in [
            "the prompt is longer than the context length currently available to the model; \
             shorten the prompt, adjust the context length in settings, or use a model with a \
             longer context length",
            "the request exceeds the available context size, try increasing it",
            "This model's maximum context length is 4096 tokens. However, you requested 9000 \
             tokens.",
            "Your input exceeds the context window of this model.",
        ] {
            assert!(is_too_long(400, long), "{long}");
            assert!(!is_too_long(404, long), "{long}");
            assert!(!is_bad_call(400, long), "{long}");
        }
        assert!(is_too_long(
            500,
            "The number of tokens to keep from the initial prompt is greater than the context length."
        ));
        assert!(!is_too_long(400, "model is required"));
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

//! Gateway contract tests (docs/architecture.md, "Tests"): each adapter
//! against the recorded answers in `tests/recordings/<provider>/`, on a
//! server on this computer (F-300, F-309).
//!
//! A case is `<name>.expect.json` beside its answer: `<name>.sse`, a
//! stream sent with status 200, or `<name>.json`, an error answer sent with
//! the expectation's `http_status`. Every case also checks the request the
//! adapter sent against `request.json`, the conversation of
//! `common::conversation` as the provider gets it. The cases in `tools/`
//! ask `common::tool_conversation`, a tool loop, and check its request
//! against their own `request.json`.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

mod common;

use std::fs;
use std::path::Path;
use std::sync::Arc;

use acw_gateway::{
    Anthropic, ChatRequest, GatewayError, Keys, OpenAiCompatible, Part, Piece, Provider, Reply,
    Stop, anthropic, openai,
};
use acw_net::NetError;
use common::{Ending, Got, Replay};
use serde_json::{Value, json};

/// The key the tests save; it must never come back in an error.
const KEY: &str = "sk-test-0123456789abcdef";

/// What a chat call ended in, and the text it streamed.
struct Outcome {
    text: String,
    pieces: usize,
    /// The sink heard that the model thinks.
    thought: bool,
    result: Result<Reply, GatewayError>,
}

async fn ask(provider: &dyn Provider, request: &ChatRequest) -> Outcome {
    let mut text = String::new();
    let mut pieces = 0;
    let mut thought = false;
    let mut sink = |piece: Piece| match piece {
        Piece::Text(piece) => {
            text.push_str(piece);
            pieces += 1;
        }
        Piece::Thinking => thought = true,
    };
    let result = provider.chat(request, &mut sink).await;
    Outcome {
        text,
        pieces,
        thought,
        result,
    }
}

/// Which adapter a case runs.
#[derive(Clone, Copy)]
enum Adapter {
    Anthropic,
    OpenAi,
}

impl Adapter {
    fn provider(self) -> &'static str {
        match self {
            Self::Anthropic => anthropic::PROVIDER,
            Self::OpenAi => openai::PROVIDER,
        }
    }

    /// The adapter, pointed at `url`, with `key` in its keychain.
    fn make(self, net: &Arc<acw_net::Net>, url: &str, key: Option<&str>) -> Box<dyn Provider> {
        let (keychain, _) = common::keychain(self.provider(), key);
        let keys = Keys::new(keychain, self.provider());
        match self {
            Self::Anthropic => {
                Box::new(Anthropic::new(Arc::clone(net), keys, "claude-opus-5-5").at(url))
            }
            Self::OpenAi => Box::new(OpenAiCompatible::new(
                Arc::clone(net),
                keys,
                &format!("{url}/v1"),
                "qwen2.5:0.5b",
            )),
        }
    }

    /// The adapter, pointed at `url` with a key, waiting at most `wait`
    /// for each piece of the answer.
    fn make_waiting(
        self,
        net: &Arc<acw_net::Net>,
        url: &str,
        wait: std::time::Duration,
    ) -> Box<dyn Provider> {
        let (keychain, _) = common::keychain(self.provider(), Some(KEY));
        let keys = Keys::new(keychain, self.provider());
        match self {
            Self::Anthropic => Box::new(
                Anthropic::new(Arc::clone(net), keys, "claude-opus-5-5")
                    .at(url)
                    .idle_timeout(wait),
            ),
            Self::OpenAi => Box::new(
                OpenAiCompatible::new(Arc::clone(net), keys, &format!("{url}/v1"), "qwen2.5:0.5b")
                    .idle_timeout(wait),
            ),
        }
    }

    /// Checks the request line and headers of a request the adapter sent.
    fn check_head(self, got: &Got) {
        assert_eq!(
            got.header("content-type").as_deref(),
            Some("application/json")
        );
        match self {
            Self::Anthropic => {
                assert!(
                    got.head.starts_with("POST /v1/messages HTTP/1.1"),
                    "{}",
                    got.head
                );
                assert_eq!(got.header("x-api-key").as_deref(), Some(KEY));
                assert_eq!(
                    got.header("anthropic-version").as_deref(),
                    Some(anthropic::API_VERSION)
                );
                assert_eq!(got.header("authorization"), None);
            }
            Self::OpenAi => {
                assert!(
                    got.head.starts_with("POST /v1/chat/completions HTTP/1.1"),
                    "{}",
                    got.head
                );
                // Plain http, but to this computer: the key goes.
                assert_eq!(
                    got.header("authorization").as_deref(),
                    Some(format!("Bearer {KEY}").as_str())
                );
                assert_eq!(got.header("x-api-key"), None);
            }
        }
    }
}

/// Which recorded cases run, and what they ask.
#[derive(Clone, Copy)]
enum Cases {
    /// The cases of the plain conversation.
    Chat,
    /// The cases in `tools/`, of a tool loop.
    Tools,
}

impl Cases {
    fn folder(self, adapter: Adapter) -> std::path::PathBuf {
        let folder = common::recordings(adapter.provider());
        match self {
            Self::Chat => folder,
            Self::Tools => folder.join("tools"),
        }
    }

    fn request(self) -> ChatRequest {
        match self {
            Self::Chat => common::conversation(true, 1024),
            Self::Tools => common::tool_conversation(),
        }
    }

    /// The fewest cases the folder holds, so a lost file shows.
    fn at_least(self) -> usize {
        match self {
            Self::Chat => 6,
            Self::Tools => 3,
        }
    }
}

/// The reply's content as an expectation writes it.
fn content_json(content: &[Part]) -> Value {
    content
        .iter()
        .map(|part| match part {
            Part::Text(text) => json!({ "text": text }),
            Part::ToolCall(call) => {
                json!({ "tool_call": { "id": call.id, "name": call.name, "input": call.input } })
            }
            Part::Opaque(opaque) => {
                json!({ "opaque": { "provider": opaque.provider, "data": opaque.data } })
            }
            other => json!({ "unexpected": format!("{other:?}") }),
        })
        .collect()
}

/// Runs every recorded case of `adapter` in `cases`.
async fn replay_all(adapter: Adapter, cases: Cases) {
    let folder = cases.folder(adapter);
    let request_file = folder.join("request.json");
    if std::env::var_os("ACW_BLESS").is_some() {
        // Writes the request the adapter sends now, for review in the diff.
        let replay = Replay::start(200, Vec::new(), 7, Ending::Close).await;
        let provider = adapter.make(&common::net(true), &replay.url(), Some(KEY));
        let _ = ask(provider.as_ref(), &cases.request()).await;
        let body = serde_json::to_string_pretty(&replay.got().unwrap().json()).unwrap();
        fs::write(&request_file, format!("{body}\n")).unwrap();
    }
    let expected_request: Value =
        serde_json::from_str(&fs::read_to_string(request_file).unwrap()).unwrap();
    let mut found: Vec<_> = fs::read_dir(&folder)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.to_string_lossy().ends_with(".expect.json"))
        .collect();
    found.sort();
    assert!(
        found.len() >= cases.at_least(),
        "too few cases in {}",
        folder.display()
    );
    for case in found {
        replay_one(adapter, &case, &cases.request(), &expected_request).await;
    }
}

async fn replay_one(
    adapter: Adapter,
    case: &Path,
    request: &ChatRequest,
    expected_request: &Value,
) {
    let name = case.to_string_lossy().replace(".expect.json", "");
    let expect: Value = serde_json::from_str(&fs::read_to_string(case).unwrap()).unwrap();
    let status = expect["http_status"].as_u64().unwrap_or(200) as u16;
    let answer = if status == 200 {
        fs::read(format!("{name}.sse")).unwrap()
    } else {
        fs::read(format!("{name}.json")).unwrap()
    };
    // Pieces of 7 bytes cut events, lines and characters at odd places.
    let replay = Replay::start(status, answer, 7, Ending::Close).await;
    let net = common::net(true);
    let provider = adapter.make(&net, &replay.url(), Some(KEY));
    let outcome = ask(provider.as_ref(), request).await;

    let got = replay.got().unwrap();
    adapter.check_head(&got);
    assert_eq!(&got.json(), expected_request, "{name}: request");

    assert_eq!(
        outcome.text,
        expect["text"].as_str().unwrap(),
        "{name}: text"
    );
    match (&outcome.result, expect.get("error")) {
        (Ok(reply), None) => {
            let stop = match reply.stop {
                Stop::End => "end",
                Stop::MaxTokens => "max_tokens",
                Stop::ToolUse => "tool_use",
            };
            assert_eq!(stop, expect["stop"], "{name}: stop");
            // The text the sink got is the text of the reply's content.
            let said: String = reply
                .content
                .iter()
                .filter_map(|p| match p {
                    Part::Text(text) => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(said, outcome.text, "{name}: content text");
            if let Some(content) = expect.get("content") {
                assert_eq!(&content_json(&reply.content), content, "{name}: content");
            }
            // F-302: a model that reasons says so, as it streams and at
            // the end.
            if let Some(thought) = expect.get("thought") {
                assert_eq!(&json!(reply.thought), thought, "{name}: thought");
                assert_eq!(&json!(outcome.thought), thought, "{name}: thinking piece");
            }
            assert_eq!(
                common::usage_json(reply.usage),
                expect["usage"],
                "{name}: usage"
            );
        }
        (Err(err), Some(error)) => {
            assert_eq!(err.code(), error["code"], "{name}: code");
            assert_eq!(err.to_string(), error["detail"], "{name}: detail");
            // F-305: a reply lost to a broken call is billed all the same.
            if let GatewayError::BadCall { usage, .. } = err {
                assert_eq!(common::usage_json(*usage), error["usage"], "{name}: usage");
            }
        }
        (result, _) => panic!("{name}: {result:?} is not what {} expects", case.display()),
    }
    assert!(
        !format!("{:?}", outcome.result).contains(KEY),
        "{name}: the key came back"
    );
    // One connection, to this computer, named for the provider.
    let log = net.log().connections;
    assert_eq!(log.len(), 1, "{name}");
    assert_eq!(log[0].purpose, adapter.provider());
    assert!(log[0].allowed);
}

#[tokio::test]
async fn the_anthropic_adapter_reads_every_recorded_answer() {
    replay_all(Adapter::Anthropic, Cases::Chat).await;
}

#[tokio::test]
async fn the_openai_compatible_adapter_reads_every_recorded_answer() {
    replay_all(Adapter::OpenAi, Cases::Chat).await;
}

#[tokio::test]
async fn the_anthropic_adapter_reads_every_recorded_tool_call() {
    replay_all(Adapter::Anthropic, Cases::Tools).await;
}

#[tokio::test]
async fn the_openai_compatible_adapter_reads_every_recorded_tool_call() {
    replay_all(Adapter::OpenAi, Cases::Tools).await;
}

#[tokio::test]
async fn each_piece_of_text_reaches_the_sink_as_it_arrives() {
    let folder = common::recordings(anthropic::PROVIDER);
    let replay = Replay::start(
        200,
        fs::read(folder.join("text.sse")).unwrap(),
        4096,
        Ending::Close,
    )
    .await;
    let net = common::net(true);
    let provider = Adapter::Anthropic.make(&net, &replay.url(), Some(KEY));
    let outcome = ask(provider.as_ref(), &common::conversation(true, 1024)).await;
    assert_eq!(outcome.text, "Pong ✓");
    // Two text deltas, two pieces; the thinking block gives none.
    assert_eq!(outcome.pieces, 2);
}

#[tokio::test]
async fn dropping_a_reply_closes_its_connection() {
    for adapter in [Adapter::Anthropic, Adapter::OpenAi] {
        let answer = match adapter {
            Adapter::Anthropic => {
                "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Thinking\"}}\n\n"
            }
            Adapter::OpenAi => {
                "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Thinking\"},\"finish_reason\":null}]}\n\n"
            }
        };
        let mut replay = Replay::start(200, answer.as_bytes().to_vec(), 4096, Ending::Hang).await;
        let net = common::net(true);
        let provider = adapter.make(&net, &replay.url(), Some(KEY));
        let request = common::conversation(false, 1024);
        let mut text = String::new();
        {
            let mut sink = |piece: Piece| text.push_str(piece.text());
            let mut chat = provider.chat(&request, &mut sink);
            // The reply waits for more after its first piece.
            let waited =
                tokio::time::timeout(std::time::Duration::from_millis(300), &mut chat).await;
            assert!(waited.is_err(), "the reply should still be running");
        }
        assert_eq!(text, "Thinking");
        // The future is gone; so is the connection (F-309).
        replay.closed().await;
    }
}

#[tokio::test]
async fn without_a_key_the_anthropic_adapter_sends_nothing() {
    let replay = Replay::start(200, Vec::new(), 7, Ending::Close).await;
    let net = common::net(true);
    let provider = Adapter::Anthropic.make(&net, &replay.url(), None);
    let outcome = ask(provider.as_ref(), &common::conversation(false, 64)).await;
    let err = outcome.result.unwrap_err();
    assert_eq!(err.code(), "model_setup");
    assert!(
        err.to_string()
            .contains("no API key is saved for Anthropic"),
        "{err}"
    );
    assert!(net.log().connections.is_empty());
    assert!(replay.got().is_none());
}

#[tokio::test]
async fn local_only_mode_keeps_the_cloud_model_from_being_reached() {
    let net = common::net(true);
    let (keychain, _) = common::keychain(anthropic::PROVIDER, Some(KEY));
    let provider = Anthropic::new(
        Arc::clone(&net),
        Keys::new(keychain, anthropic::PROVIDER),
        "claude-opus-5-5",
    );
    let outcome = ask(&provider, &common::conversation(false, 64)).await;
    let err = outcome.result.unwrap_err();
    assert_eq!(err.code(), "model_unreachable");
    assert_eq!(
        err.to_string(),
        "the model could not be reached: local-only mode is on, and api.anthropic.com is not this computer"
    );
    let log = net.log().connections;
    assert_eq!(log.len(), 1);
    assert_eq!(
        (log[0].host.as_str(), log[0].port, log[0].allowed),
        ("api.anthropic.com", 443, false)
    );
    assert_eq!(log[0].purpose, "anthropic");
}

#[tokio::test]
async fn a_local_server_needs_no_key() {
    let folder = common::recordings(openai::PROVIDER);
    let replay = Replay::start(
        200,
        fs::read(folder.join("text.sse")).unwrap(),
        7,
        Ending::Close,
    )
    .await;
    let net = common::net(true);
    let provider = Adapter::OpenAi.make(&net, &replay.url(), None);
    let outcome = ask(provider.as_ref(), &common::conversation(false, 64)).await;
    assert!(outcome.result.is_ok(), "{:?}", outcome.result);
    assert_eq!(replay.got().unwrap().header("authorization"), None);
}

#[tokio::test]
async fn a_server_that_asks_for_a_key_hears_why_none_came() {
    let replay = Replay::start(
        401,
        br#"{"error":{"message":"Unauthorized","type":"invalid_request_error"}}"#.to_vec(),
        7,
        Ending::Close,
    )
    .await;
    let net = common::net(true);
    let (keychain, store) = common::keychain(openai::PROVIDER, Some(KEY));
    store.fail_with(Some(NetError::KeychainLocked("the user said no".into())));
    let provider = OpenAiCompatible::new(
        Arc::clone(&net),
        Keys::new(keychain, openai::PROVIDER),
        &format!("{}/v1", replay.url()),
        "gpt-5",
    );
    let err = ask(&provider, &common::conversation(false, 64))
        .await
        .result
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "the model refused the request (401): Unauthorized (no key was sent: the key could not \
         be read: the keychain is locked: the user said no)"
    );
}

#[tokio::test]
async fn a_key_a_provider_quotes_back_is_taken_out() {
    for adapter in [Adapter::Anthropic, Adapter::OpenAi] {
        let answer = format!(r#"{{"error":{{"message":"Incorrect API key provided: {KEY}."}}}}"#);
        let replay = Replay::start(401, answer.into_bytes(), 7, Ending::Close).await;
        let net = common::net(true);
        let provider = adapter.make(&net, &replay.url(), Some(KEY));
        let err = ask(provider.as_ref(), &common::conversation(false, 64))
            .await
            .result
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "the model refused the request (401): Incorrect API key provided: [redacted]."
        );
    }
}

#[tokio::test]
async fn an_answer_that_is_not_a_stream_is_garbled() {
    // A server that ignores `stream` and answers the whole reply as JSON.
    let whole = br#"{"choices":[{"index":0,"message":{"role":"assistant","content":"pong"},"finish_reason":"stop"}]}"#;
    let replay = Replay::start_as(200, "application/json", whole.to_vec(), 7, Ending::Close).await;
    let net = common::net(true);
    let provider = Adapter::OpenAi.make(&net, &replay.url(), None);
    let err = ask(provider.as_ref(), &common::conversation(false, 64))
        .await
        .result
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "the model's answer could not be read: the provider answered without an event stream"
    );
}

#[tokio::test]
async fn an_empty_stream_is_garbled() {
    for adapter in [Adapter::Anthropic, Adapter::OpenAi] {
        let replay = Replay::start(200, Vec::new(), 7, Ending::Close).await;
        let net = common::net(true);
        let provider = adapter.make(&net, &replay.url(), Some(KEY));
        let err = ask(provider.as_ref(), &common::conversation(false, 64))
            .await
            .result
            .unwrap_err();
        assert_eq!(err.code(), "model_garbled");
    }
}

#[tokio::test]
async fn a_provider_that_sends_nothing_is_given_up_on() {
    let wait = std::time::Duration::from_millis(200);
    for adapter in [Adapter::Anthropic, Adapter::OpenAi] {
        // No answer at all.
        let mut mute = Replay::start(200, Vec::new(), 7, Ending::Mute).await;
        let net = common::net(true);
        let provider = adapter.make_waiting(&net, &mute.url(), wait);
        let outcome = ask(provider.as_ref(), &common::conversation(false, 64)).await;
        let err = outcome.result.unwrap_err();
        assert_eq!(err.code(), "model_unreachable");
        assert_eq!(
            err.to_string(),
            "the model could not be reached: the provider sent nothing for 0.2 s"
        );
        mute.closed().await;

        // A first piece, then nothing more.
        let answer = match adapter {
            Adapter::Anthropic => {
                "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Thinking\"}}\n\n"
            }
            Adapter::OpenAi => {
                "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Thinking\"},\"finish_reason\":null}]}\n\n"
            }
        };
        let mut stalled = Replay::start(200, answer.as_bytes().to_vec(), 4096, Ending::Hang).await;
        let provider = adapter.make_waiting(&net, &stalled.url(), wait);
        let outcome = ask(provider.as_ref(), &common::conversation(false, 64)).await;
        assert_eq!(outcome.text, "Thinking");
        assert_eq!(outcome.result.unwrap_err().code(), "model_unreachable");
        // The connection does not stay open behind the error.
        stalled.closed().await;
    }
}

#[tokio::test]
async fn a_key_goes_over_plain_http_only_to_this_computer() {
    // `models.test` is another computer's name to the adapter; the guard
    // finds it on this one.
    for (status, answer) in [
        (401, br#"{"error":{"message":"Unauthorized"}}"#.to_vec()),
        (
            200,
            fs::read(common::recordings(openai::PROVIDER).join("text.sse")).unwrap(),
        ),
    ] {
        let replay = Replay::start(status, answer, 7, Ending::Close).await;
        let net = Arc::new(
            acw_net::Net::resolving("models.test", ([127, 0, 0, 1], 0).into(), || {
                "2026-12-18T20:00:00Z".to_string()
            })
            .unwrap(),
        );
        let (keychain, _) = common::keychain(openai::PROVIDER, Some(KEY));
        let provider = OpenAiCompatible::new(
            Arc::clone(&net),
            Keys::new(keychain, openai::PROVIDER),
            &format!("http://models.test:{}/v1", replay.port),
            "qwen2.5:0.5b",
        );
        let outcome = ask(&provider, &common::conversation(false, 64)).await;
        let got = replay.got().unwrap();
        assert_eq!(got.header("authorization"), None, "{status}");
        assert!(!got.head.contains(KEY) && !String::from_utf8_lossy(&got.body).contains(KEY));
        match status {
            401 => assert_eq!(
                outcome.result.unwrap_err().to_string(),
                "the model refused the request (401): Unauthorized (no key was sent: an API key \
                 goes only over https or to this computer)"
            ),
            _ => assert!(outcome.result.is_ok(), "{:?}", outcome.result),
        }
        let log = net.log().connections;
        assert_eq!(
            (log[0].host.as_str(), log[0].allowed),
            ("models.test", true)
        );
    }
}

#[tokio::test]
async fn a_server_lists_its_models_for_the_picker() {
    // Ollama's answer to GET /v1/models, with a name the settings refuse
    // and a repeat.
    let body = br#"{"object":"list","data":[{"id":"qwen3:8b","object":"model","created":1,"owned_by":"library"},{"id":"llama3.2:3b","object":"model"},{"id":"bad name","object":"model"},{"id":"qwen3:8b","object":"model"}]}"#;
    let replay = Replay::start_as(200, "application/json", body.to_vec(), 7, Ending::Close).await;
    let net = common::net(true);
    let (keychain, _) = common::keychain(openai::PROVIDER, Some(KEY));
    let adapter = OpenAiCompatible::new(
        Arc::clone(&net),
        Keys::new(keychain, openai::PROVIDER),
        &format!("{}/v1", replay.url()),
        "",
    );
    let list = adapter.models().await.unwrap();
    assert_eq!(list.names, ["llama3.2:3b", "qwen3:8b"]);
    assert_eq!(list.total, 2);
    let got = replay.got().unwrap();
    assert!(got.head.starts_with("GET /v1/models "), "{}", got.head);
    assert_eq!(
        got.header("authorization"),
        Some(format!("Bearer {KEY}")),
        "the key goes to this computer as for a chat"
    );
    assert_eq!(net.log().connections[0].purpose, openai::PROVIDER);

    // An error answer names the server's message, without the key.
    let refused = Replay::start_as(
        401,
        "application/json",
        format!(r#"{{"error":{{"message":"bad key {KEY}"}}}}"#).into_bytes(),
        64,
        Ending::Close,
    )
    .await;
    let (keychain, _) = common::keychain(openai::PROVIDER, Some(KEY));
    let adapter = OpenAiCompatible::new(
        net,
        Keys::new(keychain, openai::PROVIDER),
        &format!("{}/v1", refused.url()),
        "",
    );
    assert_eq!(
        adapter.models().await,
        Err(GatewayError::Provider {
            status: 401,
            message: "bad key [redacted]".into()
        })
    );
}

#[tokio::test]
async fn a_long_list_of_models_says_how_many_there_are_and_a_keyless_ask_sends_no_key() {
    // OpenRouter offers hundreds; the menu shows the first by name.
    let data: Vec<String> = (0..250)
        .rev()
        .map(|n| format!(r#"{{"id":"vendor/model-{n:03}"}}"#))
        .collect();
    let body = format!(r#"{{"data":[{}]}}"#, data.join(","));
    let replay = Replay::start_as(
        200,
        "application/json",
        body.into_bytes(),
        512,
        Ending::Close,
    )
    .await;
    let adapter = OpenAiCompatible::new(
        common::net(true),
        Keys::none(openai::PROVIDER),
        &format!("{}/v1", replay.url()),
        "",
    );
    let list = adapter.models().await.unwrap();
    assert_eq!(list.total, 250);
    assert_eq!(list.names.len(), openai::MAX_MODELS);
    assert_eq!(list.names[0], "vendor/model-000");
    assert_eq!(list.names[99], "vendor/model-099");
    assert_eq!(
        replay.got().unwrap().header("authorization"),
        None,
        "no key goes without one"
    );
}

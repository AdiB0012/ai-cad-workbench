//! The weekly live check (docs/architecture.md, "Tests"): each adapter
//! against a real provider. It spends money and needs a key, so it is
//! ignored in the normal run:
//!
//! ```text
//! cargo test -p acw-gateway --test live -- --ignored
//! ```
//!
//! - `ACW_LIVE_ANTHROPIC_KEY`, and `ACW_LIVE_ANTHROPIC_MODEL` (default
//!   [`anthropic::DEFAULT_MODEL`]).
//! - `ACW_LIVE_OPENAI_MODEL`, `ACW_LIVE_OPENAI_BASE_URL` (default
//!   [`openai::DEFAULT_BASE_URL`], Ollama on this computer), and
//!   `ACW_LIVE_OPENAI_KEY` if the server takes one. `ACW_LIVE_OPENAI_IMAGES=1`
//!   sends the image too, for a model that reads images.
//! - The `*_calls_a_tool_live` tests run a tool loop: the model must call
//!   a tool, then answer in words from its result. The second request
//!   carries the first reply whole, with Claude's thinking blocks, as the
//!   agent sends it. A small local model may not call tools reliably.
//! - `ACW_LIVE_RECORD=1` also writes the answer as a recording,
//!   `tests/recordings/<provider>/live.sse` with its `live.expect.json`, for
//!   the contract tests. Review it in the diff before committing: it must
//!   hold no key and no account data.
//!
//! A test whose variables are not set fails, so a scheduled run without
//! its secret shows red instead of passing.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

mod common;

use std::env;
use std::fs;
use std::sync::Arc;

use acw_gateway::{
    Anthropic, ChatRequest, Keys, Message, OpenAiCompatible, Part, Piece, Provider, Role, Stop,
    ToolDef, ToolResult, anthropic, openai,
};
use acw_net::{Header, Net};
use common::{Ending, Replay};
use serde_json::json;

fn var(name: &str) -> Option<String> {
    env::var(name).ok().filter(|v| !v.trim().is_empty())
}

fn needed(name: &str) -> String {
    var(name).unwrap_or_else(|| panic!("set {name} for the live check"))
}

/// Asks `provider`, and checks that it answered in words.
async fn check(provider: &dyn Provider, request: &ChatRequest) -> acw_gateway::Reply {
    let mut text = String::new();
    let mut sink = |piece: Piece| text.push_str(piece.text());
    let reply = provider.chat(request, &mut sink).await;
    let reply = reply.unwrap_or_else(|err| panic!("{} failed: {err}", provider.model()));
    println!("{}: {text:?} {reply:?}", provider.model());
    assert!(!text.trim().is_empty(), "{} said nothing", provider.model());
    assert_eq!(reply.stop, Stop::End, "{} was cut off", provider.model());
    reply
}

/// Sends `body` the way the adapter does and keeps the raw answer as a
/// recording, then replays it through `replayed` for its expectation.
async fn record(
    net: &Arc<Net>,
    provider: &str,
    url: &str,
    headers: &[Header<'_>],
    body: serde_json::Value,
    key: Option<&str>,
    replayed: impl FnOnce(&str) -> Box<dyn Provider>,
) {
    let request = net
        .post_json(url, headers, serde_json::to_vec(&body).unwrap())
        .unwrap();
    let mut reply = net.send("live check", request).await.unwrap();
    assert!(reply.status().is_success(), "{}", reply.status());
    let mut answer = Vec::new();
    while let Some(piece) = reply.chunk().await.unwrap() {
        answer.extend_from_slice(&piece);
    }
    let text = String::from_utf8(answer).unwrap();
    if let Some(key) = key {
        assert!(!text.contains(key), "the answer quotes the key");
    }
    let model = body["model"].as_str().unwrap();
    let recorded =
        format!(": Recorded from {model} by the live check (ACW_LIVE_RECORD=1).\n\n{text}");
    let folder = common::recordings(provider);
    fs::write(folder.join("live.sse"), &recorded).unwrap();

    let replay = Replay::start(200, recorded.into_bytes(), 7, Ending::Close).await;
    let provider = replayed(&replay.url());
    let mut said = String::new();
    let mut sink = |piece: Piece| said.push_str(piece.text());
    let reply = provider
        .chat(&common::conversation(true, 1024), &mut sink)
        .await
        .unwrap();
    let expect = json!({
        "text": said,
        "stop": match reply.stop {
            Stop::End => "end",
            Stop::MaxTokens => "max_tokens",
            Stop::ToolUse => "tool_use",
        },
        "usage": common::usage_json(reply.usage),
    });
    fs::write(
        folder.join("live.expect.json"),
        format!("{}\n", serde_json::to_string_pretty(&expect).unwrap()),
    )
    .unwrap();
}

/// What the model must know to use the tool.
const SYSTEM: &str =
    "You are terse. Lengths are in millimetres. Measure with the tools; never guess.";

/// A tool loop with `provider`: it must call `measure`, then answer in
/// words once it has the result. Gives the second reply.
async fn tool_loop(provider: &dyn Provider, system: String) -> acw_gateway::Reply {
    let mut request = ChatRequest {
        system,
        messages: vec![Message {
            role: Role::User,
            parts: vec![Part::Text("How tall along Z is the part plate?".into())],
        }],
        max_tokens: 2048,
        tools: vec![ToolDef {
            name: "measure".into(),
            description: "Measure a part's size along one axis.".into(),
            input_schema: json!({
                "type": "object",
                "required": ["part", "axis"],
                "properties": {
                    "part": { "type": "string" },
                    "axis": { "enum": ["X", "Y", "Z"] }
                },
                "additionalProperties": false
            }),
        }],
    };
    let mut sink = |_: Piece| {};
    let first = provider
        .chat(&request, &mut sink)
        .await
        .unwrap_or_else(|err| panic!("{} failed: {err}", provider.model()));
    println!("{}: {first:?}", provider.model());
    let calls: Vec<_> = first.calls().cloned().collect();
    assert!(!calls.is_empty(), "{} called no tool", provider.model());
    assert_eq!(calls[0].name, "measure");
    request.messages.push(Message {
        role: Role::Assistant,
        parts: first.content.clone(),
    });
    request.messages.push(Message {
        role: Role::User,
        parts: calls
            .iter()
            .map(|call| {
                Part::ToolResult(ToolResult {
                    call_id: call.id.clone(),
                    content: r#"{"ok":true,"measure":{"size_mm":4.0}}"#.into(),
                    is_error: false,
                })
            })
            .collect(),
    });
    check(provider, &request).await
}

#[tokio::test]
#[ignore = "live: needs ACW_LIVE_ANTHROPIC_KEY and spends money"]
async fn anthropic_calls_a_tool_live() {
    let key = needed("ACW_LIVE_ANTHROPIC_KEY");
    let model = var("ACW_LIVE_ANTHROPIC_MODEL").unwrap_or_else(|| anthropic::DEFAULT_MODEL.into());
    let (keychain, _) = common::keychain(anthropic::PROVIDER, Some(&key));
    let adapter = Anthropic::new(
        common::net(false),
        Keys::new(keychain, anthropic::PROVIDER),
        &model,
    );
    // Long enough for the API to cache: it keeps no prompt under 512
    // tokens on the models of the menu.
    let mut system = String::from(SYSTEM);
    for n in 1..=40 {
        system.push_str(&format!(
            "\nPart {n} of the parts list is a plate; ask the tool for its size, never this list."
        ));
    }
    let answer = tool_loop(&adapter, system).await;
    // F-305: the second request reads the first one from the cache.
    assert!(answer.usage.cache_read_tokens > 512, "{:?}", answer.usage);
}

#[tokio::test]
#[ignore = "live: needs ACW_LIVE_OPENAI_MODEL and a running server"]
async fn openai_compatible_calls_a_tool_live() {
    let model = needed("ACW_LIVE_OPENAI_MODEL");
    let base_url =
        var("ACW_LIVE_OPENAI_BASE_URL").unwrap_or_else(|| openai::DEFAULT_BASE_URL.into());
    let base_url = OpenAiCompatible::check_base_url(&base_url).unwrap();
    let key = var("ACW_LIVE_OPENAI_KEY");
    let (keychain, _) = common::keychain(openai::PROVIDER, key.as_deref());
    let adapter = OpenAiCompatible::new(
        common::net(false),
        Keys::new(keychain, openai::PROVIDER),
        &base_url,
        &model,
    );
    tool_loop(&adapter, SYSTEM.into()).await;
}

#[tokio::test]
#[ignore = "live: needs ACW_LIVE_ANTHROPIC_KEY and spends money"]
async fn anthropic_answers_live() {
    let key = needed("ACW_LIVE_ANTHROPIC_KEY");
    let model = var("ACW_LIVE_ANTHROPIC_MODEL").unwrap_or_else(|| anthropic::DEFAULT_MODEL.into());
    let net = common::net(false);
    let (keychain, _) = common::keychain(anthropic::PROVIDER, Some(&key));
    let adapter = Anthropic::new(
        Arc::clone(&net),
        Keys::new(keychain, anthropic::PROVIDER),
        &model,
    );
    let request = common::conversation(true, 1024);
    let reply = check(&adapter, &request).await;
    assert!(reply.usage.input_tokens > 0 && reply.usage.output_tokens > 0);

    if var("ACW_LIVE_RECORD").is_some() {
        let headers = [
            Header::Secret("x-api-key", &key),
            Header::Plain("anthropic-version", anthropic::API_VERSION),
        ];
        let net_for_replay = common::net(true);
        record(
            &net,
            anthropic::PROVIDER,
            &adapter.url(),
            &headers,
            adapter.body(&request),
            Some(&key),
            |url| {
                let (keychain, _) = common::keychain(anthropic::PROVIDER, Some("sk-replay"));
                Box::new(
                    Anthropic::new(
                        net_for_replay,
                        Keys::new(keychain, anthropic::PROVIDER),
                        anthropic::DEFAULT_MODEL,
                    )
                    .at(url),
                )
            },
        )
        .await;
    }
}

#[tokio::test]
#[ignore = "live: needs ACW_LIVE_OPENAI_MODEL and a running server"]
async fn openai_compatible_answers_live() {
    let model = needed("ACW_LIVE_OPENAI_MODEL");
    let base_url =
        var("ACW_LIVE_OPENAI_BASE_URL").unwrap_or_else(|| openai::DEFAULT_BASE_URL.into());
    let base_url = OpenAiCompatible::check_base_url(&base_url).unwrap();
    let key = var("ACW_LIVE_OPENAI_KEY");
    let images = var("ACW_LIVE_OPENAI_IMAGES").is_some();
    let net = common::net(false);
    let (keychain, _) = common::keychain(openai::PROVIDER, key.as_deref());
    let adapter = OpenAiCompatible::new(
        Arc::clone(&net),
        Keys::new(keychain, openai::PROVIDER),
        &base_url,
        &model,
    );
    let request = common::conversation(images, 1024);
    check(&adapter, &request).await;

    if var("ACW_LIVE_RECORD").is_some() {
        let bearer = key.as_ref().map(|k| format!("Bearer {k}"));
        let headers: Vec<Header<'_>> = bearer
            .iter()
            .map(|b| Header::Secret("authorization", b))
            .collect();
        let net_for_replay = common::net(true);
        record(
            &net,
            openai::PROVIDER,
            &adapter.url(),
            &headers,
            adapter.body(&request),
            key.as_deref(),
            |url| {
                let (keychain, _) = common::keychain(openai::PROVIDER, None);
                Box::new(OpenAiCompatible::new(
                    net_for_replay,
                    Keys::new(keychain, openai::PROVIDER),
                    &format!("{url}/v1"),
                    "qwen2.5:0.5b",
                ))
            },
        )
        .await;
    }
}

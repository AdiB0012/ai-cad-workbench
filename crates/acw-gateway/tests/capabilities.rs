//! Capability detection against the answers each kind of server gives
//! (F-302): Anthropic's Models API, and for the OpenAI-compatible adapter
//! Ollama, LM Studio, llama.cpp server, OpenRouter and vLLM. The answers
//! are written from each server's documented format; a test server on
//! this computer gives them by path.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

mod common;

use acw_gateway::{
    Anthropic, Capabilities, GatewayError, Keys, OpenAiCompatible, Part, Piece, Provider, Source,
    Stop, anthropic, openai,
};
use common::Routes;
use serde_json::json;

const KEY: &str = "sk-made-up-key-for-tests";

fn local(routes: &Routes, model: &str) -> OpenAiCompatible {
    let (keychain, _) = common::keychain(openai::PROVIDER, Some(KEY));
    OpenAiCompatible::new(
        common::net(true),
        Keys::new(keychain, openai::PROVIDER),
        &format!("{}/v1", routes.url()),
        model,
    )
}

/// Ollama's answer to `GET /v1/models`: names only.
fn ollama_list(model: &str) -> String {
    json!({ "object": "list", "data": [
        { "id": model, "object": "model", "created": 1, "owned_by": "library" }
    ]})
    .to_string()
}

#[tokio::test]
async fn ollama_says_a_text_model_takes_no_images() {
    // The model of the bug on ACW-44: qwen2.5:7b completes text and calls
    // tools, but reads no images.
    let show = json!({
        "parameters": "stop \"<|im_end|>\"",
        "details": { "family": "qwen2", "parameter_size": "7.6B" },
        "model_info": { "general.architecture": "qwen2", "qwen2.context_length": 32768 },
        "capabilities": ["completion", "tools"]
    });
    // Loaded, it runs with Ollama's own window, not the one it was
    // trained for.
    let running = json!({ "models": [
        { "name": "qwen2.5:7b", "model": "qwen2.5:7b", "size_vram": 5_000_000_000_u64, "context_length": 4096 }
    ]});
    let routes = Routes::start(vec![
        ("GET /v1/models", 200, ollama_list("qwen2.5:7b")),
        ("POST /api/show", 200, show.to_string()),
        ("GET /api/ps", 200, running.to_string()),
    ])
    .await;
    let detection = local(&routes, "qwen2.5:7b").detect().await.unwrap();
    assert_eq!(detection.source, Some(Source::Ollama));
    assert_eq!(
        detection.found,
        Capabilities {
            tools: Some(true),
            images: Some(false),
            structured_output: Some(true),
            streaming: Some(true),
            thinking: Some(false),
            context_tokens: Some(4096),
            output_tokens: None,
        }
    );
    assert_eq!(
        routes.asked(),
        ["GET /v1/models", "POST /api/show", "GET /api/ps"]
    );
    let show_request = &routes.got()[1];
    assert_eq!(show_request.json(), json!({ "model": "qwen2.5:7b" }));
    assert_eq!(
        show_request.header("authorization"),
        Some(format!("Bearer {KEY}")),
        "the key goes to this computer, as for a chat"
    );
}

#[tokio::test]
async fn ollama_says_a_model_thinks_and_reads_images() {
    // qwen3-vl:8b, the thinking variant, with a context its Modelfile sets.
    let show = json!({
        "parameters": "num_ctx 8192\ntemperature 0.7",
        "model_info": { "general.architecture": "qwen3vl", "qwen3vl.context_length": 262144 },
        "capabilities": ["completion", "vision", "tools", "thinking"]
    });
    let routes = Routes::start(vec![
        ("GET /v1/models", 200, ollama_list("qwen3-vl:8b")),
        ("POST /api/show", 200, show.to_string()),
    ])
    .await;
    let found = local(&routes, "qwen3-vl:8b").detect().await.unwrap().found;
    assert_eq!(found.images, Some(true));
    assert_eq!(found.thinking, Some(true));
    assert_eq!(
        found.context_tokens,
        Some(8192),
        "the context the server runs it with"
    );
}

#[tokio::test]
async fn a_model_ollama_has_not_loaded_leaves_its_window_open() {
    // Not loaded and no `num_ctx`: the length it was trained for is not
    // the window Ollama will give it.
    let show = json!({
        "model_info": { "general.architecture": "qwen3", "qwen3.context_length": 40960 },
        "capabilities": ["completion", "tools", "thinking"]
    });
    let routes = Routes::start(vec![
        ("GET /v1/models", 200, ollama_list("qwen3")),
        ("POST /api/show", 200, show.to_string()),
        ("GET /api/ps", 200, json!({ "models": [] }).to_string()),
    ])
    .await;
    let found = local(&routes, "qwen3").detect().await.unwrap().found;
    assert_eq!(found.thinking, Some(true));
    assert_eq!(found.context_tokens, None);
    // A newer Ollama says the window it serves, and a name without a tag
    // is its `latest`.
    let serving = json!({ "capabilities": ["completion"], "serving_context_length": 32768 });
    assert_eq!(
        openai::from_ollama(&serving).unwrap().context_tokens,
        Some(32768)
    );
    let running = json!({ "models": [{ "name": "qwen3:latest", "context_length": 8192 }] });
    assert_eq!(
        openai::ollama_running_context(&running, "qwen3"),
        Some(8192)
    );
    assert_eq!(openai::ollama_running_context(&running, "qwen3:8b"), None);
    // A model in Ollama's cloud has the whole length it was trained for.
    let cloud = json!({
        "capabilities": ["completion", "tools"],
        "remote_host": "https://ollama.com:443",
        "remote_model": "gpt-oss:120b",
        "model_info": { "general.architecture": "gptoss", "gptoss.context_length": 131_072 }
    });
    assert_eq!(
        openai::from_ollama(&cloud).unwrap().context_tokens,
        Some(131_072)
    );
}

#[tokio::test]
async fn a_model_ollama_has_not_loaded_is_loaded_to_learn_its_window() {
    // F-307: Ollama picks the window as it loads the model, so until then
    // nobody knows it. Detection only asks; `load` loads.
    let show = json!({ "capabilities": ["completion", "tools", "vision"] });
    let loaded = json!({
        "model": "qwen3-vl:8b", "response": "", "done": true, "done_reason": "load"
    });
    let running = json!({ "models": [
        { "name": "qwen3-vl:8b", "model": "qwen3-vl:8b", "context_length": 4096 }
    ]});
    let nothing = json!({ "models": [] }).to_string();
    let routes = Routes::start(vec![
        ("GET /v1/models", 200, ollama_list("qwen3-vl:8b")),
        ("POST /api/show", 200, show.to_string()),
        ("GET /api/ps", 200, nothing.clone()),
        ("GET /api/ps", 200, nothing),
        ("GET /api/ps", 200, running.to_string()),
        ("POST /api/generate", 200, loaded.to_string()),
    ])
    .await;
    let model = local(&routes, "qwen3-vl:8b");
    let asked = ["GET /v1/models", "POST /api/show", "GET /api/ps"];
    assert_eq!(model.detect().await.unwrap().found.context_tokens, None);
    assert_eq!(routes.asked(), asked, "a question loads no model");

    let provider: &dyn Provider = &model;
    let detection = provider.load().await.unwrap();
    assert_eq!(detection.source, Some(Source::Ollama));
    assert_eq!(detection.found.context_tokens, Some(4096));
    assert_eq!(routes.asked()[3..6], asked);
    assert_eq!(routes.asked()[6], "POST /api/generate");
    assert_eq!(routes.got()[6].json(), json!({ "model": "qwen3-vl:8b" }));
    assert_eq!(routes.asked()[7..], asked);

    // A model whose window is known is not loaded for it.
    provider.load().await.unwrap();
    assert_eq!(routes.asked()[10..], asked);
}

#[tokio::test]
async fn a_model_that_does_not_load_says_why() {
    let show = json!({ "capabilities": ["completion", "tools"] });
    let memory = "model requires more system memory (6.1 GiB) than is available (3.2 GiB)";
    let routes = Routes::start(vec![
        ("GET /v1/models", 200, ollama_list("qwen3:32b")),
        ("POST /api/show", 200, show.to_string()),
        ("GET /api/ps", 200, json!({ "models": [] }).to_string()),
        (
            "POST /api/generate",
            500,
            json!({ "error": memory }).to_string(),
        ),
    ])
    .await;
    let err = local(&routes, "qwen3:32b").load().await.unwrap_err();
    assert_eq!(
        err,
        GatewayError::Provider {
            status: 500,
            message: memory.into()
        }
    );
}

#[tokio::test]
async fn a_request_over_the_window_says_which_window_the_server_has() {
    // F-307: Ollama's refusal names no size. The model is loaded by then,
    // so Ollama can be asked for it.
    let refused = json!({ "error": {
        "message": "the prompt is longer than the context length currently available to the \
                    model; shorten the prompt, adjust the context length in settings, or use \
                    a model with a longer context length",
        "type": "invalid_request_error", "param": null, "code": null
    }});
    let running = json!({ "models": [{ "name": "qwen3-vl:8b", "context_length": 4096 }] });
    let show = json!({ "capabilities": ["completion", "tools", "vision"] });
    let routes = Routes::start(vec![
        ("POST /v1/chat/completions", 400, refused.to_string()),
        ("GET /v1/models", 200, ollama_list("qwen3-vl:8b")),
        ("POST /api/show", 200, show.to_string()),
        ("GET /api/ps", 200, running.to_string()),
    ])
    .await;
    let model = local(&routes, "qwen3-vl:8b");
    let mut sink = |_: Piece<'_>| {};
    let err = model
        .chat(&common::tool_conversation(), &mut sink)
        .await
        .unwrap_err();
    let GatewayError::TooLong { message, window } = err else {
        panic!("{err:?}");
    };
    assert!(message.starts_with("the prompt is longer"), "{message}");
    assert_eq!(window, Some(4096));
}

#[tokio::test]
async fn a_server_that_refuses_the_key_says_so() {
    // Every endpoint wants a key the app does not have, or not this one:
    // the refusal is named, not taken for a model that says nothing.
    let refusal =
        json!({ "error": { "message": "Invalid API key", "type": "invalid_request_error" } })
            .to_string();
    let routes = Routes::start(vec![
        ("GET /v1/models", 401, refusal.clone()),
        ("POST /api/show", 401, refusal.clone()),
        ("GET /api/v1/models", 401, refusal.clone()),
        ("GET /props", 401, refusal),
    ])
    .await;
    let err = local(&routes, "qwen3:8b").detect().await.unwrap_err();
    assert!(
        matches!(err, GatewayError::Provider { status: 401, .. }),
        "{err:?}"
    );
    // A server that only lacks the list still says nothing, and no error.
    let routes = Routes::start(vec![]).await;
    let detection = local(&routes, "qwen3:8b").detect().await.unwrap();
    assert_eq!(detection.source, None);
}

#[tokio::test]
async fn lm_studio_says_what_its_loaded_model_can_do() {
    let list = json!({ "models": [
        {
            "type": "llm", "key": "google/gemma-4-26b", "max_context_length": 262144,
            "capabilities": { "vision": true, "trained_for_tool_use": true,
                              "reasoning": { "allowed_options": ["off", "on"], "default": "on" } },
            "loaded_instances": [{ "id": "google/gemma-4-26b", "config": { "context_length": 4096 } }]
        },
        { "type": "embedding", "key": "nomic-embed-text" }
    ]});
    let routes = Routes::start(vec![
        (
            "GET /v1/models",
            200,
            json!({ "data": [{ "id": "google/gemma-4-26b", "object": "model" }] }).to_string(),
        ),
        ("GET /api/v1/models", 200, list.to_string()),
    ])
    .await;
    let detection = local(&routes, "google/gemma-4-26b").detect().await.unwrap();
    assert_eq!(detection.source, Some(Source::LmStudio));
    assert_eq!(detection.found.images, Some(true));
    assert_eq!(detection.found.tools, Some(true));
    assert_eq!(detection.found.thinking, Some(true));
    assert_eq!(detection.found.context_tokens, Some(4096), "as loaded");
    assert_eq!(
        routes.asked(),
        ["GET /v1/models", "POST /api/show", "GET /api/v1/models"],
        "Ollama's endpoint was tried first and was not there"
    );
}

#[tokio::test]
async fn llama_cpp_server_says_its_context_and_images() {
    let list = json!({ "object": "list", "data": [{
        "id": "gemma-3-4b-it", "object": "model", "owned_by": "llamacpp",
        "architecture": { "input_modalities": ["text", "image"], "output_modalities": ["text"] },
        "meta": { "n_ctx_train": 131072, "n_params": 4000000000_u64 }
    }]});
    let props = json!({
        "default_generation_settings": { "n_ctx": 8192 },
        "modalities": { "vision": true },
        "chat_template_caps": { "supports_tool_calls": true }
    });
    let routes = Routes::start(vec![
        ("GET /v1/models", 200, list.to_string()),
        ("GET /props", 200, props.to_string()),
    ])
    .await;
    let detection = local(&routes, "gemma-3-4b-it").detect().await.unwrap();
    assert_eq!(detection.source, Some(Source::LlamaCpp));
    assert_eq!(detection.found.images, Some(true));
    assert_eq!(detection.found.tools, Some(true));
    assert_eq!(
        detection.found.context_tokens,
        Some(8192),
        "the context it runs with, over the one it was trained for"
    );
    assert_eq!(
        routes.asked().last().map(String::as_str),
        Some("GET /props")
    );
}

#[tokio::test]
async fn openrouter_s_list_says_it_all_and_nothing_else_is_asked() {
    let list = json!({ "data": [{
        "id": "qwen/qwen3-vl-8b-thinking",
        "context_length": 131072,
        "architecture": { "input_modalities": ["text", "image"], "output_modalities": ["text"] },
        "top_provider": { "context_length": 131072, "max_completion_tokens": 32768 },
        "supported_parameters": ["tools", "tool_choice", "reasoning", "include_reasoning",
                                 "structured_outputs", "response_format", "max_tokens"]
    }]});
    let routes = Routes::start(vec![("GET /api/v1/models", 200, list.to_string())]).await;
    let adapter = OpenAiCompatible::new(
        common::net(true),
        Keys::none(openai::PROVIDER),
        &format!("{}/api/v1", routes.url()),
        "qwen/qwen3-vl-8b-thinking",
    );
    let detection = adapter.detect().await.unwrap();
    assert_eq!(detection.source, Some(Source::ModelList));
    assert_eq!(
        detection.found,
        Capabilities {
            tools: Some(true),
            images: Some(true),
            structured_output: Some(true),
            streaming: None,
            thinking: Some(true),
            context_tokens: Some(131072),
            output_tokens: Some(32768),
        }
    );
    assert_eq!(routes.asked(), ["GET /api/v1/models"]);
}

#[tokio::test]
async fn vllm_names_its_context_and_a_silent_server_nothing() {
    let list = json!({ "object": "list", "data": [{
        "id": "Qwen/Qwen3-8B", "object": "model", "owned_by": "vllm", "max_model_len": 40960
    }]});
    let routes = Routes::start(vec![("GET /v1/models", 200, list.to_string())]).await;
    let detection = local(&routes, "Qwen/Qwen3-8B").detect().await.unwrap();
    assert_eq!(detection.source, Some(Source::ModelList));
    assert_eq!(detection.found.context_tokens, Some(40960));
    assert_eq!(detection.found.images, None, "nobody said");
    assert_eq!(routes.asked().len(), 4, "the list, then each server's own");

    // A server that answers nothing at all has nothing detected.
    let silent = Routes::start(Vec::new()).await;
    let detection = local(&silent, "m").detect().await.unwrap();
    assert_eq!(detection.source, None);
    assert_eq!(detection.found, Capabilities::default());
}

#[tokio::test]
async fn a_server_that_cannot_be_reached_is_a_failure() {
    // Local-only mode keeps a remote server from being asked (F-304).
    let adapter = OpenAiCompatible::new(
        common::net(true),
        Keys::none(openai::PROVIDER),
        "https://openrouter.ai/api/v1",
        "qwen/qwen3-8b",
    );
    let err = adapter.detect().await.unwrap_err();
    assert_eq!(err.code(), "model_unreachable");
}

#[tokio::test]
async fn the_models_api_says_what_a_claude_model_can_do() {
    let answer = json!({
        "id": "claude-sonnet-5-5", "display_name": "Claude Sonnet 5.5",
        "max_input_tokens": 1000000, "max_tokens": 128000,
        "capabilities": {
            "image_input": { "supported": true },
            "structured_outputs": { "supported": true },
            "thinking": { "supported": true }
        }
    });
    let routes = Routes::start(vec![
        ("GET /v1/models/claude-sonnet-5-5", 200, answer.to_string()),
        (
            "GET /v1/models/claude-gone",
            404,
            json!({ "type": "error", "error": { "type": "not_found_error", "message": "model: claude-gone" } })
                .to_string(),
        ),
        (
            "GET /v1/models/claude-opus-5-5",
            529,
            json!({ "type": "error", "error": { "type": "overloaded_error", "message": "Overloaded" } })
                .to_string(),
        ),
        (
            "GET /v1/models/claude-next",
            529,
            json!({ "type": "error", "error": { "type": "overloaded_error", "message": "Overloaded" } })
                .to_string(),
        ),
    ])
    .await;
    let make = |model: &str| {
        let (keychain, _) = common::keychain(anthropic::PROVIDER, Some(KEY));
        Anthropic::new(
            common::net(true),
            Keys::new(keychain, anthropic::PROVIDER),
            model,
        )
        .at(&routes.url())
    };
    let detection = make("claude-sonnet-5-5").detect().await.unwrap();
    assert_eq!(detection.source, Some(Source::AnthropicApi));
    assert_eq!(detection.found.output_tokens, Some(128_000));
    assert_eq!(detection.found.images, Some(true));
    let got = &routes.got()[0];
    assert_eq!(got.header("x-api-key").as_deref(), Some(KEY));
    assert_eq!(
        got.header("anthropic-version").as_deref(),
        Some(anthropic::API_VERSION)
    );
    // A model the API does not know is a failure, not a guess.
    assert_eq!(
        make("claude-gone").detect().await,
        Err(GatewayError::Provider {
            status: 404,
            message: "model: claude-gone".into()
        })
    );
    // An overloaded API says nothing of the model: the app's list stands
    // in for a model on it, and a model it does not name is a failure.
    let listed = make("claude-opus-5-5").detect().await.unwrap();
    assert_eq!(listed.source, Some(Source::ClaudeList));
    assert_eq!(listed.found.images, Some(true));
    assert_eq!(
        make("claude-next").detect().await.unwrap_err().code(),
        "model_refused"
    );
}

#[tokio::test]
async fn a_server_that_cannot_stream_answers_whole() {
    // A whole answer, as llama.cpp server gives one: reasoning, text and a
    // call in one message.
    let answer = json!({
        "id": "chatcmpl-1", "object": "chat.completion",
        "choices": [{
            "index": 0, "finish_reason": "tool_calls",
            "message": {
                "role": "assistant",
                "reasoning_content": "The user wants the plate.",
                "content": "Let me look.",
                "tool_calls": [{ "id": "call_a", "type": "function",
                                 "function": { "name": "measure", "arguments": "{\"part\":\"plate\"}" } }]
            }
        }],
        "usage": { "prompt_tokens": 50, "completion_tokens": 12 }
    });
    let routes = Routes::start(vec![("POST /v1/chat/completions", 200, answer.to_string())]).await;
    let adapter = local(&routes, "gemma").streaming(false);
    let mut pieces = Vec::new();
    let mut sink = |piece: Piece| {
        pieces.push(match piece {
            Piece::Text(text) => text.to_string(),
            Piece::Thinking => "(thinking)".to_string(),
        });
    };
    let reply = adapter
        .chat(&common::conversation(false, 1024), &mut sink)
        .await
        .unwrap();
    assert_eq!(pieces, ["(thinking)", "Let me look."]);
    assert_eq!(reply.stop, Stop::ToolUse);
    assert!(reply.thought);
    assert_eq!(reply.usage.input_tokens, 50);
    assert_eq!(reply.content[0], Part::Text("Let me look.".into()));
    let call = reply.calls().next().unwrap();
    assert_eq!(
        (call.id.as_str(), call.name.as_str()),
        ("call_a", "measure")
    );
    assert_eq!(call.input, json!({ "part": "plate" }));
    let body = routes.got()[0].json();
    assert_eq!(body["stream"], false);
    assert!(body.get("stream_options").is_none());
    assert_eq!(
        adapter.capabilities().await.map(|d| d.source),
        Ok(None),
        "the trait answers the same detection"
    );
}

#[test]
fn the_fixed_values_say_what_each_adapter_decides() {
    let plan = acw_gateway::claude_code::detect("claude-opus-5-5");
    assert_eq!(plan.source, Some(Source::ClaudeList));
    assert_eq!(
        plan.found.tools,
        Some(true),
        "Claude Code calls the app's tools (AD-23)"
    );
    assert_eq!(plan.found.structured_output, Some(false));
    assert_eq!(plan.found.images, Some(true));
    assert_eq!(plan.found.context_tokens, Some(1_000_000));
    let unknown = acw_gateway::claude_code::detect("claude-new");
    assert_eq!(unknown.source, None);
    assert_eq!(unknown.found, acw_gateway::claude_code::FIXED);
}

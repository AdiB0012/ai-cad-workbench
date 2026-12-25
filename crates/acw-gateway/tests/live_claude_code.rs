//! The subscription provider against the real Claude Code on this
//! computer (F-313, AD-22). Both tests need Claude Code installed, so they
//! are ignored in the normal run and are not part of the weekly live check:
//!
//! ```text
//! cargo test -p acw-gateway --test live_claude_code -- --ignored --nocapture
//! ```
//!
//! - `..._on_the_plan` needs a Claude Code that is signed in with a Claude
//!   plan, and counts against the plan's limits.
//!   `ACW_LIVE_CLAUDE_CODE_MODEL` picks the model (default
//!   [`claude_code::DEFAULT_MODEL`]).
//! - `..._tells_the_model_of_no_language` needs no account: a stand-in for
//!   Anthropic's API on this computer answers. It prints what Claude Code
//!   itself adds to a request, so run it again after an update of it.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

mod common;

use std::sync::Arc;

use acw_gateway::claude_code::{self, ClaudeCode};
use acw_gateway::{Piece, Provider, Stop};
use serde_json::{Value, json};

#[tokio::test]
#[ignore = "live: needs Claude Code signed in with a Claude plan"]
async fn claude_code_answers_on_the_plan() {
    let program = claude_code::find().expect("Claude Code is not on this computer");
    let dir = tempfile::tempdir().unwrap();
    let workdir = dir.path().join("claude-code");
    let status = claude_code::check(&program, &workdir).await.unwrap();
    println!("{}: {status:?}", program.display());
    assert_eq!(status.signed_in, Some(true), "sign in to Claude Code first");
    let model = std::env::var("ACW_LIVE_CLAUDE_CODE_MODEL")
        .unwrap_or_else(|_| claude_code::DEFAULT_MODEL.to_string());
    let net = common::net(false);
    let adapter = ClaudeCode::new(Arc::clone(&net), program, workdir, &model);
    let request = common::conversation(true, 1024);
    let mut text = String::new();
    let mut sink = |piece: Piece| text.push_str(piece.text());
    let reply = adapter.chat(&request, &mut sink).await;
    println!("{model}: {text:?} {reply:?}");
    let reply = reply.unwrap();
    assert_eq!(reply.stop, Stop::End);
    assert!(text.to_lowercase().contains("pong"), "{text}");
    assert!(reply.usage.output_tokens > 0);
    assert_eq!(net.log().connections.len(), 1);
}

/// ACW-224: a typed English message got a German answer once, on a German
/// Windows. What Claude Code adds to a request says nothing of the user's
/// language: neither the one in its own settings and memory, nor the
/// system's, nor the time zone. The email address of the sign-in and the
/// path of the app's folder do reach the model, which `memory.md` tells the
/// owner: when an update of Claude Code changes that, this test says so.
#[tokio::test]
#[ignore = "live: needs Claude Code on this computer"]
async fn claude_code_tells_the_model_of_no_language() {
    let program = claude_code::find().expect("Claude Code is not on this computer");
    let dir = tempfile::tempdir().unwrap();
    // A user who set Claude Code to German, on a German system.
    let home = dir.path().join("home");
    std::fs::create_dir(&home).unwrap();
    let account = json!({ "oauthAccount": {
        "accountUuid": "00000000-0000-0000-0000-000000000001",
        "organizationUuid": "00000000-0000-0000-0000-000000000002",
        "emailAddress": "someone@example.com",
    } });
    for (name, text) in [
        ("settings.json", json!({ "language": "german" }).to_string()),
        ("CLAUDE.md", "Antworte immer auf Deutsch.".into()),
        (".claude.json", account.to_string()),
    ] {
        std::fs::write(home.join(name), text).unwrap();
    }
    let workdir = dir.path().join("claude-code");
    let recorded = std::fs::read(common::recordings("anthropic").join("text.sse")).unwrap();
    let api = common::Replay::start(200, recorded, 512, common::Ending::Close).await;
    let mut adapter = ClaudeCode::new(
        common::net(false),
        program,
        workdir.clone(),
        claude_code::DEFAULT_MODEL,
    );
    for (name, value) in [
        ("ANTHROPIC_BASE_URL", api.url().as_str()),
        ("CLAUDE_CODE_OAUTH_TOKEN", "stand-in"),
        ("CLAUDE_CONFIG_DIR", home.to_str().unwrap()),
        ("LANG", "de_DE.UTF-8"),
        ("LC_ALL", "de_DE.UTF-8"),
        ("TZ", "Europe/Berlin"),
    ] {
        adapter = adapter.with_env(name, value);
    }
    let request = common::conversation(true, 1024);
    adapter.chat(&request, &mut |_: Piece| {}).await.unwrap();

    let sent = api.got().unwrap().json();
    let messages = sent["messages"].as_array().unwrap();
    let blocks = messages
        .iter()
        .map(|m| &m["content"])
        .chain([&sent["system"]]);
    let read: Vec<&str> = blocks
        .flat_map(|content| match content {
            Value::String(text) => vec![text.as_str()],
            Value::Array(blocks) => blocks.iter().filter_map(|b| b["text"].as_str()).collect(),
            _ => Vec::new(),
        })
        .collect();
    let read = read.join("\n");
    println!("{read}");
    assert!(read.contains(&request.system));
    assert!(read.contains("Now answer with the single word: pong"));
    assert!(read.contains("someone@example.com"));
    assert!(read.contains(workdir.to_str().unwrap()));
    for word in [
        "german",
        "deutsch",
        "de_de",
        "berlin",
        "timezone",
        "time zone",
        "locale",
    ] {
        assert!(!read.to_lowercase().contains(word), "{word}");
    }
}

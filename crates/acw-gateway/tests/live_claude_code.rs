//! The subscription provider against the real Claude Code on this
//! computer (F-313, AD-22). It needs Claude Code installed and signed in
//! with a Claude plan, and counts against the plan's limits, so it is
//! ignored in the normal run and is not part of the weekly live check:
//!
//! ```text
//! cargo test -p acw-gateway --test live_claude_code -- --ignored --nocapture
//! ```
//!
//! `ACW_LIVE_CLAUDE_CODE_MODEL` picks the model (default
//! [`claude_code::DEFAULT_MODEL`]).

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

mod common;

use std::sync::Arc;

use acw_gateway::claude_code::{self, ClaudeCode};
use acw_gateway::{Piece, Provider, Stop};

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

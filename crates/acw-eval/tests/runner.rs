//! The runner reaches a model as the app does, and ends well when it
//! cannot (ACW-74). No worker, no key and no real model: a server on this
//! computer stands in for one, and the tasks end before any geometry.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;

use acw_eval::Error;
use acw_eval::harness::{Harness, Setup, Window};
use acw_eval::models::ModelSpec;
use acw_eval::task::Suite;

fn setup(out: &Path, model: &str) -> Setup {
    Setup {
        // The worker starts at its first call, and no test makes one.
        python: std::env::current_exe().unwrap(),
        out: out.to_path_buf(),
        model: ModelSpec::parse(model).unwrap(),
        window: Window::Unknown,
        pictures: true,
        anthropic_key: None,
        openai_key: None,
    }
}

/// A server on this computer that answers every request with `status` and
/// an error that says `why`, and its address.
fn refusing(status: &'static str, why: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut head = Vec::new();
            let mut buffer = [0; 4096];
            // The whole request, so the client is not cut off while it
            // sends: the head names the length of the body.
            loop {
                let n = stream.read(&mut buffer).unwrap_or(0);
                head.extend_from_slice(&buffer[..n]);
                let text = String::from_utf8_lossy(&head).to_lowercase();
                let whole = text.split_once("\r\n\r\n").is_some_and(|(h, _)| {
                    let length: usize = h
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .map_or(0, |v| v.trim().parse().unwrap());
                    head.len() >= h.len() + 4 + length
                });
                if n == 0 || whole {
                    break;
                }
            }
            let body = format!(r#"{{"error":{{"message":"{why}"}}}}"#);
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\n\
                 content-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    format!("http://{address}/v1")
}

#[test]
fn each_kind_of_model_connects() {
    let dir = tempfile::tempdir().unwrap();
    let local = setup(
        dir.path(),
        "openai-compatible:qwen3-vl:8b@http://127.0.0.1:9/v1",
    );
    Harness::start(&local).unwrap().shutdown();
    let sized = Setup {
        window: Window::Tokens(32_768),
        ..local
    };
    let harness = Harness::start(&sized).unwrap();
    assert_eq!(harness.window_tokens(), Some(32_768));
    harness.shutdown();
    let claude = Setup {
        anthropic_key: Some("a-made-up-key".into()),
        ..setup(dir.path(), "anthropic:claude-sonnet-5-5")
    };
    Harness::start(&claude).unwrap().shutdown();
}

#[test]
fn claude_without_a_key_does_not_start() {
    let dir = tempfile::tempdir().unwrap();
    let claude = setup(dir.path(), "anthropic:claude-sonnet-5-5");
    let Err(Error::Setup(why)) = Harness::start(&claude) else {
        panic!("it started");
    };
    assert!(why.contains("ACW_LIVE_ANTHROPIC_KEY"), "{why}");
}

/// A used-up credit says nothing about the model: the task has the reason
/// as its error, and no check of it ran.
#[test]
fn a_provider_that_refuses_is_not_the_model_s_failure() {
    let dir = tempfile::tempdir().unwrap();
    let server = refusing("402 Payment Required", "the credit is used up");
    let model = format!("openai-compatible:m@{server}");
    let mut harness = Harness::start(&setup(dir.path(), &model)).unwrap();
    let suite = Suite::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval")).unwrap();
    let tasks = suite.select(&["open-box".to_string()]).unwrap();
    let result = harness.run_task(&suite, tasks[0]);
    harness.shutdown();
    assert!(!result.passed);
    let why = result.error.unwrap();
    assert!(why.contains("the credit is used up"), "{why}");
    assert!(
        result.rounds[0].ended.contains("no plan"),
        "{:?}",
        result.rounds
    );
}

/// The run goes by the app's own rule for a reply that failed (ACW-213):
/// a broken tool call is asked for again, and after the last try the task
/// has failed. That is the model's result, and the run goes on.
#[test]
fn a_broken_tool_call_is_asked_for_again_as_in_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let server = refusing(
        "500 Internal Server Error",
        "invalid character ':' after array element",
    );
    let model = format!("openai-compatible:m@{server}");
    let mut harness = Harness::start(&setup(dir.path(), &model)).unwrap();
    let suite = Suite::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval")).unwrap();
    let tasks = suite.select(&["open-box".to_string()]).unwrap();
    let result = harness.run_task(&suite, tasks[0]);
    harness.shutdown();
    assert!(!result.passed);
    assert_eq!(result.error, None);
    assert_eq!(result.usage.requests, 4);
    let ended = &result.rounds[0].ended;
    assert!(ended.contains("cannot be read"), "{ended}");
}

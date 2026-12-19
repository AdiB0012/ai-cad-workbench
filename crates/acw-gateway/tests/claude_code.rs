//! The subscription provider against Claude Code's recorded output
//! (docs/architecture.md, "Tests"; F-313, AD-22). A stand-in program,
//! `acw-fake-claude-code`, reads the adapter's input and prints a
//! recording from `tests/recordings/claude_code/`, so these tests need
//! neither the real program nor a network.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use acw_gateway::claude_code::{self, ClaudeCode};
use acw_gateway::{GatewayError, Part, Piece, Provider, Reply, Stop, Usage};
use acw_net::Net;
use serde_json::Value;

const FAKE: &str = env!("CARGO_BIN_EXE_acw-fake-claude-code");

/// What a chat call ended in, and the text it streamed.
struct Outcome {
    text: String,
    pieces: usize,
    /// The sink heard that the model thinks.
    thought: bool,
    result: Result<Reply, GatewayError>,
}

/// A test's folders: the app's folder for Claude Code, and where the
/// stand-in writes what it got.
struct Setup {
    dir: tempfile::TempDir,
}

impl Setup {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn workdir(&self) -> PathBuf {
        self.dir.path().join("claude-code")
    }

    fn log(&self) -> PathBuf {
        self.dir.path().join("got.json")
    }

    /// The adapter on `net`, with the stand-in replaying `recording`, then
    /// doing `then`.
    fn adapter(&self, net: &Arc<Net>, recording: Option<&Path>, then: Option<&str>) -> ClaudeCode {
        let mut adapter = ClaudeCode::new(
            Arc::clone(net),
            PathBuf::from(FAKE),
            self.workdir(),
            "claude-opus-5-5",
        )
        .with_env("ACW_FAKE_CLAUDE_LOG", self.log().to_str().unwrap());
        if let Some(recording) = recording {
            adapter = adapter.with_env("ACW_FAKE_CLAUDE_REPLAY", recording.to_str().unwrap());
        }
        if let Some(then) = then {
            adapter = adapter.with_env("ACW_FAKE_CLAUDE_THEN", then);
        }
        adapter
    }

    /// What the stand-in got, once it ran.
    fn got(&self) -> Value {
        serde_json::from_str(&std::fs::read_to_string(self.log()).unwrap()).unwrap()
    }

    /// The names of the files in the app's folder for Claude Code, sorted.
    fn left(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.workdir())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// A launcher script, as version managers and some installers make:
    /// it runs `before`, then the stand-in as its child.
    #[cfg(unix)]
    fn launcher(&self, name: &str, before: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = self.dir.path().join(name);
        std::fs::write(
            &path,
            format!("#!/bin/sh\n{before}'{FAKE}' \"$@\"\nexit $?\n"),
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// The first `lines` lines of the text recording, as a recording.
    fn half(&self, lines: usize) -> PathBuf {
        let half = self.dir.path().join(format!("half-{lines}.jsonl"));
        let text = std::fs::read_to_string(recording("text.jsonl")).unwrap();
        std::fs::write(
            &half,
            text.lines().take(lines).collect::<Vec<_>>().join("\n"),
        )
        .unwrap();
        half
    }
}

/// Whether the process `pid` still runs; a zombie does not.
#[cfg(target_os = "linux")]
fn runs(pid: u32) -> bool {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return false;
    };
    let state = stat
        .rsplit_once(')')
        .and_then(|(_, rest)| rest.trim_start().chars().next());
    !matches!(state, Some('Z' | 'X') | None)
}

/// Waits up to 5 s for the process `pid` to end; whether it did.
#[cfg(target_os = "linux")]
async fn ends(pid: u32) -> bool {
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        if !runs(pid) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}

fn recording(name: &str) -> PathBuf {
    common::recordings(claude_code::PROVIDER).join(name)
}

async fn ask(provider: &dyn Provider, max_tokens: u32) -> Outcome {
    let request = common::conversation(true, max_tokens);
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
    let result = provider.chat(&request, &mut sink).await;
    Outcome {
        text,
        pieces,
        thought,
        result,
    }
}

#[tokio::test]
async fn a_reply_streams_from_claude_code_on_the_user_s_plan() {
    let setup = Setup::new();
    let net = common::net(false);
    let adapter = setup.adapter(&net, Some(&recording("text.jsonl")), None);
    let outcome = ask(&adapter, 321).await;
    assert_eq!(
        outcome.result,
        Ok(Reply {
            stop: Stop::End,
            usage: Usage {
                input_tokens: 42,
                output_tokens: 7
            },
            content: vec![Part::Text("Hello from the fake".into())],
            // The recording thinks before it answers.
            thought: true,
        })
    );
    assert!(outcome.thought, "the window heard that the model thinks");
    assert_eq!(
        outcome.text, "Hello from the fake",
        "thinking is not the reply"
    );
    assert_eq!(outcome.pieces, 3);

    let got = setup.got();
    let request = common::conversation(true, 321);
    assert_eq!(got["input"], ClaudeCode::input(&request));
    assert_eq!(
        got["instructions"].as_str().unwrap(),
        ClaudeCode::instructions(&request)
    );
    assert_eq!(
        Path::new(got["cwd"].as_str().unwrap())
            .canonicalize()
            .unwrap(),
        setup.workdir().canonicalize().unwrap()
    );
    assert_eq!(got["env"]["CLAUDE_CODE_MAX_OUTPUT_TOKENS"], "321");
    assert_eq!(got["env"]["CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"], "1");
    let args: Vec<&str> = got["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect();
    let at = |flag: &str| args.iter().position(|a| *a == flag).unwrap();
    assert_eq!(args[at("--tools") + 1], "", "Claude Code has no tools");
    assert_eq!(args[at("--model") + 1], "claude-opus-5-5");
    // The instructions file goes with the reply, and only the user could
    // read it or open the folder.
    assert!(setup.left().is_empty(), "nothing is left in the folder");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(got["instructions_mode"], 0o600);
        let folder = std::fs::metadata(setup.workdir()).unwrap();
        assert_eq!(folder.permissions().mode() & 0o777, 0o700);
    }
    // The program's own connection is in the log.
    let log = net.log().connections;
    assert_eq!(log.len(), 1);
    assert_eq!(
        (
            log[0].purpose.as_str(),
            log[0].host.as_str(),
            log[0].port,
            log[0].allowed
        ),
        ("claude_code", "api.anthropic.com", 443, true)
    );
}

#[tokio::test]
async fn a_reply_at_its_token_limit_says_it_was_cut_off() {
    let setup = Setup::new();
    let adapter = setup.adapter(
        &common::net(false),
        Some(&recording("max_tokens.jsonl")),
        None,
    );
    let outcome = ask(&adapter, 10).await;
    assert_eq!(outcome.result.unwrap().stop, Stop::MaxTokens);
    assert_eq!(outcome.text, "Hello from the fake");
}

#[tokio::test]
async fn claude_code_without_a_sign_in_says_how_to_sign_in() {
    let setup = Setup::new();
    let adapter = setup.adapter(
        &common::net(false),
        Some(&recording("not_signed_in.jsonl")),
        None,
    );
    let outcome = ask(&adapter, 10).await;
    assert_eq!(outcome.text, "", "the error is not the reply's text");
    let err = outcome.result.unwrap_err();
    assert_eq!(err.code(), "model_setup");
    assert_eq!(
        err.to_string(),
        "the model is not set up: Claude Code is not signed in (Not logged in · Please run /login). Run `claude` in a terminal and sign in with your Claude account, then try again"
    );
}

#[tokio::test]
async fn a_rate_limit_is_the_provider_s_refusal_with_its_status() {
    let setup = Setup::new();
    let adapter = setup.adapter(
        &common::net(false),
        Some(&recording("rate_limited.jsonl")),
        None,
    );
    assert_eq!(
        ask(&adapter, 10).await.result,
        Err(GatewayError::Provider {
            status: 429,
            message: "API Error: Rate limit reached".into()
        })
    );
}

#[tokio::test]
async fn a_program_that_fails_to_start_or_stops_early_says_what_it_printed() {
    let setup = Setup::new();
    let net = common::net(false);
    let err = ask(&setup.adapter(&net, None, Some("fail")), 10)
        .await
        .result
        .unwrap_err();
    assert_eq!(err.code(), "model_setup");
    // The exit status reads as the system words it.
    let exit = if cfg!(windows) {
        "exit code: 1"
    } else {
        "exit status: 1"
    };
    assert!(
        err.to_string().contains(&format!(
            "Claude Code did not start ({exit}): error: unknown option"
        )),
        "{err}"
    );
    assert!(setup.left().is_empty(), "a failure leaves no instructions");
    // Half a reply, then the program ends.
    let half = setup.half(12);
    let outcome = ask(&setup.adapter(&net, Some(&half), Some("fail")), 10).await;
    let err = outcome.result.unwrap_err();
    assert_eq!(err.code(), "model_garbled");
    assert!(
        err.to_string()
            .contains("Claude Code ended before its reply did"),
        "{err}"
    );
    assert!(setup.left().is_empty());
}

#[tokio::test]
async fn a_silent_program_times_out_and_a_dropped_reply_stops_it() {
    let setup = Setup::new();
    let net = common::net(false);
    // Up to the first piece of text.
    let half = setup.half(13);
    let adapter = setup
        .adapter(&net, Some(&half), Some("hang"))
        .idle_timeout(Duration::from_millis(500));
    let outcome = ask(&adapter, 10).await;
    assert_eq!(
        outcome.text, "Hello",
        "what came before the silence streamed"
    );
    assert_eq!(outcome.result.unwrap_err().code(), "model_unreachable");

    // The stop button drops the reply: the call ends at once (F-309).
    let adapter = setup.adapter(&net, Some(&half), Some("hang"));
    let request = common::conversation(false, 10);
    let mut sink = |_: Piece| {};
    let started = Instant::now();
    let dropped = tokio::time::timeout(
        Duration::from_millis(1500),
        adapter.chat(&request, &mut sink),
    )
    .await;
    assert!(
        dropped.is_err(),
        "the program hangs until the reply is dropped"
    );
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn local_only_mode_keeps_claude_code_from_starting_and_stops_it() {
    let setup = Setup::new();
    let net = common::net(true);
    let adapter = setup.adapter(&net, Some(&recording("text.jsonl")), None);
    let err = ask(&adapter, 10).await.result.unwrap_err();
    assert_eq!(err.code(), "model_unreachable");
    assert!(err.to_string().contains("local-only mode is on"), "{err}");
    assert!(!setup.log().exists(), "the program never started");
    let log = net.log().connections;
    assert_eq!(log.len(), 1);
    assert!(!log[0].allowed && log[0].local_only);

    // Turning the mode on while Claude Code works stops it.
    let net = common::net(false);
    let half = setup.half(12);
    let adapter = setup.adapter(&net, Some(&half), Some("hang"));
    let switch = {
        let net = Arc::clone(&net);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(800)).await;
            net.set_local_only(true);
        })
    };
    let outcome = tokio::time::timeout(Duration::from_secs(10), ask(&adapter, 10))
        .await
        .unwrap();
    switch.await.unwrap();
    let err = outcome.result.unwrap_err();
    assert_eq!(err.code(), "model_unreachable");
    assert!(err.to_string().contains("local-only mode is on"), "{err}");
}

#[tokio::test]
async fn a_missing_program_says_where_it_looked() {
    let setup = Setup::new();
    let net = common::net(false);
    let missing = setup.dir.path().join("no-such-claude");
    let adapter = ClaudeCode::new(
        Arc::clone(&net),
        missing.clone(),
        setup.workdir(),
        "claude-opus-5-5",
    );
    let err = ask(&adapter, 10).await.result.unwrap_err();
    assert_eq!(err.code(), "model_setup");
    assert!(
        err.to_string().contains(&format!(
            "Claude Code was not found at {}",
            missing.display()
        )),
        "{err}"
    );
    assert!(
        net.log().connections.is_empty(),
        "a program that never ran made no connection"
    );
}

#[tokio::test]
async fn the_status_check_reads_the_version_and_the_sign_in() {
    let setup = Setup::new();
    let status = claude_code::check(Path::new(FAKE), &setup.workdir())
        .await
        .unwrap();
    assert_eq!(status.version, "2.1.353 (Claude Code)");
    assert_eq!(status.signed_in, Some(true));
    let missing = setup.dir.path().join("no-such-claude");
    assert_eq!(
        claude_code::check(&missing, &setup.workdir())
            .await
            .unwrap_err()
            .code(),
        "model_setup"
    );
}

/// Claude Code says it is not signed in, and ends with code 1.
#[cfg(unix)]
#[tokio::test]
async fn the_status_check_tells_a_signed_out_claude_code() {
    let setup = Setup::new();
    let signed_out = setup.launcher("signed-out", "ACW_FAKE_CLAUDE_SIGNED_IN=0 exec ");
    let status = claude_code::check(&signed_out, &setup.workdir())
        .await
        .unwrap();
    assert_eq!(status.signed_in, Some(false));
}

#[tokio::test]
async fn a_line_that_comes_in_two_writes_is_read_whole() {
    let setup = Setup::new();
    let adapter = setup
        .adapter(&common::net(false), Some(&recording("text.jsonl")), None)
        .with_env("ACW_FAKE_CLAUDE_SPLIT", "1");
    // More than a pipe holds: the adapter's write ends only once the
    // program reads, while the first line is half read.
    let mut request = common::conversation(false, 10);
    request.messages[2]
        .parts
        .push(Part::Text("x".repeat(1024 * 1024)));
    let mut text = String::new();
    let mut sink = |piece: Piece| text.push_str(piece.text());
    let reply = adapter.chat(&request, &mut sink).await;
    assert_eq!(reply.unwrap().stop, Stop::End);
    assert_eq!(text, "Hello from the fake");
}

#[tokio::test]
async fn a_line_over_the_limit_is_garbled() {
    let setup = Setup::new();
    let long = setup.dir.path().join("long.jsonl");
    let pad = "x".repeat(4 * 1024 * 1024 + 1);
    std::fs::write(
        &long,
        format!("{{\"type\":\"system\",\"pad\":\"{pad}\"}}\n"),
    )
    .unwrap();
    let adapter = setup.adapter(&common::net(false), Some(&long), Some("hang"));
    let err = ask(&adapter, 10).await.result.unwrap_err();
    assert_eq!(err.code(), "model_garbled");
    assert!(err.to_string().contains("over 4194304 bytes"), "{err}");
}

#[tokio::test]
async fn instructions_a_crash_left_behind_go_with_the_next_reply() {
    let setup = Setup::new();
    let workdir = setup.workdir();
    std::fs::create_dir_all(&workdir).unwrap();
    for name in ["instructions-1-1.md", "instructions-2-1.md", "notes.md"] {
        std::fs::write(workdir.join(name), "x").unwrap();
    }
    let two_hours_ago = SystemTime::now() - Duration::from_secs(2 * 60 * 60);
    for name in ["instructions-1-1.md", "notes.md"] {
        std::fs::File::options()
            .write(true)
            .open(workdir.join(name))
            .unwrap()
            .set_modified(two_hours_ago)
            .unwrap();
    }
    let adapter = setup.adapter(&common::net(false), Some(&recording("text.jsonl")), None);
    ask(&adapter, 10).await.result.unwrap();
    assert_eq!(
        setup.left(),
        ["instructions-2-1.md", "notes.md"],
        "only an old instructions file goes"
    );
}

/// A launcher, such as npm's `claude.cmd` on Windows or a version
/// manager's script, runs the real program as its child. Stopping the
/// reply, and turning local-only mode on, stop both (F-309, F-304).
#[cfg(target_os = "linux")]
#[tokio::test]
async fn stopping_a_reply_stops_what_the_program_started() {
    let setup = Setup::new();
    let launcher = setup.launcher("claude", "");
    let half = setup.half(12);
    let adapter = |net: &Arc<Net>, pid: &Path| {
        ClaudeCode::new(
            Arc::clone(net),
            launcher.clone(),
            setup.workdir(),
            "claude-opus-5-5",
        )
        .with_env("ACW_FAKE_CLAUDE_REPLAY", half.to_str().unwrap())
        .with_env("ACW_FAKE_CLAUDE_THEN", "hang")
        .with_env("ACW_FAKE_CLAUDE_PID", pid.to_str().unwrap())
    };
    let pid_of = |file: &Path| -> u32 { std::fs::read_to_string(file).unwrap().parse().unwrap() };

    // The stop button drops the reply.
    let stop_pid = setup.dir.path().join("stop.pid");
    let stopped = adapter(&common::net(false), &stop_pid);
    let request = common::conversation(false, 10);
    let mut sink = |_: Piece| {};
    let dropped = tokio::time::timeout(
        Duration::from_millis(1500),
        stopped.chat(&request, &mut sink),
    )
    .await;
    assert!(dropped.is_err(), "the program hangs until it is stopped");
    assert!(ends(pid_of(&stop_pid)).await, "the launcher's child ended");

    // Local-only mode turns on.
    let net = common::net(false);
    let cut_pid = setup.dir.path().join("cut.pid");
    let cut = adapter(&net, &cut_pid);
    let switch = {
        let net = Arc::clone(&net);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(800)).await;
            net.set_local_only(true);
        })
    };
    let outcome = tokio::time::timeout(Duration::from_secs(10), ask(&cut, 10))
        .await
        .unwrap();
    switch.await.unwrap();
    assert_eq!(outcome.result.unwrap_err().code(), "model_unreachable");
    assert!(ends(pid_of(&cut_pid)).await, "the launcher's child ended");
}

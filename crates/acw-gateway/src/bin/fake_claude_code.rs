//! A stand-in for Claude Code in the tests of the subscription provider
//! (F-313): it answers like `claude -p --output-format stream-json`
//! without going online, so the adapter can be tested on any computer.
//!
//! - `ACW_FAKE_CLAUDE_LOG`: a file it writes its arguments, the variables
//!   the adapter sets or removes, and the line it read, as JSON.
//! - `ACW_FAKE_CLAUDE_REPLAY`: a recording whose lines it prints, after it
//!   read its input. Lines that start with `//` are comments.
//! - `ACW_FAKE_CLAUDE_THEN`: what it does after the recording: `hang`
//!   (waits until it is stopped), or `fail` (says so on standard error and
//!   ends with code 1). Otherwise it ends with code 0.
//!
//! `--version` and `auth status --json` answer as Claude Code does.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, Write};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--version"] {
        println!("2.1.353 (Claude Code)");
        return;
    }
    if args == ["auth", "status", "--json"] {
        let signed_in = std::env::var("ACW_FAKE_CLAUDE_SIGNED_IN").as_deref() != Ok("0");
        println!("{{\"loggedIn\": {signed_in}, \"authMethod\": \"claude.ai\"}}");
        return;
    }
    let mut input = String::new();
    std::io::stdin().lock().read_line(&mut input).unwrap();
    if let Ok(log) = std::env::var("ACW_FAKE_CLAUDE_LOG") {
        let env = |name: &str| std::env::var(name).ok();
        let record = serde_json::json!({
            "args": args,
            "cwd": std::env::current_dir().unwrap(),
            "instructions": args
                .iter()
                .position(|a| a == "--system-prompt-file")
                .and_then(|at| std::fs::read_to_string(&args[at + 1]).ok()),
            "env": {
                "ANTHROPIC_API_KEY": env("ANTHROPIC_API_KEY"),
                "ANTHROPIC_AUTH_TOKEN": env("ANTHROPIC_AUTH_TOKEN"),
                "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"),
                "CLAUDE_CODE_MAX_OUTPUT_TOKENS": env("CLAUDE_CODE_MAX_OUTPUT_TOKENS"),
            },
            "input": serde_json::from_str::<serde_json::Value>(&input).unwrap(),
        });
        std::fs::write(log, record.to_string()).unwrap();
    }
    if let Ok(replay) = std::env::var("ACW_FAKE_CLAUDE_REPLAY") {
        let text = std::fs::read_to_string(replay).unwrap();
        let mut out = std::io::stdout().lock();
        for line in text.lines().filter(|l| !l.starts_with("//")) {
            writeln!(out, "{line}").unwrap();
            out.flush().unwrap();
        }
    }
    match std::env::var("ACW_FAKE_CLAUDE_THEN").as_deref() {
        Ok("hang") => loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
        },
        Ok("fail") => {
            eprintln!("error: unknown option '--include-partial-messages'");
            std::process::exit(1);
        }
        _ => {}
    }
}

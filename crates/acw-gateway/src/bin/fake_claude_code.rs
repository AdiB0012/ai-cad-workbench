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
//! - `ACW_FAKE_CLAUDE_SPLIT`: prints the first half of the recording's
//!   first line before it reads its input, and the rest 200 ms after, so
//!   the adapter's write ends while a line is half read.
//! - `ACW_FAKE_CLAUDE_PID`: a file it writes its process id to.
//!
//! `--version` and `auth status --json` answer as Claude Code does; the
//! status ends with code 1 when `ACW_FAKE_CLAUDE_SIGNED_IN` is `0`.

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
        let method = if signed_in { "claude.ai" } else { "none" };
        println!("{{\"loggedIn\": {signed_in}, \"authMethod\": \"{method}\"}}");
        // Claude Code ends with code 1 when nobody is signed in.
        std::process::exit(if signed_in { 0 } else { 1 });
    }
    if let Ok(file) = std::env::var("ACW_FAKE_CLAUDE_PID") {
        std::fs::write(file, std::process::id().to_string()).unwrap();
    }
    let recording: Vec<String> = std::env::var("ACW_FAKE_CLAUDE_REPLAY")
        .map(|replay| {
            std::fs::read_to_string(replay)
                .unwrap()
                .lines()
                .filter(|l| !l.starts_with("//"))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let split = std::env::var_os("ACW_FAKE_CLAUDE_SPLIT").is_some() && !recording.is_empty();
    let mut out = std::io::stdout().lock();
    let mut lines = recording.iter();
    if split {
        let first = lines.next().unwrap();
        let (head, rest) = first.split_at(first.len() / 2);
        write!(out, "{head}").unwrap();
        out.flush().unwrap();
        let mut input = String::new();
        std::io::stdin().lock().read_line(&mut input).unwrap();
        log(&args, &input);
        std::thread::sleep(std::time::Duration::from_millis(200));
        writeln!(out, "{rest}").unwrap();
        out.flush().unwrap();
    } else {
        let mut input = String::new();
        std::io::stdin().lock().read_line(&mut input).unwrap();
        log(&args, &input);
    }
    for line in lines {
        writeln!(out, "{line}").unwrap();
        out.flush().unwrap();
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

/// Writes what it got to `ACW_FAKE_CLAUDE_LOG`, if set.
fn log(args: &[String], input: &str) {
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
            "instructions_mode": instructions_mode(args),
            "input": serde_json::from_str::<serde_json::Value>(input).unwrap(),
        });
        std::fs::write(log, record.to_string()).unwrap();
    }
}

/// Who may read and write the instructions file, as Unix permission bits.
#[cfg(unix)]
fn instructions_mode(args: &[String]) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    let at = args.iter().position(|a| a == "--system-prompt-file")?;
    let meta = std::fs::metadata(&args[at + 1]).ok()?;
    Some(meta.permissions().mode() & 0o777)
}

#[cfg(not(unix))]
fn instructions_mode(_: &[String]) -> Option<u32> {
    None
}

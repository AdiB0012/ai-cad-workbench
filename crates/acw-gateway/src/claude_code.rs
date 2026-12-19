//! Claude on the user's own Claude plan, through the Claude Code the user
//! installed and signed in to (F-313, AD-22). The adapter starts
//! `claude -p` for each reply and speaks its stream-json format on
//! standard input and output, as the Agent SDK does.
//!
//! Claude Code only answers here: its tools, MCP servers, setting files,
//! slash commands and saved sessions are all turned off, so it cannot read
//! or change anything on the computer (F-201). It runs in an empty folder
//! of the app's, without the API key variables of the environment, so it
//! uses the user's sign-in, and without its non-essential traffic, such as
//! telemetry and update checks (NF-16).
//!
//! The program makes its own connection to Anthropic, which the egress
//! guard cannot see. So the adapter records it in the connection log
//! before the program starts, local-only mode refuses it, and turning the
//! mode on stops the program (AD-08, AD-22, F-304).
//!
//! Claude Code reorders conversation lines it is given on standard input,
//! so the conversation goes as one message: the earlier messages as a
//! tagged transcript, with their images, then the new message.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use acw_net::Net;
use base64::Engine;
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::http::{self, clean};
use crate::{Chat, ChatRequest, GatewayError, Part, Provider, Reply, Role, Sink, Stop, Usage};

/// The provider's name, as the settings and the connection log name it.
pub const PROVIDER: &str = "claude_code";

/// The model the settings start with.
pub const DEFAULT_MODEL: &str = "claude-opus-5-5";

/// Where Claude Code sends its requests, as the connection log names
/// them. The program decides this, not the app.
pub const HOST: &str = "api.anthropic.com";
pub const PORT: u16 = 443;

/// The program's name.
pub const PROGRAM: &str = "claude";

/// The most bytes one line of the program's output may have: the same
/// limit as a line of a provider's event stream.
const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;

/// The most bytes of the program's error output that are kept, for the
/// message of a failure.
const MAX_STDERR_BYTES: usize = 64 * 1024;

/// How long a status check waits for each of its two commands.
const CHECK_TIMEOUT: Duration = Duration::from_secs(20);

/// The environment variables the program starts without: with an API key
/// it would bill the key, not the user's plan.
const REMOVED_ENV: [&str; 2] = ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"];

/// What tells the model how the conversation is given, after the agent's
/// own instructions.
const TRANSCRIPT_NOTE: &str = "The user's message may start with <earlier_conversation>: the conversation so far, oldest first, with each message in <user> or <assistant>. Answer the new message that follows it.";

/// Windows: start a console program without a console window.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Numbers each reply's instructions file, so two never share one.
static CALLS: AtomicU64 = AtomicU64::new(0);

/// One Claude model, reached through the user's Claude Code.
#[derive(Debug, Clone)]
pub struct ClaudeCode {
    net: Arc<Net>,
    program: PathBuf,
    workdir: PathBuf,
    model: String,
    wait: Duration,
    /// Variables added to the program's environment, for tests.
    env: Vec<(OsString, OsString)>,
}

impl ClaudeCode {
    /// `model`, reached through the Claude Code at `program`, which runs in
    /// `workdir`: an empty folder of the app's.
    pub fn new(net: Arc<Net>, program: PathBuf, workdir: PathBuf, model: &str) -> Self {
        Self {
            net,
            program,
            workdir,
            model: model.to_string(),
            wait: http::IDLE_TIMEOUT,
            env: Vec::new(),
        }
    }

    /// Waits at most `wait` for each new line of the program's output, in
    /// place of [`IDLE_TIMEOUT`](crate::IDLE_TIMEOUT).
    pub fn idle_timeout(mut self, wait: Duration) -> Self {
        self.wait = wait;
        self
    }

    /// Starts the program with `name` set to `value` as well, such as a
    /// fake program's script in the tests.
    pub fn with_env(mut self, name: &str, value: &str) -> Self {
        self.env.push((name.into(), value.into()));
        self
    }

    /// The program the adapter starts.
    pub fn program(&self) -> &Path {
        &self.program
    }

    /// The program's arguments, with the instructions in `system_file`.
    pub fn args(&self, system_file: &Path) -> Vec<OsString> {
        let mut args: Vec<OsString> = [
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--include-partial-messages",
            "--verbose",
            // Claude Code only answers: no tool, no MCP server, no setting
            // file, no slash command, no saved session (F-201).
            "--tools",
            "",
            "--strict-mcp-config",
            "--setting-sources",
            "",
            "--disable-slash-commands",
            "--no-session-persistence",
            "--max-turns",
            "1",
            "--model",
        ]
        .into_iter()
        .map(OsString::from)
        .collect();
        args.push(self.model.clone().into());
        // A file, not an argument: a Windows command line is short, and a
        // `.cmd` launcher cannot pass a line break.
        args.push("--system-prompt-file".into());
        args.push(system_file.as_os_str().to_owned());
        args
    }

    /// The program's instructions for `request`.
    pub fn instructions(request: &ChatRequest) -> String {
        if request.messages.len() > 1 {
            if request.system.is_empty() {
                TRANSCRIPT_NOTE.to_string()
            } else {
                format!("{}\n\n{TRANSCRIPT_NOTE}", request.system)
            }
        } else {
            request.system.clone()
        }
    }

    /// The one stream-json line the program reads for `request`: the
    /// conversation as one user message.
    pub fn input(request: &ChatRequest) -> Value {
        let mut content = Vec::new();
        if let Some((last, earlier)) = request.messages.split_last() {
            if !earlier.is_empty() {
                content.push(text("<earlier_conversation>"));
                for message in earlier {
                    let tag = match message.role {
                        Role::User => "user",
                        Role::Assistant => "assistant",
                    };
                    content.push(text(&format!("<{tag}>")));
                    content.extend(message.parts.iter().filter_map(block));
                    content.push(text(&format!("</{tag}>")));
                }
                content.push(text("</earlier_conversation>"));
            }
            content.extend(last.parts.iter().filter_map(block));
        }
        json!({
            "type": "user",
            "message": { "role": "user", "content": content },
            "parent_tool_use_id": null,
            "session_id": "",
        })
    }

    async fn stream(
        &self,
        request: &ChatRequest,
        sink: &mut Sink<'_>,
    ) -> Result<Reply, GatewayError> {
        // The log has it before the program starts, and local-only mode
        // keeps the program from starting.
        let mut outside = self
            .net
            .outside(PROVIDER, HOST, PORT)
            .map_err(http::net_failure)?;
        let system = Instructions::write(&self.workdir, &Self::instructions(request))?;
        let mut line = serde_json::to_vec(&Self::input(request))
            .map_err(|err| GatewayError::Setup(err.to_string()))?;
        line.push(b'\n');
        let mut command = self.command(&self.args(&system.path));
        command
            .env(
                "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
                request.max_tokens.to_string(),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|err| self.start_failure(&err))?;
        let missing = || GatewayError::Setup("Claude Code's input or output is not a pipe".into());
        let mut stdin = child.stdin.take().ok_or_else(missing)?;
        let stdout = child.stdout.take().ok_or_else(missing)?;
        let stderr = child.stderr.take().ok_or_else(missing)?;

        let writing = async move {
            let written = stdin.write_all(&line).await;
            // Closing standard input ends the program after its reply.
            drop(stdin);
            written
        };
        tokio::pin!(writing);
        let mut written = false;
        let errors = read_stderr(stderr);
        tokio::pin!(errors);
        let mut stderr_text: Option<String> = None;
        let mut out = BufReader::new(stdout);
        let mut read = Read::default();
        let mut lines_read = 0usize;
        loop {
            tokio::select! {
                // A program that ended early cannot take its input; what
                // it printed says why.
                _ = &mut writing, if !written => written = true,
                text = &mut errors, if stderr_text.is_none() => stderr_text = Some(text),
                cut = outside.cut() => return Err(GatewayError::Network(cut.to_string())),
                next = tokio::time::timeout(self.wait, next_line(&mut out)) => {
                    let next = next.map_err(|_| GatewayError::Network(format!(
                        "Claude Code sent nothing for {} s",
                        self.wait.as_secs_f64()
                    )))??;
                    let Some(bytes) = next else { break };
                    if bytes.iter().all(u8::is_ascii_whitespace) {
                        continue;
                    }
                    lines_read += 1;
                    let frame: Value = serde_json::from_slice(&bytes).map_err(|err| {
                        GatewayError::Protocol(format!("a line of Claude Code's output is not JSON: {err}"))
                    })?;
                    if let Some(reply) = read.frame(&frame, sink)? {
                        return Ok(reply);
                    }
                }
            }
        }
        // The output ended without a result: the program failed.
        let status = tokio::time::timeout(self.wait, child.wait()).await.ok();
        let stderr_text = match stderr_text {
            Some(text) => text,
            None => tokio::time::timeout(Duration::from_secs(5), errors)
                .await
                .unwrap_or_default(),
        };
        let exit = match status {
            Some(Ok(status)) => format!(" ({status})"),
            _ => String::new(),
        };
        let said = if stderr_text.trim().is_empty() {
            String::new()
        } else {
            format!(": {}", clean(&stderr_text, None))
        };
        if lines_read == 0 {
            // It never started a session, such as an older Claude Code
            // that does not know an option.
            Err(GatewayError::Setup(format!(
                "Claude Code did not start{exit}{said}. Update it with `claude update`, then try again"
            )))
        } else {
            Err(GatewayError::Protocol(format!(
                "Claude Code ended before its reply did{exit}{said}"
            )))
        }
    }

    /// The command that starts the program with `args`: in the app's
    /// folder, without the API key variables, without its non-essential
    /// traffic, and stopped when the reply is dropped (F-309).
    fn command(&self, args: &[OsString]) -> Command {
        command(&self.program, &self.workdir, args, &self.env)
    }

    fn start_failure(&self, err: &std::io::Error) -> GatewayError {
        start_failure(&self.program, err)
    }
}

impl Provider for ClaudeCode {
    fn model(&self) -> &str {
        &self.model
    }

    fn chat<'a>(&'a self, request: &'a ChatRequest, sink: &'a mut Sink<'_>) -> Chat<'a> {
        http::boxed(self.stream(request, sink))
    }
}

/// The command that starts `program` with `args` in `workdir`.
fn command(
    program: &Path,
    workdir: &Path,
    args: &[OsString],
    env: &[(OsString, OsString)],
) -> Command {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(workdir)
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    for name in REMOVED_ENV {
        command.env_remove(name);
    }
    for (name, value) in env {
        command.env(name, value);
    }
    // The release app on Windows has no console, so a console program
    // would open a window of its own.
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

/// Why `program` did not start.
fn start_failure(program: &Path, err: &std::io::Error) -> GatewayError {
    if err.kind() == std::io::ErrorKind::NotFound {
        GatewayError::Setup(format!(
            "Claude Code was not found at {}. Install it and sign in, then check again",
            program.display()
        ))
    } else {
        GatewayError::Setup(format!(
            "Claude Code at {} could not start: {err}",
            program.display()
        ))
    }
}

fn text(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

/// A part as a content block; an empty text is left out, as the API asks.
fn block(part: &Part) -> Option<Value> {
    match part {
        Part::Text(t) if t.is_empty() => None,
        Part::Text(t) => Some(text(t)),
        Part::Image(image) => Some(json!({
            "type": "image",
            "source": {
                "type": "base64",
                "media_type": image.media_type.mime(),
                "data": base64::engine::general_purpose::STANDARD.encode(&image.bytes),
            },
        })),
    }
}

/// The instructions of one reply, in a file of their own that goes with
/// the reply.
struct Instructions {
    path: PathBuf,
}

impl Instructions {
    fn write(workdir: &Path, text: &str) -> Result<Self, GatewayError> {
        std::fs::create_dir_all(workdir).map_err(|err| {
            GatewayError::Setup(format!(
                "the folder for Claude Code could not be made: {err}"
            ))
        })?;
        let n = CALLS.fetch_add(1, Ordering::Relaxed);
        let path = workdir.join(format!("instructions-{}-{n}.md", std::process::id()));
        std::fs::write(&path, text).map_err(|err| {
            GatewayError::Setup(format!(
                "the instructions for Claude Code could not be written: {err}"
            ))
        })?;
        Ok(Self { path })
    }
}

impl Drop for Instructions {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The next line of `reader`, without its line break; `None` at the end.
async fn next_line(
    reader: &mut (impl AsyncBufRead + Unpin),
) -> Result<Option<Vec<u8>>, GatewayError> {
    let mut line = Vec::new();
    loop {
        let available = reader.fill_buf().await.map_err(|err| {
            GatewayError::Protocol(format!("Claude Code's output could not be read: {err}"))
        })?;
        if available.is_empty() {
            return Ok((!line.is_empty()).then_some(line));
        }
        let (taken, done) = match available.iter().position(|b| *b == b'\n') {
            Some(at) => (at + 1, true),
            None => (available.len(), false),
        };
        line.extend_from_slice(&available[..taken]);
        reader.consume(taken);
        if line.len() > MAX_LINE_BYTES + 1 {
            return Err(GatewayError::Protocol(format!(
                "a line of Claude Code's output is over {MAX_LINE_BYTES} bytes"
            )));
        }
        if done {
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            return Ok(Some(line));
        }
    }
}

/// The start of the program's error output, as text. The rest is read and
/// dropped, so the program never waits on a full pipe.
async fn read_stderr(stderr: impl tokio::io::AsyncRead + Unpin) -> String {
    let mut kept = Vec::new();
    let mut reader = BufReader::new(stderr);
    let mut buf = [0u8; 8192];
    loop {
        match reader.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let room = MAX_STDERR_BYTES.saturating_sub(kept.len());
                kept.extend_from_slice(&buf[..n.min(room)]);
            }
        }
    }
    String::from_utf8_lossy(&kept).into_owned()
}

/// What the program's output said so far.
#[derive(Default)]
struct Read {
    usage: Usage,
    /// The kind of error an assistant frame named, such as
    /// `authentication_failed`.
    error: Option<String>,
}

impl Read {
    /// Takes one frame; answers the reply once the result came.
    fn frame(&mut self, frame: &Value, sink: &mut Sink<'_>) -> Result<Option<Reply>, GatewayError> {
        // A subagent's frames are not the reply; with no tools there are
        // none, and any that come are left out.
        if !frame["parent_tool_use_id"].is_null() {
            return Ok(None);
        }
        match frame["type"].as_str() {
            Some("stream_event") => {
                let event = &frame["event"];
                match event["type"].as_str() {
                    Some("content_block_delta") => {
                        let delta = &event["delta"];
                        // Thinking and anything added later are not the
                        // reply's text.
                        if delta["type"] == "text_delta"
                            && let Some(text) = delta["text"].as_str()
                            && !text.is_empty()
                        {
                            sink(text);
                        }
                    }
                    Some("message_start") => self.take_usage(&event["message"]["usage"]),
                    Some("message_delta") => self.take_usage(&event["usage"]),
                    _ => {}
                }
            }
            Some("assistant") => {
                if let Some(kind) = frame["error"].as_str() {
                    self.error = Some(kind.to_string());
                }
            }
            Some("result") => return self.result(frame).map(Some),
            // The session's start, its status, and frames added later.
            _ => {}
        }
        Ok(None)
    }

    /// The reply a result frame ends, or why it failed.
    fn result(&mut self, frame: &Value) -> Result<Reply, GatewayError> {
        let failed = frame["is_error"].as_bool().unwrap_or(false)
            || frame["subtype"].as_str() != Some("success");
        if failed {
            return Err(self.failure(frame));
        }
        // The result has the turn's totals.
        self.take_usage(&frame["usage"]);
        let stop = match frame["stop_reason"].as_str() {
            Some("max_tokens" | "model_context_window_exceeded") => Stop::MaxTokens,
            Some("refusal") => {
                return Err(GatewayError::Provider {
                    status: 200,
                    message: "the model declined to answer".into(),
                });
            }
            _ => Stop::End,
        };
        Ok(Reply {
            stop,
            usage: self.usage,
        })
    }

    /// The failure a result frame reports.
    fn failure(&self, frame: &Value) -> GatewayError {
        let message = match frame["result"].as_str() {
            Some(text) if !text.trim().is_empty() => text.to_string(),
            _ => frame["errors"]
                .as_array()
                .map(|errors| {
                    errors
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join("; ")
                })
                .unwrap_or_default(),
        };
        let message = clean(&message, None);
        let kind = self.error.as_deref().unwrap_or("");
        if matches!(
            kind,
            "authentication_failed" | "oauth_org_not_allowed" | "verification_required"
        ) {
            return GatewayError::Setup(format!(
                "Claude Code is not signed in ({message}). Run `claude` in a terminal and sign in with your Claude account, then try again"
            ));
        }
        let status = frame["api_error_status"]
            .as_u64()
            .and_then(|s| u16::try_from(s).ok())
            .unwrap_or_else(|| error_status(kind));
        GatewayError::Provider { status, message }
    }

    /// Takes the counts a usage object gives. Claude Code caches its
    /// prompt, so the cache's tokens count as input (F-305).
    fn take_usage(&mut self, usage: &Value) {
        let input: Option<u64> = [
            "input_tokens",
            "cache_creation_input_tokens",
            "cache_read_input_tokens",
        ]
        .iter()
        .filter_map(|name| usage[*name].as_u64())
        .reduce(|a, b| a + b);
        if let Some(input) = input {
            self.usage.input_tokens = input;
        }
        if let Some(output) = usage["output_tokens"].as_u64() {
            self.usage.output_tokens = output;
        }
    }
}

/// The HTTP status each error kind of Claude Code stands for, when its
/// result names none.
fn error_status(kind: &str) -> u16 {
    match kind {
        "invalid_request" | "max_output_tokens" => 400,
        "billing_error" => 402,
        "account_on_hold" => 403,
        "model_not_found" => 404,
        "rate_limit" => 429,
        "overloaded" => 529,
        _ => 500,
    }
}

/// Where Claude Code is on this computer: the first `claude` on the
/// search path, or else where its installers put it. `None` when it is
/// nowhere.
pub fn find() -> Option<PathBuf> {
    let home =
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    let path = std::env::var_os("PATH").unwrap_or_default();
    find_in(&path, home.as_deref(), appdata.as_deref())
}

/// [`find`] for a given search path and home folder.
fn find_in(path: &std::ffi::OsStr, home: Option<&Path>, appdata: Option<&Path>) -> Option<PathBuf> {
    // The native installer makes an .exe; npm made a .cmd launcher.
    let names: &[&str] = if cfg!(windows) {
        &["claude.exe", "claude.cmd"]
    } else {
        &[PROGRAM]
    };
    let mut places: Vec<PathBuf> = std::env::split_paths(path).collect();
    if let Some(home) = home {
        places.push(home.join(".local").join("bin"));
        places.push(home.join(".claude").join("local"));
    }
    if let Some(appdata) = appdata {
        places.push(appdata.join("npm"));
    }
    places
        .iter()
        .filter(|dir| dir.is_absolute())
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|candidate| candidate.is_file())
}

/// What the app knows about the user's Claude Code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// The version it reports, such as `2.1.353 (Claude Code)`.
    pub version: String,
    /// Whether it is signed in; `None` when it did not say.
    pub signed_in: Option<bool>,
}

/// Asks the Claude Code at `program` for its version and whether it is
/// signed in. Neither question goes online. The program runs in `workdir`.
pub async fn check(program: &Path, workdir: &Path) -> Result<Status, GatewayError> {
    std::fs::create_dir_all(workdir).map_err(|err| {
        GatewayError::Setup(format!(
            "the folder for Claude Code could not be made: {err}"
        ))
    })?;
    let version = run(program, workdir, &["--version"]).await?;
    let version = version.lines().next().unwrap_or("").trim().to_string();
    if version.is_empty() {
        return Err(GatewayError::Protocol(
            "Claude Code did not say its version".into(),
        ));
    }
    // An older Claude Code without `auth status` leaves the answer open.
    let signed_in = run(program, workdir, &["auth", "status", "--json"])
        .await
        .ok()
        .and_then(|out| serde_json::from_str::<Value>(&out).ok())
        .and_then(|status| status["loggedIn"].as_bool());
    Ok(Status { version, signed_in })
}

/// Runs `program` with `args` and answers what it printed, once it ended
/// well.
async fn run(program: &Path, workdir: &Path, args: &[&str]) -> Result<String, GatewayError> {
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    let mut command = command(program, workdir, &args, &[]);
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let child = command
        .spawn()
        .map_err(|err| start_failure(program, &err))?;
    let output = tokio::time::timeout(CHECK_TIMEOUT, child.wait_with_output())
        .await
        .map_err(|_| {
            GatewayError::Network(format!(
                "Claude Code did not answer within {} s",
                CHECK_TIMEOUT.as_secs()
            ))
        })?
        .map_err(|err| GatewayError::Protocol(err.to_string()))?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        return Err(GatewayError::Setup(format!(
            "Claude Code failed ({}): {}",
            output.status,
            clean(&said, None)
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Image, MediaType, Message};

    fn user(parts: Vec<Part>) -> Message {
        Message {
            role: Role::User,
            parts,
        }
    }

    #[test]
    fn a_first_message_goes_as_it_is_and_a_later_one_carries_the_transcript() {
        let image = Image {
            media_type: MediaType::Png,
            bytes: Arc::from(&b"\x89PNG\r\n\x1a\n"[..]),
        };
        let first = ChatRequest {
            system: "Be brief.".into(),
            messages: vec![user(vec![
                Part::Text(String::new()),
                Part::Text("Hi".into()),
            ])],
            max_tokens: 100,
        };
        assert_eq!(ClaudeCode::instructions(&first), "Be brief.");
        assert_eq!(
            ClaudeCode::input(&first),
            json!({
                "type": "user",
                "message": { "role": "user", "content": [{ "type": "text", "text": "Hi" }] },
                "parent_tool_use_id": null,
                "session_id": "",
            })
        );
        let later = ChatRequest {
            system: "Be brief.".into(),
            messages: vec![
                user(vec![Part::Image(image), Part::Text("What is this?".into())]),
                Message {
                    role: Role::Assistant,
                    parts: vec![Part::Text("A plate.".into())],
                },
                user(vec![Part::Text("Thicker?".into())]),
            ],
            max_tokens: 100,
        };
        assert!(
            ClaudeCode::instructions(&later).starts_with(
                "Be brief.\n\nThe user's message may start with <earlier_conversation>"
            )
        );
        let content = &ClaudeCode::input(&later)["message"]["content"];
        let shape: Vec<String> = content
            .as_array()
            .unwrap()
            .iter()
            .map(|b| match b["type"].as_str().unwrap() {
                "text" => b["text"].as_str().unwrap().to_string(),
                other => format!("[{other} {}]", b["source"]["media_type"].as_str().unwrap()),
            })
            .collect();
        assert_eq!(
            shape,
            [
                "<earlier_conversation>",
                "<user>",
                "[image image/png]",
                "What is this?",
                "</user>",
                "<assistant>",
                "A plate.",
                "</assistant>",
                "</earlier_conversation>",
                "Thicker?",
            ]
        );
    }

    #[test]
    fn claude_code_only_answers_and_reads_its_instructions_from_a_file() {
        let net = Arc::new(Net::new(true, String::new).unwrap());
        let adapter = ClaudeCode::new(net, "claude".into(), "/tmp/acw".into(), "claude-sonnet-5-5");
        let args: Vec<String> = adapter
            .args(Path::new("/tmp/acw/instructions-1.md"))
            .into_iter()
            .map(|a| a.into_string().unwrap())
            .collect();
        let at = |flag: &str| args.iter().position(|a| a == flag).unwrap();
        assert_eq!(args[at("--tools") + 1], "", "no tools");
        assert_eq!(args[at("--setting-sources") + 1], "", "no setting files");
        assert_eq!(args[at("--max-turns") + 1], "1");
        assert_eq!(args[at("--model") + 1], "claude-sonnet-5-5");
        assert_eq!(
            args[at("--system-prompt-file") + 1],
            "/tmp/acw/instructions-1.md"
        );
        for flag in [
            "-p",
            "--strict-mcp-config",
            "--disable-slash-commands",
            "--no-session-persistence",
            "--include-partial-messages",
        ] {
            assert!(args.iter().any(|a| a == flag), "{flag}");
        }
        assert_eq!(adapter.model(), "claude-sonnet-5-5");
    }

    #[test]
    fn claude_code_starts_without_the_api_key_variables_and_its_extra_traffic() {
        use std::ffi::OsStr;
        let command = command(Path::new("claude"), Path::new("/tmp"), &[], &[]);
        let envs: Vec<(&OsStr, Option<&OsStr>)> = command.as_std().get_envs().collect();
        for name in REMOVED_ENV {
            assert!(envs.contains(&(OsStr::new(name), None)), "{name}");
        }
        assert!(envs.contains(&(
            OsStr::new("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"),
            Some(OsStr::new("1"))
        )));
    }

    #[test]
    fn claude_code_is_found_on_the_search_path_or_where_its_installer_puts_it() {
        let dir = tempfile_dir();
        let bin = dir.join("bin");
        let home = dir.join("home");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(home.join(".local").join("bin")).unwrap();
        let name = if cfg!(windows) {
            "claude.exe"
        } else {
            "claude"
        };
        let path = std::env::join_paths([bin.clone()]).unwrap();
        assert_eq!(find_in(&path, Some(&home), None), None);
        std::fs::write(home.join(".local").join("bin").join(name), "").unwrap();
        assert_eq!(
            find_in(&path, Some(&home), None),
            Some(home.join(".local").join("bin").join(name))
        );
        std::fs::write(bin.join(name), "").unwrap();
        assert_eq!(find_in(&path, Some(&home), None), Some(bin.join(name)));
        // A relative entry of the search path is never used.
        let relative = std::env::join_paths(["bin"]).unwrap();
        assert_eq!(
            find_in(&relative, None, None),
            None,
            "the current folder never supplies the program"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A fresh folder under the system's temporary folder.
    fn tempfile_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "acw-claude-code-{}-{}",
            std::process::id(),
            CALLS.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn each_failure_kind_gets_the_status_it_stands_for() {
        let mut read = Read {
            error: Some("rate_limit".into()),
            ..Read::default()
        };
        let frame = json!({ "type": "result", "subtype": "success", "is_error": true, "result": "Rate limited" });
        assert_eq!(
            read.result(&frame),
            Err(GatewayError::Provider {
                status: 429,
                message: "Rate limited".into()
            })
        );
        read.error = Some("authentication_failed".into());
        assert_eq!(read.result(&frame).unwrap_err().code(), "model_setup");
        read.error = None;
        let refused = json!({ "type": "result", "subtype": "success", "is_error": false, "stop_reason": "refusal" });
        assert_eq!(read.result(&refused).unwrap_err().code(), "model_refused");
        let errors = json!({ "type": "result", "subtype": "error_during_execution", "is_error": true, "errors": ["a", "b"], "api_error_status": 503 });
        assert_eq!(
            read.result(&errors),
            Err(GatewayError::Provider {
                status: 503,
                message: "a; b".into()
            })
        );
        assert_eq!(error_status("overloaded"), 529);
        assert_eq!(error_status("something_new"), 500);
    }
}

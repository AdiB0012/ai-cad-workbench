//! A stand-in for Claude Code in the tests of the subscription provider
//! (F-313): it answers like `claude -p --output-format stream-json`
//! without going online, so the adapter can be tested on any computer.
//!
//! - `ACW_FAKE_CLAUDE_LOG`: a file it writes its arguments, the variables
//!   the adapter sets or removes, the line it read, and what the app's MCP
//!   server gave it, as JSON.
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
//! With `--mcp-config` it is a client of the server named there, as Claude
//! Code is: it lists the server's tools in the recording's `init` frame,
//! and where the recording gives the model a tool's result, it makes the
//! call and gives that call's own result.
//!
//! `--version` and `auth status --json` answer as Claude Code does; the
//! status ends with code 1 when `ACW_FAKE_CLAUDE_SIGNED_IN` is `0`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::io::{BufRead, Read, Write};
use std::net::TcpStream;

use serde_json::{Value, json};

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
    let mut log;
    if split {
        let first = lines.next().unwrap();
        let (head, rest) = first.split_at(first.len() / 2);
        write!(out, "{head}").unwrap();
        out.flush().unwrap();
        log = Log::new(&args, &read_input());
        std::thread::sleep(std::time::Duration::from_millis(200));
        writeln!(out, "{rest}").unwrap();
        out.flush().unwrap();
    } else {
        log = Log::new(&args, &read_input());
    }
    let mut server = Server::named(&args);
    let mut calls = BTreeMap::new();
    for line in lines {
        let line = match &mut server {
            Some(server) => server.meet(line, &mut calls, &mut log),
            None => line.clone(),
        };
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

fn read_input() -> String {
    let mut input = String::new();
    std::io::stdin().lock().read_line(&mut input).unwrap();
    input
}

/// The value of the argument after `flag`.
fn after<'a>(args: &'a [String], flag: &str) -> Option<&'a String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|at| args.get(at + 1))
}

/// What it got, kept in `ACW_FAKE_CLAUDE_LOG`, if set.
struct Log(Value);

impl Log {
    fn new(args: &[String], input: &str) -> Self {
        let env = |name: &str| std::env::var(name).ok();
        let read = |flag: &str| after(args, flag).and_then(|f| std::fs::read_to_string(f).ok());
        let token = env("ACW_MCP_TOKEN");
        let tools_file = read("--mcp-config");
        // The token itself stays out of the log, as out of everything else.
        let shows = |text: &String| token.as_ref().is_some_and(|t| text.contains(t.as_str()));
        let log = Self(json!({
            "args": args,
            "cwd": std::env::current_dir().unwrap(),
            "instructions": read("--system-prompt-file"),
            "instructions_mode": mode(after(args, "--system-prompt-file")),
            "tools_file": tools_file,
            "tools_file_mode": mode(after(args, "--mcp-config")),
            "token_chars": token.as_ref().map(String::len),
            "token_on_the_command_line": args.iter().any(shows),
            "token_in_the_file": tools_file.as_ref().is_some_and(shows),
            "env": {
                "ANTHROPIC_API_KEY": env("ANTHROPIC_API_KEY"),
                "ANTHROPIC_AUTH_TOKEN": env("ANTHROPIC_AUTH_TOKEN"),
                "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"),
                "CLAUDE_CODE_MAX_OUTPUT_TOKENS": env("CLAUDE_CODE_MAX_OUTPUT_TOKENS"),
                "ENABLE_TOOL_SEARCH": env("ENABLE_TOOL_SEARCH"),
                "NO_PROXY": env("NO_PROXY"),
            },
            "input": serde_json::from_str::<Value>(input).unwrap(),
            "listed": null,
            "calls": [],
        }));
        log.save();
        log
    }

    fn save(&self) {
        if let Ok(file) = std::env::var("ACW_FAKE_CLAUDE_LOG") {
            std::fs::write(file, self.0.to_string()).unwrap();
        }
    }
}

/// Who may read and write `file`, as Unix permission bits.
#[cfg(unix)]
fn mode(file: Option<&String>) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    let meta = std::fs::metadata(file?).ok()?;
    Some(meta.permissions().mode() & 0o777)
}

#[cfg(not(unix))]
fn mode(_: Option<&String>) -> Option<u32> {
    None
}

/// The MCP server `--mcp-config` names.
struct Server {
    name: String,
    /// Such as `127.0.0.1:40123`.
    address: String,
    path: String,
    authorization: String,
    requests: u64,
}

impl Server {
    fn named(args: &[String]) -> Option<Self> {
        let config = std::fs::read_to_string(after(args, "--mcp-config")?).unwrap();
        let config: Value = serde_json::from_str(&config).unwrap();
        let (name, entry) = config["mcpServers"].as_object().unwrap().iter().next()?;
        let url = entry["url"]
            .as_str()
            .unwrap()
            .strip_prefix("http://")
            .unwrap();
        let (address, path) = url.split_once('/').unwrap();
        // Claude Code fills in the variables a header names.
        let token = std::env::var("ACW_MCP_TOKEN").unwrap_or_default();
        let header = entry["headers"]["Authorization"].as_str().unwrap();
        Some(Self {
            name: name.clone(),
            address: address.to_string(),
            path: format!("/{path}"),
            authorization: header.replace("${ACW_MCP_TOKEN}", &token),
            requests: 0,
        })
    }

    /// The recording's `line` as Claude Code prints it with this server.
    /// `calls` holds the calls the model made, by id.
    fn meet(
        &mut self,
        line: &str,
        calls: &mut BTreeMap<String, (String, Value)>,
        log: &mut Log,
    ) -> String {
        let mut frame: Value = serde_json::from_str(line).unwrap();
        let prefix = format!("mcp__{}__", self.name);
        if frame["type"] == "system" && frame["subtype"] == "init" {
            let answer = self.request("tools/list", json!({}));
            log.0["listed"] = answer["result"]["tools"].clone();
            log.save();
            if frame["mcp_servers"][0]["status"] == "connected" {
                let names: Vec<String> = answer["result"]["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|tool| format!("{prefix}{}", tool["name"].as_str().unwrap()))
                    .collect();
                frame["tools"] = json!(names);
            }
        }
        for block in blocks(&mut frame) {
            if block["type"] == "tool_use" {
                let called = (
                    block["name"].as_str().unwrap().to_string(),
                    block["input"].clone(),
                );
                calls.insert(block["id"].as_str().unwrap().to_string(), called);
            }
            if block["type"] == "tool_result" {
                let id = block["tool_use_id"].as_str().unwrap().to_string();
                let (name, input) = calls.get(&id).unwrap();
                // Claude Code refuses a tool it does not have by itself.
                let Some(name) = name.strip_prefix(&prefix) else {
                    continue;
                };
                let answer = self.request(
                    "tools/call",
                    json!({
                        "name": name,
                        "arguments": input,
                        "_meta": { "claudecode/toolUseId": id },
                    }),
                );
                block["content"] = answer["result"]["content"].clone();
                block["is_error"] = answer["result"]["isError"].clone();
                let made = json!({ "id": id, "name": name, "answer": answer });
                log.0["calls"].as_array_mut().unwrap().push(made);
                log.save();
            }
        }
        frame.to_string()
    }

    /// One request to the server, and its answer. Claude Code speaks the
    /// protocol's version of July 2026, where each request stands alone.
    fn request(&mut self, method: &str, params: Value) -> Value {
        self.requests += 1;
        let version = "2026-07-28";
        let mut params = params;
        let meta = &mut params["_meta"];
        meta["io.modelcontextprotocol/protocolVersion"] = json!(version);
        meta["io.modelcontextprotocol/clientCapabilities"] = json!({});
        meta["io.modelcontextprotocol/clientInfo"] =
            json!({ "name": "acw-fake-claude-code", "version": "1" });
        let name = params["name"]
            .as_str()
            .map(|name| format!("Mcp-Name: {name}\r\n"))
            .unwrap_or_default();
        let body = json!({
            "jsonrpc": "2.0", "id": self.requests, "method": method, "params": params,
        })
        .to_string();
        let mut stream = TcpStream::connect(&self.address).unwrap();
        // HTTP 1.0: the answer ends with the connection.
        write!(
            stream,
            "POST {} HTTP/1.0\r\nHost: {}\r\nAuthorization: {}\r\nContent-Type: application/json\r\n\
             Accept: application/json, text/event-stream\r\nMCP-Protocol-Version: {version}\r\n\
             Mcp-Method: {method}\r\n{name}Content-Length: {}\r\n\r\n{body}",
            self.path,
            self.address,
            self.authorization,
            body.len(),
        )
        .unwrap();
        let mut answer = String::new();
        // A server that ends mid-call closes the connection.
        let _ = stream.read_to_string(&mut answer);
        let (_, body) = answer.split_once("\r\n\r\n").unwrap_or_default();
        body.lines()
            .map(|line| line.strip_prefix("data:").unwrap_or(line))
            .filter_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
            .find(|message| message["id"] == json!(self.requests))
            .unwrap_or_else(|| json!({ "refused": answer }))
    }
}

/// The content blocks of an `assistant` or `user` frame.
fn blocks(frame: &mut Value) -> impl Iterator<Item = &mut Value> {
    frame["message"]["content"]
        .as_array_mut()
        .into_iter()
        .flatten()
}

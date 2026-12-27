//! One run of Claude Code: the program from its start to its end, and the
//! tool server it calls the app's tools on (AD-23).
//!
//! A run without tools gives one reply. A run with tools gives a reply for
//! each step of the model: a step that calls tools ends the reply, and
//! Claude Code waits for the calls' results while the agent loop runs them
//! as it runs every provider's. The next reply hands it the results and
//! reads on ([`Run::go_on`]). So the loop stays in charge of each step, and
//! the model keeps its own record of the turn.
//!
//! Dropping a run stops the program with what it started, closes the tool
//! server and removes the run's files (F-309).

use std::future::Future;
use std::process::Stdio;
use std::time::Duration;

use acw_mcp::{Answer, Call, Server};
use acw_net::Outside;
use serde_json::{Value, json};
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::process::ChildStdout;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::{
    ClaudeCode, FILE_KINDS, HOST, OwnFile, PORT, PROVIDER, Read, Running, Step, next_line,
    read_stderr,
};
use crate::http::{self, clean};
use crate::{
    ChatRequest, GatewayError, Message, Part, Reply, Role, Sink, ToolCall, ToolDef, ToolResult,
};

/// How long a reply waits for the program to end after its result.
const EXIT_WAIT: Duration = Duration::from_secs(2);

/// The name Claude Code gets for the app's tool server.
pub(super) const SERVER: &str = "acw";

/// What Claude Code puts before the name of each of the server's tools.
pub(super) const TOOL_PREFIX: &str = "mcp__acw__";

/// The variable that gives the program the server's token. The server's
/// entry in the program's configuration names the variable, so the token is
/// in no file and on no command line (NF-13).
const TOKEN_ENV: &str = "ACW_MCP_TOKEN";

/// How long Claude Code waits for a call's result, in milliseconds: a day.
/// The agent loop ends a call that takes too long (F-209), not Claude Code,
/// which would give up on it after a minute.
const CALL_WAIT_MS: u64 = 24 * 60 * 60 * 1000;

/// A task that ends with what holds it.
#[derive(Debug)]
pub(super) struct Task<T>(JoinHandle<T>);

impl<T: Send + 'static> Task<T> {
    pub(super) fn spawn(work: impl Future<Output = T> + Send + 'static) -> Self {
        Self(tokio::spawn(work))
    }
}

impl<T> Drop for Task<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// The app's tools as the run's Claude Code gets them.
#[derive(Debug)]
struct Tools {
    /// Serves as long as the run lasts.
    _server: Server,
    /// The program's configuration, which names the server.
    config: OwnFile,
    calls: mpsc::UnboundedReceiver<Call>,
    /// The calls Claude Code waits on, until the agent loop has run them.
    waiting: Vec<Call>,
    /// The results of the last reply's calls Claude Code has not asked for
    /// yet: it makes the calls of a step one after another.
    results: Vec<(ToolCall, ToolResult)>,
}

impl Tools {
    /// Takes in a call of Claude Code's: it is answered at once when the
    /// agent loop has run it, or else waits.
    fn take(&mut self, call: Call) {
        // Claude Code names the model's id of the call. A version that does
        // not is met by the call's name and input, in the reply's order.
        let at = self.results.iter().position(|(asked, _)| match &call.id {
            Some(id) => asked.id == *id,
            None => asked.name == call.name && asked.input == call.input,
        });
        match at {
            Some(at) => {
                let (_, result) = self.results.remove(at);
                // Claude Code that no longer waits needs no answer.
                let _ = call.answer(Answer::text(result.content, result.is_error));
            }
            None => self.waiting.push(call),
        }
    }
}

/// The next call Claude Code makes; never, for a run without tools.
async fn next_call(tools: &mut Option<Tools>) -> Call {
    if let Some(tools) = tools
        && let Some(call) = tools.calls.recv().await
    {
        return call;
    }
    std::future::pending().await
}

/// A started Claude Code, between or during its replies.
#[derive(Debug)]
pub(super) struct Run {
    /// First, so the program is stopped before its server closes.
    running: Running,
    outside: Outside,
    out: BufReader<ChildStdout>,
    /// The start of a line that has not ended yet.
    next: Vec<u8>,
    read: Read,
    lines_read: usize,
    /// Writes the conversation to the program.
    _writing: Task<()>,
    /// Reads the program's error output, so it never waits on a full pipe.
    errors: Task<String>,
    tools: Option<Tools>,
    /// The conversation up to the last reply, as the agent loop has it.
    conversation: Vec<Message>,
    /// The calls of the last reply, whose results the run waits for.
    asked: Vec<ToolCall>,
    /// The instructions and tools the run started with.
    system: String,
    offered: Vec<ToolDef>,
    _instructions: OwnFile,
}

impl Run {
    /// Starts Claude Code on `request`'s conversation. With tools in the
    /// request, it gets them through a server of the run's own, and nothing
    /// else.
    pub(super) async fn start(
        adapter: &ClaudeCode,
        request: &ChatRequest,
    ) -> Result<Self, GatewayError> {
        // Local-only mode keeps the program from starting, and the log has
        // the refusal.
        let mut outside = adapter
            .net
            .outside(PROVIDER, HOST, PORT)
            .map_err(http::net_failure)?;
        let workdir = &adapter.workdir;
        let [instructions_kind, tools_kind] = FILE_KINDS;
        let instructions = OwnFile::write(
            workdir,
            instructions_kind,
            &ClaudeCode::instructions(request),
        )?;
        let mut line = serde_json::to_vec(&ClaudeCode::input(request))
            .map_err(|err| GatewayError::Setup(err.to_string()))?;
        line.push(b'\n');
        let (tools, token) = if request.tools.is_empty() {
            (None, None)
        } else {
            let (server, calls) = Server::start(offered(&request.tools))
                .await
                .map_err(|err| GatewayError::Setup(err.to_string()))?;
            let token = server.token().clone();
            let config = OwnFile::write(workdir, tools_kind, &config(&server.url()).to_string())?;
            let tools = Tools {
                _server: server,
                config,
                calls,
                waiting: Vec::new(),
                results: Vec::new(),
            };
            (Some(tools), Some(token))
        };
        let config = tools.as_ref().map(|t| t.config.path.as_path());
        let mut command = adapter.command(&adapter.args(&instructions.path, config));
        command
            .env(
                "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
                request.max_tokens.to_string(),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(token) = &token {
            command
                .env(TOKEN_ENV, token.secret())
                // Every tool goes to the model in full from the start;
                // otherwise Claude Code may hold some back for a search
                // tool that is off here.
                .env("ENABLE_TOOL_SEARCH", "false");
            // A proxy of the user's would take the calls off this computer,
            // where the server does not answer. Claude Code reads the lower
            // case name first.
            let bypass = no_proxy(
                std::env::var("no_proxy")
                    .or_else(|_| std::env::var("NO_PROXY"))
                    .ok()
                    .as_deref(),
            );
            command.env("NO_PROXY", &bypass).env("no_proxy", &bypass);
        }
        let mut running =
            Running::start(&mut command).map_err(|err| adapter.start_failure(&err))?;
        // The program runs: the log has its connection, unless local-only
        // mode turned on meanwhile, which stops it again.
        outside.started().map_err(http::net_failure)?;
        let missing = || GatewayError::Setup("Claude Code's input or output is not a pipe".into());
        let mut stdin = running.child.stdin.take().ok_or_else(missing)?;
        let stdout = running.child.stdout.take().ok_or_else(missing)?;
        let stderr = running.child.stderr.take().ok_or_else(missing)?;
        let writing = Task::spawn(async move {
            // A program that ended early cannot take its input; what it
            // printed says why. Closing standard input ends the program
            // after its last reply.
            let _ = stdin.write_all(&line).await;
        });
        Ok(Self {
            running,
            outside,
            out: BufReader::new(stdout),
            next: Vec::new(),
            read: Read::new(&request.tools),
            lines_read: 0,
            _writing: writing,
            errors: Task::spawn(read_stderr(stderr)),
            tools,
            conversation: request.messages.clone(),
            asked: Vec::new(),
            system: request.system.clone(),
            offered: request.tools.clone(),
            _instructions: instructions,
        })
    }

    /// The results `request` brings, if it goes on with this run: after the
    /// conversation the model knows and its last reply, it says nothing but
    /// what came of that reply's calls, under the same instructions and with
    /// the same tools. Any other request starts a run of its own, such as
    /// one whose earlier messages were cut to fit the model's window, and so
    /// does one whose program has ended meanwhile.
    pub(super) fn answered_by(
        &mut self,
        request: &ChatRequest,
    ) -> Option<Vec<(ToolCall, ToolResult)>> {
        if self.asked.is_empty()
            || request.system != self.system
            || request.tools != self.offered
            || !matches!(self.running.child.try_wait(), Ok(None))
        {
            return None;
        }
        let (last, before) = request.messages.split_last()?;
        let (step, known) = before.split_last()?;
        let calls = step.parts.iter().filter_map(|part| match part {
            Part::ToolCall(call) => Some(call),
            _ => None,
        });
        if last.role != Role::User || known != self.conversation || !calls.eq(&self.asked) {
            return None;
        }
        let results: Vec<&ToolResult> = last
            .parts
            .iter()
            .map(|part| match part {
                Part::ToolResult(result) => Some(result),
                _ => None,
            })
            .collect::<Option<_>>()?;
        self.asked
            .iter()
            .map(|asked| {
                let result = results.iter().find(|r| r.call_id == asked.id)?;
                Some((asked.clone(), (*result).clone()))
            })
            .collect()
    }

    /// The run's connection, to watch while the run waits for the agent.
    pub(super) fn connection(&self) -> Outside {
        self.outside.watcher()
    }

    /// Hands Claude Code the `results` of the last reply's calls, so the
    /// model goes on with `conversation`. Its next request goes into the connection log as the
    /// first one did; local-only mode that turned on meanwhile refuses it.
    pub(super) fn go_on(
        &mut self,
        conversation: &[Message],
        results: Vec<(ToolCall, ToolResult)>,
    ) -> Result<(), GatewayError> {
        self.outside.started().map_err(http::net_failure)?;
        self.conversation = conversation.to_vec();
        self.asked.clear();
        if let Some(tools) = &mut self.tools {
            tools.results = results;
            for call in std::mem::take(&mut tools.waiting) {
                tools.take(call);
            }
        }
        Ok(())
    }

    /// Reads the next reply, whose text goes to `sink` as it comes, waiting
    /// at most `wait` for each new line. Answers it, and whether Claude
    /// Code now waits for the results of its calls.
    pub(super) async fn reply(
        &mut self,
        sink: &mut Sink<'_>,
        wait: Duration,
    ) -> Result<(Reply, bool), GatewayError> {
        let idle = tokio::time::sleep(wait);
        tokio::pin!(idle);
        loop {
            // Each future below keeps what it read outside itself, so
            // whichever branch wins, nothing is lost.
            tokio::select! {
                cut = self.outside.cut() => return Err(GatewayError::Network(cut.to_string())),
                () = &mut idle => {
                    return Err(GatewayError::Network(format!(
                        "Claude Code sent nothing for {} s",
                        wait.as_secs_f64()
                    )));
                }
                call = next_call(&mut self.tools) => {
                    if let Some(tools) = &mut self.tools {
                        tools.take(call);
                    }
                }
                more = next_line(&mut self.out, &mut self.next) => {
                    if !more? {
                        break;
                    }
                    idle.as_mut().reset(tokio::time::Instant::now() + wait);
                    let bytes = std::mem::take(&mut self.next);
                    if bytes.iter().all(u8::is_ascii_whitespace) {
                        continue;
                    }
                    self.lines_read += 1;
                    let frame: Value = serde_json::from_slice(&bytes).map_err(|err| {
                        GatewayError::Protocol(format!("a line of Claude Code's output is not JSON: {err}"))
                    })?;
                    match self.read.frame(&frame, sink)? {
                        None => {}
                        Some(Step::Calls(reply)) => {
                            self.asked = reply.calls().cloned().collect();
                            return Ok((reply, true));
                        }
                        // Its calls may be cut off too, so none is run and
                        // the program does not go on.
                        Some(Step::CutOff(reply)) => return Ok((reply, false)),
                        Some(Step::Ended(reply)) => {
                            // The program ends after its result; whatever
                            // still runs then is stopped with it.
                            let _ = tokio::time::timeout(EXIT_WAIT, self.running.child.wait()).await;
                            return Ok((reply, false));
                        }
                    }
                }
            }
        }
        Err(self.ended_early().await)
    }

    /// Why the output ended without a result: the program failed.
    async fn ended_early(&mut self) -> GatewayError {
        let exit = match tokio::time::timeout(EXIT_WAIT, self.running.child.wait()).await {
            Ok(Ok(status)) => format!(" ({status})"),
            _ => String::new(),
        };
        let stderr = match tokio::time::timeout(EXIT_WAIT, &mut self.errors.0).await {
            Ok(Ok(text)) => text,
            _ => String::new(),
        };
        let said = if stderr.trim().is_empty() {
            String::new()
        } else {
            format!(": {}", clean(&stderr, None))
        };
        if self.lines_read == 0 {
            // It never started a session, such as an older Claude Code that
            // does not know an option.
            GatewayError::Setup(format!(
                "Claude Code did not start{exit}{said}. Update it with `claude update`, then try again"
            ))
        } else {
            GatewayError::Protocol(format!(
                "Claude Code ended before its reply did{exit}{said}"
            ))
        }
    }
}

/// The app's tools as its MCP server offers them. Claude Code hands them to
/// Anthropic's API, so they take the form that API takes, as in the API
/// key's adapter.
fn offered(tools: &[ToolDef]) -> Vec<acw_mcp::Tool> {
    tools
        .iter()
        .map(|tool| {
            let mut sent = crate::anthropic::tool_json(tool);
            acw_mcp::Tool {
                name: tool.name.clone(),
                description: sent["description"].as_str().unwrap_or_default().to_string(),
                input_schema: sent["input_schema"].take(),
                // The adapter turns the search off (`ENABLE_TOOL_SEARCH`).
                at_once: false,
            }
        })
        .collect()
}

/// The configuration that points Claude Code to the server at `url`. It
/// names the variable that holds the token, never the token.
fn config(url: &str) -> Value {
    json!({
        "mcpServers": {
            SERVER: {
                "type": "http",
                "url": url,
                "headers": { "Authorization": format!("Bearer ${{{TOKEN_ENV}}}") },
                "timeout": CALL_WAIT_MS,
            },
        },
    })
}

/// The hosts reached without a proxy: the user's own list `set`, and this
/// computer.
fn no_proxy(set: Option<&str>) -> String {
    match set.map(str::trim).filter(|s| !s.is_empty()) {
        // No host goes through a proxy already.
        Some("*") => "*".into(),
        Some(hosts) => format!("{hosts},127.0.0.1"),
        None => "127.0.0.1".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_computer_joins_the_user_s_list_of_hosts_without_a_proxy() {
        assert_eq!(no_proxy(None), "127.0.0.1");
        assert_eq!(no_proxy(Some(" ")), "127.0.0.1");
        assert_eq!(no_proxy(Some("corp.example")), "corp.example,127.0.0.1");
        assert_eq!(no_proxy(Some("*")), "*");
    }
}

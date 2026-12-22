//! The app's MCP server (docs/architecture.md, "MCP server", AD-23;
//! F-310, NF-15). In R1 it serves one client: the Claude Code the app
//! itself starts for Claude on the user's plan (F-313). Outside clients
//! and the MCP client side (F-311) come in R3.
//!
//! The server decides nothing. It offers the tools its caller gives it,
//! and hands each call to the caller as a [`Call`], which the caller
//! answers. So a call runs where the caller runs every other one, behind
//! the same tool gate (F-201, F-902), and the server needs no way to the
//! model of its own.
//!
//! It listens on a loopback address only, on a port the system picks, and
//! takes a request only with the server's own token, made of the system's
//! random numbers at its start (NF-15). A request a web page could make is
//! refused too: one that carries an `Origin`, or a `Host` that is not this
//! computer. The server ends when it is dropped: its connections close, and
//! a call still open gets no answer.

use std::fmt;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::header::AUTHORIZATION;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    JsonObject, ListToolsResult, MetaObject, PaginatedRequestParams, ServerCapabilities,
    ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::Value;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot};
use tokio::task::{JoinHandle, JoinSet};
use zeroize::Zeroizing;

/// The path the server answers on.
const PATH: &str = "/mcp";

/// Where Claude Code names the model's own id of a call, in the call's
/// `_meta`.
const CLAUDE_CODE_CALL_ID: &str = "claudecode/toolUseId";

/// How many characters of a result Claude Code gives the model, as a tool
/// names it in its `_meta`: the most Claude Code takes. Without it, a
/// result over some 50,000 characters goes into a file of Claude Code's,
/// which the model cannot read here.
const CLAUDE_CODE_RESULT_SIZE: (&str, u64) = ("anthropic/maxResultSizeChars", 500_000);

/// The token's random bytes: 256 bits.
const TOKEN_BYTES: usize = 32;

/// How long the server waits before it takes connections again, after the
/// system refused it one, such as for want of a file handle.
const ACCEPT_PAUSE: Duration = Duration::from_millis(50);

/// A tool the server offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tool {
    pub name: String,
    /// What it does, for the model.
    pub description: String,
    /// The JSON Schema of its input: an object.
    pub input_schema: Value,
}

/// What the client gets for a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// The result as text.
    pub content: String,
    /// The call failed: the content says why.
    pub is_error: bool,
}

/// A call of one of the offered tools. The client waits until it is
/// answered; a call that is dropped fails.
#[derive(Debug)]
pub struct Call {
    /// The model's own id for the call, where the client names it: Claude
    /// Code does.
    pub id: Option<String>,
    /// The tool's name.
    pub name: String,
    /// The input the model gave: an object.
    pub input: Value,
    answer: oneshot::Sender<Answer>,
}

impl Call {
    /// Answers the call. A client that no longer waits gets nothing.
    pub fn answer(self, answer: Answer) {
        let _ = self.answer.send(answer);
    }
}

/// Why the server did not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpError {
    /// No loopback port could be opened.
    Listen(String),
    /// The system gave no random numbers for the token.
    Token(String),
    /// A tool's input schema is not a JSON object.
    Schema { tool: String },
}

impl fmt::Display for McpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Listen(detail) => {
                write!(
                    f,
                    "the app's tool server could not listen on this computer: {detail}"
                )
            }
            Self::Token(detail) => {
                write!(
                    f,
                    "the app's tool server could not make its token: {detail}"
                )
            }
            Self::Schema { tool } => {
                write!(f, "the input schema of the tool {tool} is not an object")
            }
        }
    }
}

impl std::error::Error for McpError {}

/// The secret a client shows with each request. It never prints, and its
/// memory is wiped when the server ends.
#[derive(Clone)]
pub struct Token(Arc<Zeroizing<String>>);

impl Token {
    fn new() -> Result<Self, McpError> {
        let mut bytes = Zeroizing::new([0u8; TOKEN_BYTES]);
        getrandom::fill(&mut bytes[..]).map_err(|err| McpError::Token(err.to_string()))?;
        // Room for the whole token from the start, so no copy of a part of
        // it stays behind as the text grows.
        let mut text = Zeroizing::new(String::with_capacity(2 * TOKEN_BYTES));
        for byte in bytes.iter() {
            for half in [byte >> 4, byte & 0xf] {
                text.push(char::from_digit(u32::from(half), 16).unwrap_or('0'));
            }
        }
        Ok(Self(Arc::new(text)))
    }

    /// The token itself, for the client's environment. It never goes on a
    /// command line, into a file or into a log (NF-13).
    pub fn secret(&self) -> &str {
        &self.0
    }

    /// Whether `header`, an `Authorization` value, carries the token. The
    /// time it takes says nothing of where the two differ.
    fn opens(&self, header: Option<&[u8]>) -> bool {
        let Some(given) = header.and_then(|h| h.strip_prefix(b"Bearer ")) else {
            return false;
        };
        let own = self.0.as_bytes();
        given.len() == own.len()
            && given
                .iter()
                .zip(own)
                .fold(0u8, |differs, (a, b)| differs | (a ^ b))
                == 0
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(..)")
    }
}

/// A server that runs, with its tools and its token. Dropping it ends it.
#[derive(Debug)]
pub struct Server {
    address: SocketAddr,
    token: Token,
    /// Takes the connections, and holds them: aborted, it closes them all.
    task: JoinHandle<()>,
    config: StreamableHttpServerConfig,
}

impl Server {
    /// Starts a server that offers `tools`, on a loopback port the system
    /// picks. Answers it with the calls it gets, in the order they come.
    pub async fn start(
        tools: Vec<Tool>,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Call>), McpError> {
        let tools: Vec<rmcp::model::Tool> = tools
            .into_iter()
            .map(descriptor)
            .collect::<Result<_, _>>()?;
        let token = Token::new()?;
        let failed = |err: std::io::Error| McpError::Listen(err.to_string());
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(failed)?;
        let address = listener.local_addr().map_err(failed)?;
        let (sender, calls) = mpsc::unbounded_channel();
        let offered = Offered {
            tools: tools.into(),
            calls: sender,
        };
        // The transport refuses a `Host` other than this computer by
        // itself; no browser page has a business here, so any `Origin` is
        // refused as well.
        let config = StreamableHttpServerConfig::default().enforce_origin_validation();
        let service = StreamableHttpService::new(
            move || Ok(offered.clone()),
            Arc::new(LocalSessionManager::default()),
            config.clone(),
        );
        let task = tokio::spawn(serve(listener, service, token.clone()));
        let server = Self {
            address,
            token,
            task,
            config,
        };
        Ok((server, calls))
    }

    /// The address a client connects to.
    pub fn url(&self) -> String {
        format!("http://{}{PATH}", self.address)
    }

    /// The token a client sends as `Authorization: Bearer <token>`.
    pub fn token(&self) -> &Token {
        &self.token
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // The transport's own tasks end with its token of cancellation, the
        // connections with the task that holds them.
        self.config.cancellation_token.cancel();
        self.task.abort();
    }
}

/// `tool` as the protocol describes it.
fn descriptor(tool: Tool) -> Result<rmcp::model::Tool, McpError> {
    let Tool {
        name,
        description,
        input_schema,
    } = tool;
    let Value::Object(schema) = input_schema else {
        return Err(McpError::Schema { tool: name });
    };
    let (key, size) = CLAUDE_CODE_RESULT_SIZE;
    let meta = MetaObject(JsonObject::from_iter([(key.to_string(), size.into())]));
    Ok(rmcp::model::Tool::new(name, description, Arc::new(schema)).with_meta(meta))
}

type Service = StreamableHttpService<Offered, LocalSessionManager>;

/// Takes connections until the server is dropped. The connections live in
/// this task, so they close with it.
async fn serve(listener: TcpListener, service: Service, token: Token) {
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                // The listener is on loopback, so nobody else can reach it;
                // this holds even if that ever changes.
                Ok((stream, peer)) if peer.ip().is_loopback() => {
                    connections.spawn(connection(stream, service.clone(), token.clone()));
                }
                Ok(_) => {}
                Err(_) => tokio::time::sleep(ACCEPT_PAUSE).await,
            },
            Some(_) = connections.join_next() => {}
        }
    }
}

/// Answers the requests of one connection until the client closes it.
async fn connection(stream: TcpStream, service: Service, token: Token) {
    let answer = service_fn(|request: Request<Incoming>| {
        let service = service.clone();
        let opens = token.opens(
            request
                .headers()
                .get(AUTHORIZATION)
                .map(|value| value.as_bytes()),
        );
        async move {
            let refusal = |status: StatusCode, why: &'static str| {
                let mut response =
                    Response::new(Full::new(Bytes::from_static(why.as_bytes())).boxed());
                *response.status_mut() = status;
                response
            };
            // The token goes first: without it, a client learns nothing of
            // what the server offers, or whether the path is right.
            Ok::<_, std::convert::Infallible>(if !opens {
                refusal(
                    StatusCode::UNAUTHORIZED,
                    "this server takes its own token only",
                )
            } else if request.uri().path() != PATH {
                refusal(StatusCode::NOT_FOUND, "there is nothing here")
            } else {
                service.handle(request).await
            })
        }
    });
    // A connection that ends in an error is over for the client as well.
    let _ = hyper::server::conn::http1::Builder::new()
        .timer(TokioTimer::new())
        .serve_connection(TokioIo::new(stream), answer)
        .await;
}

/// The protocol's side of the server: the tool list, and each call handed
/// to the caller.
#[derive(Clone)]
struct Offered {
    tools: Arc<[rmcp::model::Tool]>,
    calls: mpsc::UnboundedSender<Call>,
}

impl ServerHandler for Offered {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(
            Implementation::new("ai-cad-workbench", env!("CARGO_PKG_VERSION")),
        )
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.tools.to_vec()))
    }

    fn get_tool(&self, name: &str) -> Option<rmcp::model::Tool> {
        self.tools.iter().find(|t| t.name == name).cloned()
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let name = request.name.into_owned();
        // Only what was offered is handed on, so a client cannot reach a
        // tool the caller held back.
        if self.get_tool(&name).is_none() {
            return Err(ErrorData::invalid_params(
                format!("no tool {name:?} is offered"),
                None,
            ));
        }
        let ended = || ErrorData::internal_error("the turn has ended", None);
        let (answer, answered) = oneshot::channel();
        self.calls
            .send(Call {
                id: context
                    .meta
                    .get(CLAUDE_CODE_CALL_ID)
                    .and_then(Value::as_str)
                    .map(str::to_string),
                name,
                input: Value::Object(request.arguments.unwrap_or_default()),
                answer,
            })
            .map_err(|_| ended())?;
        let answer = answered.await.map_err(|_| ended())?;
        let content = vec![ContentBlock::text(answer.content)];
        Ok(if answer.is_error {
            CallToolResult::error(content)
        } else {
            CallToolResult::success(content)
        }
        .into())
    }
}

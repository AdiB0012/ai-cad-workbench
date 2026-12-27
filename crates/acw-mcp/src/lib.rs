//! The app's MCP server (docs/architecture.md, "MCP server", AD-23, AD-26;
//! F-310, NF-15). It serves either the Claude Code the app itself starts
//! for Claude on the user's plan ([`Server::start`], F-313), or the
//! programs the user connects from outside ([`Server::open`]). The MCP
//! client side (F-311) comes later.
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
//!
//! An outside program connects in one of two ways: over HTTP, or over a
//! *line* ([`LINE`]), one connection that carries the protocol's messages
//! one a line, as MCP's stdio does. The app's own `--mcp` start is the
//! other end of a line, for programs that only start a command.

use std::fmt;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::header::{AUTHORIZATION, CONNECTION, HOST, HeaderValue, ORIGIN, UPGRADE};
use hyper::service::service_fn;
use hyper::upgrade::OnUpgrade;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, DiscoverResult,
    Implementation, InitializeRequestParams, InitializeResult, JsonObject, ListToolsResult,
    MetaObject, PaginatedRequestParams, ServerCapabilities, ServerConfig,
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

mod clients;

use clients::Clients;
pub use clients::{Client, Event, SILENT};

/// The path the server answers on.
const PATH: &str = "/mcp";

/// The path and the protocol of a line: a client asks for it with
/// `GET /line`, `Upgrade: acw-mcp-line` and the token, and after the
/// server's `101 Switching Protocols` each side writes one JSON-RPC message
/// a line. Only a server for outside programs has it.
pub const LINE: (&str, &str) = ("/line", "acw-mcp-line");

/// Where Claude Code names the model's own id of a call, in the call's
/// `_meta`.
const CLAUDE_CODE_CALL_ID: &str = "claudecode/toolUseId";

/// How many characters of a result Claude Code gives the model, as a tool
/// names it in its `_meta`: the most Claude Code takes. Without it, a
/// result over some 50,000 characters goes into a file of Claude Code's,
/// which the model cannot read here.
const CLAUDE_CODE_RESULT_SIZE: (&str, u64) = ("anthropic/maxResultSizeChars", 500_000);

/// How a tool's `_meta` tells Claude Code to give it to the model from the
/// start.
const CLAUDE_CODE_AT_ONCE: &str = "anthropic/alwaysLoad";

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
    /// Whether Claude Code gives it to its model from the start. It may
    /// hold any other back for the model to search.
    pub at_once: bool,
}

/// What the client gets for a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// The result, piece by piece.
    pub content: Vec<Piece>,
    /// The call failed: the content says why.
    pub is_error: bool,
}

impl Answer {
    /// A result of text alone.
    pub fn text(text: impl Into<String>, is_error: bool) -> Self {
        Self {
            content: vec![Piece::Text(text.into())],
            is_error,
        }
    }
}

/// A piece of an [`Answer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    Text(String),
    Image {
        /// Such as `image/png`.
        media_type: &'static str,
        bytes: Arc<[u8]>,
    },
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
    /// A call of the tool `name`, and where its answer arrives.
    pub fn new(
        id: Option<String>,
        name: String,
        input: Value,
    ) -> (Self, oneshot::Receiver<Answer>) {
        let (answer, answered) = oneshot::channel();
        let call = Self {
            id,
            name,
            input,
            answer,
        };
        (call, answered)
    }

    /// Answers the call. Gives the answer back when the client no longer
    /// waits for it.
    pub fn answer(self, answer: Answer) -> Result<(), Answer> {
        self.answer.send(answer)
    }

    /// Whether the client no longer waits: it cancelled the call, or its
    /// connection ended.
    pub fn is_over(&self) -> bool {
        self.answer.is_closed()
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
    /// Starts a server that offers `tools` to one client of the app's own,
    /// on a loopback port the system picks. Answers it with the calls it
    /// gets, in the order they come.
    pub async fn start(
        tools: Vec<Tool>,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Call>), McpError> {
        let (sender, calls) = mpsc::unbounded_channel();
        let server = Self::listen(tools, None, To::Owner(sender)).await?;
        Ok((server, calls))
    }

    /// Starts a server that offers `tools` to the programs the user
    /// connects from outside (F-310), and tells them `instructions` as they
    /// connect. Answers it with what they do, in the order it comes.
    /// `awaits` says whether the app still waits for the user with the
    /// program of a number: then it has not gone, however silent it is.
    pub async fn open(
        tools: Vec<Tool>,
        instructions: &str,
        awaits: impl Fn(u64) -> bool + Send + Sync + 'static,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Event>), McpError> {
        let (sender, events) = mpsc::unbounded_channel();
        let clients = Arc::new(Clients::new(sender, Box::new(awaits)));
        let to = To::Clients {
            clients,
            line: None,
        };
        let server = Self::listen(tools, Some(instructions), to).await?;
        Ok((server, events))
    }

    async fn listen(
        tools: Vec<Tool>,
        instructions: Option<&str>,
        to: To,
    ) -> Result<Self, McpError> {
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
        let offered = Offered {
            tools: tools.into(),
            instructions: instructions.map(Into::into),
            to,
        };
        // The transport refuses a `Host` other than this computer by
        // itself; no browser page has a business here, so any `Origin` is
        // refused as well.
        let config = StreamableHttpServerConfig::default().enforce_origin_validation();
        let service = StreamableHttpService::new(
            {
                let offered = offered.clone();
                move || Ok(offered.clone())
            },
            Arc::new(LocalSessionManager::default()),
            config.clone(),
        );
        let door = Door {
            service,
            token: token.clone(),
            offered,
            address,
        };
        Ok(Self {
            address,
            token,
            task: tokio::spawn(serve(listener, door)),
            config,
        })
    }

    /// The address a client connects to.
    pub fn url(&self) -> String {
        format!("http://{}{PATH}", self.address)
    }

    /// The port on this computer.
    pub fn port(&self) -> u16 {
        self.address.port()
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
        at_once,
    } = tool;
    let Value::Object(schema) = input_schema else {
        return Err(McpError::Schema { tool: name });
    };
    let (key, size) = CLAUDE_CODE_RESULT_SIZE;
    let mut meta = JsonObject::from_iter([(key.to_string(), size.into())]);
    if at_once {
        meta.insert(CLAUDE_CODE_AT_ONCE.into(), true.into());
    }
    Ok(rmcp::model::Tool::new(name, description, Arc::new(schema)).with_meta(MetaObject(meta)))
}

type Service = StreamableHttpService<Offered, LocalSessionManager>;

/// What stands between a connection and the tools.
#[derive(Clone)]
struct Door {
    service: Service,
    token: Token,
    offered: Offered,
    address: SocketAddr,
}

/// Takes connections until the server is dropped. The connections live in
/// this task, so they close with it.
async fn serve(listener: TcpListener, door: Door) {
    let mut connections = JoinSet::new();
    let mut looks = tokio::time::interval(clients::LOOK_EVERY);
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                // The listener is on loopback, so nobody else can reach it;
                // this holds even if that ever changes.
                Ok((stream, peer)) if peer.ip().is_loopback() => {
                    connections.spawn(connection(stream, door.clone()));
                }
                Ok(_) => {}
                Err(_) => tokio::time::sleep(ACCEPT_PAUSE).await,
            },
            Some(_) = connections.join_next() => {}
            _ = looks.tick() => if let To::Clients { clients, .. } = &door.offered.to {
                clients.let_go_of_silent();
            },
        }
    }
}

/// Answers the requests of one connection until the client closes it. One
/// that becomes a line serves the protocol on it from then on.
async fn connection(stream: TcpStream, door: Door) {
    let line: Arc<Mutex<Option<OnUpgrade>>> = Arc::default();
    let answer = service_fn(|mut request: Request<Incoming>| {
        let door = door.clone();
        let line = Arc::clone(&line);
        async move {
            let refusal = |status: StatusCode, why: &'static str| {
                let mut response =
                    Response::new(Full::new(Bytes::from_static(why.as_bytes())).boxed());
                *response.status_mut() = status;
                response
            };
            let shown = request.headers().get(AUTHORIZATION);
            // The token goes first: without it, a client learns nothing of
            // what the server offers, or whether the path is right.
            Ok::<_, std::convert::Infallible>(
                if !door.token.opens(shown.map(HeaderValue::as_bytes)) {
                    refusal(
                        StatusCode::UNAUTHORIZED,
                        "this server takes its own token only",
                    )
                } else if request.uri().path() == PATH {
                    door.service.handle(request).await
                } else if request.uri().path() != LINE.0 || !door.offered.to.is_clients() {
                    refusal(StatusCode::NOT_FOUND, "there is nothing here")
                } else if let Err((status, why)) = asks_for_a_line(&request, door.address) {
                    refusal(status, why)
                } else {
                    *line.lock().unwrap_or_else(PoisonError::into_inner) =
                        Some(hyper::upgrade::on(&mut request));
                    let mut response = Response::new(Full::new(Bytes::new()).boxed());
                    *response.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
                    let headers = response.headers_mut();
                    headers.insert(CONNECTION, HeaderValue::from_static("upgrade"));
                    headers.insert(UPGRADE, HeaderValue::from_static(LINE.1));
                    response
                },
            )
        }
    });
    // A connection that ends in an error is over for the client as well.
    let _ = hyper::server::conn::http1::Builder::new()
        .timer(TokioTimer::new())
        .serve_connection(TokioIo::new(stream), answer)
        .with_upgrades()
        .await;
    let line = line.lock().unwrap_or_else(PoisonError::into_inner).take();
    let To::Clients { clients, .. } = &door.offered.to else {
        return;
    };
    if let Some(line) = line
        && let Ok(upgraded) = line.await
    {
        let open = clients.line();
        let offered = Offered {
            to: To::Clients {
                clients: Arc::clone(clients),
                line: Some(open.id()),
            },
            ..door.offered.clone()
        };
        if let Ok(running) = rmcp::serve_server(offered, TokioIo::new(upgraded)).await {
            let _ = running.waiting().await;
        }
        // `open` is dropped here, or with this task: the client has left.
    }
}

/// Whether `request` may become a line. The transport checks the host and
/// the origin of every other request; this one does not go through it.
fn asks_for_a_line(
    request: &Request<Incoming>,
    address: SocketAddr,
) -> Result<(), (StatusCode, &'static str)> {
    let is = |name, value: &str| {
        let given = request.headers().get(name).map(HeaderValue::as_bytes);
        given.is_some_and(|given| given.eq_ignore_ascii_case(value.as_bytes()))
    };
    if request.headers().contains_key(ORIGIN) || !is(HOST, &address.to_string()) {
        return Err((StatusCode::FORBIDDEN, "this server takes no web page"));
    }
    if !is(UPGRADE, LINE.1) || !is(CONNECTION, "upgrade") {
        return Err((StatusCode::UPGRADE_REQUIRED, "this path is for a line"));
    }
    Ok(())
}

/// Who gets the calls.
#[derive(Clone)]
enum To {
    /// The app itself, for the one client it started.
    Owner(mpsc::UnboundedSender<Call>),
    /// The app, with the program each call is from.
    Clients {
        clients: Arc<Clients>,
        /// The client, for one on a line.
        line: Option<u64>,
    },
}

impl To {
    fn is_clients(&self) -> bool {
        matches!(self, Self::Clients { .. })
    }
}

/// The protocol's side of the server: the tool list, and each call handed
/// to the caller.
#[derive(Clone)]
struct Offered {
    tools: Arc<[rmcp::model::Tool]>,
    instructions: Option<Arc<str>>,
    to: To,
}

impl Offered {
    /// A program from outside asked something: it is connected.
    fn hear(&self, info: Option<Implementation>) {
        if let To::Clients { clients, line } = &self.to {
            clients.hear(*line, info);
        }
    }
}

impl ServerHandler for Offered {
    fn get_info(&self) -> ServerConfig {
        let info = ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                "ai-cad-workbench",
                env!("CARGO_PKG_VERSION"),
            ));
        match &self.instructions {
            Some(text) => info.with_instructions(text.to_string()),
            None => info,
        }
    }

    async fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<InitializeResult, ErrorData> {
        context.peer.set_peer_info(request.clone());
        self.hear(Some(request.client_info.clone()));
        self.negotiate_initialize(&request)
    }

    async fn discover(
        &self,
        context: RequestContext<RoleServer>,
    ) -> Result<DiscoverResult, ErrorData> {
        self.hear(context.client_info());
        Ok(DiscoverResult::from_server_info(
            self.supported_protocol_versions().into_owned(),
            self.get_info(),
        ))
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        self.hear(context.client_info());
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
        let id = context.meta.get(CLAUDE_CODE_CALL_ID);
        let id = id.and_then(Value::as_str).map(str::to_string);
        let input = Value::Object(request.arguments.unwrap_or_default());
        let (call, answered) = Call::new(id, name, input);
        // The client is not silent while the app works on its call.
        let _open = match &self.to {
            To::Owner(calls) => {
                calls.send(call).map_err(|_| ended())?;
                None
            }
            To::Clients { clients, line } => {
                let open = clients.call(*line, context.client_info(), call);
                Some(open.ok_or_else(ended)?)
            }
        };
        let answer = tokio::select! {
            answer = answered => answer.map_err(|_| ended())?,
            // The caller hears that nobody waits any more ([`Call::is_over`]).
            () = context.ct.cancelled() => {
                return Err(ErrorData::internal_error("the call was cancelled", None));
            }
        };
        let content = answer
            .content
            .into_iter()
            .map(|piece| match piece {
                Piece::Text(text) => ContentBlock::text(text),
                Piece::Image { media_type, bytes } => {
                    ContentBlock::image(BASE64.encode(bytes), media_type)
                }
            })
            .collect();
        Ok(if answer.is_error {
            CallToolResult::error(content)
        } else {
            CallToolResult::success(content)
        }
        .into())
    }
}

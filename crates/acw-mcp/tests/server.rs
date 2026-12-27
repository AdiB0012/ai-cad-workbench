//! The app's MCP server as a client on this computer meets it: who it
//! answers, what it lists and how a call gets its result (F-310, NF-15).
//! The requests are written by hand, so the tests see each header.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use acw_mcp::{Answer, Client, Event, LINE, McpError, Piece, Server, Tool};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::mpsc::UnboundedReceiver;

/// The version Claude Code speaks: each request stands alone.
const VERSION: &str = "2026-07-28";

fn tool(name: &str) -> Tool {
    Tool {
        name: name.into(),
        description: format!("The app's {name}."),
        input_schema: json!({
            "type": "object",
            "properties": { "part": { "type": "string" } },
        }),
        at_once: name == "start_work",
    }
}

/// A request to `server`, which a test changes before it goes out.
#[derive(Clone)]
struct Request {
    address: String,
    path: String,
    host: String,
    authorization: Option<String>,
    origin: Option<String>,
    body: Value,
}

impl Request {
    fn new(server: &Server, method: &str, mut params: Value) -> Self {
        let url = server.url();
        let (address, path) = url
            .strip_prefix("http://")
            .unwrap()
            .split_once('/')
            .unwrap();
        let meta = &mut params["_meta"];
        meta["io.modelcontextprotocol/protocolVersion"] = json!(VERSION);
        meta["io.modelcontextprotocol/clientCapabilities"] = json!({});
        meta["io.modelcontextprotocol/clientInfo"] = json!({ "name": "test", "version": "1" });
        Self {
            address: address.into(),
            path: format!("/{path}"),
            host: address.into(),
            authorization: Some(format!("Bearer {}", server.token().secret())),
            origin: None,
            body: json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }),
        }
    }

    /// Sends it; answers the status and the body.
    async fn send(&self) -> (u16, String) {
        let body = self.body.to_string();
        let mut head = format!(
            "POST {} HTTP/1.0\r\nHost: {}\r\nContent-Type: application/json\r\n\
             Accept: application/json, text/event-stream\r\nMCP-Protocol-Version: {VERSION}\r\n\
             Mcp-Method: {}\r\nContent-Length: {}\r\n",
            self.path,
            self.host,
            self.body["method"].as_str().unwrap(),
            body.len(),
        );
        for (name, value) in [
            ("Authorization", self.authorization.as_deref()),
            ("Origin", self.origin.as_deref()),
            ("Mcp-Name", self.body["params"]["name"].as_str()),
        ] {
            if let Some(value) = value {
                head.push_str(&format!("{name}: {value}\r\n"));
            }
        }
        let mut stream = TcpStream::connect(&self.address).await.unwrap();
        stream
            .write_all(format!("{head}\r\n{body}").as_bytes())
            .await
            .unwrap();
        let mut answer = String::new();
        // HTTP 1.0: the answer ends with the connection. A server that
        // ends mid-call closes it without one.
        let _ = stream.read_to_string(&mut answer).await;
        let status = answer
            .split(' ')
            .nth(1)
            .and_then(|status| status.parse().ok())
            .unwrap_or(0);
        let (_, body) = answer.split_once("\r\n\r\n").unwrap_or_default();
        (status, body.to_string())
    }

    /// Sends it; answers the protocol's message.
    async fn message(&self) -> Value {
        let (status, body) = self.send().await;
        body.lines()
            .map(|line| line.strip_prefix("data:").unwrap_or(line))
            .find_map(|line| serde_json::from_str(line.trim()).ok())
            .unwrap_or_else(|| panic!("no message in {status}: {body}"))
    }
}

#[tokio::test]
async fn only_a_client_with_the_token_is_answered() {
    let (server, mut calls) = Server::start(vec![tool("measure")]).await.unwrap();
    let list = Request::new(&server, "tools/list", json!({}));
    let call = Request::new(
        &server,
        "tools/call",
        json!({ "name": "measure", "arguments": {} }),
    );
    let secret = server.token().secret().to_string();
    let mut wrong = secret.clone().into_bytes();
    wrong[63] = if wrong[63] == b'0' { b'1' } else { b'0' };
    let wrong = String::from_utf8(wrong).unwrap();
    for authorization in [
        None,
        Some(String::new()),
        Some("Bearer".into()),
        Some("Bearer ".into()),
        Some(format!("Bearer {wrong}")),
        Some(format!("Bearer {}", &secret[..63])),
        Some(format!("Bearer {secret}0")),
        Some(secret.clone()),
        Some(format!("Basic {secret}")),
    ] {
        for request in [&list, &call] {
            let refused = Request {
                authorization: authorization.clone(),
                ..request.clone()
            };
            let (status, body) = refused.send().await;
            assert_eq!(status, 401, "{authorization:?}");
            assert!(!body.contains("measure"), "it says nothing of its tools");
            assert!(!body.contains(&secret));
        }
    }
    // Without the token, a wrong path looks like the right one.
    let elsewhere = Request {
        path: "/elsewhere".into(),
        authorization: None,
        ..list.clone()
    };
    assert_eq!(elsewhere.send().await.0, 401);
    assert!(calls.try_recv().is_err(), "no refused call was handed on");
    assert_eq!(list.send().await.0, 200);
}

#[tokio::test]
async fn a_web_page_is_refused_even_with_the_token() {
    let (server, mut calls) = Server::start(vec![tool("measure")]).await.unwrap();
    let call = Request::new(
        &server,
        "tools/call",
        json!({ "name": "measure", "arguments": {} }),
    );
    // A page of the browser carries its origin; a name that was pointed to
    // this computer comes as the host (DNS rebinding).
    for origin in ["https://example.com", "http://localhost:3000", "null"] {
        let page = Request {
            origin: Some(origin.into()),
            ..call.clone()
        };
        assert_eq!(page.send().await.0, 403, "{origin}");
    }
    let rebound = Request {
        host: "example.com".into(),
        ..call.clone()
    };
    assert_eq!(rebound.send().await.0, 403);
    let elsewhere = Request {
        path: "/other".into(),
        ..call
    };
    assert_eq!(elsewhere.send().await.0, 404);
    assert!(calls.try_recv().is_err());
}

#[tokio::test]
async fn it_listens_on_loopback_only_and_each_server_has_its_own_token() {
    let (one, _calls) = Server::start(Vec::new()).await.unwrap();
    let (two, _more) = Server::start(Vec::new()).await.unwrap();
    for server in [&one, &two] {
        assert!(
            server.url().starts_with("http://127.0.0.1:"),
            "{}",
            server.url()
        );
        assert_eq!(server.token().secret().len(), 64);
    }
    assert_ne!(one.token().secret(), two.token().secret());
    // The port is closed on this computer's other addresses.
    let port = one.url().rsplit(':').next().unwrap().replace("/mcp", "");
    let outside = std::net::UdpSocket::bind("0.0.0.0:0").and_then(|socket| {
        // Nothing is sent: this only asks which address would be used.
        socket.connect("192.0.2.1:9")?;
        socket.local_addr()
    });
    if let Ok(address) = outside
        && !address.ip().is_loopback()
    {
        let refused = TcpStream::connect(format!("{}:{port}", address.ip())).await;
        assert!(refused.is_err(), "{address}");
    }
    // What the app prints of it never holds the token.
    let printed = format!("{one:?} {:?}", one.token());
    assert!(!printed.contains(one.token().secret()), "{printed}");
}

#[tokio::test]
async fn it_lists_the_tools_it_was_given_and_nothing_else() {
    let offered = ["measure", "create_part", "start_work"].map(tool);
    let (server, _calls) = Server::start(offered.to_vec()).await.unwrap();
    let answer = Request::new(&server, "tools/list", json!({}))
        .message()
        .await;
    let tools = answer["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 3);
    assert_eq!(tools[0]["name"], "measure");
    assert_eq!(tools[1]["name"], "create_part");
    assert_eq!(tools[0]["description"], "The app's measure.");
    assert_eq!(tools[0]["inputSchema"], tool("measure").input_schema);
    // A long result reaches the model whole.
    assert_eq!(tools[0]["_meta"]["anthropic/maxResultSizeChars"], 500_000);
    // Claude Code may hold a tool back for a search, unless it says so.
    assert!(tools[0]["_meta"]["anthropic/alwaysLoad"].is_null());
    assert_eq!(tools[2]["_meta"]["anthropic/alwaysLoad"], true);
    assert!(answer["result"]["resources"].is_null());
}

#[tokio::test]
async fn a_call_waits_for_its_answer_and_a_failed_one_says_so() {
    let (server, mut calls) = Server::start(vec![tool("measure")]).await.unwrap();
    let call = Request::new(
        &server,
        "tools/call",
        json!({
            "name": "measure",
            "arguments": { "part": "plate" },
            "_meta": { "claudecode/toolUseId": "toolu_1" },
        }),
    );
    for is_error in [false, true] {
        let sent = tokio::spawn({
            let call = call.clone();
            async move { call.message().await }
        });
        let got = calls.recv().await.unwrap();
        assert_eq!(got.id.as_deref(), Some("toolu_1"));
        assert_eq!(got.name, "measure");
        assert_eq!(got.input, json!({ "part": "plate" }));
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!sent.is_finished(), "it waits");
        got.answer(Answer::text("{\"ok\":true}", is_error)).unwrap();
        let result = sent.await.unwrap()["result"].clone();
        assert_eq!(
            result["content"],
            json!([{ "type": "text", "text": "{\"ok\":true}" }])
        );
        assert_eq!(result["isError"].as_bool().unwrap_or(false), is_error);
    }
}

#[tokio::test]
async fn a_call_of_a_tool_it_does_not_offer_never_reaches_the_app() {
    let (server, mut calls) = Server::start(vec![tool("measure")]).await.unwrap();
    for name in ["start_print", "create_part", "MEASURE", ""] {
        let answer = Request::new(
            &server,
            "tools/call",
            json!({ "name": name, "arguments": {} }),
        )
        .message()
        .await;
        assert!(answer["error"].is_object(), "{name}: {answer}");
    }
    assert!(calls.try_recv().is_err());
}

#[tokio::test]
async fn it_ends_with_its_owner_and_open_calls_end_with_it() {
    let (server, mut calls) = Server::start(vec![tool("measure")]).await.unwrap();
    let call = Request::new(
        &server,
        "tools/call",
        json!({ "name": "measure", "arguments": {} }),
    );
    let sent = tokio::spawn({
        let call = call.clone();
        async move { call.send().await }
    });
    let open = calls.recv().await.unwrap();
    drop(server);
    let ended = tokio::time::timeout(Duration::from_secs(5), sent).await;
    let (_, body) = ended.expect("the call ends with the server").unwrap();
    assert!(!body.contains("\"content\""), "it got no result: {body}");
    // An answer that comes too late goes nowhere.
    assert!(open.is_over());
    assert!(open.answer(Answer::text("", false)).is_err());
    assert!(TcpStream::connect(&call.address).await.is_err());
}

#[tokio::test]
async fn a_tool_whose_input_is_no_object_keeps_the_server_from_starting() {
    let odd = Tool {
        input_schema: json!("text"),
        ..tool("odd")
    };
    let err = Server::start(vec![tool("measure"), odd]).await.unwrap_err();
    assert_eq!(err, McpError::Schema { tool: "odd".into() });
    assert!(err.to_string().contains("odd"));
}

/// What the next event is, within a few seconds.
async fn next(events: &mut UnboundedReceiver<Event>) -> Event {
    let event = tokio::time::timeout(Duration::from_secs(5), events.recv()).await;
    event.unwrap().unwrap()
}

async fn came(events: &mut UnboundedReceiver<Event>) -> Client {
    match next(events).await {
        Event::Came(client) => client,
        other => panic!("{other:?}"),
    }
}

/// A line as a client opens it: its request, which a test changes, and the
/// connection after it.
struct Line {
    stream: BufReader<TcpStream>,
    status: u16,
}

impl Line {
    async fn open(server: &Server, change: impl Fn(&str) -> String) -> Self {
        let address = format!("127.0.0.1:{}", server.port());
        let (path, protocol) = LINE;
        let head = format!(
            "GET {path} HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {}\r\n\
             Connection: upgrade\r\nUpgrade: {protocol}\r\n\r\n",
            server.token().secret()
        );
        let mut stream = TcpStream::connect(&address).await.unwrap();
        stream.write_all(change(&head).as_bytes()).await.unwrap();
        let mut stream = BufReader::new(stream);
        let mut first = String::new();
        stream.read_line(&mut first).await.unwrap();
        let status = first.split(' ').nth(1).unwrap().parse().unwrap();
        let mut header = String::new();
        while stream.read_line(&mut header).await.unwrap() > 2 {
            header.clear();
        }
        Self { stream, status }
    }

    async fn write(&mut self, message: Value) {
        let line = format!("{message}\n");
        self.stream.write_all(line.as_bytes()).await.unwrap();
    }

    async fn read(&mut self) -> Value {
        let mut line = String::new();
        let read = self.stream.read_line(&mut line);
        let read = tokio::time::timeout(Duration::from_secs(5), read).await;
        read.unwrap().unwrap();
        serde_json::from_str(&line).unwrap_or_else(|err| panic!("{err}: {line:?}"))
    }

    /// The handshake every program that starts a command does.
    async fn greet(&mut self, name: &str) -> Value {
        self.write(json!({
            "jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": name, "version": "2.1" },
            },
        }))
        .await;
        let answer = self.read().await;
        self.write(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .await;
        answer["result"].clone()
    }
}

/// F-310: a program that only starts a command talks over one connection.
#[tokio::test]
async fn a_program_on_a_line_is_told_how_to_work_and_leaves_with_it() {
    let (server, mut events) =
        Server::open(vec![tool("measure")], "Call start_work first.", |_| false)
            .await
            .unwrap();
    let mut line = Line::open(&server, str::to_string).await;
    assert_eq!(line.status, 101);
    let greeted = line.greet("claude-code").await;
    assert_eq!(greeted["instructions"], "Call start_work first.");
    assert_eq!(greeted["protocolVersion"], "2025-06-18");
    let client = came(&mut events).await;
    assert_eq!((&*client.name, &*client.version), ("claude-code", "2.1"));
    assert!(client.line);

    line.write(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
        .await;
    assert_eq!(line.read().await["result"]["tools"][0]["name"], "measure");
    line.write(json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": { "name": "measure", "arguments": { "part": "plate" } },
    }))
    .await;
    let Event::Called { client: by, call } = next(&mut events).await else {
        panic!("a call");
    };
    assert_eq!(by, client);
    assert_eq!(call.input, json!({ "part": "plate" }));
    let picture = Piece::Image {
        media_type: "image/png",
        bytes: b"png".as_slice().into(),
    };
    call.answer(Answer {
        content: vec![Piece::Text("from the front".into()), picture],
        is_error: false,
    })
    .unwrap();
    assert_eq!(
        line.read().await["result"]["content"],
        json!([
            { "type": "text", "text": "from the front" },
            { "type": "image", "data": "cG5n", "mimeType": "image/png" },
        ])
    );
    drop(line);
    assert!(matches!(next(&mut events).await, Event::Left(id) if id == client.id));
}

#[tokio::test]
async fn a_call_the_program_cancels_is_over_for_the_app() {
    let (server, mut events) = Server::open(vec![tool("measure")], "", |_| false)
        .await
        .unwrap();
    let mut line = Line::open(&server, str::to_string).await;
    line.greet("claude-code").await;
    came(&mut events).await;
    line.write(json!({
        "jsonrpc": "2.0", "id": 7, "method": "tools/call",
        "params": { "name": "measure", "arguments": {} },
    }))
    .await;
    let Event::Called { call, .. } = next(&mut events).await else {
        panic!("a call");
    };
    assert!(!call.is_over());
    line.write(json!({
        "jsonrpc": "2.0", "method": "notifications/cancelled",
        "params": { "requestId": 7 },
    }))
    .await;
    for _ in 0..100 {
        if call.is_over() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let answer = Answer::text("4 mm", false);
    assert_eq!(call.answer(answer.clone()), Err(answer));
}

/// NF-15: a line takes the same token as HTTP, and no web page.
#[tokio::test]
async fn a_line_needs_the_token_too() {
    let (server, mut events) = Server::open(vec![tool("measure")], "", |_| false)
        .await
        .unwrap();
    let secret = server.token().secret().to_string();
    type Change = Box<dyn Fn(&str) -> String>;
    let cases: [(u16, Change); 6] = [
        (401, Box::new(move |head| head.replace(&secret, "0"))),
        (
            401,
            Box::new(|head| head.replace("Authorization", "X-Authorization")),
        ),
        (
            403,
            Box::new(|head| head.replace("Upgrade:", "Origin: http://localhost\r\nUpgrade:")),
        ),
        (
            403,
            Box::new(|head| head.replace("Host: 127.0.0.1", "Host: example.com")),
        ),
        (426, Box::new(|head| head.replace(LINE.1, "websocket"))),
        (404, Box::new(|head| head.replace(LINE.0, "/other"))),
    ];
    for (status, change) in cases {
        assert_eq!(Line::open(&server, change).await.status, status);
    }
    assert!(events.try_recv().is_err(), "nobody connected");
    // The server of the app's own Claude Code has no lines.
    let (own, _calls) = Server::start(vec![tool("measure")]).await.unwrap();
    assert_eq!(Line::open(&own, str::to_string).await.status, 404);
}

#[tokio::test]
async fn a_program_over_http_says_who_it_is_with_each_request() {
    let (server, mut events) = Server::open(vec![tool("measure")], "", |_| false)
        .await
        .unwrap();
    Request::new(&server, "tools/list", json!({}))
        .message()
        .await;
    let client = came(&mut events).await;
    assert_eq!((&*client.name, client.line), ("test", false));
    let call = Request::new(
        &server,
        "tools/call",
        json!({ "name": "measure", "arguments": {} }),
    );
    let sent = tokio::spawn(async move { call.message().await });
    let Event::Called { client: by, call } = next(&mut events).await else {
        panic!("a call");
    };
    assert_eq!(by, client, "it is known already");
    call.answer(Answer::text("4 mm", false)).unwrap();
    assert_eq!(sent.await.unwrap()["result"]["content"][0]["text"], "4 mm");
    // What ends the server ends every connection.
    let mut line = Line::open(&server, str::to_string).await;
    line.greet("claude-code").await;
    came(&mut events).await;
    drop(server);
    let mut rest = String::new();
    let ended = line.stream.read_to_string(&mut rest);
    let ended = tokio::time::timeout(Duration::from_secs(5), ended).await;
    assert!(ended.is_ok(), "the line ends with the server");
}

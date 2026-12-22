//! The app's MCP server as a client on this computer meets it: who it
//! answers, what it lists and how a call gets its result (F-310, NF-15).
//! The requests are written by hand, so the tests see each header.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use acw_mcp::{Answer, McpError, Server, Tool};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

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
    let (server, _calls) = Server::start(vec![tool("measure"), tool("create_part")])
        .await
        .unwrap();
    let answer = Request::new(&server, "tools/list", json!({}))
        .message()
        .await;
    let tools = answer["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[0]["name"], "measure");
    assert_eq!(tools[1]["name"], "create_part");
    assert_eq!(tools[0]["description"], "The app's measure.");
    assert_eq!(tools[0]["inputSchema"], tool("measure").input_schema);
    // A long result reaches the model whole.
    assert_eq!(tools[0]["_meta"]["anthropic/maxResultSizeChars"], 500_000);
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
        got.answer(Answer {
            content: "{\"ok\":true}".into(),
            is_error,
        });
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
    open.answer(Answer {
        content: String::new(),
        is_error: false,
    });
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

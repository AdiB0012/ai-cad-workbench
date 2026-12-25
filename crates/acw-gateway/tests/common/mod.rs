//! What the contract tests and the live check share: the conversation
//! both adapters are asked, a key store in memory, and a server on this
//! computer that replays a recorded answer and keeps the request.

// Each test file uses its own part of this module.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use acw_gateway::{
    ChatRequest, Image, MediaType, Message, Opaque, Part, Role, ToolCall, ToolDef, ToolResult,
    Usage,
};
use acw_net::keychain::testing::MemoryStore;
use acw_net::{Keychain, Net, Secret};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::oneshot;

/// A 1×1 PNG, one orange pixel.
pub const PNG: [u8; 69] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xdf, 0xc0, 0x00,
    0x00, 0x04, 0x01, 0x01, 0x80, 0xc5, 0x2a, 0x18, 0x5d, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

/// The conversation every adapter is asked: instructions, a first message
/// with an image when `image` is set, a reply, and a question.
pub fn conversation(image: bool, max_tokens: u32) -> ChatRequest {
    let mut first = vec![Part::Text(
        "The user selected these in the model, named as the tools take them:\n- face of part plate: {\"face\":\"top\"}".into(),
    )];
    if image {
        first.push(Part::Image(Image {
            media_type: MediaType::Png,
            bytes: Arc::from(&PNG[..]),
        }));
    }
    first.push(Part::Text("What colour is this?".into()));
    ChatRequest {
        system: "You are terse. Lengths are in millimetres.".into(),
        messages: vec![
            Message {
                role: Role::User,
                parts: first,
            },
            Message {
                role: Role::Assistant,
                parts: vec![Part::Text("Orange.".into())],
            },
            Message {
                role: Role::User,
                parts: vec![Part::Text("Now answer with the single word: pong".into())],
            },
        ],
        max_tokens,
        tools: Vec::new(),
    }
}

/// The conversation of a tool loop: a tool offered, an earlier reply that
/// thought and called it twice, the results (one failed) with a line of
/// text, as every adapter is asked it.
pub fn tool_conversation() -> ChatRequest {
    ChatRequest {
        system: "You are terse. Lengths are in millimetres.".into(),
        messages: vec![
            Message {
                role: Role::User,
                parts: vec![Part::Text("How thick is the plate?".into())],
            },
            Message {
                role: Role::Assistant,
                parts: vec![
                    Part::Opaque(Opaque {
                        provider: "anthropic".into(),
                        data: json!({
                            "type": "thinking",
                            "thinking": "",
                            "signature": "EqQBCgIYAhIMMadeUpSignature0001"
                        }),
                    }),
                    Part::Text("Let me look.".into()),
                    Part::ToolCall(ToolCall {
                        id: "toolu_01MadeUpCallId0000000001".into(),
                        name: "measure".into(),
                        input: json!({ "part": "plate", "of": "bbox" }),
                    }),
                    Part::ToolCall(ToolCall {
                        id: "toolu_01MadeUpCallId0000000002".into(),
                        name: "measure".into(),
                        input: json!({ "part": "lid" }),
                    }),
                ],
            },
            Message {
                role: Role::User,
                parts: vec![
                    Part::Text("Answer briefly.".into()),
                    Part::ToolResult(ToolResult {
                        call_id: "toolu_01MadeUpCallId0000000001".into(),
                        content: r#"{"ok":true,"measure":{"size_z_mm":4.0}}"#.into(),
                        is_error: false,
                    }),
                    Part::ToolResult(ToolResult {
                        call_id: "toolu_01MadeUpCallId0000000002".into(),
                        content: r#"{"ok":false,"error":{"code":"INVALID_INPUT"}}"#.into(),
                        is_error: true,
                    }),
                ],
            },
        ],
        max_tokens: 1024,
        tools: vec![ToolDef {
            name: "measure".into(),
            description: "Measure a part.".into(),
            input_schema: json!({
                "type": "object",
                "required": ["part"],
                "properties": { "part": { "type": "string" }, "of": { "type": "string" } },
                "additionalProperties": false
            }),
        }],
    }
}

/// The guard, with local-only mode as given.
pub fn net(local_only: bool) -> Arc<Net> {
    Arc::new(Net::new(local_only, || "2026-12-18T20:00:00Z".to_string()).unwrap())
}

/// A keychain in memory, with `key` saved for `provider` if given.
pub fn keychain(provider: &str, key: Option<&str>) -> (Keychain, Arc<MemoryStore>) {
    let store = Arc::new(MemoryStore::default());
    let keychain = Keychain::with_store(store.clone());
    if let Some(key) = key {
        keychain.save(provider, &Secret::new(key).unwrap()).unwrap();
    }
    (keychain, store)
}

/// A reply's usage as an expectation file gives it: the cached tokens only
/// where there are any (F-305).
pub fn usage_json(usage: Usage) -> Value {
    let mut out = json!({
        "input_tokens": usage.input_tokens,
        "output_tokens": usage.output_tokens,
    });
    for (name, tokens) in [
        ("cache_read_tokens", usage.cache_read_tokens),
        ("cache_write_tokens", usage.cache_write_tokens),
    ] {
        if tokens > 0 {
            out[name] = json!(tokens);
        }
    }
    out
}

/// The folder of a provider's recordings.
pub fn recordings(provider: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("recordings")
        .join(provider)
}

/// A request as the replay server got it.
#[derive(Debug, Clone, Default)]
pub struct Got {
    /// The request line and headers, header names in lower case.
    pub head: String,
    pub body: Vec<u8>,
}

impl Got {
    /// The value of header `name`, if the request had it.
    pub fn header(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|line| {
            let (n, v) = line.split_once(':')?;
            n.eq_ignore_ascii_case(name).then(|| v.trim().to_string())
        })
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).unwrap()
    }
}

/// How the replay server ends its answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// Ends the body and closes the connection.
    Close,
    /// Keeps the connection open, as a reply still under way does.
    Hang,
    /// Sends nothing at all, not even the status, and keeps the
    /// connection open, as a server that never answers does.
    Mute,
}

/// A server that answers one request with `status` and `body`, sent in
/// pieces of `piece` bytes so events arrive cut at odd places.
pub struct Replay {
    pub port: u16,
    got: Arc<Mutex<Option<Got>>>,
    closed: Option<oneshot::Receiver<()>>,
}

impl Replay {
    /// Answers with `status`: a stream for 200, JSON for any other.
    pub async fn start(status: u16, body: Vec<u8>, piece: usize, ending: Ending) -> Self {
        let kind = if status == 200 {
            "text/event-stream; charset=utf-8"
        } else {
            "application/json"
        };
        Self::start_as(status, kind, body, piece, ending).await
    }

    /// Answers with `status` and the content type `kind`.
    pub async fn start_as(
        status: u16,
        kind: &'static str,
        body: Vec<u8>,
        piece: usize,
        ending: Ending,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let got = Arc::new(Mutex::new(None));
        let kept = Arc::clone(&got);
        let (tx, closed) = oneshot::channel();
        tokio::spawn(async move {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let request = read_request(&mut socket).await;
            *kept.lock().unwrap() = Some(request);
            if ending == Ending::Mute {
                let mut buf = [0u8; 64];
                while matches!(socket.read(&mut buf).await, Ok(n) if n > 0) {}
                let _ = tx.send(());
                return;
            }
            let head = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: {kind}\r\ntransfer-encoding: chunked\r\n\r\n"
            );
            socket.write_all(head.as_bytes()).await.unwrap();
            for slice in body.chunks(piece.max(1)) {
                let framed = [format!("{:x}\r\n", slice.len()).as_bytes(), slice, b"\r\n"].concat();
                if socket.write_all(&framed).await.is_err() {
                    let _ = tx.send(());
                    return;
                }
                socket.flush().await.unwrap();
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            if ending == Ending::Close {
                let _ = socket.write_all(b"0\r\n\r\n").await;
                return;
            }
            // Waits until the client lets go of the connection.
            let mut buf = [0u8; 64];
            while matches!(socket.read(&mut buf).await, Ok(n) if n > 0) {}
            let _ = tx.send(());
        });
        Self {
            port,
            got,
            closed: Some(closed),
        }
    }

    /// The server's address, as an adapter takes it.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// The request the server got, if one came.
    pub fn got(&self) -> Option<Got> {
        self.got.lock().unwrap().clone()
    }

    /// Waits until the client closed the connection of a hanging answer.
    pub async fn closed(&mut self) {
        let closed = self.closed.take().unwrap();
        tokio::time::timeout(Duration::from_secs(5), closed)
            .await
            .expect("the client should close the connection")
            .unwrap();
    }
}

async fn read_request(socket: &mut tokio::net::TcpStream) -> Got {
    let mut got = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = socket.read(&mut buf).await.unwrap();
        assert!(n > 0, "the request ended early");
        got.extend_from_slice(&buf[..n]);
        if let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8(got[..end].to_vec()).unwrap();
            let length = head
                .lines()
                .find_map(|l| {
                    let (n, v) = l.split_once(':')?;
                    n.eq_ignore_ascii_case("content-length")
                        .then(|| v.trim().parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            while got.len() < end + 4 + length {
                let n = socket.read(&mut buf).await.unwrap();
                assert!(n > 0, "the body ended early");
                got.extend_from_slice(&buf[..n]);
            }
            return Got {
                head,
                body: got[end + 4..end + 4 + length].to_vec(),
            };
        }
    }
}

/// A server that answers each request by its method and path, such as
/// `GET /v1/models`, with a JSON answer, and 404 for any other: a server
/// asked several questions in turn. It keeps every request.
pub struct Routes {
    pub port: u16,
    got: Arc<Mutex<Vec<Got>>>,
}

impl Routes {
    /// Answers `"GET /path"` with `(status, body)` for each route given. A
    /// route given more than once answers with one after the other, and then
    /// goes on with the last.
    pub async fn start(routes: Vec<(&'static str, u16, String)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let got = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&got);
        tokio::spawn(async move {
            let mut routes = routes;
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let request = read_request(&mut socket).await;
                let line = request.head.lines().next().unwrap_or("").to_string();
                kept.lock().unwrap().push(request);
                let same: Vec<usize> = (0..routes.len())
                    .filter(|&at| line.starts_with(&format!("{} ", routes[at].0)))
                    .collect();
                let (status, body) = match same[..] {
                    [] => (404, r#"{"error":"not found"}"#.to_string()),
                    [at] => (routes[at].1, routes[at].2.clone()),
                    [at, ..] => {
                        let (_, status, body) = routes.remove(at);
                        (status, body)
                    }
                };
                let answer = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(answer.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });
        Self { port, got }
    }

    /// The server's address, as an adapter takes it.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// The request lines the server got, in order, such as
    /// `POST /api/show`.
    pub fn asked(&self) -> Vec<String> {
        self.got
            .lock()
            .unwrap()
            .iter()
            .map(|g| {
                let line = g.head.lines().next().unwrap_or("");
                line.rsplit_once(' ').map_or(line, |(l, _)| l).to_string()
            })
            .collect()
    }

    /// Every request the server got, in order.
    pub fn got(&self) -> Vec<Got> {
        self.got.lock().unwrap().clone()
    }
}

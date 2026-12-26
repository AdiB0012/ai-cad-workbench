//! ACW-213: a small model on the user's own computer, through Tauri IPC on
//! Tauri's mock runtime. A server on this computer stands in for Ollama,
//! which says the context window only of a model it has loaded (F-302,
//! F-307), and which answers a tool call it cannot read with an error 500
//! (F-309).

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use acw_app::commands::Bench;
use acw_app::startup::StartClock;
use acw_app::{Options, Shell};
use acw_net::Keychain;
use acw_net::keychain::testing::MemoryStore;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};

const MODEL: &str = "qwen3-vl:8b";

/// What the stand-in answers to a chat request.
#[derive(Clone)]
enum Says {
    Words(&'static str),
    /// A call of `get_model_summary`.
    Look,
    /// The status and message of a failure.
    Error(&'static str, &'static str),
    /// The model runs with this window from now on, and the request is
    /// longer.
    Shrinks(u32),
}

/// Ollama 0.40 for a tool call that is no valid JSON: the message of
/// recording `tools/broken_call.json`.
const BROKEN: Says = Says::Error(
    "500 Internal Server Error",
    "invalid character ':' after array element",
);

#[derive(Default)]
struct Server {
    /// The window Ollama gives the model when it loads it.
    window: u32,
    loaded: bool,
    /// A load never ends.
    hangs: bool,
    /// Why a load fails.
    broken: Option<&'static str>,
    says: VecDeque<Says>,
    /// The path of each request that came, and the bodies of the chat's.
    asked: Vec<String>,
    chats: Vec<Value>,
}

/// The stand-in for Ollama.
#[derive(Clone)]
struct Ollama(Arc<Mutex<Server>>);

impl Ollama {
    /// Starts it, and gives its address.
    fn start(window: u32, says: impl IntoIterator<Item = Says>) -> (Self, String) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let ollama = Self(Arc::new(Mutex::new(Server {
            window,
            says: says.into_iter().collect(),
            ..Server::default()
        })));
        let serving = ollama.clone();
        std::thread::spawn(move || {
            for socket in listener.incoming() {
                let serving = serving.clone();
                std::thread::spawn(move || serving.answer(socket.unwrap()));
            }
        });
        (ollama, format!("http://127.0.0.1:{port}/v1"))
    }

    fn set<T>(&self, change: impl FnOnce(&mut Server) -> T) -> T {
        change(&mut self.0.lock().unwrap())
    }

    fn chats(&self) -> Vec<Value> {
        self.set(|s| s.chats.clone())
    }

    /// How often `path` was asked.
    fn asked(&self, path: &str) -> usize {
        self.set(|s| s.asked.iter().filter(|p| *p == path).count())
    }

    fn answer(&self, mut socket: TcpStream) {
        let Some((path, body)) = read_request(&mut socket) else {
            return;
        };
        self.set(|s| s.asked.push(path.clone()));
        let ok = "200 OK";
        let error = |why: &str| json!({ "error": { "message": why, "type": "api_error" } });
        let (status, answer) = match path.as_str() {
            "/v1/models" => (ok, json!({ "object": "list", "data": [] })),
            "/api/show" => (
                ok,
                json!({
                    "capabilities": ["completion", "tools", "vision"],
                    "model_info": { "general.architecture": "qwen3vl",
                                    "qwen3vl.context_length": 262_144 }
                }),
            ),
            "/api/ps" => {
                let (loaded, window) = self.set(|s| (s.loaded, s.window));
                let running = json!({ "name": MODEL, "model": MODEL, "context_length": window });
                (
                    ok,
                    json!({ "models": loaded.then_some(running).into_iter().collect::<Vec<_>>() }),
                )
            }
            "/api/generate" => {
                assert_eq!(body, json!({ "model": MODEL }));
                if self.set(|s| s.hangs) {
                    std::thread::sleep(Duration::from_secs(60));
                }
                match self.set(|s| s.broken) {
                    Some(why) => ("500 Internal Server Error", json!({ "error": why })),
                    None => {
                        self.set(|s| s.loaded = true);
                        (
                            ok,
                            json!({ "model": MODEL, "done": true, "done_reason": "load" }),
                        )
                    }
                }
            }
            "/v1/chat/completions" => {
                let says = self.set(|s| {
                    s.loaded = true;
                    s.chats.push(body);
                    s.says.pop_front().unwrap()
                });
                match says {
                    Says::Error(status, why) => (status, error(why)),
                    Says::Shrinks(window) => {
                        self.set(|s| s.window = window);
                        let why = "the prompt is longer than the context length currently \
                                   available to the model";
                        ("400 Bad Request", error(why))
                    }
                    says => return stream(&mut socket, &says),
                }
            }
            _ => ("404 Not Found", json!({ "error": "not found" })),
        };
        let answer = answer.to_string();
        let head = format!(
            "HTTP/1.1 {status}\r\ncontent-type: application/json\r\n\
             content-length: {}\r\nconnection: close\r\n\r\n",
            answer.len()
        );
        let _ = socket.write_all((head + &answer).as_bytes());
    }
}

/// Streams a reply that worked.
fn stream(socket: &mut TcpStream, says: &Says) {
    let (delta, end) = match says {
        Says::Words(words) => (json!({ "content": words }), "stop"),
        _ => (
            json!({ "tool_calls": [{ "index": 0, "id": "call_1", "type": "function",
                "function": { "name": "get_model_summary", "arguments": "{}" } }] }),
            "tool_calls",
        ),
    };
    let chunk =
        json!({ "choices": [{ "index": 0, "delta": delta, "finish_reason": Value::Null }] });
    let last = json!({ "choices": [{ "index": 0, "delta": {}, "finish_reason": end }] });
    let body = format!("data: {chunk}\n\ndata: {last}\n\ndata: [DONE]\n\n");
    let head = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\
         content-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    let _ = socket.write_all((head + &body).as_bytes());
}

/// Reads one request from `socket`: its path and its body.
fn read_request(socket: &mut TcpStream) -> Option<(String, Value)> {
    let mut got = Vec::new();
    let mut buffer = [0u8; 16_384];
    loop {
        let n = socket.read(&mut buffer).ok().filter(|n| *n > 0)?;
        got.extend_from_slice(&buffer[..n]);
        let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&got[..end]).to_lowercase();
        let length = head
            .lines()
            .find_map(|l| l.strip_prefix("content-length:"))
            .map_or(0, |n| n.trim().parse().unwrap());
        if got.len() >= end + 4 + length {
            let path = head.split(' ').nth(1)?.to_string();
            let body = serde_json::from_slice(&got[end + 4..]).unwrap_or_default();
            return Some((path, body));
        }
    }
}

struct Run {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
}

impl Run {
    /// The app with a new project in `dir` and the model of the server at
    /// `url` picked.
    fn start(dir: &Path, url: &str) -> Self {
        let shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
        let app = acw_app::builder(mock_builder(), shell)
            .build(mock_context(noop_assets()))
            .unwrap();
        let bench = app.state::<Bench>();
        bench.start_net(app.handle(), Some(dir.join("config")));
        bench.start_models(Keychain::with_store(Arc::new(MemoryStore::default())));
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let run = Self { _app: app, window };
        let folder = dir.join("gearbox");
        run.invoke(
            "project_create",
            json!({ "folder": folder.to_str().unwrap() }),
        )
        .unwrap();
        run.invoke(
            "model_set",
            json!({ "provider": "openai_compatible", "model": MODEL, "base_url": url }),
        )
        .unwrap();
        run
    }

    fn invoke(&self, cmd: &str, args: Value) -> Result<Value, Value> {
        let request = InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: if cfg!(windows) {
                "http://tauri.localhost"
            } else {
                "tauri://localhost"
            }
            .parse()
            .unwrap(),
            body: InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };
        get_ipc_response(&self.window, request).map(|body| body.deserialize().unwrap())
    }

    fn send(&self, text: &str) -> Result<Value, Value> {
        self.invoke("chat_send", json!({ "text": text }))
    }

    fn slices(&self) -> Value {
        self.invoke("project_snapshot", json!({})).unwrap()["slices"].take()
    }

    /// The model's window as the settings show it.
    fn window_known(&self) -> Value {
        let slices = self.slices();
        let known = &slices["models"]["openai_compatible"]["capabilities"]["values"];
        let known = known.as_array().unwrap().iter();
        let named = known.filter(|v| v["name"] == "context_tokens");
        named.map(|v| v["value"].clone()).next_back().unwrap()
    }

    /// The messages once `done` holds for the chat.
    fn messages_when(&self, done: impl Fn(&Value) -> bool) -> Vec<Value> {
        let started = Instant::now();
        loop {
            let chat = self.slices()["chat"].take();
            if done(&chat) {
                return chat["messages"].as_array().unwrap().clone();
            }
            assert!(started.elapsed() < Duration::from_secs(20), "{chat}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The messages once the turn has ended.
    fn ended(&self) -> Vec<Value> {
        self.messages_when(|chat| chat["turn"].is_null())
    }
}

/// The state and the error's code of each message.
fn ends(messages: &[Value]) -> Vec<(&str, Option<&str>)> {
    messages
        .iter()
        .map(|m| (m["state"].as_str().unwrap(), m["error"]["code"].as_str()))
        .collect()
}

/// Whether `request` was cut to fit a window: the reply gets less than the
/// app asks for where it knows none.
fn reply_tokens(request: &Value) -> u64 {
    request["max_tokens"].as_u64().unwrap()
}

#[test]
fn the_first_message_names_the_window_that_ollama_gave_the_model() {
    let dir = tempfile::TempDir::new().unwrap();
    // Ollama's window on a computer with little video memory.
    let (ollama, url) = Ollama::start(4_096, [Says::Words("A plate.")]);
    let run = Run::start(dir.path(), &url);
    assert_eq!(ollama.asked("/api/generate"), 0, "a pick loads nothing");
    run.send("What is in the project?").unwrap();
    let messages = run.ended();
    assert_eq!(ends(&messages), [("done", None), ("limit", None)]);
    let limit = &messages[1]["limit"];
    assert_eq!(
        (&limit["limit"], &limit["allowed"]),
        (&json!("window"), &json!(4_096.0))
    );
    let needed = limit["used"].as_f64().unwrap();
    assert!(needed > 4_096.0, "{limit}");
    // The model got nothing it could not read.
    assert!(ollama.chats().is_empty());
    assert_eq!(run.window_known(), 4_096);

    // The next message is refused before it is sent, with the same sizes.
    let refused = run.send("And now?").unwrap_err();
    assert_eq!(refused["code"], "context_too_small");
    assert!(
        refused["detail"].as_str().unwrap().contains("4096"),
        "{refused}"
    );

    // The user gives Ollama a larger window and starts it again, as the
    // message says. The same message goes, with nothing to click.
    ollama.set(|s| (s.window, s.loaded) = (32_768, false));
    run.send("And now?").unwrap();
    let messages = run.ended();
    assert_eq!(messages.last().unwrap()["text"], "A plate.");
    assert_eq!(run.window_known(), 32_768);
    assert_eq!(ollama.chats().len(), 1);
}

#[test]
fn a_model_that_is_loaded_and_large_enough_answers_the_first_message() {
    let dir = tempfile::TempDir::new().unwrap();
    let (ollama, url) = Ollama::start(16_384, [Says::Words("One."), Says::Words("Two.")]);
    let run = Run::start(dir.path(), &url);
    run.send("What is in the project?").unwrap();
    assert_eq!(run.ended().last().unwrap()["text"], "One.");
    assert_eq!(run.window_known(), 16_384);
    run.send("And now?").unwrap();
    assert_eq!(run.ended().last().unwrap()["text"], "Two.");
    // Both requests were sized to the window, and one load was enough.
    let chats = ollama.chats();
    let sized: Vec<bool> = chats.iter().map(|c| reply_tokens(c) < 16_000).collect();
    assert_eq!(
        sized,
        [true, true],
        "{:?}",
        chats.iter().map(reply_tokens).collect::<Vec<_>>()
    );
    assert_eq!(ollama.asked("/api/generate"), 1);
}

#[test]
fn a_broken_tool_call_does_not_end_the_turn() {
    let dir = tempfile::TempDir::new().unwrap();
    let says = [Says::Look, BROKEN, BROKEN, Says::Words("It is empty.")];
    let (ollama, url) = Ollama::start(32_768, says);
    let run = Run::start(dir.path(), &url);
    run.send("What is in the project?").unwrap();
    let messages = run.ended();
    let bad = Some("model_bad_call");
    assert_eq!(
        ends(&messages),
        [
            ("done", None),
            ("done", None),
            ("retried", bad),
            ("retried", bad),
            ("done", None)
        ]
    );
    assert_eq!(
        messages[2]["retry"],
        json!({ "number": 1, "of": 3, "wait_s": 0 })
    );
    assert_eq!(messages[3]["retry"]["number"], 2);
    assert_eq!(messages[4]["text"], "It is empty.");
    // The model heard what was wrong, once per lost reply.
    let chats = ollama.chats();
    let heard = |request: &Value| {
        let said = request["messages"].to_string();
        said.matches("its tool call could not be read").count()
    };
    assert_eq!(chats.iter().map(heard).collect::<Vec<_>>(), [0, 0, 1, 2]);
}

#[test]
fn after_the_last_try_the_message_says_what_happened() {
    let dir = tempfile::TempDir::new().unwrap();
    let (ollama, url) = Ollama::start(32_768, [BROKEN, BROKEN, BROKEN, BROKEN]);
    let run = Run::start(dir.path(), &url);
    run.send("What is in the project?").unwrap();
    let messages = run.ended();
    let states: Vec<&str> = ends(&messages).iter().map(|(state, _)| *state).collect();
    assert_eq!(states, ["done", "retried", "retried", "retried", "failed"]);
    let last = messages.last().unwrap();
    assert_eq!(last["error"]["code"], "model_bad_call");
    assert_eq!(last["retry"], Value::Null);
    assert_eq!(ollama.chats().len(), 4);
}

/// Ollama starts again with another window between two messages, or in the
/// middle of a turn. For a model that reads no images it would cut a request
/// that is too long and say nothing, so the app asks before each turn.
#[test]
fn the_app_goes_by_the_window_the_model_has_now() {
    let dir = tempfile::TempDir::new().unwrap();
    let says = [
        Says::Words("One."),
        Says::Words("Two."),
        Says::Look,
        Says::Shrinks(12_288),
        Says::Words("Three."),
    ];
    let (ollama, url) = Ollama::start(16_384, says);
    let run = Run::start(dir.path(), &url);
    run.send("What is in the project?").unwrap();
    run.ended();
    assert_eq!(run.window_known(), 16_384);
    ollama.set(|s| (s.window, s.loaded) = (14_336, false));
    run.send("And now?").unwrap();
    assert_eq!(run.ended().last().unwrap()["text"], "Two.");
    assert_eq!(run.window_known(), 14_336);

    run.send("Look again.").unwrap();
    let messages = run.ended();
    assert_eq!(
        ends(&messages[4..]),
        [
            ("done", None),
            ("done", None),
            ("retried", Some("model_too_long")),
            ("done", None)
        ]
    );
    assert_eq!(run.window_known(), 12_288, "the next turn goes by it");
    let given: Vec<u64> = ollama.chats().iter().map(reply_tokens).collect();
    assert!(given[1] < given[0] && given[4] < given[3], "{given:?}");
}

/// NF-05, F-309: a load may take minutes, and so may the wait for a server
/// that is busy.
#[test]
fn stop_ends_the_turn_while_the_model_loads_and_while_the_app_waits() {
    let dir = tempfile::TempDir::new().unwrap();
    let busy = Says::Error("503 Service Unavailable", "server busy, please try again");
    let (ollama, url) = Ollama::start(32_768, [busy]);
    ollama.set(|s| s.hangs = true);
    let run = Run::start(dir.path(), &url);
    let started = Instant::now();
    run.send("What is in the project?").unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "it shows at once"
    );
    while ollama.asked("/api/generate") == 0 {
        assert!(started.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(5));
    }
    let stop = Instant::now();
    run.invoke("chat_stop", json!({})).unwrap();
    let messages = run.ended();
    assert!(
        stop.elapsed() < Duration::from_secs(2),
        "{:?}",
        stop.elapsed()
    );
    assert_eq!(ends(&messages), [("done", None), ("stopped", None)]);
    assert!(ollama.chats().is_empty());

    ollama.set(|s| (s.hangs, s.loaded) = (false, true));
    run.send("Again.").unwrap();
    let waiting = run.messages_when(|chat| {
        let messages = chat["messages"].as_array().unwrap();
        messages.iter().any(|m| m["state"] == "retried")
    });
    assert_eq!(waiting[3]["retry"]["wait_s"], 10);
    let stop = Instant::now();
    run.invoke("chat_stop", json!({})).unwrap();
    let messages = run.ended();
    assert!(
        stop.elapsed() < Duration::from_secs(2),
        "{:?}",
        stop.elapsed()
    );
    let last = &messages[messages.len() - 2..];
    assert_eq!(last[0]["state"], "retried");
    assert_eq!(last[1]["state"], "stopped");
    assert_eq!(ollama.chats().len(), 1);
}

#[test]
fn a_model_that_does_not_load_says_why() {
    let dir = tempfile::TempDir::new().unwrap();
    let (ollama, url) = Ollama::start(32_768, []);
    let why = "model requires more system memory (6.1 GiB) than is available (3.2 GiB)";
    ollama.set(|s| s.broken = Some(why));
    let run = Run::start(dir.path(), &url);
    run.send("What is in the project?").unwrap();
    let messages = run.ended();
    assert_eq!(
        ends(&messages),
        [("done", None), ("failed", Some("model_refused"))]
    );
    let detail = messages[1]["error"]["detail"].as_str().unwrap();
    assert!(detail.contains("more system memory"), "{detail}");
    assert!(ollama.chats().is_empty());
}

//! F-312: the score of a model in the app is the one that the command line
//! gives for the same model and tasks. A server on this computer stands in
//! for the model: it plays the reference solutions, but gives up on one task
//! and names a wrong part in another.
//!
//! The test needs the worker's Python in `ACW_PYTHON` (an absolute path).
//! `python tools/run_tests.py workflow` finds or stages one and runs it.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};

use acw_app::benchmark::{Asked, Heard, Installed, RunView, TaskSet};
use acw_app::clock;
use acw_app::models::choose;
use acw_app::settings::{AppSettings, ModelSettings};
use acw_app::workbench::Workbench;
use acw_eval::harness::Window;
use acw_eval::models::{MemoryKeys, ModelSpec, Playing};
use acw_eval::report::TaskResult;
use acw_eval::runner;
use acw_eval::setup::Setup;
use acw_eval::task::Suite;
use acw_gateway::{ChatRequest, Message, Part, Provider, Role};
use acw_net::{Keychain, Net};
use serde_json::{Value, json};
use tempfile::TempDir;

const MODEL: &str = "a-model";

/// The task it gives up on, and the one with a call for a part that is not there.
const GIVES_UP: &str = "insert-block";
const MISTAKES: &str = "plate-two-holes";

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn python() -> PathBuf {
    std::env::var_os("ACW_PYTHON")
        .expect("set ACW_PYTHON to the worker's Python")
        .into()
}

/// A model with an address: it knows a task by the user's first message.
struct Served {
    suite: Suite,
    /// The solution it plays for each task that it was asked.
    playing: Mutex<BTreeMap<String, Playing>>,
}

impl Served {
    fn start() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let served = Arc::new(Self {
            suite: Suite::load(&repository().join("eval")).unwrap(),
            playing: Mutex::default(),
        });
        std::thread::spawn(move || {
            for socket in listener.incoming() {
                let served = Arc::clone(&served);
                std::thread::spawn(move || served.answer(socket.unwrap()));
            }
        });
        format!("http://{address}/v1")
    }

    fn answer(&self, mut socket: TcpStream) {
        let Some((path, body)) = read_request(&mut socket) else {
            return;
        };
        let (status, kind, answer) = if path == "/v1/chat/completions" {
            ("200 OK", "text/event-stream", self.reply(&body))
        } else {
            ("404 Not Found", "application/json", "{}".to_owned())
        };
        let head = format!(
            "HTTP/1.1 {status}\r\ncontent-type: {kind}\r\n\
             content-length: {}\r\nconnection: close\r\n\r\n",
            answer.len()
        );
        let _ = socket.write_all((head + &answer).as_bytes());
    }

    fn reply(&self, request: &Value) -> String {
        let messages = request["messages"].as_array().unwrap();
        let of = |role: &str| {
            let of = messages.iter().filter(move |m| m["role"] == role);
            of.map(|m| texts(&m["content"])).collect::<Vec<_>>()
        };
        let first = of("user").remove(0);
        let asked = |say: &str| first.iter().any(|text| text.contains(say));
        let task = self.suite.tasks.iter().find(|t| asked(&t.rounds[0].say));
        let task = task.unwrap();
        let mut playing = self.playing.lock().unwrap();
        if of("assistant").is_empty() {
            let mut replies = self.suite.reference(&task.id).unwrap().replies;
            if task.id == GIVES_UP {
                replies.truncate(1);
                replies[0].calls.clear();
                replies[0].text = "I cannot do that.".into();
            }
            if task.id == MISTAKES {
                let built = replies.iter_mut().rev().find(|r| r.calls.len() > 1);
                built.unwrap().calls[0].input["part"] = "another-part".into();
            }
            playing.insert(task.id.clone(), Playing::new(&replies));
        }
        let last = texts(&messages.last().unwrap()["content"]);
        let said = Message {
            role: Role::User,
            parts: last.into_iter().map(Part::Text).collect(),
        };
        let request = ChatRequest {
            system: String::new(),
            messages: vec![said],
            max_tokens: 1,
            tools: Vec::new(),
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let reply = runtime.block_on(playing[&task.id].chat(&request, &mut |_| {}));
        // Out of replies: it has nothing more to say.
        let content = reply.map_or_else(
            |_| vec![Part::Text("I cannot do that.".into())],
            |reply| reply.content,
        );
        let mut calls = Vec::new();
        let mut words = String::new();
        for part in content {
            match part {
                Part::Text(said) => words.push_str(&said),
                Part::ToolCall(call) => calls.push(json!({
                    "index": calls.len(), "id": format!("call_{}", calls.len()),
                    "type": "function",
                    "function": { "name": call.name, "arguments": call.input.to_string() },
                })),
                _ => {}
            }
        }
        let end = if calls.is_empty() {
            "stop"
        } else {
            "tool_calls"
        };
        let mut delta = json!({ "content": words });
        if !calls.is_empty() {
            delta["tool_calls"] = calls.into();
        }
        let said = json!({ "choices": [{ "index": 0, "delta": delta, "finish_reason": null }] });
        let last = json!({
            "choices": [{ "index": 0, "delta": {}, "finish_reason": end }],
            "usage": { "prompt_tokens": 1_000, "completion_tokens": 10, "total_tokens": 1_010 },
        });
        format!("data: {said}\n\ndata: {last}\n\ndata: [DONE]\n\n")
    }
}

/// The texts of a message, which come as one or in parts.
fn texts(content: &Value) -> Vec<String> {
    let text = |of: &Value| of.as_str().map(str::to_owned);
    match content {
        Value::Array(parts) => parts.iter().filter_map(|p| text(&p["text"])).collect(),
        one => text(one).into_iter().collect(),
    }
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

/// The five tasks by the command line: `acw-eval run --short`.
fn by_the_command_line(url: &str) -> Vec<TaskResult> {
    let out = TempDir::new().unwrap();
    let setup = Setup {
        python: python(),
        out: out.path().to_path_buf(),
        model: ModelSpec::parse(&format!("openai-compatible:{MODEL}@{url}")).unwrap(),
        window: Window::Detected,
        pictures: true,
        anthropic_key: None,
        openai_key: None,
    };
    let mut harness = setup.start().unwrap();
    let suite = Suite::load(&repository().join("eval")).unwrap();
    let ran = runner::run(&mut harness, &suite, suite.short().unwrap(), None, |_| {});
    harness.shutdown();
    assert_eq!(ran.stopped, None);
    ran.results
}

/// The same by "Test this model" in the app.
fn in_the_app(url: &str) -> RunView {
    let dir = TempDir::new().unwrap();
    let mut wb = Workbench::new();
    let models = choose(
        &ModelSettings::default(),
        "openai_compatible",
        MODEL,
        Some(url),
    );
    wb.set_net(
        Some(Arc::new(Net::new(false, clock::now).unwrap())),
        Some(dir.path().join("config")),
        AppSettings {
            models: models.unwrap(),
            ..AppSettings::default()
        },
        None,
    );
    wb.start_models(Keychain::with_store(Arc::new(MemoryKeys::default())));
    wb.set_benchmark_tasks(Installed::read(&repository()));
    let asked = Asked {
        provider: "openai_compatible".into(),
        model: MODEL.into(),
        set: TaskSet::Short,
        about_usd: 0.0,
        stop_at_usd: None,
    };
    let order = wb.benchmark_begin(&asked, &clock::now()).unwrap();
    let id = order.id;
    let (tell, hears) = mpsc::channel::<Heard>();
    let cache = dir.path().join("cache");
    let test = std::thread::spawn(move || {
        order.play(python(), &cache, move |heard| tell.send(heard).unwrap());
    });
    for heard in hears {
        wb.benchmark_heard(id, heard, &clock::now());
    }
    test.join().unwrap();
    wb.publish();
    let slice = wb.snapshot().slices.benchmark;
    // Without a library, it stays until the app ends.
    assert_eq!(slice.error.unwrap().code, "library");
    assert_eq!(slice.running, None);
    slice.runs.into_iter().next().unwrap()
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_app_gives_a_model_the_score_of_the_command_line() {
    let url = Served::start();
    let there = url.clone();
    let command_line = std::thread::spawn(move || by_the_command_line(&there));
    // Two servers, since each plays a task once at a time.
    let app = in_the_app(&Served::start());
    let command_line = command_line.join().unwrap();

    let passed = |id: &str| id != GIVES_UP && id != MISTAKES;
    let score = |ids: &mut dyn Iterator<Item = (String, bool)>| ids.collect::<Vec<_>>();
    let by_line = score(&mut command_line.iter().map(|t| (t.id.clone(), t.passed)));
    let lines = app.gave.tasks.iter();
    let by_app = score(&mut lines.map(|t| (t.id.clone(), t.why.is_none())));
    assert_eq!(by_app, by_line, "{:#?}", app.gave);
    assert_eq!(by_app.len(), 5);
    for ((id, right), task) in by_app.iter().zip(&command_line) {
        assert_eq!(*right, passed(id), "{id}: {task:#?}");
    }
    assert_eq!((app.passed, app.gave.of, app.gave.stopped), (3, 5, None));

    let sum = |of: fn(&TaskResult) -> u64| command_line.iter().map(of).sum::<u64>();
    let usage = &app.gave.usage;
    assert_eq!(usage.requests, sum(|t| t.usage.requests));
    assert_eq!(usage.tool_calls, sum(|t| t.usage.tool_calls));
    assert_eq!(usage.failed_calls, sum(|t| t.usage.failed_calls));
    assert_eq!(usage.input_tokens, sum(|t| t.usage.input_tokens));
    assert_eq!(usage.output_tokens, sum(|t| t.usage.output_tokens));
    assert!(usage.failed_calls > 0, "the call for another part");
    assert_eq!(app.gave.spent_usd, 0.0);
}

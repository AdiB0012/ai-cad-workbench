//! F-312: "Test this model" through Tauri IPC on Tauri's mock runtime. A
//! server on this computer stands in for the model, with a price of its own
//! where the test is about money. No worker: the tasks it answers end before
//! any geometry.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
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

const MODEL: &str = "a-model";

/// A server that says "I cannot do that." to `answers` chat requests and
/// then leaves each one open.
#[derive(Clone, Default)]
struct Server {
    asked: Arc<AtomicUsize>,
    open: Arc<Mutex<Vec<TcpStream>>>,
}

impl Server {
    fn start(answers: usize) -> (Self, String) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = Self::default();
        let serving = server.clone();
        std::thread::spawn(move || {
            for socket in listener.incoming() {
                let serving = serving.clone();
                std::thread::spawn(move || serving.answer(socket.unwrap(), answers));
            }
        });
        (server, format!("http://127.0.0.1:{port}/v1"))
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }

    fn answer(&self, mut socket: TcpStream, answers: usize) {
        let Some(path) = read_request(&mut socket) else {
            return;
        };
        if path != "/v1/chat/completions" {
            let _ = socket.write_all(
                b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
            );
            return;
        }
        if self.asked.fetch_add(1, Ordering::SeqCst) >= answers {
            self.open.lock().unwrap().push(socket);
            return;
        }
        let said = json!({ "choices": [{ "index": 0, "finish_reason": Value::Null,
            "delta": { "content": "I cannot do that." } }] });
        let end = json!({ "choices": [{ "index": 0, "finish_reason": "stop", "delta": {} }],
            "usage": { "prompt_tokens": 1_000_000, "completion_tokens": 0,
                       "total_tokens": 1_000_000 } });
        let body = format!("data: {said}\n\ndata: {end}\n\ndata: [DONE]\n\n");
        let head = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\
             content-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        );
        let _ = socket.write_all((head + &body).as_bytes());
    }
}

/// Reads one request from `socket` and gives its path.
fn read_request(socket: &mut TcpStream) -> Option<String> {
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
            return head.split(' ').nth(1).map(str::to_owned);
        }
    }
}

struct Run {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    dir: PathBuf,
}

impl Run {
    /// The app with a project in `dir`, the evaluation tasks of this
    /// repository, and the model of the server at `url` picked.
    fn start(dir: &Path, url: &str) -> Self {
        let shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
        let app = acw_app::builder(mock_builder(), shell)
            .build(mock_context(noop_assets()))
            .unwrap();
        let bench = app.state::<Bench>();
        bench.start_net(app.handle(), Some(dir.join("config")));
        bench.start_models(Keychain::with_store(Arc::new(MemoryStore::default())));
        bench.start_library(app.handle(), Some(dir.join("data")));
        bench.start_benchmark(
            app.handle(),
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
            // The worker starts at its first call, and no task here gets
            // that far.
            std::env::current_exe().unwrap(),
            dir.join("cache"),
        );
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let run = Self {
            app,
            window,
            dir: dir.into(),
        };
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
        run.benchmark_when(|slice| slice["offers"][2]["sets"][0].is_object());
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

    fn slices(&self) -> Value {
        self.invoke("project_snapshot", json!({})).unwrap()["slices"].take()
    }

    /// The slice once `done` holds for it.
    fn benchmark_when(&self, done: impl Fn(&Value) -> bool) -> Value {
        let started = Instant::now();
        loop {
            let slice = self.slices()["benchmark"].take();
            if done(&slice) {
                return slice;
            }
            assert!(started.elapsed() < Duration::from_secs(30), "{slice}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// What the window shows of the five tasks for the model.
    fn offer(&self) -> Value {
        let mut slice = self.slices()["benchmark"].take();
        let offer = slice["offers"][2].take();
        assert_eq!(offer["provider"], "openai_compatible");
        assert_eq!(offer["sets"][0]["set"], "short");
        offer
    }

    /// The click on Start for the five tasks, at the cost that `offer` names.
    fn click(&self, offer: &Value) -> Result<Value, Value> {
        let set = &offer["sets"][0];
        self.invoke(
            "benchmark_start",
            json!({
                "provider": offer["provider"], "model": offer["model"], "set": set["set"],
                "about_usd": set["about_usd"], "stop_at_usd": set["stop_at_usd"],
            }),
        )
    }

    /// The folders of the tests in the app's cache.
    fn work_folders(&self) -> usize {
        std::fs::read_dir(self.dir.join("cache/model-test")).map_or(0, |entries| entries.count())
    }
}

/// Every file in `folder` with its size, but the app's lock.
fn files(folder: &Path) -> Vec<(PathBuf, u64)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            found.extend(files(&entry.path()));
        } else {
            found.push((entry.path(), entry.metadata().unwrap().len()));
        }
    }
    found.sort();
    found
}

#[test]
fn a_stopped_test_keeps_the_tasks_that_ended_and_leaves_the_project_alone() {
    let dir = tempfile::TempDir::new().unwrap();
    let (server, url) = Server::start(2);
    let run = Run::start(dir.path(), &url);
    let offer = run.offer();
    assert_eq!(offer["blocked"], Value::Null);
    assert_eq!(
        (
            &offer["sets"][0]["about_usd"],
            &offer["sets"][0]["stop_at_usd"]
        ),
        (&json!(0.0), &Value::Null),
        "a model on this computer costs nothing"
    );
    let project = run.slices()["project"].take();
    let before = files(&dir.path().join("gearbox"));

    run.click(&offer).unwrap();
    let refused = run.click(&offer).unwrap_err();
    assert_eq!(refused["code"], "benchmark_running");
    // The third task waits for the server, which does not answer.
    let slice = run.benchmark_when(|slice| slice["running"]["done"] == 2 && server.asked() == 3);
    let running = &slice["running"];
    assert_eq!(
        (&running["model"], &running["of"], &running["passed"]),
        (&json!(MODEL), &json!(5), &json!(0))
    );
    let stopped = Instant::now();
    run.invoke("benchmark_stop", json!({})).unwrap();
    let slice = run.benchmark_when(|slice| slice["running"].is_null());
    assert!(stopped.elapsed() < Duration::from_secs(5), "a stop waits");
    let kept = &slice["runs"][0];
    assert_eq!(slice["runs"].as_array().unwrap().len(), 1);
    assert_eq!(
        (&kept["stopped"], &kept["of"], &kept["passed"], &kept["set"]),
        (&json!("user"), &json!(5), &json!(0), &json!("short"))
    );
    assert_eq!(kept["tasks"].as_array().unwrap().len(), 2);
    assert_eq!(server.asked(), 3);

    // Nothing of the user's: the project, its conversation and its files.
    let slices = run.slices();
    assert_eq!(slices["project"], project);
    assert_eq!(slices["chat"]["messages"], json!([]));
    assert_eq!(files(&dir.path().join("gearbox")), before);
    assert_eq!(slices["recent"]["items"].as_array().unwrap().len(), 1);
    // Its own folder is gone, and its replies are in the ledger.
    assert_eq!(run.work_folders(), 0);
    let month = &slices["costs"]["providers"][2]["month"];
    assert_eq!(month["tokens"], 2_000_000);
    assert_eq!(slices["costs"]["project"]["tokens"], 0);
    // Every request is in the connection log, as the assistant's are.
    let log = slices["privacy"]["connections"].as_array().unwrap();
    let chats = |c: &&Value| c.to_string().contains("127.0.0.1");
    assert!(log.iter().filter(chats).count() >= 3, "{log:?}");

    // The library gives it to the app that starts next.
    let id = kept["id"].clone();
    drop(run);
    let run = Run::start(&dir.path().join("again"), &url);
    let bench = run.app.state::<Bench>();
    bench.start_library(run.app.handle(), Some(dir.path().join("data")));
    let slice = run.benchmark_when(|slice| slice["runs"][0].is_object());
    assert_eq!(slice["runs"][0]["id"], id);
    run.invoke("benchmark_remove", json!({ "id": id })).unwrap();
    assert_eq!(run.slices()["benchmark"]["runs"], json!([]));
}

/// F-312: a paid model never runs without the click that names the cost, and
/// F-305: it stops at that cost.
#[test]
fn a_paid_model_runs_only_at_the_cost_the_click_named() {
    let dir = tempfile::TempDir::new().unwrap();
    let (server, url) = Server::start(usize::MAX);
    let run = Run::start(dir.path(), &url);
    let free = run.offer();
    let price = json!({ "input_usd_per_mtok": 1.0, "output_usd_per_mtok": 1.0 });
    run.invoke(
        "price_set",
        json!({ "provider": "openai_compatible", "model": MODEL, "price": price }),
    )
    .unwrap();
    // The window still showed a model that costs nothing.
    let refused = run.click(&free).unwrap_err();
    assert_eq!(refused["code"], "benchmark_changed");
    assert_eq!(run.slices()["benchmark"]["running"], Value::Null);
    assert_eq!(server.asked(), 0);

    let offer = run.offer();
    let about = offer["sets"][0]["about_usd"].as_f64().unwrap();
    let most = offer["sets"][0]["stop_at_usd"].as_f64().unwrap();
    assert!(about > 0.5 && most == 2.0 * about, "{offer}");
    // Each reply costs a dollar, so the budget of the month ends it at the
    // second one, before the third task.
    run.invoke(
        "budget_set",
        json!({ "provider": "openai_compatible", "usd": 1.5 }),
    )
    .unwrap();
    run.click(&run.offer()).unwrap();
    let slice = run.benchmark_when(|slice| slice["running"].is_null());
    let kept = &slice["runs"][0];
    assert_eq!(kept["spent_usd"], json!(2.0));
    assert_eq!(kept["stopped"], "budget");
    assert_eq!(server.asked(), 2);
    assert_eq!(
        slice["offers"][2]["blocked"]["code"], "budget_reached",
        "the month's budget holds the next one"
    );
    let refused = run.click(&run.offer()).unwrap_err();
    assert_eq!(refused["code"], "budget_reached");
    assert_eq!(server.asked(), 2);
}

/// NF-17: local-only mode holds a test as it holds the assistant.
#[test]
fn local_only_mode_starts_no_test_of_a_model_elsewhere() {
    let dir = tempfile::TempDir::new().unwrap();
    let (_, url) = Server::start(0);
    let run = Run::start(dir.path(), &url);
    let elsewhere = json!({ "provider": "openai_compatible", "model": MODEL,
        "base_url": "https://models.example.org/v1" });
    run.invoke("model_set", elsewhere).unwrap();
    assert_eq!(run.offer()["blocked"]["code"], "benchmark_no_price");
    run.invoke("privacy_set_local_only", json!({ "on": true }))
        .unwrap();
    assert_eq!(run.offer()["blocked"]["code"], "local_only");
    let mut offer = run.offer();
    offer["sets"][0]["about_usd"] = json!(0.0);
    assert_eq!(run.click(&offer).unwrap_err()["code"], "local_only");
}

//! A stop in the middle of an AI turn's tool call, with the real geometry
//! worker (F-309, F-209, NF-05; ACW-49, "Done when"). The call is cancelled
//! in the worker, the model stays as it was before the turn, what the build
//! had made waits for the user, who rejects it here, the worker
//! comes back for the next edit, and the next message carries a result for
//! every call the model made.
//!
//! The worker runs behind a small wrapper that makes one rebuild slow: the
//! one whose feature list holds `slow_boss`. It writes a marker file when
//! that rebuild starts and then waits two minutes, so the stop lands while
//! the call runs, every time. The test needs the worker's Python in
//! `ACW_PYTHON` (tests/rebuild.rs says how to get it), as an absolute path:
//! cargo runs the test in the crate's folder. So it is ignored in the
//! normal run. From the repository's folder:
//!
//! ```text
//! ACW_PYTHON=$PWD/target/python-runtime/python/bin/python3 \
//!     cargo test -p acw-app --test stop -- --ignored --nocapture
//! ```

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]
// The test prints what it measured to its own output; the app's lines
// pass the redaction filter (NF-13, crates/acw-app/clippy.toml).
#![allow(clippy::disallowed_macros)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use acw_app::commands::Bench;
use acw_app::geometry::worker_spec;
use acw_app::startup::StartClock;
use acw_app::{Options, Shell};
use acw_gateway::testing::{Script, Scripted};
use acw_gateway::{ChatRequest, Part};
use acw_store::layout;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Listener, Manager, WebviewWindow, WebviewWindowBuilder};

/// How long the slow rebuild waits. A stop that did not reach the worker
/// would keep the turn this long.
const SLOW_S: u64 = 120;

/// How long the test waits for the slow rebuild to start: the kernel may
/// still be loading.
const START_WAIT: Duration = Duration::from_secs(180);

struct Session {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    chats: mpsc::Receiver<Value>,
    folder: PathBuf,
}

/// The worker's program: the real worker, with its rebuild of a feature
/// list that holds `slow_boss` made slow. `marker` is written when such a
/// rebuild starts.
fn slow_worker(marker: &Path) -> String {
    let marker = serde_json::to_string(marker.to_str().unwrap()).unwrap();
    format!(
        r#"
import pathlib, sys, time
import acw_geometry.server as server

_rebuild = server.rebuild

def rebuild(id_, params, kernel):
    features = params.get("features") if isinstance(params, dict) else None
    if isinstance(features, list) and any(
        isinstance(f, dict) and f.get("id") == "slow_boss" for f in features
    ):
        pathlib.Path({marker}).write_text("started")
        time.sleep({SLOW_S})
    return _rebuild(id_, params, kernel)

server.rebuild = rebuild
sys.exit(server.main())
"#
    )
}

/// The app with `model` and the slowed worker, and a new project in `dir`.
fn start(dir: &Path, model: Arc<Scripted>, marker: &Path) -> Session {
    let python = std::env::var_os("ACW_PYTHON").expect("set ACW_PYTHON to the worker's Python");
    let mut shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
    shell.provider = Some(model as Arc<dyn acw_gateway::Provider>);
    let app = acw_app::builder(mock_builder(), shell)
        .build(mock_context(noop_assets()))
        .unwrap();
    let (tx, chats) = mpsc::channel();
    app.listen("state:patch", move |event| {
        let patch: Value = serde_json::from_str(event.payload()).unwrap();
        if !patch["set"]["chat"].is_null() {
            let _ = tx.send(patch["set"]["chat"].clone());
        }
    });
    let mut spec = worker_spec(PathBuf::from(python), None);
    spec.args = vec!["-I".into(), "-c".into(), slow_worker(marker)];
    // The first rebuild waits for the kernel to load, and the slow one must
    // outlast the stop, not its time limit.
    spec.call_limit = Duration::from_secs(SLOW_S + 60);
    // The app's own wiring (geometry::start): the turn's halt is connected
    // to this worker's supervisor, and each call watches it too.
    let bench = app.state::<Bench>();
    let (_, make) = acw_app::geometry::session(spec, 1, bench.worker_halt());
    bench.set_geometry(make);
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let folder = dir.join("plate");
    let session = Session {
        _app: app,
        window,
        chats,
        folder,
    };
    session
        .invoke(
            "project_create",
            json!({ "folder": session.folder.to_str().unwrap() }),
        )
        .unwrap();
    session
}

impl Session {
    /// Calls `cmd` with `args` as the UI sends them (ui/src/lib/core/types.ts).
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

    fn snapshot(&self) -> Value {
        self.invoke("project_snapshot", json!({})).unwrap()
    }

    /// A hand edit through the real worker, based on the model the window
    /// shows; answers the tool's result.
    fn edit(&self, tool: &str, input: Value) -> Value {
        let based_on = self.snapshot()["slices"]["project"]["revision"].clone();
        let edited = self
            .invoke(
                "edit_call",
                json!({ "tool": tool, "input": input, "label": tool, "based_on": based_on }),
            )
            .unwrap();
        assert_eq!(edited["result"]["ok"], true, "{tool}: {edited}");
        edited["result"].clone()
    }

    /// Runs `cmd`, which starts a turn, and answers the chat slice once the
    /// turn has ended or waits for the user.
    fn turn(&self, cmd: &str, args: Value) -> Value {
        while self.chats.try_recv().is_ok() {}
        self.invoke(cmd, args).unwrap();
        let mut began = false;
        loop {
            let chat = self.chats.recv_timeout(START_WAIT).unwrap();
            began |= !chat["turn"].is_null();
            if began && chat["turn"].is_null() {
                return chat;
            }
        }
    }

    /// Every file under the project's `parts/` folder, with its content.
    fn part_files(&self) -> BTreeMap<String, String> {
        let dir = self.folder.join(layout::PARTS);
        std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| {
                let path = entry.unwrap().path();
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                (name, std::fs::read_to_string(&path).unwrap())
            })
            .collect()
    }
}

fn line(id: &str, from: [f64; 2], to: [f64; 2]) -> Value {
    json!({ "id": id, "line": { "from_mm": from, "to_mm": to } })
}

/// The ids of each part's features, as the window shows them.
fn features(snapshot: &Value) -> Vec<(String, Vec<String>)> {
    snapshot["slices"]["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|part| {
            let ids = part["features"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| f["id"].as_str().unwrap().to_string())
                .collect();
            (part["id"].as_str().unwrap().to_string(), ids)
        })
        .collect()
}

/// Every tool call of `request` has its result in the message after it,
/// so the provider takes the conversation (the Anthropic API refuses a
/// call without one).
fn every_call_answered(request: &ChatRequest) {
    for (n, message) in request.messages.iter().enumerate() {
        for part in &message.parts {
            let Part::ToolCall(call) = part else { continue };
            let next = request
                .messages
                .get(n + 1)
                .unwrap_or_else(|| panic!("no message answers {}", call.id));
            let answered = next
                .parts
                .iter()
                .any(|p| matches!(p, Part::ToolResult(r) if r.call_id == call.id));
            assert!(answered, "the call {} has no result", call.id);
        }
    }
}

/// ACW-49, "Done when": a stop mid-tool-call leaves the model as it was
/// and the UI responsive (F-309, NF-05).
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_stop_mid_tool_call_cancels_it_in_the_worker_and_keeps_the_model_as_it_was() {
    let scratch = tempfile::tempdir().unwrap();
    let marker = scratch.path().join("slow-rebuild-started");
    let plan = json!({
        "summary": "A boss on the plate",
        "steps": ["A round boss on top of the plate"],
        "assertions": [{ "id": "tall", "kind": "size", "part": "plate", "axis": "Z",
                         "min_mm": 9.9, "max_mm": 10.1 }]
    });
    let boss_sketch = json!({
        "part": "plate", "id": "boss_circle", "intent": "Where the boss stands",
        "on": { "face": "base.end" },
        "entities": [{ "id": "c", "circle": { "centre_mm": [15, 10], "d_mm": 8 } }]
    });
    let boss = |id: &str| {
        json!({ "part": "plate", "id": id, "intent": "The boss", "profile": "boss_circle",
                "distance_mm": 6, "operation": "add" })
    };
    let model = Arc::new(Scripted::new(
        "scripted model",
        [
            Script::reply(&["Here is the plan."]).calling("submit_plan", plan),
            // The second call is slow in the worker; the third must not run.
            Script::reply(&["Adding the boss."])
                .calling("add_sketch", boss_sketch.clone())
                .calling("add_extrude", boss("slow_boss"))
                .calling("add_extrude", boss("rim")),
        ],
    ));
    let s = start(scratch.path(), Arc::clone(&model), &marker);

    // The plate, built by hand through the worker, is the model before the
    // turn.
    s.edit("create_part", json!({ "part": "plate" }));
    s.edit(
        "add_sketch",
        json!({ "part": "plate", "id": "outline", "intent": "The outline", "on": { "plane": "XY" },
                "entities": [
                    line("e_front", [0.0, 0.0], [30.0, 0.0]),
                    line("e_right", [30.0, 0.0], [30.0, 20.0]),
                    line("e_back", [30.0, 20.0], [0.0, 20.0]),
                    line("e_left", [0.0, 20.0], [0.0, 0.0]),
                ] }),
    );
    let plate = s.edit(
        "add_extrude",
        json!({ "part": "plate", "id": "base", "intent": "The plate", "profile": "outline",
                "distance_mm": 4, "operation": "new" }),
    );
    let plate_mm3 = plate["measure"]["volume_mm3"].as_f64().unwrap();
    assert!((plate_mm3 - 2400.0).abs() < 1e-3, "{plate}");
    let before = s.snapshot();
    let files_before = s.part_files();
    assert_eq!(
        features(&before),
        [("plate".to_string(), vec!["outline".into(), "base".into()])]
    );

    let planned = s.turn("chat_send", json!({ "text": "Put a boss on the plate." }));
    assert_eq!(planned["waiting"], "approval", "{planned}");
    let reply = planned["plans"][0]["reply"].clone();
    while s.chats.try_recv().is_ok() {}
    s.invoke("chat_approve", json!({ "plan": reply, "edited": null }))
        .unwrap();

    // The build's second call is in the worker now.
    let waited = Instant::now();
    while !marker.exists() {
        assert!(
            waited.elapsed() < START_WAIT,
            "the slow rebuild did not start"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let stop = Instant::now();
    s.invoke("chat_stop", json!({})).unwrap();
    let took = stop.elapsed();
    println!(
        "F-309: the stop answered after {:.0} ms, with the call in the worker",
        took.as_secs_f64() * 1000.0
    );
    // The call waits SLOW_S seconds: a stop that waited for it would take
    // that long. Killing the worker and ending the turn take a few
    // milliseconds; the bound leaves room for a slow test machine.
    assert!(took < Duration::from_secs(5), "{took:?}");

    let stopped = loop {
        let chat = s.chats.recv_timeout(Duration::from_secs(5)).unwrap();
        if chat["turn"].is_null() {
            break chat;
        }
    };
    // The sketch was there before the stop, so the build waits with it.
    assert_eq!(stopped["waiting"], "review", "{stopped}");
    assert_eq!(stopped["plans"][0]["state"], "review", "{stopped}");
    assert_eq!(stopped["plans"][0]["pause"], "stopped", "{stopped}");
    let built = stopped["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(built["state"], "stopped", "{built}");
    assert_eq!(built["text"], "Adding the boss.");
    let calls: Vec<(&str, &str)> = built["calls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["tool"].as_str().unwrap(), c["state"].as_str().unwrap()))
        .collect();
    assert_eq!(
        calls,
        [
            ("add_sketch", "ok"),
            ("add_extrude", "failed"),
            ("add_extrude", "not_run")
        ],
        "{built}"
    );
    assert_eq!(built["calls"][1]["code"], "LIMIT_EXCEEDED", "{built}");
    assert_eq!(model.requests().len(), 2, "no reply after the stop");

    // The model is as it was before the turn: nothing of the build was
    // committed or saved, and no undo step was added. Rejected, nothing of
    // it is left in the preview either.
    assert_eq!(s.part_files(), files_before);
    s.invoke("chat_reject", json!({})).unwrap();
    let after = s.snapshot();
    assert_eq!(features(&after), features(&before));
    assert_eq!(after["slices"]["history"], before["slices"]["history"]);
    assert_eq!(
        after["slices"]["project"]["revision"],
        before["slices"]["project"]["revision"]
    );
    assert!(after["slices"]["preview"].is_null(), "{after}");
    assert_eq!(s.part_files(), files_before);

    // The worker comes back for the next edit, which the stopped turn no
    // longer holds up.
    s.edit("add_sketch", boss_sketch);
    let grown = s.edit("add_extrude", boss("boss"));
    let grown_mm3 = grown["measure"]["volume_mm3"].as_f64().unwrap();
    let boss_mm3 = std::f64::consts::PI * 16.0 * 6.0;
    assert!((grown_mm3 - (plate_mm3 + boss_mm3)).abs() < 1e-3, "{grown}");

    // The next message goes out with a result for every call of the
    // stopped turn, and the model hears which call did not run and why.
    model.push(Script::reply(&["Stopped there; the boss is on now."]));
    let next = s.turn("chat_send", json!({ "text": "I added it myself." }));
    let last = next["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(last["state"], "done", "{next}");
    let requests = model.requests();
    let request = requests.last().unwrap();
    every_call_answered(request);
    let results: Vec<&str> = request
        .messages
        .iter()
        .flat_map(|m| &m.parts)
        .filter_map(|p| match p {
            Part::ToolResult(r) => Some(r.content.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        results
            .iter()
            .any(|r| r.contains("The user stopped the turn before this call ran.")),
        "{results:?}"
    );
}

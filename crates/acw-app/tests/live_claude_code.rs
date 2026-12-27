//! Claude on the user's plan builds a part (F-313, F-310, AD-23): the whole
//! app, with the installed Claude Code calling the app's tools over the
//! app's MCP server, the real geometry worker, the plan card, Verify and
//! Accept. And the other way round (AD-26): the user's own Claude Code
//! connects to the app and designs the part there. The checks need Claude
//! Code on this computer and the worker's Python in `ACW_PYTHON`
//! (tests/rebuild.rs says how to get it), so they are ignored in the normal
//! run:
//!
//! ```text
//! ACW_PYTHON=$PWD/target/python-runtime/python/bin/python3 \
//!     cargo test -p acw-app --test live_claude_code -- --ignored --nocapture
//! ```
//!
//! - `..._on_a_stand_in_for_the_api` needs no account: a stand-in for
//!   Anthropic's Messages API on this computer plays the model from a
//!   script. It shows that the installed Claude Code still works with the
//!   app as the adapter expects, such as after an update.
//! - `..._drives_the_app_...` needs no account either: the same stand-in
//!   plays the model of the user's own Claude Code.
//! - `..._on_the_plan` needs a Claude Code that is signed in, and counts
//!   against the plan's limits. `ACW_LIVE_CLAUDE_CODE_MODEL` picks the
//!   model.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]
// The test prints what it measured to its own output; the app's lines
// pass the redaction filter (NF-13, crates/acw-app/clippy.toml).
#![allow(clippy::disallowed_macros)]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use acw_app::commands::Bench;
use acw_app::geometry::{WorkerGeometry, worker_spec};
use acw_app::startup::StartClock;
use acw_app::{Options, Shell};
use acw_gateway::Provider;
use acw_gateway::claude_code::{self, ClaudeCode};
use acw_net::Net;
use acw_store::layout;
use acw_workers::Supervisor;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Listener, Manager, WebviewWindow, WebviewWindowBuilder};

/// How long one turn may take: a few replies of a model that thinks, and
/// the kernel's first load.
const TURN: Duration = Duration::from_secs(600);

struct Run {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    chats: mpsc::Receiver<Value>,
    /// The guard Claude Code asks before it starts.
    net: Arc<Net>,
    /// The app's folder for Claude Code.
    workdir: PathBuf,
}

/// The app with the installed Claude Code as its model and the real
/// geometry worker, and a new project in `dir`. `env` changes Claude Code's
/// environment, such as for a stand-in of the API.
fn start(dir: &Path, model: &str, env: &[(&str, &str)]) -> Run {
    let program = claude_code::find().expect("Claude Code is not on this computer");
    let net = Arc::new(Net::new(false, || "2026-12-22T00:00:00Z".to_string()).unwrap());
    let workdir = dir.join("claude-code");
    let mut adapter = ClaudeCode::new(Arc::clone(&net), program, workdir.clone(), model);
    for (name, value) in env {
        adapter = adapter.with_env(name, value);
    }
    start_on(dir, Some(Arc::new(adapter)), net, workdir)
}

/// The app with `provider` as its model, if any, the real geometry worker
/// and a new project in `dir`.
fn start_on(
    dir: &Path,
    provider: Option<Arc<dyn Provider>>,
    net: Arc<Net>,
    workdir: PathBuf,
) -> Run {
    let python = std::env::var_os("ACW_PYTHON").expect("set ACW_PYTHON to the worker's Python");
    let mut shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
    shell.provider = provider;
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
    let runtime = tauri::async_runtime::handle().inner().clone();
    let supervisor = {
        let _entered = runtime.enter();
        let mut spec = worker_spec(PathBuf::from(python), None);
        spec.call_limit = Duration::from_secs(180);
        Arc::new(Supervisor::new([spec]))
    };
    let bench = app.state::<Bench>();
    bench.start_net(app.handle(), Some(dir.join("config")));
    bench.set_geometry(Arc::new(move |project: &Path| {
        Box::new(
            WorkerGeometry::new(Arc::clone(&supervisor), runtime.clone())
                .with_meshes(&layout::mesh_dir(project)),
        )
    }));
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let run = Run {
        _app: app,
        window,
        chats,
        net,
        workdir,
    };
    let folder = dir.join("project");
    run.invoke(
        "project_create",
        json!({ "folder": folder.to_str().unwrap() }),
    )
    .unwrap();
    run
}

impl Run {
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

    /// The next chat slice that waits for the user for `what`.
    fn waits_for(&self, what: &str) -> Value {
        let started = Instant::now();
        loop {
            let left = TURN.saturating_sub(started.elapsed());
            let chat = self.chats.recv_timeout(left).unwrap();
            if chat["waiting"] == what {
                return chat;
            }
        }
    }

    /// Runs `cmd` with `args`, which starts a turn, and waits until the
    /// turn has ended or waits for the user: the chat slice then. No Claude
    /// Code waits on after it.
    fn turn(&self, cmd: &str, args: Value) -> Value {
        while self.chats.try_recv().is_ok() {}
        self.invoke(cmd, args).unwrap();
        let started = Instant::now();
        let mut began = false;
        let chat = loop {
            let left = TURN.saturating_sub(started.elapsed());
            let chat = self.chats.recv_timeout(left).unwrap();
            began |= !chat["turn"].is_null();
            if began && chat["turn"].is_null() {
                break chat;
            }
        };
        println!("{cmd}: {:.1} s", started.elapsed().as_secs_f64());
        let left: Vec<_> = std::fs::read_dir(&self.workdir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert!(left.is_empty(), "a run goes with its turn: {left:?}");
        chat
    }

    /// The plan the model submitted: approves it, waits for the build and
    /// its Verify, and accepts the change as one step.
    fn build(&self, planned: &Value) -> Value {
        assert_eq!(planned["waiting"], "approval", "{planned}");
        let plans = planned["plans"].as_array().unwrap();
        let plan = plans.last().unwrap()["reply"].clone();
        let built = self.turn("chat_approve", json!({ "plan": plan, "edited": null }));
        show(&built);
        assert_eq!(built["waiting"], "review", "{built}");
        let snapshot = self.invoke("project_snapshot", json!({})).unwrap();
        assert_eq!(
            snapshot["slices"]["history"]["undo"],
            json!([]),
            "nothing is kept before Accept"
        );
        self.invoke("chat_accept", json!({ "label": "The plate" }))
            .unwrap();
        let snapshot = self.invoke("project_snapshot", json!({})).unwrap();
        assert_eq!(
            snapshot["slices"]["history"]["undo"],
            json!(["The plate"]),
            "the build is one undo step"
        );
        built
    }
}

/// Prints the conversation; fails on a reply that failed.
fn show(chat: &Value) {
    for message in chat["messages"].as_array().unwrap() {
        println!("{}: {}", message["role"], message["text"]);
        assert_ne!(message["state"], "failed", "{message}");
        for call in message["calls"].as_array().unwrap() {
            println!("  {} {} {}", call["tool"], call["input"], call["state"]);
        }
    }
}

/// The states of the verdict's checks, by id.
fn checks(built: &Value) -> Vec<(String, String)> {
    let plans = built["plans"].as_array().unwrap();
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    plans.last().unwrap()["verdict"]["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|check| (text(&check["id"]), text(&check["status"])))
        .collect()
}

#[test]
#[ignore = "live: needs Claude Code signed in with a Claude plan, and ACW_PYTHON"]
fn claude_code_builds_a_part_on_the_plan() {
    let dir = tempfile::TempDir::new().unwrap();
    let model = std::env::var("ACW_LIVE_CLAUDE_CODE_MODEL")
        .unwrap_or_else(|_| claude_code::DEFAULT_MODEL.to_string());
    let run = start(dir.path(), &model, &[]);
    let mut chat = run.turn(
        "chat_send",
        json!({ "text": "Make a flat plate for printing in PLA: 60 mm long, 40 mm wide and 3 mm \
                         thick, with a plain 5 mm hole through its centre. Print it lying flat." }),
    );
    show(&chat);
    // A complete request may go straight to the plan; the model may ask
    // once all the same.
    if chat["waiting"] == "answers" {
        let items = chat["questions"]["items"].as_array().unwrap().len();
        chat = run.turn(
            "chat_answer",
            json!({ "answers": vec![Value::Null; items] }),
        );
        show(&chat);
    }
    let built = run.build(&chat);
    let checks = checks(&built);
    println!("{checks:?}");
    assert!(
        !checks.iter().any(|(_, status)| status == "failed"),
        "{checks:?}"
    );
    assert!(checks.iter().any(|(_, status)| status == "passed"));
}

/// A stand-in for Anthropic's Messages API on this computer: it answers
/// each request that offers tools with the next step of its script, and
/// keeps the requests.
struct Api {
    port: u16,
    requests: Arc<Mutex<Vec<Value>>>,
}

impl Api {
    fn start(script: Vec<Vec<Value>>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&requests);
        let script = Arc::new(script);
        std::thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                let (kept, script) = (Arc::clone(&kept), Arc::clone(&script));
                std::thread::spawn(move || answer(stream, &script, &kept));
            }
        });
        Self { port, requests }
    }
}

/// Answers the one request of `stream`.
fn answer(mut stream: TcpStream, script: &[Vec<Value>], kept: &Mutex<Vec<Value>>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut head = String::new();
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        if line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap();
        }
        head.push_str(&line);
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    if !head.starts_with("POST /v1/messages") || head.contains("count_tokens") {
        let _ = stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    }
    let request: Value = serde_json::from_slice(&body).unwrap();
    let offers = request["tools"]
        .as_array()
        .is_some_and(|tools| !tools.is_empty());
    let (number, step) = if offers {
        let mut kept = kept.lock().unwrap();
        kept.push(request);
        let step = script.get(kept.len() - 1).cloned().unwrap_or_default();
        (kept.len(), step)
    } else {
        // A session of Claude Code's own asks for small things beside its
        // work, such as a title.
        (0, vec![says("A title")])
    };
    let calls = step.iter().any(|block| block["type"] == "tool_use");
    let mut events = vec![json!({ "type": "message_start", "message": {
        "id": format!("msg_{number}"), "type": "message", "role": "assistant", "model": "stand-in", "content": [],
        "stop_reason": null, "stop_sequence": null,
        "usage": { "input_tokens": 100, "output_tokens": 1 },
    } })];
    for (index, block) in step.iter().enumerate() {
        let (start, delta) = if block["type"] == "tool_use" {
            let start = json!({ "type": "tool_use", "id": block["id"], "name": block["name"], "input": {} });
            let input = block["input"].to_string();
            (
                start,
                json!({ "type": "input_json_delta", "partial_json": input }),
            )
        } else {
            let start = json!({ "type": "text", "text": "" });
            (
                start,
                json!({ "type": "text_delta", "text": block["text"] }),
            )
        };
        events
            .push(json!({ "type": "content_block_start", "index": index, "content_block": start }));
        events.push(json!({ "type": "content_block_delta", "index": index, "delta": delta }));
        events.push(json!({ "type": "content_block_stop", "index": index }));
    }
    let stop = if calls { "tool_use" } else { "end_turn" };
    events.push(json!({ "type": "message_delta", "delta": { "stop_reason": stop, "stop_sequence": null }, "usage": { "output_tokens": 20 } }));
    events.push(json!({ "type": "message_stop" }));
    let mut answer = String::from(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
    );
    for event in events {
        answer.push_str(&format!(
            "event: {}\ndata: {event}\n\n",
            event["type"].as_str().unwrap()
        ));
    }
    let _ = stream.write_all(answer.as_bytes());
}

fn says(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

fn calls(id: &str, tool: &str, input: Value) -> Value {
    json!({ "type": "tool_use", "id": id, "name": format!("mcp__acw__{tool}"), "input": input })
}

/// The tools of `list` by name, each with what the model reads of it.
fn by_name(list: impl IntoIterator<Item = Value>) -> BTreeMap<String, (String, Value)> {
    list.into_iter()
        .map(|mut tool| {
            let name = tool["name"].as_str().unwrap().to_string();
            let description = tool["description"].as_str().unwrap().to_string();
            (name, (description, tool["input_schema"].take()))
        })
        .collect()
}

/// Checks that `request` offers the tools the agent offers in `phase`, as
/// Claude Code names them, each whole, and nothing else.
fn offers_the_tools_of(phase: acw_agent::Phase, request: &Value) {
    let got = by_name(request["tools"].as_array().unwrap().iter().cloned());
    let want = by_name(acw_agent::offered(phase).iter().map(|tool| {
        let mut tool = acw_gateway::anthropic::tool_json(tool);
        tool["name"] = json!(format!("mcp__acw__{}", tool["name"].as_str().unwrap()));
        tool
    }));
    assert_eq!(
        got.keys().collect::<Vec<_>>(),
        want.keys().collect::<Vec<_>>(),
        "{phase:?}"
    );
    for (name, (description, schema)) in &want {
        assert_eq!(&got[name].0, description, "{name}");
        assert_eq!(&got[name].1, schema, "{name}");
    }
}

/// A plate with a hole: its plan, and the inputs of the calls that build it.
struct Plate {
    plan: Value,
    outline: Value,
    base: Value,
    circle: Value,
    hole: Value,
}

fn plate() -> Plate {
    let line = |id: &str, a: [f64; 2], b: [f64; 2]| json!({ "id": id, "line": { "from_mm": a, "to_mm": b } });
    let plan = json!({
        "summary": "A plate with a hole",
        "steps": ["Create the part plate", "A 60 x 40 mm plate, 3 mm thick", "A 5 mm hole"],
        "assertions": [
            { "id": "thick", "kind": "size", "part": "plate", "axis": "Z", "min_mm": 2.95, "max_mm": 3.05 },
            { "id": "hole", "kind": "hole", "part": "plate", "feature": "hole", "hole_kind": "plain", "min_mm": 4.9, "max_mm": 5.1 },
        ]
    });
    let outline = json!({ "part": "plate", "id": "outline", "intent": "The outline", "on": { "plane": "XY" },
        "entities": [
            line("e_front", [0.0, 0.0], [60.0, 0.0]),
            line("e_right", [60.0, 0.0], [60.0, 40.0]),
            line("e_back", [60.0, 40.0], [0.0, 40.0]),
            line("e_left", [0.0, 40.0], [0.0, 0.0]),
        ] });
    let base = json!({ "part": "plate", "id": "base", "intent": "The plate", "profile": "outline",
        "distance_mm": 3, "operation": "new" });
    let circle = json!({ "part": "plate", "id": "circle", "intent": "The hole", "on": { "face": "base.end" },
        "entities": [{ "id": "c", "circle": { "centre_mm": [30, 20], "d_mm": 5 } }] });
    let hole = json!({ "part": "plate", "id": "hole", "intent": "The hole", "profile": "circle",
        "distance_mm": 3, "direction": "reverse", "operation": "cut" });
    Plate {
        plan,
        outline,
        base,
        circle,
        hole,
    }
}

/// The user's own Claude Code connects to the app's MCP server over HTTP
/// and designs a part to Verify (F-310, AC-10). Its session has nothing of
/// this computer's user: no settings, no account and no key.
#[test]
#[ignore = "live: needs Claude Code on this computer and ACW_PYTHON"]
fn claude_code_drives_the_app_on_a_stand_in_for_the_api() {
    let Plate {
        plan,
        outline,
        base,
        circle,
        hole,
    } = plate();
    let part = json!({ "part": "plate" });
    let step = |id: &str, tool: &str, input: Value| json!({ "type": "tool_use", "id": id, "name": format!("mcp__ai-cad-workbench__{tool}"), "input": input });
    let finish = |message: &str| json!({ "message": message });
    let api = Api::start(vec![
        vec![step(
            "toolu_1",
            "start_work",
            json!({ "task": "A plate with a hole" }),
        )],
        vec![step("toolu_2", "submit_plan", plan)],
        // Several calls in one step: Claude Code makes them one by one or
        // at once, and the app takes one at a time.
        vec![step("toolu_3", "create_part", part)],
        vec![step("toolu_4", "add_sketch", outline)],
        vec![step("toolu_5", "add_extrude", base)],
        vec![step("toolu_6", "add_sketch", circle)],
        vec![step("toolu_7", "add_extrude", hole)],
        vec![step("toolu_8", "finish_work", finish("It is built."))],
        vec![step("toolu_9", "finish_work", finish("It looks right."))],
        vec![says("The plate stands in the app.")],
    ]);
    let dir = tempfile::TempDir::new().unwrap();
    let net = Arc::new(Net::new(false, || "2026-12-27T00:00:00Z".to_string()).unwrap());
    let run = start_on(dir.path(), None, net, dir.path().join("unused"));
    run.invoke("clients_set_on", json!({ "on": true })).unwrap();
    let way = run.invoke("clients_way", json!({})).unwrap();
    let bearer = format!("Bearer {}", way["token"].as_str().unwrap());
    let home = dir.path().join("home");
    std::fs::create_dir(&home).unwrap();
    let config = home.join("mcp.json");
    let servers = json!({ "mcpServers": { "ai-cad-workbench": {
        "type": "http", "url": way["address"], "headers": { "Authorization": bearer } } } });
    std::fs::write(&config, servers.to_string()).unwrap();

    let program = claude_code::find().expect("Claude Code is not on this computer");
    let kept = ["PATH", "SystemRoot", "TEMP", "TMP"];
    let claude = std::process::Command::new(program)
        .env_clear()
        .envs(
            kept.iter()
                .filter_map(|name| Some((name, std::env::var_os(name)?))),
        )
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("CLAUDE_CONFIG_DIR", home.join("claude"))
        .env(
            "ANTHROPIC_BASE_URL",
            format!("http://127.0.0.1:{}", api.port),
        )
        .env("ANTHROPIC_API_KEY", "stand-in")
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
        .args(["-p", "Make a plate with a hole in AI CAD Workbench."])
        .args(["--strict-mcp-config", "--mcp-config"])
        .arg(&config)
        .args(["--allowedTools", "mcp__ai-cad-workbench"])
        .current_dir(&home)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let planned = run.waits_for("approval");
    assert_eq!(planned["program"], "Claude Code");
    let plan = planned["plans"][0]["reply"].clone();
    run.invoke("chat_approve", json!({ "plan": plan, "edited": null }))
        .unwrap();
    let built = run.waits_for("review");
    show(&built);
    let passed = |id: &str| (id.to_string(), "passed".to_string());
    assert_eq!(checks(&built), [passed("thick"), passed("hole")]);
    run.invoke("chat_accept", json!({ "label": "The plate" }))
        .unwrap();
    let ended = claude.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&ended.stdout);
    let trouble = String::from_utf8_lossy(&ended.stderr);
    assert!(
        said.contains("The plate stands in the app."),
        "{said} {trouble}"
    );

    let requests = api.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 10, "one request for each step");
    // The model reads how to work here from the server. Claude Code holds
    // most tools back for a search, but not the ones to begin and end with.
    let first = requests[0].to_string();
    assert!(first.contains("Call start_work with what the user asked for"));
    let offered = by_name(requests[0]["tools"].as_array().unwrap().iter().cloned());
    for tool in acw_agent::driven::AT_ONCE {
        let name = format!("mcp__ai-cad-workbench__{tool}");
        assert!(offered.contains_key(&name), "{tool}: {:?}", offered.keys());
    }
    for tool in ["submit_plan", "add_hole"] {
        assert!(
            first.contains(&format!("mcp__ai-cad-workbench__{tool}")),
            "{tool}"
        );
    }
    assert!(!first.contains("start_print"));
    // What it built comes back as pictures, for its own model to look at.
    assert!(requests[8].to_string().contains("\"type\":\"image\""));
    assert!(
        requests[9]
            .to_string()
            .contains("The user accepted the change")
    );
}

#[test]
#[ignore = "live: needs Claude Code on this computer and ACW_PYTHON"]
fn claude_code_builds_a_part_on_a_stand_in_for_the_api() {
    use acw_agent::Phase;

    let Plate {
        plan,
        outline,
        base,
        circle,
        hole,
    } = plate();
    let questions =
        json!({ "questions": [{ "question": "How thick is the plate?", "default": "3 mm" }] });
    let api = Api::start(vec![
        // Clarify: two steps of one run, then it waits for the user.
        vec![
            says("Let me look."),
            calls("toolu_1", "get_model_summary", json!({})),
        ],
        vec![calls("toolu_2", "ask_questions", questions)],
        // Plan.
        vec![
            says("Here is the plan."),
            calls("toolu_3", "submit_plan", plan),
        ],
        // Act: a step with several calls, one that fails, and the rest.
        vec![
            calls("toolu_4", "create_part", json!({ "part": "plate" })),
            calls("toolu_5", "add_sketch", outline),
            calls("toolu_6", "add_extrude", base),
        ],
        vec![calls("toolu_7", "create_part", json!({ "part": "plate" }))],
        vec![
            calls("toolu_8", "add_sketch", circle),
            calls("toolu_9", "add_extrude", hole),
        ],
        vec![says("The plate is built.")],
        // It looks at the pictures of what it built (F-206).
        vec![says("It looks right.")],
    ]);
    let dir = tempfile::TempDir::new().unwrap();
    let address = format!("http://127.0.0.1:{}", api.port);
    let run = start(
        dir.path(),
        claude_code::DEFAULT_MODEL,
        &[
            ("ANTHROPIC_BASE_URL", address.as_str()),
            ("ANTHROPIC_API_KEY", "stand-in"),
        ],
    );
    let asked = run.turn("chat_send", json!({ "text": "Make a plate with a hole." }));
    show(&asked);
    assert_eq!(asked["waiting"], "answers", "{asked}");
    let planned = run.turn("chat_answer", json!({ "answers": [null] }));
    show(&planned);
    let built = run.build(&planned);
    let passed = |id: &str| (id.to_string(), "passed".to_string());
    assert_eq!(checks(&built), [passed("thick"), passed("hole")]);

    let requests = api.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 8, "one request for each step");
    // Each phase offers its own tools and nothing else.
    for (request, phase) in requests.iter().zip([
        Phase::Clarify,
        Phase::Clarify,
        Phase::Plan,
        Phase::Act,
        Phase::Act,
        Phase::Act,
        Phase::Act,
        Phase::Act,
    ]) {
        offers_the_tools_of(phase, request);
    }
    // A step's results reach the model as Claude Code's own record of its
    // calls, the failed one as a failure.
    let results = |request: &Value| -> Vec<(String, bool)> {
        let last = request["messages"].as_array().unwrap().last().unwrap();
        last["content"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|block| block["type"] == "tool_result")
            .map(|block| {
                (
                    block["tool_use_id"].as_str().unwrap().to_string(),
                    block["is_error"].as_bool().unwrap_or(false),
                )
            })
            .collect()
    };
    let ok = |id: &str| (id.to_string(), false);
    assert_eq!(results(&requests[1]), [ok("toolu_1")]);
    assert_eq!(
        results(&requests[4]),
        [ok("toolu_4"), ok("toolu_5"), ok("toolu_6")]
    );
    assert_eq!(results(&requests[5]), [("toolu_7".to_string(), true)]);
    assert_eq!(results(&requests[6]), [ok("toolu_8"), ok("toolu_9")]);
    // The guard's log has each request of the model.
    assert_eq!(run.net.log().connections.len(), 8);
}

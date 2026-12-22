//! The live check of the agent's first two phases (F-203; ACW-36): the
//! whole turn loop in the app, against the real Anthropic model, with the
//! tools running through the command path. It spends money and needs a
//! key, so it is ignored in the normal run:
//!
//! ```text
//! ACW_LIVE_ANTHROPIC_KEY=... cargo test -p acw-app --test live -- --ignored
//! ```
//!
//! `ACW_LIVE_ANTHROPIC_MODEL` picks the model; the default is the app's.
//! A request with missing dimensions must bring questions, each with a
//! default; taking every default must bring a plan and no more questions;
//! a complete request must go straight to the plan. A model may word
//! things differently on each run, so the check looks only at the tools it
//! called. The evaluation tasks of ACW-74 measure the same over many
//! requests.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]
// The test prints what it measured to its own output; the app's lines
// pass the redaction filter (NF-13, crates/acw-app/clippy.toml).
#![allow(clippy::disallowed_macros)]

use std::path::Path;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use acw_app::commands::Bench;
use acw_app::startup::StartClock;
use acw_app::{Options, Shell};
use acw_gateway::anthropic;
use acw_net::Keychain;
use acw_net::keychain::testing::MemoryStore;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Listener, Manager, WebviewWindow, WebviewWindowBuilder};

/// How long one turn may take: a few replies of a model that thinks.
const TURN: Duration = Duration::from_secs(600);

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

struct Run {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    chats: mpsc::Receiver<Value>,
}

/// The app with its settings in `settings` and the key in a keychain in
/// memory, talking to the real Anthropic model. The mock runtime runs no
/// setup, so the test starts the guard, the model and the keychain as the
/// app's setup does.
fn start(settings: &Path, key: &str, model: &str) -> Run {
    let shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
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
    let bench = app.state::<Bench>();
    bench.start_net(app.handle(), Some(settings.to_path_buf()));
    let keychain = Keychain::with_store(Arc::new(MemoryStore::default()));
    bench.start_models(keychain.clone());
    bench.start_keys(app.handle(), keychain);
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let run = Run {
        _app: app,
        window,
        chats,
    };
    run.invoke(
        "keys_save",
        json!({ "provider": anthropic::PROVIDER, "key": key }),
    )
    .unwrap();
    run.invoke(
        "model_set",
        json!({ "provider": anthropic::PROVIDER, "model": model, "base_url": null }),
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

    /// Opens a new project in `folder`, with a new conversation.
    fn new_project(&self, folder: &Path) {
        self.invoke(
            "project_create",
            json!({ "folder": folder.to_str().unwrap() }),
        )
        .unwrap();
    }

    /// Runs `cmd` with `args`, which starts a turn, and waits until the
    /// turn has ended: the chat slice then.
    fn turn(&self, cmd: &str, args: Value) -> Value {
        while self.chats.try_recv().is_ok() {}
        self.invoke(cmd, args).unwrap();
        let started = Instant::now();
        let mut began = false;
        loop {
            let left = TURN.saturating_sub(started.elapsed());
            let chat = self.chats.recv_timeout(left).unwrap();
            began |= !chat["turn"].is_null();
            if began && chat["turn"].is_null() {
                return chat;
            }
        }
    }
}

/// The calls of the replies after message `from`, as (tool, state, code).
fn calls_after(chat: &Value, from: usize) -> Vec<(String, String, String)> {
    let messages = chat["messages"].as_array().unwrap();
    let mut calls = Vec::new();
    for message in &messages[from..] {
        println!(
            "{}: {} {}",
            message["role"], message["text"], message["answers"]
        );
        assert_ne!(message["state"], "failed", "{message}");
        for call in message["calls"].as_array().unwrap() {
            println!("  {} {}", call["tool"], call["input"]);
            let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
            calls.push((
                text(&call["tool"]),
                text(&call["state"]),
                text(&call["code"]),
            ));
        }
    }
    calls
}

fn ran(calls: &[(String, String, String)], tool: &str) -> bool {
    calls.iter().any(|(t, state, _)| t == tool && state == "ok")
}

#[test]
#[ignore = "talks to the real model: needs ACW_LIVE_ANTHROPIC_KEY and spends money"]
fn anthropic_asks_first_and_plans_from_the_defaults_live() {
    let key = var("ACW_LIVE_ANTHROPIC_KEY").expect("set ACW_LIVE_ANTHROPIC_KEY for the live check");
    let model = var("ACW_LIVE_ANTHROPIC_MODEL").unwrap_or_else(|| anthropic::DEFAULT_MODEL.into());
    let dir = tempfile::TempDir::new().unwrap();
    let run = start(&dir.path().join("settings"), &key, &model);

    // A request with missing dimensions asks: at most 3 questions, each
    // with a default (F-203).
    run.new_project(&dir.path().join("mount"));
    let asked = run.turn(
        "chat_send",
        json!({ "text": "Make a motor mount for my RC car." }),
    );
    let calls = calls_after(&asked, 0);
    assert!(ran(&calls, "ask_questions"), "no questions: {calls:?}");
    assert!(!ran(&calls, "submit_plan"), "planned before the answers");
    let items = asked["questions"]["items"].as_array().unwrap();
    assert!((1..=3).contains(&items.len()), "{items:?}");
    for item in items {
        assert!(!item["default"].as_str().unwrap().trim().is_empty());
    }

    // Every default taken: a plan, and no more questions.
    let after = asked["messages"].as_array().unwrap().len();
    let answers = vec![Value::Null; items.len()];
    let planned = run.turn("chat_answer", json!({ "answers": answers }));
    let calls = calls_after(&planned, after);
    assert!(ran(&calls, "submit_plan"), "no plan: {calls:?}");
    assert!(!ran(&calls, "ask_questions"), "asked again: {calls:?}");
    assert!(planned["questions"].is_null());

    // A complete request goes straight to the plan.
    run.new_project(&dir.path().join("plate"));
    let planned = run.turn(
        "chat_send",
        json!({ "text": "Make a flat plate for printing in PLA: 60 mm long, 40 mm wide and \
                         3 mm thick, with four M3 clearance holes through it, each 5 mm in \
                         from the two edges at its corner. Print it lying flat." }),
    );
    let calls = calls_after(&planned, 0);
    assert!(ran(&calls, "submit_plan"), "no plan: {calls:?}");
    assert!(
        !calls.iter().any(|(t, _, _)| t == "ask_questions"),
        "asked about a complete request: {calls:?}"
    );
    // ACW-37: a plan may name what its steps will make, so the first plan
    // holds, holes and all (F-204).
    assert!(
        !calls
            .iter()
            .any(|(t, state, _)| t == "submit_plan" && state != "ok"),
        "a plan was refused: {calls:?}"
    );
    assert_eq!(planned["waiting"], "approval");
    assert_eq!(planned["plans"].as_array().map(Vec::len), Some(1));
}

/// ACW-37: the Anthropic API refuses a request whose tool has `allOf`,
/// `anyOf` or `oneOf` at the top of its input schema. Act offers such tools
/// (`add_hole`, `add_pattern`), and the check above stops at the plan, so
/// this one sends Act's whole tool list once.
#[test]
#[ignore = "talks to the real model: needs ACW_LIVE_ANTHROPIC_KEY and spends money"]
fn anthropic_takes_every_act_tool_live() {
    use acw_gateway::{Anthropic, ChatRequest, Keys, Message, Part, Provider, Role};
    use acw_net::{Net, Secret};

    let key = var("ACW_LIVE_ANTHROPIC_KEY").expect("set ACW_LIVE_ANTHROPIC_KEY for the live check");
    let model = var("ACW_LIVE_ANTHROPIC_MODEL").unwrap_or_else(|| anthropic::DEFAULT_MODEL.into());
    let keychain = Keychain::with_store(Arc::new(MemoryStore::default()));
    keychain
        .save(anthropic::PROVIDER, &Secret::new(&key).unwrap())
        .unwrap();
    let net = Arc::new(Net::new(false, || "2026-12-19T00:00:00Z".to_string()).unwrap());
    let adapter = Anthropic::new(net, Keys::new(keychain, anthropic::PROVIDER), &model);
    let tools = acw_agent::offered(acw_agent::Phase::Act);
    assert!(tools.iter().any(|t| t.name == "add_hole"));
    let request = ChatRequest {
        system: String::new(),
        messages: vec![Message {
            role: Role::User,
            parts: vec![Part::Text(
                "Reply with the single word ok. Call no tool.".into(),
            )],
        }],
        max_tokens: 1024,
        tools,
    };
    // A runtime on this thread: `rt` is the only Tokio feature acw-app names.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let mut said = String::new();
    let mut sink = |piece: acw_gateway::Piece| {
        if let acw_gateway::Piece::Text(text) = piece {
            said.push_str(text);
        }
    };
    let reply = runtime.block_on(adapter.chat(&request, &mut sink));
    println!("{model}: {said:?} {reply:?}");
    reply.unwrap_or_else(|err| panic!("Act's tools were refused: {err}"));
}

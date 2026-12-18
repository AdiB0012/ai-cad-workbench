//! API keys through Tauri IPC, on Tauri's mock runtime (F-306, NF-13).
//! The keychain here keeps its keys in memory; `acw-net`'s
//! `system_keychain` test covers the OS keychain itself.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use acw_app::commands::Bench;
use acw_app::startup::StartClock;
use acw_app::{Options, Shell};
use acw_net::keychain::testing::MemoryStore;
use acw_net::{Keychain, NetError};
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Listener, Manager, WebviewWindow, WebviewWindowBuilder};

/// A key with the shape of a real one, and one with no known prefix, which
/// no redaction filter would catch by its shape.
const KEY: &str = "sk-ant-api03-Zq8xT4mK2pL9vR7nW3yB6cD1fG5hJ0sA";
const PLAIN_KEY: &str = "qwertzuiop9876543210mnbvcxylkjhg";

struct Run {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    store: Arc<MemoryStore>,
    /// Every patch the window was sent, as text.
    patches: Arc<Mutex<Vec<String>>>,
}

/// The app with its settings in `settings` and its keys in memory. The
/// mock runtime runs no setup, so the test starts the guard and the
/// keychain as the app's setup does.
fn app(settings: &Path) -> Run {
    let shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
    let app = acw_app::builder(mock_builder(), shell)
        .build(mock_context(noop_assets()))
        .unwrap();
    let patches = Arc::new(Mutex::new(Vec::new()));
    let sink = patches.clone();
    app.listen("state:patch", move |event| {
        sink.lock().unwrap().push(event.payload().to_string());
    });
    let bench = app.state::<Bench>();
    bench.start_net(app.handle(), Some(settings.to_path_buf()));
    let store = Arc::new(MemoryStore::default());
    bench.start_keys(app.handle(), Keychain::with_store(store.clone()));
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let run = Run {
        app,
        window,
        store,
        patches,
    };
    // The keychain is asked on a blocking thread: wait for its answer.
    let asked = Instant::now();
    while run.keys()["providers"][0]["saved"].is_null() {
        assert!(asked.elapsed() < Duration::from_secs(5), "{}", run.keys());
        std::thread::sleep(Duration::from_millis(5));
    }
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

    fn snapshot(&self) -> Value {
        self.invoke("project_snapshot", json!({})).unwrap()
    }

    fn keys(&self) -> Value {
        self.snapshot()["slices"]["keys"].clone()
    }

    fn saved(&self) -> Vec<Value> {
        self.keys()["providers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["saved"].clone())
            .collect()
    }

    /// Everything the window was ever sent, as text.
    fn sent_to_window(&self) -> String {
        let mut all = self.patches.lock().unwrap().join("\n");
        all.push_str(&self.snapshot().to_string());
        all
    }
}

#[test]
fn a_key_goes_to_the_keychain_and_the_window_learns_only_that_it_is_there() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = app(&dir.path().join("config"));
    assert_eq!(
        run.keys(),
        json!({ "providers": [
            { "provider": "anthropic", "saved": false },
            { "provider": "openai_compatible", "saved": false }
        ], "error": null })
    );

    // A pasted key brings its line break; the keychain gets the key alone.
    let answer = run
        .invoke(
            "keys_save",
            json!({ "provider": "anthropic", "key": format!("{KEY}\n") }),
        )
        .unwrap();
    assert!(answer["revision"].is_u64());
    assert_eq!(run.saved(), [json!(true), json!(false)]);
    let keychain = Keychain::with_store(run.store.clone());
    assert_eq!(keychain.read("anthropic").unwrap().unwrap().expose(), KEY);
    assert!(!answer.to_string().contains(KEY));

    run.invoke(
        "keys_save",
        json!({ "provider": "openai_compatible", "key": PLAIN_KEY }),
    )
    .unwrap();
    assert_eq!(run.saved(), [json!(true), json!(true)]);

    run.invoke("keys_remove", json!({ "provider": "anthropic" }))
        .unwrap();
    assert_eq!(run.saved(), [json!(false), json!(true)]);
    assert_eq!(keychain.read("anthropic").unwrap(), None);
    assert!(keychain.has("openai_compatible").unwrap());

    let sent = run.sent_to_window();
    assert!(!sent.contains(KEY) && !sent.contains(PLAIN_KEY), "{sent}");
    drop(run.app);
}

#[test]
fn a_refused_key_or_a_locked_keychain_says_why_without_the_key() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = app(&dir.path().join("config"));

    let err = run
        .invoke("keys_save", json!({ "provider": "ollama", "key": KEY }))
        .unwrap_err();
    assert_eq!(err["code"], "key_invalid");
    let err = run
        .invoke(
            "keys_save",
            json!({ "provider": "anthropic", "key": "two words" }),
        )
        .unwrap_err();
    assert_eq!(err["code"], "key_invalid");
    assert!(!err.to_string().contains("two words"));

    run.store
        .fail_with(Some(NetError::KeychainLocked("the user said no".into())));
    let err = run
        .invoke("keys_save", json!({ "provider": "anthropic", "key": KEY }))
        .unwrap_err();
    assert_eq!(err["code"], "keychain_locked");
    assert!(!err.to_string().contains(KEY));
    let keys = run.keys();
    assert_eq!(keys["error"]["code"], "keychain_locked");
    assert_eq!(keys["providers"][0]["saved"], false);

    // Once the keychain answers again, the error goes.
    run.store.fail_with(None);
    run.invoke("keys_save", json!({ "provider": "anthropic", "key": KEY }))
        .unwrap();
    assert_eq!(run.keys()["error"], Value::Null);
    assert!(!run.sent_to_window().contains(KEY));
}

#[test]
fn a_keychain_that_does_not_answer_at_start_shows_the_keys_as_unknown() {
    let shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
    let app = acw_app::builder(mock_builder(), shell)
        .build(mock_context(noop_assets()))
        .unwrap();
    let (tx, rx) = mpsc::channel();
    app.listen("state:patch", move |event| {
        let _ = tx.send(event.payload().to_string());
    });
    let store = Arc::new(MemoryStore::default());
    store.fail_with(Some(NetError::KeychainUnavailable(
        "no Secret Service".into(),
    )));
    let bench = app.state::<Bench>();
    bench.start_keys(app.handle(), Keychain::with_store(store));
    let patch: Value =
        serde_json::from_str(&rx.recv_timeout(Duration::from_secs(5)).unwrap()).unwrap();
    let keys = &patch["set"]["keys"];
    assert_eq!(keys["providers"][0]["saved"], Value::Null);
    assert_eq!(keys["error"]["code"], "keychain_unavailable");
}

/// NF-13: after a session that saves keys, changes and saves a project and
/// writes the app's settings, no file in the project or the settings
/// folder, the agent log included, holds a key.
#[test]
fn no_project_file_settings_file_or_log_holds_a_key() {
    let dir = tempfile::TempDir::new().unwrap();
    let settings = dir.path().join("config");
    let project = dir.path().join("plate");
    let run = app(&settings);
    run.invoke("keys_save", json!({ "provider": "anthropic", "key": KEY }))
        .unwrap();
    run.invoke(
        "keys_save",
        json!({ "provider": "openai_compatible", "key": PLAIN_KEY }),
    )
    .unwrap();
    run.invoke("privacy_set_local_only", json!({ "on": true }))
        .unwrap();
    run.invoke(
        "project_create",
        json!({ "folder": project.display().to_string() }),
    )
    .unwrap();
    let revision = run.snapshot()["slices"]["project"]["revision"].clone();
    let edited = run
        .invoke(
            "edit_call",
            json!({ "tool": "set_parameter", "input": { "name": "base_t", "value": "4 mm" },
                    "label": "Hand edit", "based_on": revision }),
        )
        .unwrap();
    assert_eq!(edited["result"]["ok"], true, "{edited}");
    run.invoke("project_close", json!({})).unwrap();

    let mut files = Vec::new();
    collect(dir.path(), &mut files);
    let names: Vec<String> = files
        .iter()
        .map(|f| f.strip_prefix(dir.path()).unwrap().display().to_string())
        .collect();
    // The scan reads what the session wrote: the settings, the project
    // and its agent log.
    assert!(
        names.iter().any(|n| n.ends_with("settings.json")),
        "{names:?}"
    );
    assert!(names.iter().any(|n| n.contains("agent")), "{names:?}");
    assert!(
        names.iter().any(|n| n.ends_with("project.toml")),
        "{names:?}"
    );
    for file in &files {
        let bytes = std::fs::read(file).unwrap();
        for key in [KEY, PLAIN_KEY] {
            assert!(
                !contains(&bytes, key.as_bytes()),
                "{} holds a key",
                file.display()
            );
        }
    }
    assert!(!run.sent_to_window().contains(KEY));
}

fn collect(dir: &Path, files: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(&path, files);
        } else {
            files.push(path);
        }
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

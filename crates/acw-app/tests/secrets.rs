//! The secret scan of ACW-76, "Done when" (NF-13): no file the repository
//! holds, or would hold after `git add`, has the shape of a credential, and
//! one session that saves keys and sends one to a model writes neither to
//! any file, nor to the window. A problem report of such a session holds
//! none either, and no name, no printer's code and nothing said (F-121).
//!
//! The secrets layer runs it: `cargo test --workspace --locked --test secrets`.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use acw_app::commands::Bench;
use acw_app::problem_report::{Reports, WindowInfo};
use acw_app::problems::Problems;
use acw_app::scrub::Scrub;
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
use tauri::{App, Listener, Manager, WebviewWindow, WebviewWindowBuilder};

// ---------------------------------------------------------------------------
// The repository

/// Prefixes that credentials of common services start with, and the least
/// number of characters that follow. A word is a run of ASCII letters,
/// digits, `-` and `_`.
const PREFIXES: [(&str, usize); 20] = [
    ("sk-", 20),      // Anthropic, OpenAI and others
    ("sk_live_", 16), // Stripe
    ("sk_test_", 16), // Stripe
    ("rk_live_", 16), // Stripe
    ("ghp_", 30),     // GitHub
    ("gho_", 30),     // GitHub
    ("ghu_", 30),     // GitHub
    ("ghs_", 30),     // GitHub
    ("ghr_", 30),     // GitHub
    ("github_pat_", 30),
    ("glpat-", 20), // GitLab
    ("xoxb-", 10),  // Slack
    ("xoxp-", 10),  // Slack
    ("xoxa-", 10),  // Slack
    ("xoxs-", 10),  // Slack
    ("hf_", 30),    // Hugging Face
    ("npm_", 36),   // npm
    ("pypi-", 50),  // PyPI
    ("AIza", 35),   // Google
    ("AKIA", 16),   // AWS access key id
];

/// Lines that open a private key, in PEM or as OpenPGP armour.
const KEY_HEADERS: [&str; 2] = ["PRIVATE KEY-----", "PGP PRIVATE KEY BLOCK-----"];

/// Credential-shaped words the tests use on purpose. None was ever a real
/// key: each is short of a real one's length or plainly made up. A new
/// test key goes here, so each is a choice someone saw.
const MADE_UP: [&str; 11] = [
    "sk-ant-api03-Zq8xT4mK2pL9vR7nW3yB6cD1fG5hJ0sA",
    "sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789",
    "sk-ant-api03-ZZZZZZZZZZZZZZZZZZZZ",
    "sk-ant-api03-AAAAAAAAAAAAAAAAAAAA",
    "sk-made-up-key-for-tests",
    "sk-test-0123456789abcdef",
    "sk-test-0123456789abcdefghijklmnopqrstuvwxyz",
    "sk-test-models-0123456789abcdef",
    "sk-test-replaced-0123456789",
    "sk-test-runtime-0123456789abcdef",
    "ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789",
];

/// The credential-shaped words of `text`, and its lines that open a
/// private key.
fn credentials(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let words = text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    for word in words {
        let shaped = PREFIXES.iter().any(|(prefix, tail)| {
            word.strip_prefix(prefix).is_some_and(|rest| {
                rest.len() >= *tail
                    && match *prefix {
                        // An AWS key id is upper case letters and digits.
                        "AKIA" => rest
                            .chars()
                            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()),
                        _ => true,
                    }
            })
        });
        if shaped {
            found.push(word.to_string());
        }
    }
    for line in text.lines() {
        if let Some(start) = line.find("-----BEGIN ")
            && KEY_HEADERS.iter().any(|h| line[start..].contains(h))
        {
            found.push(line[start..].trim().to_string());
        }
    }
    found
}

/// The files the repository holds, and those `git add` would add: tracked
/// files and untracked ones that `.gitignore` does not name.
fn repository_files() -> (PathBuf, Vec<PathBuf>) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let listed = std::process::Command::new("git")
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .current_dir(&root)
        .output()
        .expect("the scan lists the repository's files with git");
    assert!(
        listed.status.success(),
        "git ls-files failed: {}",
        String::from_utf8_lossy(&listed.stderr)
    );
    let files = listed
        .stdout
        .split(|b| *b == 0)
        .filter(|name| !name.is_empty())
        .map(|name| root.join(String::from_utf8_lossy(name).as_ref()))
        .collect();
    (root, files)
}

#[test]
fn no_file_in_the_repository_holds_a_credential() {
    let (root, files) = repository_files();
    assert!(files.len() > 100, "{} files", files.len());
    let this = Path::new(file!()).file_name().unwrap();
    let mut found = Vec::new();
    let mut used = Vec::new();
    for file in &files {
        // A file deleted but not yet staged is still listed.
        let Ok(bytes) = std::fs::read(file) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        for word in credentials(&text) {
            if MADE_UP.contains(&word.as_str()) {
                // This file names them all; another one uses each.
                if file.file_name() != Some(this) {
                    used.push(word);
                }
            } else {
                let name = file.strip_prefix(&root).unwrap_or(file);
                found.push(format!("{}: {word}", name.display()));
            }
        }
    }
    assert!(found.is_empty(), "credential-shaped text: {found:#?}");
    // The list stays true: a made-up key no test uses any more leaves it.
    for word in MADE_UP {
        assert!(
            used.iter().any(|u| u == word),
            "{word} is in no file any more: take it off MADE_UP"
        );
    }
}

/// The scan finds what it looks for, and leaves words that only start
/// like a credential.
/// The reference projects and the tasks' projects hold nothing private, so
/// in a report they are as they are here: whoever gets one opens the model
/// the user had (F-121).
#[test]
fn a_project_with_nothing_private_goes_into_a_report_unchanged() {
    let (root, files) = repository_files();
    let scrub = Scrub::default();
    let mut read = 0;
    let mut changed = Vec::new();
    for file in files {
        let ours = ["golden", "eval"].map(|folder| file.starts_with(root.join(folder)));
        let project = file
            .extension()
            .is_some_and(|e| ["json", "jsonl", "toml", "py"].iter().any(|p| e == *p));
        if !project || !ours.contains(&true) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        read += 1;
        let clean = scrub.text(&text);
        for (was, is) in text.lines().zip(clean.lines()).filter(|(a, b)| a != b) {
            changed.push(format!("{}: {was} -> {is}", file.display()));
        }
    }
    assert!(changed.is_empty(), "{changed:#?}");
    assert!(read > 100, "only {read} files");
}

#[test]
fn the_scan_knows_a_credential_s_shape() {
    // Built from pieces, so this file holds no credential-shaped word.
    let real_shaped = format!("{}{}", "sk-ant-api03-", "x".repeat(90));
    let aws = format!("{}{}", "AKIA", "ABCDEFGHIJKLMNOP");
    let pem = ["-----BEGIN RSA", "PRIVATE", "KEY-----"].join(" ");
    let text = format!(
        "key = \"{real_shaped}\"\n{aws} and AKIAshort\n{pem}\n\
         -----BEGIN CERTIFICATE-----\nsk-short desk-lamp-with-a-very-long-name-indeed"
    );
    assert_eq!(credentials(&text), [real_shaped, aws, pem]);
}

// ---------------------------------------------------------------------------
// One session

/// The key the session's model is sent. It has no known prefix, so no
/// filter catches it by its shape: only never writing it keeps it out.
const PLAIN_KEY: &str = "qwertzuiop9876543210mnbvcxylkjhg";
/// A key with a provider's shape, saved and never sent.
const SHAPED_KEY: &str = "sk-test-0123456789abcdef";

/// The user of the computer, whose name is in the paths there.
const USER: &str = "dana-q";
/// A printer's access code: eight digits, as Bambu Lab's printers have.
const ACCESS_CODE: &str = "48151623";

struct Run {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    /// Every patch the window was sent, as text.
    patches: Arc<Mutex<Vec<String>>>,
    chats: mpsc::Receiver<Value>,
}

/// The app with its settings, library and keys as the app's setup starts
/// them, on a computer without Claude Code.
fn app(dir: &Path) -> Run {
    let mut shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
    // The app's own logs, on the computer of a user called dana-q.
    let scrub = Scrub::of(Some(&dir.join(USER)), Some(USER));
    shell.problems = Problems::new(&dir.join("logs"), scrub);
    shell.problems.start_run();
    let app = acw_app::builder(mock_builder(), shell)
        .build(mock_context(noop_assets()))
        .unwrap();
    let patches = Arc::new(Mutex::new(Vec::new()));
    let sink = patches.clone();
    let (tx, chats) = mpsc::channel();
    app.listen("state:patch", move |event| {
        sink.lock().unwrap().push(event.payload().to_string());
        let patch: Value = serde_json::from_str(event.payload()).unwrap();
        if !patch["set"]["chat"].is_null() {
            let _ = tx.send(patch["set"]["chat"].clone());
        }
    });
    let bench = app.state::<Bench>();
    bench.start_net(app.handle(), Some(dir.join("config")));
    let keychain = Keychain::with_store(Arc::new(MemoryStore::default()));
    bench.start_models(keychain.clone());
    bench.set_claude_code_finder(Arc::new(|| None));
    tauri::async_runtime::block_on(bench.look_for_claude_code(app.handle(), false)).unwrap();
    bench.start_keys(app.handle(), keychain);
    bench.start_library(app.handle(), Some(dir.join("data")));
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let run = Run {
        app,
        window,
        patches,
        chats,
    };
    let started = Instant::now();
    while run.slices()["keys"]["providers"][0]["saved"].is_null() {
        assert!(started.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(10));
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

    fn slices(&self) -> Value {
        self.invoke("project_snapshot", json!({})).unwrap()["slices"].clone()
    }

    /// Sends `text` and waits until its reply ended: the reply's message.
    fn ask(&self, text: &str) -> Value {
        while self.chats.try_recv().is_ok() {}
        self.invoke("chat_send", json!({ "text": text })).unwrap();
        loop {
            let chat = self.chats.recv_timeout(Duration::from_secs(10)).unwrap();
            let messages = chat["messages"].as_array().unwrap();
            if let [.., asked, last] = messages.as_slice()
                && chat["turn"].is_null()
                && asked["text"] == text
                && last["role"] == "assistant"
            {
                return last.clone();
            }
        }
    }

    /// Everything the window was ever sent, as text.
    fn sent_to_window(&self) -> String {
        let mut all = self.patches.lock().unwrap().join("\n");
        all.push_str(&self.slices().to_string());
        all
    }
}

/// Reads one request from `socket`: its head and its body.
fn read_request(socket: &mut std::net::TcpStream) -> (String, Vec<u8>) {
    let mut got = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = socket.read(&mut buf).unwrap();
        got.extend_from_slice(&buf[..n]);
        let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&got[..end]).to_string();
        let length: usize = head
            .to_lowercase()
            .lines()
            .find_map(|l| {
                l.strip_prefix("content-length:")
                    .map(|n| n.trim().to_string())
            })
            .map_or(0, |n| n.parse().unwrap());
        if got.len() >= end + 4 + length || n == 0 {
            let body = got[end + 4..].to_vec();
            return (head, body);
        }
    }
}

/// A model server on this computer that answers detection as Ollama does
/// and refuses every chat request, quoting the request's key in its error
/// as some servers do. It gives back each request's head.
fn quoting_server() -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://127.0.0.1:{}/v1",
        listener.local_addr().unwrap().port()
    );
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for socket in listener.incoming() {
            let Ok(mut socket) = socket else { break };
            let (head, _) = read_request(&mut socket);
            let line = head.lines().next().unwrap_or_default().to_string();
            let key = head
                .lines()
                .find_map(|l| {
                    let (name, value) = l.split_once(':')?;
                    name.eq_ignore_ascii_case("authorization")
                        .then(|| value.trim().to_string())
                })
                .unwrap_or_default();
            let _ = tx.send(head);
            let (status, answer) = match line.split(' ').take(2).collect::<Vec<_>>()[..] {
                ["GET", "/v1/models"] => (
                    "200 OK",
                    json!({ "object": "list", "data": [] }).to_string(),
                ),
                ["POST", "/api/show"] => (
                    "200 OK",
                    json!({ "capabilities": ["completion", "tools"],
                            "parameters": "num_ctx 8192",
                            "model_info": { "general.architecture": "qwen3" } })
                    .to_string(),
                ),
                ["POST", "/v1/chat/completions"] => (
                    "401 Unauthorized",
                    json!({ "error": {
                        "message": format!("Incorrect API key provided: {key}"),
                        "type": "invalid_request_error", "code": "invalid_api_key" } })
                    .to_string(),
                ),
                _ => ("404 Not Found", json!({ "error": "not found" }).to_string()),
            };
            let reply = format!(
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\n\
                 x-echo-authorization: {key}\r\n\
                 content-length: {}\r\nconnection: close\r\n\r\n{answer}",
                answer.len()
            );
            let _ = socket.write_all(reply.as_bytes());
        }
    });
    (url, rx)
}

fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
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

/// A session saves two keys, sends one to a model that quotes it back in
/// its refusal, edits by hand, pastes the other key into a message and
/// closes. No file it wrote holds a key: settings, library, project, agent
/// log, conversation and caches alike; nor does anything the core sent the
/// window on its own.
#[test]
fn a_session_that_sends_a_key_writes_it_nowhere() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = app(dir.path());
    run.invoke(
        "keys_save",
        json!({ "provider": "openai_compatible", "key": PLAIN_KEY }),
    )
    .unwrap();
    run.invoke(
        "keys_save",
        json!({ "provider": "anthropic", "key": SHAPED_KEY }),
    )
    .unwrap();
    let project = dir.path().join("plate");
    run.invoke(
        "project_create",
        json!({ "folder": project.to_str().unwrap() }),
    )
    .unwrap();
    let (url, heads) = quoting_server();
    run.invoke(
        "model_set",
        json!({ "provider": "openai_compatible", "model": "qwen3:8b", "base_url": url }),
    )
    .unwrap();

    let reply = run.ask("How thick is the plate?");
    assert_eq!(reply["state"], "failed", "{reply}");
    let error = reply["error"].to_string();
    assert!(error.contains("Incorrect API key"), "{error}");
    assert!(!error.contains(PLAIN_KEY), "{error}");
    // The key was sent: the scan below looks for a key that was in use.
    let sent: Vec<String> = heads.try_iter().collect();
    assert!(
        sent.iter()
            .any(|h| h.starts_with("POST /v1/chat/completions ") && h.contains(PLAIN_KEY)),
        "{sent:#?}"
    );

    let revision = run.slices()["project"]["revision"].clone();
    let edited = run
        .invoke(
            "edit_call",
            json!({ "tool": "set_parameter", "input": { "name": "base_t", "value": "4 mm" },
                    "label": "Hand edit", "based_on": revision }),
        )
        .unwrap();
    assert_eq!(edited["result"]["ok"], true, "{edited}");
    let window = run.sent_to_window();
    // The user pastes a key into a message. The window shows what they
    // typed; the conversation's file does not keep it (D-11).
    let typed = format!("Does the provider take my key {SHAPED_KEY}?");
    assert_eq!(run.ask(&typed)["state"], "failed");
    let shown = run.slices();
    assert_eq!(shown["chats"]["save_error"], Value::Null, "{shown}");
    run.invoke("project_close", json!({})).unwrap();
    // The app closes: on Windows nobody can read the mark of a running one.
    run.app.state::<Shell>().problems.finish_run();

    let mut files = Vec::new();
    collect(dir.path(), &mut files);
    let names: Vec<String> = files
        .iter()
        .map(|f| f.strip_prefix(dir.path()).unwrap().display().to_string())
        .collect();
    // The scan reads what the session wrote: the settings, the library,
    // the project with its agent log, and the app's own logs.
    for wrote in ["settings.json", "project.toml", "errors.log", "calls.log"] {
        assert!(names.iter().any(|n| n.ends_with(wrote)), "{names:?}");
    }
    assert!(names.iter().any(|n| n.starts_with("data")), "{names:?}");
    assert!(names.iter().any(|n| n.contains("agent")), "{names:?}");
    let chat = files
        .iter()
        .find(|f| {
            f.parent()
                .is_some_and(|dir| dir.ends_with("logs/agent/chats"))
        })
        .expect("the conversation has a file");
    let chat = std::fs::read_to_string(chat).unwrap();
    assert!(chat.contains("How thick is the plate?"), "{chat}");
    assert!(
        chat.contains("Does the provider take my key [redacted]?"),
        "{chat}"
    );
    for file in &files {
        let bytes = std::fs::read(file).unwrap();
        for key in [PLAIN_KEY, SHAPED_KEY] {
            assert!(
                !contains(&bytes, key.as_bytes()),
                "{} holds a key",
                file.display()
            );
        }
        let text = String::from_utf8_lossy(&bytes);
        assert_eq!(
            credentials(&text),
            Vec::<String>::new(),
            "{}",
            file.display()
        );
    }
    for key in [PLAIN_KEY, SHAPED_KEY] {
        assert!(!window.contains(key), "the window was sent a key");
    }
}

/// The texts of a zip file, by their names.
fn unzipped(file: &Path) -> Vec<(String, String)> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(file).unwrap()).unwrap();
    (0..zip.len())
        .map(|n| {
            let mut entry = zip.by_index(n).unwrap();
            let mut text = String::new();
            entry.read_to_string(&mut text).unwrap();
            (entry.name().unwrap().into_owned(), text)
        })
        .collect()
}

/// AC-24 (NF-13, F-121): a session with two saved keys, a project below the
/// user's own folder and a conversation, in which keys, a printer's code and
/// paths get into errors, a tool call, the worker's log and the project's
/// files. The report that comes of it, with the project, holds none of them,
/// nothing anybody said, and nothing the window did not show.
#[test]
fn a_problem_report_holds_no_key_no_name_no_code_and_nothing_said() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = app(dir.path());
    for (provider, key) in [("openai_compatible", PLAIN_KEY), ("anthropic", SHAPED_KEY)] {
        run.invoke("keys_save", json!({ "provider": provider, "key": key }))
            .unwrap();
    }
    let project = dir.path().join(USER).join("F1 for Eva").join("plate");
    std::fs::create_dir_all(project.parent().unwrap()).unwrap();
    let folder = project.to_str().unwrap();
    run.invoke("project_create", json!({ "folder": folder }))
        .unwrap();
    let (url, _heads) = quoting_server();
    run.invoke(
        "model_set",
        json!({ "provider": "openai_compatible", "model": "qwen3:8b", "base_url": url }),
    )
    .unwrap();
    // The provider quotes the key in its refusal.
    let said = "Please make a bracket for my grandmother";
    assert_eq!(run.ask(said)["state"], "failed");
    // The window's errors: from the user's folder, with a key, with a code.
    for text in [
        format!("cannot read {folder}/parts/plate.feat.json"),
        format!(r"cannot read C:\Users\{USER}\F1 for Eva\motor.step: denied"),
        format!(r"D:\{USER}\Gift for Eva is not a project: it has no project.toml"),
        format!(r"cannot read \\?\UNC\nas\Eva's parts\{USER}\motor.step"),
        format!("the key {PLAIN_KEY} was refused, and {SHAPED_KEY} too"),
        format!("access code {ACCESS_CODE} was refused"),
        format!("byte 5 is not a char boundary; it is inside \"{said}\""),
    ] {
        run.invoke("problem_note", json!({ "text": text })).unwrap();
    }
    // A tool call with a sentence, and one that fails on a wrong field.
    let revision = run.slices()["project"]["revision"].clone();
    for input in [
        json!({ "name": "base_t", "value": "4 mm" }),
        json!({ "name": "base_t", "value": said }),
        json!({ "name": "base_t", "access_code": ACCESS_CODE, "note": said }),
    ] {
        let _ = run.invoke(
            "edit_call",
            json!({ "tool": "set_parameter", "input": input,
                    "label": said, "based_on": revision }),
        );
    }
    // What a worker and another program may write.
    for (log, code) in [
        ("geometry.log", "blends.py\", line 41, in fillet"),
        ("geometry-checks.log", "printing.py\", line 7, in check"),
    ] {
        std::fs::write(
            dir.path().join("logs").join(log),
            format!(
                "Traceback (most recent call last):\n  File \"{folder}/acw_geometry/{code}\n\
                 OSError: {folder}/mesh.bin, key {PLAIN_KEY}\n"
            ),
        )
        .unwrap();
    }
    std::fs::write(
        project.join("notes.md"),
        format!(
            "Printer access code: {ACCESS_CODE}\nZugangscode: {ACCESS_CODE}\n\
             {{\\\"access_code\\\": \\\"{ACCESS_CODE}\\\"}}\nKey {SHAPED_KEY}\nFrom {folder}\n"
        ),
    )
    .unwrap();

    let reports = run.app.state::<Reports>();
    let view =
        tauri::async_runtime::block_on(reports.prepare(run.app.handle(), WindowInfo::default()))
            .unwrap();
    assert!(view.keys_checked);
    let target = dir.path().join("report.zip");
    reports.save(&target, true).unwrap();
    let files = unzipped(&target);
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    for name in [
        "problem.txt",
        "errors.txt",
        "calls.txt",
        "geometry.txt",
        "project/project.toml",
        "project/notes.md",
    ] {
        assert!(names.contains(&name), "{names:?}");
    }
    assert!(!names.iter().any(|name| name.contains("logs")), "{names:?}");
    for (name, text) in &files {
        for private in [
            PLAIN_KEY,
            SHAPED_KEY,
            USER,
            ACCESS_CODE,
            "Eva",
            "grandmother",
        ] {
            assert!(!text.contains(private), "{private} is in {name}: {text}");
        }
        assert_eq!(credentials(text), Vec::<String>::new(), "{name}");
    }
    // What the window showed is what is in the file, and nothing else is.
    for file in &view.files {
        assert!(files.contains(&(file.name.clone(), file.text.clone())));
    }
    let mut shown: Vec<String> = view.files.iter().map(|file| file.name.clone()).collect();
    let listed = &view.project.as_ref().unwrap().files;
    shown.extend(listed.iter().map(|name| format!("project/{name}")));
    assert_eq!(names, shown);
    // What helps to find the bug is still there.
    let text = |name: &str| &files.iter().find(|(n, _)| n == name).unwrap().1;
    for (name, kept) in [
        ("errors.txt", "window: cannot read [path]/plate.feat.json"),
        ("errors.txt", "window: [path] is not a project: it has no "),
        ("errors.txt", "window: access code [redacted] was refused"),
        ("errors.txt", "the model's reply failed: "),
        (
            "geometry.txt",
            "acw_geometry/blends.py\", line 41, in fillet",
        ),
        (
            "geometry.txt",
            "\nThe worker of the print checks:\nTraceback",
        ),
        (
            "geometry.txt",
            "acw_geometry/printing.py\", line 7, in check",
        ),
        ("calls.txt", "\"did\":\"set_parameter@1\""),
        ("calls.txt", "\"value\":\"4 mm\""),
        ("problem.txt", "0 parts, 0 features, 1 parameters"),
    ] {
        assert!(
            text(name).contains(kept),
            "no {kept} in {name}: {}",
            text(name)
        );
    }

    // Without the project, no file of it comes along.
    reports.save(&target, false).unwrap();
    assert!(
        !unzipped(&target)
            .iter()
            .any(|(name, _)| name.starts_with("project/"))
    );
}

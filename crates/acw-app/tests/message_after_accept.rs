//! A message right after Accept, while the accepted part's print checks run
//! in the real geometry worker (ACW-191, NF-05). The message starts at once,
//! the checks go on beside it, and what they show is the part as it is, also
//! when it changed while they ran.
//!
//! The worker runs behind a small wrapper that holds its print checks, and
//! the query that measures the ways to lay a part down, as long as a file
//! exists, a minute at most: a large part's checks take about that long.
//!
//! The tests need the worker's Python in `ACW_PYTHON`, as those of
//! `workflow.rs` do.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]
// The test prints what it measured to its own output; the app's lines
// pass the redaction filter (NF-13, crates/acw-app/clippy.toml).
#![allow(clippy::disallowed_macros)]

mod window;

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use acw_gateway::testing::{Script, Scripted};
use serde_json::{Value, json};
use tauri::Listener;
use window::Run;

/// How long the test waits for what the kernel's first load may hold up.
const PATIENCE: Duration = Duration::from_secs(180);

/// How long a message may wait to start after Accept (ACW-191, "Done
/// when").
const AT_ONCE: Duration = Duration::from_secs(1);

/// How long the worker holds a check at most, in seconds.
const A_MINUTE: u64 = 60;

/// The checks of the geometry worker, which wait while a file exists.
struct Held {
    gate: PathBuf,
    asked: PathBuf,
}

impl Held {
    fn new(dir: &Path) -> Self {
        let held = Self {
            gate: dir.join("checks-wait"),
            asked: dir.join("checks-asked"),
        };
        std::fs::write(&held.gate, "").unwrap();
        held
    }

    /// The worker's program: the real worker, whose checks wait. Each one
    /// writes a line first: the method and how thick the wall is.
    fn worker(&self) -> String {
        let text = |path: &Path| serde_json::to_string(path.to_str().unwrap()).unwrap();
        format!(
            r#"
import pathlib, sys, time
import acw_geometry.server as server

def held(name, method):
    def call(id_, params, kernel):
        what = (params.get("measure") or {{}}).get("what")
        if name == "check" or what == "orientations":
            sides = [e["line"]["from_mm"][1] for e in params["features"][0]["entities"]]
            with pathlib.Path({asked}).open("a") as asked:
                asked.write(f"{{name}} {{max(sides) - min(sides):g}}\n")
            ends = time.monotonic() + {A_MINUTE}
            while pathlib.Path({gate}).exists() and time.monotonic() < ends:
                time.sleep(0.02)
        return method(id_, params, kernel)
    return call

server.printability = held("check", server.printability)
server.measure = held("ways", server.measure)
sys.exit(server.main())
"#,
            asked = text(&self.asked),
            gate = text(&self.gate),
        )
    }

    fn let_go(&self) {
        std::fs::remove_file(&self.gate).unwrap();
    }

    /// What the worker was asked so far, a line each.
    fn asked(&self) -> Vec<String> {
        let text = std::fs::read_to_string(&self.asked).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }
}

/// Waits until `done` answers, and fails with `what` after [`PATIENCE`].
fn until<T>(what: &str, mut done: impl FnMut() -> Option<T>) -> T {
    let began = Instant::now();
    loop {
        if let Some(answer) = done() {
            return answer;
        }
        assert!(began.elapsed() < PATIENCE, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The checks of the part `wall`, as the issues panel shows them.
fn checks(run: &Run) -> Value {
    run.slices()["checks"][0].clone()
}

/// The status of its thinnest wall, once every check has its result and the
/// ways to lie on the plate are scored.
fn wall(run: &Run) -> Option<(String, f64)> {
    let checks = checks(run);
    if checks["state"] != "checked" || checks["orientation"]["scoring"] != false {
        return None;
    }
    let results = checks["results"].as_array().unwrap();
    let wall = results.iter().find(|r| r["check"] == "min_wall");
    let wall = wall.unwrap_or_else(|| panic!("no wall: {checks}"));
    Some((
        wall["status"].as_str().unwrap().to_owned(),
        wall["value_mm"].as_f64().unwrap_or(f64::NAN),
    ))
}

/// The app with a project, and a build of the assistant accepted in it: a
/// wall `thick` mm thick, whose print checks wait in the worker.
fn accepted(dir: &Path, thick: f64) -> (Run, Held, Arc<Scripted>, mpsc::Receiver<Value>) {
    let held = Held::new(dir);
    let plan = json!({
        "summary": "A wall that stands on the plate",
        "steps": ["The wall"],
        "assertions": [{ "id": "tall", "kind": "size", "part": "wall", "axis": "Z",
                         "min_mm": 19.9, "max_mm": 20.1 }]
    });
    let outline = json!({
        "part": "wall", "id": "outline", "intent": "The wall's outline", "on": { "plane": "XY" },
        "entities": [{ "id": "r", "rect": { "centre_mm": [0, 0], "length_mm": 40, "width_mm": thick } }]
    });
    let body = json!({ "part": "wall", "id": "body", "intent": "The wall", "profile": "outline",
                       "distance_mm": 20, "operation": "new" });
    let model = Arc::new(Scripted::new(
        "scripted model",
        [
            Script::reply(&["Here is the plan."]).calling("submit_plan", plan),
            Script::reply(&["Building the wall."])
                .calling("create_part", json!({ "part": "wall" }))
                .calling("add_sketch", outline)
                .calling("add_extrude", body),
            Script::reply(&["The wall is built."]),
            // It looks at the pictures and leaves the wall as it is.
            Script::reply(&["A plain wall."]),
        ],
    ));
    let worker = held.worker();
    let run = window::start_with(dir, Some(model.clone()), |spec| {
        spec.args.splice(1..3, ["-c".to_owned(), worker]);
    });
    let (tx, chats) = mpsc::channel();
    run.app.listen("state:patch", move |event| {
        let patch: Value = serde_json::from_str(event.payload()).unwrap();
        if !patch["set"]["chat"].is_null() {
            let _ = tx.send(patch["set"]["chat"].clone());
        }
    });
    let waits_for = |what: &str| loop {
        let chat = chats.recv_timeout(PATIENCE).unwrap();
        if chat["waiting"] == what {
            break chat;
        }
        assert_ne!(
            chat["messages"].as_array().unwrap().last().unwrap()["state"],
            "failed",
            "{chat}"
        );
    };
    run.invoke("chat_send", json!({ "text": "Make a wall." }))
        .unwrap();
    let planned = waits_for("approval");
    let reply = planned["plans"][0]["reply"].clone();
    run.invoke("chat_approve", json!({ "plan": reply, "edited": null }))
        .unwrap();
    waits_for("review");
    assert_eq!(held.asked(), [""; 0], "no check runs before Accept");
    run.invoke("chat_accept", json!({ "label": "Assistant: wall" }))
        .unwrap();
    until("the accepted part is not checked", || {
        (!held.asked().is_empty()).then_some(())
    });
    while chats.try_recv().is_ok() {}
    (run, held, model, chats)
}

/// The reply that ends next.
fn reply(chats: &mpsc::Receiver<Value>) -> Value {
    loop {
        let chat = chats.recv_timeout(PATIENCE).unwrap();
        let last = chat["messages"].as_array().unwrap().last().unwrap().clone();
        if last["role"] == "assistant" && chat["turn"].is_null() {
            return last;
        }
    }
}

/// ACW-191, "Done when": the next message starts within a second after
/// Accept, and the checks still finish.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_message_after_accept_starts_while_the_part_is_checked() {
    let dir = tempfile::tempdir().unwrap();
    let (run, held, model, chats) = accepted(dir.path(), 0.6);
    assert_eq!(checks(&run)["state"], "checking");

    model.push(Script::reply(&["It is 0.6 mm thick."]));
    let sent = Instant::now();
    run.invoke("chat_send", json!({ "text": "How thick is it?" }))
        .unwrap();
    let took = sent.elapsed();
    println!(
        "ACW-191: the message started after {:.0} ms, with the checks in the worker",
        took.as_secs_f64() * 1000.0
    );
    assert!(took < AT_ONCE, "{took:?}");
    // The whole reply comes while they run.
    assert_eq!(reply(&chats)["text"], "It is 0.6 mm thick.");
    assert_eq!(checks(&run)["state"], "checking");
    assert_eq!(held.asked().len(), 1);

    held.let_go();
    let (status, thick) = until("the checks do not finish", || wall(&run));
    assert_eq!(status, "warn");
    assert!((thick - 0.6).abs() < 1e-6, "{thick}");
    assert_eq!(held.asked(), ["check 0.6", "ways 0.6"]);
    run.stop();
}

/// ACW-191, "Done when": the checks show the part as it is, never an older
/// version. An edit does not wait for the checks either; they stop and
/// start again for the part as it is now.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn an_edit_during_the_checks_starts_them_again_for_the_part_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let (run, held, _model, _chats) = accepted(dir.path(), 0.6);
    let edited = Instant::now();
    run.edit(
        "edit_sketch",
        json!({ "part": "wall", "id": "outline", "upsert": [
            { "id": "r", "rect": { "centre_mm": [0, 0], "length_mm": 40, "width_mm": 3 } }] }),
    );
    let took = edited.elapsed();
    println!(
        "ACW-191: the edit took {:.0} ms",
        took.as_secs_f64() * 1000.0
    );
    assert!(took < Duration::from_secs(5), "{took:?}");

    until("the thicker wall is not checked", || {
        (held.asked() == ["check 0.6", "check 3"]).then_some(())
    });
    assert_eq!(checks(&run)["state"], "checking");
    held.let_go();
    let (status, thick) = until("the checks do not finish", || wall(&run));
    assert_eq!(status, "pass", "{thick}");
    assert_eq!(held.asked(), ["check 0.6", "check 3", "ways 3"]);
    run.stop();
}

/// The app ends at once while a check runs, and the worker with it: a
/// kernel call that went on would keep a process alive after the app.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_app_ends_while_a_check_runs() {
    let dir = tempfile::tempdir().unwrap();
    let (run, held, _model, _chats) = accepted(dir.path(), 0.6);
    let ended = Instant::now();
    run.close_for_good();
    assert!(
        ended.elapsed() < Duration::from_secs(5),
        "{:?}",
        ended.elapsed()
    );
    // Nobody listens to the check any more.
    held.let_go();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(held.asked(), ["check 0.6"]);
    run.stop();
}

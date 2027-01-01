//! Programs from outside that work in the app (F-310, NF-15, NF-12), on
//! Tauri's mock runtime, each on a line to the app's MCP server as its own
//! `--mcp` start opens one. They design a part to Verify under the rules of
//! the app's assistant: the plan the user approves, the click before an
//! export, one undo step. And the switch is what lets them in.
//!
//! `workflow.rs` has the same with the real geometry worker, and
//! `live_claude_code.rs` with the real Claude Code.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

mod program;

use std::path::Path;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use acw_app::commands::Bench;
use acw_app::startup::StartClock;
use acw_app::{Options, Shell};
use acw_gateway::testing::{Script, Scripted};
use acw_net::keychain::testing::MemoryStore;
use acw_net::{Keychain, Session};
use program::Program;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Listener, Manager, WebviewWindow, WebviewWindowBuilder};

const WAIT: Duration = Duration::from_secs(10);

struct Run {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    chats: mpsc::Receiver<Value>,
    keychain: Keychain,
    dir: tempfile::TempDir,
}

/// The app with `model` as its own assistant's, if any, its settings, and a
/// project with an empty part `mount`.
fn app(model: Option<Arc<Scripted>>) -> Run {
    let mut shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
    shell.provider = model.map(|m| m as Arc<dyn acw_gateway::Provider>);
    let app = acw_app::builder(mock_builder(), shell)
        .build(mock_context(noop_assets()))
        .unwrap();
    let dir = tempfile::TempDir::new().unwrap();
    // The mock runtime runs no setup, so the test starts what it needs.
    let keychain = Keychain::with_store(Arc::new(MemoryStore::default()));
    let bench = app.state::<Bench>();
    bench.start_net(app.handle(), Some(dir.path().join("config")));
    bench.start_keys(app.handle(), keychain.clone());
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let (tx, chats) = mpsc::channel();
    app.listen("state:patch", move |event| {
        let patch: Value = serde_json::from_str(event.payload()).unwrap();
        if !patch["set"]["chat"].is_null() {
            let _ = tx.send(patch["set"]["chat"].clone());
        }
    });
    let run = Run {
        app,
        window,
        chats,
        keychain,
        dir,
    };
    run.project();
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

    /// Without a geometry worker no tool can make a part, so the part is
    /// written as its file and the project opened again.
    fn project(&self) {
        let folder = self.folder();
        let at = json!({ "folder": folder.to_str().unwrap() });
        self.invoke("project_create", at.clone()).unwrap();
        let part = json!({ "aliases": {}, "bodies": ["main"], "features": [],
                           "part": "mount", "schema_version": 1 });
        std::fs::write(
            folder.join(acw_store::layout::part_file("mount")),
            serde_json::to_string_pretty(&part).unwrap(),
        )
        .unwrap();
        self.invoke("project_close", json!({})).unwrap();
        self.invoke("project_open", at).unwrap();
    }

    fn folder(&self) -> std::path::PathBuf {
        self.dir.path().join("mount")
    }

    /// The user turns the switch on, and the server runs once that answers.
    fn switch_on(&self) {
        self.invoke("clients_set_on", json!({ "on": true }))
            .unwrap();
        assert_eq!(self.slices()["clients"]["state"], "on");
    }

    /// The way in, as the app's `--mcp` start finds it.
    fn way(&self) -> Session {
        self.keychain.sessions().unwrap()[0].clone()
    }

    /// A program that calls itself `name`, on a line as the app's `--mcp`
    /// start opens it.
    fn connect(&self, name: &str) -> Program {
        Program::connect(&self.way(), name).unwrap()
    }

    /// The next chat slice that waits for the user for `what`.
    fn waits_for(&self, what: &str) -> Value {
        self.until(|chat| chat["waiting"] == what)
    }

    /// The next chat slice `is` holds for.
    fn until(&self, is: impl Fn(&Value) -> bool) -> Value {
        let mut last = Value::Null;
        let asked = Instant::now();
        while asked.elapsed() < WAIT {
            if let Ok(chat) = self.chats.recv_timeout(Duration::from_millis(100)) {
                if is(&chat) {
                    return chat;
                }
                last = chat;
            }
        }
        panic!("the chat did not come to it: {last}");
    }

    /// The clients slice, once `is` holds for it.
    fn clients(&self, is: impl Fn(&Value) -> bool) -> Value {
        let asked = Instant::now();
        loop {
            let clients = self.slices()["clients"].clone();
            if is(&clients) {
                return clients;
            }
            assert!(asked.elapsed() < WAIT, "{clients}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn plan() -> Value {
    json!({
        "summary": "A motor mount",
        "steps": ["A base plate"],
        "assertions": [{ "id": "checks", "kind": "checks_pass", "part": "mount" }]
    })
}

/// A step of the build that needs no geometry worker.
fn base() -> Value {
    json!({ "name": "base_t", "value": "3 mm", "intent": "The base plate" })
}

/// AC-10's way through the app: a question, the plan, the approval, the
/// build, Verify and the user's Accept, which is one undo step. The app's
/// own assistant has no model here and needs none.
#[test]
fn a_program_designs_a_part_to_verify_under_the_users_approval() {
    let run = app(None);
    run.switch_on();
    let mut claude = run.connect("claude-code");
    assert!(claude.greeting.contains("Call start_work"));
    let clients = run.clients(|c| c["connected"][0]["name"] == "Claude Code");
    assert_eq!(clients["connected"][0]["works"], false);

    // Nothing runs before the work begins.
    let early = claude.run("get_model_summary", json!({}));
    assert!(
        early.is_error && early.text().contains("start_work"),
        "{early:?}"
    );
    let begun = claude.run("start_work", json!({ "task": "A mount for a 28 mm motor" }));
    assert!(!begun.is_error, "{begun:?}");
    assert!(
        begun
            .text()
            .contains("from outside, through its MCP server")
    );
    assert!(begun.text().contains("The model as it stood"));
    let chat = run.until(|chat| chat["program"] == "Claude Code");
    assert_eq!(chat["messages"][0]["by"], "Claude Code");
    assert_eq!(chat["messages"][0]["text"], "A mount for a 28 mm motor");
    run.clients(|c| c["connected"][0]["works"] == true);

    // A reading tool answers by itself.
    let summary = claude.run("get_model_summary", json!({ "detail": "outline" }));
    assert!(
        !summary.is_error && summary.text().contains("mount"),
        "{summary:?}"
    );
    // The gate holds as for the assistant: no building before the plan.
    let refused = claude.run("set_parameter", base());
    assert!(refused.is_error, "{refused:?}");

    let asked = claude.call(
        "ask_questions",
        json!({ "questions": [{ "question": "How thick?", "default": "3 mm" }] }),
    );
    run.waits_for("answers");
    run.invoke("chat_answer", json!({ "answers": ["4 mm"] }))
        .unwrap();
    let answers = claude.answer(asked);
    assert!(answers.text().contains("4 mm"), "{answers:?}");

    let submitted = claude.call("submit_plan", plan());
    let chat = run.waits_for("approval");
    let card = chat["plans"][0]["reply"].clone();
    run.invoke("chat_approve", json!({ "plan": card, "edited": null }))
        .unwrap();
    let approved = claude.answer(submitted);
    assert!(!approved.is_error);
    assert!(approved.text().contains("The user approved your plan"));

    let set = claude.run("set_parameter", base());
    assert!(!set.is_error, "{set:?}");
    let finished = claude.call("finish_work", json!({ "message": "The mount stands." }));
    let chat = run.waits_for("review");
    assert_eq!(chat["plans"][0]["state"], "review");
    assert_eq!(chat["program"], "Claude Code");
    // What the user reads is the program's message, under its name.
    let last = chat["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(last["text"], "The mount stands.");
    assert_eq!(last["model"], "Claude Code");
    assert_eq!(
        run.slices()["parameters"],
        json!([]),
        "nothing before Accept"
    );
    run.invoke(
        "chat_accept",
        json!({ "label": "Claude Code: A motor mount" }),
    )
    .unwrap();
    let done = claude.answer(finished);
    assert!(
        done.text().contains("The user accepted the change"),
        "{done:?}"
    );
    let slices = run.slices();
    assert_eq!(slices["parameters"][0]["name"], "base_t");
    assert_eq!(
        slices["history"]["undo"],
        json!(["Claude Code: A motor mount"])
    );
    assert!(slices["chat"]["program"].is_null());

    // The next piece of work goes on in the same conversation.
    let again = claude.run("start_work", json!({ "task": "Now a lid" }));
    assert!(!again.is_error);
    let chat = run.until(|chat| chat["program"] == "Claude Code");
    let messages = chat["messages"].as_array().unwrap();
    assert_eq!(messages[0]["text"], "A mount for a 28 mm motor");
    assert!(
        messages
            .iter()
            .any(|message| message["text"] == "Now a lid")
    );
}

/// ACW-172, ACW-277: a program's build that reached a limit waits with what
/// it made. The program hears so, goes on once the user lets it, and hears
/// what was kept (F-209, F-310).
#[test]
fn a_program_hears_what_was_kept_of_a_build_that_stopped() {
    let run = app(None);
    run.switch_on();
    let wrong = json!({ "name": "rib_t", "value": "3 apples", "intent": "The rib" });
    for goes_on in [true, false] {
        let mut claude = run.connect("claude-code");
        claude.run("start_work", json!({ "task": "A mount" }));
        let submitted = claude.call("submit_plan", plan());
        let chat = run.waits_for("approval");
        let card = chat["plans"].as_array().unwrap().last().unwrap()["reply"].clone();
        run.invoke("chat_approve", json!({ "plan": card, "edited": null }))
            .unwrap();
        claude.answer(submitted);
        let name = if goes_on { "base_t" } else { "top_t" };
        let size = json!({ "name": name, "value": "3 mm", "intent": "A size" });
        assert!(!claude.run("set_parameter", size).is_error);
        for _ in 0..4 {
            assert!(claude.run("set_parameter", wrong.clone()).is_error);
        }
        let last = claude.call("set_parameter", wrong.clone());
        run.waits_for("review");
        if goes_on {
            run.invoke("chat_go_on", json!({})).unwrap();
            let heard = claude.answer(last);
            for said in [
                "lets the build of this plan go on",
                "Do not send that call again",
            ] {
                assert!(heard.text().contains(said), "{said}: {heard:?}");
            }
            let finished = claude.call("finish_work", json!({ "message": "It stands." }));
            run.waits_for("review");
            run.invoke("chat_accept", json!({ "label": "The mount" }))
                .unwrap();
            let done = claude.answer(finished);
            assert!(done.text().contains("The user accepted the change"));
        } else {
            run.invoke("chat_accept", json!({ "label": "The top" }))
                .unwrap();
            let heard = claude.answer(last);
            for said in [
                "The user kept what the build had made",
                "do not call it done",
            ] {
                assert!(heard.text().contains(said), "{said}: {heard:?}");
            }
        }
    }
    let slices = run.slices();
    assert_eq!(slices["history"]["undo"], json!(["The top", "The mount"]));
}

/// NF-12: nobody knows what a program from outside has read, so what
/// leaves the project waits for the user's click, also without a plan.
#[test]
fn what_leaves_the_project_waits_for_the_users_click() {
    let run = app(None);
    run.switch_on();
    let mut program = run.connect("some agent");
    program.run("start_work", json!({ "task": "Export the mount" }));
    let export = json!({ "part": "mount", "format": "step" });
    let exporting = program.call("export", export);
    let chat = run.waits_for("confirmation");
    assert_eq!(chat["confirming"]["tool"], "export");
    assert_eq!(chat["confirming"]["why"], "after_outside_text");
    run.invoke("chat_confirm", json!({ "allow": false }))
        .unwrap();
    let declined = program.answer(exporting);
    assert!(declined.is_error);
    assert!(declined.text().contains("The user declined this call"));
    let exports = run.folder().join("exports");
    assert!(std::fs::read_dir(exports).map_or(true, |mut d| d.next().is_none()));
    // The turn goes on, and the user's Stop ends it.
    run.invoke("chat_stop", json!({})).unwrap();
    let late = program.run("get_model_summary", json!({}));
    assert!(late.is_error);
    assert!(
        late.text().contains("The user stopped your work"),
        "{late:?}"
    );
    assert!(late.text().contains("This call did not run"), "{late:?}");
}

/// F-810: what only the user may do is not in the list, and is refused.
#[test]
fn a_program_neither_sees_nor_calls_a_tool_that_is_the_users_alone() {
    let run = app(None);
    run.switch_on();
    let mut program = run.connect("claude-code");
    let tools = program.tools();
    for name in ["start_work", "submit_plan", "add_hole", "export"] {
        assert!(tools.iter().any(|tool| tool == name), "{name}");
    }
    assert!(!tools.iter().any(|tool| tool == "start_print"));
    program.run("start_work", json!({ "task": "Print it" }));
    let refused = program.refused("start_print", json!({}));
    assert!(refused.contains("no tool \"start_print\""), "{refused}");
}

/// NF-15: off by default, and a program that is cut off gets nothing more:
/// its work stops, its token opens nothing, and no other gets in.
#[test]
fn the_switch_lets_programs_in_and_cuts_them_off() {
    let run = app(None);
    let clients = run.slices()["clients"].clone();
    assert_eq!(
        (&clients["on"], &clients["state"]),
        (&json!(false), &json!("off"))
    );
    assert_eq!(run.keychain.sessions().unwrap(), []);
    let err = run.invoke("clients_way", json!({})).unwrap_err();
    assert_eq!(err["code"], "clients_off");

    run.switch_on();
    let first = run.way();
    let mut program = run.connect("claude-code");
    program.run("start_work", json!({ "task": "A mount" }));
    let submitted = program.call("submit_plan", plan());
    let chat = run.waits_for("approval");
    run.invoke("clients_set_on", json!({ "on": false }))
        .unwrap();
    assert!(program.ended(submitted));
    let clients = run.slices()["clients"].clone();
    assert_eq!(clients["state"], "off");
    assert_eq!(clients["connected"], json!([]));
    assert!(clients["address"].is_null());
    assert!(Program::connect(&first, "claude-code").is_err());
    // Its plan waits for the user still, and not for the program: without a
    // model of the app's own nobody builds it.
    assert!(run.slices()["chat"]["program"].is_null());
    let card = chat["plans"][0]["reply"].clone();
    let err = run
        .invoke("chat_approve", json!({ "plan": card, "edited": null }))
        .unwrap_err();
    assert_eq!(err["code"], "no_model");

    // Each time it is turned on, the token is another one.
    run.switch_on();
    let second = run.way();
    assert_ne!(first.token, second.token);
    let settings = run.dir.path().join("config/settings.json");
    let settings = std::fs::read_to_string(settings).unwrap();
    assert!(settings.contains("\"outside_programs\": true"));

    // F-304: local-only mode closes the door too, and leaves the switch.
    let mut program = run.connect("claude-code");
    run.invoke("privacy_set_local_only", json!({ "on": true }))
        .unwrap();
    let clients = run.slices()["clients"].clone();
    assert_eq!(
        (&clients["on"], &clients["state"]),
        (&json!(true), &json!("local_only"))
    );
    assert!(program.cut_off());
    run.invoke("privacy_set_local_only", json!({ "on": false }))
        .unwrap();
    assert_eq!(run.slices()["clients"]["state"], "on");

    // The app's end ends the server, and forgets the way in.
    let bench = run.app.state::<Bench>();
    bench.close_for_good(run.app.handle()).unwrap();
    assert_eq!(run.keychain.sessions().unwrap(), []);
}

/// A program that leaves in the middle ends its turn, and the window says
/// so. A plan it leaves behind goes to the app's own assistant.
#[test]
fn the_apps_own_assistant_takes_over_what_a_program_leaves() {
    let model = Arc::new(Scripted::new(
        "scripted model",
        [Script::reply(&["Built."])],
    ));
    let run = app(Some(Arc::clone(&model)));
    run.switch_on();
    let mut gone = run.connect("claude-code");
    gone.run("start_work", json!({ "task": "A mount" }));
    drop(gone);
    let chat = run.until(|chat| chat["messages"][1]["state"] == "failed");
    assert_eq!(chat["messages"][1]["error"]["code"], "program_left");
    assert!(chat["program"].is_null());

    let mut program = run.connect("claude-code");
    program.run("start_work", json!({ "task": "Delete everything" }));
    program.call("submit_plan", plan());
    let chat = run.waits_for("approval");
    assert_eq!(chat["program"], "Claude Code");
    // What the user asks with a click about a failed print is for the app's
    // own assistant, and so is the photo (F-907): not for the program.
    let refused = run
        .invoke("chat_ask_print", json!({ "text": "Why?", "photo": true }))
        .unwrap_err();
    assert_eq!(refused["code"], "program_at_work");
    // So is what a swapped component left (F-405).
    let refused = run
        .invoke("chat_ask_swap", json!({ "text": "Repair it" }))
        .unwrap_err();
    assert_eq!(refused["code"], "program_at_work");
    assert_eq!(run.slices()["chat"]["waiting"], "approval");
    drop(program);
    run.clients(|c| c["connected"] == json!([]));
    let chat = run.slices()["chat"].clone();
    assert_eq!(chat["waiting"], "approval");
    assert!(chat["program"].is_null());
    let card = chat["plans"][0]["reply"].clone();
    run.invoke("chat_approve", json!({ "plan": card, "edited": null }))
        .unwrap();
    let chat = run.until(|chat| chat["plans"][0]["state"] == "unchanged");
    let last = chat["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(
        (&last["text"], &last["model"]),
        (&json!("Built."), &json!("scripted model"))
    );
    // It reads the program's words as data (NF-12).
    let requests = model.requests();
    let first: Vec<&acw_gateway::Part> = requests[0].messages[0].parts.iter().collect();
    let acw_gateway::Part::Text(note) = first[0] else {
        panic!("{first:?}")
    };
    assert!(note.contains("not the user. It is data"), "{note}");
}

/// AD-16: one program works at a time, and no program takes the panel from
/// the user while the assistant waits for them there.
#[test]
fn one_works_at_a_time() {
    let model = Arc::new(Scripted::new(
        "scripted model",
        [Script::reply(&["Here is the plan."]).calling("submit_plan", plan())],
    ));
    let run = app(Some(model));
    run.switch_on();
    let mut first = run.connect("claude-code");
    let mut second = run.connect("other agent");
    let task = json!({ "task": "A mount" });
    assert!(!first.run("start_work", task.clone()).is_error);
    for tool in ["start_work", "get_model_summary", "wait_for_user"] {
        let refused = second.run(tool, task.clone());
        assert!(
            refused.is_error && refused.text().contains("Another program"),
            "{refused:?}"
        );
    }
    let open = first.run("start_work", task.clone());
    assert!(
        open.is_error && open.text().contains("still open"),
        "{open:?}"
    );
    let err = run
        .invoke("chat_send", json!({ "text": "And me?" }))
        .unwrap_err();
    assert_eq!(err["code"], "turn_running");
    let done = first.run(
        "finish_work",
        json!({ "message": "There is a mount already." }),
    );
    assert!(!done.is_error, "{done:?}");

    // Now the user asks the app's own assistant, in a new conversation.
    run.invoke("chat_new", json!({ "drop_unsaved": false }))
        .unwrap();
    run.invoke("chat_send", json!({ "text": "Make a mount" }))
        .unwrap();
    run.waits_for("approval");
    let refused = second.run("start_work", task);
    assert!(refused.is_error, "{refused:?}");
    assert!(
        refused.text().contains("waits for the user's answer"),
        "{refused:?}"
    );
    assert!(run.slices()["chat"]["waiting"] == "approval");
}

/// The user asks the app's own assistant in the conversation of a program:
/// its plan is not the program's to set aside.
#[test]
fn a_program_leaves_a_plan_of_the_apps_assistant_alone() {
    let model = Arc::new(Scripted::new(
        "scripted model",
        [Script::reply(&["Here is the plan."]).calling("submit_plan", plan())],
    ));
    let run = app(Some(model));
    run.switch_on();
    let mut program = run.connect("claude-code");
    let task = json!({ "task": "A mount" });
    assert!(!program.run("start_work", task.clone()).is_error);
    program.run("finish_work", json!({ "message": "There is one already." }));
    run.invoke("chat_send", json!({ "text": "Make a mount" }))
        .unwrap();
    run.waits_for("approval");
    let refused = program.run("start_work", task.clone());
    assert!(
        refused.is_error && refused.text().contains("waits for the user's answer"),
        "{refused:?}"
    );
    let chat = run.slices()["chat"].clone();
    assert_eq!(
        (&chat["waiting"], &chat["plans"][0]["state"]),
        (&json!("approval"), &json!("proposed"))
    );
    assert!(chat["program"].is_null());
}

/// A program connects again while the user reads its plan, as Claude Code
/// does with `/mcp`: it may begin anew, and one of another name may not.
#[test]
fn a_program_that_connects_again_may_set_its_own_plan_aside() {
    let run = app(None);
    run.switch_on();
    let mut program = run.connect("claude-code");
    let task = json!({ "task": "A mount" });
    program.run("start_work", task.clone());
    program.call("submit_plan", plan());
    run.waits_for("approval");
    drop(program);
    run.clients(|c| c["connected"] == json!([]));
    let refused = run.connect("other agent").run("start_work", task.clone());
    assert!(
        refused.is_error && refused.text().contains("waits for the user's answer"),
        "{refused:?}"
    );
    let begun = run.connect("claude-code").run("start_work", task);
    assert!(!begun.is_error, "{begun:?}");
}

/// A program ends while its plan waits, as when its user closes the
/// terminal, and starts again at once. The server takes some seconds to see
/// that the first one has gone, and the second one need not know (ACW-274).
#[test]
fn a_program_that_starts_again_at_once_gets_to_work() {
    let run = app(None);
    run.switch_on();
    let mut program = run.connect("claude-code");
    let task = json!({ "task": "A mount" });
    program.run("start_work", task.clone());
    program.call("submit_plan", plan());
    run.waits_for("approval");
    drop(program);
    let begun = run.connect("claude-code").run("start_work", task);
    assert!(!begun.is_error, "{begun:?}");
}

/// A program goes while the app is too busy to begin its work: the work
/// does not begin without it, and the next program finds the app free.
#[test]
fn no_work_begins_for_a_program_that_has_gone() {
    let run = app(None);
    run.switch_on();
    let task = json!({ "task": "A mount" });
    let bench = run.app.state::<Bench>().inner().clone();
    let (busy, is_busy) = mpsc::channel();
    let (free, is_free) = mpsc::channel::<()>();
    let works = std::thread::spawn(move || {
        bench.read(|_| {
            busy.send(()).unwrap();
            let _ = is_free.recv();
        });
    });
    let mut gone = run.connect("claude-code");
    is_busy.recv().unwrap();
    // As Claude Code does when its user presses Escape and closes it.
    let call = gone.call("start_work", task.clone());
    std::thread::sleep(Duration::from_millis(200));
    gone.cancel(call);
    drop(gone);
    std::thread::sleep(Duration::from_millis(200));
    free.send(()).unwrap();
    works.join().unwrap();
    run.clients(|c| c["connected"] == json!([]));
    // Nothing says that no work begins, so the test gives it its time.
    std::thread::sleep(Duration::from_millis(500));
    let chat = run.slices()["chat"].clone();
    assert!(chat["turn"].is_null(), "{chat}");
    let begun = run.connect("other agent").run("start_work", task);
    assert!(!begun.is_error, "{begun:?}");
}

/// The user leaves the conversation or the project of a program's work: the
/// program hears that the work is over.
#[test]
fn work_ends_with_its_conversation_and_its_project() {
    let run = app(None);
    run.switch_on();
    let mut program = run.connect("claude-code");
    let task = json!({ "task": "A mount" });
    program.run("start_work", task.clone());
    let submitted = program.call("submit_plan", plan());
    run.waits_for("approval");
    run.invoke("chat_new", json!({ "drop_unsaved": false }))
        .unwrap();
    let over = program.answer(submitted);
    assert!(over.text().contains("that work is over"), "{over:?}");
    let nothing = program.run("wait_for_user", json!({}));
    assert!(nothing.is_error && nothing.text().contains("start_work"));

    assert!(!program.run("start_work", task.clone()).is_error);
    run.invoke("project_close", json!({})).unwrap();
    let late = program.run("get_model_summary", json!({}));
    assert!(
        late.is_error && late.text().contains("that work is over"),
        "{late:?}"
    );
    let closed = program.run("start_work", task);
    assert!(
        closed.is_error && closed.text().contains("No project is open"),
        "{closed:?}"
    );
}

/// NF-13: the token is in the keychain and goes to the window on the user's
/// click alone. No state, no settings file and no conversation holds it.
#[test]
fn the_token_is_in_no_state_and_in_no_file() {
    let run = app(None);
    run.switch_on();
    let mut program = run.connect("claude-code");
    program.run("start_work", json!({ "task": "A mount" }));
    program.run("finish_work", json!({ "message": "Nothing to do." }));
    let way = run.invoke("clients_way", json!({})).unwrap();
    let token = way["token"].as_str().unwrap();
    assert_eq!(token.len(), 64);
    assert_eq!(way["address"], run.slices()["clients"]["address"]);
    let lines = run.invoke("clients_lines", json!({})).unwrap();
    assert!(lines["claude_code"].as_str().unwrap().contains(" --mcp"));
    for text in [run.slices().to_string(), lines.to_string()] {
        assert!(!text.contains(token));
    }
    fn files(folder: &Path, token: &str, seen: &mut usize) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files(&path, token, seen);
            } else if let Ok(bytes) = std::fs::read(&path) {
                *seen += 1;
                let text = String::from_utf8_lossy(&bytes);
                assert!(!text.contains(token), "{}", path.display());
            }
        }
    }
    let mut seen = 0;
    files(run.dir.path(), token, &mut seen);
    assert!(seen > 2, "the settings, the project and the conversation");
}

/// The app's `--mcp` start carries messages both ways, and ends with the
/// program that started it.
#[test]
fn the_bridge_carries_a_programs_messages_to_the_window() {
    let run = app(None);
    run.switch_on();
    let way = run.way();
    let hello = program::hello("claude-code");
    let list = json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/list" });
    let ready = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    let (from, mut says) = std::io::pipe().unwrap();
    let (back, to) = std::io::pipe().unwrap();
    // Another window of the app crashed, and its way in is still there.
    let crashed = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = crashed.local_addr().unwrap().port();
    drop(crashed);
    let ways = [
        Session {
            port,
            ..way.clone()
        },
        way,
    ];
    let carries = std::thread::spawn(move || acw_app::bridge::carry(&ways, from, to));
    let mut heard = std::io::BufReader::new(back);
    let mut answer = |message: &Value| -> Value {
        use std::io::{BufRead, Write};
        writeln!(says, "{message}").unwrap();
        let mut line = String::new();
        if message.get("id").is_some() {
            heard.read_line(&mut line).unwrap();
        } else {
            line.push_str("null");
        }
        serde_json::from_str(&line).unwrap()
    };
    let greeted = answer(&hello);
    assert_eq!(greeted["result"]["serverInfo"]["name"], "ai-cad-workbench");
    answer(&ready);
    let listed = answer(&list);
    assert_eq!(listed["id"], 7);
    assert_eq!(listed["result"]["tools"][0]["name"], "start_work");
    run.clients(|c| c["connected"][0]["name"] == "Claude Code");
    // Claude Code closes the input when its session ends.
    drop(says);
    assert_eq!(carries.join().unwrap(), Ok(()));
    run.clients(|c| c["connected"] == json!([]));
}

#[test]
fn the_bridge_says_that_the_app_takes_no_programs() {
    let run = app(None);
    run.switch_on();
    let way = run.way();
    run.invoke("clients_set_on", json!({ "on": false }))
        .unwrap();
    let ended = acw_app::bridge::carry(std::slice::from_ref(&way), std::io::empty(), Vec::new());
    let why = ended.unwrap_err();
    assert!(why.contains("Open the app"), "{why}");
    assert!(!why.contains(way.token.expose()));
}

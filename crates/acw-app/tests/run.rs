//! A run of several stages through Tauri IPC (F-215, F-205, ACW-239), on
//! Tauri's mock runtime with a scripted model: what the plan card offers, the
//! run's questions and stops, and the stages the user accepts one by one. A
//! run also waits again after the project was closed (ACW-251).
//!
//! The evaluation task `rover-built-alone` has one with the real geometry
//! worker (`acw-eval`, `tests/eval_tasks.rs`).

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use acw_app::commands::Bench;
use acw_app::startup::StartClock;
use acw_app::{Options, Shell};
use acw_gateway::testing::{Script, Scripted};
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Listener, Manager, WebviewWindow, WebviewWindowBuilder};

const WAIT: Duration = Duration::from_secs(10);

struct Session {
    window: WebviewWindow<MockRuntime>,
    chats: mpsc::Receiver<Value>,
    model: Arc<Scripted>,
    dir: tempfile::TempDir,
    _app: App<MockRuntime>,
}

/// The app with a model that answers `scripts`, and its settings in `dir`.
fn app_in(dir: tempfile::TempDir, scripts: Vec<Script>) -> Session {
    let model = Arc::new(Scripted::new("scripted model", scripts));
    let mut shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
    shell.provider = Some(Arc::clone(&model) as Arc<dyn acw_gateway::Provider>);
    let app = acw_app::builder(mock_builder(), shell)
        .build(mock_context(noop_assets()))
        .unwrap();
    // The mock runtime runs no setup, so the test starts what it needs.
    app.state::<Bench>()
        .start_net(app.handle(), Some(dir.path().join("config")));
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
    Session {
        window,
        chats,
        model,
        dir,
        _app: app,
    }
}

/// The app with a project of a trailer, which has an empty part for each
/// stage: without a geometry worker no tool can make one.
fn session(scripts: Vec<Script>) -> Session {
    let session = app_in(tempfile::TempDir::new().unwrap(), scripts);
    let at = json!({ "folder": session.folder().to_str().unwrap() });
    session.invoke("project_create", at).unwrap();
    for name in PARTS {
        let part = json!({ "aliases": {}, "bodies": ["main"], "features": [], "part": name,
                           "schema_version": 1 });
        std::fs::write(
            session.folder().join(acw_store::layout::part_file(name)),
            serde_json::to_string_pretty(&part).unwrap(),
        )
        .unwrap();
    }
    session.close();
    session.open();
    session
}

const PARTS: [&str; 3] = ["frame", "bed", "hitch"];

impl Session {
    fn folder(&self) -> PathBuf {
        self.dir.path().join("trailer")
    }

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

    fn close(&self) {
        self.invoke("project_close", json!({})).unwrap();
    }

    fn open(&self) {
        let at = json!({ "folder": self.folder().to_str().unwrap() });
        self.invoke("project_open", at).unwrap();
    }

    /// The files of runs that wait for the user.
    fn kept_runs(&self) -> usize {
        let runs = self.folder().join(".acw").join("runs");
        std::fs::read_dir(runs).map_or(0, |files| files.count())
    }

    /// Accepts the `stages` of the run that waits, each named after its part.
    fn accept(&self, stages: &[usize]) -> Result<Value, Value> {
        let stages: Vec<Value> = stages
            .iter()
            .map(|n| json!({ "stage": n, "label": format!("The {}", PARTS[*n]) }))
            .collect();
        self.invoke("chat_run_accept", json!({ "stages": stages }))
    }

    fn slices(&self) -> Value {
        self.invoke("project_snapshot", json!({})).unwrap()["slices"].clone()
    }

    /// The names of the parameters the project holds.
    fn parameters(&self) -> Vec<String> {
        let slices = self.slices();
        let all = slices["parameters"].as_array().unwrap();
        all.iter()
            .map(|one| one["name"].as_str().unwrap().to_string())
            .collect()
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
        panic!("the chat did not come to it: {last:#}");
    }

    /// Sends a request, and answers the chat with the plan card it brings.
    fn planned(&self) -> Value {
        while self.chats.try_recv().is_ok() {}
        self.invoke(
            "chat_send",
            json!({ "text": "Build a trailer for my car." }),
        )
        .unwrap();
        self.until(|chat| chat["turn"].is_null() && chat["waiting"] == "approval")
    }

    /// Approves the plan of `card` as a run within what the card offers, and
    /// answers the chat once nothing works any more.
    fn run(&self, card: &Value) -> Value {
        let args = json!({ "plan": card["reply"], "edited": null,
                           "limits": card["picks"]["limits"] });
        self.invoke("chat_run", args).unwrap();
        self.until(|chat| chat["turn"].is_null() && chat["waiting"] == "run")
    }
}

/// A plan of three stages, 40 calls in all: the bed stands on the frame, and
/// the hitch by itself.
fn plan() -> Value {
    let stage = |id: &str, builds: &str, needs: &[&str], calls: u32| json!({ "id": id, "builds": builds, "parts": [id], "needs": needs, "call_count": calls });
    json!({
        "summary": "A trailer for a model car",
        "steps": ["The frame", "The bed on it", "The hitch"],
        "assertions": [checks("frame")],
        "stages": [
            stage("frame", "The frame with its axle", &[], 14),
            stage("bed", "The bed on the frame", &["frame"], 14),
            stage("hitch", "The hitch for the car", &[], 12),
        ]
    })
}

/// An assertion that cannot be checked in this session, which has no
/// geometry worker to run the print checks (F-504).
fn checks(part: &str) -> Value {
    json!({ "id": format!("{part}_checks"), "kind": "checks_pass", "part": part })
}

/// The replies that plan and build one stage, with one step of it.
fn builds(part: &str, value: &str) -> [Script; 3] {
    let own = json!({ "summary": format!("The {part}"), "steps": ["All of it"],
                      "assertions": [checks(part)] });
    let step = json!({ "name": format!("{part}_length"), "value": value, "intent": "Its length" });
    [
        Script::reply(&["The plan of this stage."]).calling("submit_plan", own),
        Script::reply(&["Building."]).calling("set_parameter", step),
        Script::reply(&["Built."]),
    ]
}

fn submitting(plan: Value) -> Script {
    Script::reply(&["Here is the plan."]).calling("submit_plan", plan)
}

fn states(chat: &Value) -> Vec<&str> {
    let stages = chat["runs"][0]["stages"].as_array().unwrap();
    stages
        .iter()
        .map(|s| s["state"].as_str().unwrap())
        .collect()
}

/// ACW-239, "Done when": one request builds several parts, and each is
/// accepted or rejected by itself. A stage that rests on a rejected one is
/// refused, and the choice waits as before.
#[test]
fn one_request_builds_several_parts_and_the_user_takes_some() {
    let mut scripts = vec![submitting(plan())];
    scripts.extend(builds("frame", "300 mm"));
    scripts.extend(builds("bed", "frame_length - 20 mm"));
    scripts.extend(builds("hitch", "60 mm"));
    let s = session(scripts);
    let planned = s.planned();
    let card = &planned["plans"][0];
    // Auto picks by the plan, and says why (F-215).
    assert_eq!(
        [&planned["mode"], &planned["can_run"]],
        [&json!("auto"), &json!(true)]
    );
    assert_eq!(card["picks"]["mode"], "agent");
    assert_eq!(card["picks"]["why"], "long");
    assert_eq!(card["picks"]["stages"], 3);
    assert_eq!(planned["runs"], json!([]));

    let done = s.run(card);
    assert_eq!(done["plans"][0]["state"], "running");
    assert_eq!(states(&done), ["built", "built", "built"]);
    let run = &done["runs"][0];
    assert_eq!(run["plan"], card["reply"]);
    assert_eq!(run["state"], "waiting");
    assert_eq!(
        [&run["pause"], &run["can_go_on"]],
        [&Value::Null, &json!(false)]
    );
    // The bed's length goes by the frame's, so it cannot stay without it.
    let ties: Vec<&Value> = (0..3).map(|n| &run["stages"][n]["rests_on"]).collect();
    assert_eq!(ties, [&json!([]), &json!([0]), &json!([])]);
    // Its messages say which stage they belong to.
    let of = |chat: &Value, stage: usize| {
        let messages = chat["messages"].as_array().unwrap();
        messages
            .iter()
            .filter(|m| m["stage"]["stage"] == json!(stage))
            .count()
    };
    assert_eq!([of(&done, 0), of(&done, 1), of(&done, 2)], [5, 5, 5]);

    // Nothing is in the project yet, and nothing else goes before the word
    // of the user.
    assert!(s.parameters().is_empty());
    let err = s
        .invoke("chat_send", json!({ "text": "And now?" }))
        .unwrap_err();
    assert_eq!(err["code"], "review_waiting");

    let accept = |stages: &[(usize, &str)]| {
        let stages: Vec<Value> = stages
            .iter()
            .map(|(stage, label)| json!({ "stage": stage, "label": label }))
            .collect();
        s.invoke("chat_run_accept", json!({ "stages": stages }))
    };
    let err = accept(&[(1, "The bed")]).unwrap_err();
    assert_eq!(err["code"], "refused");
    assert_eq!(s.slices()["chat"]["waiting"], "run");
    assert!(s.parameters().is_empty());

    accept(&[(2, "The hitch"), (0, "The frame")]).unwrap();
    let slices = s.slices();
    assert_eq!(
        states(&slices["chat"]),
        ["accepted", "rejected", "accepted"]
    );
    assert_eq!(slices["chat"]["runs"][0]["state"], "decided");
    assert_eq!(slices["chat"]["waiting"], Value::Null);
    assert_eq!(s.parameters(), ["frame_length", "hitch_length"]);
    // The newest step first, each on its own.
    assert_eq!(slices["history"]["undo"], json!(["The hitch", "The frame"]));
}

/// ACW-239, "Done when": an open question of the project plan stops only the
/// stage it is about, and the answer starts it (F-901).
#[test]
fn an_open_question_waits_for_the_user_while_the_rest_is_built() {
    let car = json!({
        "items": [{ "id": "frame" }, { "id": "bed", "needs": ["frame"] }, { "id": "hitch" }],
        "questions": [{ "id": "ball", "question": "Which tow ball does the car have?",
                        "proposal": "10 mm", "blocks": ["hitch"] }]
    });
    let mut scripts = vec![
        Script::reply(&["Here is a plan."]).calling("propose_project_plan", car),
        submitting(plan()),
    ];
    scripts.extend(builds("frame", "300 mm"));
    scripts.extend(builds("bed", "280 mm"));
    scripts.extend(builds("hitch", "60 mm"));
    let s = session(scripts);
    s.invoke("chat_send", json!({ "text": "Plan a trailer with me." }))
        .unwrap();
    let proposed = s.until(|chat| chat["waiting"] == "project_plan");
    let card = &proposed["proposals"][0];
    let based_on = s.slices()["project"]["revision"].clone();
    s.invoke(
        "chat_proposal_accept",
        json!({ "reply": card["reply"], "plan": card["plan"], "label": "Plan", "based_on": based_on }),
    )
    .unwrap();

    let planned = s.planned();
    let waits = s.run(&planned["plans"][0]);
    assert_eq!(states(&waits), ["built", "built", "asked"]);
    let asked = &waits["runs"][0]["stages"][2];
    assert_eq!(
        asked["questions"][0]["question"],
        "Which tow ball does the car have?"
    );
    assert_eq!(asked["questions"][0]["default"], "10 mm");

    let err = s
        .invoke("chat_run_answer", json!({ "stage": 2, "answers": [] }))
        .unwrap_err();
    assert_eq!(err["code"], "answers_mismatch");
    s.invoke(
        "chat_run_answer",
        json!({ "stage": 2, "answers": ["8 mm"] }),
    )
    .unwrap();
    let done = s.until(|chat| chat["turn"].is_null() && chat["waiting"] == "run");
    assert_eq!(states(&done), ["built", "built", "built"]);
    assert_eq!(done["runs"][0]["stages"][2]["answers"][0]["answer"], "8 mm");
    let asked = format!("{:?}", s.model.requests()[8].messages);
    assert!(asked.contains("8 mm"), "{asked}");
    // ACW-250: nothing goes into the plan before the user's word.
    assert_eq!(s.slices()["plan"]["questions"][0]["answer"], Value::Null);

    // Rejecting ends all of it, and leaves the project as it was.
    s.invoke("chat_reject", json!({})).unwrap();
    let slices = s.slices();
    assert_eq!(
        states(&slices["chat"]),
        ["rejected", "rejected", "rejected"]
    );
    assert!(s.parameters().is_empty());
    assert_eq!(slices["history"]["undo"], json!(["Plan"]));
    assert_eq!(slices["plan"]["questions"][0]["answer"], Value::Null);
}

/// ACW-250, "Done when": the user answers a question of the project plan in
/// the run and accepts, and the plan has the answer. One undo takes back the
/// stage and the answer (F-901). The question holds up two parts: it is asked
/// once, and neither is built without the answer.
#[test]
fn the_answer_to_a_plan_question_goes_into_the_plan_with_the_stage() {
    let car = json!({
        "items": [{ "id": "frame" }, { "id": "bed", "needs": ["frame"] }, { "id": "hitch" }],
        "questions": [
            { "id": "ball", "question": "Which tow ball does the car have?",
              "proposal": "10 mm", "blocks": ["bed", "hitch"] },
            { "id": "paint", "question": "Which colour?", "proposal": "Red", "blocks": [] }
        ]
    });
    let mut scripts = vec![
        Script::reply(&["Here is a plan."]).calling("propose_project_plan", car),
        submitting(plan()),
    ];
    scripts.extend(builds("frame", "300 mm"));
    scripts.extend(builds("bed", "280 mm"));
    scripts.extend(builds("hitch", "60 mm"));
    let s = session(scripts);
    s.invoke("chat_send", json!({ "text": "Plan a trailer with me." }))
        .unwrap();
    let proposed = s.until(|chat| chat["waiting"] == "project_plan");
    let card = &proposed["proposals"][0];
    let based_on = s.slices()["project"]["revision"].clone();
    s.invoke(
        "chat_proposal_accept",
        json!({ "reply": card["reply"], "plan": card["plan"], "label": "Plan", "based_on": based_on }),
    )
    .unwrap();

    let waits = s.run(&s.planned()["plans"][0]);
    assert_eq!(states(&waits), ["built", "asked", "waiting"]);
    let stages = &waits["runs"][0]["stages"];
    assert_eq!(stages[1]["questions"].as_array().unwrap().len(), 1);
    assert_eq!(stages[1]["questions"][0]["planned"], true);
    assert_eq!(stages[2]["questions"], json!([]));
    let answer = |text: &str| {
        let args = json!({ "stage": 1, "answers": [text] });
        s.invoke("chat_run_answer", args)
    };
    // The plan could not keep it, so nothing is built with it.
    let err = answer(&"x".repeat(501)).unwrap_err();
    assert_eq!(err["code"], "refused");
    assert_eq!(states(&s.slices()["chat"]), ["built", "asked", "waiting"]);
    answer("8 mm").unwrap();
    let done = s.until(|chat| chat["turn"].is_null() && chat["waiting"] == "run");
    assert_eq!(states(&done), ["built", "built", "built"]);
    for request in [5, 8] {
        let asked = format!("{:?}", s.model.requests()[request].messages);
        assert!(asked.contains("8 mm"), "{request}: {asked}");
    }

    // The bed, which asked, goes. The hitch was built with the answer too.
    let kept = json!([{ "stage": 0, "label": "The frame" }, { "stage": 2, "label": "The hitch" }]);
    s.invoke("chat_run_accept", json!({ "stages": kept }))
        .unwrap();
    let questions = |s: &Session| {
        let plan = &s.slices()["plan"];
        [0, 1].map(|n| plan["questions"][n]["answer"].clone())
    };
    assert_eq!(questions(&s), [json!("8 mm"), Value::Null]);
    let undo = |s: &Session| {
        let revision = s.slices()["project"]["revision"].clone();
        s.invoke("edit_undo", json!({ "based_on": revision, "to": null }))
    };
    undo(&s).unwrap();
    assert_eq!(questions(&s), [Value::Null, Value::Null]);
    assert_eq!(s.parameters(), ["frame_length"]);
    assert_eq!(s.slices()["history"]["undo"], json!(["The frame", "Plan"]));
}

/// ACW-269: a question of the project plan that the assistant asked before it
/// wrote the plan is answered. The run does not ask it again, by its id or in
/// the same words, builds with the answer, and keeps it in the plan. One that
/// nobody asked still waits.
#[test]
fn a_plan_question_answered_before_the_run_is_not_asked_again() {
    let car = json!({
        "items": [{ "id": "frame" }, { "id": "bed", "needs": ["frame"] }, { "id": "hitch" }],
        "questions": [
            { "id": "wall", "question": "How thick are the walls of the bed?",
              "proposal": "2 mm", "blocks": ["bed"] },
            { "id": "axle", "question": "Which axle?", "proposal": "4 mm steel",
              "blocks": ["frame"] },
            { "id": "ball", "question": "Which tow ball does the car have?",
              "proposal": "10 mm", "blocks": ["hitch"] }
        ]
    });
    let first = json!({ "questions": [
        { "question": "Is 2.4 mm right for the bed's walls?", "default": "2.4 mm",
          "planned": "wall" },
        { "question": "Which axle?", "default": "4 mm steel" }
    ] });
    let mut scripts = vec![
        Script::reply(&["Here is a plan."]).calling("propose_project_plan", car),
        Script::reply(&["Two questions first."]).calling("ask_questions", first),
        submitting(plan()),
    ];
    scripts.extend(builds("frame", "300 mm"));
    scripts.extend(builds("bed", "280 mm"));
    scripts.extend(builds("hitch", "60 mm"));
    let s = session(scripts);
    s.invoke("chat_send", json!({ "text": "Plan a trailer with me." }))
        .unwrap();
    let proposed = s.until(|chat| chat["waiting"] == "project_plan");
    let card = &proposed["proposals"][0];
    let based_on = s.slices()["project"]["revision"].clone();
    s.invoke(
        "chat_proposal_accept",
        json!({ "reply": card["reply"], "plan": card["plan"], "label": "Plan", "based_on": based_on }),
    )
    .unwrap();

    s.invoke("chat_send", json!({ "text": "Build it." }))
        .unwrap();
    s.until(|chat| chat["turn"].is_null() && !chat["questions"].is_null());
    s.invoke("chat_answer", json!({ "answers": [null, "5 mm steel"] }))
        .unwrap();
    let planned = s.until(|chat| chat["turn"].is_null() && chat["waiting"] == "approval");

    let waits = s.run(&planned["plans"][0]);
    assert_eq!(states(&waits), ["built", "built", "asked"]);
    let stages = &waits["runs"][0]["stages"];
    let (axle, wall) = (&stages[0]["answers"][0], &stages[1]["answers"][0]);
    assert_eq!(axle["answer"], "5 mm steel");
    assert_eq!(wall["question"], "How thick are the walls of the bed?");
    assert_eq!(wall["answer"], "2.4 mm");
    // Each stage begins with its own answer.
    for (request, own) in [
        (3, r"1. Which axle?\n   5 mm steel"),
        (6, r"1. How thick are the walls of the bed?\n   2.4 mm"),
    ] {
        let asked = format!("{:?}", s.model.requests()[request].messages);
        assert!(asked.contains(own), "{request}: {asked}");
    }

    s.accept(&[0, 1]).unwrap();
    let plan = &s.slices()["plan"];
    let answers = [0, 1, 2].map(|n| plan["questions"][n]["answer"].clone());
    assert_eq!(answers, [json!("2.4 mm"), json!("5 mm steel"), Value::Null]);
}

/// A stage that waited for an answer is built after later ones, and may use
/// what they made. The ties go that way too, all of it can be kept, and the
/// undo steps stand in the order of the work.
#[test]
fn a_stage_built_late_can_rest_on_a_later_one_of_the_plan() {
    let question = json!({ "questions": [
        { "question": "How long is the frame?", "default": "300 mm", "options": [] }
    ] });
    let mut scripts = vec![
        submitting(plan()),
        Script::reply(&["One thing first."]).calling("ask_questions", question),
    ];
    scripts.extend(builds("hitch", "60 mm"));
    scripts.extend(builds("frame", "hitch_length * 5"));
    scripts.extend(builds("bed", "frame_length - 20 mm"));
    let s = session(scripts);
    let waits = s.run(&s.planned()["plans"][0]);
    assert_eq!(states(&waits), ["asked", "waiting", "built"]);
    s.invoke("chat_run_answer", json!({ "stage": 0, "answers": [null] }))
        .unwrap();
    let done = s.until(|chat| chat["turn"].is_null() && chat["waiting"] == "run");
    assert_eq!(states(&done), ["built", "built", "built"]);
    let stages = &done["runs"][0]["stages"];
    let ties: Vec<&Value> = (0..3).map(|n| &stages[n]["rests_on"]).collect();
    assert_eq!(ties, [&json!([2]), &json!([0, 2]), &json!([])]);

    assert_eq!(s.accept(&[0, 1]).unwrap_err()["code"], "refused");
    s.accept(&[0, 1, 2]).unwrap();
    let slices = s.slices();
    assert_eq!(
        states(&slices["chat"]),
        ["accepted", "accepted", "accepted"]
    );
    assert_eq!(
        slices["history"]["undo"],
        json!(["The bed", "The frame", "The hitch"])
    );
}

/// Stop ends a run at once and keeps what is built, also of the stage under
/// way. Go on takes that stage up where it stopped, and does what is left
/// (F-309, F-209).
#[test]
fn a_stopped_run_keeps_what_is_finished_and_goes_on() {
    let mut scripts = vec![submitting(plan())];
    scripts.extend(builds("frame", "300 mm"));
    let [bed_plan, bed_step, _] = builds("bed", "280 mm");
    scripts.extend([bed_plan, bed_step, Script::hang(&["Now the"])]);
    let [_, longer, built] = builds("bed", "290 mm");
    scripts.extend([longer, built]);
    scripts.extend(builds("hitch", "60 mm"));
    let s = session(scripts);
    let planned = s.planned();
    let card = &planned["plans"][0];
    let args = json!({ "plan": card["reply"], "edited": null,
                       "limits": card["picks"]["limits"] });
    s.invoke("chat_run", args).unwrap();
    s.until(|chat| {
        let calls =
            |m: &Value| m["stage"]["stage"] == 1 && m["calls"][0]["tool"] == "set_parameter";
        !chat["turn"].is_null() && chat["messages"].as_array().unwrap().iter().any(calls)
    });
    s.invoke("chat_stop", json!({})).unwrap();
    let stopped = s.until(|chat| chat["waiting"] == "run");
    assert_eq!(states(&stopped), ["built", "paused", "waiting"]);
    assert_eq!(stopped["runs"][0]["pause"], "stopped");
    assert_eq!(stopped["runs"][0]["can_go_on"], true);
    let bed = &stopped["runs"][0]["stages"][1];
    assert_eq!(
        [&bed["failure"], &bed["can_keep"], &bed["rests_on"]],
        [&json!("stopped"), &json!(true), &json!([])]
    );
    assert_eq!(stopped["plans"][2]["pause"], "stopped");

    s.invoke("chat_go_on", json!({})).unwrap();
    let done = s.until(|chat| chat["turn"].is_null() && chat["waiting"] == "run");
    assert_eq!(states(&done), ["built", "built", "built"]);
    let all = json!([{ "stage": 0, "label": "A" }, { "stage": 1, "label": "B" },
                     { "stage": 2, "label": "C" }]);
    s.invoke("chat_run_accept", json!({ "stages": all }))
        .unwrap();
    let slices = s.slices();
    // The bed went on from the 280 mm of its first turn.
    let asked = format!("{:?}", s.model.requests()[7].messages);
    for said in [r#"\"bed_length\":\"280 mm\""#, "the user stopped it"] {
        assert!(asked.contains(said), "{said}: {asked}");
    }
    let bed = &slices["parameters"][0];
    assert_eq!(
        [&bed["name"], &bed["value"]],
        [&json!("bed_length"), &json!("290.00 mm")]
    );
    assert_eq!(slices["history"]["undo"], json!(["C", "B", "A"]));
}

/// ACW-277, "Done when": a stage at its limit waits with what it made, and
/// so does the one that needs it, while the others go on. Gone on with after
/// one of those, it has an undo step for each of its two pieces, and may
/// rest on what came between them (F-215, F-205, F-209).
#[test]
fn a_stage_at_its_limit_goes_on_after_the_others() {
    let [own, step, _] = builds("frame", "300 mm");
    let mut scripts = vec![submitting(plan()), own, step];
    let wrong = json!({ "name": "axle_d", "value": "3 apples", "intent": "The axle" });
    for _ in 0..5 {
        scripts.push(Script::reply(&["The axle."]).calling("set_parameter", wrong.clone()));
    }
    scripts.extend(builds("hitch", "60 mm"));
    let s = session(scripts);
    let waits = s.run(&s.planned()["plans"][0]);
    assert_eq!(states(&waits), ["paused", "waiting", "built"]);
    let frame = &waits["runs"][0]["stages"][0];
    assert_eq!(
        [&frame["failure"], &frame["can_keep"]],
        [&json!("limit"), &json!(true)]
    );
    assert_eq!(waits["plans"][1]["limit"]["limit"], "repeated");

    let [_, longer, built] = builds("frame", "hitch_length * 5");
    for script in [longer, built].into_iter().chain(builds("bed", "280 mm")) {
        s.model.push(script);
    }
    s.invoke("chat_go_on", json!({})).unwrap();
    let done = s.until(|chat| chat["turn"].is_null() && chat["waiting"] == "run");
    assert_eq!(states(&done), ["built", "built", "built"]);
    assert_eq!(done["runs"][0]["stages"][0]["rests_on"], json!([2]));
    assert_eq!(s.accept(&[0]).unwrap_err()["code"], "refused");
    s.accept(&[0, 1, 2]).unwrap();
    let steps = [
        "The bed",
        "The frame (2/2)",
        "The hitch",
        "The frame (1/2)",
    ];
    assert_eq!(s.slices()["history"]["undo"], json!(steps));
}

/// The user's choice on the switch holds for the next plan and the next
/// start, and the card's other way is one click away (F-215).
#[test]
fn the_switch_is_kept_and_a_plan_gets_its_stages() {
    let short = json!({ "summary": "A hitch", "steps": ["The hitch"],
                        "assertions": [checks("hitch")] });
    let s = session(vec![submitting(short), submitting(plan())]);
    assert_eq!(s.slices()["chat"]["mode"], "auto");
    let err = s
        .invoke("chat_mode", json!({ "mode": "alone" }))
        .unwrap_err();
    assert!(err.to_string().contains("unknown variant"), "{err}");
    s.invoke("chat_mode", json!({ "mode": "agent" })).unwrap();
    let settings: Value = serde_json::from_slice(
        &std::fs::read(s.dir.path().join("config").join("settings.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(settings["mode"], "agent");

    let planned = s.planned();
    let card = &planned["plans"][0];
    assert_eq!(
        [&card["picks"]["mode"], &card["picks"]["why"]],
        ["agent", "chosen"]
    );
    assert_eq!(card["picks"]["stages"], 0);
    let limits = card["picks"]["limits"].clone();
    let args = json!({ "plan": card["reply"], "edited": null, "limits": limits });
    let err = s.invoke("chat_run", args).unwrap_err();
    assert_eq!(err["code"], "no_stages");
    s.invoke("chat_ask_stages", json!({ "plan": card["reply"] }))
        .unwrap();
    let staged = s.until(|chat| chat["turn"].is_null() && chat["waiting"] == "approval");
    assert_eq!(staged["plans"][0]["state"], "set_aside");
    assert_eq!(staged["plans"][1]["picks"]["stages"], 3);
    let messages = staged["messages"].as_array().unwrap();
    assert_eq!(messages[2]["asks_stages"], true);

    // As one build after all, by the user's word on the card.
    s.invoke("chat_mode", json!({ "mode": "auto" })).unwrap();
    let auto = s.slices()["chat"]["plans"][1]["picks"].clone();
    assert_eq!([&auto["mode"], &auto["why"]], ["agent", "long"]);
    // A new conversation keeps the switch.
    s.invoke("chat_mode", json!({ "mode": "assistant" }))
        .unwrap();
    s.invoke("chat_new", json!({ "drop_unsaved": true }))
        .unwrap();
    assert_eq!(s.slices()["chat"]["mode"], "assistant");
}

/// A run whose first two stages are built, while the model builds the third.
fn in_the_third_stage() -> Session {
    let mut scripts = vec![submitting(plan())];
    scripts.extend(builds("frame", "300 mm"));
    scripts.extend(builds("bed", "frame_length - 20 mm"));
    let [hitch_plan, hitch_step, _] = builds("hitch", "50 mm");
    scripts.extend([hitch_plan, hitch_step, Script::hang(&["Now the"])]);
    let s = session(scripts);
    let planned = s.planned();
    let card = &planned["plans"][0];
    let args = json!({ "plan": card["reply"], "edited": null,
                       "limits": card["picks"]["limits"] });
    s.invoke("chat_run", args).unwrap();
    s.until(|chat| {
        let calls =
            |m: &Value| m["stage"]["stage"] == 2 && m["calls"][0]["tool"] == "set_parameter";
        !chat["turn"].is_null() && chat["messages"].as_array().unwrap().iter().any(calls)
    });
    s
}

/// The chat of a run that was closed in its third stage and waits again.
fn waits_again(s: &Session) -> Value {
    let slices = s.slices();
    let chat = &slices["chat"];
    assert_eq!(states(chat), ["built", "built", "waiting"]);
    assert_eq!(
        [&chat["waiting"], &chat["turn"]],
        [&json!("run"), &Value::Null]
    );
    let run = &chat["runs"][0];
    assert_eq!([&run["state"], &run["pause"]], ["waiting", "closed"]);
    assert_eq!(run["can_go_on"], true);
    // The bed's length goes by the frame's.
    assert_eq!(run["stages"][1]["rests_on"], json!([0]));
    // F-205: nothing of it is in the project.
    assert!(s.parameters().is_empty());
    assert_eq!(slices["history"]["undo"], json!([]));
    chat.clone()
}

/// ACW-251, "Done when": the project closes in the middle of a run with two
/// finished stages. Opened again, the user accepts one of them.
#[test]
fn the_finished_stages_of_a_run_wait_after_the_project_was_closed() {
    let s = in_the_third_stage();
    s.close();
    assert_eq!(s.kept_runs(), 1);
    // A look at the project changes nothing about it.
    s.open();
    waits_again(&s);
    s.close();
    s.open();
    let chat = waits_again(&s);
    let cards = chat["plans"].as_array().unwrap();
    let cards: Vec<&Value> = cards.iter().map(|card| &card["state"]).collect();
    assert_eq!(cards, ["running", "review", "review", "lost"]);
    // The reply that was cut off says so, and belongs to its stage.
    let last = chat["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(
        [&last["state"], &last["stage"]["stage"]],
        [&json!("interrupted"), &json!(2)]
    );
    let err = s
        .invoke("chat_send", json!({ "text": "And now?" }))
        .unwrap_err();
    assert_eq!(err["code"], "review_waiting");

    // The bed rests on the frame, also after the restart.
    assert_eq!(s.accept(&[1]).unwrap_err()["code"], "refused");
    s.accept(&[0]).unwrap();
    let slices = s.slices();
    assert_eq!(
        states(&slices["chat"]),
        ["accepted", "rejected", "left_out"]
    );
    assert_eq!(s.parameters(), ["frame_length"]);
    assert_eq!(slices["history"]["undo"], json!(["The frame"]));

    // Decided: nothing waits any more, here or after the next restart.
    s.close();
    assert_eq!(s.kept_runs(), 0);
    s.open();
    let slices = s.slices();
    assert_eq!(slices["chat"]["runs"][0]["state"], "decided");
    assert_eq!(slices["chat"]["waiting"], Value::Null);
    assert_eq!(s.parameters(), ["frame_length"]);
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let to = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &to);
        } else if entry.file_name() != "lock" {
            std::fs::copy(entry.path(), to).unwrap();
        }
    }
}

/// The app dies in the third stage. "Go on" builds that stage anew, and the
/// user accepts all three.
#[test]
fn a_run_goes_on_after_a_crash() {
    let crashed = in_the_third_stage();
    let dir = tempfile::TempDir::new().unwrap();
    // What the disk has at that moment, for an app of its own.
    copy(crashed.dir.path(), dir.path());
    let s = app_in(dir, builds("hitch", "60 mm").into());
    s.open();
    waits_again(&s);
    while s.chats.try_recv().is_ok() {}
    s.invoke("chat_go_on", json!({})).unwrap();
    let done = s.until(|chat| chat["turn"].is_null() && chat["waiting"] == "run");
    assert_eq!(states(&done), ["built", "built", "built"]);
    assert_eq!(done["runs"][0]["pause"], Value::Null);
    // The stage reads what the earlier ones built, and nothing of its first
    // try.
    let asked = format!("{:?}", s.model.requests()[0]);
    assert!(asked.contains("bed_length"), "{asked}");
    assert!(!asked.contains("Now the"), "{asked}");
    assert!(!asked.contains("hitch_length"), "{asked}");

    s.accept(&[0, 1, 2]).unwrap();
    let slices = s.slices();
    assert_eq!(
        slices["history"]["undo"],
        json!(["The hitch", "The bed", "The frame"])
    );
    let hitch = &slices["parameters"][2];
    assert_eq!(
        [&hitch["name"], &hitch["value"]],
        [&json!("hitch_length"), &json!("60.00 mm")]
    );
}

/// Another program changed the project while it was closed. The stages were
/// built on what is no longer there, so they wait only for the files as they
/// were, and until the conversation goes on.
#[test]
fn a_run_does_not_go_onto_a_changed_project() {
    let s = in_the_third_stage();
    s.model.push(Script::reply(&["Of course."]));
    s.close();
    let params = s.folder().join("params.toml");
    let before = std::fs::read_to_string(&params).unwrap();
    let changed = format!("{before}frame_length = \"250 mm\"\n");
    std::fs::write(&params, &changed).unwrap();
    let outdated = || {
        s.open();
        let slices = s.slices();
        assert_eq!(slices["chat"]["runs"][0]["state"], "outdated");
        assert_eq!(slices["chat"]["waiting"], Value::Null);
        assert_eq!(s.parameters(), ["frame_length"]);
        assert_eq!(slices["parameters"][0]["value"], "250.00 mm");
        assert_eq!(s.kept_runs(), 1);
    };
    outdated();
    s.close();

    std::fs::write(&params, &before).unwrap();
    s.open();
    waits_again(&s);
    s.close();

    std::fs::write(&params, &changed).unwrap();
    outdated();
    while s.chats.try_recv().is_ok() {}
    s.invoke("chat_send", json!({ "text": "Never mind it." }))
        .unwrap();
    let after = s.until(|chat| chat["turn"].is_null() && !chat["runs"][0].is_null());
    assert_eq!(
        after["messages"].as_array().unwrap().last().unwrap()["text"],
        "Of course."
    );
    s.close();
    assert_eq!(s.kept_runs(), 0);
    s.open();
    assert_eq!(s.slices()["chat"]["runs"][0]["state"], "lost");
}

/// A kept version that is held against the project has the staged workspace,
/// which a run needs. So its conversation waits until that is closed, and the
/// run is not taken for one that does not fit any more.
#[test]
fn a_run_comes_back_once_a_comparison_is_closed() {
    let s = in_the_third_stage();
    s.model.push(Script::reply(&["Something else."]));
    let id = s.slices()["chats"]["current"].clone();
    s.close();
    let params = s.folder().join("params.toml");
    let before = std::fs::read_to_string(&params).unwrap();
    std::fs::write(&params, format!("{before}frame_length = \"250 mm\"\n")).unwrap();
    s.open();
    s.invoke("chat_new", json!({ "drop_unsaved": false }))
        .unwrap();
    while s.chats.try_recv().is_ok() {}
    s.invoke("chat_send", json!({ "text": "Hello." })).unwrap();
    s.until(|chat| chat["turn"].is_null() && chat["messages"][1]["text"] == "Something else.");
    s.close();
    std::fs::write(&params, &before).unwrap();
    s.open();
    assert_ne!(s.slices()["chats"]["current"], id);

    s.invoke("version_keep", json!({ "name": "As it was" }))
        .unwrap();
    let version = s.slices()["versions"]["versions"][0]["id"].clone();
    s.invoke("version_compare", json!({ "id": version }))
        .unwrap();
    let open = || s.invoke("chat_open", json!({ "id": id, "drop_unsaved": false }));
    assert_eq!(open().unwrap_err()["code"], "version_waiting");
    s.invoke("version_back", json!({})).unwrap();
    open().unwrap();
    waits_again(&s);
}

/// Another program holds the file of a run for a moment, or a disk is away.
/// The conversation does not open without what the run built, and says why.
/// Unix says that a file in the place of a folder is no missing one.
#[cfg(unix)]
#[test]
fn a_run_that_cannot_be_read_is_tried_again() {
    let s = in_the_third_stage();
    let id = s.slices()["chats"]["current"].clone();
    s.close();
    let runs = s.folder().join(".acw").join("runs");
    let aside = s.folder().join(".acw").join("aside");
    std::fs::rename(&runs, &aside).unwrap();
    std::fs::write(&runs, "").unwrap();
    s.open();
    let slices = s.slices();
    assert_eq!(slices["chat"]["messages"], json!([]));
    assert_eq!(slices["chats"]["items"][0]["id"], id);
    let error = slices["chats"]["items"][0]["error"].as_str().unwrap();
    assert!(error.contains("runs"), "{error}");

    std::fs::remove_file(&runs).unwrap();
    std::fs::rename(&aside, &runs).unwrap();
    s.invoke("chat_open", json!({ "id": id, "drop_unsaved": false }))
        .unwrap();
    waits_again(&s);
}

/// A damaged file is no missing one: it stays until the conversation goes on
/// without the run, so whoever has a good copy can put it back.
#[test]
fn a_damaged_file_of_a_run_stays_there() {
    let s = in_the_third_stage();
    s.close();
    let runs = s.folder().join(".acw").join("runs");
    let file = std::fs::read_dir(runs).unwrap().next().unwrap();
    let file = file.unwrap().path();
    let good = std::fs::read(&file).unwrap();
    std::fs::write(&file, [good.as_slice(), &[0xff]].concat()).unwrap();
    s.open();
    assert_eq!(s.slices()["chat"]["runs"][0]["state"], "lost");
    s.close();
    assert_eq!(s.kept_runs(), 1);
    std::fs::write(&file, good).unwrap();
    s.open();
    waits_again(&s);
}

/// The finished stages cannot be written. The panel says so, the conversation
/// is kept all the same, and the next try writes what is missing (NF-08).
#[test]
fn stages_that_cannot_be_kept_are_told_and_tried_again() {
    let mut scripts = vec![submitting(plan())];
    scripts.extend(builds("frame", "300 mm"));
    scripts.extend(builds("bed", "frame_length - 20 mm"));
    scripts.push(Script::reply(&["No hitch."]));
    let s = session(scripts);
    // A file in the place of the folder.
    let runs = s.folder().join(".acw").join("runs");
    std::fs::write(&runs, "").unwrap();
    let done = s.run(&s.planned()["plans"][0]);
    assert_eq!(states(&done), ["built", "built", "failed"]);
    let error = || s.slices()["chats"]["save_error"].clone();
    let asked = Instant::now();
    while error().is_null() && asked.elapsed() < WAIT {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        error().as_str().unwrap().contains("not a folder"),
        "{}",
        error()
    );
    let chats = s.folder().join("logs").join("agent").join("chats");
    let file = std::fs::read_dir(chats).unwrap().next().unwrap().unwrap();
    let text = std::fs::read_to_string(file.path()).unwrap();
    assert!(text.lines().last().unwrap().contains("\"built\""), "{text}");

    std::fs::remove_file(&runs).unwrap();
    s.close();
    assert_eq!(s.kept_runs(), 1);
    s.open();
    let chat = s.slices()["chat"].clone();
    assert_eq!(states(&chat), ["built", "built", "failed"]);
    assert_eq!(
        [&chat["waiting"], &chat["runs"][0]["pause"]],
        [&json!("run"), &Value::Null]
    );
    s.accept(&[0, 1]).unwrap();
    assert_eq!(s.parameters(), ["bed_length", "frame_length"]);
}

/// Another program took the conversation's file away. The conversation goes
/// on in a new one, and its run with it.
#[test]
fn a_run_goes_along_when_its_conversation_gets_a_new_file() {
    let s = in_the_third_stage();
    let chats = s.folder().join("logs").join("agent").join("chats");
    let file = std::fs::read_dir(&chats).unwrap().next().unwrap().unwrap();
    std::fs::remove_file(file.path()).unwrap();
    s.invoke("chat_stop", json!({})).unwrap();
    s.until(|chat| chat["waiting"] == "run");
    s.close();
    assert_eq!(s.kept_runs(), 1);
    s.open();
    let chat = s.slices()["chat"].clone();
    assert_eq!(states(&chat), ["built", "built", "paused"]);
    assert_eq!(chat["runs"][0]["pause"], "stopped");
    s.accept(&[0]).unwrap();
    assert_eq!(s.parameters(), ["frame_length"]);
}

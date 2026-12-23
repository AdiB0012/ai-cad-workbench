//! The workflow layer (spec section 10, "Other tests"; ACW-75): each flow of
//! spec section 2 that R1 contains, end to end through the app's IPC, as the
//! window drives it. A scripted model plays the AI, so the run is the same
//! every time and costs nothing; the geometry worker is the real one. The
//! agent evaluation suite (ACW-74) tries the same flows with real models.
//!
//! The tests need the worker's Python in `ACW_PYTHON` (tests/rebuild.rs says
//! how to get it). `python tools/run_tests.py workflow` finds or stages one
//! and runs them.
//!
//! Steps that R1 has not built yet are marked with their ticket where they
//! go. A ticket that builds one adds its step there.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use acw_app::calibration::Coupons;
use acw_app::commands::Bench;
use acw_app::geometry::{Exporter, WorkerGeometry, with_app_cache, worker_spec};
use acw_app::startup::StartClock;
use acw_app::{Options, Shell};
use acw_gateway::testing::{Script, Scripted};
use acw_store::layout;
use acw_workers::Supervisor;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Listener, Manager, WebviewWindow, WebviewWindowBuilder};

/// How long one turn may take, the kernel's first load included.
const TURN: Duration = Duration::from_secs(300);

struct Run {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    chats: mpsc::Receiver<Value>,
    supervisor: Arc<Supervisor>,
    project: PathBuf,
}

/// The app with `model` as [`launch`] starts it, and a new project in
/// `dir/project`.
fn start(dir: &Path, model: Arc<Scripted>) -> Run {
    let run = launch(dir, model);
    run.create_project();
    run
}

/// The app with `model`, the real geometry worker, its settings in
/// `dir/config` and a library in `dir/data`.
fn launch(dir: &Path, model: Arc<Scripted>) -> Run {
    let python = std::env::var_os("ACW_PYTHON").expect("set ACW_PYTHON to the worker's Python");
    let mut shell = Shell::new(Options::default(), StartClock::started_at(Instant::now()));
    shell.provider = Some(model);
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
    // The mock runtime runs no setup, so the test starts what the app's
    // setup starts: the settings with the first-run guide, the worker, the
    // coupon's exporter and the library.
    let bench = app.state::<Bench>();
    if bench.start_net(app.handle(), Some(dir.join("config"))) {
        bench.start_first_run();
    }
    let app_cache = dir.join("app-cache");
    let runtime = tauri::async_runtime::handle().inner().clone();
    let supervisor = {
        let _entered = runtime.enter();
        let mut spec = with_app_cache(worker_spec(PathBuf::from(python), None), &app_cache);
        // The first rebuild waits for the kernel to load.
        spec.call_limit = Duration::from_secs(180);
        Arc::new(Supervisor::new([spec]))
    };
    let geometry = Arc::clone(&supervisor);
    app.state::<Bench>()
        .set_geometry(Arc::new(move |project: &Path| {
            Box::new(
                WorkerGeometry::new(Arc::clone(&geometry), runtime.clone())
                    .with_meshes(&layout::mesh_dir(project))
                    .with_exports(project),
            )
        }));
    app.state::<Coupons>()
        .set(Exporter::new(Arc::clone(&supervisor), Some(&app_cache)));
    app.state::<Bench>()
        .start_library(app.handle(), Some(dir.join("data")));
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let project = dir.join("project");
    let run = Run {
        app,
        window,
        chats,
        supervisor,
        project,
    };
    run.wait_for_library();
    run
}

impl Run {
    fn create_project(&self) {
        let folder = self.project.to_str().unwrap();
        self.invoke("project_create", json!({ "folder": folder }))
            .unwrap();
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

    fn slices(&self) -> Value {
        self.invoke("project_snapshot", json!({})).unwrap()["slices"].clone()
    }

    fn wait_for_library(&self) {
        let asked = Instant::now();
        loop {
            let materials = self.slices()["materials"].clone();
            if materials["editable"] == true {
                return;
            }
            assert!(materials["error"].is_null(), "{materials}");
            assert!(asked.elapsed() < Duration::from_secs(5), "{materials}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Runs `cmd` with `args`, which starts a turn, and answers the chat
    /// slice once the turn has ended or waits for the user.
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
                no_failed_reply(&chat);
                return chat;
            }
        }
    }

    /// The undo history's labels.
    fn undo(&self) -> Value {
        self.slices()["history"]["undo"].clone()
    }
}

/// Fails on a reply that failed, with the conversation.
fn no_failed_reply(chat: &Value) {
    for message in chat["messages"].as_array().unwrap() {
        assert_ne!(message["state"], "failed", "{chat}");
    }
}

/// The states of the last plan's Verify checks, by id.
fn verdict(chat: &Value) -> Vec<(String, String)> {
    let plan = chat["plans"].as_array().unwrap().last().unwrap();
    plan["verdict"]["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
            (text(&c["id"]), text(&c["status"]))
        })
        .collect()
}

fn line(id: &str, from: [f64; 2], to: [f64; 2]) -> Value {
    json!({ "id": id, "line": { "from_mm": from, "to_mm": to } })
}

/// The status of `part` in the project tree (F-900).
fn status(run: &Run, part: &str) -> Value {
    let parts = run.slices()["parts"].clone();
    let view = parts
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == part)
        .unwrap_or_else(|| panic!("no part {part}: {parts}"))
        .clone();
    view["lifecycle"].clone()
}

/// The flow "Single part" (spec section 2, R1; UC-01): a description in
/// words, then clarify, plan, build, check, print and report the fit. The
/// part is a motor mount, as the reference project's first spike part.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_single_part_goes_from_words_to_a_print_and_a_fit_report() {
    let questions = json!({ "questions": [
        { "question": "How thick is the base plate?", "default": "4 mm" },
        { "question": "Which motor does the mount hold?", "default": "a 28 mm can, M3 screws on 16 and 19 mm" },
    ]});
    let plan = json!({
        "summary": "A motor mount: a 4 mm plate with the shaft's hole and four screw holes",
        "steps": [
            "Create the part mount",
            "A 50 x 40 mm plate, 4 mm thick",
            "A 7 mm hole for the shaft's boss",
            "Four M3 clearance holes for the motor's screws",
        ],
        "assertions": [
            { "id": "thick", "kind": "size", "part": "mount", "axis": "Z", "min_mm": 3.95, "max_mm": 4.05 },
            { "id": "long", "kind": "size", "part": "mount", "axis": "X", "min_mm": 49.9, "max_mm": 50.1 },
            { "id": "boss", "kind": "hole", "part": "mount", "feature": "boss", "hole_kind": "plain",
              "min_mm": 6.9, "max_mm": 7.1 },
            { "id": "screws", "kind": "hole", "part": "mount", "feature": "screws",
              "hole_kind": "clearance", "size": "M3" },
            { "id": "fits", "kind": "fits_target", "part": "mount" },
            { "id": "checks", "kind": "checks_pass", "part": "mount" },
        ]
    });
    let outline = json!({ "part": "mount", "id": "outline", "intent": "The plate's outline",
        "on": { "plane": "XY" },
        "entities": [
            line("e_front", [-25.0, -20.0], [25.0, -20.0]),
            line("e_right", [25.0, -20.0], [25.0, 20.0]),
            line("e_back", [25.0, 20.0], [-25.0, 20.0]),
            line("e_left", [-25.0, 20.0], [-25.0, -20.0]),
        ] });
    let plate = json!({ "part": "mount", "id": "plate", "intent": "The base plate the motor sits on",
        "profile": "outline", "distance_mm": 4, "operation": "new" });
    let boss = json!({ "part": "mount", "id": "boss", "intent": "The shaft's boss passes through",
        "on": { "face": "plate.end" }, "kind": "plain", "diameter_mm": 7, "depth_mm": "through",
        "at": [{ "id": "shaft", "at_mm": [0, 0] }] });
    // The fit table gives the screw holes their size, not the model (F-503).
    let screws = json!({ "part": "mount", "id": "screws", "intent": "The motor's M3 screws pass through",
        "on": { "face": "plate.end" }, "kind": "clearance", "size": "M3", "depth_mm": "through",
        "at": [
            { "id": "s1", "at_mm": [8, 0] }, { "id": "s2", "at_mm": [-8, 0] },
            { "id": "s3", "at_mm": [0, 9.5] }, { "id": "s4", "at_mm": [0, -9.5] },
        ] });
    let model = Arc::new(Scripted::new(
        "scripted model",
        [
            // Clarify.
            Script::reply(&["Two questions first."]).calling("ask_questions", questions),
            // Plan.
            Script::reply(&["Here is the plan."]).calling("submit_plan", plan),
            // Act: the plate, then the holes, one step each.
            Script::reply(&["Building the plate."])
                .calling("create_part", json!({ "part": "mount" }))
                .calling("add_sketch", outline)
                .calling("add_extrude", plate),
            Script::reply(&["Now the holes."])
                .calling("add_hole", boss)
                .calling("add_hole", screws),
            Script::reply(&["The mount is built."]),
        ],
    ));
    let dir = tempfile::TempDir::new().unwrap();
    let run = start(dir.path(), Arc::clone(&model));

    // Clarify: missing dimensions bring questions (F-203).
    let asked = run.turn(
        "chat_send",
        json!({ "text": "Make a motor mount for my car." }),
    );
    assert_eq!(asked["waiting"], "answers", "{asked}");

    // Plan: the defaults bring the plan card (F-204).
    let planned = run.turn("chat_answer", json!({ "answers": [null, null] }));
    assert_eq!(planned["waiting"], "approval", "{planned}");
    let reply = planned["plans"].as_array().unwrap().last().unwrap()["reply"].clone();

    // Build and check: the approved plan is built, and Verify measures its
    // assertions on the kernel's solid, the print checks included (AD-18).
    let built = run.turn("chat_approve", json!({ "plan": reply, "edited": null }));
    assert_eq!(built["waiting"], "review", "{built}");
    let passed = |id: &str| (id.to_string(), "passed".to_string());
    assert_eq!(
        verdict(&built),
        ["thick", "long", "boss", "screws", "fits", "checks"].map(passed),
        "{built}"
    );
    assert_eq!(run.undo(), json!([]), "nothing is kept before Accept");
    run.invoke("chat_accept", json!({ "label": "Assistant: motor mount" }))
        .unwrap();
    assert_eq!(
        run.undo(),
        json!(["Assistant: motor mount"]),
        "one turn, one undo step (AC-05)"
    );
    assert_eq!(status(&run, "mount")["status"], "checked");

    // Print: a 3MF for the slicer (F-509). Only that a zip was written is
    // checked here; the worker's tests check where the part sits, and the
    // slicers open it by hand (AC-04).
    let exported = run
        .invoke(
            "export_call",
            json!({ "tool": "export_slicer_3mf", "input": { "part": "mount" }, "label": "For the slicer" }),
        )
        .unwrap();
    assert_eq!(exported["ok"], true, "{exported}");
    let file = run
        .project
        .join(exported["measure"]["file"].as_str().unwrap());
    let data = std::fs::read(&file).unwrap();
    assert!(data.starts_with(b"PK\x03\x04"), "a 3MF is a zip");
    assert_eq!(status(&run, "mount")["status"], "print_ready");
    // The user marks the part as printed: the record keeps its version and
    // target, and the part is Printed (F-903, F-900).
    let based_on = run.slices()["project"]["revision"].clone();
    let printed = run
        .invoke(
            "edit_call",
            json!({ "tool": "record_print", "input": { "part": "mount", "result": "ok" },
                    "label": "Mark as printed", "based_on": based_on }),
        )
        .unwrap();
    assert_eq!(printed["result"]["ok"], true, "{printed}");
    assert_eq!(status(&run, "mount")["status"], "printed");

    // Report the fit: the fit coupon's report calibrates the fit table of
    // the project's printer and material (F-501).
    let coupon = dir.path().join("fit-coupon.3mf");
    let runtime = tauri::async_runtime::handle();
    let saved = runtime
        .block_on(run.app.state::<Coupons>().save(coupon.clone()))
        .unwrap();
    assert_eq!(saved.bytes, std::fs::metadata(&coupon).unwrap().len());
    let target = run.slices()["project"]["made_for"]["target"].clone();
    let printer = target["printer"]["id"].clone();
    let material = target["material"]["id"].clone();
    let report = json!({
        "peg": ["no_fit", "press", "press", "sliding", "sliding", "loose", "loose", "loose"],
        "steel": ["no_fit", "no_fit", "sliding", "sliding", "loose", "loose", "loose", "loose"],
    });
    run.invoke(
        "calibration_save",
        json!({ "printer": printer, "material": material, "report": report }),
    )
    .unwrap();
    let tables = run.slices()["fits"]["tables"].clone();
    let table = tables
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["printer"] == printer && t["material"] == material)
        .unwrap_or_else(|| panic!("no table for {printer} and {material}: {tables}"))
        .clone();
    assert_eq!(table["calibrated"], true, "{table}");
    // ACW-66: the user reports a screw hole as too tight; the app proposes
    //   a correction and lists the parts it changes (F-904, AC-17).
    // ACW-82: the parts built on the default fits move to the calibrated
    //   table in one undoable step (F-501). The mount's screw holes then
    //   change, so its print shows as outdated (F-903).

    // The project opens again with the part as it was accepted.
    run.invoke("project_close", json!({})).unwrap();
    run.invoke(
        "project_open",
        json!({ "folder": run.project.to_str().unwrap() }),
    )
    .unwrap();
    let parts = run.slices()["parts"].clone();
    let features: Vec<&str> = parts[0]["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap())
        .collect();
    assert_eq!(features, ["outline", "plate", "boss", "screws"], "{parts}");
    let prints = parts[0]["prints"].as_array().unwrap();
    assert_eq!(prints.len(), 1, "{parts}");
    assert_eq!(prints[0]["outdated"], false, "{parts}");

    assert_eq!(
        model.requests().len(),
        5,
        "one request for each scripted reply"
    );
    runtime.block_on(run.supervisor.shutdown());
}

/// The first run (spec section 7; NF-18, AC-16): from the first start,
/// with nothing set up, to a motor mount for the slicer on default fits,
/// then the coupon's results in one click. The mount is the one the guide
/// asks for (ui/src/lib/first-run.ts). The 15 minutes of AC-16 are the
/// user's; this test shows that the steps lead there without a
/// calibration, and that the core measures the time.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_first_start_leads_to_a_motor_mount_for_the_slicer_on_default_fits() {
    let plan = json!({
        "summary": "A motor mount: a 4 mm plate with the shaft's hole, the motor's screw holes and four holes to fasten it",
        "steps": ["Create the part motor_mount", "The plate", "The holes"],
        "assertions": [
            { "id": "thick", "kind": "size", "part": "motor_mount", "axis": "Z", "min_mm": 3.95, "max_mm": 4.05 },
            { "id": "screws", "kind": "hole", "part": "motor_mount", "feature": "motor_screws",
              "hole_kind": "clearance", "size": "M3" },
            { "id": "checks", "kind": "checks_pass", "part": "motor_mount" },
        ]
    });
    let part = "motor_mount";
    let outline = json!({ "part": part, "id": "outline", "intent": "The plate's outline",
        "on": { "plane": "XY" },
        "entities": [
            line("e_front", [-25.0, -20.0], [25.0, -20.0]),
            line("e_right", [25.0, -20.0], [25.0, 20.0]),
            line("e_back", [25.0, 20.0], [-25.0, 20.0]),
            line("e_left", [-25.0, 20.0], [-25.0, -20.0]),
        ] });
    let plate = json!({ "part": part, "id": "plate", "intent": "The plate the motor sits on",
        "profile": "outline", "distance_mm": 4, "operation": "new" });
    let shaft = json!({ "part": part, "id": "shaft", "intent": "The shaft passes through",
        "on": { "face": "plate.end" }, "kind": "plain", "diameter_mm": 7, "depth_mm": "through",
        "at": [{ "id": "middle", "at_mm": [0, 0] }] });
    let m3 = |id: &str, intent: &str, at: Value| {
        json!({ "part": part, "id": id, "intent": intent, "on": { "face": "plate.end" },
            "kind": "clearance", "size": "M3", "depth_mm": "through", "at": at })
    };
    let motor = m3(
        "motor_screws",
        "The motor's screws, 16 mm and 19 mm apart",
        json!([
            { "id": "right", "at_mm": [8, 0] }, { "id": "left", "at_mm": [-8, 0] },
            { "id": "back", "at_mm": [0, 9.5] }, { "id": "front", "at_mm": [0, -9.5] },
        ]),
    );
    let corners = m3(
        "corner_screws",
        "They hold the mount down",
        json!([
            { "id": "c1", "at_mm": [20, 15] }, { "id": "c2", "at_mm": [-20, 15] },
            { "id": "c3", "at_mm": [-20, -15] }, { "id": "c4", "at_mm": [20, -15] },
        ]),
    );
    let model = Arc::new(Scripted::new(
        "scripted model",
        [
            Script::reply(&["Here is the plan."]).calling("submit_plan", plan),
            Script::reply(&["Building."])
                .calling("create_part", json!({ "part": part }))
                .calling("add_sketch", outline)
                .calling("add_extrude", plate)
                .calling("add_hole", shaft)
                .calling("add_hole", motor)
                .calling("add_hole", corners),
            Script::reply(&["The mount is built."]),
        ],
    ));
    let dir = tempfile::TempDir::new().unwrap();
    let run = launch(dir.path(), Arc::clone(&model));
    let guide = |run: &Run| run.slices()["first_run"].clone();
    assert_eq!(
        guide(&run),
        json!({ "open": true, "printer_picked": false, "printable_s": null })
    );

    // 1. The printer: its default fits apply to the new project at once.
    run.invoke("printers_set_default", json!({ "id": "bambu-lab-p1p" }))
        .unwrap();
    assert_eq!(guide(&run)["printer_picked"], true);
    run.create_project();
    let target = run.slices()["project"]["made_for"]["target"].clone();
    assert_eq!(target["printer"]["id"], "bambu-lab-p1p");
    assert_eq!(target["calibrated"], false, "{target}");

    // 2. The model is the scripted one. 3. The first part: request, plan,
    // build, Accept.
    let planned = run.turn("chat_send", json!({ "text": "Make a motor mount." }));
    assert_eq!(planned["waiting"], "approval", "{planned}");
    let reply = planned["plans"][0]["reply"].clone();
    let built = run.turn("chat_approve", json!({ "plan": reply, "edited": null }));
    assert_eq!(built["waiting"], "review", "{built}");
    assert!(
        verdict(&built).iter().all(|(_, status)| status == "passed"),
        "{built}"
    );
    run.invoke("chat_accept", json!({ "label": "Assistant: motor mount" }))
        .unwrap();
    assert_eq!(status(&run, part)["status"], "checked");
    assert!(guide(&run)["printable_s"].is_null());

    // The part can be printed, and the core says how long it took.
    let exported = run
        .invoke(
            "export_call",
            json!({ "tool": "export_slicer_3mf", "input": { "part": part }, "label": "For the slicer" }),
        )
        .unwrap();
    assert_eq!(exported["ok"], true, "{exported}");
    assert_eq!(status(&run, part)["status"], "print_ready");
    let took = guide(&run)["printable_s"].as_u64().unwrap();
    assert!(took < 15 * 60, "{took} s");

    // 4. The coupon's results: the part moves to them in one click (F-501).
    let report = json!({
        "peg": ["no_fit", "press", "press", "sliding", "sliding", "loose", "loose", "loose"],
        "steel": ["no_fit", "no_fit", "sliding", "sliding", "loose", "loose", "loose", "loose"],
    });
    run.invoke(
        "calibration_save",
        json!({ "printer": "bambu-lab-p1p", "material": target["material"]["id"], "report": report }),
    )
    .unwrap();
    let based_on = run.slices()["project"]["revision"].clone();
    let moved = run
        .invoke(
            "edit_call",
            json!({ "tool": "apply_calibration", "input": {}, "label": "Use calibrated fits",
                    "confirmed": true, "based_on": based_on }),
        )
        .unwrap();
    assert_eq!(moved["result"]["ok"], true, "{moved}");
    let target = run.slices()["project"]["made_for"]["target"].clone();
    assert_eq!(target["calibrated"], true, "{target}");

    // Closed, the guide stays closed at the next start, with its time.
    run.invoke("first_run_set", json!({ "open": false }))
        .unwrap();
    let kept = std::fs::read_to_string(dir.path().join("config/settings.json")).unwrap();
    let kept: Value = serde_json::from_str(&kept).unwrap();
    assert_eq!(kept["first_run"]["open"], false, "{kept}");
    assert_eq!(kept["first_run"]["printable_s"], took, "{kept}");
    tauri::async_runtime::handle().block_on(run.supervisor.shutdown());
}

// The flow "Print feedback" (spec section 2, R1; UC-09) goes here once
// ACW-66 builds its middle: a printed part that does not fit, the user's
// fit report and the app's correction of the fit table or the part
// (F-904, AC-17), and the reprint of what is outdated (F-900). Its test
// starts from the single part above, printed, and ends with the part
// rebuilt on the corrected fit and its old print outdated.

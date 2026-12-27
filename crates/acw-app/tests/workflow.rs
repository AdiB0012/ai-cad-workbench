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

mod program;
mod window;

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use acw_app::calibration::Coupons;
use acw_app::commands::Bench;
use acw_app::workbench::Workbench;
use acw_gateway::testing::{Script, Scripted};
use acw_gateway::{ChatRequest, Part};
use acw_print::open::Roots;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::{Value, json};
use tauri::{Listener, Manager};
use window::Run;

/// How long one turn may take, the kernel's first load included.
const TURN: Duration = Duration::from_secs(300);

/// The chat as the window sees it, change by change.
struct Chats(mpsc::Receiver<Value>);

impl Chats {
    fn listen(run: &Run) -> Self {
        let (tx, chats) = mpsc::channel();
        run.app.listen("state:patch", move |event| {
            let patch: Value = serde_json::from_str(event.payload()).unwrap();
            if !patch["set"]["chat"].is_null() {
                let _ = tx.send(patch["set"]["chat"].clone());
            }
        });
        Self(chats)
    }

    /// The next chat slice `is` holds for.
    fn until(&self, is: impl Fn(&Value) -> bool) -> Value {
        let started = Instant::now();
        loop {
            let left = TURN.saturating_sub(started.elapsed());
            let chat = self.0.recv_timeout(left).unwrap();
            if is(&chat) {
                return chat;
            }
        }
    }

    /// Runs `cmd` with `args`, which starts a turn, and answers the chat
    /// slice once the turn has ended or waits for the user.
    fn turn(&self, run: &Run, cmd: &str, args: Value) -> Value {
        while self.0.try_recv().is_ok() {}
        run.invoke(cmd, args).unwrap();
        let started = Instant::now();
        let mut began = false;
        loop {
            let left = TURN.saturating_sub(started.elapsed());
            let chat = self.0.recv_timeout(left).unwrap();
            began |= !chat["turn"].is_null();
            if began && chat["turn"].is_null() {
                no_failed_reply(&chat);
                return chat;
            }
        }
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

/// The list of what the last change of target did, once every part on it is
/// rebuilt and checked, which happens in the background (F-805).
fn settled_change(run: &Run) -> Value {
    let started = Instant::now();
    loop {
        let change = run.slices()["target_change"].clone();
        let parts: Vec<&Value> = change["groups"]
            .as_array()
            .unwrap_or_else(|| panic!("no change of target: {change}"))
            .iter()
            .flat_map(|group| group["parts"].as_array().unwrap())
            .collect();
        if parts.iter().all(|part| !part["after"].is_null()) {
            return change;
        }
        assert!(started.elapsed() < Duration::from_secs(60), "{change}");
        std::thread::sleep(Duration::from_millis(20));
    }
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
            // It looks at the pictures and leaves the mount as it is (F-206).
            Script::reply(&["A 4 mm plate with five holes, ready to print."]),
        ],
    ));
    let dir = tempfile::TempDir::new().unwrap();
    let run = window::start(dir.path(), Some(model.clone()));
    let chats = Chats::listen(&run);

    // Clarify: missing dimensions bring questions (F-203).
    let asked = chats.turn(
        &run,
        "chat_send",
        json!({ "text": "Make a motor mount for my car." }),
    );
    assert_eq!(asked["waiting"], "answers", "{asked}");

    // Plan: the defaults bring the plan card (F-204).
    let planned = chats.turn(&run, "chat_answer", json!({ "answers": [null, null] }));
    assert_eq!(planned["waiting"], "approval", "{planned}");
    let reply = planned["plans"].as_array().unwrap().last().unwrap()["reply"].clone();

    // Build and check: the approved plan is built, and Verify measures its
    // assertions on the kernel's solid, the print checks included (AD-18).
    let built = chats.turn(
        &run,
        "chat_approve",
        json!({ "plan": reply, "edited": null }),
    );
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
    assert_eq!(run.status("mount"), "checked");

    // Print: a 3MF for the slicer (F-509). Only that a zip was written is
    // checked here; the worker's tests check where the part sits, and the
    // slicers open it by hand (AC-04).
    let file = run.export_slicer("mount");
    let data = std::fs::read(&file).unwrap();
    assert!(data.starts_with(b"PK\x03\x04"), "a 3MF is a zip");
    assert_eq!(run.status("mount"), "print_ready");
    // Another name is no other version, so the file made before it still
    // counts (D-03, AD-14). The next one is named after the part.
    assert_eq!(run.part("mount")["name"], "Mount");
    run.edit(
        "set_name",
        json!({ "part": "mount", "name": "Halter für den Motor" }),
    );
    assert_eq!(run.status("mount"), "print_ready");
    let renamed = run.export_slicer("mount");
    let named = |file: &std::path::Path| file.file_name().unwrap().to_str().unwrap().to_owned();
    assert_eq!(
        named(&renamed),
        named(&file).replace("Mount-", "Halter für den Motor-")
    );
    // The user marks the part as printed: the record keeps its version and
    // target, and the part is Printed (F-903, F-900).
    let printed = run.edit("record_print", json!({ "part": "mount", "result": "ok" }));
    assert_eq!(run.status("mount"), "printed");
    // Renamed again, and a feature too: the print is still the part's, and
    // its record says what the part was called then.
    run.edit(
        "set_name",
        json!({ "part": "mount", "name": "Motorhalter" }),
    );
    run.edit(
        "set_name",
        json!({ "part": "mount", "id": "screws", "name": "Schraubenlöcher" }),
    );
    assert_eq!(run.status("mount"), "printed");
    let mount = run.part("mount");
    assert_eq!(mount["name"], "Motorhalter", "{mount}");
    assert_eq!(
        mount["prints"][0]["name"], "Halter für den Motor",
        "{mount}"
    );
    assert_eq!(mount["prints"][0]["outdated"], false, "{mount}");

    // Report the fit: the screws pass through, so the part is Fit confirmed
    // (F-904, F-900). The shaft's boss is a plain hole, which needs no word.
    run.edit(
        "report_fit",
        json!({ "record": printed["record"], "fits": [{ "feature": "screws", "fit": "fits" }] }),
    );
    assert_eq!(run.status("mount"), "fit_confirmed");

    // The fit coupon's report calibrates the fit table of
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

    // The part built on the default fits moves to the calibrated table in
    // one step (F-501). Its screw holes change, so it is rebuilt and
    // checked again for the new target, and the window lists what came of
    // it (F-805): the holes' new diameter, and the print now outdated.
    let click = json!({ "tool": "apply_calibration", "input": {}, "label": "Use calibrated fits",
        "confirmed": true });
    run.change("edit_call", click);
    let change = settled_change(&run);
    assert_eq!(change["groups"].as_array().unwrap().len(), 1, "{change}");
    assert_eq!(change["groups"][0]["kind"], "fit_table", "{change}");
    let mount = &change["groups"][0]["parts"][0];
    assert_eq!(mount["part"], "mount", "{change}");
    assert_eq!(mount["before"]["status"], "fit_confirmed", "{change}");
    assert_eq!(mount["after"]["status"], "checked", "{change}");
    assert_eq!(mount["after"]["outdated"], true, "{change}");
    assert_eq!(mount["status_changed"], true, "{change}");
    // Every check ran on the new holes and passes as before.
    assert_eq!(mount["checks"], json!([]), "{change}");
    assert_eq!(mount["error"], Value::Null, "{change}");
    let size = &mount["sizes"][0];
    assert_eq!(size["feature"], "screws", "{change}");
    assert_eq!(size["size"], "diameter_mm", "{change}");
    assert_ne!(size["was_mm"], size["now_mm"], "{change}");
    // One undo takes the step back, and the print and its report count again.
    let revision = run.slices()["project"]["revision"].clone();
    run.invoke("edit_undo", json!({ "based_on": revision }))
        .unwrap();
    let back = settled_change(&run);
    assert_eq!(
        back["groups"][0]["parts"][0]["after"]["status"], "fit_confirmed",
        "{back}"
    );

    // The project opens again with the part as it was accepted.
    run.invoke("project_close", json!({})).unwrap();
    run.invoke(
        "project_open",
        json!({ "folder": run.project.to_str().unwrap() }),
    )
    .unwrap();
    let mount = run.part("mount");
    let features: Vec<&str> = mount["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap())
        .collect();
    assert_eq!(features, ["outline", "plate", "boss", "screws"], "{mount}");
    assert_eq!(mount["name"], "Motorhalter", "{mount}");
    assert_eq!(mount["features"][3]["name"], "Schraubenlöcher", "{mount}");
    let prints = mount["prints"].as_array().unwrap();
    assert_eq!(prints.len(), 1, "{mount}");
    assert_eq!(prints[0]["outdated"], false, "{mount}");
    assert_eq!(prints[0]["confirmed"], true, "{mount}");

    assert_eq!(
        model.requests().len(),
        6,
        "one request for each scripted reply"
    );
    run.stop();
}

/// The pictures a request gives the model last, each after the line that
/// says what it shows.
fn pictures(request: &ChatRequest) -> Vec<(String, Vec<u8>)> {
    let parts = &request.messages.last().unwrap().parts;
    let mut said = String::new();
    let mut pictures = Vec::new();
    for part in parts {
        match part {
            Part::Text(text) => said = text.clone(),
            Part::Image(image) => pictures.push((said.clone(), image.bytes.to_vec())),
            _ => {}
        }
    }
    pictures
}

const SHELF: &str = "shelf";

/// A rectangle 50 mm long, `y` mm from the middle of the shelf.
fn shelf_rect(y: f64, width: f64) -> Value {
    json!([{ "id": "r", "rect": { "centre_mm": [0, y], "length_mm": 50, "width_mm": width } }])
}

/// The replies that plan and build a shelf whose rib stands at the front
/// edge and not at the back. The plan's assertions all hold.
fn shelf() -> [Script; 3] {
    let part = SHELF;
    let plan = json!({
        "summary": "A 50 x 40 x 4 mm shelf with a rib along its back edge",
        "steps": ["The plate", "The rib along the back edge"],
        "assertions": [
            { "id": "wide", "kind": "size", "part": part, "axis": "Y", "min_mm": 39.9, "max_mm": 40.1 },
            { "id": "high", "kind": "size", "part": part, "axis": "Z", "min_mm": 11.9, "max_mm": 12.1 },
            { "id": "checks", "kind": "checks_pass", "part": part },
        ]
    });
    [
        Script::reply(&["Here is the plan."]).calling("submit_plan", plan),
        Script::reply(&["Building."])
            .calling("create_part", json!({ "part": part }))
            .calling(
                "add_sketch",
                json!({ "part": part, "id": "outline", "intent": "The shelf's outline",
                        "on": { "plane": "XY" }, "entities": shelf_rect(0.0, 40.0) }),
            )
            .calling(
                "add_extrude",
                json!({ "part": part, "id": "plate", "intent": "The shelf",
                        "profile": "outline", "distance_mm": 4, "operation": "new" }),
            )
            .calling(
                "add_sketch",
                json!({ "part": part, "id": "rib_outline", "intent": "Along the back edge",
                        "on": { "face": "plate.end" }, "entities": shelf_rect(-18.0, 4.0) }),
            )
            .calling(
                "add_extrude",
                json!({ "part": part, "id": "rib", "intent": "Things do not slide off the back",
                        "profile": "rib_outline", "distance_mm": 8, "operation": "add" }),
            ),
        Script::reply(&["The shelf is built."]),
    ]
}

/// The assistant looks at what it built before it says done (F-206): the
/// plan's assertions all hold, but the rib stands at the front edge and not
/// at the back, which only the pictures show. It gets five of the part,
/// moves the rib, and Verify measures again (AD-18). The card shows the user
/// the same pictures. A turn that changed nothing brings none, and neither
/// does one with the switch off. Answers every picture the model got.
fn a_rib_on_the_wrong_side() -> Vec<(String, Vec<u8>)> {
    let part = SHELF;
    let again = json!({
        "summary": "Nothing to change",
        "steps": ["Leave the shelf as it is"],
        "assertions": [{ "id": "checks", "kind": "checks_pass", "part": part }]
    });
    let model = Arc::new(Scripted::new(
        "scripted model",
        shelf().into_iter().chain([
            Script::reply(&["The rib stands at the front. It belongs at the back."]).calling(
                "edit_sketch",
                json!({ "part": part, "id": "rib_outline", "upsert": shelf_rect(18.0, 4.0) }),
            ),
            Script::reply(&["It is at the back now."]),
            Script::reply(&["A shelf with its rib along the back edge."]),
            // A question changes nothing, and neither does this build.
            Script::reply(&["It is 4 mm thick."]),
            Script::reply(&["There is nothing to do."]).calling("submit_plan", again.clone()),
            Script::reply(&["Left as it was."]),
        ]),
    ));
    let dir = tempfile::TempDir::new().unwrap();
    let run = window::start(dir.path(), Some(model.clone()));
    let chats = Chats::listen(&run);
    let approve = |planned: Value| {
        assert_eq!(planned["waiting"], "approval", "{planned}");
        let reply = planned["plans"].as_array().unwrap().last().unwrap()["reply"].clone();
        chats.turn(
            &run,
            "chat_approve",
            json!({ "plan": reply, "edited": null }),
        )
    };

    assert_eq!(
        run.invoke("build_pictures", json!({})).unwrap_err()["code"],
        "no_review"
    );
    let planned = chats.turn(
        &run,
        "chat_send",
        json!({ "text": "A shelf with a rib along the back edge." }),
    );
    let built = approve(planned);
    assert_eq!(built["waiting"], "review", "{built}");
    assert!(
        verdict(&built).iter().all(|(_, status)| status == "passed"),
        "{built}"
    );
    assert_eq!(built["plans"][0]["rounds"], 2, "{built}");
    assert_eq!(built["plans"][0]["seen"], true, "{built}");
    let looked = |chat: &Value| -> Vec<Value> {
        let messages = chat["messages"].as_array().unwrap().iter();
        messages
            .filter(|m| m["looked"] != json!([]))
            .map(|m| m["looked"].clone())
            .collect()
    };
    assert_eq!(looked(&built), [json!([part]), json!([part])], "{built}");

    // Five pictures after each Verify, and none with any other reply.
    let requests = model.requests();
    let seen: Vec<_> = requests.iter().map(pictures).collect();
    let counts: Vec<usize> = seen.iter().map(Vec::len).collect();
    assert_eq!(counts, [0, 0, 0, 5, 0, 5]);
    for (line, view) in seen[3]
        .iter()
        .zip(["front", "right", "above", "corner", "cut at Y = 0 mm"])
    {
        assert!(
            line.0.starts_with("Part shelf, 50 x 40 x 12 mm, "),
            "{line:?}"
        );
        assert!(line.0.contains(view), "{view}: {}", line.0);
    }
    // Every one shows on which side the rib stands.
    for (front, back) in seen[3].iter().zip(&seen[5]) {
        assert_eq!(front.0, back.0);
        assert!(front.1 != back.1, "{}", front.0);
    }

    // The card's pictures are the ones the assistant saw last (F-205).
    let card = run.invoke("build_pictures", json!({})).unwrap();
    assert_eq!(card["others"], json!([]));
    assert_eq!(card["parts"][0]["part"], part);
    let shown = card["parts"][0]["pictures"].as_array().unwrap();
    let views: Vec<&Value> = shown.iter().map(|p| &p["view"]).collect();
    assert_eq!(views, ["front", "right", "top", "isometric", "section"]);
    assert_eq!(shown[4]["cut"], json!({ "axis": "Y", "at_mm": 0.0 }));
    for (shown, (_, bytes)) in shown.iter().zip(&seen[5]) {
        assert_eq!(shown["png"], BASE64.encode(bytes));
    }
    run.invoke("chat_accept", json!({ "label": "Assistant: shelf" }))
        .unwrap();

    chats.turn(&run, "chat_send", json!({ "text": "How thick is it?" }));
    let planned = chats.turn(&run, "chat_send", json!({ "text": "Check it again." }));
    // Nothing changed: no picture, and nothing to accept or reject (F-205).
    let left = approve(planned);
    assert_eq!(left["waiting"], Value::Null, "{left}");
    assert_eq!(left["plans"][1]["state"], "unchanged", "{left}");
    assert_eq!(left["plans"][1]["seen"], Value::Null, "{left}");
    assert_eq!(looked(&left).len(), 2, "{left}");
    let after: Vec<usize> = model.requests()[6..]
        .iter()
        .map(|r| pictures(r).len())
        .collect();
    assert_eq!(after, [0, 0, 0]);
    let none = run.invoke("build_pictures", json!({})).unwrap_err();
    assert_eq!(none["code"], "no_review", "{none}");
    run.stop();
    seen.into_iter().flatten().collect()
}

/// See [`a_rib_on_the_wrong_side`]: the same part gives the same pictures,
/// byte for byte, in another project and another worker (NF-09).
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_assistant_sees_a_mistake_in_the_pictures_and_repairs_it() {
    let first = a_rib_on_the_wrong_side();
    assert_eq!(first.len(), 10);
    assert!(first == a_rib_on_the_wrong_side(), "the pictures differ");
}

/// A look costs no build that Verify passed (F-206): the repair changes the
/// model twice, then a reply is cut off. The core steps back through its
/// own savepoints to the shelf the assistant saw, and that is what the user
/// accepts, as one undo step (F-105, AD-18).
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_repair_that_ends_halfway_gives_back_the_build_that_passed() {
    let model = Arc::new(Scripted::new(
        "scripted model",
        shelf().into_iter().chain([
            Script::reply(&["The rib is on the wrong side."])
                .calling(
                    "edit_sketch",
                    json!({ "part": SHELF, "id": "rib_outline", "upsert": shelf_rect(18.0, 4.0) }),
                )
                .calling(
                    "set_feature",
                    json!({ "part": SHELF, "id": "plate", "set": { "distance_mm": 9 } }),
                ),
            Script::reply(&["Now I"]).cut_off(),
        ]),
    ));
    let dir = tempfile::TempDir::new().unwrap();
    let run = window::start(dir.path(), Some(model.clone()));
    let chats = Chats::listen(&run);
    let planned = chats.turn(
        &run,
        "chat_send",
        json!({ "text": "A shelf with a rib along the back edge." }),
    );
    let reply = planned["plans"][0]["reply"].clone();
    let built = chats.turn(
        &run,
        "chat_approve",
        json!({ "plan": reply, "edited": null }),
    );
    assert_eq!(built["waiting"], "review", "{built}");
    let last = built["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(last["state"], "cut_off", "{built}");
    assert_eq!(last["taken_back"], true, "{built}");
    assert_eq!(built["plans"][0]["seen"], true, "{built}");
    let passed = verdict(&built);
    assert!(passed.iter().all(|(_, s)| s == "passed"), "{built}");

    // What waits is what the assistant saw, to the last pixel.
    let requests = model.requests();
    let saw = pictures(&requests[3]);
    assert_eq!(saw.len(), 5);
    let card = run.invoke("build_pictures", json!({})).unwrap();
    let shown = card["parts"][0]["pictures"].as_array().unwrap();
    for (shown, (_, bytes)) in shown.iter().zip(&saw) {
        assert_eq!(shown["png"], BASE64.encode(bytes));
    }

    // And so is what is saved: neither of the two changes is in it.
    run.invoke("chat_accept", json!({ "label": "Assistant: shelf" }))
        .unwrap();
    let saved = run.slices()["parts"][0]["features"].clone();
    assert_eq!(saved[1]["inputs"]["distance_mm"], 4.0, "{saved}");
    let rib = &saved[2]["inputs"]["entities"][0]["rect"];
    assert_eq!(rib["centre_mm"], json!([0.0, -18.0]), "{saved}");
    let revision = run.slices()["project"]["revision"].clone();
    run.invoke("edit_undo", json!({ "based_on": revision }))
        .unwrap();
    assert_eq!(run.slices()["parts"], json!([]), "one undo takes it all");
    run.stop();
}

/// The motor mount of the first-run guide: its plan, and the calls that
/// build it.
fn motor_mount() -> (Value, Vec<(&'static str, Value)>) {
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
    let build = vec![
        ("create_part", json!({ "part": part })),
        ("add_sketch", outline),
        ("add_extrude", plate),
        ("add_hole", shaft),
        ("add_hole", motor),
        ("add_hole", corners),
    ];
    (plan, build)
}

/// AC-10: the user's own Claude Code, or any other MCP client, designs a
/// motor mount to Verify (F-310). The app has no model of its own here. The
/// program calls the app's tools over its server; the user approves the plan
/// in the window and accepts the change, which is one undo step.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_program_from_outside_designs_a_motor_mount_to_verify() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = window::start(dir.path(), None);
    run.invoke("clients_set_on", json!({ "on": true })).unwrap();
    let way = run.invoke("clients_way", json!({})).unwrap();
    let address = way["address"].as_str().unwrap();
    let port = address
        .trim_start_matches("http://127.0.0.1:")
        .trim_end_matches("/mcp");
    let session = acw_net::Session {
        port: port.parse().unwrap(),
        token: acw_net::Secret::new(way["token"].as_str().unwrap()).unwrap(),
    };
    let mut claude = program::Program::connect(&session, "claude-code").unwrap();
    let chats = Chats::listen(&run);

    claude.run(
        "start_work",
        json!({ "task": "A mount for a 28 mm motor, 4 mm thick, with four holes to fasten it" }),
    );
    let (plan, build) = motor_mount();
    let submitted = claude.call("submit_plan", plan);
    let chat = chats.until(|chat| chat["waiting"] == "approval");
    let reply = chat["plans"][0]["reply"].clone();
    run.invoke("chat_approve", json!({ "plan": reply, "edited": null }))
        .unwrap();
    assert!(!claude.answer(submitted).is_error);
    for (tool, input) in build {
        let done = claude.run(tool, input);
        assert!(!done.is_error, "{tool}: {done:?}");
    }
    // Verify passes, and the program gets the pictures of what it built, as
    // the assistant does (F-206).
    let looks = claude.run("finish_work", json!({ "message": "The mount is built." }));
    assert!(!looks.pictures.is_empty(), "{:?}", looks.texts);
    let finished = claude.call("finish_work", json!({ "message": "It looks right." }));
    let chat = chats.until(|chat| chat["waiting"] == "review");
    no_failed_reply(&chat);
    assert!(
        verdict(&chat).iter().all(|(_, status)| status == "passed"),
        "{chat}"
    );
    assert_eq!(run.undo(), json!([]), "nothing is kept before Accept");
    run.invoke(
        "chat_accept",
        json!({ "label": "Claude Code: motor mount" }),
    )
    .unwrap();
    assert!(claude.answer(finished).text().contains("accepted"));
    assert_eq!(run.undo(), json!(["Claude Code: motor mount"]));
    assert_eq!(run.status("motor_mount"), "checked");
    run.stop();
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
    let (plan, build) = motor_mount();
    let part = "motor_mount";
    let model = Arc::new(Scripted::new(
        "scripted model",
        [
            Script::reply(&["Here is the plan."]).calling("submit_plan", plan),
            build
                .into_iter()
                .fold(Script::reply(&["Building."]), |script, (tool, input)| {
                    script.calling(tool, input)
                }),
            Script::reply(&["The mount is built."]),
            Script::reply(&["It looks as the guide asks for."]),
        ],
    ));
    let dir = tempfile::TempDir::new().unwrap();
    let run = window::launch(dir.path(), Some(model.clone()));
    let chats = Chats::listen(&run);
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
    let planned = chats.turn(&run, "chat_send", json!({ "text": "Make a motor mount." }));
    assert_eq!(planned["waiting"], "approval", "{planned}");
    let reply = planned["plans"][0]["reply"].clone();
    let built = chats.turn(
        &run,
        "chat_approve",
        json!({ "plan": reply, "edited": null }),
    );
    assert_eq!(built["waiting"], "review", "{built}");
    assert!(
        verdict(&built).iter().all(|(_, status)| status == "passed"),
        "{built}"
    );
    run.invoke("chat_accept", json!({ "label": "Assistant: motor mount" }))
        .unwrap();
    assert_eq!(run.status(part), "checked");
    assert!(guide(&run)["printable_s"].is_null());

    // The part can be printed, and the core says how long it took.
    assert!(run.export_slicer(part).is_file());
    assert_eq!(run.status(part), "print_ready");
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
    run.stop();
}

/// A part made by hand (F-107, F-902; ACW-104): with no model connected, a
/// rounded plate with four M3 holes and a pocket is built with the calls
/// the window's forms send, each form one undo step, then checked and
/// exported. The assistant makes the same features with the same calls, so
/// a part does not show how it was made. The window's own test makes the
/// calls with the forms (`ui/tests/by-hand.spec.ts`).
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_part_made_by_hand_is_the_one_the_assistant_makes() {
    let recorded: Value =
        serde_json::from_str(include_str!("../../../ui/tests/plate-by-hand.json")).unwrap();
    let steps = recorded["steps"].as_array().unwrap();
    let part = "plate";
    let features = |run: &Run| {
        let mut features = run.part(part)["features"].clone();
        for feature in features.as_array_mut().unwrap() {
            let intent = feature.as_object_mut().unwrap().remove("intent");
            assert!(intent.is_some_and(|i| !i["text"].is_null()));
        }
        features
    };

    let dir = tempfile::TempDir::new().unwrap();
    let run = window::start(dir.path(), None);
    let mut volumes = Vec::new();
    for (step, calls) in steps.iter().enumerate() {
        let args = json!({ "calls": calls, "label": format!("Step {step}") });
        let before = run.slices();
        // What the window shows before the user applies the form (F-205).
        let mut asked = args.clone();
        asked.as_object_mut().unwrap().remove("label");
        asked["based_on"] = before["project"]["revision"].clone();
        let draft = run.invoke("edit_calls_preview", asked).unwrap();
        assert_eq!(draft["result"]["ok"], true, "{draft}");
        for slice in ["project", "history"] {
            assert_eq!(run.slices()[slice], before[slice], "nothing is kept");
        }
        // The new part has no body yet; each form after it changes one.
        let ghost = draft["preview"]["meshes"].as_array().unwrap();
        let bodies = ghost.iter().map(|m| m["bodies"].as_array().unwrap().len());
        assert_eq!(bodies.sum::<usize>(), usize::from(step > 0), "{draft}");

        let measure = run.change("edit_calls", args);
        assert_eq!(measure, draft["result"]["measure"], "step {step}");
        assert_eq!(run.undo().as_array().unwrap().len(), step + 1);
        if step > 0 {
            volumes.push(measure["volume_mm3"].as_f64().unwrap());
        }
    }
    // 60 x 40 x 5 with corners of 4 mm; the holes; 24 x 16 x 2 with
    // corners of 2 mm.
    let corners = |r: f64| (4.0 - std::f64::consts::PI) * r * r;
    assert!((volumes[0] - 5.0 * (2400.0 - corners(4.0))).abs() < 1e-6);
    assert!(volumes[1] < volumes[0]);
    assert!((volumes[1] - volumes[2] - 2.0 * (384.0 - corners(2.0))).abs() < 1e-6);
    let author = run.part(part)["features"][0]["intent"]["author"].clone();
    assert_eq!(author, "user");
    // The checks run in the background.
    let started = Instant::now();
    while run.status(part) != "checked" {
        let checks = run.slices()["checks"].clone();
        assert!(started.elapsed() < Duration::from_secs(60), "{checks}");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(run.export_slicer(part).is_file());
    let by_hand = features(&run);
    // Each step undoes at once, and comes back.
    for left in (0..steps.len()).rev() {
        let based_on = run.slices()["project"]["revision"].clone();
        run.invoke("edit_undo", json!({ "based_on": based_on }))
            .unwrap();
        assert_eq!(run.undo().as_array().unwrap().len(), left);
    }
    assert_eq!(run.slices()["parts"], json!([]));
    run.stop();

    let plan = json!({
        "summary": "A 60 x 40 x 5 mm plate with four M3 holes and a pocket",
        "steps": ["The plate", "The holes", "The pocket"],
        "assertions": [{ "id": "checks", "kind": "checks_pass", "part": part }]
    });
    let mut building = Script::reply(&["Building."]);
    for call in steps.iter().flat_map(|calls| calls.as_array().unwrap()) {
        let mut input = call["input"].clone();
        if input.get("intent").is_some() {
            input["intent"] = json!("The user asked for it");
        }
        building = building.calling(call["tool"].as_str().unwrap(), input);
    }
    let model = Arc::new(Scripted::new(
        "scripted model",
        [
            Script::reply(&["Here is the plan."]).calling("submit_plan", plan),
            building,
            Script::reply(&["The plate is built."]),
            Script::reply(&["It looks as asked."]),
        ],
    ));
    let dir = tempfile::TempDir::new().unwrap();
    let run = window::start(dir.path(), Some(model));
    let chats = Chats::listen(&run);
    let planned = chats.turn(&run, "chat_send", json!({ "text": "Make the plate." }));
    let reply = planned["plans"][0]["reply"].clone();
    let built = chats.turn(
        &run,
        "chat_approve",
        json!({ "plan": reply, "edited": null }),
    );
    assert_eq!(built["waiting"], "review", "{built}");
    run.invoke("chat_accept", json!({ "label": "Assistant: plate" }))
        .unwrap();
    assert_eq!(features(&run), by_hand);
    run.stop();
}

/// One click opens a checked part in the slicer (F-509, spec section 4.8):
/// the slicer gets the 3MF on the target's plate as one argument, from a
/// project folder with spaces, umlauts and a shell's signs in its name, and
/// the part is Print-ready. Without a slicer the file is there all the
/// same, and the answer says that nothing opened it.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn one_click_opens_a_checked_part_in_the_slicer() {
    let dir = tempfile::TempDir::new().unwrap();
    let programs = dir.path().join("programs");
    let bambu = programs.join("Bambu Studio/bambu-studio.exe");
    std::fs::create_dir_all(bambu.parent().unwrap()).unwrap();
    std::fs::write(&bambu, "").unwrap();
    let mut run = window::launch(dir.path(), None);
    let (tx, started) = mpsc::channel();
    let slicers = run.app.state::<Bench>().read(Workbench::programs);
    slicers.stand_in(
        Roots {
            programs: vec![programs],
            ..Roots::default()
        },
        Arc::new(move |command| {
            let args: Vec<_> = command.get_args().map(ToOwned::to_owned).collect();
            tx.send((command.get_program().to_owned(), args)).unwrap();
            Ok(())
        }),
    );
    run.project = dir.path().join("Räder & Flügel (50%) $HOME");
    run.create_project();
    run.edit("create_part", json!({ "part": "plate" }));
    run.edit(
        "add_sketch",
        json!({ "part": "plate", "id": "outline", "intent": "Its outline", "on": { "plane": "XY" },
            "entities": [
                line("e_front", [0.0, 0.0], [30.0, 0.0]),
                line("e_right", [30.0, 0.0], [30.0, 20.0]),
                line("e_back", [30.0, 20.0], [0.0, 20.0]),
                line("e_left", [0.0, 20.0], [0.0, 0.0]),
            ] }),
    );
    run.edit(
        "add_extrude",
        json!({ "part": "plate", "id": "body", "intent": "Its body",
            "profile": "outline", "distance_mm": 4, "operation": "new" }),
    );
    let asked = Instant::now();
    while run.status("plate") != "checked" {
        assert!(asked.elapsed() < TURN, "{}", run.part("plate"));
        std::thread::sleep(Duration::from_millis(20));
    }

    let open = || {
        let call = json!({ "tool": "open_in_slicer", "input": { "part": "plate" },
            "label": "Open plate in Bambu Studio", "confirmed": true });
        let opened = run.invoke("export_call", call).unwrap();
        assert_eq!(opened["ok"], true, "{opened}");
        opened
    };
    let opened = open();
    assert_eq!(opened["measure"]["slicer"], "Bambu Studio", "{opened}");
    assert_eq!(opened["warnings"], json!([]), "{opened}");
    let file = run
        .project
        .join(opened["measure"]["file"].as_str().unwrap());
    assert!(std::fs::read(&file).unwrap().starts_with(b"PK\x03\x04"));
    let (program, args) = started.try_recv().unwrap();
    assert_eq!(Path::new(&program), bambu);
    assert_eq!(args.iter().map(PathBuf::from).collect::<Vec<_>>(), [&*file]);
    assert_eq!(run.status("plate"), "print_ready");
    assert_eq!(run.undo().as_array().unwrap().len(), 3, "no undo step");

    // The second click opens the same file, and writes no other.
    assert_eq!(open()["measure"]["file"], opened["measure"]["file"]);
    assert_eq!(started.try_iter().count(), 1);
    let files = || std::fs::read_dir(run.project.join("exports")).unwrap();
    assert_eq!(files().count(), 1);

    // The slicer is gone: the file stays, and the answer says why nothing
    // opened it.
    std::fs::remove_file(&bambu).unwrap();
    let alone = open();
    assert_eq!(alone["measure"]["slicer"], Value::Null, "{alone}");
    assert_eq!(alone["warnings"][0]["code"], "SLICER_NOT_OPENED", "{alone}");
    assert_eq!(alone["measure"]["file"], opened["measure"]["file"]);
    assert_eq!(started.try_iter().count(), 0);
    assert_eq!(run.slices()["slicer"]["in_use"], Value::Null);
    run.stop();
}

/// The joint picker's calls (F-507; ui/src/components/JointPicker.svelte):
/// the two halves of a part cut for the printer, the kinds of joint for the
/// cut with one recommended, and one change that builds both sides and is
/// one undo step. That the halves go together is for `joint_halves.rs`.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn two_halves_are_joined_with_the_recommended_joint_in_one_step() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = window::start(dir.path(), None);
    for (part, x) in [("front", 0.0), ("rear", 60.0)] {
        run.edit("create_part", json!({ "part": part }));
        run.edit(
            "add_sketch",
            json!({ "part": part, "id": "outline", "intent": "Its outline", "on": { "plane": "XY" },
                "entities": [
                    line("e_front", [x, 0.0], [x + 60.0, 0.0]),
                    line("e_right", [x + 60.0, 0.0], [x + 60.0, 80.0]),
                    line("e_back", [x + 60.0, 80.0], [x, 80.0]),
                    line("e_left", [x, 80.0], [x, 0.0]),
                ] }),
        );
        run.edit(
            "add_extrude",
            json!({ "part": part, "id": "body", "intent": "One half of the floor",
                "profile": "outline", "distance_mm": 5, "operation": "new" }),
        );
    }
    let ids = |part: &str| -> Vec<Value> {
        let features = run.part(part)["features"].clone();
        let features = features.as_array().unwrap().iter();
        features.map(|f| f["id"].clone()).collect()
    };
    let steps = run.undo().as_array().unwrap().len();

    let a = json!({ "part": "front", "face": "body.side[e_right]" });
    let b = json!({ "part": "rear", "face": "body.side[e_left]" });
    let ask = |input: Value| {
        let call = json!({ "tool": "suggest_joints", "input": input });
        let answer = run.invoke("read_call", call).unwrap();
        assert_eq!(answer["ok"], true, "{answer}");
        let recommended: Vec<Value> = answer["measure"]["joints"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|joint| joint["recommended"] == true)
            .map(|joint| joint["kind"].clone())
            .collect();
        assert_eq!(recommended.len(), 1, "{answer}");
        recommended[0].clone()
    };
    let kind = ask(json!({ "a": a, "b": b }));
    assert_eq!(kind, "screw_flange");
    // With glue allowed another one holds best: the cards show it. A scarf
    // would hold more, but one of its pieces needs support as it lies.
    let glued = ask(json!({ "a": a, "b": b, "comes_apart": false }));
    assert_eq!(glued, "pins");

    let done = run.edit(
        "add_joint",
        json!({ "id": "joint_1", "intent": "Connects front and rear", "a": a, "b": b, "kind": kind }),
    );
    for side in done["added"].as_array().unwrap() {
        let part = side["part"].as_str().unwrap();
        let features = ids(part);
        for made in side["features"].as_array().unwrap() {
            assert!(features.contains(made), "{part}: {features:?}");
        }
    }
    assert_eq!(done["added"][0]["part"], "front", "{done}");
    assert_eq!(done["added"][1]["part"], "rear", "{done}");
    // Both halves rebuild with their side of the joint.
    let meshes = run.slices()["meshes"].clone();
    for part in meshes.as_array().unwrap() {
        assert_eq!(part["state"], "ready", "{part}");
    }

    assert_eq!(run.undo().as_array().unwrap().len(), steps + 1);
    let revision = run.slices()["project"]["revision"].clone();
    run.invoke("edit_undo", json!({ "based_on": revision }))
        .unwrap();
    for part in ["front", "rear"] {
        assert_eq!(ids(part), ["outline", "body"], "{part}");
    }
    run.stop();
}

// The flow "Print feedback" (spec section 2, R1; UC-09) goes here once
// ACW-66 builds its middle: a printed part that does not fit, the user's
// fit report and the app's correction of the fit table or the part
// (F-904, AC-17), and the reprint of what is outdated (F-900). Its test
// starts from the single part above, printed, and ends with the part
// rebuilt on the corrected fit and its old print outdated.

/// `inputs` with the field that `path` names holding `value`, as
/// `set_feature` takes it: the whole top field, as the window sends it.
fn with_field(inputs: &Value, path: &str, value: f64) -> Value {
    let Some((list, rest)) = path.split_once('[') else {
        return json!({ path: value });
    };
    let (id, rest) = rest.split_once("].").unwrap();
    let (shape, field) = rest.split_once('.').unwrap();
    let mut held = inputs[list].clone();
    let items = held.as_array_mut().unwrap();
    let item = items.iter_mut().find(|item| item["id"] == id).unwrap();
    item[shape][field] = json!(value);
    json!({ list: held })
}

/// A size is changed on the model (ACW-151; F-107, F-109): the window asks
/// for the sizes of what the user picked and sends the new one to the field
/// or the parameter that holds it. A plate goes from 4 to 7 mm and a hole
/// from 3 to 4 mm, each one undo step. And a face that can be dragged moves
/// as far as the core says: the part grows by the face's area times that.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_plate_and_a_hole_get_new_sizes_on_the_model() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = window::start(dir.path(), None);
    let part = "plate";
    let rect = |id: &str, at: [f64; 2], length: f64, width: f64| json!({ "id": id, "rect": { "centre_mm": at, "length_mm": length, "width_mm": width } });
    let feature = |tool: &str, id: &str, mut input: Value| {
        input["part"] = json!(part);
        input["id"] = json!(id);
        input["intent"] = json!("A plate to resize");
        run.edit(tool, input);
    };
    run.edit("create_part", json!({ "part": part }));
    run.edit(
        "set_parameter",
        json!({ "name": "plate_t", "value": "4 mm" }),
    );
    feature(
        "add_sketch",
        "outline",
        json!({ "on": { "plane": "XY" }, "entities": [rect("r", [0.0, 0.0], 60.0, 40.0)] }),
    );
    feature(
        "add_extrude",
        "base",
        json!({ "profile": "outline", "distance_mm": { "expr": "plate_t" }, "operation": "new" }),
    );
    feature(
        "add_hole",
        "bore",
        json!({ "on": { "face": "base.end" }, "kind": "plain", "diameter_mm": 3, "depth_mm": "through",
                "at": [{ "id": "a", "at_mm": [-20, 0] }] }),
    );
    let sizes = |reference: Value| -> Vec<Value> {
        let asked = json!({ "part": part, "reference": reference });
        let answer = run.invoke("model_sizes", asked).unwrap();
        answer.as_array().unwrap().clone()
    };
    let near = |got: &Value, wanted: f64| {
        let got = got.as_f64().unwrap_or(f64::NAN);
        assert!((got - wanted).abs() < 1e-9, "{got}, not {wanted}");
    };

    let steps = run.undo().as_array().unwrap().len();
    let top = json!({ "face": "base.end" });
    let thick = sizes(top.clone())[0].clone();
    assert_eq!(thick["field"], "distance_mm");
    assert_eq!(thick["faces"], json!(["base.end"]));
    near(&thick["value"], 4.0);
    run.edit(
        "set_parameter",
        json!({ "name": "plate_t", "value": "7 mm" }),
    );
    near(&sizes(top)[0]["value"], 7.0);
    let rim = json!({ "edge": ["base.end", "bore[a].wall"] });
    let wide = sizes(rim.clone())[0].clone();
    assert_eq!(wide["field"], "diameter_mm");
    near(&wide["value"], 3.0);
    run.edit(
        "set_feature",
        json!({ "part": part, "id": "bore", "set": { "diameter_mm": 4 } }),
    );
    near(&sizes(rim)[0]["value"], 4.0);
    assert_eq!(run.undo().as_array().unwrap().len(), steps + 2);
    let nothing = json!({ "part": "gone", "reference": { "feature": "base" } });
    assert_eq!(run.invoke("model_sizes", nothing).unwrap(), json!([]));

    // One of each kind of face an arrow can drag.
    run.edit(
        "set_parameter",
        json!({ "name": "plate_t", "value": "12 mm" }),
    );
    feature(
        "add_hole",
        "blind",
        json!({ "on": { "face": "base.end" }, "kind": "plain", "diameter_mm": 5, "depth_mm": 6,
                "at": [{ "id": "a", "at_mm": [20, 12] }, { "id": "b", "at_mm": [20, -12] }] }),
    );
    feature(
        "add_pin",
        "peg",
        json!({ "on": { "face": "base.end" }, "end": "pin", "diameter_mm": 4, "length_mm": 6, "fit": "sliding",
                "at": [{ "id": "a", "at_mm": [-20, 12] }] }),
    );
    // Below, since it leaves its face in two pieces.
    feature(
        "add_sketch",
        "frame",
        json!({ "on": { "face": "base.start" },
                "entities": [rect("out", [0.0, 5.0], 16.0, 12.0), rect("in", [0.0, 5.0], 8.0, 6.0)] }),
    );
    feature(
        "add_extrude",
        "trench",
        json!({ "profile": "frame", "distance_mm": 3, "direction": "reverse", "operation": "cut" }),
    );
    let features = run.part(part)["features"].clone();
    let features = features.as_array().unwrap();
    let mut dragged = Vec::new();
    for id in ["base", "trench", "blind", "peg"] {
        for size in sizes(json!({ "feature": id })) {
            let Some(moves) = size["moves"].as_f64() else {
                continue;
            };
            let face = &size["faces"][0];
            let ask = json!({ "part": part, "what": "area", "refs": [{ "face": face }] });
            let call = json!({ "tool": "measure", "input": ask });
            let area = run.invoke("read_call", call).unwrap()["measure"]["area_mm2"].clone();
            // The one that is named stands for all that move with it: a
            // shape's other side, and each copy.
            let own = size["field"].as_str().unwrap();
            let sides = if own.starts_with("entities") { 2 } else { 1 };
            let count = size["faces"].as_array().unwrap().len() * sides;
            let (by, holder) = (0.5, size["feature"].as_str().unwrap());
            let to = size["value"].as_f64().unwrap() + by;
            let inputs = &features.iter().find(|f| f["id"] == holder).unwrap()["inputs"];
            let set = json!({ "part": part, "id": holder, "set": with_field(inputs, own, to) });
            let draft = run
                .invoke(
                    "edit_calls_preview",
                    json!({ "calls": [{ "tool": "set_feature", "input": set }],
                            "based_on": run.slices()["project"]["revision"] }),
                )
                .unwrap();
            let grown = &draft["result"]["measure"]["volume_change_mm3"];
            let grown = grown.as_f64().unwrap_or_else(|| panic!("{size}: {draft}"));
            let wanted = moves * by * area.as_f64().unwrap() * count as f64;
            assert!(
                (grown - wanted).abs() < 0.12 * wanted.abs(),
                "{size}: the part grows by {grown} mm³, not {wanted}"
            );
            dragged.push(format!("{holder} {}", size["name"].as_str().unwrap()));
        }
    }
    assert_eq!(
        dragged,
        [
            "base distance_mm",
            "outline r.length_mm",
            "outline r.width_mm",
            "trench distance_mm",
            "frame out.length_mm",
            "frame out.width_mm",
            "frame in.length_mm",
            "frame in.width_mm",
            "blind depth_mm",
            "peg length_mm",
        ]
    );
    run.stop();
}

/// A drag on a parameter's size changes all that uses the parameter
/// (ACW-151; F-107). So a face that it also places, or carries along, goes
/// as far as the core says: a side of a bar that is drawn from its other
/// end, a block on a plate as thick as it, and the floor of a hole in it.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_parameter_moves_a_face_as_far_as_the_core_says() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = window::start(dir.path(), None);
    let part = "bar";
    let feature = |tool: &str, id: &str, mut input: Value| {
        input["part"] = json!(part);
        input["id"] = json!(id);
        input["intent"] = json!("A bar to drag");
        run.edit(tool, input);
    };
    let set = |name: &str, mm: f64| {
        run.edit(
            "set_parameter",
            json!({ "name": name, "value": format!("{mm} mm") }),
        );
    };
    let from_its_end = |on: Value, length: Value, width: f64| {
        json!({ "on": on, "entities": [{ "id": "r", "rect": {
            "centre_mm": [{ "expr": "long / 2" }, 0], "length_mm": length, "width_mm": width } }] })
    };
    let thick = json!({ "expr": "thick" });
    run.edit("create_part", json!({ "part": part }));
    set("long", 20.0);
    set("thick", 6.0);
    feature(
        "add_sketch",
        "outline",
        from_its_end(json!({ "plane": "XY" }), json!({ "expr": "long" }), 12.0),
    );
    feature(
        "add_extrude",
        "base",
        json!({ "profile": "outline", "distance_mm": thick, "operation": "new" }),
    );
    feature(
        "add_sketch",
        "square",
        from_its_end(json!({ "face": "base.end" }), json!(8), 8.0),
    );
    feature(
        "add_extrude",
        "block",
        json!({ "profile": "square", "distance_mm": thick, "operation": "add" }),
    );
    feature(
        "add_hole",
        "bore",
        json!({ "on": { "face": "block.end" }, "kind": "plain", "diameter_mm": 3, "depth_mm": thick,
                "at": [{ "id": "a", "at_mm": [{ "expr": "long / 2" }, 0] }] }),
    );
    // Where a face stands that looks along X (0) or up (2).
    let stands = |face: &str, axis: usize| {
        let ask = json!({ "part": part, "what": "bbox", "refs": [{ "face": face }] });
        let call = json!({ "tool": "measure", "input": ask });
        let box_mm = run.invoke("read_call", call).unwrap()["measure"]["bbox_mm"].clone();
        let [low, high] = ["min", "max"].map(|end| box_mm[end][axis].as_f64().unwrap());
        assert!(high - low < 1e-3, "{face} is flat: {box_mm}");
        high
    };
    for (face, size, axis, name, to, wanted) in [
        ("base.side[r.east]", "r.length_mm", 0, "long", 23.0, 1.0),
        ("base.end", "distance_mm", 2, "thick", 7.0, 1.0),
        ("block.end", "distance_mm", 2, "thick", 8.0, 2.0),
        ("bore[a].floor", "depth_mm", 2, "thick", 9.0, 1.0),
    ] {
        let asked = json!({ "part": part, "reference": { "face": face } });
        let sizes = run.invoke("model_sizes", asked).unwrap();
        let sizes = sizes.as_array().unwrap();
        let shown = sizes.iter().find(|shown| shown["name"] == size).unwrap();
        assert_eq!(shown["faces"][0], face);
        assert_eq!(shown["moves"], json!(wanted), "{face}");
        let (was, value) = (stands(face, axis), shown["value"].as_f64().unwrap());
        set(name, to);
        let went = stands(face, axis) - was;
        assert!(
            (went - wanted * (to - value)).abs() < 1e-3,
            "{face} went {went} mm from {value} to {to}"
        );
    }
    run.stop();
}

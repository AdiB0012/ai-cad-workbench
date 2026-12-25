//! The flow "Print feedback" (spec section 2, R1; UC-09), end to end
//! through the app's IPC with the real geometry worker: a printed part that
//! does not fit, the user's report, the app's correction and the reprint of
//! what is outdated (F-904, AC-17), also in the next session, which opens
//! with the project's plan (F-901, AC-20). No AI takes part: the report is
//! the user's word, and the rules engine works out the correction (AD-04).
//!
//! The test needs the worker's Python in `ACW_PYTHON` (tests/rebuild.rs says
//! how to get it). `python tools/run_tests.py feedback` finds or stages one
//! and runs it.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod window;

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use window::Run;

/// How long a part's checks may take, the kernel's first load included.
const CHECKS: Duration = Duration::from_secs(180);

/// A 60 x 40 x 10 mm plate named `part`, made by hand, with the holes
/// `holes`: id, size of the heat insert and where.
fn plate(run: &Run, part: &str, holes: &[(&str, &str, [f64; 2])]) {
    run.edit("create_part", json!({ "part": part }));
    let corners = [[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]];
    let sides: Vec<Value> = (0..4)
        .map(|i| {
            json!({ "id": format!("e{i}"),
                    "line": { "from_mm": corners[i], "to_mm": corners[(i + 1) % 4] } })
        })
        .collect();
    run.edit(
        "add_sketch",
        json!({ "part": part, "id": "outline", "intent": "The plate's outline",
                "on": { "plane": "XY" }, "entities": sides }),
    );
    run.edit(
        "add_extrude",
        json!({ "part": part, "id": "body", "intent": "The plate", "profile": "outline",
                "distance_mm": 10, "operation": "new" }),
    );
    for (id, size, at) in holes {
        run.edit(
            "add_hole",
            json!({ "part": part, "id": id, "intent": "Holds the other part's screw",
                    "on": { "face": "body.end" }, "kind": "heat_insert", "size": size,
                    "at": [{ "id": "a", "at_mm": at }] }),
        );
    }
}

/// Waits until `part` has passed its checks, which follow an edit.
fn checked(run: &Run, part: &str) {
    let asked = Instant::now();
    while run.status(part) != "checked" {
        assert!(asked.elapsed() < CHECKS, "{}", run.part(part));
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Exports `part` for the slicer and marks it as printed: the record's id.
fn print(run: &Run, part: &str) -> u64 {
    checked(run, part);
    run.export_slicer(part);
    assert_eq!(run.status(part), "print_ready");
    let printed = run.edit("record_print", json!({ "part": part, "result": "ok" }));
    printed["record"].as_u64().unwrap()
}

fn report(run: &Run, record: u64, fits: Value) {
    run.edit("report_fit", json!({ "record": record, "fits": fits }));
}

/// What the app proposes for `part`. It changes nothing.
fn proposed(run: &Run, part: &str) -> Value {
    let based_on = run.slices()["project"]["revision"].clone();
    let answer = run
        .invoke(
            "edit_preview",
            json!({ "tool": "propose_fit_correction", "input": { "part": part },
                    "based_on": based_on }),
        )
        .unwrap();
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(run.slices()["project"]["revision"], based_on);
    answer["measure"].clone()
}

/// The diameter of `feature`'s hole in the committed part, as the kernel
/// measures its wall.
fn diameter(run: &Run, part: &str, feature: &str) -> f64 {
    let wall = json!({ "part": part, "what": "radius",
                       "refs": [{ "face": format!("{feature}[a].wall") }] });
    let answer = run
        .invoke("read_call", json!({ "tool": "measure", "input": wall }))
        .unwrap();
    assert_eq!(answer["ok"], true, "{answer}");
    2.0 * answer["measure"]["radius_mm"].as_f64().unwrap()
}

fn near(got: f64, want: f64) {
    assert!((got - want).abs() < 1e-6, "{got} is not {want}");
}

/// The fit table of PLA on the P1S, as Settings shows it.
fn pla(run: &Run) -> Value {
    let tables = run.slices()["fits"]["tables"].clone();
    let table = tables
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["printer"] == "bambu-lab-p1s" && t["material"] == "pla");
    table.unwrap().clone()
}

/// AC-17: a hole reported too tight brings a correction of this part, and
/// the reprint fits. The old print is outdated.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_hole_too_tight_is_corrected_in_the_part_and_the_reprint_fits() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = window::start(dir.path(), None);
    plate(
        &run,
        "mount",
        &[("front", "M3", [15.0, 20.0]), ("rear", "M4", [45.0, 20.0])],
    );
    let first = print(&run, "mount");
    near(diameter(&run, "mount", "front"), 4.404);
    let rear = diameter(&run, "mount", "rear");

    // The front insert goes in with too much force: the user measures its
    // hole. The rear one fits.
    report(
        &run,
        first,
        json!([{ "feature": "front", "fit": "too_tight", "measured_mm": 4.1 },
               { "feature": "rear", "fit": "fits" }]),
    );
    assert_eq!(run.status("mount"), "printed");
    assert_eq!(run.part("mount")["fits_off"], json!(["front"]));

    // One of two holes is off, so the app recommends the change to the
    // part, and the change to the table is there too.
    let proposal = proposed(&run, "mount");
    assert_eq!(proposal["recommended"], "this_part", "{proposal}");
    let change = &proposal["this_part"][0];
    assert_eq!(change["feature"], "front");
    assert_eq!(change["was_mm"], 4.404);
    let now = change["now_mm"].as_f64().unwrap();
    assert!(now > 4.404, "{proposal}");

    run.edit("propose_fit_correction", json!({ "part": "mount" }));
    near(diameter(&run, "mount", "front"), now);
    near(diameter(&run, "mount", "rear"), rear);
    let mount = run.part("mount");
    assert_eq!(mount["prints"][0]["outdated"], true, "{mount}");
    assert_eq!(mount["fits_off"], json!([]), "{mount}");

    // The reprint fits, so the part is Fit confirmed. The project keeps
    // both prints and what was said of them.
    let second = print(&run, "mount");
    report(
        &run,
        second,
        json!([{ "feature": "front", "fit": "fits" }, { "feature": "rear", "fit": "fits" }]),
    );
    assert_eq!(run.status("mount"), "fit_confirmed");
    run.invoke("project_close", json!({})).unwrap();
    run.invoke(
        "project_open",
        json!({ "folder": run.project.to_str().unwrap() }),
    )
    .unwrap();
    let mount = run.part("mount");
    assert_eq!(mount["lifecycle"]["status"], "fit_confirmed", "{mount}");
    assert_eq!(mount["prints"][0]["confirmed"], true, "{mount}");
    let past = &mount["prints"][1]["past"][0];
    assert_eq!(
        (&past["feature"], &past["fit"], &past["measured_mm"]),
        (&json!("front"), &json!("too_tight"), &json!(4.1)),
        "{mount}"
    );
    run.stop();
}

/// AC-20: a new session opens the project with its plan, every part at its
/// true status, and an edit puts a printed part on the reprint list with the
/// edit's name. The window's own test shows the page
/// (`ui/tests/start-page.spec.ts`).
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_new_session_opens_with_the_plan_and_what_to_print_again() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = window::start(dir.path(), None);
    for part in ["mount", "arm", "lid"] {
        plate(&run, part, &[("front", "M3", [15.0, 20.0])]);
    }
    run.edit(
        "set_project_plan",
        json!({
            "items": [
                { "id": "coupon", "name": "Print the fit coupon", "task": true, "done": true },
                { "id": "nose" },
                { "id": "mount", "needs": ["coupon"] },
                { "id": "lid", "needs": ["mount"] },
                { "id": "arm", "needs": ["mount"] }
            ],
            "questions": [
                { "id": "tip", "question": "Is the tip soft?", "proposal": "Yes, of TPU", "blocks": ["nose"] }
            ]
        }),
    );
    let fits = json!([{ "feature": "front", "fit": "fits" }]);
    let first = print(&run, "mount");
    report(&run, first, fits);
    print(&run, "arm");
    checked(&run, "lid");
    run.close_for_good();
    run.stop();

    let run = window::launch(dir.path(), None);
    let folder = run.project.to_str().unwrap().to_string();
    run.invoke("project_open", json!({ "folder": &folder }))
        .unwrap();
    checked(&run, "lid");
    let plan = |run: &Run| {
        let plan = run.slices()["plan"].clone();
        let status = |item: &Value| (item["id"].clone(), item["status"].clone());
        let items = plan["items"].as_array().unwrap().iter().map(status);
        (items.collect::<Vec<_>>(), plan["next"].clone())
    };
    let kept = (
        vec![
            (json!("coupon"), Value::Null),
            (json!("nose"), json!("planned")),
            (json!("mount"), json!("fit_confirmed")),
            (json!("lid"), json!("checked")),
            (json!("arm"), json!("printed")),
        ],
        // How the arm fits is asked first. The nose waits for an answer.
        json!(["arm", "lid"]),
    );
    assert_eq!(plan(&run), kept);
    let recent = run.slices()["recent"]["items"][0].clone();
    assert!(recent["opened_before"].is_string(), "{recent}");

    // The user makes the mount thicker.
    run.edit(
        "set_feature",
        json!({ "part": "mount", "id": "body", "set": { "distance_mm": 12 } }),
    );
    checked(&run, "mount");
    let reprint = |run: &Run| {
        let parts = run.slices()["parts"].clone();
        let parts = parts.as_array().unwrap();
        let old = parts.iter().filter(|p| p["lifecycle"]["outdated"] == true);
        old.map(|p| (p["id"].clone(), p["prints"][0]["outdated_by"].clone()))
            .collect::<Vec<_>>()
    };
    let changed = [(json!("mount"), json!("set_feature"))];
    assert_eq!(reprint(&run), changed);
    assert_eq!(plan(&run).1, json!(["arm", "mount", "lid"]));
    let based_on = run.slices()["project"]["revision"].clone();
    run.invoke("edit_undo", json!({ "based_on": based_on }))
        .unwrap();
    assert_eq!((reprint(&run), plan(&run)), (Vec::new(), kept));

    // The session after it knows both, too.
    let based_on = run.slices()["project"]["revision"].clone();
    run.invoke("edit_redo", json!({ "based_on": based_on }))
        .unwrap();
    run.invoke("project_close", json!({})).unwrap();
    run.invoke("project_open", json!({ "folder": &folder }))
        .unwrap();
    checked(&run, "mount");
    assert_eq!(reprint(&run), changed);
    run.stop();
}

/// UC-09: two holes too tight point at the fit table. Correcting it names
/// the other parts it changes, and each of their prints is outdated until
/// it is printed again.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn holes_too_tight_correct_the_fit_table_and_name_the_parts_to_reprint() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = window::start(dir.path(), None);
    plate(
        &run,
        "mount",
        &[("front", "M3", [15.0, 20.0]), ("rear", "M4", [45.0, 20.0])],
    );
    plate(&run, "lid", &[("corner", "M3", [30.0, 20.0])]);
    let mount = print(&run, "mount");
    print(&run, "lid");
    let tight = json!([{ "feature": "front", "fit": "too_tight" },
                       { "feature": "rear", "fit": "too_tight" }]);
    report(&run, mount, tight);

    let proposal = proposed(&run, "mount");
    assert_eq!(proposal["recommended"], "fit_table", "{proposal}");
    let both = json!(["lid", "mount"]);
    assert_eq!(proposal["fit_table"]["parts"], both, "{proposal}");
    let default = pla(&run);
    let done = run.change(
        "fit_table_correct",
        json!({ "part": "mount", "label": "Correct the fit table" }),
    );
    assert_eq!(done["parts"], both, "{done}");
    let table = pla(&run);
    assert_eq!(table["corrected"], true, "{table}");
    assert!(table["hole_shrink_mm"].as_f64() > default["hole_shrink_mm"].as_f64());
    assert_eq!(run.undo()[0], "Correct the fit table");
    let front = diameter(&run, "mount", "front");
    assert!(front > 4.404);
    near(diameter(&run, "lid", "corner"), front);
    for part in ["mount", "lid"] {
        let shown = run.part(part);
        assert_eq!(shown["prints"][0]["outdated"], true, "{shown}");
        // F-905: the reprint list names the edit for both parts.
        assert_eq!(
            shown["prints"][0]["outdated_by"], "Correct the fit table",
            "{shown}"
        );
        assert_eq!(shown["lifecycle"]["outdated"], true, "{shown}");
        let again = print(&run, part);
        let fits: Vec<Value> = run.part(part)["prints"][0]["fits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| json!({ "feature": row["feature"], "fit": "fits" }))
            .collect();
        report(&run, again, json!(fits));
        assert_eq!(run.status(part), "fit_confirmed");
    }

    run.stop();
}

/// F-904: a correction holds at the size that was printed. Moved to another
/// size the hole is drawn as designed again, and the Checks tab says so;
/// moved back, or undone, it takes the correction again.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_corrected_hole_at_another_size_takes_no_correction() {
    let dir = tempfile::TempDir::new().unwrap();
    let run = window::start(dir.path(), None);
    plate(&run, "mount", &[]);
    run.edit(
        "add_hole",
        json!({ "part": "mount", "id": "vent", "intent": "Lets warm air out",
                "on": { "face": "body.end" }, "kind": "plain", "diameter_mm": 5,
                "depth_mm": "through", "at": [{ "id": "a", "at_mm": [30, 20] }] }),
    );
    let first = print(&run, "mount");
    let tight = json!([{ "feature": "vent", "fit": "too_tight" }]);
    report(&run, first, tight);
    run.edit("propose_fit_correction", json!({ "part": "mount" }));
    near(diameter(&run, "mount", "vent"), 5.1);

    // The size becomes a parameter, which moves nothing.
    run.edit(
        "make_parameter",
        json!({ "name": "vent_d", "intent": "The vent's diameter", "part": "mount",
                "id": "vent", "field": "diameter_mm" }),
    );
    near(diameter(&run, "mount", "vent"), 5.1);
    let waiting = || {
        let checks = run.slices()["checks"].clone();
        let mount = checks.as_array().unwrap().iter();
        let mut mount = mount.filter(|c| c["part"] == "mount");
        mount.next().unwrap()["waiting_corrections"].clone()
    };
    let resize = |expression: &str| {
        run.edit(
            "set_parameter",
            json!({ "name": "vent_d", "value": expression, "intent": "Another size" }),
        );
    };
    assert_eq!(waiting(), json!([]));

    resize("8 mm");
    near(diameter(&run, "mount", "vent"), 8.0);
    let noted = json!([{ "feature": "vent", "made_at_mm": 5.0, "now_mm": 8.0,
                         "from_table": false }]);
    assert_eq!(waiting(), noted);
    // It is a note: the part is Checked as any other.
    checked(&run, "mount");
    resize("5 mm");
    near(diameter(&run, "mount", "vent"), 5.1);
    assert_eq!(waiting(), json!([]));

    // An undo brings it back as well.
    resize("8 mm");
    let based_on = run.slices()["project"]["revision"].clone();
    run.invoke("edit_undo", json!({ "based_on": based_on }))
        .unwrap();
    near(diameter(&run, "mount", "vent"), 5.1);
    assert_eq!(waiting(), json!([]));

    // The project's files keep what waits, and at which size.
    resize("8 mm");
    let folder = json!({ "folder": run.project.to_str().unwrap() });
    run.invoke("project_close", json!({})).unwrap();
    run.invoke("project_open", folder).unwrap();
    near(diameter(&run, "mount", "vent"), 8.0);
    assert_eq!(waiting(), noted);
    resize("5 mm");
    near(diameter(&run, "mount", "vent"), 5.1);
    assert_eq!(waiting(), json!([]));
    run.stop();
}

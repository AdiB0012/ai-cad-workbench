//! `add_body_over` on the command path (F-704, F-101, F-709, AD-04): a body
//! over a model the user brought in is one undo step of ordinary features. The
//! tool fills in what the call leaves out from the model's size, the license
//! of the model goes with the body, and what cannot be followed is refused in
//! plain words. The worker's own answers are tested in
//! `crates/acw-app/tests/imported_files.rs`.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, ProjectState, Transactions};
use acw_tools::log::to_line;
use acw_tools::tools::export::{Exported, Format};
use acw_tools::{
    Asked, CommandPath, CoreExecutor, Envelope, ErrorCode, FileActionLog, Geometry, MemoryLog,
    Past, Registry, Request, SetBy, Sinks, Story, Timeline, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-28T10:00:00Z";
const MODEL: &str = "3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855a.stl";

/// A stand-in for the worker. The model is 300 x 120 x 60 mm, its nose at
/// x = -100, and `sections` follow it as a box: what the core asked for is
/// kept, and `instead` answers in its place.
#[derive(Clone, Default)]
struct Kernel {
    asked: Arc<Mutex<Vec<Value>>>,
    instead: Arc<Mutex<Option<Value>>>,
}

const LOW: [f64; 3] = [-100.0, -60.0, 5.0];
const HIGH: [f64; 3] = [200.0, 60.0, 65.0];

fn bbox() -> Value {
    json!({ "min": LOW, "max": HIGH, "size": [300.0, 120.0, 60.0] })
}

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let (mut bodies, mut beside, mut made) = (json!({}), json!({}), vec![]);
        for feature in request["features"].as_array().unwrap() {
            let id = feature["id"].as_str().unwrap();
            let mut names = vec![];
            match feature["type"].as_str().unwrap() {
                "import" => {
                    beside[id] = json!({ "imported": true, "bbox_mm": bbox(), "solids": 0,
                        "faces": 200, "names": {}, "frames": {} });
                }
                "loft" | "extrude" => {
                    let body = feature["body"].as_str().unwrap();
                    bodies[body] = json!({ "volume_mm3": 9000.0, "bbox_mm": bbox() });
                    names.push(format!("{id}.start"));
                }
                "shell" => {
                    let body = feature["body"].as_str().unwrap();
                    bodies[body]["volume_mm3"] = json!(1000.0);
                    names.push(format!("{id}.inner[skin.start]"));
                }
                _ => {}
            }
            made.push(json!({ "id": id, "faces_made": names }));
        }
        let mut out = json!({ "part": request["part"], "bodies": bodies, "features": made,
            "references": [] });
        if beside != json!({}) {
            out["standard_parts"] = beside;
        }
        Ok(out)
    }

    fn query(&mut self, request: &Value) -> Result<Value, ToolError> {
        let measure = request["measure"].clone();
        self.asked.lock().unwrap().push(measure.clone());
        if let Some(answer) = self.instead.lock().unwrap().clone() {
            return Ok(answer);
        }
        let mm = |key: &str| measure[key].as_f64().unwrap();
        let steps = ((mm("to_mm") - mm("from_mm")) / mm("every_mm")).round();
        let at: Vec<f64> = (0..=steps as i32)
            .map(|i| mm("from_mm") + f64::from(i) * (mm("to_mm") - mm("from_mm")) / steps)
            .collect();
        let line = match measure.get("above_mm") {
            Some(level) => json!([[60.0, level], [0.0, 65.0], [-60.0, level]]),
            None => json!([[0.0, 5.0], [60.0, 35.0], [0.0, 65.0], [-60.0, 35.0]]),
        };
        let points = vec![line; at.len()];
        Ok(
            json!({ "sections": { "at_mm": at, "points_mm": points, "middle_mm": 0.0,
            "off": { "usual_mm": 0.2, "most_mm": 1.5, "at_mm": 40.0 } } }),
        )
    }

    fn export(
        &mut self,
        _request: &Value,
        _format: Format,
        _label: &acw_tools::geometry::FileLabel,
    ) -> Result<Exported, ToolError> {
        Ok(serde_json::from_value(json!({
            "file": "exports/cover.stl", "version": "00", "bytes": 9, "triangles": 12,
            "volume_mm3": 1000.0
        }))
        .unwrap())
    }
}

fn call(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let based_on = path.transactions().revision();
    let request = Request {
        tool,
        input: &input,
        confirmation: None,
        at: AT,
    };
    let mut log = MemoryLog::default();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut log,
    };
    path.hand(request, tool, based_on, &mut sinks)
}

/// A part `cover` that holds the model `car`, whose license keeps it from
/// being passed on unless `may_share`.
fn project(kernel: &Kernel, may_share: bool) -> CommandPath {
    let mut state = ProjectState::new();
    let empty = json!({ "schema_version": 1, "part": "cover", "bodies": [], "features": [] });
    state
        .apply(&ChangeSet::default().set_part("cover", empty))
        .unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(kernel.clone()),
        Transactions::new(state, 1),
    );
    let kept = json!({ "file": MODEL, "name": "car.stl", "bytes": 1200, "may_share": may_share });
    assert!(call(&mut path, "keep_reference", kept).ok);
    let import = json!({ "part": "cover", "id": "car", "intent": "To draw over", "file": MODEL,
        "on": { "plane": "XY" } });
    let made = call(&mut path, "add_import", import);
    assert!(made.ok, "{:?}", made.error);
    path
}

/// The call with `more` on top.
fn over(more: Value) -> Value {
    let mut input = json!({ "part": "cover", "id": "skin", "over": "car",
        "intent": "The outside of the car" });
    for (key, value) in more.as_object().unwrap() {
        input[key] = value.clone();
    }
    input
}

fn features(path: &CommandPath) -> Vec<Value> {
    let graph = path.transactions().state().part("cover").unwrap();
    graph["features"].as_array().unwrap()[1..].to_vec()
}

fn error(envelope: Envelope) -> ToolError {
    assert!(!envelope.ok);
    envelope.error.unwrap()
}

#[test]
fn a_body_is_sections_a_loft_and_a_shell_in_one_undo_step() {
    let kernel = Kernel::default();
    let mut path = project(&kernel, true);
    let steps = path.transactions().undo_labels().count();

    let made = call(
        &mut path,
        "add_body_over",
        over(json!({ "flat_at_mm": 12, "wall_mm": 1.6, "every_mm": 100 })),
    );

    assert!(made.ok, "{:?}", made.error);
    assert_eq!(path.transactions().undo_labels().count(), steps + 1);
    let made_features = features(&path);
    let kinds: Vec<&str> = made_features
        .iter()
        .map(|f| f["type"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        ["sketch", "sketch", "sketch", "sketch", "loft", "shell"]
    );
    let first = &made_features[0];
    assert_eq!(first["id"], "skin_1");
    assert_eq!(first["on"], json!({ "plane": "YZ", "offset": "-100 mm" }));
    assert!(made_features[..4].iter().all(|f| f["drawn_over"] == MODEL));
    assert_eq!(
        first["entities"],
        json!([
            { "id": "skin", "spline": { "points": [
                ["60 mm", "12 mm"], ["0 mm", "65 mm"], ["-60 mm", "12 mm"]] } },
            { "id": "under", "line": { "from": ["-60 mm", "12 mm"], "to": ["60 mm", "12 mm"] } }
        ])
    );
    let loft = &made_features[4];
    assert_eq!(loft["id"], "skin");
    assert_eq!(
        loft["profiles"],
        json!(["skin_1", "skin_2", "skin_3", "skin_4"])
    );
    let shell = &made_features[5];
    assert_eq!(shell["id"], "skin_hollow");
    assert_eq!(shell["open"], json!([{ "face": "skin.side[under]" }]));
    assert_eq!(shell["thickness"], "1.6 mm");

    // What came out, and how far it lies from the model.
    assert_eq!(made.measure["body"], "main");
    assert_eq!(made.measure["section_count"], 4);
    assert_eq!(made.measure["every_mm"], 100.0);
    assert_eq!(made.measure["left_out_mm"], 0.0);
    assert_eq!(made.measure["most_off_mm"], 1.5);
    assert_eq!(made.measure["most_off_at_mm"], 40.0);
    assert_eq!(made.measure["volume_mm3"], 1000.0);
    assert_eq!(
        made.measure["faces_made"],
        json!(["skin.start", "skin_hollow.inner[skin.start]"])
    );
}

#[test]
fn what_the_call_leaves_out_comes_from_the_models_size() {
    let kernel = Kernel::default();
    let mut path = project(&kernel, true);
    let asked = |more: Value, path: &mut CommandPath| {
        let made = call(path, "add_body_over", over(more));
        assert!(made.ok, "{:?}", made.error);
        kernel.asked.lock().unwrap().pop().unwrap()
    };

    // The longest side, from end to end in 20 steps, and a thirtieth of the
    // 120 mm across.
    let plain = asked(json!({}), &mut path);
    assert_eq!(
        plain,
        json!({ "what": "sections", "feature": "car", "axis": "x", "from_mm": -100.0,
            "to_mm": 200.0, "loose": [true, true], "every_mm": 15.0, "detail_mm": 4.0,
            "undercuts": false, "mirrored": true })
    );

    // A thick wall needs a coarser outline to have room for a hollow, and a
    // place the call names is no loose end. A second body has its own name.
    let more = json!({ "id": "nose", "wall_mm": { "expr": "1 mm + 1 mm" }, "to_mm": -20,
        "mirrored": false });
    let nose = asked(more, &mut path);
    assert_eq!(nose["detail_mm"], 6.0);
    assert_eq!(nose["wall_mm"], 2.0);
    assert_eq!(nose["every_mm"], 4.0);
    assert_eq!(nose["loose"], json!([true, false]));
    assert_eq!(nose["mirrored"], false);
    let made = features(&path);
    let nose = made.iter().find(|f| f["id"] == "nose").unwrap();
    assert_eq!(nose["body"], "nose");
    let hollow = made.iter().find(|f| f["id"] == "nose_hollow").unwrap();
    assert_eq!(hollow["body"], "nose");
    // Round all about, so it opens at its end.
    assert_eq!(hollow["open"], json!([{ "face": "nose.end" }]));
    let section = made.iter().find(|f| f["id"] == "nose_1").unwrap();
    assert_eq!(section["entities"][0]["spline"]["closed"], true);
}

/// A pointed nose, or a model in two pieces: the body follows only what hangs
/// together, and says how much of the model it leaves out.
#[test]
fn a_body_shorter_than_the_model_says_so() {
    let kernel = Kernel::default();
    let mut path = project(&kernel, true);
    let round = json!([[0.0, 5.0], [60.0, 35.0], [0.0, 65.0], [-60.0, 35.0]]);
    *kernel.instead.lock().unwrap() = Some(json!({ "sections": {
        "at_mm": [-47.5, 70.0, 187.5], "points_mm": [round, round, round], "middle_mm": 0.0,
        "off": { "usual_mm": 0.2, "most_mm": 1.5, "at_mm": 40.0 } } }));

    let made = call(&mut path, "add_body_over", over(json!({})));

    assert!(made.ok, "{:?}", made.error);
    assert_eq!(made.measure["from_mm"], -47.5);
    assert_eq!(made.measure["left_out_mm"], 65.0);
}

#[test]
fn sections_along_the_other_axes_lie_where_the_model_does() {
    let mut path = project(&Kernel::default(), true);
    let along_y = over(json!({ "id": "a", "along": "Y", "every_mm": 60 }));
    let along_z = over(json!({ "id": "b", "along": "Z", "every_mm": 20 }));
    assert!(call(&mut path, "add_body_over", along_y).ok);
    assert!(call(&mut path, "add_body_over", along_z).ok);

    let made = features(&path);
    let on = |id: &str| made.iter().find(|f| f["id"] == id).unwrap()["on"].clone();
    // The normal of XZ looks along -Y.
    assert_eq!(on("a_1"), json!({ "plane": "XZ", "offset": "60 mm" }));
    assert_eq!(on("a_3"), json!({ "plane": "XZ", "offset": "-60 mm" }));
    assert_eq!(on("b_1"), json!({ "plane": "XY", "offset": "5 mm" }));
}

/// F-103: over a model as large as the real thing the body holds the sizes of
/// the real thing, so it stays on the model at another scale, wherever the
/// model was put. The wall stays as thick as it is.
#[test]
fn a_body_over_a_full_size_model_follows_the_scale() {
    let mut path = project(&Kernel::default(), true);
    let state = |path: &CommandPath| path.transactions().state().clone();
    let place = json!({ "part": "cover", "id": "car",
        "set": { "full_size": true, "at_mm": [20, 0], "offset_mm": -5 } });
    assert!(call(&mut path, "set_feature", place).ok);
    assert!(call(&mut path, "set_scale", json!({ "one_to": 10 })).ok);
    let more = json!({ "flat_at_mm": 12, "wall_mm": 1.6, "every_mm": 100 });
    let made = call(&mut path, "add_body_over", over(more));
    assert!(made.ok, "{:?}", made.error);

    let made = features(&path);
    // The model stands at (20, 0, -5), and that point stays.
    assert_eq!(
        made[0]["on"],
        json!({ "plane": "YZ", "offset": "-1200 mm / scale + 20 mm" })
    );
    assert_eq!(
        made[0]["entities"][0]["spline"]["points"],
        json!([
            ["600 mm / scale", "170 mm / scale - 5 mm"],
            ["0 mm", "700 mm / scale - 5 mm"],
            ["-600 mm / scale", "170 mm / scale - 5 mm"]
        ])
    );
    assert_eq!(made[5]["thickness"], "1.6 mm");

    let request = |path: &CommandPath| {
        let state = state(path);
        let values = state.params().evaluate();
        let build = acw_core::rebuild::part_build(&state, "cover", &values);
        build.unwrap().unwrap().request["features"].clone()
    };
    let before = request(&path);
    assert!(call(&mut path, "set_scale", json!({ "one_to": 20 })).ok);
    let after = request(&path);
    assert_eq!(before[1]["on"]["offset_mm"], -100.0);
    assert_eq!(after[1]["on"]["offset_mm"], -40.0);
    assert_ne!(before[1]["entities"], after[1]["entities"]);
    assert_eq!(before[6], after[6], "the wall is the same");
}

#[test]
fn the_license_stays_when_the_model_goes() {
    let mut path = project(&Kernel::default(), false);
    assert!(call(&mut path, "add_body_over", over(json!({ "every_mm": 100 }))).ok);
    let gone = call(
        &mut path,
        "delete_feature",
        json!({ "part": "cover", "id": "car" }),
    );
    assert!(gone.ok, "{:?}", gone.error);

    let warns = |path: &mut CommandPath| {
        assert!(path.transactions().state().reference(MODEL).is_some());
        let export = json!({ "part": "cover", "format": "stl" });
        let exported = call(path, "export", export);
        assert!(exported.ok, "{:?}", exported.error);
        let codes: Vec<&str> = exported.warnings.iter().map(|w| w.code.as_str()).collect();
        assert!(codes.contains(&"REFERENCE_LICENSE"), "{codes:?}");
    };
    warns(&mut path);

    // The outlines are what came from the model. So an edit of one keeps the
    // note, and so does another loft of the same sketches.
    let mut done = |tool: &str, input: Value| {
        let made = call(&mut path, tool, input);
        assert!(made.ok, "{tool}: {:?}", made.error);
    };
    let on = json!({ "plane": "YZ", "offset_mm": -99 });
    done(
        "set_feature",
        json!({ "part": "cover", "id": "skin_1", "set": { "on": on } }),
    );
    let dot = json!({ "id": "dot", "point": { "at_mm": [0, 40] } });
    done(
        "edit_sketch",
        json!({ "part": "cover", "id": "skin_2", "upsert": [dot] }),
    );
    done("delete_feature", json!({ "part": "cover", "id": "skin" }));
    done(
        "add_loft",
        json!({ "part": "cover", "id": "again", "intent": "Once more", "operation": "new",
            "profiles": ["skin_1", "skin_2", "skin_3", "skin_4"] }),
    );
    warns(&mut path);
    let graph = path.transactions().state().part("cover").unwrap();
    let drawn = graph["features"].as_array().unwrap().iter();
    let kept: Vec<_> = drawn.filter(|f| f["drawn_over"] == MODEL).collect();
    assert_eq!(kept.len(), 4);

    // With the last of them it is gone.
    for id in ["again", "skin_1", "skin_2", "skin_3", "skin_4"] {
        assert!(path.transactions().state().reference(MODEL).is_some());
        let gone = json!({ "part": "cover", "id": id });
        assert!(call(&mut path, "delete_feature", gone).ok, "{id}");
    }
    assert!(path.transactions().state().reference(MODEL).is_none());
}

#[test]
fn what_cannot_be_asked_for_is_refused_at_its_field() {
    let kernel = Kernel::default();
    let mut path = project(&kernel, true);
    let mut refused = |more: Value| {
        let err = error(call(&mut path, "add_body_over", over(more)));
        assert_eq!(err.code, ErrorCode::InvalidInput);
        (err.field.clone().unwrap(), err.message.clone())
    };
    for (more, field, says) in [
        (json!({ "over": "skin" }), "over", "no imported model"),
        (json!({ "part": "lid" }), "part", "no part"),
        (
            json!({ "from_mm": -120 }),
            "from_mm",
            "from -100 to 200 mm along X",
        ),
        (
            json!({ "to_mm": 201 }),
            "to_mm",
            "from -100 to 200 mm along X",
        ),
        (
            json!({ "from_mm": 20, "to_mm": 20 }),
            "to_mm",
            "not past its start",
        ),
        (json!({ "from_mm": 200 }), "from_mm", "no length"),
        (
            json!({ "from_mm": 50, "to_mm": 50.5 }),
            "to_mm",
            "no length",
        ),
        (
            json!({ "from_mm": 199.5, "to_mm": 200 }),
            "from_mm",
            "no length",
        ),
        (
            json!({ "flat_at_mm": -300 }),
            "flat_at_mm",
            "from 5 to 65 mm along Z",
        ),
        (
            json!({ "flat_at_mm": 66 }),
            "flat_at_mm",
            "from 5 to 65 mm along Z",
        ),
        (json!({ "every_mm": 0 }), "every_mm", "above 0"),
        (json!({ "every_mm": 5 }), "every_mm", "give 7.7 mm or more"),
        (
            json!({ "detail_mm": 1 }),
            "detail_mm",
            "smallest detail is 2.7 mm",
        ),
        (
            json!({ "wall_mm": { "expr": "thick" } }),
            "wall_mm",
            "thick",
        ),
        (
            json!({ "wall_mm": { "expr": "1 mm - 1 mm" } }),
            "wall_mm",
            "thicker than 0",
        ),
        (json!({ "open": ["end"] }), "open", "give wall_mm"),
        (
            json!({ "open": ["under"], "wall_mm": 1 }),
            "open",
            "flat_at_mm",
        ),
        (
            json!({ "open": ["end", "end"], "wall_mm": 1 }),
            "open",
            "listed twice",
        ),
        (json!({ "undercuts": true }), "undercuts", "flat underside"),
        (
            json!({ "along": "Z", "flat_at_mm": 10 }),
            "flat_at_mm",
            "no underside",
        ),
    ] {
        let (at, message) = refused(more.clone());
        assert_eq!(at, field, "{more}: {message}");
        assert!(message.contains(says), "{more}: {message}");
    }
    // The window words the ones about a number itself (NF-19).
    let mut why = |more: Value| json!(error(call(&mut path, "add_body_over", over(more))).why);
    for (more, least, most) in [
        (json!({ "from_mm": -120 }), "-100", "200"),
        // The end that can still move, and how far.
        (json!({ "from_mm": 200 }), "-100", "199"),
        (json!({ "from_mm": 50, "to_mm": 50.5 }), "51", "200"),
        (json!({ "from_mm": 199.5, "to_mm": 200 }), "-100", "199"),
        (json!({ "flat_at_mm": -300 }), "5", "65"),
    ] {
        let range = json!({ "kind": "out_of_range", "least": least, "most": most });
        assert_eq!(why(more), range);
    }
    let coarse = json!({ "kind": "out_of_range", "least": "7.7", "most": "300" });
    assert_eq!(why(json!({ "every_mm": 5 })), coarse);
    let fine = json!({ "kind": "out_of_range", "least": "2.7", "most": "120" });
    assert_eq!(why(json!({ "detail_mm": 1 })), fine);
    let unknown = json!({ "kind": "no_parameter", "name": "thick" });
    assert_eq!(why(json!({ "wall_mm": { "expr": "thick" } })), unknown);
    // None of them reached the worker.
    assert!(kernel.asked.lock().unwrap().is_empty());
}

#[test]
fn a_model_that_gives_no_outline_says_where_and_what_helps() {
    let kernel = Kernel::default();
    let mut path = project(&kernel, true);
    let mut answer = |answer: Value| {
        *kernel.instead.lock().unwrap() = Some(json!({ "sections": answer }));
        let flat = over(json!({ "flat_at_mm": 12, "undercuts": true, "wall_mm": 1.6 }));
        error(call(&mut path, "add_body_over", flat))
    };

    let nothing = answer(json!({ "none": "nothing", "at_mm": 80.0 }));
    assert_eq!(nothing.field.as_deref(), Some("over"));
    assert!(
        nothing
            .message
            .contains("at X 80 mm the model has nothing above Z 12 mm"),
        "{}",
        nothing.message
    );
    assert!(nothing.message.contains("smaller detail_mm"));
    assert_eq!(
        json!(nothing.why),
        json!({ "kind": "nothing_there", "along": "X", "at": "80", "detail": "4.8" })
    );
    let hangs = answer(json!({ "none": "hangs", "at_mm": 80.0 }));
    assert_eq!(hangs.field.as_deref(), Some("flat_at_mm"));
    assert!(hangs.message.contains("stays above Z 12 mm"));
    assert_eq!(
        json!(hangs.why),
        json!({ "kind": "no_underside", "along": "X", "at": "80", "level": "12" })
    );
    let tight = answer(json!({ "none": "tight", "at_mm": 80.0 }));
    assert_eq!(tight.field.as_deref(), Some("detail_mm"));
    assert!(
        tight
            .message
            .contains("a wall of 1.6 mm; give a detail_mm above 4.8 mm"),
        "{}",
        tight.message
    );
    assert_eq!(
        json!(tight.why),
        json!({ "kind": "too_tight", "along": "X", "at": "80", "wall": "1.6", "detail": "4.8" })
    );

    // An answer that is none is the worker's fault, not the user's.
    for broken in [json!({}), json!({ "at_mm": [1.0], "points_mm": [[]] })] {
        assert_eq!(answer(broken).code, ErrorCode::WorkerCrashed);
    }
    assert_eq!(features(&path).len(), 0);
}

/// The history of a project, as the app shares it with the command path.
struct Shared(Arc<Mutex<Timeline>>);

impl Story for Shared {
    fn set_by(&self, asked: &Asked<'_>) -> Option<SetBy> {
        let trace = self.0.lock().unwrap().trace(asked);
        trace.find(asked)
    }
}

/// F-208: the wall of the hollow goes by the call that laid the body, though
/// no call names the hollow, with the reason that call gave.
#[test]
fn the_wall_of_a_body_names_the_call_that_laid_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut file = FileActionLog::create(dir.path(), "a");
    let mut timeline = Timeline::new(0).in_log(file.path());
    timeline.add_past(Past::default());
    let timeline = Arc::new(Mutex::new(timeline));
    let mut path =
        project(&Kernel::default(), true).with_story(Box::new(Shared(Arc::clone(&timeline))));

    let mut log = MemoryLog::default();
    let mut hand = |tool: &str, input: Value| {
        let based_on = path.transactions().revision();
        let request = Request {
            tool,
            input: &input,
            confirmation: None,
            at: AT,
        };
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut log,
        };
        let done = path.hand(request, tool, based_on, &mut sinks);
        assert!(done.ok, "{:?}", done.error);
    };
    hand(
        "add_body_over",
        over(json!({ "wall_mm": 1.6, "every_mm": 100 })),
    );
    hand(
        "set_feature",
        json!({ "part": "cover", "id": "skin", "set": { "ruled": true } }),
    );
    for event in &log.events {
        let line = to_line(event);
        file.write(&line);
        timeline.lock().unwrap().line(&line);
    }

    let input = json!({ "part": "cover", "feature": "skin_hollow", "field": "thickness_mm" });
    let request = Request {
        tool: "explain_value",
        input: &input,
        confirmation: None,
        at: AT,
    };
    let why = path.read(request, &mut MemoryLog::default());
    assert!(why.ok, "{:?}", why.error);
    assert_eq!(why.measure["set_by"], json!({ "by": "user", "at": AT }));
    assert_eq!(why.measure["reason"]["text"], "The outside of the car");
}

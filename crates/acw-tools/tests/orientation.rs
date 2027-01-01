//! ACW-88 (F-506): how a part lies on the plate, on the command path. The
//! choice is kept with the part and is one undo step; the worker measures
//! and the rules score (AD-04); the checks and the file for the slicer take
//! the part as it lies.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex, RwLock};

use acw_checks::Check;
use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_print::Catalog;
use acw_tools::geometry::{FileLabel, Method};
use acw_tools::tools::export::{Exported, Format};
use acw_tools::{
    Actor, CommandPath, Confirmation, Context, Envelope, ErrorCode, Geometry, LibraryExecutor,
    MemoryLog, Registry, Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-23T10:00:00Z";

/// What the stand-in was asked to do, by method.
type Asked = Arc<Mutex<Vec<(&'static str, Value)>>>;

/// A stand-in for the worker with a wing section 60 mm deep, 10 mm thick and
/// `span` long, along Y. It lies on `wing.end` or `wing.start`; `wing.side[a]`
/// is not flat, and `wing.side[tip]` leans and is too small to be measured unasked.
/// At a span of 99 mm an edit has taken `wing.end` away. At 97 mm it has too,
/// and the worker cannot measure the ways. At 98 mm the worker crashes.
#[derive(Clone, Default)]
struct Wing {
    asked: Asked,
}

impl Wing {
    fn asked(&self, method: &str) -> Vec<Value> {
        let asked = self.asked.lock().unwrap();
        let of = asked.iter().filter(|(m, _)| *m == method);
        of.map(|(_, request)| request.clone()).collect()
    }

    fn forget(&self, method: &str) {
        self.asked.lock().unwrap().retain(|(m, _)| *m != method);
    }

    fn note(&self, method: &'static str, request: &Value) {
        self.asked.lock().unwrap().push((method, request.clone()));
    }
}

fn span(request: &Value) -> f64 {
    request
        .pointer("/features/1/distance_mm")
        .unwrap()
        .as_f64()
        .unwrap()
}

/// The box and the way up of the wing as `request` lays it, or why it
/// cannot.
fn lying(request: &Value) -> Option<Value> {
    let span = span(request);
    let lies = |up: [f64; 3], size: [f64; 3]| json!({ "up": up, "bbox_mm": { "min": [0.0, 0.0, 0.0], "max": size, "size": size } });
    let lost = |code: &str, face: &str, why: &str| json!({ "lost": { "code": code, "reference": face, "message": why } });
    let orientation = request.get("orientation")?;
    let on_end = |sign: f64| lies([0.0, sign, 0.0], [60.0, 10.0, span]);
    Some(match orientation.get("face").and_then(Value::as_str) {
        Some("wing.end") if span != 99.0 && span != 97.0 => on_end(1.0),
        Some("wing.side[tip]") => lies([0.0, 0.6, 0.8], [60.0, span, span]),
        Some("wing.start") => on_end(-1.0),
        Some("wing.side[a]") => lost("INVALID_INPUT", "wing.side[a]", "it is not flat"),
        Some(gone) => lost(
            "REF_NOT_FOUND",
            gone,
            "its faces were removed by feature 'wing'",
        ),
        None => match orientation["up"].as_str().unwrap() {
            "+Y" => on_end(1.0),
            "-Z" => lies([0.0, 0.0, -1.0], [60.0, span, 10.0]),
            up => panic!("the stand-in does not turn the wing {up}"),
        },
    })
}

impl Geometry for Wing {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.note("rebuild", request);
        let span = span(request);
        if span == 98.0 {
            return Err(ToolError::new(ErrorCode::WorkerCrashed, "it crashed"));
        }
        let mut result = json!({ "features": [], "bodies": { "main": {
            "volume_mm3": 290.0 * span,
            "bbox_mm": { "min": [0.0, 0.0, 0.0], "max": [60.0, span, 10.0] },
        } } });
        if let Some(orientation) = lying(request) {
            result["orientation"] = orientation;
        }
        Ok(result)
    }

    fn query(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.note("query", request);
        assert_eq!(request["measure"]["what"], "orientations");
        let span = span(request);
        if span == 97.0 {
            return Err(ToolError::new(ErrorCode::KernelFailed, "it has no mesh"));
        }
        let way = |up: [f64; 3], axis: &str, size: [f64; 3], contact: f64, support: f64| {
            json!({ "up": up, "axis": axis, "size_mm": size, "contact_mm2": contact, "foot_mm": contact / 60.0,
                    "overhang_deg": if support > 0.0 { 88.0 } else { 0.0 },
                    "support_mm3": support, "rough_share": if support > 0.0 { 0.9 } else { 0.0 } })
        };
        if let Some(face) = request["measure"].get("face") {
            assert_eq!(face, "wing.side[tip]");
            let mut tip = way([0.0, 0.6, 0.8], "", [60.0, span, span], 20.0, 9.0);
            tip.as_object_mut().unwrap().remove("axis");
            tip["face"] = face.clone();
            return Ok(
                json!({ "volume_mm3": 290.0 * span, "size_mm": [60.0, span, 10.0],
                "orientations": [tip] }),
            );
        }
        let mut start = way([0.0, -1.0, 0.0], "-Y", [60.0, 10.0, span], 290.0, 0.0);
        start["face"] = json!("wing.start");
        let mut end = way([0.0, 1.0, 0.0], "+Y", [60.0, 10.0, span], 290.0, 0.0);
        if span != 99.0 {
            end["face"] = json!("wing.end");
        }
        Ok(json!({
            "volume_mm3": 290.0 * span,
            "size_mm": [60.0, span, 10.0],
            "orientations": [
                way([1.0, 0.0, 0.0], "+X", [10.0, span, 60.0], 120.0, 900.0),
                way([-1.0, 0.0, 0.0], "-X", [10.0, span, 60.0], 120.0, 900.0),
                end,
                start,
                way([0.0, 0.0, 1.0], "+Z", [60.0, span, 10.0], 0.0, 80.0 * span),
                way([0.0, 0.0, -1.0], "-Z", [60.0, span, 10.0], 0.0, 70.0 * span),
            ],
        }))
    }

    /// On an end nothing hangs over; as modeled the whole underside does.
    fn check(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.note("check", request);
        let hangs = request.get("orientation").is_none();
        let faces = if hangs {
            json!(["wing.side[a]"])
        } else {
            json!([])
        };
        Ok(json!({
            "part": "wing",
            "overhang": { "angle_deg": if hangs { 88.0 } else { 0.0 }, "faces": faces, "unnamed": 0 },
            "horizontal_hole": { "widest_mm": null, "faces": [], "unnamed": 0 },
            "bridge": { "longest_mm": null, "faces": [], "unnamed": 0 },
            "island": { "count": 0, "faces": [], "unnamed": 0 },
            "trapped_volume": { "count": 0, "faces": [], "unnamed": 0 },
            "min_wall": { "thinnest_mm": 4.0, "faces": [], "unnamed": 0 },
            "smallest_feature": { "thinnest_mm": 4.0, "faces": [], "unnamed": 0 },
            "sharp_corner": { "count": 0, "faces": [], "unnamed": 0 },
        }))
    }

    fn export(
        &mut self,
        request: &Value,
        _: Format,
        label: &FileLabel,
    ) -> Result<Exported, ToolError> {
        self.note("export", request);
        Ok(exported(&label.version))
    }

    fn export_for_slicer(
        &mut self,
        request: &Value,
        layout: &Value,
        label: &FileLabel,
    ) -> Result<Exported, ToolError> {
        self.note(
            "slicer",
            &json!({ "request": request.clone(), "layout": layout.clone() }),
        );
        Ok(exported(&label.version))
    }
}

fn exported(version: &str) -> Exported {
    Exported {
        file: format!("exports/wing-{version}-print.3mf"),
        version: version.to_owned(),
        bytes: 10,
        triangles: Some(12),
        volume_mm3: Some(1000.0),
        outline: None,
    }
}

/// The wing, `span` 180 mm, made for PLA on a P1S.
fn project(wing: &Wing) -> CommandPath {
    let graph = json!({
        "schema_version": 1, "part": "wing", "bodies": ["main"], "aliases": { "tip": "wing.end" },
        "features": [
            { "type": "sketch", "id": "section", "intent": "i-1", "on": { "plane": "XZ" },
              "entities": [{ "id": "a", "circle": { "centre": ["0 mm", "0 mm"], "d": "10 mm" } }] },
            { "type": "extrude", "id": "wing", "intent": "i-1", "profile": "section",
              "distance": "span", "operation": "new" },
        ]
    });
    let record = Intent {
        part: Some("wing".into()),
        feature: None,
        text: "Why".into(),
        author: Author::User,
        at: AT.into(),
    };
    let mut state = ProjectState::new();
    state
        .apply(
            &ChangeSet::default()
                .set_parameter("span", "180 mm")
                .set_part("wing", graph)
                .add_intent("i-1", record),
        )
        .unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(LibraryExecutor::new(Arc::new(RwLock::new(
            Catalog::builtin().unwrap(),
        )))),
        Box::new(wing.clone()),
        Transactions::new(state, 1),
    );
    set_target(&mut path, "bambu-lab-p1s", "pla");
    path
}

fn set_target(path: &mut CommandPath, printer: &str, material: &str) {
    let target = json!({ "printer": printer, "material": material });
    let set = hand(path, "set_target", target);
    assert!(set.ok, "{set:?}");
}

/// The user's own change, with their click on the confirmation.
fn hand(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let checked = path.registry().check(&Context::user(), tool, &input).ok();
    let confirmation = checked.map(|checked| Confirmation::user_clicked(&checked));
    let based_on = path.transactions().revision();
    let request = Request {
        tool,
        input: &input,
        confirmation: confirmation.as_ref(),
        at: AT,
    };
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    let envelope = path.hand(request, "edit", based_on, &mut sinks);
    path.registry().conforms(tool, &envelope).unwrap();
    envelope
}

fn lay(path: &mut CommandPath, how: Value) -> Envelope {
    let mut input = how;
    input["part"] = json!("wing");
    hand(path, "set_orientation", input)
}

fn read(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let request = Request {
        tool,
        input: &input,
        confirmation: None,
        at: AT,
    };
    let envelope = path.read(request, &mut MemoryLog::default());
    path.registry().conforms(tool, &envelope).unwrap();
    envelope
}

fn span_of(path: &mut CommandPath, mm: &str) -> Envelope {
    hand(
        path,
        "set_parameter",
        json!({ "name": "span", "value": mm }),
    )
}

/// The part's `orientation` in the committed model.
fn kept(path: &CommandPath) -> Option<Value> {
    let graph = path.transactions().state().part("wing").unwrap();
    graph.get("orientation").cloned()
}

fn error_of(envelope: &Envelope) -> (ErrorCode, Option<&str>, Option<&str>) {
    let err = envelope.error.as_ref().unwrap();
    (err.code, err.field.as_deref(), err.reference.as_deref())
}

fn undo(path: &mut CommandPath) {
    let based_on = path.transactions().revision();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    path.undo(Actor::User, based_on, AT, &mut sinks).unwrap();
}

#[test]
fn a_part_is_laid_down_in_one_undo_step_and_keeps_its_version() {
    let mut path = project(&Wing::default());
    let version = |path: &mut CommandPath| {
        let checked = path.part_checks("wing", &Check::ALL, true).unwrap();
        checked.checks.version
    };
    let modeled = version(&mut path);
    let revision = path.transactions().revision();

    // An alias is kept as the face it stands for, so moving it later does
    // not turn the part over.
    let laid = lay(&mut path, json!({ "face": "tip" }));
    assert!(laid.ok, "{laid:?}");
    assert_eq!(laid.measure["lies"], "wing.end");
    assert_eq!(laid.measure["was"], "+Z");
    assert_eq!(laid.affected, ["wing"]);
    assert_eq!(laid.warnings, []);
    assert_eq!(kept(&path), Some(json!({ "face": "wing.end" })));
    assert_eq!(path.transactions().revision(), revision + 1);
    assert_eq!(version(&mut path), modeled);

    // The load stays beside the way it lies, and each can go alone.
    let load = lay(&mut path, json!({ "load": "Y" }));
    assert_eq!(load.measure["load"], "Y");
    assert_eq!(load.measure["lies"], "wing.end");
    let turned = lay(&mut path, json!({ "up": "-Z" }));
    assert_eq!(turned.measure["was"], "wing.end");
    assert_eq!(kept(&path), Some(json!({ "up": "-Z", "load": "Y" })));
    // As modeled, said by the user, is a choice too.
    let modeled = lay(&mut path, json!({ "up": "+Z", "load": "auto" }));
    assert!(modeled.ok, "{modeled:?}");
    assert_eq!(kept(&path), Some(json!({ "up": "+Z" })));

    for _ in 0..4 {
        undo(&mut path);
    }
    assert_eq!(kept(&path), None);
}

#[test]
fn a_load_taken_back_leaves_nothing_in_the_graph() {
    let mut path = project(&Wing::default());
    assert!(lay(&mut path, json!({ "load": "X" })).ok);
    assert_eq!(kept(&path), Some(json!({ "load": "X" })));
    assert!(lay(&mut path, json!({ "load": "auto" })).ok);
    assert_eq!(kept(&path), None);
}

#[test]
fn a_face_the_part_cannot_lie_on_is_refused() {
    let mut path = project(&Wing::default());
    let revision = path.transactions().revision();
    for (how, code, field, reference) in [
        (
            json!({ "face": "wing.side[a]" }),
            ErrorCode::InvalidInput,
            "face",
            Some("wing.side[a]"),
        ),
        (
            json!({ "face": "gone.end" }),
            ErrorCode::RefNotFound,
            "face",
            Some("gone.end"),
        ),
        (
            json!({ "face": "wing.end[a]b" }),
            ErrorCode::InvalidInput,
            "face",
            None,
        ),
        // An identifier can only be an alias, and there is none.
        (
            json!({ "face": "nose" }),
            ErrorCode::RefNotFound,
            "face",
            Some("nose"),
        ),
        (
            json!({ "face": "wing.end", "up": "+X" }),
            ErrorCode::InvalidInput,
            "up",
            None,
        ),
        (json!({}), ErrorCode::InvalidInput, "face", None),
    ] {
        let refused = lay(&mut path, how.clone());
        assert_eq!(
            error_of(&refused),
            (code, Some(field), reference),
            "{how}: {refused:?}"
        );
    }
    let missing = hand(
        &mut path,
        "set_orientation",
        json!({ "part": "lid", "up": "+X" }),
    );
    assert_eq!(
        error_of(&missing),
        (ErrorCode::InvalidInput, Some("part"), None)
    );
    assert_eq!(kept(&path), None);
    assert_eq!(path.transactions().revision(), revision);
}

/// The acceptance of ACW-88: an edit keeps the orientation, or says that
/// the face the part lies on is gone.
#[test]
fn an_edit_that_takes_the_face_away_says_so_and_nothing_takes_its_place() {
    let wing = Wing::default();
    let mut path = project(&wing);
    assert!(lay(&mut path, json!({ "face": "wing.end" })).ok);

    let longer = span_of(&mut path, "200 mm");
    assert!(longer.ok && longer.warnings.is_empty(), "{longer:?}");
    assert_eq!(kept(&path), Some(json!({ "face": "wing.end" })));

    // The edit goes through (AD-17), and says what it did.
    let gone = span_of(&mut path, "99 mm");
    assert!(gone.ok, "{gone:?}");
    let [warning] = gone.warnings.as_slice() else {
        panic!("{gone:?}")
    };
    assert_eq!(warning.code, "ORIENTATION_LOST");
    assert_eq!(warning.part.as_deref(), Some("wing"));
    assert_eq!(warning.reference.as_deref(), Some("wing.end"));
    // It is said once, not with each edit after it.
    let load = lay(&mut path, json!({ "load": "Y" }));
    assert!(load.ok && load.warnings.is_empty(), "{load:?}");

    let checks = wing.asked("check").len();
    let part = json!({ "part": "wing" });
    let lost = (
        ErrorCode::InvalidInput,
        Some("orientation"),
        Some("wing.end"),
    );
    for wanted in [
        part.clone(),
        json!({ "part": "wing", "orientation": "best" }),
    ] {
        let checked = read(&mut path, "check_printability", wanted.clone());
        assert_eq!(error_of(&checked), lost, "{wanted}");
        let file = hand(&mut path, "export_slicer_3mf", wanted.clone());
        assert_eq!(error_of(&file), lost, "{wanted}");
    }
    let live = path.part_checks("wing", &Check::ALL, false).unwrap();
    assert!(live.waiting.is_empty() && live.checks.results.is_empty());
    let why = live.failed.unwrap().message.clone();
    assert!(
        why.contains("wing.end") && why.contains("removed by"),
        "{why}"
    );
    assert_eq!(wing.asked("check").len(), checks);
    assert!(wing.asked("slicer").is_empty());

    // Laying it on the same face again changes nothing in the part, and is
    // refused all the same.
    let again = lay(&mut path, json!({ "face": "wing.end" }));
    let gone = (ErrorCode::RefNotFound, Some("face"), Some("wing.end"));
    assert_eq!(error_of(&again), gone, "{again:?}");

    // As modeled still works when it is asked for, and the scores say what
    // is wrong and what is left.
    let modeled = json!({ "part": "wing", "orientation": "as_modeled" });
    assert!(read(&mut path, "check_printability", modeled).ok);
    let scores = read(&mut path, "score_orientations", part.clone());
    assert!(scores.ok, "{scores:?}");
    let lost = scores.measure["lost"].as_str().unwrap();
    assert!(lost.starts_with("the part cannot lie on wing.end"));
    assert_eq!(scores.measure["ways"][0]["up"], "+Y");
    assert!(lay(&mut path, json!({ "face": "wing.start" })).ok);
    assert!(read(&mut path, "check_printability", part).ok);
}

#[test]
fn the_ways_are_measured_once_and_scored_for_each_target() {
    let wing = Wing::default();
    let mut path = project(&wing);
    let part = json!({ "part": "wing" });
    // Without `run` the ways wait: for the rebuild, and then for the worker.
    assert_eq!(path.part_orientations("wing", false).unwrap().ways, None);
    let first = read(&mut path, "score_orientations", part.clone());
    assert!(first.ok, "{first:?}");
    assert_eq!(
        first.measure["target"],
        "bambu_lab_p1s_0_4_stainless_steel_textured_pei_pla"
    );
    let ways = first.measure["ways"].as_array().unwrap().clone();
    // The best four, with the part as modeled among them here.
    assert_eq!(ways[0]["face"], "wing.end");
    assert_eq!(ways[1]["face"], "wing.start");
    assert!(ways.len() == 5 && ways[4]["up"] == "+Z", "{ways:?}");
    let chosen = |ways: &[Value]| {
        let chosen = ways.iter().position(|way| way["chosen"] == true);
        chosen.unwrap()
    };
    assert_eq!(chosen(&ways), 4);

    // The worker is asked for the part as modeled, whatever way it lies.
    assert!(lay(&mut path, json!({ "face": "wing.start" })).ok);
    let laid = read(&mut path, "score_orientations", part.clone());
    let now = laid.measure["ways"].as_array().unwrap();
    assert_eq!(chosen(now), 1);
    assert_eq!(now[0]["score"], ways[0]["score"]);
    // A load across the layers of a wing on its end weakens it.
    assert!(lay(&mut path, json!({ "load": "Y" })).ok);
    let loaded = read(&mut path, "score_orientations", part.clone());
    assert_eq!(loaded.measure["load"], "Y");
    let strength = |answer: &Envelope| {
        let ways = answer.measure["ways"].as_array().unwrap();
        let on_end = ways.iter().find(|way| way["face"] == "wing.end").unwrap();
        on_end["strength_score"].as_f64().unwrap()
    };
    assert!(strength(&loaded) < strength(&laid));
    // Another material holds on to its layers otherwise.
    set_target(&mut path, "bambu-lab-p1s", "petg");
    let petg = read(&mut path, "score_orientations", part.clone());
    assert_ne!(strength(&petg), strength(&loaded));
    let asked = wing.asked("query");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].get("orientation"), None);
    // The query holds what prints without support, as the checks take it
    // (F-504), so a small hole on its side costs a way nothing.
    let measure = &asked[0]["measure"];
    assert_eq!(measure["max_deg"], 45.0);
    assert_eq!(
        (&measure["max_d_mm"], &measure["max_span_mm"]),
        (&json!(6.35), &json!(10.0))
    );
    // The same part gives the same answer (NF-09).
    assert_eq!(
        read(&mut path, "score_orientations", part.clone()).measure,
        petg.measure
    );
    // Another version of the part is measured again.
    assert!(span_of(&mut path, "120 mm").ok);
    assert!(read(&mut path, "score_orientations", part).ok);
    assert_eq!(wing.asked("query").len(), 2);
}

/// The worker measures the largest faces. A part laid on another one has
/// that way measured as well, so the user sees how it compares.
#[test]
fn a_part_on_a_face_nobody_measured_has_its_way_scored_too() {
    let wing = Wing::default();
    let mut path = project(&wing);
    let part = json!({ "part": "wing" });
    assert!(lay(&mut path, json!({ "face": "wing.side[tip]" })).ok);
    assert_eq!(path.part_orientations("wing", false).unwrap().ways, None);
    let scores = read(&mut path, "score_orientations", part.clone());
    assert!(scores.ok, "{scores:?}");
    let ways = scores.measure["ways"].as_array().unwrap();
    let chosen: Vec<_> = ways.iter().filter(|way| way["chosen"] == true).collect();
    let [tip] = chosen.as_slice() else {
        panic!("{ways:?}")
    };
    assert_eq!(tip["face"], "wing.side[tip]");
    let measured: Vec<_> = wing
        .asked("query")
        .iter()
        .map(|asked| asked["measure"].get("face").cloned())
        .collect();
    assert_eq!(measured, [None, Some(json!("wing.side[tip]"))]);

    // Both are kept, and a part that lies otherwise needs only the first.
    let waits = path.part_orientations("wing", false).unwrap();
    assert!(waits.ways.is_some() && waits.failed.is_none());
    assert!(lay(&mut path, json!({ "face": "wing.end" })).ok);
    let scores = read(&mut path, "score_orientations", part);
    let ways = scores.measure["ways"].as_array().unwrap();
    assert!(ways.iter().all(|way| way["face"] != "wing.side[tip]"));
    assert_eq!(wing.asked("query").len(), 2);
}

/// That the part lost its face is said also when its ways cannot be scored.
#[test]
fn a_lost_face_is_said_also_when_the_ways_cannot_be_measured() {
    let wing = Wing::default();
    let mut path = project(&wing);
    assert!(lay(&mut path, json!({ "face": "wing.end" })).ok);
    assert!(span_of(&mut path, "97 mm").ok);
    let waits = path.part_orientations("wing", false).unwrap();
    assert!(waits.lost.is_some() && waits.failed.is_none());
    // Asked once, it is kept: reading it again waits for nothing.
    for run in [true, false] {
        let found = path.part_orientations("wing", run).unwrap();
        assert_eq!(found.lost.unwrap().face, "wing.end");
        assert_eq!(found.ways, None);
        assert!(found.failed.unwrap().message.contains("it has no mesh"));
    }
    let refused = read(&mut path, "score_orientations", json!({ "part": "wing" }));
    assert!(refused.error.unwrap().message.contains("it has no mesh"));
}

#[test]
fn the_checks_take_the_part_as_it_lies() {
    let wing = Wing::default();
    let mut path = project(&wing);
    let angle = |envelope: &Envelope| {
        let results = envelope.measure["results"].as_array().unwrap();
        results[0]["angle_deg"].as_f64().unwrap()
    };
    let size = |envelope: &Envelope| {
        let results = envelope.measure["results"].as_array().unwrap();
        results.last().unwrap()["size_mm"].clone()
    };
    let how = |orientation: &str| json!({ "part": "wing", "orientation": orientation });
    let part = json!({ "part": "wing" });

    let modeled = read(&mut path, "check_printability", part.clone());
    assert_eq!(angle(&modeled), 88.0);
    assert_eq!(size(&modeled), json!([60.0, 180.0, 10.0]));
    // Nobody has laid it down, so the best way is the one that scores best.
    // It changes nothing in the project.
    let revision = path.transactions().revision();
    let best = read(&mut path, "check_printability", how("best"));
    assert_eq!(angle(&best), 0.0);
    assert_eq!(size(&best), json!([60.0, 10.0, 180.0]));
    assert_eq!(best.measure["version"], modeled.measure["version"]);
    assert_eq!(
        wing.asked("check").last().unwrap()["orientation"],
        json!({ "face": "wing.end" })
    );
    assert_eq!(kept(&path), None);
    assert_eq!(path.transactions().revision(), revision);

    // One click, and the part passes: the best way is now the user's own.
    assert!(lay(&mut path, json!({ "face": "wing.start" })).ok);
    let laid = read(&mut path, "check_printability", part.clone());
    assert_eq!(angle(&laid), 0.0);
    let asked = wing.asked("check").len();
    assert_eq!(
        angle(&read(&mut path, "check_printability", how("best"))),
        0.0
    );
    let modeled = read(&mut path, "check_printability", how("as_modeled"));
    assert_eq!(angle(&modeled), 88.0);
    // Each way is checked once: all three answers were kept.
    assert_eq!(wing.asked("check").len(), asked);
    // The user may say as modeled, and then that is the best.
    assert!(lay(&mut path, json!({ "up": "+Z" })).ok);
    assert_eq!(
        angle(&read(&mut path, "check_printability", how("best"))),
        88.0
    );
}

#[test]
fn the_slicer_file_holds_the_part_as_it_lies() {
    let wing = Wing::default();
    let mut path = project(&wing);
    let send = |path: &mut CommandPath, input: Value| {
        let sent = hand(path, "export_slicer_3mf", input);
        assert!(sent.ok, "{sent:?}");
        let last = wing.asked("slicer").last().unwrap().clone();
        (sent, last)
    };
    let part = json!({ "part": "wing" });
    let (_, modeled) = send(&mut path, part.clone());
    assert_eq!(modeled["request"].get("orientation"), None);
    assert_eq!(modeled["layout"]["metadata"]["orientation"], "as_modeled");

    assert!(lay(&mut path, json!({ "face": "wing.end" })).ok);
    let (sent, laid) = send(&mut path, part.clone());
    assert_eq!(
        laid["request"]["orientation"],
        json!({ "face": "wing.end" })
    );
    assert_eq!(laid["layout"]["metadata"]["orientation"], "face:wing.end");
    // The middle of the P1S's plate, for the box of the standing part.
    assert_eq!(laid["layout"]["plate_center_mm"], json!([128.0, 128.0]));
    assert_eq!(sent.warnings, []);

    // 255 mm lie on the plate of the P1S, but do not stand under its 250 mm.
    assert!(span_of(&mut path, "255 mm").ok);
    let (tall, _) = send(&mut path, part.clone());
    assert_eq!(tall.warnings[0].code, "DOES_NOT_FIT");
    let as_modeled = json!({ "part": "wing", "orientation": "as_modeled" });
    let (flat, _) = send(&mut path, as_modeled);
    assert_eq!(flat.warnings, []);
}

/// Another CAD tool wants the model, so a plain export turns the part only
/// when it is asked to.
#[test]
fn a_plain_export_stays_as_modeled_unless_it_asks_for_the_best() {
    let wing = Wing::default();
    let mut path = project(&wing);
    assert!(lay(&mut path, json!({ "face": "wing.start" })).ok);
    let mut send = |input: Value| {
        assert!(hand(&mut path, "export", input).ok);
        wing.asked("export")
            .last()
            .unwrap()
            .get("orientation")
            .cloned()
    };
    assert_eq!(send(json!({ "part": "wing", "format": "step" })), None);
    let best = json!({ "part": "wing", "format": "step", "orientation": "best" });
    assert_eq!(send(best), Some(json!({ "face": "wing.start" })));
}

/// The ways to lay a part down are measured beside the model (ACW-191,
/// NF-05): first the largest faces, then the one it lies on when it is none
/// of them.
#[test]
fn the_ways_are_asked_beside_the_model_too() {
    let wing = Wing::default();
    let mut path = project(&wing);
    assert!(lay(&mut path, json!({ "face": "wing.side[tip]" })).ok);
    let mut asked = Vec::new();
    while let Some(question) = path.ways_question("wing") {
        assert_eq!(question.method(), Method::Query);
        assert_eq!(wing.asked("query").len(), 0);
        assert!(path.still_asked(&question));
        let answer = wing.clone().query(question.call());
        wing.forget("query");
        path.answered(&question, answer).unwrap();
        assert!(!path.still_asked(&question));
        asked.push(question);
    }
    let faces: Vec<Option<&Value>> = asked
        .iter()
        .map(|q| q.call()["measure"].get("face"))
        .collect();
    assert_eq!(faces, [None, Some(&json!("wing.side[tip]"))]);
    let beside = path.part_orientations("wing", false).unwrap();
    assert!(beside.ways.is_some());

    let mut path = project(&wing);
    assert!(lay(&mut path, json!({ "face": "wing.side[tip]" })).ok);
    assert_eq!(path.part_orientations("wing", true).unwrap(), beside);

    // Laid on another face, the part no longer asks for that one way.
    let mut path = project(&wing);
    assert!(lay(&mut path, json!({ "face": "wing.side[tip]" })).ok);
    path.answered(&asked[0], wing.clone().query(asked[0].call()))
        .unwrap();
    let tip = path.ways_question("wing").unwrap();
    assert_eq!(tip, asked[1]);
    assert!(lay(&mut path, json!({ "face": "wing.end" })).ok);
    assert!(!path.still_asked(&tip));
    assert_eq!(path.ways_question("wing"), None);
}

#[test]
fn a_part_that_crashed_the_worker_waits_for_nothing() {
    let wing = Wing::default();
    let mut path = project(&wing);
    // The crash keeps the edit out, so the model comes with it.
    let refused = span_of(&mut path, "98 mm");
    assert_eq!(refused.error.unwrap().code, ErrorCode::WorkerCrashed);
    let mut state = path.transactions().state().clone();
    state
        .apply(&ChangeSet::default().set_parameter("span", "98 mm"))
        .unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(acw_tools::CoreExecutor),
        Box::new(wing.clone()),
        Transactions::new(state, 1),
    );
    assert_eq!(path.part_orientations("wing", false).unwrap().ways, None);
    let crashed = |answer: Result<_, ToolError>| {
        let _: acw_tools::geometry::PartOrientations = match answer {
            Ok(found) => found,
            Err(err) => return err.code == ErrorCode::WorkerCrashed,
        };
        false
    };
    assert!(crashed(path.part_orientations("wing", true)));
    // Reading what is kept says so too, until something lets go of it.
    assert!(crashed(path.part_orientations("wing", false)));
    path.retry_checks("wing");
    assert_eq!(path.part_orientations("wing", false).unwrap().ways, None);
}

#[test]
fn a_part_made_for_nothing_is_not_scored() {
    let mut path = project(&Wing::default());
    undo(&mut path);
    let refused = read(&mut path, "score_orientations", json!({ "part": "wing" }));
    assert_eq!(
        error_of(&refused),
        (ErrorCode::InvalidInput, Some("part"), None)
    );
    // It can be laid down all the same.
    assert!(lay(&mut path, json!({ "face": "wing.end" })).ok);
    let summary = read(
        &mut path,
        "get_model_summary",
        json!({ "detail": "outline" }),
    );
    assert_eq!(
        summary.measure["parts"][0]["orientation"],
        json!({ "face": "wing.end" })
    );
}

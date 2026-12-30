//! The modeling and query tools on the command path (F-101, F-106, F-107,
//! F-202): each add tool writes its feature as Appendix B stores it, with
//! its intent record, and is measured on the rebuild that checks it;
//! `edit_sketch` changes entities by id; `measure` and `find_faces` reach
//! the worker from an AI turn as from the user's window.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, ProjectState, Transactions};
use acw_tools::edit::to_input;
use acw_tools::spec::{Effect, Group, Risk};
use acw_tools::{
    Actor, CommandPath, Context, CoreExecutor, Envelope, ErrorCode, Executor, Geometry, MemoryLog,
    Phase, Registry, Request, Shown, Sinks, ToolError, Unchecked,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-19T10:00:00Z";

/// A stand-in for the worker. A sketch makes no body. An extrude of a
/// sketch makes `<id>.start`, `<id>.end` and `<id>.side[<entity>]` for
/// each entity; its volume is 100 mm² times its distance for a new body,
/// and 10 mm² times it for anything else, added or cut. Every other
/// feature makes `<id>.face` and changes nothing. A smooth loft through
/// three or more profiles swings out 0.2 mm, and 1.6 mm with one named
/// `kink`, for a thickness of 20 mm. Its `query` answers the
/// `faces` list below, or a measurement, and keeps what it was asked.
#[derive(Clone, Default)]
struct Kernel {
    queries: Arc<Mutex<Vec<Value>>>,
}

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let mut sketches: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut volume: Option<f64> = None;
        let mut made = Vec::new();
        for feature in request["features"].as_array().unwrap() {
            let id = feature["id"].as_str().unwrap();
            let mut names = Vec::new();
            match feature["type"].as_str().unwrap() {
                "sketch" => {
                    let entities = feature["entities"].as_array().unwrap();
                    sketches.insert(
                        id.to_string(),
                        entities
                            .iter()
                            .map(|e| e["id"].as_str().unwrap().to_string())
                            .collect(),
                    );
                }
                "extrude" => {
                    // A cut through the body runs its 4 mm.
                    let d = match feature.get("through") {
                        Some(_) => 4.0,
                        None => feature["distance_mm"].as_f64().unwrap(),
                    };
                    let v = volume.get_or_insert(0.0);
                    match feature["operation"].as_str().unwrap() {
                        "new" => *v += 100.0 * d,
                        "cut" => *v -= 10.0 * d,
                        _ => *v += 10.0 * d,
                    }
                    names.push(format!("{id}.start"));
                    names.push(format!("{id}.end"));
                    let profile = feature["profile"].as_str().unwrap();
                    for entity in &sketches[profile] {
                        names.push(format!("{id}.side[{entity}]"));
                    }
                }
                _ => names.push(format!("{id}.face")),
            }
            let mut entry = json!({ "id": id, "faces_made": names });
            if let Some(profiles) = feature["profiles"].as_array()
                && profiles.len() > 2
                && feature["ruled"] == json!(false)
            {
                let mm = if profiles.contains(&json!("kink")) {
                    1.6
                } else {
                    0.2
                };
                entry["swing"] = json!({ "mm": mm, "thickness_mm": 20.0,
                    "between": [profiles[1], profiles[2]] });
            }
            made.push(entry);
        }
        let bodies = match volume {
            Some(v) => json!({ "main": { "volume_mm3": v, "bbox_mm": {
                "min": [0.0, 0.0, 0.0], "max": [10.0, 10.0, 4.0], "size": [10.0, 10.0, 4.0] } } }),
            None => json!({}),
        };
        Ok(json!({ "part": request["part"], "bodies": bodies, "features": made, "references": [] }))
    }

    fn query(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.queries.lock().unwrap().push(request.clone());
        let near = request["measure"].get("near_mm").is_some();
        let distance = |d: f64| if near { json!(d) } else { Value::Null };
        let mut faces = json!([
            { "name": "boss.side[c]", "faces": 1, "kind": "cylinder", "area_mm2": 62.8,
              "distance_mm": distance(5.0) },
            { "name": "hollow.inner[plate.end]", "faces": 1, "kind": "plane", "area_mm2": 80.0,
              "facing": [0.0, 0.0, -1.0], "distance_mm": distance(2.0) },
            { "name": "plate.end", "faces": 2, "kind": "plane", "area_mm2": 96.0,
              "facing": [0.0, 0.0, 1.0], "distance_mm": distance(0.0) },
            { "name": "plate.side[e_front]", "faces": 1, "kind": "plane", "area_mm2": 40.0,
              "facing": [0.0, -1.0, 0.0], "distance_mm": distance(0.005) },
            { "name": "plate.start", "faces": 1, "kind": "plane", "area_mm2": 100.0,
              "facing": [0.0, 0.0, -1.0], "distance_mm": distance(4.0) },
            { "name": "round.face[rim]", "faces": 3, "kind": "mixed", "area_mm2": 12.0,
              "distance_mm": distance(1.0) },
            { "name": "vents[2]/vent.side[a]", "faces": 1, "kind": "bspline", "area_mm2": 3.0,
              "distance_mm": distance(9.0) },
        ]);
        if !near {
            for face in faces.as_array_mut().unwrap() {
                face.as_object_mut().unwrap().remove("distance_mm");
            }
        }
        match request["measure"]["what"].as_str().unwrap() {
            "faces" => Ok(json!({ "faces": faces })),
            _ => Ok(json!({ "distance_mm": 6.0 })),
        }
    }
}

/// An empty part.
fn state() -> ProjectState {
    let mut state = ProjectState::new();
    let empty = |id: &str| json!({ "schema_version": 1, "part": id, "bodies": [], "features": [] });
    state
        .apply(
            &ChangeSet::default()
                .set_parameter("t", "4 mm")
                .set_parameter("rail_h", "8 mm")
                .set_part("plate", empty("plate")),
        )
        .unwrap();
    state
}

fn project(geometry: Box<dyn Geometry + Send>) -> CommandPath {
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        geometry,
        Transactions::new(state(), 1),
    )
}

fn request<'a>(tool: &'a str, input: &'a Value) -> Request<'a> {
    Request {
        tool,
        input,
        confirmation: None,
        at: AT,
    }
}

fn hand(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let based_on = path.transactions().revision();
    path.hand(
        request(tool, &input),
        tool,
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    )
}

fn features(path: &CommandPath, part: &str) -> Vec<Value> {
    path.transactions().view().part(part).unwrap()["features"]
        .as_array()
        .unwrap()
        .clone()
}

fn square(id: &str, intent: &str) -> Value {
    let line = |e: &str, a: [f64; 2], b: [f64; 2]| json!({ "id": e, "line": { "from_mm": a, "to_mm": b } });
    json!({
        "part": "plate", "id": id, "intent": intent, "on": { "plane": "XY" },
        "entities": [
            line("e_front", [0.0, 0.0], [10.0, 0.0]),
            line("e_right", [10.0, 0.0], [10.0, 10.0]),
            line("e_back", [10.0, 10.0], [0.0, 10.0]),
            line("e_left", [0.0, 10.0], [0.0, 0.0]),
        ]
    })
}

fn extrude(id: &str, profile: &str, distance: Value, operation: &str) -> Value {
    json!({ "part": "plate", "id": id, "intent": format!("The {id}"), "profile": profile,
            "distance_mm": distance, "operation": operation })
}

#[test]
fn an_agent_turn_builds_a_plate_from_a_sketch() {
    let mut path = project(Box::new(Kernel::default()));
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Act);
    path.begin(&agent, 1, AT, &mut log).unwrap();

    let sketched = path.call(
        &agent,
        request("add_sketch", &square("outline", "The plate's outline")),
        &mut log,
    );
    assert!(sketched.ok, "{sketched:?}");
    assert_eq!(
        Value::Object(sketched.measure.clone()),
        json!({ "closed_loops": 1, "open_chains": 0, "area_mm2": 100.0 })
    );
    let plate = extrude("plate", "outline", json!({ "expr": "t" }), "new");
    let extruded = path.call(&agent, request("add_extrude", &plate), &mut log);
    assert!(extruded.ok, "{extruded:?}");
    assert_eq!(extruded.measure["volume_mm3"], json!(400.0));
    assert_eq!(extruded.measure["volume_change_mm3"], json!(400.0));
    assert_eq!(
        extruded.measure["faces_made"],
        json!([
            "plate.start",
            "plate.end",
            "plate.side[e_front]",
            "plate.side[e_right]",
            "plate.side[e_back]",
            "plate.side[e_left]"
        ])
    );
    assert_eq!(extruded.affected, vec!["plate".to_string()]);

    // The features as Appendix B stores them, with their intent records.
    let graph = path.transactions().view().part("plate").unwrap().clone();
    assert_eq!(graph["bodies"], json!(["main"]));
    let written = graph["features"].as_array().unwrap();
    assert_eq!(
        written[0],
        json!({ "type": "sketch", "id": "outline", "intent": "feature.plate.outline",
            "on": { "plane": "XY" },
            "entities": [
                { "id": "e_front", "line": { "from": ["0 mm", "0 mm"], "to": ["10 mm", "0 mm"] } },
                { "id": "e_right", "line": { "from": ["10 mm", "0 mm"], "to": ["10 mm", "10 mm"] } },
                { "id": "e_back", "line": { "from": ["10 mm", "10 mm"], "to": ["0 mm", "10 mm"] } },
                { "id": "e_left", "line": { "from": ["0 mm", "10 mm"], "to": ["0 mm", "0 mm"] } }
            ] })
    );
    assert_eq!(
        written[1],
        json!({ "type": "extrude", "id": "plate", "intent": "feature.plate.plate",
            "profile": "outline", "distance": "t", "operation": "new" })
    );
    let record = path
        .transactions()
        .view()
        .intent("feature.plate.plate")
        .unwrap();
    assert_eq!(record.text, "The plate");
    assert_eq!(record.author, Author::Ai);
    assert_eq!(record.feature.as_deref(), Some("plate"));
    assert_eq!(record.at, AT);

    // A second feature with the same id is refused before anything runs.
    let again = path.call(&agent, request("add_extrude", &plate), &mut log);
    let err = again.error.unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.field.as_deref(), Some("id"));
    assert!(err.message.contains("already"), "{}", err.message);

    // A pocket cut into the top: measured against the plate as it was.
    let pocket = extrude("pocket", "outline", json!(2), "cut");
    let cut = path.call(&agent, request("add_extrude", &pocket), &mut log);
    assert!(cut.ok, "{cut:?}");
    assert_eq!(cut.measure["volume_mm3"], json!(380.0));
    assert_eq!(cut.measure["volume_change_mm3"], json!(-20.0));

    // Nothing reaches the saved model until the user accepts (F-205).
    assert!(
        path.transactions().state().part("plate").unwrap()["features"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let revision = path
        .accept(
            &Context::user(),
            "Plate",
            AT,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut log,
            },
        )
        .unwrap();
    assert_eq!(revision, Some(2));
    assert_eq!(features(&path, "plate").len(), 3);
}

#[test]
fn a_cut_runs_through_the_body_by_the_word_through() {
    let mut path = sketched_plate();
    let cut = |id: &str, distance: Value| extrude(id, "outline", distance, "cut");
    let made = hand(&mut path, "add_extrude", cut("slit", json!("through")));
    assert!(made.ok, "{made:?}");
    assert_eq!(made.measure["volume_change_mm3"], json!(-40.0));
    let written = features(&path, "plate").pop().unwrap();
    assert_eq!(written["distance"], "through");
    // It reads back as the word, and an edit gives it a depth and takes it.
    assert_eq!(to_input(&written)["distance_mm"], "through");
    for (distance, kept) in [(json!(2), "2 mm"), (json!("through"), "through")] {
        let set = json!({ "part": "plate", "id": "slit", "set": { "distance_mm": distance } });
        let edited = hand(&mut path, "set_feature", set);
        assert!(edited.ok, "{edited:?}");
        assert_eq!(features(&path, "plate").pop().unwrap()["distance"], kept);
    }
    // A parameter's rename leaves the word alone.
    let renamed = json!({ "name": "t", "to": "thick" });
    assert!(hand(&mut path, "rename_parameter", renamed).ok);
    assert_eq!(
        features(&path, "plate").pop().unwrap()["distance"],
        "through"
    );

    // Only a cut runs through, and no other word is a length.
    for (input, says) in [
        (
            extrude("boss", "outline", json!("through"), "add"),
            "only a cut runs through",
        ),
        (cut("other", json!("all")), "expected \"through\""),
    ] {
        let refused = hand(&mut path, "add_extrude", input);
        let err = refusal(&refused);
        assert_eq!(err.field.as_deref(), Some("distance_mm"));
        assert!(err.message.contains(says), "{}", err.message);
    }
}

/// ACW-104 (F-107, F-902): the user's shape on a face and its extrusion are
/// the calls an AI turn makes, and one undo step.
#[test]
fn a_shape_and_its_extrusion_by_hand_are_one_undo_step() {
    let ring = |id: &str, why: &str| {
        json!({ "part": "plate", "id": id, "intent": why, "on": { "face": "plate.end" },
                "entities": [{ "id": "c", "circle": { "centre_mm": [5, 5], "d_mm": 3 } }] })
    };
    let boss = |id: &str, why: &str, profile: &str| {
        json!({ "part": "plate", "id": id, "intent": why, "profile": profile,
                "distance_mm": 6, "operation": "add" })
    };
    let calls = [
        ("add_sketch", ring("boss_sketch", "A post for the cable")),
        (
            "add_extrude",
            boss("boss", "A post for the cable", "boss_sketch"),
        ),
    ];
    let requests: Vec<Request<'_>> = calls.iter().map(|(t, i)| request(t, i)).collect();

    let mut path = sketched_plate();
    let before = path.transactions().state().clone();
    let based_on = path.transactions().revision();

    // The preview rebuilds, answers as the edit will, and keeps nothing.
    let (preview, previewed) = path.preview_all(&requests, based_on);
    assert!(preview.iter().all(|answer| answer.ok), "{preview:?}");
    assert_eq!(preview[1].measure["volume_change_mm3"], json!(60.0));
    let previewed = previewed.unwrap();
    assert_eq!(path.transactions().state(), &before);
    assert_eq!(path.transactions().revision(), based_on);
    assert!(!path.transactions().is_staging());
    let shown: Vec<bool> = previewed
        .shown
        .iter()
        .map(|(_, shown)| {
            matches!(
                shown,
                Shown::Request {
                    outcome: Some(Ok(_)),
                    ..
                }
            )
        })
        .collect();
    assert_eq!(shown, [true], "the ghost needs no rebuild of its own");

    let mut log = MemoryLog::default();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut log,
    };
    let made = path.hand_all(&requests, "Boss", based_on, AT, &mut sinks);
    assert_eq!(made.len(), 2);
    assert_eq!(made[1].measure, preview[1].measure);
    assert_eq!(path.transactions().state(), &previewed.model);
    assert_eq!(path.transactions().revision(), based_on + 1);
    assert_eq!(path.transactions().undo_labels().next(), Some("Boss"));
    let state = path.transactions().state();
    let record = state.intent("feature.plate.boss").unwrap();
    assert_eq!(record.author, Author::User);
    assert_eq!(record.text, "A post for the cable");
    let by_hand = features(&path, "plate");

    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut log,
    };
    path.undo(Actor::User, based_on + 1, AT, &mut sinks)
        .unwrap();
    assert_eq!(path.transactions().state(), &before, "one undo step");

    // The same calls in an AI turn make the same features (AC-23).
    let agent = Context::agent(Phase::Act);
    path.begin(&agent, path.transactions().revision(), AT, &mut log)
        .unwrap();
    for request in &requests {
        assert!(path.call(&agent, *request, &mut log).ok);
    }
    assert_eq!(features(&path, "plate"), by_hand);
}

#[test]
fn an_edit_of_several_calls_is_refused_whole() {
    let mut path = sketched_plate();
    let before = path.transactions().state().clone();
    let based_on = path.transactions().revision();
    let sketch = json!({ "part": "plate", "id": "s2", "intent": "A post", "on": { "face": "plate.end" },
        "entities": [{ "id": "c", "circle": { "centre_mm": [5, 5], "d_mm": 3 } }] });
    let lost = extrude("boss", "nowhere", json!(6), "add");
    let requests = [
        request("add_sketch", &sketch),
        request("add_extrude", &lost),
    ];

    let (preview, previewed) = path.preview_all(&requests, based_on);
    assert!(previewed.is_none());
    let mut log = MemoryLog::default();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut log,
    };
    let made = path.hand_all(&requests, "Boss", based_on, AT, &mut sinks);
    for answers in [&preview, &made] {
        assert_eq!(
            answers.iter().map(|a| a.ok).collect::<Vec<_>>(),
            [true, false]
        );
        assert_eq!(refusal(&answers[1]).feature.as_deref(), Some("boss"));
    }
    assert_eq!(path.transactions().state(), &before);
    assert_eq!(path.transactions().revision(), based_on);
    assert!(!path.transactions().is_staging(), "the next edit may come");
    // The form still holds the values, so no fixes are looked for.
    assert!(path.take_search().is_none());
    assert!(hand(&mut path, "add_sketch", sketch.clone()).ok);

    // It waits while an AI turn is open, like any hand edit.
    let agent = Context::agent(Phase::Act);
    let revision = path.transactions().revision();
    path.begin(&agent, revision, AT, &mut log).unwrap();
    let staging = |answers: &[Envelope]| {
        assert_eq!(answers.len(), 1);
        assert!(!answers[0].ok);
    };
    staging(&path.preview_all(&requests, revision).0);
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut log,
    };
    staging(&path.hand_all(&requests, "Boss", revision, AT, &mut sinks));
    assert!(path.transactions().is_staging(), "the turn is untouched");
}

#[test]
fn a_feature_that_makes_a_body_declares_it() {
    let mut path = project(Box::new(Kernel::default()));
    assert!(hand(&mut path, "add_sketch", square("outline", "The outline")).ok);
    let mut cutter = extrude("cutter", "outline", json!(3), "new");
    cutter["body"] = json!("cutter");
    let made = hand(&mut path, "add_extrude", cutter);
    assert!(made.ok, "{made:?}");
    let graph = path.transactions().state().part("plate").unwrap();
    assert_eq!(graph["bodies"], json!(["main", "cutter"]));
    assert_eq!(graph["features"][1]["body"], json!("cutter"));
    // A hand edit's record is the user's.
    let record = path
        .transactions()
        .state()
        .intent("feature.plate.cutter")
        .unwrap();
    assert_eq!(record.author, Author::User);
}

#[test]
fn a_feature_is_refused_on_a_part_that_does_not_exist() {
    let mut path = project(Box::new(Kernel::default()));
    let mut input = square("outline", "The outline");
    input["part"] = json!("nowhere");
    let err = hand(&mut path, "add_sketch", input).error.unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.field.as_deref(), Some("part"));
}

#[test]
fn a_feature_the_core_refuses_never_reaches_the_model() {
    // The extrude names a sketch that does not exist: Appendix B, section
    // 6, rule 3, checked before any rebuild.
    let mut path = project(Box::new(Kernel::default()));
    let err = hand(
        &mut path,
        "add_extrude",
        extrude("plate", "nowhere", json!(4), "new"),
    )
    .error
    .unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.feature.as_deref(), Some("plate"));
    assert!(features(&path, "plate").is_empty());
    assert!(
        path.transactions()
            .state()
            .intent("feature.plate.plate")
            .is_none()
    );
}

#[test]
fn a_new_feature_with_the_id_of_a_deleted_one_gets_its_own_record() {
    let mut state = state();
    state
        .apply(&ChangeSet::default().add_intent(
            "feature.plate.outline",
            acw_core::Intent {
                part: Some("plate".into()),
                feature: Some("outline".into()),
                text: "An outline since deleted".into(),
                author: Author::User,
                at: AT.into(),
            },
        ))
        .unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Kernel::default()),
        Transactions::new(state, 1),
    );
    assert!(
        hand(
            &mut path,
            "add_sketch",
            square("outline", "The new outline")
        )
        .ok
    );
    assert_eq!(
        features(&path, "plate")[0]["intent"],
        json!("feature.plate.outline.2")
    );
    assert_eq!(
        path.transactions()
            .state()
            .intent("feature.plate.outline.2")
            .unwrap()
            .text,
        "The new outline"
    );
}

#[test]
fn every_modeling_tool_writes_what_set_feature_reads_back() {
    // Each full modeling tool's catalogue example, run by the core: the
    // feature it writes reads back, through `set_feature`'s own reading,
    // as the input that made it (Appendix A, 2.1, "Edits keep the rules").
    // `add_ready_part`, `add_body_over`, `add_traced_body` and `add_drawing`
    // write no feature of their own: `ready_parts.rs`, `body_over.rs`,
    // `traced.rs` and `drawings.rs` test the ones they make with the other
    // tools.
    let registry = Registry::new();
    let adds: Vec<_> = registry
        .entries()
        .filter(|e| {
            matches!(e.spec.group, Group::Modeling | Group::Component)
                && e.spec.name.starts_with("add_")
                && ![
                    "add_ready_part",
                    "add_body_over",
                    "add_traced_body",
                    "add_drawing",
                ]
                .contains(&e.spec.name)
        })
        .collect();
    assert_eq!(
        adds.len(),
        15,
        "{:?}",
        adds.iter().map(|e| e.spec.name).collect::<Vec<_>>()
    );
    for entry in adds {
        let name = entry.spec.name;
        let input = entry.example().input;
        let part = input["part"].as_str().unwrap();
        let mut model = state();
        model
            .apply(&ChangeSet::default().set_part(
                part,
                json!({ "schema_version": 1, "part": part, "bodies": [], "features": [] }),
            ))
            .unwrap();
        // A file is the user's to bring in, and the project holds it by then
        // (F-700).
        let ctx = match entry.spec.risk {
            Risk::NeverAi => Context::user(),
            _ => Context::agent(Phase::Act),
        };
        if let Some(file) = input.get("file").and_then(Value::as_str) {
            let kept = json!({
                "file": file, "name": "a.step", "bytes": 9, "may_share": true
            });
            let kept = registry
                .check(&Context::user(), "keep_reference", &kept)
                .unwrap();
            let kept = CoreExecutor.run(kept.call(), &ctx, &model).unwrap();
            model
                .apply(&serde_json::from_value(kept.change.unwrap()).unwrap())
                .unwrap();
        }
        let checked = registry.check(&ctx, name, &input).unwrap();
        let outcome = CoreExecutor.run(checked.call(), &ctx, &model).unwrap();
        let change: ChangeSet = serde_json::from_value(outcome.change.unwrap()).unwrap();
        let graph = change.parts[part].as_ref().unwrap();
        let feature = graph["features"].as_array().unwrap().last().unwrap();
        assert_eq!(
            feature["type"],
            json!(name.trim_start_matches("add_")),
            "{name}"
        );
        let record = feature["intent"].as_str().unwrap();
        let text = change.intents[record].as_ref().unwrap().text.clone();
        assert_eq!(json!(text), input["intent"], "{name}");
        let mut read = to_input(feature);
        read["part"] = input["part"].clone();
        read["intent"] = input["intent"].clone();
        assert_eq!(
            &registry.read(name, &read).unwrap(),
            checked.call(),
            "{name}"
        );
    }
}

#[test]
fn a_feature_from_the_menu_equals_the_same_one_from_an_ai_turn() {
    // AC-23: each tool the right-click menu offers for a face or an edge is
    // called once by the user's hand and once in an AI turn, with the same
    // input apart from the feature's id and reason. The inputs are the ones
    // the menu's form sends. crates/acw-app/tests/rebuild.rs makes the same
    // comparison on the real kernel.
    let edge = json!([{ "id": "e1", "edge": ["plate.end", "plate.side[e_front]"] }]);
    let entries = [
        ("add_fillet", json!({ "edges": edge, "radius_mm": 1.5 })),
        (
            "add_chamfer",
            json!({ "edges": edge, "distance_mm": { "expr": "t / 4" } }),
        ),
        (
            "add_shell",
            json!({ "open": [{ "face": "plate.end" }], "thickness_mm": 1 }),
        ),
        (
            "add_mirror",
            json!({ "features": ["plate"], "plane": { "face": "plate.side[e_left]" } }),
        ),
        (
            "add_revolve",
            json!({ "axis": { "edge": ["plate.end", "plate.side[e_front]"] },
                    "profile": "outline", "operation": "add", "angle_deg": 90 }),
        ),
        // ACW-56: an M3 heat insert at a typed position; the plate is made
        // for PLA on a P1S, whose fit table gives the numbers.
        (
            "add_hole",
            json!({ "on": { "face": "plate.end" }, "kind": "heat_insert", "size": "M3",
                    "at": [{ "id": "p1", "at_mm": [5, 5] }] }),
        ),
    ];
    let menu = acw_tools::catalogue::menu_tools(&Registry::new());
    for (tool, fields) in entries {
        assert!(menu.iter().any(|t| t["name"] == tool), "{tool}");
        let input = |id: &str, why: &str| {
            let mut input = fields.clone();
            input["part"] = json!("plate");
            input["id"] = json!(id);
            input["intent"] = json!(why);
            input
        };
        // What stays of a feature without its id and its reason.
        let made = |path: &CommandPath| {
            let mut feature = features(path, "plate").pop().unwrap();
            let id = feature.as_object_mut().unwrap().remove("id").unwrap();
            feature.as_object_mut().unwrap().remove("intent").unwrap();
            (feature, id.as_str().unwrap().to_string())
        };
        let measured = |envelope: &Envelope, id: &str| {
            assert!(envelope.ok, "{tool}: {envelope:?}");
            let text = serde_json::to_string(&envelope.measure).unwrap();
            serde_json::from_str::<Value>(&text.replace(id, "<id>")).unwrap()
        };
        let mut path = sketched_plate_for_pla();
        let before = path.transactions().state().clone();

        let by_hand = hand(&mut path, tool, input("by_hand_1", "By hand"));
        let hand_measure = measured(&by_hand, "by_hand_1");
        let (hand_feature, id) = made(&path);
        assert_eq!(id, "by_hand_1");
        let revision = path.transactions().revision();
        path.undo(
            Actor::User,
            revision,
            AT,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        )
        .unwrap();
        assert_eq!(path.transactions().state(), &before, "one undo step");

        let mut log = MemoryLog::default();
        let agent = Context::agent(Phase::Act);
        path.begin(&agent, path.transactions().revision(), AT, &mut log)
            .unwrap();
        let asked = input("by_ai", "The user asked for it");
        let by_ai = path.call(&agent, request(tool, &asked), &mut log);
        let ai_measure = measured(&by_ai, "by_ai");
        path.accept(
            &Context::user(),
            "The AI's",
            AT,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut log,
            },
        )
        .unwrap();
        let (ai_feature, id) = made(&path);
        assert_eq!(id, "by_ai");
        assert_eq!(hand_feature, ai_feature, "{tool}");
        assert_eq!(hand_measure, ai_measure, "{tool}");
        assert_eq!(by_hand.affected, by_ai.affected, "{tool}");
    }
}

#[test]
fn a_pattern_reports_its_copies() {
    let mut path = project(Box::new(Kernel::default()));
    assert!(hand(&mut path, "add_sketch", square("outline", "The outline")).ok);
    assert!(
        hand(
            &mut path,
            "add_extrude",
            extrude("plate", "outline", json!(4), "new")
        )
        .ok
    );
    assert!(
        hand(
            &mut path,
            "add_extrude",
            extrude("boss", "outline", json!(2), "add")
        )
        .ok
    );
    let pattern = json!({
        "part": "plate", "id": "bosses", "intent": "Three bosses in a row",
        "features": ["boss"],
        "linear": { "direction": { "axis": "X" }, "count": { "expr": "t / 1 mm - 1" },
                    "spacing_mm": 12 }
    });
    let made = hand(&mut path, "add_pattern", pattern);
    assert!(made.ok, "{made:?}");
    assert_eq!(made.measure["copies"], json!(2));
    assert_eq!(made.measure["faces_made"], json!(["bosses.face"]));
    assert_eq!(
        features(&path, "plate")[3]["linear"],
        json!({ "direction": { "axis": "X" }, "count": "t / 1 mm - 1", "spacing": "12 mm" })
    );
}

fn sketched_plate() -> CommandPath {
    sketched_plate_on(Box::new(Kernel::default()))
}

fn sketched_plate_on(geometry: Box<dyn Geometry + Send>) -> CommandPath {
    let mut path = project(geometry);
    assert!(hand(&mut path, "add_sketch", square("outline", "The outline")).ok);
    assert!(
        hand(
            &mut path,
            "add_extrude",
            extrude("plate", "outline", json!(4), "new")
        )
        .ok
    );
    path
}

/// [`project`] made for PLA on a P1S, its default target (F-800), so holes by
/// kind have a fit table (F-503).
fn project_for_pla() -> CommandPath {
    let mut model = state();
    let target = json!({ "printer": "bambu-lab-p1s", "material": "pla" });
    let user = Context::user();
    let checked = Registry::new().check(&user, "set_target", &target).unwrap();
    let outcome = CoreExecutor.run(checked.call(), &user, &model).unwrap();
    let change: ChangeSet = serde_json::from_value(outcome.change.unwrap()).unwrap();
    model.apply(&change).unwrap();
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Kernel::default()),
        Transactions::new(model, 1),
    )
}

/// [`sketched_plate`] in [`project_for_pla`].
fn sketched_plate_for_pla() -> CommandPath {
    let mut path = project_for_pla();
    assert!(hand(&mut path, "add_sketch", square("outline", "The outline")).ok);
    assert!(
        hand(
            &mut path,
            "add_extrude",
            extrude("plate", "outline", json!(4), "new")
        )
        .ok
    );
    path
}

fn entity_ids(path: &CommandPath) -> Vec<String> {
    features(path, "plate")[0]["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn edit_sketch_changes_entities_by_id() {
    let mut path = sketched_plate();
    // A changed entity keeps its place; a new one goes at the end; the
    // faces the edit made are those of the extrude that uses the sketch.
    let edit = json!({
        "part": "plate", "id": "outline",
        "upsert": [
            { "id": "e_right", "line": { "from_mm": [10, 0], "to_mm": [12, 5] } },
            { "id": "e_notch", "line": { "from_mm": [12, 5], "to_mm": [10, 10] } }
        ],
        "intent": "A notch on the right"
    });
    let edited = hand(&mut path, "edit_sketch", edit);
    assert!(edited.ok, "{edited:?}");
    assert_eq!(
        entity_ids(&path),
        ["e_front", "e_right", "e_back", "e_left", "e_notch"]
    );
    assert_eq!(
        features(&path, "plate")[0]["entities"][1],
        json!({ "id": "e_right", "line": { "from": ["10 mm", "0 mm"], "to": ["12 mm", "5 mm"] } })
    );
    assert_eq!(edited.measure["faces_made"], json!(["plate.side[e_notch]"]));
    assert_eq!(edited.measure["volume_change_mm3"], json!(0.0));
    let record = path
        .transactions()
        .state()
        .intent("edit.plate.outline.1")
        .unwrap();
    assert_eq!(record.text, "A notch on the right");

    let delete = json!({ "part": "plate", "id": "outline", "delete": ["e_notch"] });
    assert!(hand(&mut path, "edit_sketch", delete).ok);
    assert_eq!(
        entity_ids(&path),
        ["e_front", "e_right", "e_back", "e_left"]
    );
}

/// F-101: a wing is one entity, by the name of its profile and its sizes. A
/// tail too thin to print is taken with a warning.
#[test]
fn a_wing_is_one_entity_by_its_name_and_sizes() {
    let mut path = project_for_pla();
    let wing = |patch: Value| {
        let mut wing = json!({ "naca": "6412", "leading_edge_mm": [0, 0], "chord_mm": 45,
                               "angle_deg": -8 });
        let patch = patch.as_object().unwrap().clone();
        wing.as_object_mut().unwrap().extend(patch);
        json!({ "id": "w", "wing": wing })
    };
    let sketch = json!({
        "part": "plate", "id": "profile", "intent": "The front wing's profile",
        "on": { "plane": "YZ" }, "entities": [wing(json!({}))]
    });
    let added = hand(&mut path, "add_sketch", sketch);
    assert!(added.ok, "{added:?}");
    assert!(added.warnings.is_empty(), "{added:?}");
    assert_eq!(added.measure["closed_loops"], json!(1));
    // The published profile holds 0.0822 of the chord squared, and the
    // thicker tail adds a little.
    let share = added.measure["area_mm2"].as_f64().unwrap() / (45.0 * 45.0);
    assert!((0.082..0.092).contains(&share), "{share}");
    assert_eq!(
        features(&path, "plate")[0]["entities"][0],
        json!({ "id": "w", "wing": { "naca": "6412", "leading_edge": ["0 mm", "0 mm"],
                "chord": "45 mm", "angle": "-8 deg" } })
    );
    let made = hand(
        &mut path,
        "add_extrude",
        extrude("wing", "profile", json!(230), "new"),
    );
    let names = made.measure["faces_made"].as_array().unwrap();
    for face in [
        "wing.side[w.upper]",
        "wing.side[w.lower]",
        "wing.side[w.trailing]",
    ] {
        assert!(names.contains(&json!(face)), "{face} is not in {names:?}");
    }

    let thin = |answer: &Envelope| {
        assert!(answer.ok, "{answer:?}");
        let mut warnings = answer.warnings.iter();
        let found = warnings.find(|w| w.code == "TRAILING_EDGE_THIN");
        found.map(|w| (w.feature.clone().unwrap(), w.message.clone().unwrap()))
    };
    let edit = |patch: Value| {
        json!({ "part": "plate", "id": "profile", "intent": "Another wing",
                "upsert": [wing(patch)] })
    };
    let edited = hand(
        &mut path,
        "edit_sketch",
        edit(json!({ "trailing_edge_mm": 0.5 })),
    );
    let (feature, said) = thin(&edited).unwrap();
    assert_eq!(feature, "profile");
    assert!(
        said.contains("0.5 mm") && said.contains("0.84 mm"),
        "{said}"
    );
    assert!(said.contains("leave trailing_edge_mm out"), "{said}");
    let edited = hand(&mut path, "edit_sketch", edit(json!({ "chord_mm": 10 })));
    let (_, said) = thin(&edited).unwrap();
    assert!(
        said.contains("0.6 mm") && said.contains("longer chord"),
        "{said}"
    );
    let set = json!({ "part": "plate", "id": "profile",
                      "set": { "entities": [wing(json!({ "trailing_edge_mm": 0.4 }))] } });
    assert!(thin(&hand(&mut path, "set_feature", set)).is_some());
    let set = json!({ "part": "plate", "id": "profile", "set": { "entities": [wing(json!({}))] } });
    assert_eq!(thin(&hand(&mut path, "set_feature", set)), None);
}

/// F-101, F-102: a smooth curve goes through points that parameters may
/// give, and carries on the line it leaves.
#[test]
fn a_smooth_curve_goes_through_its_points() {
    let mut path = project(Box::new(Kernel::default()));
    let line = |id: &str, from: Value, to: Value| json!({ "id": id, "line": { "from_mm": from, "to_mm": to } });
    let sketch = json!({
        "part": "plate", "id": "outline", "intent": "A plate with a round shoulder",
        "on": { "plane": "XY" },
        "entities": [
            line("floor", json!([0, 0]), json!([30, 0])),
            line("side", json!([30, 0]), json!([30, 10])),
            { "id": "back", "spline": {
                "points_mm": [[30, 10], [20, { "expr": "t * 4" }], [0, 20]],
                "smooth": "start", "end_angle_deg": 180 } },
            line("nose", json!([0, 20]), json!([0, 0]))
        ]
    });
    let added = hand(&mut path, "add_sketch", sketch);
    assert!(added.ok, "{added:?}");
    assert_eq!(added.measure["closed_loops"], json!(1));
    assert_eq!(
        features(&path, "plate")[0]["entities"][2],
        json!({ "id": "back", "spline": {
            "points": [["30 mm", "10 mm"], ["20 mm", "t * 4"], ["0 mm", "20 mm"]],
            "smooth": "start", "end_angle": "180 deg" } })
    );
    let plate = extrude("plate", "outline", json!(4), "new");
    let made = hand(&mut path, "add_extrude", plate);
    let names = made.measure["faces_made"].as_array().unwrap();
    assert!(names.contains(&json!("plate.side[back]")), "{names:?}");
    // The point moves with its parameter, also under another name.
    let set = hand(
        &mut path,
        "set_parameter",
        json!({ "name": "t", "value": "4.5 mm" }),
    );
    assert!(set.ok, "{set:?}");
    assert_eq!(set.measure["used_by"], json!(["plate/outline"]));
}

/// F-101: a rectangle, a slot and a polygon are one entity each, by their
/// sizes. The core draws them, measures them and names their sides.
#[test]
fn a_shape_is_one_entity_by_its_sizes() {
    use std::f64::consts::PI;
    let mut path = project(Box::new(Kernel::default()));
    let rect = |radius: Value| {
        json!({ "id": "r", "rect": { "centre_mm": [0, 0], "length_mm": 60,
                "width_mm": { "expr": "rail_h * 5" }, "corner_radius_mm": radius } })
    };
    let sketch = json!({
        "part": "plate", "id": "outline", "intent": "A rounded plate with a slot and a nut's seat",
        "on": { "plane": "XY" },
        "entities": [
            rect(json!({ "expr": "t" })),
            { "id": "a", "slot": { "centre_mm": [15, 0], "between_centres_mm": 8, "width_mm": 3.4,
                                   "angle_deg": 90 } },
            { "id": "p", "polygon": { "centre_mm": [-15, 0], "sides": 6, "across_flats_mm": 5.5 } }
        ]
    });
    let added = hand(&mut path, "add_sketch", sketch);
    assert!(added.ok, "{added:?}");
    assert_eq!(added.measure["closed_loops"], json!(3));
    assert_eq!(added.measure["open_chains"], json!(0));
    let slot = 8.0 * 3.4 + PI * 1.7 * 1.7;
    let hexagon = 6.0 * 2.75 * 2.75 * (PI / 6.0).tan();
    let area = 60.0 * 40.0 - (4.0 - PI) * 16.0 - slot - hexagon;
    let measured = added.measure["area_mm2"].as_f64().unwrap();
    assert!((measured - area).abs() < 1e-6, "{measured} is not {area}");
    // The graph holds the sizes, never the lines and arcs.
    assert_eq!(
        features(&path, "plate")[0]["entities"][0],
        json!({ "id": "r", "rect": { "centre": ["0 mm", "0 mm"], "length": "60 mm",
                "width": "rail_h * 5", "corner_radius": "t" } })
    );

    let plate = extrude("plate", "outline", json!(4), "new");
    let made = hand(&mut path, "add_extrude", plate);
    let names = made.measure["faces_made"].as_array().unwrap();
    for face in [
        "plate.side[r.south_east]",
        "plate.side[a.west]",
        "plate.side[p.s6]",
    ] {
        assert!(names.contains(&json!(face)), "{face} is not in {names:?}");
    }
    // A size that follows a parameter counts as its use (F-102).
    let set = json!({ "name": "t", "value": "6 mm" });
    let set = hand(&mut path, "set_parameter", set);
    assert!(set.ok, "{set:?}");
    assert_eq!(set.measure["used_by"], json!(["plate/outline"]));

    // Another radius makes no new names, and one too large says which fits.
    let edit =
        |radius: f64| json!({ "part": "plate", "id": "outline", "upsert": [rect(json!(radius))] });
    let edited = hand(&mut path, "edit_sketch", edit(12.0));
    assert!(edited.ok, "{edited:?}");
    assert_eq!(edited.measure["faces_made"], json!([]));
    let refused = hand(&mut path, "edit_sketch", edit(20.5)).error.unwrap();
    assert_eq!(refused.code, ErrorCode::InvalidInput);
    assert_eq!(refused.feature.as_deref(), Some("outline"));
    assert_eq!(
        refused.field.as_deref(),
        Some("entities[0].rect.corner_radius")
    );
    assert!(
        refused.message.contains("the largest that fits is 20 mm"),
        "{refused}"
    );
}

/// ACW-208: an arm between two eyes is given by its two ends. It follows the
/// parameter an eye moves by, and an edit moves one end and keeps the other.
#[test]
fn a_slot_from_point_to_point_follows_its_ends() {
    let mut path = project(Box::new(Kernel::default()));
    let reach = json!({ "name": "reach", "value": "70 mm" });
    assert!(hand(&mut path, "set_parameter", reach).ok);
    let arm = |to: Value| json!({ "id": "arm", "slot": { "from_mm": [0, 25], "to_mm": to, "width_mm": 6 } });
    let sketch = json!({
        "part": "plate", "id": "rear_line", "intent": "The rear arm, from eye to eye",
        "on": { "plane": "XY" },
        "entities": [arm(json!([{ "expr": "reach" }, 0]))]
    });
    let added = hand(&mut path, "add_sketch", sketch);
    assert!(added.ok, "{added:?}");
    let measured = added.measure["area_mm2"].as_f64().unwrap();
    let area = 70_f64.hypot(25.0) * 6.0 + std::f64::consts::PI * 9.0;
    assert!((measured - area).abs() < 1e-6, "{measured}");
    assert_eq!(
        features(&path, "plate")[0]["entities"][0],
        json!({ "id": "arm", "slot": { "from": ["0 mm", "25 mm"], "to": ["reach", "0 mm"],
                "width": "6 mm" } })
    );
    let made = hand(
        &mut path,
        "add_extrude",
        extrude("rear", "rear_line", json!(5), "new"),
    );
    let names = made.measure["faces_made"].clone();
    assert!(
        names.to_string().contains("rear.side[arm.north]"),
        "{names}"
    );

    // The wheel goes out, and the arm with it.
    let further = json!({ "name": "reach", "value": "78 mm" });
    let set = hand(&mut path, "set_parameter", further);
    assert!(set.ok, "{set:?}");
    assert_eq!(set.measure["used_by"], json!(["plate/rear_line"]));

    // One end moves by hand, and the arm's sides keep their names.
    let edit = |to: Value| json!({ "part": "plate", "id": "rear_line", "upsert": [arm(to)] });
    let swept = edit(json!([{ "expr": "reach" }, 12]));
    let edited = hand(&mut path, "edit_sketch", swept);
    assert!(edited.ok, "{edited:?}");
    assert_eq!(
        features(&path, "plate")[0]["entities"][0]["slot"],
        json!({ "from": ["0 mm", "25 mm"], "to": ["reach", "12 mm"], "width": "6 mm" })
    );

    // An end on the other one leaves no arm.
    let refused = hand(&mut path, "edit_sketch", edit(json!([0, 25])));
    let refused = refused.error.unwrap();
    assert_eq!(refused.field.as_deref(), Some("entities[0].slot.to"));
    assert!(refused.message.contains("the same point"), "{refused}");
}

#[test]
fn edit_sketch_refuses_what_it_cannot_do() {
    let mut path = sketched_plate();
    let cases = [
        (
            json!({ "part": "plate", "id": "outline", "delete": ["e_gone"] }),
            "delete[0]",
            "no entity",
        ),
        (
            json!({ "part": "plate", "id": "outline",
                    "delete": ["e_front", "e_right", "e_back", "e_left"] }),
            "delete",
            "no entity left",
        ),
        (
            json!({ "part": "plate", "id": "plate", "delete": ["e_front"] }),
            "id",
            "not a sketch",
        ),
        (
            json!({ "part": "plate", "id": "nothing", "delete": ["e_front"] }),
            "id",
            "no feature",
        ),
    ];
    for (input, field, says) in cases {
        let err = hand(&mut path, "edit_sketch", input.clone()).error.unwrap();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{input}");
        assert_eq!(err.field.as_deref(), Some(field), "{input}");
        assert!(err.message.contains(says), "{input}: {}", err.message);
    }
    assert_eq!(entity_ids(&path).len(), 4);
}

#[test]
fn a_sketch_on_a_part_without_a_body_has_no_feature_measurements() {
    // A sketch edited before any feature uses it: the part has no body yet.
    let mut path = project(Box::new(Kernel::default()));
    assert!(hand(&mut path, "add_sketch", square("outline", "The outline")).ok);
    let edit = json!({ "part": "plate", "id": "outline", "delete": ["e_left"] });
    let edited = hand(&mut path, "edit_sketch", edit);
    assert!(edited.ok, "{edited:?}");
    assert!(edited.measure.is_empty());
    assert_eq!(edited.warnings[0].code, "MEASURE_MISSING");
}

fn find(path: &mut CommandPath, ctx: &Context, input: Value, log: &mut MemoryLog) -> Envelope {
    path.call(ctx, request("find_faces", &input), log)
}

fn names(envelope: &Envelope) -> Vec<String> {
    envelope
        .measure
        .get("faces")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("{envelope:?}"))
        .iter()
        .map(|f| f["name"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn find_faces_filters_the_worker_s_list_in_an_agent_turn() {
    let kernel = Kernel::default();
    let path = sketched_plate_on(Box::new(kernel.clone()));
    let mut graph = path.transactions().state().part("plate").unwrap().clone();
    graph["aliases"] = json!({ "top": "plate.end", "lid_seat": "plate.end" });
    let mut state = path.transactions().state().clone();
    state
        .apply(&ChangeSet::default().set_part("plate", graph))
        .unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(kernel.clone()),
        Transactions::new(state, 1),
    );
    let mut log = MemoryLog::default();
    // Clarify offers the read tools: find_faces among them (F-203).
    let agent = Context::agent(Phase::Clarify);
    path.begin(&agent, 1, AT, &mut log).unwrap();

    let all = find(&mut path, &agent, json!({ "part": "plate" }), &mut log);
    assert!(all.ok, "{all:?}");
    assert_eq!(names(&all).len(), 7);
    let top = &all.measure["faces"][2];
    assert_eq!(
        top,
        &json!({ "name": "plate.end", "aliases": ["lid_seat", "top"], "surface": "plane",
                 "area_mm2": 96.0, "normal_unit": [0.0, 0.0, 1.0] })
    );
    assert_eq!(all.measure["faces"][0]["aliases"], json!([]));
    assert_eq!(all.measure["faces"][0]["surface"], json!("cylinder"));
    // Mixed kinds and kinds outside the five are `other`.
    assert_eq!(all.measure["faces"][5]["surface"], json!("other"));
    assert_eq!(all.measure["faces"][6]["surface"], json!("other"));

    let up = find(
        &mut path,
        &agent,
        json!({ "part": "plate", "surface": "plane", "normal": "+Z" }),
        &mut log,
    );
    assert_eq!(names(&up), ["plate.end"]);
    let down = find(
        &mut path,
        &agent,
        json!({ "part": "plate", "normal": "-Z" }),
        &mut log,
    );
    assert_eq!(names(&down), ["hollow.inner[plate.end]", "plate.start"]);
    let of_plate = find(
        &mut path,
        &agent,
        json!({ "part": "plate", "feature": "plate" }),
        &mut log,
    );
    assert_eq!(
        names(&of_plate),
        ["plate.end", "plate.side[e_front]", "plate.start"]
    );
    let sides = find(
        &mut path,
        &agent,
        json!({ "part": "plate", "role": "side" }),
        &mut log,
    );
    assert_eq!(
        names(&sides),
        [
            "boss.side[c]",
            "plate.side[e_front]",
            "vents[2]/vent.side[a]"
        ]
    );
    // An inner face's role is inner, though its key holds a dot.
    let inner = find(
        &mut path,
        &agent,
        json!({ "part": "plate", "role": "inner" }),
        &mut log,
    );
    assert_eq!(names(&inner), ["hollow.inner[plate.end]"]);
    let others = find(
        &mut path,
        &agent,
        json!({ "part": "plate", "surface": "other" }),
        &mut log,
    );
    assert_eq!(names(&others), ["round.face[rim]", "vents[2]/vent.side[a]"]);

    // Near a point: the nearest names, and those within 0.01 mm of it.
    let near = find(
        &mut path,
        &agent,
        json!({ "part": "plate", "near_mm": [0, { "expr": "t" }, 4] }),
        &mut log,
    );
    assert_eq!(names(&near), ["plate.end", "plate.side[e_front]"]);
    let asked = kernel.queries.lock().unwrap().last().unwrap().clone();
    assert_eq!(
        asked["measure"],
        json!({ "what": "faces", "near_mm": [0.0, 4.0, 4.0] })
    );
    assert_eq!(asked["part"], json!("plate"));
    let near_plane = find(
        &mut path,
        &agent,
        json!({ "part": "plate", "near_mm": [0, 0, 0], "normal": "-Z" }),
        &mut log,
    );
    assert_eq!(names(&near_plane), ["hollow.inner[plate.end]"]);

    // A feature the part does not have, and a point that does not resolve.
    let err = find(
        &mut path,
        &agent,
        json!({ "part": "plate", "feature": "lid" }),
        &mut log,
    )
    .error
    .unwrap();
    assert_eq!(
        (err.code, err.field.as_deref()),
        (ErrorCode::InvalidInput, Some("feature"))
    );
    let err = find(
        &mut path,
        &agent,
        json!({ "part": "plate", "near_mm": [0, { "expr": "t * t" }, 0] }),
        &mut log,
    )
    .error
    .unwrap();
    assert_eq!(
        (err.code, err.field.as_deref()),
        (ErrorCode::InvalidInput, Some("near_mm[1]"))
    );
    // Reading changes nothing in the turn.
    path.reject(&agent, AT, &mut log).unwrap();
}

#[test]
fn measure_reaches_the_worker_from_an_agent_turn() {
    let kernel = Kernel::default();
    let mut path = project(Box::new(kernel.clone()));
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Plan);
    path.begin(&agent, 1, AT, &mut log).unwrap();
    let input = json!({ "part": "plate", "what": "distance",
        "refs": [{ "face": "plate.start" }, { "face": "plate.end" }] });
    let measured = path.call(&agent, request("measure", &input), &mut log);
    assert!(measured.ok, "{measured:?}");
    assert_eq!(measured.measure["distance_mm"], json!(6.0));
    assert_eq!(kernel.queries.lock().unwrap().len(), 1);
}

#[test]
fn a_part_that_does_not_rebuild_has_no_faces_to_list() {
    struct Broken;
    impl Geometry for Broken {
        fn rebuild_part(&mut self, _request: &Value) -> Result<Value, ToolError> {
            Ok(Value::Null)
        }
        fn query(&mut self, _request: &Value) -> Result<Value, ToolError> {
            Err(ToolError::new(
                ErrorCode::RefNotFound,
                "no feature made a face with this name",
            )
            .at_feature("hole")
            .at_reference("plate.top"))
        }
    }
    let mut path = project(Box::new(Broken));
    let mut log = MemoryLog::default();
    let envelope = path.read(request("find_faces", &json!({ "part": "plate" })), &mut log);
    let err = envelope.error.unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.feature.as_deref(), Some("hole"));
    assert!(err.message.contains("does not rebuild"), "{}", err.message);
}

/// A geometry whose every query answers with the same list.
struct Listing(Value);

impl Geometry for Listing {
    fn rebuild_part(&mut self, _request: &Value) -> Result<Value, ToolError> {
        Ok(Value::Null)
    }
    fn query(&mut self, _request: &Value) -> Result<Value, ToolError> {
        Ok(self.0.clone())
    }
}

fn listed(name: &str, distance: f64) -> Value {
    json!({ "name": name, "faces": 1, "kind": "plane", "area_mm2": 1.0, "distance_mm": distance })
}

#[test]
fn near_keeps_the_names_within_0_01_mm_of_the_nearest() {
    let listing = json!({ "faces": [
        listed("plate.end", 2.0),
        listed("plate.side[a]", 2.009),
        listed("plate.side[b]", 2.011),
        listed("plate.start", 6.0),
    ] });
    let mut path = project(Box::new(Listing(listing)));
    let mut log = MemoryLog::default();
    let input = json!({ "part": "plate", "near_mm": [0, 0, 8] });
    let found = path.read(request("find_faces", &input), &mut log);
    assert_eq!(names(&found), ["plate.end", "plate.side[a]"]);
}

#[test]
fn a_face_list_the_core_cannot_read_is_a_broken_worker_not_a_short_list() {
    let near = json!({ "part": "plate", "near_mm": [0, 0, 0] });
    let all = json!({ "part": "plate" });
    let cases = [
        (json!({ "listed": [] }), &all),
        (
            json!({ "faces": [listed("plate.end", 0.0), { "name": "plate.start", "kind": "plane" }] }),
            &all,
        ),
        (
            json!({ "faces": [{ "name": "plate.end", "faces": 1, "kind": "plane", "area_mm2": 1.0 }] }),
            &near,
        ),
        (
            json!({ "faces": [{ "name": "plate.end", "faces": 1, "kind": "plane", "area_mm2": 1.0,
                                "facing": "up" }] }),
            &all,
        ),
    ];
    for (listing, input) in cases {
        let mut path = project(Box::new(Listing(listing.clone())));
        let mut log = MemoryLog::default();
        let envelope = path.read(request("find_faces", input), &mut log);
        let err = envelope.error.unwrap_or_else(|| panic!("{listing}"));
        assert_eq!(err.code, ErrorCode::WorkerCrashed, "{listing}");
        assert_eq!(err.part.as_deref(), Some("plate"));
        assert!(err.message.contains("unreadable"), "{}", err.message);
    }
}

#[test]
fn the_query_group_is_read_only_and_offered_in_every_phase() {
    let registry = Registry::new();
    for phase in [Phase::Clarify, Phase::Plan, Phase::Act] {
        let offered: Vec<&str> = registry
            .offered(&Context::agent(phase))
            .iter()
            .filter(|s| s.group == Group::Query)
            .map(|s| s.name)
            .collect();
        assert_eq!(
            offered,
            [
                "explain_value",
                "find_faces",
                "find_ready_parts",
                "get_model_summary",
                "get_shopping_list",
                "measure"
            ],
            "{phase:?}"
        );
    }
    assert!(
        registry
            .entries()
            .filter(|e| e.spec.group == Group::Query)
            .all(|e| e.spec.effect == Effect::Read)
    );
}

#[test]
fn modeling_tools_wait_for_the_act_phase() {
    let mut path = project(Box::new(Unchecked));
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Plan);
    path.begin(&agent, 1, AT, &mut log).unwrap();
    let err = path
        .call(
            &agent,
            request("add_sketch", &square("outline", "The outline")),
            &mut log,
        )
        .error
        .unwrap();
    assert_eq!(err.code, ErrorCode::Denied);
}

fn graph(path: &CommandPath, part: &str) -> Value {
    path.transactions().view().part(part).unwrap().clone()
}

fn refusal(envelope: &Envelope) -> &ToolError {
    envelope
        .error
        .as_ref()
        .unwrap_or_else(|| panic!("not refused: {envelope:?}"))
}

/// The plate, a second sketch, and a cutter body extruded from it.
fn plate_with_cutter() -> CommandPath {
    let mut path = sketched_plate_on(Box::new(Kernel::default()));
    assert!(
        hand(
            &mut path,
            "add_sketch",
            square("slot_s", "The slot's outline")
        )
        .ok
    );
    let mut cutter = extrude("cutter", "slot_s", json!(2), "new");
    cutter["body"] = json!("cutter");
    let made = hand(&mut path, "add_extrude", cutter);
    assert!(made.ok, "{made:?}");
    path
}

/// ACW-188: a loft says how far it swings out between its profiles, and a
/// change that makes it do so too far comes with a warning.
#[test]
fn a_loft_that_swings_out_says_so_and_a_calm_one_does_not() {
    let mut path = project(Box::new(Kernel::default()));
    let block = |path: &mut CommandPath, id: &str, sketch: &str, operation: &str| {
        hand(
            path,
            "add_extrude",
            json!({ "part": "plate", "id": id, "intent": "A block", "profile": sketch,
                    "distance_mm": 4, "operation": operation }),
        )
    };
    for (i, id) in ["low", "kink", "mid", "top"].into_iter().enumerate() {
        let mut sketch = square(id, "A profile");
        sketch["on"] = json!({ "plane": "XY", "offset_mm": 10 * i });
        assert!(hand(&mut path, "add_sketch", sketch).ok);
    }
    assert!(block(&mut path, "block", "low", "new").ok);
    let smooth = |id: &str, profiles: Value| {
        json!({ "part": "plate", "id": id, "intent": "The spout", "profiles": profiles,
                "operation": "add" })
    };
    let named = |envelope: &Envelope| -> Vec<(String, Option<String>)> {
        assert!(envelope.ok, "{envelope:?}");
        let warnings = envelope.warnings.iter();
        warnings
            .map(|w| (w.code.clone(), w.feature.clone()))
            .collect()
    };
    let swings = |id: &str| vec![("LOFT_SWINGS".to_string(), Some(id.to_string()))];
    let kinked = json!(["low", "kink", "mid", "top"]);
    let calm = json!(["low", "mid", "top"]);

    // The preview of a form says it before the user adds the loft.
    let input = smooth("spout", kinked.clone());
    let revision = path.transactions().revision();
    let shown = path.preview(request("add_loft", &input), revision);
    assert_eq!(named(&shown), swings("spout"));
    let added = hand(&mut path, "add_loft", input);
    assert_eq!(named(&added), swings("spout"));
    assert_eq!(added.measure["stray_mm"], json!(1.6));
    assert_eq!(added.measure["stray_between"], json!(["kink", "mid"]));
    let message = added.warnings[0].message.clone().unwrap();
    assert!(
        message.contains("between kink and mid") && message.contains("1.60 mm"),
        "{message}"
    );

    // An edit elsewhere does not say it again.
    assert_eq!(named(&block(&mut path, "cap", "top", "add")), []);

    // The profile that turns too sharply goes, and the loft is calm.
    let set = |path: &mut CommandPath, set: Value| {
        let input = json!({ "part": "plate", "id": "spout", "set": set });
        hand(path, "set_feature", input)
    };
    let better = set(&mut path, json!({ "profiles": calm }));
    assert_eq!(named(&better), []);
    assert_eq!(better.measure["stray_mm"], json!(0.2));
    assert_eq!(better.measure["stray_between"], json!(["mid", "top"]));
    assert_eq!(
        named(&set(&mut path, json!({ "profiles": kinked }))),
        swings("spout")
    );

    // Straight sides do not swing.
    let ruled = set(&mut path, json!({ "ruled": true }));
    assert_eq!(named(&ruled), []);
    assert!(!ruled.measure.contains_key("stray_mm"), "{ruled:?}");
}

#[test]
fn loft_sweep_and_boolean_write_their_features() {
    // F-101: the last three feature types of Appendix B, 4.3.
    let mut path = plate_with_cutter();
    let boolean = json!({ "part": "plate", "id": "slot", "intent": "Cut the slot",
                          "operation": "cut", "tool": "cutter" });
    let cut = hand(&mut path, "add_boolean", boolean.clone());
    assert!(cut.ok, "{cut:?}");
    assert_eq!(
        features(&path, "plate").last().unwrap(),
        &json!({ "type": "boolean", "id": "slot", "intent": "feature.plate.slot",
                 "operation": "cut", "tool": "cutter" })
    );
    assert_eq!(cut.measure["faces_made"], json!(["slot.face"]));
    assert_eq!(graph(&path, "plate")["bodies"], json!(["main", "cutter"]));
    // A body is not its own tool, and a boolean never makes a body.
    let mut own = boolean.clone();
    own["id"] = json!("again");
    own["tool"] = json!("main");
    assert_eq!(
        refusal(&hand(&mut path, "add_boolean", own))
            .field
            .as_deref(),
        Some("tool")
    );
    let mut new = boolean.clone();
    new["operation"] = json!("new");
    assert_eq!(
        refusal(&hand(&mut path, "add_boolean", new)).code,
        ErrorCode::InvalidInput
    );
    // The cutter is used up, so a second boolean with it is refused at
    // that feature by the core (Appendix B, section 6, rule 4).
    let mut twice = boolean;
    twice["id"] = json!("twice");
    let err = refusal(&hand(&mut path, "add_boolean", twice)).clone();
    assert_eq!(
        (err.code, err.feature.as_deref()),
        (ErrorCode::InvalidInput, Some("twice"))
    );

    // A loft between two sketches, and a sweep of a circle along a line.
    let mut path = project(Box::new(Kernel::default()));
    assert!(hand(&mut path, "add_sketch", square("base", "The base")).ok);
    let mut top = square("top", "The top");
    top["on"] = json!({ "plane": "XY", "offset_mm": 5 });
    assert!(hand(&mut path, "add_sketch", top).ok);
    let loft = hand(
        &mut path,
        "add_loft",
        json!({ "part": "plate", "id": "blend", "intent": "Blend base to top",
                "profiles": ["base", "top"], "ruled": true, "operation": "new" }),
    );
    assert!(loft.ok, "{loft:?}");
    assert_eq!(
        features(&path, "plate").last().unwrap(),
        &json!({ "type": "loft", "id": "blend", "intent": "feature.plate.blend",
                 "profiles": ["base", "top"], "ruled": true, "operation": "new" })
    );
    let twice = hand(
        &mut path,
        "add_loft",
        json!({ "part": "plate", "id": "again", "intent": "One profile twice",
                "profiles": ["base", "base"], "operation": "add" }),
    );
    assert_eq!(refusal(&twice).field.as_deref(), Some("profiles[1]"));
    let ring = json!({ "part": "plate", "id": "ring", "intent": "The guide's section",
        "on": { "plane": "XZ" },
        "entities": [{ "id": "g_ring", "circle": { "centre_mm": [0, 2], "d_mm": 1 } }] });
    assert!(hand(&mut path, "add_sketch", ring).ok);
    let line = json!({ "part": "plate", "id": "route", "intent": "The guide's route",
        "on": { "plane": "XY" },
        "entities": [{ "id": "r_1", "line": { "from_mm": [0, 0], "to_mm": [0, 8] } }] });
    assert!(hand(&mut path, "add_sketch", line).ok);
    let sweep = hand(
        &mut path,
        "add_sweep",
        json!({ "part": "plate", "id": "guide", "intent": "A guide along the route",
                "profile": "ring", "path": "route", "operation": "add" }),
    );
    assert!(sweep.ok, "{sweep:?}");
    assert_eq!(
        features(&path, "plate").last().unwrap(),
        &json!({ "type": "sweep", "id": "guide", "intent": "feature.plate.guide",
                 "profile": "ring", "path": "route", "operation": "add" })
    );
    let same = hand(
        &mut path,
        "add_sweep",
        json!({ "part": "plate", "id": "again", "intent": "Path and profile in one",
                "profile": "ring", "path": "ring", "operation": "add" }),
    );
    assert_eq!(refusal(&same).field.as_deref(), Some("path"));
}

#[test]
fn delete_feature_takes_out_the_feature_and_what_only_names_it() {
    let mut path = plate_with_cutter();
    let named = |path: &mut CommandPath, alias: &str, face: &str| {
        let set = hand(
            path,
            "set_alias",
            json!({ "part": "plate", "alias": alias, "face": face }),
        );
        assert!(set.ok, "{set:?}");
    };
    named(&mut path, "top", "plate.end");
    named(&mut path, "cutter_top", "cutter.end");

    // The cutter goes, with its alias and its body.
    let deleted = hand(
        &mut path,
        "delete_feature",
        json!({ "part": "plate", "id": "cutter", "intent": "The slot moves to a later part" }),
    );
    assert!(deleted.ok, "{deleted:?}");
    let ids: Vec<Value> = features(&path, "plate")
        .iter()
        .map(|f| f["id"].clone())
        .collect();
    assert_eq!(ids, [json!("outline"), json!("plate"), json!("slot_s")]);
    let after = graph(&path, "plate");
    assert_eq!(after["aliases"], json!({ "top": "plate.end" }));
    assert_eq!(after["bodies"], json!(["main"]));
    assert_eq!(deleted.warnings.len(), 1, "{:?}", deleted.warnings);
    let warning = &deleted.warnings[0];
    assert_eq!(
        (
            warning.code.as_str(),
            warning.feature.as_deref(),
            warning.reference.as_deref()
        ),
        ("ALIAS_REMOVED", Some("cutter"), Some("cutter.end"))
    );
    // Measured on the rebuild: the plate as it is now.
    assert_eq!(deleted.measure["volume_change_mm3"], json!(-200.0));
    assert_eq!(deleted.measure["faces_made"], json!([]));
    // Why it existed stays; why it went is an edit record beside it.
    let state = path.transactions().state();
    assert!(state.intent("feature.plate.cutter").is_some());
    assert_eq!(
        state.intent("edit.plate.cutter.1").unwrap().text,
        "The slot moves to a later part"
    );
    assert!(Registry::new().conforms("delete_feature", &deleted).is_ok());

    // A feature that a later one uses stays, and the refusal names the
    // later feature (F-214).
    let refused = hand(
        &mut path,
        "delete_feature",
        json!({ "part": "plate", "id": "outline" }),
    );
    let err = refusal(&refused);
    assert_eq!(
        (err.code, err.feature.as_deref()),
        (ErrorCode::InvalidInput, Some("plate"))
    );
    assert_eq!(features(&path, "plate").len(), 3);
    assert!(Registry::new().conforms("delete_feature", &refused).is_ok());
    let unknown = hand(
        &mut path,
        "delete_feature",
        json!({ "part": "plate", "id": "lid" }),
    );
    assert_eq!(refusal(&unknown).field.as_deref(), Some("id"));
}

#[test]
fn set_alias_points_changes_and_removes() {
    let mut path = sketched_plate_on(Box::new(Kernel::default()));
    let alias = |path: &mut CommandPath, input: Value| hand(path, "set_alias", input);

    let set = alias(
        &mut path,
        json!({ "part": "plate", "alias": "top", "face": "plate.end" }),
    );
    assert!(set.ok, "{set:?}");
    assert_eq!(
        Value::Object(set.measure.clone()),
        json!({ "alias": "top", "face": "plate.end" })
    );
    assert_eq!(
        graph(&path, "plate")["aliases"],
        json!({ "top": "plate.end" })
    );

    let moved = alias(
        &mut path,
        json!({ "part": "plate", "alias": "top", "face": "plate.start" }),
    );
    assert_eq!(
        Value::Object(moved.measure.clone()),
        json!({ "alias": "top", "face": "plate.start", "was": "plate.end" })
    );

    // An alias points at a face name, never at another alias, and only at
    // a name some feature makes (Appendix B, 5.1 rule 5).
    let to_alias = alias(
        &mut path,
        json!({ "part": "plate", "alias": "lid", "face": "top" }),
    );
    assert_eq!(refusal(&to_alias).field.as_deref(), Some("face"));
    let nowhere = alias(
        &mut path,
        json!({ "part": "plate", "alias": "roof", "face": "lid.end" }),
    );
    let err = refusal(&nowhere);
    assert_eq!(
        (err.code, err.field.as_deref()),
        (ErrorCode::InvalidInput, Some("aliases.roof"))
    );

    let removed = alias(&mut path, json!({ "part": "plate", "alias": "top" }));
    assert_eq!(
        Value::Object(removed.measure.clone()),
        json!({ "alias": "top", "was": "plate.start" })
    );
    assert_eq!(graph(&path, "plate").get("aliases"), None);
    let again = alias(&mut path, json!({ "part": "plate", "alias": "top" }));
    assert_eq!(refusal(&again).field.as_deref(), Some("alias"));

    // An alias a reference uses cannot go: the reference would name
    // nothing.
    assert!(
        alias(
            &mut path,
            json!({ "part": "plate", "alias": "top", "face": "plate.end" })
        )
        .ok
    );
    let shell = hand(
        &mut path,
        "add_shell",
        json!({ "part": "plate", "id": "hollow", "intent": "Hollow from the top",
                "open": [{ "face": "top" }], "thickness_mm": 1 }),
    );
    assert!(shell.ok, "{shell:?}");
    let used = alias(&mut path, json!({ "part": "plate", "alias": "top" }));
    assert_eq!(refusal(&used).code, ErrorCode::InvalidInput);
    assert_eq!(
        graph(&path, "plate")["aliases"],
        json!({ "top": "plate.end" })
    );
}

#[test]
fn create_part_adds_an_empty_part_in_the_act_phase() {
    let mut path = project(Box::new(Kernel::default()));
    let mut log = MemoryLog::default();
    let planning = Context::agent(Phase::Plan);
    path.begin(&planning, 1, AT, &mut log).unwrap();
    let early = path.call(
        &planning,
        request("create_part", &json!({ "part": "lid" })),
        &mut log,
    );
    assert_eq!(refusal(&early).code, ErrorCode::Denied);
    path.reject(&planning, AT, &mut log).unwrap();

    let agent = Context::agent(Phase::Act);
    path.begin(&agent, 1, AT, &mut log).unwrap();
    let made = path.call(
        &agent,
        request("create_part", &json!({ "part": "lid" })),
        &mut log,
    );
    assert!(made.ok, "{made:?}");
    assert_eq!(
        Value::Object(made.measure.clone()),
        json!({ "part": "lid" })
    );
    assert_eq!(
        graph(&path, "lid"),
        json!({ "schema_version": 1, "part": "lid", "bodies": [], "features": [] })
    );
    let twice = path.call(
        &agent,
        request("create_part", &json!({ "part": "plate" })),
        &mut log,
    );
    assert_eq!(refusal(&twice).field.as_deref(), Some("part"));
    // D-02: its file could not be written on Windows, which would stop every save.
    for name in [
        "con",
        "a_name_longer_than_a_file_of_a_part_may_have_and_longer_than_that",
    ] {
        let answer = path.call(
            &agent,
            request("create_part", &json!({ "part": name })),
            &mut log,
        );
        assert_eq!(refusal(&answer).field.as_deref(), Some("part"), "{name}");
    }
    // The new part takes features in the same turn.
    let mut outline = square("outline", "The lid's outline");
    outline["part"] = json!("lid");
    assert!(
        path.call(&agent, request("add_sketch", &outline), &mut log)
            .ok
    );
    path.accept(
        &Context::user(),
        "A lid",
        AT,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut log,
        },
    )
    .unwrap();
    assert_eq!(
        path.transactions().state().part_ids().collect::<Vec<_>>(),
        ["lid", "plate"]
    );
}

#[test]
fn delete_feature_at_the_edges() {
    // The only feature that made the body: the part keeps its sketch and
    // has nothing left to measure.
    let mut path = sketched_plate();
    let bare = hand(
        &mut path,
        "delete_feature",
        json!({ "part": "plate", "id": "plate" }),
    );
    assert!(bare.ok, "{bare:?}");
    assert!(bare.measure.is_empty(), "{:?}", bare.measure);
    assert_eq!(bare.warnings[0].code, "MEASURE_MISSING");
    assert_eq!(graph(&path, "plate")["bodies"], json!(["main"]));

    // A boolean goes, and the cutter it used is a body again.
    let mut path = plate_with_cutter();
    let boolean = json!({ "part": "plate", "id": "slot", "intent": "Cut the slot",
                          "operation": "cut", "tool": "cutter" });
    assert!(hand(&mut path, "add_boolean", boolean).ok);
    assert!(
        hand(
            &mut path,
            "delete_feature",
            json!({ "part": "plate", "id": "slot" })
        )
        .ok
    );
    assert_eq!(graph(&path, "plate")["bodies"], json!(["main", "cutter"]));

    // An alias a later feature refers to keeps the feature it names.
    assert!(
        hand(
            &mut path,
            "set_alias",
            json!({ "part": "plate", "alias": "cutter_top", "face": "cutter.end" }),
        )
        .ok
    );
    let mut mark = square("mark", "A mark on the cutter's top");
    mark["on"] = json!({ "face": "cutter_top" });
    mark["body"] = json!("cutter");
    let marked = hand(&mut path, "add_sketch", mark);
    assert!(marked.ok, "{marked:?}");
    let refused = hand(
        &mut path,
        "delete_feature",
        json!({ "part": "plate", "id": "cutter" }),
    );
    let err = refusal(&refused);
    assert_eq!(
        (err.code, err.feature.as_deref()),
        (ErrorCode::InvalidInput, Some("mark"))
    );
    assert!(err.message.contains("\"cutter_top\""), "{}", err.message);
    assert_eq!(
        graph(&path, "plate")["aliases"],
        json!({ "cutter_top": "cutter.end" })
    );

    // An alias to a pattern copy's name goes with the pattern.
    let mut path = sketched_plate();
    assert!(
        hand(
            &mut path,
            "add_extrude",
            extrude("boss", "outline", json!(2), "add")
        )
        .ok
    );
    let pattern = json!({
        "part": "plate", "id": "bosses", "intent": "Two bosses in a row",
        "features": ["boss"],
        "linear": { "direction": { "axis": "X" }, "count": 2, "spacing_mm": 12 }
    });
    assert!(hand(&mut path, "add_pattern", pattern).ok);
    assert!(
        hand(
            &mut path,
            "set_alias",
            json!({ "part": "plate", "alias": "copy_top", "face": "bosses[1]/boss.end" }),
        )
        .ok
    );
    let unpatterned = hand(
        &mut path,
        "delete_feature",
        json!({ "part": "plate", "id": "bosses" }),
    );
    assert!(unpatterned.ok, "{unpatterned:?}");
    assert_eq!(
        unpatterned.warnings[0].reference.as_deref(),
        Some("bosses[1]/boss.end")
    );
    assert_eq!(graph(&path, "plate").get("aliases"), None);
}

#[test]
fn set_feature_edits_a_sweep_and_a_boolean_by_their_add_tools() {
    let mut path = plate_with_cutter();
    let boolean = json!({ "part": "plate", "id": "slot", "intent": "Cut the slot",
                          "operation": "cut", "tool": "cutter" });
    assert!(hand(&mut path, "add_boolean", boolean).ok);
    let edited = hand(
        &mut path,
        "set_feature",
        json!({ "part": "plate", "id": "slot", "set": { "operation": "intersect" } }),
    );
    assert!(edited.ok, "{edited:?}");
    assert_eq!(
        features(&path, "plate").last().unwrap()["operation"],
        json!("intersect")
    );
    // add_boolean's rules hold: no new body, and not its own tool.
    for set in [json!({ "operation": "new" }), json!({ "tool": "main" })] {
        let refused = hand(
            &mut path,
            "set_feature",
            json!({ "part": "plate", "id": "slot", "set": set }),
        );
        assert_eq!(refusal(&refused).code, ErrorCode::InvalidInput, "{set}");
    }

    let mut path = sketched_plate();
    let ring = json!({ "part": "plate", "id": "ring", "intent": "The guide's section",
        "on": { "plane": "XZ" },
        "entities": [{ "id": "g_ring", "circle": { "centre_mm": [0, 2], "d_mm": 1 } }] });
    assert!(hand(&mut path, "add_sketch", ring).ok);
    let route = json!({ "part": "plate", "id": "route", "intent": "The guide's route",
        "on": { "plane": "XY" },
        "entities": [{ "id": "r_1", "line": { "from_mm": [0, 0], "to_mm": [0, 8] } }] });
    assert!(hand(&mut path, "add_sketch", route).ok);
    let sweep = json!({ "part": "plate", "id": "guide", "intent": "A guide along the route",
                        "profile": "ring", "path": "route", "operation": "add" });
    assert!(hand(&mut path, "add_sweep", sweep).ok);
    let edited = hand(
        &mut path,
        "set_feature",
        json!({ "part": "plate", "id": "guide", "set": { "operation": "cut" } }),
    );
    assert!(edited.ok, "{edited:?}");
    assert_eq!(
        features(&path, "plate").last().unwrap()["operation"],
        json!("cut")
    );
    let refused = hand(
        &mut path,
        "set_feature",
        json!({ "part": "plate", "id": "guide", "set": { "path": "ring" } }),
    );
    assert_eq!(refusal(&refused).code, ErrorCode::InvalidInput);
}

/// A hand edit with the user's click on its confirmation dialog (F-209).
fn hand_confirmed(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let based_on = path.transactions().revision();
    let click = path.user_clicked(&Context::user(), tool, &input).unwrap();
    path.hand(
        Request {
            tool,
            input: &input,
            confirmation: Some(&click),
            at: AT,
        },
        tool,
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    )
}

#[test]
fn delete_part_waits_for_the_users_click_and_takes_the_part() {
    let mut path = plate_with_cutter();
    assert!(hand(&mut path, "create_part", json!({ "part": "lid" })).ok);
    let input = json!({ "part": "plate", "intent": "The lid takes its place" });

    // Without the click nothing goes (F-209).
    let unasked = hand(&mut path, "delete_part", input.clone());
    let err = refusal(&unasked);
    assert_eq!(err.code, ErrorCode::Denied);
    assert!(err.message.contains("confirmation"), "{}", err.message);
    assert!(path.transactions().state().part("plate").is_some());

    // A click on another input unlocks nothing.
    let other = path
        .user_clicked(&Context::user(), "delete_part", &json!({ "part": "lid" }))
        .unwrap();
    let based_on = path.transactions().revision();
    let wrong = path.hand(
        request_with("delete_part", &input, &other),
        "delete_part",
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    );
    assert_eq!(refusal(&wrong).code, ErrorCode::Denied);

    let deleted = hand_confirmed(&mut path, "delete_part", input);
    assert!(deleted.ok, "{deleted:?}");
    assert_eq!(
        Value::Object(deleted.measure.clone()),
        json!({ "part": "plate",
                "features_removed": ["outline", "plate", "slot_s", "cutter"] })
    );
    assert_eq!(deleted.affected, ["plate"]);
    assert!(Registry::new().conforms("delete_part", &deleted).is_ok());
    let state = path.transactions().state();
    assert_eq!(state.part_ids().collect::<Vec<_>>(), ["lid"]);
    // Why its features existed stays; why it went is a record of its own.
    assert!(state.intent("feature.plate.outline").is_some());
    let why = state.intent("delete.plate.1").unwrap();
    assert_eq!(why.text, "The lid takes its place");
    assert_eq!(
        (why.part.as_deref(), why.feature.as_deref()),
        (Some("plate"), None)
    );
    assert_eq!(why.author, Author::User);

    // One undo step brings it back whole.
    path.undo(
        Actor::User,
        path.transactions().revision(),
        AT,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    )
    .unwrap();
    assert_eq!(features(&path, "plate").len(), 4);

    // A part that is not there, and a second deletion's record.
    let missing = hand_confirmed(&mut path, "delete_part", json!({ "part": "hood" }));
    assert_eq!(refusal(&missing).field.as_deref(), Some("part"));
    let again = hand_confirmed(
        &mut path,
        "delete_part",
        json!({ "part": "plate", "intent": "Gone for good" }),
    );
    assert!(again.ok, "{again:?}");
    // The undo took the first record back with the part, so the second
    // deletion's reason is the first record again.
    let state = path.transactions().state();
    assert_eq!(
        state.intent("delete.plate.1").unwrap().text,
        "Gone for good"
    );
    assert!(state.intent("delete.plate.2").is_none());
}

#[test]
fn delete_part_from_an_ai_turn_needs_the_users_click_too() {
    let mut path = plate_with_cutter();
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Act);
    let based_on = path.transactions().revision();
    path.begin(&agent, based_on, AT, &mut log).unwrap();
    let input = json!({ "part": "plate" });
    // The turn waits for the click before it calls (ACW-40).
    assert!(path.confirm_needed(&agent, "delete_part", &input).is_some());
    let unasked = path.call(&agent, request("delete_part", &input), &mut log);
    assert_eq!(refusal(&unasked).code, ErrorCode::Denied);
    let click = path.user_clicked(&agent, "delete_part", &input).unwrap();
    let deleted = path.call(
        &agent,
        request_with("delete_part", &input, &click),
        &mut log,
    );
    assert!(deleted.ok, "{deleted:?}");
    // Staged, not committed, until the user accepts (F-205).
    assert!(path.transactions().view().part("plate").is_none());
    assert!(path.transactions().state().part("plate").is_some());
    // A model never reaches it outside the act phase.
    path.reject(&Context::user(), AT, &mut log).unwrap();
    let planning = Context::agent(Phase::Plan);
    path.begin(&planning, based_on, AT, &mut log).unwrap();
    let early = path.call(&planning, request("delete_part", &input), &mut log);
    assert_eq!(refusal(&early).code, ErrorCode::Denied);
}

fn request_with<'a>(
    tool: &'a str,
    input: &'a Value,
    click: &'a acw_tools::Confirmation,
) -> Request<'a> {
    Request {
        tool,
        input,
        confirmation: Some(click),
        at: AT,
    }
}

//! `set_feature`: hand edits and the agent's edits of a feature's inputs,
//! suppress and move, through the registry, the rebuild gate, the action
//! log and undo (F-107, F-902).

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_tools::{
    Actor, CommandPath, Context, CoreExecutor, Envelope, ErrorCode, Event, Geometry, MemoryLog,
    Phase, Registry, ReplayPolicy, Request, Sinks, ToolError, Unchecked,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-18T10:00:00Z";

/// A stand-in for the worker. An extrude's area is 100 mm² for the plate's
/// body, 10 mm² for the lid and 5 mm² for anything else; it makes, adds to
/// or cuts its body. A boolean uses up its tool body, as the worker does.
/// Each body's box is 10 x 10 mm and as high as what was added to it. An
/// extrude over 10 mm fails, as a fillet too large for its edge would. It
/// keeps the requests it is asked to rebuild.
#[derive(Clone, Default)]
struct Kernel {
    requests: Arc<Mutex<Vec<Value>>>,
}

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.requests.lock().unwrap().push(request.clone());
        // Each body's volume and height.
        let mut bodies: BTreeMap<String, (f64, f64)> = BTreeMap::new();
        let mut made = Vec::new();
        for feature in request["features"].as_array().unwrap() {
            let id = feature["id"].as_str().unwrap();
            let body = feature["body"].as_str().unwrap_or("main").to_string();
            let mut names = Vec::new();
            match feature["type"].as_str().unwrap() {
                "extrude" => {
                    let d = feature["distance_mm"].as_f64().unwrap();
                    if d > 10.0 {
                        return Err(
                            ToolError::new(ErrorCode::KernelFailed, "the extrude failed")
                                .at_feature(id),
                        );
                    }
                    let area = match id {
                        "body" => 100.0,
                        "lid" => 10.0,
                        _ => 5.0,
                    };
                    let (volume, height) = bodies.entry(body).or_default();
                    match feature["operation"].as_str().unwrap() {
                        "cut" => *volume -= area * d,
                        _ => {
                            *volume += area * d;
                            *height += d;
                        }
                    }
                    names.push(format!("{id}.end"));
                }
                "boolean" => {
                    let tool = bodies.remove(feature["tool"].as_str().unwrap()).unwrap();
                    let (volume, _) = bodies.get_mut(&body).unwrap();
                    match feature["operation"].as_str().unwrap() {
                        "cut" => *volume -= tool.0,
                        _ => *volume += tool.0,
                    }
                }
                _ => {}
            }
            made.push(json!({ "id": id, "faces_made": names }));
        }
        let bodies: serde_json::Map<String, Value> = bodies
            .into_iter()
            .map(|(name, (volume, height))| {
                let size = json!([10.0, 10.0, height]);
                (
                    name,
                    json!({ "volume_mm3": volume, "bbox_mm": {
                        "min": [0.0, 0.0, 0.0], "max": size, "size": size } }),
                )
            })
            .collect();
        Ok(json!({
            "part": request["part"],
            "bodies": bodies,
            "features": made,
            "references": []
        }))
    }
}

/// `change` with a record for each intent id in `ids`: every feature keeps
/// the record of why it exists (F-207; Appendix B, section 6, rule 6).
fn with_records(mut change: ChangeSet, ids: &[&str]) -> ChangeSet {
    for id in ids {
        change = change.add_intent(
            id,
            Intent {
                part: Some("plate".into()),
                feature: None,
                text: format!("Why {id}"),
                author: Author::User,
                at: "2026-12-19T00:00:00Z".into(),
            },
        );
    }
    change
}

/// A plate of thickness `t`, and a lid on its top face.
fn plate() -> Value {
    json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"], "aliases": {},
        "features": [
            { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "20 mm" } }] },
            { "type": "extrude", "id": "body", "intent": "i-1", "profile": "outline",
              "distance": "t", "operation": "new" },
            { "type": "sketch", "id": "lid_s", "intent": "i-2", "on": { "face": "body.end" },
              "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "5 mm" } }] },
            { "type": "extrude", "id": "lid", "intent": "i-2", "profile": "lid_s",
              "distance": "2 mm", "operation": "add" },
        ]
    })
}

/// The plate, with parameter `t` at 4 mm, at revision 1.
fn project(geometry: Box<dyn Geometry + Send>) -> CommandPath {
    with(plate(), geometry)
}

/// A project whose one part is `graph`, at revision 1.
fn with(graph: Value, geometry: Box<dyn Geometry + Send>) -> CommandPath {
    let mut state = ProjectState::new();
    state
        .apply(&with_records(
            ChangeSet::default()
                .set_parameter("t", "4 mm")
                .set_part("plate", graph),
            &["i-1", "i-2", "i-3"],
        ))
        .unwrap();
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        geometry,
        Transactions::new(state, 1),
    )
}

fn hand(path: &mut CommandPath, input: Value, log: &mut MemoryLog) -> Envelope {
    let based_on = path.transactions().revision();
    path.hand(
        Request {
            tool: "set_feature",
            input: &input,
            confirmation: None,
            at: AT,
        },
        "edit",
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log,
        },
    )
}

fn feature(path: &CommandPath, id: &str) -> Value {
    path.transactions().state().part("plate").unwrap()["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == id)
        .cloned()
        .unwrap()
}

fn order(path: &CommandPath) -> Vec<String> {
    path.transactions().state().part("plate").unwrap()["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap().to_string())
        .collect()
}

fn error(envelope: &Envelope) -> &ToolError {
    envelope.error.as_ref().expect("the call failed")
}

#[test]
fn a_hand_edit_changes_one_input_and_is_measured_by_the_rebuild() {
    let mut path = project(Box::new(Kernel::default()));
    let mut log = MemoryLog::default();
    let edited = hand(
        &mut path,
        json!({ "part": "plate", "id": "lid", "set": { "distance_mm": 3.5 } }),
        &mut log,
    );
    assert!(edited.ok, "{:?}", edited.error);
    assert_eq!(path.transactions().revision(), 2);
    // Only the field set names changed; the graph keeps its own form.
    assert_eq!(
        feature(&path, "lid"),
        json!({ "type": "extrude", "id": "lid", "intent": "i-2", "profile": "lid_s",
                "distance": "3.5 mm", "operation": "add" })
    );
    // The measurements come from the rebuild (Appendix A, 2.2). The edit
    // kept the lid's names, so it made none, as the catalogue's example
    // shows.
    assert_eq!(
        Value::Object(edited.measure.clone()),
        json!({ "volume_mm3": 435.0, "volume_change_mm3": 15.0,
                "bbox_mm": { "min": [0.0, 0.0, 0.0], "max": [10.0, 10.0, 7.5],
                             "size": [10.0, 10.0, 7.5] },
                "faces_made": [] })
    );
    assert_eq!(edited.affected, ["plate"]);
    assert!(edited.warnings.is_empty(), "{:?}", edited.warnings);
    // The edit is in the action log, under the tool that made it (F-213).
    assert!(matches!(
        &log.events[..],
        [Event::Edit { tool, revision: Some(2), .. }] if tool == "set_feature@1"
    ));
    // And one undo step takes it back (F-105).
    path.undo(
        Actor::User,
        2,
        AT,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut log,
        },
    )
    .unwrap();
    assert_eq!(feature(&path, "lid")["distance"], "2 mm");
}

#[test]
fn an_input_can_be_an_expression() {
    let mut path = project(Box::new(Kernel::default()));
    let edited = hand(
        &mut path,
        json!({ "part": "plate", "id": "lid", "set": { "distance_mm": { "expr": "t / 2" } } }),
        &mut MemoryLog::default(),
    );
    assert!(edited.ok, "{:?}", edited.error);
    assert_eq!(feature(&path, "lid")["distance"], "t / 2");
    assert_eq!(edited.measure["volume_mm3"], json!(420.0));
}

#[test]
fn the_add_tool_s_rules_hold_for_an_edit() {
    let mut path = project(Box::new(Kernel::default()));
    let mut log = MemoryLog::default();
    let refused = hand(
        &mut path,
        json!({ "part": "plate", "id": "lid", "set": { "distance_mm": -1 } }),
        &mut log,
    );
    let err = error(&refused);
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.field.as_deref(), Some("set.distance_mm"));
    assert_eq!(err.tool.as_deref(), Some("set_feature@1"));
    assert!(err.message.contains("above 0"), "{}", err.message);
    // A field the add tool does not take.
    let refused = hand(
        &mut path,
        json!({ "part": "plate", "id": "lid", "set": { "height_mm": 3 } }),
        &mut log,
    );
    let err = error(&refused);
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.field.as_deref(), Some("set.height_mm"));
    // The feature's type, part, id and intent are not inputs to change.
    for (key, field) in [
        ("part", "set.part"),
        ("id", "set.id"),
        ("intent", "set.intent"),
    ] {
        let mut set = serde_json::Map::new();
        set.insert(key.into(), json!("lid_two"));
        let refused = hand(
            &mut path,
            json!({ "part": "plate", "id": "lid", "set": set }),
            &mut log,
        );
        assert_eq!(error(&refused).field.as_deref(), Some(field), "{key}");
    }
    let refused = hand(
        &mut path,
        json!({ "part": "plate", "id": "lid", "set": { "type": "revolve" } }),
        &mut log,
    );
    assert_eq!(error(&refused).field.as_deref(), Some("set.type"));
    // Nothing changed.
    assert_eq!(path.transactions().revision(), 1);
}

#[test]
fn an_edit_that_breaks_the_part_is_refused_at_its_feature() {
    let mut path = project(Box::new(Kernel::default()));
    let refused = hand(
        &mut path,
        json!({ "part": "plate", "id": "lid", "set": { "distance_mm": 12 } }),
        &mut MemoryLog::default(),
    );
    let err = error(&refused);
    assert_eq!(err.code, ErrorCode::KernelFailed);
    assert_eq!(
        (err.part.as_deref(), err.feature.as_deref()),
        (Some("plate"), Some("lid"))
    );
    assert_eq!(feature(&path, "lid")["distance"], "2 mm");
}

#[test]
fn a_null_leaves_a_field_out() {
    let mut path = project(Box::new(Kernel::default()));
    let mut log = MemoryLog::default();
    assert!(
        hand(
            &mut path,
            json!({ "part": "plate", "id": "lid", "set": { "direction": "symmetric" } }),
            &mut log,
        )
        .ok
    );
    assert_eq!(feature(&path, "lid")["direction"], "symmetric");
    let edited = hand(
        &mut path,
        json!({ "part": "plate", "id": "lid", "set": { "direction": null } }),
        &mut log,
    );
    assert!(edited.ok, "{:?}", edited.error);
    assert!(feature(&path, "lid").get("direction").is_none());
    // A field the add tool needs cannot be left out.
    let refused = hand(
        &mut path,
        json!({ "part": "plate", "id": "lid", "set": { "distance_mm": null } }),
        &mut log,
    );
    assert_eq!(error(&refused).field.as_deref(), Some("set.distance_mm"));
    // Null means "leave out" only directly under set; deeper it is refused
    // as in every input.
    let refused = hand(
        &mut path,
        json!({ "part": "plate", "id": "lid_s", "set": {
            "entities": [{ "id": "c", "circle": { "centre_mm": null, "d_mm": 5 } }]
        } }),
        &mut log,
    );
    let err = error(&refused);
    assert_eq!(
        err.field.as_deref(),
        Some("set.entities[0].circle.centre_mm")
    );
    assert!(err.message.contains("null"), "{}", err.message);
}

#[test]
fn a_sketch_edit_keeps_what_the_add_tool_cannot_write() {
    let mut graph = plate();
    graph["features"][0]["constraints"] = json!([{ "fixed": "c" }]);
    let mut path = with(graph, Box::new(Kernel::default()));
    let edited = hand(
        &mut path,
        json!({ "part": "plate", "id": "outline", "set": {
            "entities": [{ "id": "c", "circle": { "centre_mm": [0, 0], "d_mm": { "expr": "t * 6" } } }]
        } }),
        &mut MemoryLog::default(),
    );
    assert!(edited.ok, "{:?}", edited.error);
    let outline = feature(&path, "outline");
    assert_eq!(
        outline["entities"],
        json!([{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "t * 6" } }])
    );
    assert_eq!(outline["constraints"], json!([{ "fixed": "c" }]));
    assert_eq!(outline["on"], json!({ "plane": "XY" }));
}

/// F-101: a sketch on a base plane is tilted and laid flat again by hand.
#[test]
fn a_sketch_s_plane_takes_a_tilt() {
    let mut path = project(Box::new(Kernel::default()));
    let mut on = |on: Value| {
        let set = json!({ "part": "plate", "id": "outline", "set": { "on": on } });
        let envelope = hand(&mut path, set, &mut MemoryLog::default());
        (envelope, feature(&path, "outline")["on"].clone())
    };
    let tilt = json!({ "about": "X", "angle_deg": { "expr": "t / 1 mm * 5 deg" }, "hinge_mm": 10 });
    let (edited, tilted) = on(json!({ "plane": "XY", "offset_mm": 3, "tilt": tilt }));
    assert!(edited.ok, "{:?}", edited.error);
    assert_eq!(
        tilted,
        json!({ "plane": "XY", "offset": "3 mm",
                "tilt": { "about": "X", "angle": "t / 1 mm * 5 deg", "hinge": "10 mm" } })
    );
    for (refused, field) in [
        // It turns about a line that lies in it.
        (
            json!({ "plane": "XY", "tilt": { "about": "Z", "angle_deg": 5 } }),
            "on.tilt.about",
        ),
        (
            json!({ "plane": "XY", "tilt": { "about": "X" } }),
            "set.on.tilt.angle_deg",
        ),
        (
            json!({ "plane": "XY", "tilt": { "about": "X", "angle_deg": 5, "by": 1 } }),
            "set.on.tilt.by",
        ),
        // A face stands as it does.
        (
            json!({ "face": "body.end", "tilt": { "about": "X", "angle_deg": 5 } }),
            "set.on",
        ),
    ] {
        let (refused, kept) = on(refused);
        assert_eq!(error(&refused).field.as_deref(), Some(field));
        assert_eq!(kept, tilted);
    }
    let (edited, flat) = on(json!({ "plane": "XY" }));
    assert!(edited.ok, "{:?}", edited.error);
    assert_eq!(flat, json!({ "plane": "XY" }));
}

#[test]
fn suppressing_a_feature_leaves_it_out_of_the_rebuild() {
    let kernel = Kernel::default();
    let mut path = project(Box::new(kernel.clone()));
    let mut log = MemoryLog::default();
    let edited = hand(
        &mut path,
        json!({ "part": "plate", "id": "lid", "suppressed": true }),
        &mut log,
    );
    assert!(edited.ok, "{:?}", edited.error);
    assert_eq!(feature(&path, "lid")["suppressed"], true);
    let last = kernel.requests.lock().unwrap().last().cloned().unwrap();
    let ids: Vec<&str> = last["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["outline", "body", "lid_s"]);
    // A suppressed feature makes nothing, and its body loses its volume.
    assert_eq!(edited.measure["faces_made"], json!([]));
    assert_eq!(edited.measure["volume_change_mm3"], json!(-20.0));
    // Back on: the key goes, as Appendix B writes a feature that is on,
    // and the lid's names are new again.
    let edited = hand(
        &mut path,
        json!({ "part": "plate", "id": "lid", "suppressed": false }),
        &mut log,
    );
    assert!(edited.ok, "{:?}", edited.error);
    assert!(feature(&path, "lid").get("suppressed").is_none());
    assert_eq!(edited.measure["faces_made"], json!(["lid.end"]));
    assert_eq!(edited.measure["volume_change_mm3"], json!(20.0));
    // A feature that later ones build on cannot be suppressed: their
    // reference has nothing left to name (F-106).
    let refused = hand(
        &mut path,
        json!({ "part": "plate", "id": "body", "suppressed": true }),
        &mut log,
    );
    let err = error(&refused);
    assert_eq!(err.code, ErrorCode::RefNotFound);
    assert_eq!(err.feature.as_deref(), Some("lid_s"));
}

#[test]
fn a_feature_moves_but_never_before_what_it_uses() {
    let mut path = project(Box::new(Kernel::default()));
    let mut log = MemoryLog::default();
    // The lid's sketch uses the body's top: it cannot come first.
    let refused = hand(
        &mut path,
        json!({ "part": "plate", "id": "lid_s", "move_after": "start" }),
        &mut log,
    );
    let err = error(&refused);
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.feature.as_deref(), Some("lid_s"));
    assert!(err.message.contains("comes later"), "{}", err.message);
    assert_eq!(order(&path), ["outline", "body", "lid_s", "lid"]);
    // A move that keeps every reference pointing back goes through.
    let mut graph = plate();
    graph["features"].as_array_mut().unwrap().push(
        json!({ "type": "sketch", "id": "spare", "intent": "i-3",
                      "on": { "plane": "XZ" },
                      "entities": [{ "id": "p", "point": { "at": ["1 mm", "1 mm"] } }] }),
    );
    let mut path = with(graph, Box::new(Kernel::default()));
    assert!(
        hand(
            &mut path,
            json!({ "part": "plate", "id": "spare", "move_after": "start" }),
            &mut log,
        )
        .ok
    );
    assert_eq!(order(&path), ["spare", "outline", "body", "lid_s", "lid"]);
    assert!(
        hand(
            &mut path,
            json!({ "part": "plate", "id": "spare", "move_after": "body" }),
            &mut log,
        )
        .ok
    );
    assert_eq!(order(&path), ["outline", "body", "spare", "lid_s", "lid"]);
    let refused = hand(
        &mut path,
        json!({ "part": "plate", "id": "spare", "move_after": "nowhere" }),
        &mut log,
    );
    assert_eq!(error(&refused).field.as_deref(), Some("move_after"));
}

#[test]
fn the_reason_for_an_edit_is_kept_beside_the_feature_s_own() {
    let mut path = project(Box::new(Kernel::default()));
    let mut log = MemoryLog::default();
    for n in 1..=2 {
        let edited = hand(
            &mut path,
            json!({ "part": "plate", "id": "lid", "set": { "distance_mm": n + 2 },
                    "intent": "The lid flexed in the first print" }),
            &mut log,
        );
        assert!(edited.ok, "{:?}", edited.error);
    }
    let state = path.transactions().state();
    for n in 1..=2 {
        let record = state.intent(&format!("edit.plate.lid.{n}")).unwrap();
        assert_eq!(record.text, "The lid flexed in the first print");
        assert_eq!(record.author, Author::User);
        assert_eq!(
            (record.part.as_deref(), record.feature.as_deref()),
            (Some("plate"), Some("lid"))
        );
        // The command path stamps the time of the call.
        assert_eq!(record.at, AT);
    }
    // The feature still points at the record of why it exists.
    assert_eq!(feature(&path, "lid")["intent"], "i-2");
}

#[test]
fn a_loft_is_edited_through_its_add_tool() {
    // Every feature type has an add tool, so `set` reads a loft with
    // add_loft@1's rules (Appendix A, 2.1, "Edits keep the rules").
    let mut graph = plate();
    graph["features"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "type": "loft", "id": "blend", "intent": "i-3",
                      "profiles": ["outline", "lid_s"], "operation": "add" }));
    let mut path = with(graph, Box::new(Kernel::default()));
    let mut log = MemoryLog::default();
    let edited = hand(
        &mut path,
        json!({ "part": "plate", "id": "blend", "set": { "ruled": true } }),
        &mut log,
    );
    assert!(edited.ok, "{:?}", edited.error);
    assert_eq!(feature(&path, "blend")["ruled"], json!(true));
    // A loft runs through two sketches at least.
    let refused = hand(
        &mut path,
        json!({ "part": "plate", "id": "blend", "set": { "profiles": ["outline"] } }),
        &mut log,
    );
    assert_eq!(error(&refused).code, ErrorCode::InvalidInput);
    assert!(
        hand(
            &mut path,
            json!({ "part": "plate", "id": "blend", "suppressed": true }),
            &mut log,
        )
        .ok
    );
}

#[test]
fn a_fit_critical_hole_takes_no_raw_diameter() {
    let mut graph = plate();
    graph["features"].as_array_mut().unwrap().push(json!({
        "type": "hole", "id": "h", "intent": "i-3", "kind": "plain",
        "on": { "face": "lid.end" }, "at": [{ "id": "a", "at": ["0 mm", "0 mm"] }],
        "diameter": "2 mm", "depth": "1 mm"
    }));
    let mut path = with(graph, Box::new(Kernel::default()));
    // A plain hole may change its diameter...
    let mut log = MemoryLog::default();
    let edited = hand(
        &mut path,
        json!({ "part": "plate", "id": "h", "set": { "diameter_mm": 2.5 } }),
        &mut log,
    );
    assert!(edited.ok, "{:?}", edited.error);
    assert_eq!(feature(&path, "h")["diameter"], "2.5 mm");
    // ...but a heat insert takes its numbers from the fit table, so the
    // hole's own diameter stops the edit (spec section 4.5, AD-04).
    let refused = hand(
        &mut path,
        json!({ "part": "plate", "id": "h", "set": { "kind": "heat_insert", "size": "M3" } }),
        &mut log,
    );
    let err = error(&refused);
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.field.as_deref(), Some("diameter_mm"));
    assert!(
        err.message.contains("set leaves as it is"),
        "{}",
        err.message
    );
    // Leaving the diameter and depth out makes it one. This build drills
    // plain holes only, so the rebuild refuses it until the fit table comes
    // (F-503); the edit itself is checked at the executor.
    let input = json!({ "part": "plate", "id": "h", "set": {
        "kind": "heat_insert", "size": "M3", "diameter_mm": null, "depth_mm": null
    } });
    let refused = hand(&mut path, input.clone(), &mut log);
    let err = error(&refused);
    assert_eq!(
        (err.code, err.feature.as_deref(), err.field.as_deref()),
        (ErrorCode::InvalidInput, Some("h"), Some("kind"))
    );
    let mut graph = path.transactions().state().part("plate").unwrap().clone();
    let read = acw_tools::edit::set_feature(
        &serde_json::from_value(input).unwrap(),
        &Context::user(),
        path.transactions().state(),
        &[],
    )
    .unwrap();
    let change: ChangeSet = serde_json::from_value(read.change.unwrap()).unwrap();
    let mut after = path.transactions().state().clone();
    after.apply(&change).unwrap();
    graph["features"][4] = json!({ "type": "hole", "id": "h", "intent": "i-3",
        "kind": "heat_insert", "size": "M3", "on": { "face": "lid.end" },
        "at": [{ "id": "a", "at": ["0 mm", "0 mm"] }] });
    assert_eq!(after.part("plate").unwrap(), &graph);
}

#[test]
fn an_agent_s_edit_is_staged_measured_and_written_as_the_ai_s() {
    let mut path = project(Box::new(Kernel::default()));
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Act);
    path.begin(&agent, 1, AT, &mut log).unwrap();
    let staged = path.call(
        &agent,
        Request {
            tool: "set_feature",
            input: &json!({ "part": "plate", "id": "lid", "set": { "distance_mm": 3 },
                            "intent": "Taller lid for the battery" }),
            confirmation: None,
            at: AT,
        },
        &mut log,
    );
    assert!(staged.ok, "{:?}", staged.error);
    assert_eq!(staged.measure["volume_mm3"], json!(430.0));
    let view = path.transactions().view();
    assert_eq!(view.intent("edit.plate.lid.1").unwrap().author, Author::Ai);
    // Nothing is committed until the user accepts.
    assert_eq!(feature(&path, "lid")["distance"], "2 mm");
}

#[test]
fn without_measurements_the_edit_says_so() {
    let mut path = project(Box::new(Unchecked));
    let edited = hand(
        &mut path,
        json!({ "part": "plate", "id": "lid", "set": { "distance_mm": 3 } }),
        &mut MemoryLog::default(),
    );
    assert!(edited.ok);
    assert!(edited.measure.is_empty());
    let codes: Vec<&str> = edited.warnings.iter().map(|w| w.code.as_str()).collect();
    assert_eq!(codes, ["MEASURE_MISSING"]);
    assert_eq!(edited.warnings[0].feature.as_deref(), Some("lid"));
}

#[test]
fn a_log_of_edits_replays_to_the_same_model() {
    let mut path = project(Box::new(Kernel::default()));
    let mut log = MemoryLog::default();
    assert!(
        hand(
            &mut path,
            json!({ "part": "plate", "id": "lid", "set": { "distance_mm": 3 },
                    "intent": "Taller lid" }),
            &mut log,
        )
        .ok
    );
    assert!(
        hand(
            &mut path,
            json!({ "part": "plate", "id": "lid", "suppressed": true }),
            &mut log,
        )
        .ok
    );
    let mut again = project(Box::new(Kernel::default()));
    again
        .replay(
            &log.events,
            ReplayPolicy::default(),
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        )
        .unwrap();
    assert_eq!(again.transactions().state(), path.transactions().state());
}

#[test]
fn a_helper_body_used_up_counts_in_the_body_it_went_into() {
    let mut graph = plate();
    graph["bodies"] = json!(["main", "cutter"]);
    let features = graph["features"].as_array_mut().unwrap();
    features.push(json!({ "type": "sketch", "id": "cut_s", "intent": "i-3",
        "on": { "plane": "XY" },
        "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "2 mm" } }] }));
    features.push(json!({ "type": "extrude", "id": "cutter", "intent": "i-3",
        "profile": "cut_s", "distance": "1 mm", "operation": "new", "body": "cutter" }));
    features.push(json!({ "type": "boolean", "id": "carve", "intent": "i-3",
        "operation": "cut", "tool": "cutter" }));
    let mut path = with(graph, Box::new(Kernel::default()));
    // The cutter's body is gone after the boolean; the part is measured
    // over the bodies it holds (Appendix A, 2.2).
    let edited = hand(
        &mut path,
        json!({ "part": "plate", "id": "cutter", "set": { "distance_mm": 2 } }),
        &mut MemoryLog::default(),
    );
    assert!(edited.ok, "{:?}", edited.error);
    assert!(edited.warnings.is_empty(), "{:?}", edited.warnings);
    // 400 + 20 - 5 x 2
    assert_eq!(edited.measure["volume_mm3"], json!(410.0));
    assert_eq!(edited.measure["volume_change_mm3"], json!(-5.0));
    assert_eq!(edited.measure["bbox_mm"]["size"], json!([10.0, 10.0, 6.0]));
}

#[test]
fn a_part_with_no_body_left_has_no_measurements() {
    let mut graph = plate();
    graph["features"].as_array_mut().unwrap().truncate(2);
    let mut path = with(graph, Box::new(Kernel::default()));
    let edited = hand(
        &mut path,
        json!({ "part": "plate", "id": "body", "suppressed": true }),
        &mut MemoryLog::default(),
    );
    assert!(edited.ok, "{:?}", edited.error);
    assert!(edited.measure.is_empty());
    let warning = &edited.warnings[0];
    assert_eq!(warning.code, "MEASURE_MISSING");
    assert_eq!(
        warning.message.as_deref(),
        Some("part \"plate\" has no body after this change")
    );
}

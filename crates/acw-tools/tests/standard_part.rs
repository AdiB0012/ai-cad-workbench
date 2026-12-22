//! `add_standard_part@1` on the command path (F-401): the dimensions come
//! from the rules engine's tables, the feature is stored as Appendix B
//! says, and the parts stay references beside the part's bodies.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, ProjectState, Transactions};
use acw_tools::{
    CommandPath, Context, CoreExecutor, Envelope, ErrorCode, Geometry, MemoryLog, Phase, Registry,
    Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-22T10:00:00Z";

/// A stand-in for the worker. An extrude makes a body of 1000 mm³ with an
/// `end`; a standard part makes `<id>[<point>].top` for each of its points,
/// and is in no body. `query` lists the faces of a plate and of a bearing.
struct Kernel;

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let mut bodies = json!({});
        let mut standard = json!({});
        let mut made = Vec::new();
        for feature in request["features"].as_array().unwrap() {
            let id = feature["id"].as_str().unwrap();
            let names = match feature["type"].as_str().unwrap() {
                "extrude" => {
                    bodies["main"] = json!({ "volume_mm3": 1000.0, "bbox_mm": {
                        "min": [0.0, 0.0, 0.0], "max": [10.0, 10.0, 10.0],
                        "size": [10.0, 10.0, 10.0] } });
                    vec![format!("{id}.end")]
                }
                "standard_part" => {
                    standard[id] = json!({ "volume_mm3": 9.0 });
                    feature["points"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|p| format!("{id}[{}].top", p["id"].as_str().unwrap()))
                        .collect()
                }
                _ => vec![],
            };
            made.push(json!({ "id": id, "faces_made": names }));
        }
        Ok(
            json!({ "part": request["part"], "bodies": bodies, "standard_parts": standard,
                   "features": made, "references": [] }),
        )
    }

    fn query(&mut self, _request: &Value) -> Result<Value, ToolError> {
        let up = [0.0, 0.0, 1.0];
        Ok(json!({ "faces": [
            { "name": "plate.end", "kind": "plane", "area_mm2": 100.0, "facing": up },
            { "name": "wheel[a].top", "kind": "plane", "area_mm2": 300.0, "facing": up,
              "standard_part": true },
        ] }))
    }
}

/// A part with a plate, and an empty one.
fn project() -> CommandPath {
    let mut state = ProjectState::new();
    let line =
        |id: &str, a: [&str; 2], b: [&str; 2]| json!({ "id": id, "line": { "from": a, "to": b } });
    let plate = json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"], "features": [
            { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [
                line("a", ["0 mm", "0 mm"], ["10 mm", "0 mm"]),
                line("b", ["10 mm", "0 mm"], ["0 mm", "10 mm"]),
                line("c", ["0 mm", "10 mm"], ["0 mm", "0 mm"]),
              ] },
            { "type": "extrude", "id": "plate", "intent": "i-1", "profile": "outline",
              "distance": "t", "operation": "new" },
        ]
    });
    let empty = json!({ "schema_version": 1, "part": "axle", "bodies": [], "features": [] });
    let intent = serde_json::from_value(
        json!({ "part": "plate", "text": "The plate", "author": "user", "at": AT }),
    )
    .unwrap();
    state
        .apply(
            &ChangeSet::default()
                .set_parameter("t", "4 mm")
                .set_part("plate", plate)
                .set_part("axle", empty)
                .add_intent("i-1", intent),
        )
        .unwrap();
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Kernel),
        Transactions::new(state, 1),
    )
}

fn hand(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let based_on = path.transactions().revision();
    path.hand(
        Request {
            tool,
            input: &input,
            confirmation: None,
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

fn last_feature(path: &CommandPath, part: &str) -> Value {
    path.transactions().view().part(part).unwrap()["features"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone()
}

/// Two M3 screws on the plate, changed by `patch`.
fn screws(patch: Value) -> Value {
    let mut input = json!({
        "part": "plate", "id": "screws", "intent": "They hold the cover",
        "on": { "face": "plate.end" },
        "at": [{ "id": "a", "at_mm": [2, 3] }, { "id": "b", "at_mm": [6, { "expr": "t" }] }],
        "kind": "screw", "size": "m3", "length_mm": 8,
    });
    for (key, value) in patch.as_object().unwrap() {
        if value.is_null() {
            input.as_object_mut().unwrap().remove(key);
        } else {
            input[key] = value.clone();
        }
    }
    input
}

#[test]
fn a_standard_part_is_stored_by_size_and_measured_from_the_tables() {
    let mut path = project();
    let added = hand(
        &mut path,
        "add_standard_part",
        screws(json!({ "offset_mm": 0.5, "reverse": true })),
    );
    assert!(added.ok, "{added:?}");
    assert_eq!(added.warnings, vec![]);
    assert_eq!(
        Value::Object(added.measure),
        json!({
            "size": "M3", "standard": "ISO 4762",
            "nominal": { "d_mm": 3.0, "length_mm": 8.0, "head_d_mm": 5.5, "head_h_mm": 3.0,
                         "hex_mm": 2.5, "hex_depth_mm": 1.3 },
            "faces_made": ["screws[a].top", "screws[b].top"],
        })
    );
    // The graph holds the size, not the dimensions (Appendix B, section 1).
    assert_eq!(
        last_feature(&path, "plate"),
        json!({ "type": "standard_part", "id": "screws", "intent": "feature.plate.screws",
                "on": { "face": "plate.end" },
                "at": [{ "id": "a", "at": ["2 mm", "3 mm"] }, { "id": "b", "at": ["6 mm", "t"] }],
                "kind": "screw", "size": "m3", "length": "8 mm", "offset": "0.5 mm",
                "reverse": true })
    );
}

#[test]
fn a_part_of_standard_parts_only_needs_no_body() {
    let mut path = project();
    let bearing = json!({
        "part": "axle", "id": "wheel", "intent": "The front wheel's bearing",
        "on": { "plane": "XY" }, "at": [{ "id": "a", "at_mm": [0, 0] }],
        "kind": "bearing", "size": "608-2RS",
    });
    let added = hand(&mut path, "add_standard_part", bearing);
    assert!(added.ok, "{added:?}");
    assert_eq!(added.warnings, vec![]);
    assert_eq!(added.measure["size"], "608");
    // A bearing goes by its number alone.
    assert_eq!(added.measure.get("standard"), None);
    assert_eq!(added.measure["nominal"]["outer_d_mm"], 22.0);
    // Neither do its copies or its edits, which have no volume to give.
    let row = json!({
        "part": "axle", "id": "wheels", "intent": "The same bearing at the other end",
        "features": ["wheel"],
        "linear": { "direction": { "axis": "X" }, "count": 2, "spacing_mm": 40 },
    });
    let copied = hand(&mut path, "add_pattern", row);
    assert!(copied.ok, "{copied:?}");
    let moved = hand(
        &mut path,
        "set_feature",
        json!({ "part": "axle", "id": "wheel", "set": { "offset_mm": 5 } }),
    );
    assert!(moved.ok, "{moved:?}");
    let graph = path.transactions().view().part("axle").unwrap().clone();
    assert_eq!(graph["bodies"], json!([]));
    let mut results = vec![copied, moved];
    for id in ["wheels", "wheel"] {
        let input = json!({ "part": "axle", "id": id });
        results.push(hand(&mut path, "delete_feature", input));
    }
    for result in results {
        assert!(result.ok, "{result:?}");
        assert_eq!(result.warnings, vec![], "{result:?}");
        assert!(result.measure.contains_key("faces_made"), "{result:?}");
        assert!(!result.measure.contains_key("volume_mm3"), "{result:?}");
    }
}

#[test]
fn what_the_tables_lack_is_refused_with_what_there_is() {
    let mut path = project();
    for (patch, field, says) in [
        (json!({ "size": "M7" }), "size", "M2.5"),
        (json!({ "length_mm": 9 }), "length_mm", "8, 10, 12"),
        (
            json!({ "length_mm": { "expr": "t + 5 mm" } }),
            "length_mm",
            "8, 10, 12",
        ),
        (
            json!({ "length_mm": { "expr": "no_such_name" } }),
            "length",
            "no_such_name",
        ),
        (
            json!({ "kind": "bearing", "size": "M3", "length_mm": null }),
            "size",
            "608",
        ),
        (
            json!({ "style": "button_head", "size": "M2" }),
            "size",
            "M3",
        ),
        (
            json!({ "at": { "hole": "plate" } }),
            "at.hole",
            "not a hole",
        ),
        (json!({ "part": "wing" }), "part", "no part"),
    ] {
        let refused = hand(&mut path, "add_standard_part", screws(patch.clone()));
        let err = refused.error.unwrap_or_else(|| panic!("{patch}"));
        assert_eq!(err.code, ErrorCode::InvalidInput, "{patch}");
        assert_eq!(err.field.as_deref(), Some(field), "{patch}");
        assert!(err.message.contains(says), "{patch}: {}", err.message);
    }
}

#[test]
fn an_edit_of_a_standard_part_keeps_the_tables_rules() {
    let mut path = project();
    let added = hand(&mut path, "add_standard_part", screws(json!({})));
    assert!(added.ok, "{added:?}");
    let set = |set: Value| json!({ "part": "plate", "id": "screws", "set": set });
    let longer = hand(
        &mut path,
        "set_feature",
        set(json!({ "length_mm": { "expr": "t * 3" }, "style": "countersunk" })),
    );
    assert!(longer.ok, "{longer:?}");
    // The screws are in no body, so the part keeps its size.
    assert_eq!(longer.measure["volume_change_mm3"], 0.0);
    let feature = last_feature(&path, "plate");
    assert_eq!(feature["length"], "t * 3");
    assert_eq!(feature["style"], "countersunk");
    for (patch, field) in [
        (json!({ "length_mm": null }), "set.length_mm"),
        (json!({ "style": "thin" }), "set.style"),
        (json!({ "size": "M9" }), "size"),
    ] {
        let refused = hand(&mut path, "set_feature", set(patch.clone()));
        assert_eq!(
            refused.error.unwrap().field.as_deref(),
            Some(field),
            "{patch}"
        );
    }
    // A parameter that its length uses lists the feature, and a value no
    // screw is sold in is refused at it.
    let t = |value: &str| json!({ "name": "t", "value": value });
    let used = hand(&mut path, "set_parameter", t("2 mm"));
    assert!(used.ok, "{used:?}");
    assert_eq!(
        used.measure["used_by"],
        json!(["plate/plate", "plate/screws"])
    );
    let refused = hand(&mut path, "set_parameter", t("5.1 mm")).error.unwrap();
    assert_eq!(refused.feature.as_deref(), Some("screws"));
    assert_eq!(refused.field.as_deref(), Some("length"));
}

#[test]
fn a_standard_parts_faces_are_listed_only_for_its_feature() {
    let mut path = project();
    let agent = Context::agent(Phase::Act);
    let mut log = MemoryLog::default();
    path.begin(&agent, 1, AT, &mut log).unwrap();
    let wheel = screws(json!({ "id": "wheel", "kind": "bearing", "size": "608",
                               "length_mm": null }));
    let mut call = |tool: &str, input: &Value| {
        path.call(
            &agent,
            Request {
                tool,
                input,
                confirmation: None,
                at: AT,
            },
            &mut log,
        )
    };
    assert!(call("add_standard_part", &wheel).ok);
    let mut names = |filter: Value| -> Vec<String> {
        let mut input = json!({ "part": "plate" });
        for (key, value) in filter.as_object().unwrap() {
            input[key] = value.clone();
        }
        let found = call("find_faces", &input);
        assert!(found.ok, "{found:?}");
        found.measure["faces"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["name"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(names(json!({})), ["plate.end"]);
    assert_eq!(names(json!({ "normal": "+Z" })), ["plate.end"]);
    assert_eq!(names(json!({ "feature": "wheel" })), ["wheel[a].top"]);
    assert_eq!(names(json!({ "feature": "plate" })), ["plate.end"]);
}

#[test]
fn deleting_the_last_body_feature_keeps_no_body_for_a_standard_part() {
    let mut path = project();
    let on_base = screws(json!({ "on": { "plane": "XY" } }));
    assert!(hand(&mut path, "add_standard_part", on_base).ok);
    let row = json!({
        "part": "plate", "id": "row", "intent": "A row of screws", "features": ["screws"],
        "linear": { "direction": { "axis": "X" }, "count": 2, "spacing_mm": 5 },
    });
    let row = hand(&mut path, "add_pattern", row);
    assert!(row.ok, "{row:?}");
    for id in ["plate", "outline"] {
        let gone = hand(
            &mut path,
            "delete_feature",
            json!({ "part": "plate", "id": id }),
        );
        assert!(gone.ok, "{id}: {gone:?}");
    }
    let graph = path.transactions().view().part("plate").unwrap().clone();
    assert_eq!(graph["bodies"], json!([]));
    assert_eq!(graph["features"].as_array().unwrap().len(), 2);
}

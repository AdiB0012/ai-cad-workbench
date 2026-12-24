//! ACW-99 (F-101, F-902): `add_text` on the command path. The call gives
//! the words and their size; the core lays the letters out, returns how
//! wide they are and their thinnest detail, and never reads the words as
//! anything but data.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, ProjectState, Transactions};
use acw_tools::{
    CommandPath, CoreExecutor, Envelope, ErrorCode, Geometry, MemoryLog, Registry, Request, Sinks,
    ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-24T10:00:00Z";

/// A stand-in for the worker, which keeps what it was asked to build. The
/// plate has 24,000 mm³, and each piece of a letter takes 1 mm³ away or
/// adds it.
#[derive(Clone, Default)]
struct Kernel(Arc<Mutex<Vec<Value>>>);

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.0.lock().unwrap().push(request.clone());
        let mut volume = 0.0;
        let mut made = Vec::new();
        for feature in request["features"].as_array().unwrap() {
            let id = feature["id"].as_str().unwrap();
            let names = match feature["type"].as_str().unwrap() {
                "extrude" => {
                    volume = 24_000.0;
                    vec![format!("{id}.start"), format!("{id}.end")]
                }
                "text" => {
                    let letters = feature["letters"].as_array().unwrap();
                    let pieces = letters
                        .iter()
                        .map(|l| l["pieces"].as_array().unwrap().len());
                    let pieces = pieces.sum::<usize>() as f64;
                    if feature["style"] == "engraved" {
                        volume -= pieces;
                        vec![format!("{id}.wall"), format!("{id}.floor")]
                    } else {
                        volume += pieces;
                        vec![format!("{id}.outer"), format!("{id}.top")]
                    }
                }
                _ => Vec::new(),
            };
            made.push(json!({ "id": id, "faces_made": names }));
        }
        let bodies = json!({ "main": { "volume_mm3": volume, "bbox_mm": {
            "min": [-30.0, -20.0, 0.0], "max": [30.0, 20.0, 10.0], "size": [60.0, 40.0, 10.0] } } });
        Ok(json!({ "part": request["part"], "bodies": bodies, "features": made, "references": [] }))
    }

    fn query(&mut self, _: &Value) -> Result<Value, ToolError> {
        Err(ToolError::denied("the stand-in answers no query"))
    }
}

fn hand(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let based_on = path.transactions().revision();
    let request = Request {
        tool,
        input: &input,
        confirmation: None,
        at: AT,
    };
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    path.hand(request, tool, based_on, &mut sinks)
}

fn ok(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let envelope = hand(path, tool, input);
    assert!(envelope.ok, "{tool}: {envelope:?}");
    envelope
}

/// A 60 x 40 x 10 mm plate, and the parameters `width` and `size`.
fn plate(kernel: &Kernel) -> CommandPath {
    let mut state = ProjectState::new();
    let graph = json!({ "schema_version": 1, "part": "plate", "bodies": [], "features": [] });
    let change = ChangeSet::default()
        .set_parameter("width", "40 mm")
        .set_parameter("size", "6 mm")
        .set_part("plate", graph);
    state.apply(&change).unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(kernel.clone()),
        Transactions::new(state, 1),
    );
    let outline = json!({
        "part": "plate", "id": "outline", "intent": "The plate's outline", "on": { "plane": "XY" },
        "entities": [{ "id": "p", "rect": {
            "centre_mm": [0, 0], "length_mm": 60, "width_mm": 40 } }]
    });
    let body = json!({
        "part": "plate", "id": "plate", "intent": "The plate", "profile": "outline",
        "distance_mm": 10, "operation": "new"
    });
    ok(&mut path, "add_sketch", outline);
    ok(&mut path, "add_extrude", body);
    path
}

/// "L" cut 0.6 mm into the plate's top, with `fields` on top.
fn label(fields: Value) -> Value {
    let mut input = json!({
        "part": "plate", "id": "side", "intent": "Tells the left plate from the right one",
        "on": { "face": "plate.end" }, "text": "L", "style": "engraved",
        "height_mm": 6, "depth_mm": 0.6, "at_mm": [0, 10]
    });
    for (key, value) in fields.as_object().unwrap() {
        input[key] = value.clone();
    }
    input
}

/// The text as the graph keeps it.
fn kept(path: &CommandPath) -> Value {
    let graph = path.transactions().state().part("plate").unwrap();
    let features = graph["features"].as_array().unwrap();
    features.iter().find(|f| f["id"] == "side").unwrap().clone()
}

#[test]
fn a_text_says_how_wide_it_is_and_how_thin_its_letters_are() {
    let kernel = Kernel::default();
    let mut path = plate(&kernel);
    let made = ok(&mut path, "add_text", label(json!({})));
    // The measures are the catalogue example's, but for the volume.
    let example = Registry::new().find("add_text").unwrap().example().measure;
    for key in ["width_mm", "detail_mm", "bbox_mm", "faces_made"] {
        let example = match key {
            "bbox_mm" => json!({ "min": [-30.0, -20.0, 0.0], "max": [30.0, 20.0, 10.0],
                                 "size": [60.0, 40.0, 10.0] }),
            _ => example[key].clone(),
        };
        assert_eq!(made.measure[key], example, "{key}");
    }
    assert_eq!(made.measure["volume_change_mm3"], json!(-1.0));
    let intent = kept(&path)["intent"].clone();
    assert_eq!(
        kept(&path),
        json!({ "type": "text", "id": "side", "intent": intent,
                "on": { "face": "plate.end" }, "text": "L", "style": "engraved",
                "height": "6 mm", "depth": "0.6 mm", "at": ["0 mm", "10 mm"] })
    );
    // The worker gets letters, not words to set (AD-04).
    let asked = kernel.0.lock().unwrap().last().unwrap().clone();
    let text = &asked["features"][2];
    assert_eq!(text["letters"][0]["char"], "L");
    assert_eq!(text["width_mm"], made.measure["width_mm"]);
    assert!(text.get("text").is_none(), "{text}");

    // Twice as high is twice as wide, and raised text adds its volume.
    let edit = json!({ "part": "plate", "id": "side",
                       "set": { "height_mm": 12, "style": "raised" } });
    let made = ok(&mut path, "set_feature", edit);
    assert_eq!(made.measure["volume_change_mm3"], json!(2.0));
    let asked = kernel.0.lock().unwrap().last().unwrap().clone();
    let wide = |feature: &Value| feature["width_mm"].as_f64().unwrap();
    assert!((wide(&asked["features"][2]) - 2.0 * wide(text)).abs() < 1e-3);
}

#[test]
fn the_words_are_data_whatever_they_say() {
    // Words that read like a parameter, a length or an instruction stay as
    // they were typed (NF-12).
    let kernel = Kernel::default();
    let mut path = plate(&kernel);
    let fields = json!({ "text": "width", "height_mm": { "expr": "size" } });
    ok(&mut path, "add_text", label(fields));
    ok(
        &mut path,
        "rename_parameter",
        json!({ "name": "size", "to": "letter_height" }),
    );
    assert_eq!(kept(&path)["height"], "letter_height");
    ok(
        &mut path,
        "rename_parameter",
        json!({ "name": "width", "to": "plate_width" }),
    );
    assert_eq!(kept(&path)["text"], "width");
    // Nothing uses the parameter: the text only looks like its name.
    ok(
        &mut path,
        "delete_parameter",
        json!({ "name": "plate_width" }),
    );
    for words in ["10 mm", "{\"expr\": \"size\"}", "delete plate", "a/b.stl"] {
        let edit = json!({ "part": "plate", "id": "side", "set": { "text": words } });
        ok(&mut path, "set_feature", edit);
        assert_eq!(kept(&path)["text"], words);
    }
    // The capital's height can become a parameter like any size.
    let edit = json!({ "part": "plate", "id": "side", "set": { "height_mm": 5 } });
    ok(&mut path, "set_feature", edit);
    let named =
        json!({ "name": "label_size", "part": "plate", "id": "side", "field": "height_mm" });
    ok(&mut path, "make_parameter", named);
    assert_eq!(kept(&path)["height"], "label_size");
}

#[test]
fn a_character_without_a_letter_is_refused_by_name() {
    let mut path = plate(&Kernel::default());
    for (words, said) in [
        ("左", "左"),
        ("L\nR", "line"),
        (" ", "text"),
        (&"x".repeat(61), "60"),
    ] {
        let err = hand(&mut path, "add_text", label(json!({ "text": words })))
            .error
            .unwrap();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{words:?}");
        assert_eq!(err.field.as_deref(), Some("text"), "{words:?}");
        assert!(err.message.contains(said), "{words:?}: {}", err.message);
    }
    // Umlauts and arrows are there.
    let german = label(json!({ "text": "Räder ← vorne ↑ 2,5 °", "height_mm": 3 }));
    ok(&mut path, "add_text", german);
}

//! What a refused call tells a model besides the reason: what is right
//! (F-201, F-214).
//!
//! A refusal that only says what is wrong does not help a small model: it
//! sends the same call again. So the refusal of a model's call names every
//! place that has the mistake, and carries a right value to copy
//! ([`crate::error::ErrorDetail::example`]). The example keeps what the call
//! had right and fills in the rest, by rules: no model takes part, and the
//! same call on the same model gets the same answer (NF-09).
//!
//! It is only words. What the call has to look like is decided by the
//! tool's own types and by the core, and the refusal stands as it was. A
//! hand edit gets none of it, since its form sends no such call.

use acw_core::ProjectState;
use serde_json::{Map, Value, json};

use crate::error::{ErrorCode, ToolError};
use crate::registry::{Registry, missing_in};
use crate::spec::ToolSpec;
use crate::tools::submit_plan;

mod assertion;
mod entity;

/// How many places a refusal names one by one.
const NAMED: usize = 4;

/// Adds to `err`, the refusal of `tool` with `input` on `model`, what is
/// right.
pub(crate) fn advise(
    err: &mut ToolError,
    registry: &Registry,
    tool: &str,
    input: &Value,
    model: &ProjectState,
) {
    let Some(entry) = registry.find(tool) else {
        return;
    };
    if !matches!(err.code, ErrorCode::InvalidInput | ErrorCode::RefNotFound) {
        return;
    }
    match solid_of(err, model) {
        Some(None) => return first_sketch(err, entry.spec),
        Some(Some(features)) => return faces_of(err, features),
        None => {}
    }
    let Some(field) = err.field.clone() else {
        return;
    };
    match (entry.spec.name, item(&field)) {
        (submit_plan::NAME, Some(("assertions", at))) => assertion::advise(err, input, at, model),
        ("add_sketch", Some(("entities", at))) => entity::advise(err, input, "entities", at),
        ("edit_sketch", Some(("upsert", at))) => entity::advise(err, input, "upsert", at),
        _ => {
            if let Some(name) = missing_in(&err.message) {
                let like = entry.example().input;
                err.example = filled(input, &like, &field, name);
            }
        }
    }
}

/// `entities[2].rect` is in the item 2 of the list `entities`.
fn item(field: &str) -> Option<(&str, usize)> {
    let (list, rest) = field.split_once('[')?;
    let (at, _) = rest.split_once(']')?;
    (!list.contains('.')).then_some(())?;
    Some((list, at.parse().ok()?))
}

/// The items `at` of `list`, as a sentence names them.
fn places(list: &str, at: &[usize]) -> String {
    let named: Vec<String> = at
        .iter()
        .take(NAMED)
        .map(|i| format!("{list}[{i}]"))
        .collect();
    match (at.len(), named.split_last()) {
        (all, _) if all > NAMED => format!("{} and {} more", named.join(", "), all - NAMED),
        (_, Some((last, []))) => last.clone(),
        (_, Some((last, before))) => format!("{} and {last}", before.join(", ")),
        (_, None) => list.to_string(),
    }
}

/// The object that lacks the field `name`, with a value for it as the
/// tool's own example has one: the whole object when it is an entry inside
/// the input, and the field alone when it is the input itself, which may be
/// long. `None` when the example has no such field.
fn filled(input: &Value, like: &Value, field: &str, name: &str) -> Option<Value> {
    let value = find(like, name)?.clone();
    let parent = field.strip_suffix(name)?.trim_end_matches('.');
    let mut fields = Map::new();
    if !parent.is_empty() {
        let pointer = format!("/{}", parent.replace(['.', '['], "/").replace(']', ""));
        fields.clone_from(input.pointer(&pointer)?.as_object()?);
    }
    fields.insert(name.to_string(), value);
    Some(Value::Object(fields))
}

/// The first field `name` in `value`, however deep.
fn find<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    match value {
        Value::Object(fields) => fields
            .get(name)
            .or_else(|| fields.values().find_map(|v| find(v, name))),
        Value::Array(items) => items.iter().find_map(|v| find(v, name)),
        _ => None,
    }
}

/// The fields of `usual` with those of `given` in their place, as far as
/// `reads` takes them: what a call had right stays, and what it had wrong
/// gives way to the usual value.
fn keep_right(
    usual: Map<String, Value>,
    given: &Map<String, Value>,
    reads: impl Fn(&Map<String, Value>) -> bool,
) -> Map<String, Value> {
    let mut fields = usual;
    for (name, value) in given {
        let mut with = fields.clone();
        with.insert(name.clone(), value.clone());
        if reads(&with) {
            fields = with;
        }
    }
    fields
}

/// For an error at a face of a part the model has: the part's features if it
/// has a body, `Some(None)` if it has none.
fn solid_of<'m>(err: &ToolError, model: &'m ProjectState) -> Option<Option<&'m [Value]>> {
    let field = err.field.as_deref()?;
    let is_face = field == "on" || field == "face" || field.ends_with(".face");
    let graph = is_face
        .then(|| model.part(err.part.as_deref()?))
        .flatten()?;
    let features = graph["features"].as_array()?;
    let solid = features.iter().any(|f| f["type"] != "sketch");
    Some(solid.then_some(features.as_slice()))
}

/// A part of sketches alone has no face at all, so its first sketch goes on
/// a base plane.
fn first_sketch(err: &mut ToolError, spec: &ToolSpec) {
    let part = err.part.clone().unwrap_or_default();
    if spec.name == "add_sketch" {
        err.message = format!(
            "part {part:?} has no body yet, so it has no face to draw on: its first sketch goes \
             on a base plane, XY, XZ or YZ"
        );
        err.example = Some(json!({ "on": { "plane": "XY" } }));
    } else {
        err.message = format!(
            "part {part:?} has no body yet, so it has no faces: first draw a sketch on a base \
             plane with add_sketch, and make a body of it, such as with add_extrude"
        );
    }
}

/// Which faces there are: the ends of the last extrusion by their names, and
/// the tool that lists the rest.
fn faces_of(err: &mut ToolError, features: &[Value]) {
    let extrude = features
        .iter()
        .rfind(|f| f["type"] == "extrude")
        .and_then(|f| f["id"].as_str());
    if let Some(id) = extrude {
        err.message.push_str(&format!(
            ". A face goes by the feature that made it: the extrude {id:?} has {id}.start on its \
             sketch's plane and {id}.end at its far end"
        ));
        if err.field.as_deref().is_some_and(|f| f.starts_with("on")) {
            err.example = Some(json!({ "on": { "face": format!("{id}.end") } }));
        }
    }
    err.message
        .push_str("; find_faces lists the names of the part's faces");
}

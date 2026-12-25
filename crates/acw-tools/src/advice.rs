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
use crate::types::is_id;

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
        Some(Some(features)) => return faces_of(err, input, features),
        None => {}
    }
    // A call that reads was refused for a value, such as a corner radius too
    // large for its shape: only the message knows which one would do.
    let Some(field) = err.field.clone().filter(|_| entry.refusal(input).is_some()) else {
        return;
    };
    spell_id(err, input, &field);
    let shown = match (entry.spec.name, item(&field)) {
        (submit_plan::NAME, Some(("assertions", at))) => assertion::advise(err, input, at, model),
        ("add_sketch", Some(("entities", at))) => entity::advise(err, input, "entities", at, &[]),
        ("edit_sketch", Some(("upsert", at))) => {
            entity::advise(err, input, "upsert", at, &entities_of(input, model))
        }
        _ => missing(err, input, &entry.example().input, &field),
    };
    let Some(shown) = shown else {
        return;
    };
    // What would be refused at the same place again is not right.
    let place = shown.place.as_deref().unwrap_or(&field);
    let again = entry.refusal(&shown.put_into(input));
    if again.is_some_and(|e| e.field.as_deref().is_some_and(|f| f.starts_with(place))) {
        return;
    }
    if !shown.own.is_empty() {
        err.message
            .push_str(&format!("; in `example`, put your own {}", and(&shown.own)));
    }
    err.example = Some(shown.value);
}

/// A right value for the place of a call that was wrong.
struct Shown {
    value: Value,
    /// The item or the object it takes the place of, such as `entities[0]`;
    /// `None` for fields of the input itself.
    place: Option<String>,
    /// The fields whose values the call does not say: they stand for the
    /// model's own.
    own: Vec<String>,
}

impl Shown {
    fn put_into(&self, input: &Value) -> Value {
        let mut input = input.clone();
        match &self.place {
            Some(place) => {
                if let Some(at) = input.pointer_mut(&pointer(place)) {
                    at.clone_from(&self.value);
                }
            }
            None => {
                if let (Some(fields), Some(shown)) = (input.as_object_mut(), self.value.as_object())
                {
                    fields.extend(shown.clone());
                }
            }
        }
        input
    }
}

/// The JSON pointer to the field path `place`: `/at/1` for `at[1]`.
fn pointer(place: &str) -> String {
    format!("/{}", place.replace(['.', '['], "/").replace(']', ""))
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
    let mut named: Vec<String> = at
        .iter()
        .take(NAMED)
        .map(|i| format!("{list}[{i}]"))
        .collect();
    if at.len() > NAMED {
        named.push(format!("{} more", at.len() - NAMED));
    }
    and(&named)
}

/// `a, b and c`.
fn and(names: &[String]) -> String {
    match names.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, before)) => format!("{} and {last}", before.join(", ")),
        None => String::new(),
    }
}

/// How to write an id that breaks the rule for ids, such as `size_X`, and
/// which items of its list need the same. Told only the rule, the local
/// model of ACW-212 sent another id with the same capital letter.
fn spell_id(err: &mut ToolError, input: &Value, field: &str) {
    let sent = input.pointer(&pointer(field)).and_then(Value::as_str);
    let Some(sent) = sent.filter(|id| !is_id(id)) else {
        return;
    };
    if !err.message.starts_with(&format!("{sent:?} is not an id")) {
        return;
    }
    let list = item(field).and_then(|(list, at)| {
        let name = field.strip_prefix(&format!("{list}[{at}]."))?;
        Some((list, at, name, input[list].as_array()?))
    });
    // An id that another item has already is not the one to write: the
    // example shows a free one.
    let taken = |id: &str| {
        list.is_some_and(|(_, _, name, items)| name == "id" && items.iter().any(|i| i[name] == id))
    };
    if let Some(id) = id_like(sent).filter(|id| !taken(id)) {
        err.message.push_str(&format!(". Write {id:?}"));
    }
    let Some((list, at, name, items)) = list else {
        return;
    };
    let same: Vec<usize> = (at + 1..items.len())
        .filter(|i| items[*i][name].as_str().is_some_and(|id| !is_id(id)))
        .collect();
    if !same.is_empty() {
        let needs = if same.len() == 1 { "needs" } else { "need" };
        err.message.push_str(&format!(
            ". The `{name}` of {} {needs} the same",
            places(list, &same)
        ));
    }
}

/// The id that `text` was meant to be: `plate_size_x` for `plate_size_X`.
/// An id stays as it is. `None` when the text starts with a digit or has no
/// letter from a to z.
fn id_like(text: &str) -> Option<String> {
    if is_id(text) {
        return Some(text.to_string());
    }
    Some(acw_rules::edit::id_words(text, '_')).filter(|id| is_id(id))
}

/// The items of a list that lack the field `name`.
fn lacking(items: &[Value], name: &str) -> Vec<usize> {
    (0..items.len())
        .filter(|i| items[*i].is_object() && items[*i].get(name).is_none())
        .collect()
}

/// `base_1`, or the next number that no one has.
fn free_id(base: &str, from: usize, taken: impl Fn(&str) -> bool) -> String {
    (from..)
        .map(|n| format!("{base}_{n}"))
        .find(|id| !taken(id))
        .unwrap_or_default()
}

/// A field that lacks somewhere, with the value the tool's own example
/// `like` has there: the whole object when it is an entry inside the input,
/// and the field alone when it is the input itself, which may be long.
/// `None` when the example has no such field there.
fn missing(err: &mut ToolError, input: &Value, like: &Value, field: &str) -> Option<Shown> {
    let name = missing_in(&err.message)?.to_string();
    let parent = field.strip_suffix(name.as_str())?;
    let Some(parent) = parent.strip_suffix('.') else {
        let value = like.get(&name)?.clone();
        return Some(Shown {
            value: json!({ name.as_str(): value }),
            place: None,
            own: vec![name],
        });
    };
    let siblings = item(field).filter(|(list, at)| parent == format!("{list}[{at}]"));
    let items = siblings.and_then(|(list, _)| input[list].as_array());
    if let (Some((list, _)), Some(items)) = (siblings, items) {
        err.message = format!(
            "missing field `{name}` in {}",
            places(list, &lacking(items, &name))
        );
    }
    // The first item of the example's list stands for each of the call's.
    let first = pointer(parent)
        .split('/')
        .map(|step| step.parse::<usize>().map_or(step, |_| "0"))
        .collect::<Vec<_>>()
        .join("/");
    let mut value = like.pointer(&first)?.get(&name)?.clone();
    let taken = |id: &str| items.is_some_and(|items| items.iter().any(|item| item[&name] == id));
    if name == "id"
        && let Some(id) = value.as_str().filter(|id| taken(id))
    {
        value = json!(free_id(id, 2, taken));
    }
    let mut fields = input.pointer(&pointer(parent))?.as_object()?.clone();
    fields.insert(name.clone(), value);
    Some(Shown {
        value: Value::Object(fields),
        place: Some(parent.to_string()),
        own: vec![name],
    })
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
    // Twice, since two of them may only fit together: a `max_mm` of 2 is
    // below a usual `min_mm` of 3 until the call's own is in place.
    for (name, value) in given.iter().chain(given) {
        let mut with = fields.clone();
        with.insert(name.clone(), value.clone());
        if reads(&with) {
            fields = with;
        }
    }
    fields
}

/// The fields of `usual` that are in `fields` as they were.
fn left_of(usual: &Map<String, Value>, fields: &Map<String, Value>) -> Vec<String> {
    usual
        .iter()
        .filter(|(name, value)| fields.get(*name) == Some(*value))
        .map(|(name, _)| name.clone())
        .collect()
}

/// The ids of the entities the sketch an `edit_sketch` call names has.
fn entities_of(input: &Value, model: &ProjectState) -> Vec<String> {
    let sketch = input["part"]
        .as_str()
        .and_then(|part| model.part(part))
        .and_then(|graph| graph["features"].as_array())
        .and_then(|features| features.iter().find(|f| f["id"] == input["id"]));
    sketch
        .and_then(|sketch| sketch["entities"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|entity| entity["id"].as_str().map(str::to_string))
        .collect()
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

/// Which faces there are: the ends of the last extrusion that added to the
/// part, by their names, and the tool that lists the rest. A cut has no end
/// where it runs through. A later feature may have used up an end too, so
/// the one the call was refused for is not named again.
fn faces_of(err: &mut ToolError, input: &Value, features: &[Value]) {
    let sent = input["on"]["face"].as_str().or(err.reference.as_deref());
    let sent = sent.unwrap_or_default().to_string();
    let extrude = features
        .iter()
        .rfind(|f| f["type"] == "extrude" && (f["operation"] == "new" || f["operation"] == "add"))
        .and_then(|f| f["id"].as_str())
        .filter(|id| {
            sent.strip_prefix(id)
                .is_none_or(|rest| !rest.starts_with(['.', '/', '[']))
        });
    if let Some(id) = extrude {
        err.message.push_str(&format!(
            ". A face goes by the feature that made it: the extrude {id:?} made {id}.start on \
             its sketch's plane and {id}.end at its far end"
        ));
        if err.field.as_deref().is_some_and(|f| f.starts_with("on")) {
            err.example = Some(json!({ "on": { "face": format!("{id}.end") } }));
        }
    }
    err.message
        .push_str("; find_faces lists the names of the part's faces");
}

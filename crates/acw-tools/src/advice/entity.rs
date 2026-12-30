//! A right entity of a sketch, for a refused one (F-101).

use serde_json::{Map, Value, json};

use super::{Shown, free_id, id_like, ids_of, keep_right, lacking, left_of, own_spelling, places};
use crate::error::ToolError;
use crate::registry::missing_in;
use crate::types::{Entity, is_id};

/// What is right at the entity `at` of `list`, for a sketch that has the
/// entities `there`.
pub(super) fn advise(
    err: &mut ToolError,
    input: &Value,
    list: &str,
    at: usize,
    there: &[String],
) -> Option<Shown> {
    let items = input[list].as_array()?;
    let without = lacking(items, "id");
    if missing_in(&err.message) == Some("id") && without.contains(&at) {
        err.message = format!(
            "missing field `id` in {}: each entity has an id of its own, beside the sketch's, \
             that names the faces made from it",
            places(list, &without)
        );
        if !there.is_empty() {
            err.message.push_str(
                ". The id of an entity the sketch has changes that one, a new id adds one",
            );
        }
    }
    // Written right, it may be one the sketch has: whether that one is meant
    // only the model knows.
    let sent = items.get(at)?["id"].as_str().filter(|id| !is_id(id));
    if let Some(id) = sent.and_then(id_like).filter(|id| there.contains(id)) {
        err.message.push_str(&format!(
            ". The sketch has {id:?} already: that id changes it, a new id adds one"
        ));
    }
    let (value, own) = right(items.get(at)?, at, items, there);
    Some(Shown {
        value,
        place: Some(format!("{list}[{at}]")),
        own,
    })
}

/// The entity `sent` as it should be: its shape with the numbers it gave,
/// as far as they are right, and the fields it did not give.
fn right(sent: &Value, at: usize, items: &[Value], there: &[String]) -> (Value, Vec<String>) {
    let none = Map::new();
    let sent = sent.as_object().unwrap_or(&none);
    // `{"rect": {..}}`, or the wrong `{"type": "rect", ..}`.
    let (shape, given) = sent
        .iter()
        .find(|(name, _)| usual(name, &none).is_some())
        .map(|(name, given)| (name.as_str(), given.as_object().unwrap_or(&none)))
        .or_else(|| {
            let mut texts = sent.values().filter_map(Value::as_str);
            texts
                .find(|text| usual(text, &none).is_some())
                .map(|shape| (shape, sent))
        })
        .unwrap_or(("rect", &none));
    let ids = ids_of(items, "id");
    let id = own_spelling(&ids, at, there).unwrap_or_else(|| {
        free_id(shape, at + 1, |id| {
            ids.contains(&Some(id)) || there.iter().any(|e| e == id)
        })
    });
    let reads = |fields: &Map<String, Value>| {
        serde_json::from_value::<Entity>(json!({ "id": "e", shape: fields })).is_ok()
    };
    let usual = usual(shape, given).unwrap_or_default();
    let fields = keep_right(usual.clone(), given, reads);
    let mut own = left_of(&usual, &fields);
    own.retain(|name| given.get(name) != fields.get(name));
    (json!({ "id": id, shape: fields }), own)
}

/// A usual entity of `shape`, given the way `given` starts to; `None` for
/// a name that is no shape.
fn usual(shape: &str, given: &Map<String, Value>) -> Option<Map<String, Value>> {
    let has = |field: &str| given.contains_key(field);
    let fields = match shape {
        "line" => json!({ "from_mm": [0, 0], "to_mm": [60, 0] }),
        "arc" => json!({ "from_mm": [0, 0], "through_mm": [5, 5], "to_mm": [10, 0] }),
        "circle" => json!({ "centre_mm": [0, 0], "d_mm": 5 }),
        "point" => json!({ "at_mm": [0, 0] }),
        "rect" => json!({ "centre_mm": [0, 0], "length_mm": 60, "width_mm": 40 }),
        "slot" if has("from_mm") || has("to_mm") => {
            json!({ "from_mm": [-10, 0], "to_mm": [10, 0], "width_mm": 5 })
        }
        "slot" => json!({ "centre_mm": [0, 0], "between_centres_mm": 20, "width_mm": 5 }),
        "polygon" if has("across_corners_mm") => {
            json!({ "centre_mm": [0, 0], "sides": 6, "across_corners_mm": 10 })
        }
        "polygon" => json!({ "centre_mm": [0, 0], "sides": 6, "across_flats_mm": 10 }),
        "spline" => json!({ "points_mm": [[0, 0], [20, 8], [40, 0]] }),
        "wing" => json!({ "naca": "6412", "leading_edge_mm": [0, 0], "chord_mm": 45 }),
        "drawing" => json!({ "centre_mm": [0, 0], "width_mm": 40 }),
        _ => return None,
    };
    fields.as_object().cloned()
}

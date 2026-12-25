//! A right entity of a sketch, for a refused one (F-101).

use serde_json::{Map, Value, json};

use super::{keep_right, places};
use crate::error::ToolError;
use crate::registry::missing_in;
use crate::types::{Entity, is_id};

/// What the refusal of the entity `at` of `list` says is right.
pub(super) fn advise(err: &mut ToolError, input: &Value, list: &str, at: usize) {
    let Some(items) = input[list].as_array() else {
        return;
    };
    let Some(sent) = items.get(at) else {
        return;
    };
    let without: Vec<usize> = (0..items.len())
        .filter(|i| items[*i].is_object() && items[*i].get("id").is_none())
        .collect();
    if missing_in(&err.message) == Some("id") && without.contains(&at) {
        err.message = format!(
            "missing field `id` in {}: each entity has an id of its own, beside the sketch's, \
             that names the faces made from it",
            places(list, &without)
        );
    }
    err.example = Some(right(sent, at, items));
}

/// The entity `sent` as it should be: its shape with the numbers it gave,
/// as far as they are right.
fn right(sent: &Value, at: usize, items: &[Value]) -> Value {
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
    let id = sent
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| is_id(id))
        .filter(|id| items.iter().filter(|e| e["id"] == **id).count() == 1)
        .map_or_else(|| format!("{shape}_{}", at + 1), str::to_string);
    let reads = |fields: &Map<String, Value>| {
        serde_json::from_value::<Entity>(json!({ "id": "e", shape: fields })).is_ok()
    };
    let fields = usual(shape, given).unwrap_or_default();
    json!({ "id": id, shape: keep_right(fields, given, reads) })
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
        _ => return None,
    };
    fields.as_object().cloned()
}

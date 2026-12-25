//! A right assertion of a plan, for a refused one (F-204, AD-18).

use acw_core::ProjectState;
use serde_json::{Map, Value, json};

use super::{keep_right, places};
use crate::error::ToolError;
use crate::registry::missing_in;
use crate::tools::submit_plan::{Assertion, AssertionKind};
use crate::types::is_id;

/// The smallest number that names a bearing, such as 608, and no diameter.
const SMALLEST_BEARING: f64 = 100.0;

/// How far a size may be off its number in an example.
const OFF_MM: f64 = 0.1;

/// What the refusal of the assertion `at` says is right.
pub(super) fn advise(err: &mut ToolError, input: &Value, at: usize, model: &ProjectState) {
    let Some(items) = input["assertions"].as_array() else {
        return;
    };
    let Some(sent) = items.get(at) else {
        return;
    };
    let field = err.field.clone().unwrap_or_default();
    let kind = kind_of(sent);
    let missing = missing_in(&err.message).map(str::to_string);
    if field.ends_with(".part") && sent.get("part").is_none() {
        err.message = format!(
            "{} no `part`: an assertion names the part it is about, {}",
            have(&lacking(items, "part")),
            parts(model)
        );
    } else if let Some(name) = missing {
        let own = if name == "id" {
            ": each assertion has an id of its own, beside its part"
        } else {
            ""
        };
        err.message = format!(
            "missing field `{name}` in {}{own}",
            places("assertions", &lacking(items, &name))
        );
    } else if field.ends_with(".id") && sent["id"].as_str().is_some_and(is_id) {
        let same: Vec<usize> = (0..items.len())
            .filter(|i| items[*i]["id"] == sent["id"])
            .collect();
        err.message = format!(
            "{} have the same id {}: each assertion has an id of its own",
            places("assertions", &same),
            sent["id"]
        );
    } else if field.ends_with(".size") {
        match kind {
            Some(AssertionKind::Hole) => err
                .message
                .push_str(". A plain hole has no size: give its diameter as min_mm and max_mm"),
            Some(kind) => {
                err.message = format!(
                    "`size` is the screw or bearing of a hole assertion, such as M3: a {} \
                     assertion gives its length in millimetres as min_mm and max_mm",
                    kind.name()
                );
            }
            None => {}
        }
    }
    err.example = Some(right(sent, at, items, model));
}

fn kind_of(sent: &Value) -> Option<AssertionKind> {
    serde_json::from_value(sent["kind"].clone()).ok()
}

/// The assertions that lack the field `name`. Only one kind does without a
/// part.
fn lacking(items: &[Value], name: &str) -> Vec<usize> {
    (0..items.len())
        .filter(|i| items[*i].get(name).is_none())
        .filter(|i| name != "part" || kind_of(&items[*i]) != Some(AssertionKind::NoCollisions))
        .collect()
}

fn have(at: &[usize]) -> String {
    let has = if at.len() == 1 { "has" } else { "have" };
    format!("{} {has}", places("assertions", at))
}

/// Which part an assertion can name.
fn parts(model: &ProjectState) -> String {
    let there: Vec<&str> = model.part_ids().take(super::NAMED).collect();
    if there.is_empty() {
        "by the id that create_part will give it".into()
    } else {
        format!(
            "by its id: {}, or the id that create_part will give a new one",
            there.join(", ")
        )
    }
}

/// The assertion `sent` as it should be: one of its kind that Verify can
/// measure, with what it gave, as far as that is right.
fn right(sent: &Value, at: usize, items: &[Value], model: &ProjectState) -> Value {
    let none = Map::new();
    let sent = sent.as_object().unwrap_or(&none);
    let kind = sent
        .get("kind")
        .and_then(|_| kind_of(&Value::Object(sent.clone())))
        .unwrap_or(AssertionKind::Size);
    let mut line = Map::new();
    line.insert("id".into(), json!(own_id(sent, kind, at, items)));
    line.insert("kind".into(), json!(kind));
    if kind != AssertionKind::NoCollisions {
        let named = |a: &Value| a["part"].as_str().filter(|p| is_id(p)).map(str::to_string);
        let part = items
            .get(at)
            .and_then(named)
            .or_else(|| items.iter().find_map(named))
            .or_else(|| model.part_ids().next().map(str::to_string))
            .unwrap_or_else(|| "plate".into());
        line.insert("part".into(), json!(part));
    }
    line.extend(usual(kind, sent));
    // The range is in place already.
    let ranged = line.contains_key("max_mm");
    let given = sent
        .iter()
        .filter(|(name, _)| !["id", "kind", "part"].contains(&name.as_str()))
        .filter(|(name, _)| !(ranged && ["min_mm", "max_mm"].contains(&name.as_str())))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    Value::Object(keep_right(line, &given, |fields| {
        serde_json::from_value::<Assertion>(Value::Object(fields.clone())).is_ok_and(|a| {
            a.measurable().is_ok() && a.min_mm.zip(a.max_mm).is_none_or(|(a, b)| a <= b)
        })
    }))
}

/// The id it has, or one like it that no other assertion has.
fn own_id(sent: &Map<String, Value>, kind: AssertionKind, at: usize, items: &[Value]) -> String {
    let taken = |id: &str| {
        items
            .iter()
            .enumerate()
            .any(|(i, a)| i != at && a["id"] == id)
    };
    let given = sent
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| is_id(id));
    let id = given.unwrap_or(kind.name());
    if given.is_some() && !taken(id) {
        return id.to_string();
    }
    (at + 1..)
        .map(|n| format!("{id}_{n}"))
        .find(|id| !taken(id))
        .unwrap_or_default()
}

/// The fields an assertion of `kind` is usually checked by. Its range is the
/// one `sent` gives, or lies round the length it gives in the wrong place.
fn usual(kind: AssertionKind, sent: &Map<String, Value>) -> Map<String, Value> {
    let (fields, mm) = match kind {
        AssertionKind::Size => (json!({ "axis": "X" }), Some(60.0)),
        AssertionKind::Hole if is_plain(sent) => (
            json!({ "feature": "holes", "hole_kind": "plain" }),
            Some(5.0),
        ),
        AssertionKind::Hole => (
            json!({ "feature": "holes", "hole_kind": "clearance", "size": "M3" }),
            None,
        ),
        AssertionKind::Clearance => (
            json!({ "ref": "holes[a].wall", "to": "base.side[outline.south]", "min_mm": 3 }),
            None,
        ),
        AssertionKind::AxisDistance => (
            json!({ "ref": "holes[a].wall", "to": "holes[b].wall" }),
            Some(40.0),
        ),
        AssertionKind::ChecksPass | AssertionKind::FitsTarget | AssertionKind::NoCollisions => {
            (Value::Null, None)
        }
    };
    let mut fields = match fields {
        Value::Object(fields) => fields,
        _ => Map::new(),
    };
    if let Some(mm) = mm {
        fields.extend(range(kind, sent, mm));
    }
    fields
}

/// Whether a hole assertion is about a plain hole: it says so, or it gives a
/// diameter and no other kind.
fn is_plain(sent: &Map<String, Value>) -> bool {
    match sent.get("hole_kind") {
        Some(kind) => kind == "plain",
        None => {
            sent.contains_key("min_mm")
                || sent.contains_key("max_mm")
                || sent
                    .get("size")
                    .is_some_and(|size| length(AssertionKind::Hole, size).is_some())
        }
    }
}

/// `min_mm` and `max_mm` as `sent` gives them, or round the length it gives
/// elsewhere, else round `usual`.
fn range(kind: AssertionKind, sent: &Map<String, Value>, usual: f64) -> Map<String, Value> {
    let bound = |name: &str| sent.get(name).filter(|mm| mm.is_number()).cloned();
    let (min, max) = match (bound("min_mm"), bound("max_mm")) {
        (Some(min), Some(max)) if min.as_f64() > max.as_f64() => (Some(max), Some(min)),
        (None, None) => {
            let mm = ["size", "value", "value_mm", "mm"]
                .iter()
                .find_map(|name| length(kind, sent.get(*name)?))
                .unwrap_or(usual);
            let to_the_micron = |mm: f64| json!((mm * 1000.0).round() / 1000.0);
            (
                Some(to_the_micron(mm - OFF_MM)),
                Some(to_the_micron(mm + OFF_MM)),
            )
        }
        given => given,
    };
    [("min_mm", min), ("max_mm", max)]
        .into_iter()
        .filter_map(|(name, mm)| Some((name.to_string(), mm?)))
        .collect()
}

/// The millimetres `value` says, as a number or as a text such as "60 mm".
/// The size of a hole's screw or bearing, such as M3 or 608, is no length.
fn length(kind: AssertionKind, value: &Value) -> Option<f64> {
    let hole = kind == AssertionKind::Hole;
    let mm: f64 = match value {
        Value::Number(mm) => mm.as_f64()?,
        Value::String(text) => match text.trim().strip_suffix("mm") {
            Some(mm) => mm.trim().parse().ok()?,
            None if hole => return None,
            None => text.trim().parse().ok()?,
        },
        _ => return None,
    };
    let bearing = hole && mm >= SMALLEST_BEARING;
    (mm.is_finite() && mm > OFF_MM && !bearing).then_some(mm)
}

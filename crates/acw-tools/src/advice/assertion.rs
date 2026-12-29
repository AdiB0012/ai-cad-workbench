//! A right assertion of a plan, for a refused one (F-204, AD-18).

use acw_core::ProjectState;
use serde_json::{Map, Value, json};

use super::{Shown, free_id, id_like, ids_of, keep_right, left_of, own_spelling, places};
use crate::error::ToolError;
use crate::registry::missing_in;
use crate::tools::submit_plan::{Assertion, AssertionKind};
use crate::types::is_id;

/// The smallest number that names a bearing, such as 608, and no diameter.
const SMALLEST_BEARING: f64 = 100.0;

/// Longer than anything one prints: what is beyond is a slip, not a length.
const LONGEST_MM: f64 = 10_000.0;

/// How far a size may be off its number in an example.
const OFF_MM: f64 = 0.1;

/// What is right at the assertion `at`.
pub(super) fn advise(
    err: &mut ToolError,
    input: &Value,
    at: usize,
    model: &ProjectState,
) -> Option<Shown> {
    let items = input["assertions"].as_array()?;
    let sent = items.get(at)?;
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
    let (value, own) = right(sent, at, items, model);
    Some(Shown {
        value,
        place: Some(format!("assertions[{at}]")),
        own,
    })
}

fn kind_of(sent: &Value) -> Option<AssertionKind> {
    serde_json::from_value(sent["kind"].clone()).ok()
}

/// The assertions that lack the field `name`. Only those about the assembly do
/// without a part.
fn lacking(items: &[Value], name: &str) -> Vec<usize> {
    (0..items.len())
        .filter(|i| items[*i].get(name).is_none())
        .filter(|i| {
            name != "part" || !kind_of(&items[*i]).is_some_and(AssertionKind::is_of_assembly)
        })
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
/// measure, with what it gave, as far as that is right, and the fields it
/// did not give.
fn right(sent: &Value, at: usize, items: &[Value], model: &ProjectState) -> (Value, Vec<String>) {
    let kind = kind_of(sent).unwrap_or(AssertionKind::Size);
    let mut sent = sent.as_object().cloned().unwrap_or_default();
    for name in ["feature", "point", "to_part", "place"] {
        if let Some(id) = sent.get(name).and_then(Value::as_str).and_then(id_like) {
            sent.insert(name.into(), json!(id));
        }
    }
    let mut line = Map::new();
    let mut own = Vec::new();
    line.insert("id".into(), json!(own_id(kind, at, items)));
    line.insert("kind".into(), json!(kind));
    if !kind.is_of_assembly() {
        let named = |a: &Value| a["part"].as_str().and_then(id_like);
        let mut there = model.part_ids();
        let only = there.next().filter(|_| there.next().is_none());
        let part = items
            .get(at)
            .and_then(named)
            .or_else(|| items.iter().find_map(named))
            .or_else(|| only.map(str::to_string));
        if part.is_none() {
            own.push("part".to_string());
        }
        line.insert("part".into(), json!(part.unwrap_or_else(|| "plate".into())));
    }
    let (known, usual) = usual(kind, &sent);
    line.extend(known.clone());
    line.extend(usual.clone());
    let given = sent
        .iter()
        .filter(|(name, _)| !line.contains_key(*name) || usual.contains_key(*name))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    let line = keep_right(line, &given, |fields| {
        serde_json::from_value::<Assertion>(Value::Object(fields.clone())).is_ok_and(|a| {
            a.measurable().is_ok() && a.min_mm.zip(a.max_mm).is_none_or(|(a, b)| a <= b)
        })
    });
    own.extend(left_of(&usual, &line));
    own.retain(|name| sent.get(name) != line.get(name));
    (Value::Object(line), own)
}

/// The id it has, or one like it that no other assertion has.
fn own_id(kind: AssertionKind, at: usize, items: &[Value]) -> String {
    let ids = ids_of(items, "id");
    own_spelling(&ids, at, &[]).unwrap_or_else(|| {
        let like = ids.get(at).copied().flatten().and_then(id_like);
        free_id(like.as_deref().unwrap_or(kind.name()), at + 1, |id| {
            ids.contains(&Some(id))
        })
    })
}

/// The fields that an assertion of `kind` is checked by: those that follow
/// from what `sent` gives, and a usual value for each other one it cannot do
/// without.
fn usual(
    kind: AssertionKind,
    sent: &Map<String, Value>,
) -> (Map<String, Value>, Map<String, Value>) {
    let usual = match kind {
        AssertionKind::Size => json!({ "axis": "X", "min_mm": 59.9, "max_mm": 60.1 }),
        AssertionKind::Hole => json!({ "feature": "holes" }),
        AssertionKind::Clearance => {
            json!({ "ref": "holes[a].wall", "to": "base.side[outline.south]", "min_mm": 3 })
        }
        AssertionKind::AxisDistance => json!({
            "ref": "holes[a].wall", "to": "holes[b].wall", "min_mm": 39.9, "max_mm": 40.1
        }),
        AssertionKind::Position => json!({ "axis": "X", "min_mm": 99.9, "max_mm": 100.1 }),
        AssertionKind::ChecksPass
        | AssertionKind::FitsTarget
        | AssertionKind::NoCollisions
        | AssertionKind::CanBeAssembled
        | AssertionKind::MovesFreely => Value::Null,
    };
    let mut usual = match usual {
        Value::Object(fields) => fields,
        _ => Map::new(),
    };
    let mut known = Map::new();
    let ranged = match kind {
        AssertionKind::Hole => is_plain(sent),
        AssertionKind::Size | AssertionKind::AxisDistance | AssertionKind::Position => true,
        _ => false,
    };
    if kind == AssertionKind::Hole && ranged {
        known.insert("hole_kind".into(), json!("plain"));
    }
    if ranged {
        known.extend(range(kind, sent));
    }
    // A range the call gives, if only one end of it, needs no usual one.
    if known.contains_key("min_mm") || known.contains_key("max_mm") {
        usual.retain(|name, _| name != "min_mm" && name != "max_mm");
    }
    (known, usual)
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
/// elsewhere.
fn range(kind: AssertionKind, sent: &Map<String, Value>) -> Map<String, Value> {
    let bound = |name: &str| sent.get(name).filter(|mm| mm.is_number()).cloned();
    let elsewhere = ["size", "value", "value_mm", "mm"]
        .iter()
        // The size of a part says nothing of where it stands.
        .filter(|name| kind != AssertionKind::Position || **name != "size")
        .find_map(|name| length(kind, sent.get(*name)?));
    let to_the_micron = |mm: f64| json!((mm * 1000.0).round() / 1000.0);
    let (min, max) = match (bound("min_mm"), bound("max_mm"), elsewhere) {
        (Some(min), Some(max), _) if min.as_f64() > max.as_f64() => (Some(max), Some(min)),
        (None, None, Some(mm)) => (
            Some(to_the_micron(mm - OFF_MM)),
            Some(to_the_micron(mm + OFF_MM)),
        ),
        (min, max, _) => (min, max),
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
    // A place may be at zero or on the negative side of an axis.
    if kind == AssertionKind::Position {
        return (mm.abs() < LONGEST_MM).then_some(mm);
    }
    let bearing = hole && mm >= SMALLEST_BEARING;
    (mm > OFF_MM && mm < LONGEST_MM && !bearing).then_some(mm)
}

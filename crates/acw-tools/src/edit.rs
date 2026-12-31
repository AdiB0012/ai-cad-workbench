//! `set_feature@1`: change an existing feature's inputs, suppress it or
//! move it (F-107). Hand edits and the agent's edits run the same code
//! (F-902).
//!
//! A part's graph stores a feature with plain field names and quantities as
//! strings: `"distance": "6 mm"` (Appendix B). Its add tool takes the same
//! inputs with the unit in each name, and a number or an expression as the
//! value: `"distance_mm": 6` (Appendix A, 2.1). `set` names add-tool
//! fields. The core turns the feature into its add tool's input, merges
//! `set` into it, and reads the result with the add tool, so every rule of
//! the add tool holds for an edit too (Appendix A: "Edits keep the rules").
//! A field set to null is left out, so it takes the add tool's default or
//! goes unused: a plain hole that becomes a heat insert drops its diameter
//! this way.
//!
//! Only the fields `set` names are written back. Everything else in the
//! graph stays as it was, including what the add tool cannot write, such
//! as a sketch's constraints.
//!
//! The rebuild gate then checks the edited part like any other change, so
//! an edit that breaks the part, or a move that puts a feature before one
//! it uses, is refused (F-104; Appendix B, section 6).

use acw_core::{ChangeSet, Dimension, Intent, ProjectState, carried, expr, interface};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::component;
use crate::core_executor::author;
use crate::drawing;
use crate::envelope::{FeatureAt, Outcome, Warning};
use crate::error::ToolError;
use crate::fit_feedback::{FIT_CORRECTION, keep_correction};
use crate::policy::Context;
use crate::references;
use crate::registry::{Tool, read_fields, read_input};
use crate::tools::set_feature::SetFeatureInput;
use crate::tools::split_joint::SplitJointInput;
use crate::tools::{
    AddExtrude, AddHole, add_alignment_pin, add_boolean, add_chamfer, add_component, add_dovetail,
    add_fillet, add_gear, add_import, add_loft, add_mirror, add_pattern, add_pin, add_revolve,
    add_shell, add_sketch, add_snap_fit, add_standard_part, add_sweep, add_text,
};

/// `move_after` this, and the feature moves to the start of the part.
pub const START: &str = "start";

/// The intent the add tool's input needs while it is read. The feature
/// keeps its own record (F-207); this text is never written.
const KEPT_INTENT: &str = "the feature's own intent record";

fn invalid(field: impl Into<String>, message: impl Into<String>) -> ToolError {
    ToolError::invalid(field, message)
}

/// Run `set_feature`: the change set and the feature to measure after the
/// rebuild. The caller's actor is the author of the edit's intent record.
/// `library` holds the components a feature can be set to (F-400).
pub fn set_feature(
    input: &SetFeatureInput,
    ctx: &Context,
    model: &ProjectState,
    library: &[component::Spec],
) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    let id = input.id.as_str();
    let mut graph = model
        .part(part)
        .cloned()
        .ok_or_else(|| invalid("part", format!("there is no part {part:?}")))?;
    let features = graph
        .get_mut("features")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| invalid("part", format!("part {part:?} has no feature list")))?;
    let index = position(features, id)
        .ok_or_else(|| invalid("id", format!("part {part:?} has no feature {id:?}")))?;

    if let Some(set) = &input.set {
        crate::traced::the_users_own(&features[index], ctx)?;
        let mut edited = apply_set(part, &features[index], set)?;
        if set.contains_key("at") {
            component::seated(&mut edited, features, model);
        }
        features[index] = edited;
    }
    if let Some(suppressed) = input.suppressed
        && let Some(feature) = features[index].as_object_mut()
    {
        // Appendix B leaves `suppressed` out when it is false.
        if suppressed {
            feature.insert("suppressed".into(), Value::Bool(true));
        } else {
            feature.remove("suppressed");
        }
    }
    if let Some(after) = &input.move_after {
        let feature = features.remove(index);
        let to = if after.as_str() == START {
            0
        } else {
            position(features, after.as_str())
                .map(|i| i + 1)
                .ok_or_else(|| {
                    invalid(
                        "move_after",
                        format!("part {part:?} has no feature {:?}", after.as_str()),
                    )
                })?
        };
        features.insert(to, feature);
    }

    // A component that stands by itself moves where it stands. Turned inside
    // its part, it would be a part to make, and nothing would hold it to its
    // space (F-407).
    if carried::carried(model, part).is_some() && carried::of_graph(part, &graph).is_none() {
        return Err(invalid(
            if input.set.is_some() {
                "set"
            } else {
                "suppressed"
            },
            format!(
                "{part} is a bought component that stands in the project by itself: move and \
                 turn it with place_part, by offset_mm and turn_deg; delete_part takes it out"
            ),
        ));
    }

    // A component named again is taken from the library as it is now.
    let named = input.set.as_ref().and_then(|set| set.get("component"));
    let named = named.and_then(Value::as_str);
    let sets_length = input.set.as_ref();
    if sets_length.is_some_and(|set| set.contains_key("length_mm"))
        && let Some(alone) = carried::of_graph(part, &graph)
        && let Some(length) = alone.length
    {
        let newest = library.iter().find(|spec| Some(spec.id.as_str()) == named);
        let spec = match newest {
            Some(spec) => Some(spec.clone()),
            None => component::pinned(model, alone.component)?,
        };
        if let Some(spec) = spec {
            component::long_enough(&spec, &Value::from(length), true, model)?;
        }
    }
    let mut change = ChangeSet::default().set_part(part, graph);
    if let Some(named) = named {
        change = component::taken(change, model, library, named)?;
    }
    change = references::without_unused(component::without_unused(change, model), model);
    if let Some(intent) = &input.intent {
        change = change.add_intent(
            &edit_record(model, part, id),
            Intent {
                part: Some(part.to_string()),
                feature: Some(id.to_string()),
                text: intent.as_str().to_string(),
                author: author(ctx.actor),
                // The command path stamps the time; a tool has no clock
                // (NF-09).
                at: String::new(),
            },
        );
    }
    // F-501: a hole by kind, a pin's hole or a dovetail's slot the edit
    // sizes from a default fit table is flagged, as when it was added.
    let mut warnings: Vec<Warning> = crate::add::fit_warning(model, part, id, &change, &[id])
        .into_iter()
        .chain(crate::add::tail_warnings(model, part, id, &change))
        .collect();
    let mut affected = vec![part.to_string()];
    if let Some(named) = named {
        let mut after = model.clone();
        if after.apply(&change).is_ok()
            && let Some(spec) = component::pinned(&after, named)?
        {
            warnings.extend(component::warnings(&spec, library, part, id));
            // The project holds one spec of a component, so other sizes
            // reach every part that has it.
            if model.component(named) != after.component(named) {
                for (other, feature) in component::places(&after, named) {
                    if other != part {
                        affected.push(other.to_string());
                    }
                    if (other, feature) != (part, id) {
                        warnings.extend(component::warnings(&spec, library, other, feature));
                    }
                }
            }
        }
    }
    Ok(Outcome {
        change: serde_json::to_value(&change).ok(),
        affected,
        measure_from: Some(FeatureAt {
            part: part.to_string(),
            feature: id.to_string(),
            whole_part: false,
            faces_only: false,
        }),
        warnings,
        ..Outcome::default()
    })
}

pub(crate) fn position(features: &[Value], id: &str) -> Option<usize> {
    features
        .iter()
        .position(|f| f.get("id").and_then(Value::as_str) == Some(id))
}

/// The id of the intent record for an edit of `part`'s feature `id`:
/// `edit.<part>.<feature>.<n>`, numbered after the records the model holds,
/// so the same edit of the same model gets the same id (NF-09). The
/// feature keeps the record of why it exists; each edit adds its reason.
pub(crate) fn edit_record(model: &ProjectState, part: &str, id: &str) -> String {
    let prefix = format!("edit.{part}.{id}.");
    let n = model
        .intents()
        .filter(|(key, _)| key.starts_with(&prefix))
        .count();
    format!("{prefix}{}", n + 1)
}

/// The feature after `set`: merged into the feature's inputs, read with the
/// add tool, and written back field by field.
pub(crate) fn apply_set(
    part: &str,
    feature: &Value,
    set: &Map<String, Value>,
) -> Result<Value, ToolError> {
    let kind = feature.get("type").and_then(Value::as_str).unwrap_or("");
    if set.contains_key("intent") {
        return Err(invalid(
            "set.intent",
            "the reason for an edit goes in intent, beside set; the feature keeps the \
             record of why it exists",
        ));
    }
    let mut merged = match to_input(feature) {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    merged.insert("part".into(), Value::String(part.to_string()));
    if let Some(id) = feature.get("id") {
        merged.insert("id".into(), id.clone());
    }
    merged.insert("intent".into(), Value::String(KEPT_INTENT.into()));
    for (key, value) in set {
        if value.is_null() {
            merged.remove(key);
        } else {
            merged.insert(key.clone(), value.clone());
        }
    }
    // Places of its own take a feature off its interface. A dovetail's are the
    // two ends of its run, instead of a place and a length.
    let run = |key: &&str| set.contains_key(*key);
    let runs = feature["type"] == "dovetail"
        && feature["at"].get("interface").is_some()
        && ["from_mm", "to_mm"].iter().any(run);
    if runs {
        for key in ["at", "length_mm"].iter().filter(|key| !run(key)) {
            merged.remove(*key);
        }
    }
    // What an interface places has no word in the add tools (F-118), so a
    // plain one stands in for it while they read the rest.
    if !runs && !set.contains_key("at") {
        follows(feature, set)?;
        stand_in(feature, &mut merged);
    }
    let shared = shared_outline(feature).filter(|_| !set.contains_key("entities"));
    merged.extend(shared.map(|plain| ("entities".into(), plain)));
    let read = read_as(kind, &Value::Object(merged)).map_err(|mut err| {
        // The add tool's input is the call's `set`; its rules are this
        // tool's rules.
        err.tool = None;
        if let Some(field) = err.field.take() {
            let top = field.split(['.', '[']).next().unwrap_or("");
            if top.is_empty() {
                // serde gives an unknown field no path; its name is in the
                // message.
                let unknown = err
                    .message
                    .strip_prefix("unknown field `")
                    .and_then(|rest| rest.split_once('`'))
                    .map(|(name, _)| name)
                    .filter(|name| set.contains_key(*name));
                err.field = Some(match unknown {
                    Some(name) => format!("set.{name}"),
                    None => "set".to_string(),
                });
            } else if set.contains_key(top) {
                err.field = Some(format!("set.{field}"));
            } else {
                err.message = format!(
                    "{} (the feature's current {top}, which set leaves as it is)",
                    err.message
                );
                err.field = Some(field);
            }
        }
        err
    })?;
    let mut out = feature.as_object().cloned().unwrap_or_default();
    if runs {
        out.remove("at");
        out.remove("length");
    }
    for key in set.keys() {
        let plain = plain_name(key);
        out.remove(plain);
        if let Some(value) = read.get(key) {
            out.insert(plain.to_string(), to_graph(key, value));
        }
    }
    if set.contains_key("entities")
        && let Some(entities) = out.get_mut("entities").and_then(Value::as_array_mut)
    {
        let was = feature["entities"].as_array();
        drawing::keep(entities, was.map_or(&[], Vec::as_slice), |i| {
            format!("set.entities[{i}]")
        })?;
    }
    // F-904: a correction is for the fit the print showed.
    keep_correction(feature, &mut out);
    Ok(Value::Object(out))
}

/// Refuse to change by itself what an interface gives `feature` for both
/// sides of its joint (F-118).
fn follows(feature: &Value, set: &Map<String, Value>) -> Result<(), ToolError> {
    let held = interface::held(feature);
    let other = |(key, value): &(&String, &Value)| {
        let field = plain_name(key);
        held.contains(&field) && feature.get(field) != Some(&to_graph(key, value))
    };
    let Some((key, _)) = set.iter().find(other) else {
        return Ok(());
    };
    let name = feature["at"]["interface"].as_str().unwrap_or_default();
    Err(invalid(
        format!("set.{key}"),
        format!(
            "{key} is the interface {name:?}'s to say, for this part and the one it meets: change \
             it there with set_interface"
        ),
    ))
}

/// Puts plain places into `inputs`, those of `feature`, for the ones an
/// interface gives it, as its add tool takes them.
fn stand_in(feature: &Value, inputs: &mut Map<String, Value>) {
    if feature["at"].get("interface").is_none() {
        return;
    }
    let mut point = json!({ "id": "p", "at_mm": [0.0, 0.0] });
    match feature["type"].as_str() {
        Some("dovetail") => {
            inputs.remove("at");
            inputs.remove("length_mm");
            inputs.insert("from_mm".into(), json!([0.0, 0.0]));
            inputs.insert("to_mm".into(), json!([1.0, 0.0]));
            return;
        }
        Some("snap_fit") => {
            inputs.insert("toward_deg".into(), json!(0.0));
        }
        Some("split_joint") => point["toward_deg"] = json!(0.0),
        _ => {}
    }
    inputs.insert("at".into(), json!([point]));
}

/// A plain shape for a sketch that draws an interface's outline.
fn shared_outline(feature: &Value) -> Option<Value> {
    let entities = feature["entities"].as_array()?;
    let shared = entities.iter().any(|e| e.get("outline").is_some());
    shared.then(|| json!([{ "id": "o", "circle": { "centre_mm": [0.0, 0.0], "d_mm": 1.0 } }]))
}

/// The feature types whose inputs `set` can change: every type of Appendix
/// B, 4.3. Each has an add tool, but a split part's joint, whose two ends
/// `add_joint` writes.
pub const SETTABLE: [&str; 22] = [
    "sketch",
    "extrude",
    "revolve",
    "loft",
    "sweep",
    "fillet",
    "chamfer",
    "shell",
    "boolean",
    "pattern",
    "mirror",
    "hole",
    "standard_part",
    "component",
    "import",
    "pin",
    "alignment_pin",
    "dovetail",
    "snap_fit",
    "split_joint",
    "text",
    "gear",
];

/// Read `input` with the add tool of a feature of type `kind`, and give it
/// back as the add tool writes it. A type without an add tool cannot be
/// changed by `set`; it can still be suppressed and moved.
fn read_as(kind: &str, input: &Value) -> Result<Value, ToolError> {
    fn written<I: Serialize>(typed: &I) -> Result<Value, ToolError> {
        serde_json::to_value(typed)
            .map_err(|e| ToolError::denied(format!("the edited input could not be written: {e}")))
    }
    fn read<T: Tool>(input: &Value) -> Result<Value, ToolError> {
        written(&read_input::<T>(input)?)
    }
    match kind {
        "sketch" => read::<add_sketch::AddSketch>(input),
        "extrude" => read::<AddExtrude>(input),
        "revolve" => read::<add_revolve::AddRevolve>(input),
        "loft" => read::<add_loft::AddLoft>(input),
        "sweep" => read::<add_sweep::AddSweep>(input),
        "boolean" => read::<add_boolean::AddBoolean>(input),
        "fillet" => read::<add_fillet::AddFillet>(input),
        "chamfer" => read::<add_chamfer::AddChamfer>(input),
        "shell" => read::<add_shell::AddShell>(input),
        "pattern" => read::<add_pattern::AddPattern>(input),
        "mirror" => read::<add_mirror::AddMirror>(input),
        "hole" => read::<AddHole>(input),
        "standard_part" => read::<add_standard_part::AddStandardPart>(input),
        "component" => read::<add_component::AddComponent>(input),
        "import" => read::<add_import::AddImport>(input),
        "pin" => read::<add_pin::AddPin>(input),
        "alignment_pin" => read::<add_alignment_pin::AddAlignmentPin>(input),
        "dovetail" => read::<add_dovetail::AddDovetail>(input),
        "snap_fit" => read::<add_snap_fit::AddSnapFit>(input),
        "text" => read::<add_text::AddText>(input),
        "gear" => read::<add_gear::AddGear>(input),
        "split_joint" => written(&read_fields::<SplitJointInput>(input, &[])?),
        other => Err(invalid(
            "set",
            format!(
                "set cannot change a {other}: no add tool writes one in this version; it \
                 can still be suppressed or moved"
            ),
        )),
    }
}

/// An add-tool field's name in the graph: without its unit.
pub(crate) fn plain_name(key: &str) -> &str {
    key.strip_suffix("_mm")
        .or_else(|| key.strip_suffix("_deg"))
        .unwrap_or(key)
}

/// Graph fields that hold a length, a point or a list of points, which the
/// add tools name with `_mm`.
const LENGTHS: [&str; 31] = [
    "across_corners",
    "across_flat",
    "across_flats",
    "backlash",
    "between_centres",
    "centre",
    "chord",
    "corner_radius",
    "d",
    "depth",
    "diameter",
    "distance",
    "distance2",
    "from",
    "height",
    "hinge",
    "leading_edge",
    "length",
    "module",
    "offset",
    "points",
    "radius",
    "spacing",
    "thickness",
    "through",
    "tip",
    "to",
    "trailing_edge",
    "undercut",
    "wall",
    "width",
];

/// Fields that hold a count, which has no unit in either form.
pub(crate) const COUNTS: [&str; 4] = ["count", "sides", "teeth", "diametral_pitch"];

/// A feature of the graph as its add tool's input: units into the names,
/// quantities into numbers or expressions. Fields the add tool does not
/// take are left out: the type, the intent id, the name, `suppressed`, a
/// sketch's constraints, a feature's own fit correction, the file it was
/// drawn over, the edge it traces, the lines a loft follows, the outlines of a
/// drawing, and `expect` on an axis along an edge.
pub fn to_input(feature: &Value) -> Value {
    let mut out = Map::new();
    if let Some(map) = feature.as_object() {
        for (key, value) in map {
            if matches!(
                key.as_str(),
                "type"
                    | "intent"
                    | "name"
                    | "suppressed"
                    | "constraints"
                    | "drawn_over"
                    | "traced"
                    | "guides"
                    | FIT_CORRECTION
            ) {
                continue;
            }
            let (name, value) = input_field(key, value);
            out.insert(name, value);
        }
    }
    // The add tools name every component alike, in the part or by itself.
    if let Some(at) = out.get_mut("at").and_then(Value::as_object_mut)
        && let Some(place) = at.remove("placed")
    {
        at.insert("component".into(), place);
    }
    Value::Object(out)
}

/// The value at `path` in a feature's inputs, as `make_parameter` and the
/// window name it: `distance_mm`, `on.offset_mm`, or
/// `entities[outline].rect.length_mm`. An entry of a list goes by its id, and
/// a coordinate of a point by its place.
pub fn field_at<'v>(inputs: &'v Value, path: &str) -> Option<&'v Value> {
    path.split('.').try_fold(inputs, |value, step| {
        let mut keys = step.split('[');
        let value = value.get(keys.next()?)?;
        keys.try_fold(value, |value, key| {
            let key = key.strip_suffix(']')?;
            let list = value.as_array()?;
            let by_id = |item: &&Value| item.get("id").and_then(Value::as_str) == Some(key);
            list.iter()
                .find(by_id)
                .or_else(|| list.get(key.parse::<usize>().ok()?))
        })
    })
}

/// The value at `path` of a feature of the graph, as [`field_at`] names it,
/// or its own fit correction, which is no input.
pub(crate) fn value_at(feature: &Value, path: &str) -> Option<Value> {
    if path == FIT_CORRECTION {
        return feature.get(path).cloned();
    }
    field_at(&to_input(feature), path).cloned()
}

fn input_field(key: &str, value: &Value) -> (String, Value) {
    let point = |v: &Value| v.as_array().is_some_and(|a| a.iter().all(Value::is_string));
    if LENGTHS.contains(&key) || (key == "at" && point(value)) {
        return (format!("{key}_mm"), input_quantity(value, "mm"));
    }
    if matches!(
        key,
        "angle" | "end_angle" | "pressure_angle" | "start_angle" | "toward" | "turn"
    ) {
        return (format!("{key}_deg"), input_quantity(value, "deg"));
    }
    if COUNTS.contains(&key) {
        return (key.to_string(), input_quantity(value, ""));
    }
    let value = match value {
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, v) in map {
                // An axis along an edge carries `expect` in the graph only.
                if k == "expect" && matches!(key, "axis" | "direction") {
                    continue;
                }
                if key == "drawing" && drawing::OWN.contains(&k.as_str()) {
                    continue;
                }
                let (name, v) = input_field(k, v);
                out.insert(name, v);
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| match item {
                    Value::Object(_) => input_field("", item).1,
                    other => other.clone(),
                })
                .collect(),
        ),
        other => other.clone(),
    };
    (key.to_string(), value)
}

/// A graph quantity as an input value: a plain number in the field's unit
/// when the text is one, else an expression. `through` stays a word.
pub(crate) fn input_quantity(value: &Value, unit: &str) -> Value {
    match value {
        Value::String(text) if text == "through" => value.clone(),
        Value::String(text) => {
            let number = if unit.is_empty() {
                text.trim().parse::<f64>().ok()
            } else {
                text.trim()
                    .strip_suffix(unit)
                    .and_then(|n| n.trim().parse::<f64>().ok())
            };
            match number {
                Some(n) if n.is_finite() => serde_json::json!(n),
                _ => serde_json::json!({ "expr": text }),
            }
        }
        Value::Array(items) => {
            Value::Array(items.iter().map(|v| input_quantity(v, unit)).collect())
        }
        other => other.clone(),
    }
}

/// An add-tool value as the graph stores it under `key`: units out of the
/// names, numbers into quantities with their unit, expressions as text.
pub fn to_graph(key: &str, value: &Value) -> Value {
    if key.ends_with("_mm") {
        return graph_quantity(value, Dimension::LENGTH);
    }
    if key.ends_with("_deg") {
        return graph_quantity(value, Dimension::ANGLE);
    }
    if COUNTS.contains(&key) {
        return match value {
            Value::Object(map) => map.get("expr").cloned().unwrap_or(Value::Null),
            other => other.clone(),
        };
    }
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (plain_name(k).to_string(), to_graph(k, v)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(|v| to_graph("", v)).collect()),
        other => other.clone(),
    }
}

/// A length or an angle as the graph stores it. A plain number is in the
/// field's unit, also as an expression such as `30 / 4` (F-107).
fn graph_quantity(value: &Value, dimension: Dimension) -> Value {
    match value {
        Value::Number(n) => match n.as_f64() {
            Some(n) => Value::String(format!("{n} {}", dimension.unit_symbol())),
            None => value.clone(),
        },
        Value::Object(map) => match map.get("expr") {
            Some(Value::String(text)) => {
                Value::String(expr::with_unit(text, dimension).unwrap_or_else(|| text.clone()))
            }
            other => other.cloned().unwrap_or(Value::Null),
        },
        Value::Array(items) => {
            Value::Array(items.iter().map(|v| graph_quantity(v, dimension)).collect())
        }
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_settable_kind_can_be_read() {
        let no_tool = |kind: &str| {
            read_as(kind, &json!({}))
                .err()
                .is_some_and(|e| e.message.contains("no add tool"))
        };
        for kind in SETTABLE {
            assert!(!no_tool(kind), "{kind}");
        }
        assert!(no_tool("spline"));
    }

    #[test]
    fn quantities_cross_with_their_units() {
        let extrude = json!({ "type": "extrude", "id": "base", "intent": "i-1",
            "profile": "outline", "distance": "6 mm", "operation": "new" });
        assert_eq!(
            to_input(&extrude),
            json!({ "id": "base", "profile": "outline", "distance_mm": 6.0, "operation": "new" })
        );
        let expr = json!({ "type": "extrude", "id": "b", "intent": "i", "profile": "s",
            "distance": "plate_t + 1 mm", "operation": "add" });
        assert_eq!(
            to_input(&expr)["distance_mm"],
            json!({ "expr": "plate_t + 1 mm" })
        );
        assert_eq!(to_graph("distance_mm", &json!(6)), json!("6 mm"));
        assert_eq!(to_graph("distance_mm", &json!(3.5)), json!("3.5 mm"));
        assert_eq!(to_graph("angle_deg", &json!(90)), json!("90 deg"));
        assert_eq!(
            to_graph("distance_mm", &json!({ "expr": "30 / 4" })),
            json!("(30 / 4) * 1 mm")
        );
        assert_eq!(
            to_graph(
                "at_mm",
                &json!([{ "expr": "-5" }, { "expr": "plate_t / 2" }])
            ),
            json!(["-5 mm", "plate_t / 2"])
        );
        assert_eq!(
            to_graph("distance_mm", &json!({ "expr": "plate_t" })),
            json!("plate_t")
        );
    }

    #[test]
    fn points_and_nested_fields_cross_too() {
        let sketch = json!({ "type": "sketch", "id": "s", "intent": "i",
            "on": { "plane": "XY", "offset": "2 mm" },
            "entities": [
                { "id": "e", "line": { "from": ["0 mm", "0 mm"], "to": ["w", "0 mm"] } },
                { "id": "c", "circle": { "centre": ["1 mm", "2 mm"], "d": "boss_d" } },
                { "id": "p", "point": { "at": ["3 mm", "4 mm"] } }
            ],
            "constraints": [{ "horizontal": "e" }] });
        let input = to_input(&sketch);
        assert_eq!(
            input,
            json!({ "id": "s", "on": { "plane": "XY", "offset_mm": 2.0 },
                "entities": [
                    { "id": "e", "line": { "from_mm": [0.0, 0.0], "to_mm": [{ "expr": "w" }, 0.0] } },
                    { "id": "c", "circle": { "centre_mm": [1.0, 2.0], "d_mm": { "expr": "boss_d" } } },
                    { "id": "p", "point": { "at_mm": [3.0, 4.0] } }
                ] })
        );
        assert_eq!(
            to_graph("entities", &input["entities"]),
            json!([
                { "id": "e", "line": { "from": ["0 mm", "0 mm"], "to": ["w", "0 mm"] } },
                { "id": "c", "circle": { "centre": ["1 mm", "2 mm"], "d": "boss_d" } },
                { "id": "p", "point": { "at": ["3 mm", "4 mm"] } }
            ])
        );
        let shapes = json!([
            { "id": "r", "rect": { "centre": ["0 mm", "0 mm"], "length": "plate_l",
                                   "width": "40 mm", "corner_radius": "5 mm",
                                   "angle": "30 deg" } },
            { "id": "s", "slot": { "centre": ["0 mm", "0 mm"], "between_centres": "8 mm",
                                   "width": "3.4 mm" } },
            { "id": "b", "slot": { "from": ["0 mm", "25 mm"], "to": ["reach", "0 mm"],
                                   "width": "6 mm" } },
            { "id": "p", "polygon": { "centre": ["0 mm", "0 mm"], "sides": "n",
                                      "across_flats": "5.5 mm" } },
            { "id": "q", "polygon": { "centre": ["0 mm", "0 mm"], "sides": 3,
                                      "across_corners": "9 mm" } }
        ]);
        let input = to_input(&json!({ "entities": shapes }));
        assert_eq!(
            input["entities"],
            json!([
                { "id": "r", "rect": { "centre_mm": [0.0, 0.0], "length_mm": { "expr": "plate_l" },
                                       "width_mm": 40.0, "corner_radius_mm": 5.0,
                                       "angle_deg": 30.0 } },
                { "id": "s", "slot": { "centre_mm": [0.0, 0.0], "between_centres_mm": 8.0,
                                       "width_mm": 3.4 } },
                { "id": "b", "slot": { "from_mm": [0.0, 25.0], "to_mm": [{ "expr": "reach" }, 0.0],
                                       "width_mm": 6.0 } },
                { "id": "p", "polygon": { "centre_mm": [0.0, 0.0], "sides": { "expr": "n" },
                                          "across_flats_mm": 5.5 } },
                { "id": "q", "polygon": { "centre_mm": [0.0, 0.0], "sides": 3,
                                          "across_corners_mm": 9.0 } }
            ])
        );
        assert_eq!(to_graph("entities", &input["entities"]), shapes);
        let hole = json!({ "type": "hole", "id": "h", "intent": "i", "kind": "plain",
            "on": { "face": "top" }, "at": [{ "id": "a", "at": ["5 mm", "6 mm"] }],
            "diameter": "3 mm", "depth": "through" });
        assert_eq!(
            to_input(&hole),
            json!({ "id": "h", "kind": "plain", "on": { "face": "top" },
                "at": [{ "id": "a", "at_mm": [5.0, 6.0] }],
                "diameter_mm": 3.0, "depth_mm": "through" })
        );
        let pattern = json!({ "type": "pattern", "id": "p", "intent": "i", "features": ["h"],
            "polar": { "axis": { "edge": ["a.end", "b.side"], "expect": "one" },
                       "count": "n", "angle": "180 deg" } });
        assert_eq!(
            to_input(&pattern)["polar"],
            json!({ "axis": { "edge": ["a.end", "b.side"] },
                    "count": { "expr": "n" }, "angle_deg": 180.0 })
        );
        assert_eq!(
            to_graph(
                "polar",
                &json!({ "axis": { "axis": "Z" }, "count": 4, "angle_deg": 90 })
            ),
            json!({ "axis": { "axis": "Z" }, "count": 4, "angle": "90 deg" })
        );
    }
}

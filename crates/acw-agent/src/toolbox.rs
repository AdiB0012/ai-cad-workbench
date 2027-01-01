//! The tool list each phase offers the model (docs/architecture.md, "Agent
//! phases"): the tool list enforces the phases. Clarify and Plan offer only
//! what leaves the model as it is, the `read` tools and the exports, and
//! Plan none to ask the user again; Act adds the rest; no model sees a
//! `never_ai` tool.
//!
//! The lists are the largest part of a request that never changes, so they
//! decide how small a model's window can be (F-307). Each tool goes in a
//! short form ([`shortened`]). A build in a small window gets the tools its
//! plan names, and reaches the rest through [`USE_TOOL`] ([`for_plan`]).

use std::sync::LazyLock;

use acw_gateway::{Reply, Stop, ToolCall, ToolDef};
use acw_tools::spec::Effect;
use acw_tools::{Context, Phase, Registry, ToolError, catalogue};
use serde_json::{Map, Value, json};

use crate::{SUBMIT_PLAN, context, tool_name};

/// The tool lists of this build, made once from the registry.
struct Toolbox {
    clarify: Vec<ToolDef>,
    plan: Vec<ToolDef>,
    act: Vec<ToolDef>,
    /// The tools of `act` that only read, but [`SELDOM`].
    reading: Vec<String>,
}

static TOOLBOX: LazyLock<Toolbox> = LazyLock::new(|| {
    let registry = Registry::new();
    let mut catalogue = catalogue::generate(&registry);
    say_once(&mut catalogue);
    let offered = |phase: Phase| -> Vec<ToolDef> {
        registry
            .offered(&Context::agent(phase))
            .into_iter()
            .map(|spec| {
                let mut input_schema = catalogue::inlined_input(&catalogue, &spec.id())
                    .map_or_else(|| json!({ "type": "object" }), shortened);
                say_once_of_fields(&mut input_schema);
                match spec.name {
                    EDIT_SKETCH => entities_as_added(&mut input_schema),
                    ADD_SKETCH => without_drawings(&mut input_schema),
                    SET_MOVING_JOINT => both_spots_alike(&mut input_schema),
                    SPLIT_PART => without_the_joints_own(&mut input_schema),
                    SUGGEST_MATERIAL => without_the_pickers_own(&mut input_schema),
                    _ => {}
                }
                ToolDef {
                    // Providers take names without the version; a call by
                    // name runs the tool's latest version, the one offered
                    // here.
                    name: spec.name.to_string(),
                    description: without_references(spec.summary),
                    input_schema,
                }
            })
            .collect()
    };
    Toolbox {
        clarify: offered(Phase::Clarify),
        plan: offered(Phase::Plan),
        act: offered(Phase::Act),
        reading: registry
            .offered(&Context::agent(Phase::Act))
            .into_iter()
            .filter(|spec| spec.effect == Effect::Read && !SELDOM.contains(&spec.name))
            .map(|spec| spec.name.to_string())
            .collect(),
    }
});

/// The tools that only read and that a build seldom asks: why a number is
/// what it is (F-208), the ready-made parts and the filament that suits a
/// part, which its plan has picked already (ACW-150, F-502), and the joints
/// that fit a cut (F-507). A build in a small window reaches them through
/// [`USE_TOOL`], or has them when its plan names them or [`ASKED_FIRST`] does.
/// In Clarify and Plan, a small window does without the first three, and one
/// too small for a build without the filament too.
pub(crate) const SELDOM: [&str; 5] = [
    "explain_value",
    "get_fit",
    "find_ready_parts",
    SUGGEST_MATERIAL,
    SUGGEST_JOINTS,
];

/// A tool that says to ask another first, and that other. A plan that names
/// the one brings both, also when it does not name what only reads.
const ASKED_FIRST: [(&str, &str); 1] = [("add_joint", SUGGEST_JOINTS)];

/// The tools every build has besides those that read: they repair what is
/// there, and start a part.
const ALWAYS: [&str; 7] = [
    "set_feature",
    EDIT_SKETCH,
    "set_parameter",
    "delete_feature",
    "create_part",
    ADD_SKETCH,
    "add_extrude",
];

/// What a build gets besides [`ALWAYS`] when its plan names no tools, as an
/// older plan or a small model's may.
const USUAL: [&str; 3] = ["add_hole", "add_fillet", "add_chamfer"];

const ADD_SKETCH: &str = "add_sketch";
const EDIT_SKETCH: &str = "edit_sketch";
const SET_MOVING_JOINT: &str = "set_moving_joint";
pub(crate) const SUGGEST_MATERIAL: &str = "suggest_material";
const SUGGEST_JOINTS: &str = "suggest_joints";
const SPLIT_PART: &str = "split_part";

/// The tool that reaches the tools a build's list leaves out. It is the
/// assistant's own: the registry does not know it, and [`unwrapped`] puts
/// the call it stands for in its place before anything runs.
pub const USE_TOOL: &str = "use_tool";

/// The definitions the instructions explain once for every tool
/// ([`crate::SYSTEM`]): an id, a face's name, an intent, and a number that
/// may be an expression.
const SAID_ONCE: [&str; 9] = [
    "id",
    "face_name",
    "intent",
    "length_mm",
    "positive_length_mm",
    "angle_deg",
    "positive_angle_deg",
    "count",
    "sides",
];

/// What the instructions say once too, of fields that no shared definition
/// holds: where the points of a hole or an interface lie and what their ids are
/// for, and that the faces of a joint lie flat at the cut.
const SAID_OF_FIELDS: [&str; 2] = ["A point in the plane's frame.", "Its flat face at the cut."];

/// Takes out of the shared definitions what the instructions say once for
/// all of them (F-307): what an id, a face's name and an intent look like,
/// and that a number may be an expression. The limits of a number stay. What
/// a base plane or an axis is and how a solid meets the body, their names say,
/// and what a line, an arc and a circle take, their fields.
fn say_once(catalogue: &mut Value) {
    let Some(defs) = catalogue["$defs"].as_object_mut() else {
        return;
    };
    for name in SAID_ONCE {
        if let Some(def) = defs.get_mut(name).and_then(Value::as_object_mut) {
            for keyword in ["description", "pattern", "minLength", "maxLength"] {
                def.remove(keyword);
            }
        }
    }
    for (name, field) in [("plane_ref", "plane"), ("axis_ref", "axis")] {
        if let Some(Value::Object(base)) = defs
            .get_mut(name)
            .and_then(|def| def.pointer_mut("/oneOf/0"))
        {
            base.remove("description");
            if let Some(Value::Object(names)) = base
                .get_mut("properties")
                .and_then(|fields| fields.get_mut(field))
            {
                names.remove("description");
            }
        }
    }
    for name in ["face_ref", "operation"] {
        if let Some(Value::Object(def)) = defs.get_mut(name) {
            def.remove("description");
        }
    }
    for way in ["1", "2"] {
        if let Some(Value::Object(axis)) = defs
            .get_mut("axis_ref")
            .and_then(|def| def.pointer_mut(&format!("/oneOf/{way}")))
        {
            axis.remove("description");
        }
    }
    for name in ["line", "arc", "circle"] {
        if let Some(Value::Object(curve)) = defs
            .get_mut("entity")
            .and_then(|def| def.pointer_mut(&format!("/properties/{name}")))
        {
            curve.remove("description");
        }
    }
    for name in ["face_ref", "named_edge_ref"] {
        if let Some(Value::Object(expect)) = defs
            .get_mut(name)
            .and_then(|def| def.pointer_mut("/properties/expect"))
        {
            expect.remove("description");
            if let Some(options) = expect.get_mut("oneOf").and_then(Value::as_array_mut) {
                for option in options.iter_mut().filter_map(Value::as_object_mut) {
                    option.remove("description");
                }
            }
        }
    }
}

/// Takes out what the instructions say of a tool's own fields
/// ([`SAID_OF_FIELDS`]).
fn say_once_of_fields(schema: &mut Value) {
    match schema {
        Value::Object(map) => {
            let said = map
                .get("description")
                .and_then(Value::as_str)
                .is_some_and(|text| SAID_OF_FIELDS.iter().any(|said| text.starts_with(said)));
            if said {
                map.remove("description");
            }
            map.values_mut().for_each(say_once_of_fields);
        }
        Value::Array(items) => items.iter_mut().for_each(say_once_of_fields),
        _ => {}
    }
}

/// `split_part` lists the kinds of joint that `add_joint` lists, and the side
/// of one as the window asks for it: a model leaves that to the app. So it
/// does the cuts through a part of the part alone, which the window draws.
fn without_the_joints_own(schema: &mut Value) {
    let fields = schema.pointer_mut("/properties/cuts/items/properties");
    let Some(fields) = fields.and_then(Value::as_object_mut) else {
        return;
    };
    for own in ["within", "flip"] {
        fields.remove(own);
    }
    for (name, said) in [
        ("joint", "A kind of add_joint. Default: one that fits."),
        (
            "count",
            "Of a `joint` given: how many screws, pins or keys.",
        ),
        ("screw", "Of a flange. Default: M3."),
    ] {
        if let Some(field) = fields.get_mut(name).and_then(Value::as_object_mut) {
            field.remove("enum");
            field.insert("description".into(), json!(said));
        }
    }
}

/// How long a text or a list may be before its limit is left out of what the
/// model reads.
const FAR: u64 = 50;

/// `edit_sketch` takes an entity as `add_sketch` does, and every list with
/// one holds the other, so its shapes are not listed twice. A drawing it takes
/// alone.
fn entities_as_added(schema: &mut Value) {
    if let Some(items) = schema.pointer_mut("/properties/upsert/items") {
        let said = "As add_sketch takes it, or a drawing's centre_mm, width_mm, angle_deg.";
        *items = json!({ "type": "object", "description": said });
    }
}

/// Only the user brings a drawing into a sketch (F-701), so `add_sketch` does
/// not list one for a model.
fn without_drawings(schema: &mut Value) {
    let shapes = schema.pointer_mut("/properties/entities/items/properties");
    if let Some(shapes) = shapes.and_then(Value::as_object_mut) {
        shapes.remove("drawing");
    }
}

/// A moving joint's `on_at` takes what its `at` beside it does, so the ways to
/// name a spot are not listed twice.
fn both_spots_alike(schema: &mut Value) {
    if let Some(spot) = schema.pointer_mut("/properties/on_at") {
        let said = "As `at`, on the part of `on`: the joint brings both spots together.";
        *spot = json!({ "type": "object", "description": said });
    }
}

/// The target picker asks `suggest_material` for the printer and the nozzle
/// picked in it, before they are set. A model asks for a part, whose target
/// says both, so it does not read these fields.
fn without_the_pickers_own(schema: &mut Value) {
    if let Some(Value::Object(fields)) = schema.get_mut("properties") {
        for own in ["printer", "nozzle_mm", "nozzle_material"] {
            fields.remove(own);
        }
    }
}

/// The plan of a small window has no fields for the components it builds
/// around and for their spaces (F-404, F-407): a layout of several takes more
/// than such a window holds. Its steps can still place one, and Verify and
/// `check_collisions` find what does not fit.
pub(crate) fn without_layout(tools: &mut [ToolDef]) {
    let plan = tools.iter_mut().find(|tool| tool.name == SUBMIT_PLAN);
    let fields = plan.and_then(|plan| plan.input_schema.get_mut("properties"));
    if let Some(Value::Object(fields)) = fields {
        fields.remove("components");
        fields.remove("spaces");
    }
}

/// The plan without its list of stages (F-215): where the user picked
/// Assistant, in a window too small for a run, and in a stage itself.
pub(crate) fn without_stages(tools: &mut [ToolDef]) {
    let plan = tools.iter_mut().find(|tool| tool.name == SUBMIT_PLAN);
    let fields = plan.and_then(|plan| plan.input_schema.get_mut("properties"));
    if let Some(Value::Object(fields)) = fields {
        fields.remove("stages");
    }
}

/// A tool's input schema as the model reads it, shorter than the catalogue's
/// (F-307). The registry checks every call against the whole schema, and its
/// refusal names the field and what it takes.
///
/// - A number that may be an expression is one type with the number's
///   limits, `["number", "object"]`: the instructions say what the object
///   looks like. A sketch's entities take one some twenty times.
/// - A choice between named values is an `enum`, with what each one means in
///   the description.
/// - What a model does not need to know to fill in a field is left out: that
///   no other field is allowed, a number's storage format, that a text or a
///   list is not empty, the pattern of a word its description shows, and a
///   limit so high ([`FAR`]) that a call seldom gets there.
/// - A list with a fixed number of items, such as a point's, says that number
///   once, and a size does not say that it is above zero.
/// - A choice between ways to give a thing names the fields each way takes,
///   not those it rules out.
/// - A description is one line, without the documents it points to
///   ([`without_references`]).
fn shortened(schema: Value) -> Value {
    let Value::Object(map) = schema else {
        return schema;
    };
    let fixed = map.get("minItems").cloned();
    let mut out = Map::new();
    for (key, value) in map {
        let value = match (key.as_str(), value) {
            ("maxItems", most) if fixed.as_ref() == Some(&most) => continue,
            ("exclusiveMinimum", none) if none.as_f64() == Some(0.0) => continue,
            ("properties", Value::Object(fields))
                if !fields.is_empty() && fields.values().all(|field| *field == false) =>
            {
                continue;
            }
            // The input's fields by name: a field may be called `format`.
            ("properties", Value::Object(fields)) => Value::Object(
                fields
                    .into_iter()
                    .map(|(name, field)| (name, shortened(field)))
                    .collect(),
            ),
            ("additionalProperties", Value::Bool(false))
            | ("format" | "minLength" | "pattern", _) => continue,
            ("minItems", Value::Number(one)) if one.as_u64() == Some(1) => continue,
            ("maxLength" | "maxItems", Value::Number(most))
                if most.as_u64().is_some_and(|most| most >= FAR) =>
            {
                continue;
            }
            ("description", Value::String(text)) => {
                let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
                Value::String(without_references(&line))
            }
            // A field that may be left out allows null there; the registry
            // takes it left out, never null.
            ("enum", Value::Array(mut values)) => {
                values.retain(|v| !v.is_null());
                Value::Array(values)
            }
            ("required" | "const", kept) => kept,
            (_, Value::Array(items)) => Value::Array(items.into_iter().map(shortened).collect()),
            (_, value) => shortened(value),
        };
        out.insert(key, value);
    }
    if let Some(Value::Array(options)) = out.remove("oneOf") {
        if let Some(number) = number_or_expression(&options) {
            for (key, value) in number {
                out.entry(key).or_insert(value);
            }
        } else if let Some((names, meanings)) = named_values(&options) {
            let said = out.get("description").and_then(Value::as_str).unwrap_or("");
            let text = [said, meanings.as_str()].join(" ").trim().to_string();
            if !text.is_empty() {
                out.insert("description".into(), Value::String(text));
            }
            out.insert("enum".into(), names);
            out.insert("type".into(), json!("string"));
        } else {
            out.insert("oneOf".into(), Value::Array(options));
        }
    }
    Value::Object(out)
}

/// The keywords of a choice between a number and `{"expr": "..."}`, as one
/// type of either; `None` for any other choice.
fn number_or_expression(options: &[Value]) -> Option<Map<String, Value>> {
    let expression = |option: &Value| {
        option["properties"]
            .as_object()
            .is_some_and(|fields| fields.len() == 1 && fields.contains_key("expr"))
    };
    let [number, other] = options else {
        return None;
    };
    if !expression(other) {
        return None;
    }
    let mut number = number.as_object()?.clone();
    let kind = number.get("type")?.clone();
    number.insert("type".into(), json!([kind, "object"]));
    Some(number)
}

/// The values of a choice between constants, and what each one means in one
/// line; `None` for any other choice.
fn named_values(options: &[Value]) -> Option<(Value, String)> {
    let mut names = Vec::new();
    let mut meanings = Vec::new();
    for option in options {
        let values: Vec<Value> = match (option.get("const"), option.get("enum")) {
            (Some(value), _) => vec![value.clone()],
            (None, Some(Value::Array(values))) => values.clone(),
            _ => return None,
        };
        if let Some(text) = option["description"].as_str() {
            for value in &values {
                meanings.push(format!("{}: {text}", value.as_str()?));
            }
        }
        names.extend(values);
    }
    Some((Value::Array(names), meanings.join(" ")))
}

/// `text` without the places in the app's documents it names in brackets,
/// such as `(Appendix B, 5.1)` or `(F-106)`: the model cannot open them.
fn without_references(text: &str) -> String {
    let reference = |inside: &str| {
        inside.starts_with("Appendix ")
            || ["F-", "NF-", "AD-"].iter().any(|id| {
                inside
                    .strip_prefix(id)
                    .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
            })
    };
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('(') {
        let Some((inside, after)) = after.split_once(')') else {
            break;
        };
        if reference(inside) {
            out.push_str(before.trim_end());
        } else {
            out.push_str(&rest[..rest.len() - after.len()]);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Every tool `phase` has, in name order, so the list is the same for every
/// request of the phase (architecture, "Context builder").
pub fn offered(phase: Phase) -> Vec<ToolDef> {
    let toolbox = &*TOOLBOX;
    match phase {
        Phase::Clarify => toolbox.clarify.clone(),
        Phase::Plan => toolbox.plan.clone(),
        Phase::Act => toolbox.act.clone(),
    }
}

/// The tools a build gets when all of them would fill too much of its
/// model's window (F-307): those that read, those of [`ALWAYS`], then the
/// ones the plan names, in its order and each with what it asks first
/// ([`ASKED_FIRST`]), as long as the list stays within `room` tokens, and
/// [`USE_TOOL`] for the rest. The short list has its tools in name order, too.
pub fn for_plan(planned: &[&str], room: u64) -> Vec<ToolDef> {
    let toolbox = &*TOOLBOX;
    let planned = if planned.is_empty() {
        &USUAL[..]
    } else {
        planned
    };
    let mut list: Vec<ToolDef> = toolbox
        .act
        .iter()
        .filter(|t| toolbox.reading.contains(&t.name) || ALWAYS.contains(&t.name.as_str()))
        .cloned()
        .collect();
    // The list of names in `use_tool` only gets shorter from here on.
    let mut taken =
        list.iter().map(context::tool_tokens).sum::<u64>() + context::tool_tokens(&use_tool(&list));
    let with_first = planned.iter().flat_map(|name| {
        let first = ASKED_FIRST.iter().filter(move |(tool, _)| tool == name);
        [*name].into_iter().chain(first.map(|(_, first)| *first))
    });
    for name in with_first {
        let Some(tool) = toolbox.act.iter().find(|t| t.name == name) else {
            continue;
        };
        let tokens = context::tool_tokens(tool);
        if list.iter().all(|t| t.name != tool.name) && taken + tokens <= room {
            taken += tokens;
            list.push(tool.clone());
        }
    }
    if list.len() < toolbox.act.len() {
        list.push(use_tool(&list));
    }
    list.sort_by(|a, b| a.name.cmp(&b.name));
    list
}

/// [`USE_TOOL`] for the tools of Act that `list` leaves out.
fn use_tool(list: &[ToolDef]) -> ToolDef {
    let rest: Vec<&str> = TOOLBOX
        .act
        .iter()
        .map(|t| t.name.as_str())
        .filter(|name| list.iter().all(|t| t.name != *name))
        .collect();
    ToolDef {
        name: USE_TOOL.into(),
        description: "Reaches a tool that is not in this list. `tool` alone answers what it does \
                      and takes; with `input` it runs."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "tool": { "type": "string", "enum": rest },
                "input": { "type": "object", "description": "What it takes." }
            },
            "required": ["tool"]
        }),
    }
}

/// The tool of Act a call names, with or without its version.
fn act_tool(name: &str) -> Option<&'static ToolDef> {
    TOOLBOX.act.iter().find(|t| t.name == tool_name(name))
}

/// The tools that run once `reply` has ended, in order, by the names its
/// calls show with then. None of a reply that was cut off runs.
pub fn called(reply: &Reply) -> Vec<String> {
    if reply.stop == Stop::MaxTokens {
        return Vec::new();
    }
    let calls = reply.calls().cloned().map(unwrapped);
    calls.map(|call| call.name).collect()
}

/// The call a [`USE_TOOL`] call stands for, under the same id: the gate, the
/// user's click, the action log and the window then see the tool itself.
/// Every other call stays as it is, and so does one that runs nothing
/// ([`described`]).
pub fn unwrapped(call: ToolCall) -> ToolCall {
    if call.name != USE_TOOL {
        return call;
    }
    match (call.input["tool"].as_str(), wanted(&call.input)) {
        (Some(tool), Wanted::Runs(input)) => ToolCall {
            id: call.id,
            name: tool.to_string(),
            input,
        },
        _ => call,
    }
}

/// What a [`USE_TOOL`] call wants of the tool it names.
enum Wanted {
    /// To run it with this input.
    Runs(Value),
    /// To know what it does and takes.
    Asks,
    /// Its input cannot be read; why, and the field at fault.
    Unreadable(String, String),
}

/// Reads the input of a [`USE_TOOL`] call. An input that cannot be read is
/// an error and not a question, or the model would take the answer to the
/// question for a call that worked.
fn wanted(call: &Value) -> Wanted {
    let beside = call.as_object().and_then(|fields| {
        fields
            .keys()
            .find(|k| !["tool", "input"].contains(&k.as_str()))
    });
    if let Some(field) = beside {
        let why = "nothing ran: the fields the tool takes go inside `input`, not beside it";
        return Wanted::Unreadable(field.clone(), why.into());
    }
    let input = match &call["input"] {
        // Some models write an object in an object as text.
        Value::String(text) => match serde_json::from_str(text) {
            Ok(input) => input,
            Err(e) => {
                let why = format!("nothing ran: the text is no JSON object ({e})");
                return Wanted::Unreadable("input".into(), why);
            }
        },
        input => input.clone(),
    };
    match &input {
        Value::Null => Wanted::Asks,
        // An empty input asks, too, unless the tool can run on it.
        Value::Object(fields)
            if fields.is_empty()
                && call["tool"]
                    .as_str()
                    .and_then(act_tool)
                    .is_some_and(|t| t.input_schema.get("required").is_some()) =>
        {
            Wanted::Asks
        }
        Value::Object(_) => Wanted::Runs(input),
        _ => Wanted::Unreadable("input".into(), "nothing ran: it takes a JSON object".into()),
    }
}

/// The envelope of a [`USE_TOOL`] call that runs nothing. One that asks gets
/// what the tool does and its input's schema, as the tool list would have
/// them; only tools a build may call are described. One whose input cannot
/// be read gets an error that says why.
pub fn described(call: &ToolCall) -> Value {
    let name = call.input["tool"].as_str().unwrap_or_default();
    let Some(tool) = act_tool(name) else {
        let error = ToolError::invalid("tool", format!("there is no tool {name:?} to use"));
        return json!({ "ok": false, "error": error });
    };
    if let Wanted::Unreadable(field, why) = wanted(&call.input) {
        return json!({ "ok": false, "error": ToolError::invalid(&field, why) });
    }
    json!({
        "ok": true,
        "measure": {
            "tool": tool.name,
            "description": tool.description,
            "input_schema": tool.input_schema,
        }
    })
}

#[cfg(test)]
mod tests {
    use acw_gateway::{Part, Usage};

    use super::*;

    fn names(phase: Phase) -> Vec<String> {
        offered(phase).into_iter().map(|t| t.name).collect()
    }

    #[test]
    fn clarify_and_plan_offer_only_what_leaves_the_model_as_it_is() {
        let registry = Registry::new();
        for phase in [Phase::Clarify, Phase::Plan] {
            let names = names(phase);
            assert!(names.contains(&"submit_plan".to_string()), "{names:?}");
            assert!(names.contains(&"get_model_summary".to_string()));
            // F-509, F-702: a part goes out as it is without a plan.
            for export in ["export", "export_slicer_3mf", "open_in_slicer"] {
                assert!(names.contains(&export.to_string()), "{names:?}");
            }
            for name in &names {
                let spec = registry.find(name).unwrap().spec;
                assert_ne!(spec.effect, Effect::Propose, "{name}");
            }
        }
        // F-203: Clarify asks; Plan follows the answers and asks no more.
        let mut plan = names(Phase::Plan);
        plan.push("ask_questions".to_string());
        plan.sort();
        let mut clarify = names(Phase::Clarify);
        clarify.sort();
        assert_eq!(clarify, plan);
    }

    #[test]
    fn act_adds_the_propose_tools_and_no_model_sees_start_print() {
        let act = names(Phase::Act);
        assert!(act.contains(&"set_parameter".to_string()), "{act:?}");
        assert!(act.len() > names(Phase::Plan).len());
        // Claude on the user's plan gets the same lists over the app's MCP
        // server (AD-23).
        let registry = Registry::new();
        for phase in [Phase::Clarify, Phase::Plan, Phase::Act] {
            assert!(!names(phase).contains(&"start_print".to_string()));
            for name in names(phase) {
                let spec = registry.find(&name).unwrap().spec;
                assert_ne!(spec.risk, acw_tools::spec::Risk::NeverAi, "{name}");
            }
        }
    }

    /// The model asks which filament suits a part for the part's target. The
    /// printer and the nozzle are the target picker's to name, and the
    /// registry still takes them.
    #[test]
    fn a_model_does_not_read_what_only_the_target_picker_sends() {
        let tools = offered(Phase::Plan);
        let tool = tools.iter().find(|t| t.name == SUGGEST_MATERIAL).unwrap();
        let fields = tool.input_schema["properties"].as_object().unwrap();
        assert!(fields.keys().eq(["needs", "part", "temperature_c"]));
        let picker = json!({ "needs": ["heat"], "printer": "bambu-lab-p1p", "nozzle_mm": 0.6 });
        let user = Context::user();
        assert!(
            Registry::new()
                .check(&user, SUGGEST_MATERIAL, &picker)
                .is_ok()
        );
    }

    /// A user may ask for two screws at a cut, or for M4. Which side a joint is
    /// on is the window's to ask (ACW-273).
    #[test]
    fn a_model_can_say_how_many_screws_hold_a_cut() {
        let tools = offered(Phase::Act);
        let tool = tools.iter().find(|t| t.name == SPLIT_PART).unwrap();
        let cut = &tool.input_schema["properties"]["cuts"]["items"]["properties"];
        let fields = cut.as_object().unwrap().keys();
        assert!(fields.eq(["across", "at_mm", "count", "id", "joint", "screw"]));
        assert_eq!(cut["count"]["maximum"], 12);
        assert!(tool.input_schema["properties"]["pieces"].is_object());
    }

    /// The Anthropic API refuses a request whose tool has `allOf`, `anyOf`
    /// or `oneOf` at the top of its input schema. `add_hole` and
    /// `add_pattern` have one, so every phase's tools are checked in the
    /// form the adapter sends.
    #[test]
    fn every_tool_goes_to_anthropic_in_a_form_it_takes() {
        let mut moved = Vec::new();
        for phase in [Phase::Clarify, Phase::Plan, Phase::Act] {
            for tool in offered(phase) {
                let sent = acw_gateway::anthropic::tool_json(&tool);
                let schema = &sent["input_schema"];
                assert_eq!(schema["type"], "object", "{}", tool.name);
                for keyword in ["allOf", "anyOf", "oneOf"] {
                    assert!(
                        schema.get(keyword).is_none(),
                        "{} keeps {keyword}",
                        tool.name
                    );
                    if tool.input_schema.get(keyword).is_some() {
                        moved.push(tool.name.clone());
                        assert!(sent["description"].as_str().unwrap().contains(keyword));
                    }
                }
            }
        }
        // The two tools the owner's run on 2026-12-19 tripped over.
        assert!(moved.contains(&"add_hole".to_string()), "{moved:?}");
        assert!(moved.contains(&"add_pattern".to_string()), "{moved:?}");
    }

    #[test]
    fn each_tool_comes_with_its_summary_and_a_schema_of_its_own() {
        for tool in offered(Phase::Clarify) {
            assert!(!tool.description.is_empty(), "{}", tool.name);
            assert_eq!(tool.input_schema["type"], "object", "{}", tool.name);
            assert!(!tool.input_schema.to_string().contains("$ref"));
            // Provider rules for a tool's name (Anthropic and OpenAI alike).
            // Claude Code puts `mcp__acw__` before it.
            assert!(
                tool.name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                    && (1..=64 - "mcp__acw__".len()).contains(&tool.name.len()),
                "{}",
                tool.name
            );
        }
    }

    fn tool(phase: Phase, name: &str) -> ToolDef {
        let mut tools = offered(phase).into_iter();
        tools.find(|t| t.name == name).unwrap()
    }

    /// F-307: what the instructions say once is in no tool.
    #[test]
    fn what_repeats_in_every_tool_is_said_once_in_the_instructions() {
        let sketch = tool(Phase::Act, "add_sketch").input_schema;
        assert_eq!(sketch["properties"]["id"], json!({ "type": "string" }));
        assert_eq!(sketch["properties"]["intent"], json!({ "type": "string" }));
        let entity = &sketch["properties"]["entities"]["items"]["properties"];
        let rect = &entity["rect"]["properties"];
        assert_eq!(rect["width_mm"], json!({ "type": ["number", "object"] }));
        // A field's own words and limits stay.
        assert_eq!(
            rect["length_mm"]["description"],
            "Along the first axis, turned by angle_deg."
        );
        assert_eq!(
            entity["polygon"]["properties"]["sides"],
            json!({ "type": ["integer", "object"], "minimum": 3, "maximum": 100 })
        );
        assert_eq!(
            entity["polygon"]["oneOf"],
            json!([{ "required": ["across_flats_mm"] }, { "required": ["across_corners_mm"] }])
        );
        // A choice names what each way takes, not what it rules out.
        assert_eq!(
            entity["slot"]["oneOf"],
            json!([
                { "required": ["from_mm", "to_mm"] },
                { "required": ["centre_mm", "between_centres_mm"] }
            ])
        );
        assert!(entity["line"].get("description").is_none());
        for tool in offered(Phase::Act) {
            let text = tool.input_schema.to_string();
            for said in [
                "\"expr\"",
                "Why it exists",
                "face name or alias",
                "[a-z0-9_]*$",
                "A point in the plane's frame",
                "at the cut",
                "An axis along",
                "meets the body",
            ] {
                assert!(!text.contains(said), "{} says {said:?}: {text}", tool.name);
            }
        }
        // The instructions say it all. Only a build gives intents.
        for said in [
            "An id has lowercase letters, digits and _, and starts with a letter",
            "A face goes by its name or an alias",
            "expect: \"all\" lets one name stand for several faces",
            "that is an expression with units: {\"expr\": \"plate_length / 2 - 5 mm\"}",
        ] {
            assert!(crate::SYSTEM.contains(said), "{said}");
        }
        for said in [
            "An intent says in one sentence why the thing is there",
            "A point lies in its plane's frame, and its id names the faces made there",
            "two pieces that meet on a flat cut",
        ] {
            assert!(crate::instructions(Phase::Act).contains(said), "{said}");
        }
        for phase in [Phase::Clarify, Phase::Plan] {
            for tool in offered(phase) {
                let fields = &tool.input_schema["properties"];
                assert!(fields.get("intent").is_none(), "{}", tool.name);
            }
        }
    }

    #[test]
    fn a_shorter_schema_keeps_its_choices_and_its_rules() {
        // Named values become an enum that says what each one means.
        let detail =
            &tool(Phase::Clarify, "get_model_summary").input_schema["properties"]["detail"];
        assert_eq!(detail["enum"][0], "outline");
        let said = detail["description"].as_str().unwrap();
        assert!(said.contains("outline: Parts and status."), "{said}");
        // A rule between fields stays, and so does a limit on a list.
        let hole = tool(Phase::Act, "add_hole").input_schema;
        assert!(hole["allOf"].is_array(), "{hole}");
        assert_eq!(
            hole["properties"]["depth_mm"]["oneOf"][0]["const"],
            "through"
        );
        let faces = tool(Phase::Clarify, "find_faces").input_schema;
        assert_eq!(faces["properties"]["near_mm"]["minItems"], 3);
        // A field may have a keyword's name.
        let export = tool(Phase::Act, "export").input_schema;
        assert!(export["properties"]["format"].is_object(), "{export}");
        for tool in offered(Phase::Act) {
            let text = tool.input_schema.to_string();
            for dropped in [
                "\\n",
                ",null",
                "\"additionalProperties\":false",
                "\"double\"",
                "\"pattern\"",
                "\"minItems\":1,",
                "\"maxItems\":2,\"minItems\":2",
                "\"exclusiveMinimum\":0",
            ] {
                assert!(
                    !text.contains(dropped),
                    "{} has {dropped}: {text}",
                    tool.name
                );
            }
        }
        // `edit_sketch` points to the tool that lists the shapes. A drawing is
        // the user's to bring in, so it is there alone (F-701).
        let edit = tool(Phase::Act, "edit_sketch").input_schema;
        let shapes = edit["properties"]["upsert"]["items"]["description"].as_str();
        assert!(
            shapes.is_some_and(|said| said.starts_with("As add_sketch takes it, or a drawing's"))
        );
        let shapes = &tool(Phase::Act, "add_sketch").input_schema["properties"]["entities"];
        assert!(
            shapes["items"]["properties"]["wing"].is_object(),
            "{shapes}"
        );
        assert!(
            shapes["items"]["properties"]["drawing"].is_null(),
            "{shapes}"
        );
        // The spot on the other part is named as the one beside it.
        let joint = tool(Phase::Act, "set_moving_joint").input_schema;
        assert!(joint["properties"]["at"]["properties"]["skeleton"].is_object());
        assert!(joint["properties"]["on_at"].get("properties").is_none());
    }

    fn listed(tools: &[ToolDef]) -> Vec<&str> {
        tools.iter().map(|t| t.name.as_str()).collect()
    }

    #[test]
    fn a_build_in_a_small_window_has_the_tools_of_its_plan_and_a_way_to_the_rest() {
        let list = for_plan(
            &["add_loft", "add_shell", "no_such_tool", "add_loft"],
            20_000,
        );
        let names = listed(&list);
        // What reads, what repairs, what every part starts with, and the
        // plan's own.
        for name in ALWAYS
            .into_iter()
            .chain(["measure", "add_loft", "add_shell"])
        {
            assert_eq!(names.iter().filter(|n| **n == name).count(), 1, "{names:?}");
        }
        assert!(!names.contains(&"add_hole"), "{names:?}");
        assert!(names.is_sorted(), "{names:?}");
        // The rest is one call away.
        let rest = list.iter().find(|t| t.name == USE_TOOL).unwrap();
        let rest: Vec<&str> = rest.input_schema["properties"]["tool"]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .map(|name| name.as_str().unwrap())
            .collect();
        for tool in offered(Phase::Act) {
            let name = tool.name.as_str();
            assert!(names.contains(&name) != rest.contains(&name), "{name}");
        }
        assert!(!rest.contains(&"start_print"), "{rest:?}");

        // A plan of a joint has what says which joints fit, and no other has.
        let joint = for_plan(&["add_joint"], 20_000);
        for name in ["add_joint", "suggest_joints"] {
            assert!(listed(&joint).contains(&name), "{name}");
            assert!(rest.contains(&name), "{name}");
        }

        // A plan that names none, as an older one, still gets the usual ones.
        let usual = for_plan(&[], 20_000);
        for name in USUAL {
            assert!(listed(&usual).contains(&name), "{name}");
        }
        // Little room: the first tools of the plan that fit, and no more.
        let all: Vec<&str> = TOOLBOX.act.iter().map(|t| t.name.as_str()).collect();
        for room in [5_000, 8_000, 12_000] {
            let list = for_plan(&all, room);
            let taken: u64 = list.iter().map(context::tool_tokens).sum();
            assert!(taken <= room, "{taken} tokens for a room of {room}");
            assert!(listed(&list).contains(&USE_TOOL));
        }
        // With room for all of them there is nothing left to reach.
        assert_eq!(for_plan(&all, 100_000), offered(Phase::Act));
    }

    fn using(input: Value) -> ToolCall {
        ToolCall {
            id: "call-1".into(),
            name: USE_TOOL.into(),
            input,
        }
    }

    #[test]
    fn use_tool_stands_for_the_tool_it_names() {
        let input = json!({ "part": "plate", "id": "body", "intent": "Hollow it out" });
        let call = using(json!({ "tool": "add_shell", "input": input }));
        let expected = ToolCall {
            id: "call-1".into(),
            name: "add_shell".into(),
            input: input.clone(),
        };
        assert_eq!(unwrapped(call), expected);
        // Some models write the input as text.
        let call = using(json!({ "tool": "add_shell", "input": input.to_string() }));
        assert_eq!(unwrapped(call), expected);
        // Any other call is what it is.
        assert_eq!(unwrapped(expected.clone()), expected);
        // It reaches one level, so it never stands for itself.
        let nested = using(json!({ "tool": USE_TOOL, "input": { "tool": "add_shell" } }));
        assert_eq!(unwrapped(nested).name, USE_TOOL);
        // What the window says runs is the tool, too.
        let content = [
            Part::Text("Two steps.".into()),
            Part::ToolCall(using(json!({ "tool": "add_shell", "input": input }))),
            Part::ToolCall(using(json!({ "tool": "split_part" }))),
        ];
        let mut reply = Reply {
            stop: Stop::ToolUse,
            usage: Usage::default(),
            content: content.into(),
            thought: false,
        };
        assert_eq!(called(&reply), ["add_shell", USE_TOOL]);
        reply.stop = Stop::MaxTokens;
        assert!(called(&reply).is_empty());
    }

    #[test]
    fn use_tool_without_an_input_says_what_the_tool_takes() {
        for input in [
            json!({ "tool": "add_shell" }),
            json!({ "tool": "add_shell", "input": {} }),
            json!({ "tool": "add_shell", "input": null }),
        ] {
            let call = using(input);
            assert_eq!(unwrapped(call.clone()), call);
            let said = described(&call);
            let shell = tool(Phase::Act, "add_shell");
            assert_eq!(said["ok"], true);
            assert_eq!(said["measure"]["description"], shell.description.as_str());
            assert_eq!(said["measure"]["input_schema"], shell.input_schema);
        }
        // Nothing a build may not call is described (F-810).
        for name in ["start_print", "ask_questions", "no_such_tool", ""] {
            let said = described(&using(json!({ "tool": name })));
            assert_eq!(said["ok"], false, "{name}");
            assert_eq!(said["error"]["code"], "INVALID_INPUT");
        }
        assert_eq!(described(&using(json!("add_shell")))["ok"], false);
    }

    /// Nothing ran, and the model hears so: the answer to a question would
    /// read as a call that worked.
    #[test]
    fn a_use_tool_call_that_cannot_be_read_fails() {
        for (input, field, why) in [
            // Cut off, as a small model's may be.
            (
                json!({ "tool": "add_shell", "input": "{\"part\": \"box\", " }),
                "input",
                "no JSON object",
            ),
            (
                json!({ "tool": "add_shell", "input": ["box"] }),
                "input",
                "takes a JSON object",
            ),
            (
                json!({ "tool": "add_shell", "input": "7" }),
                "input",
                "takes a JSON object",
            ),
            (
                json!({ "tool": "add_shell", "part": "box" }),
                "part",
                "inside `input`",
            ),
            (
                json!({ "tool": "add_shell", "input": { "part": "box" }, "id": "s" }),
                "id",
                "inside `input`",
            ),
        ] {
            let call = using(input);
            assert_eq!(unwrapped(call.clone()), call);
            let said = described(&call);
            assert_eq!(said["ok"], false);
            assert_eq!(said["error"]["code"], "INVALID_INPUT");
            assert_eq!(said["error"]["field"], field);
            let message = said["error"]["message"].as_str().unwrap();
            assert!(message.contains("nothing ran"), "{message}");
            assert!(message.contains(why), "{message}");
        }
    }

    #[test]
    fn the_model_reads_no_place_in_the_app_s_documents() {
        assert_eq!(
            without_references(
                "Named as its feature names it (Appendix B, 5.1), or an alias (F-106)."
            ),
            "Named as its feature names it, or an alias."
        );
        let kept = "A pin (or its hole) of 3 mm (as drawn), and an open (bracket";
        assert_eq!(without_references(kept), kept);
        for tool in offered(Phase::Act) {
            let text = format!("{} {}", tool.description, tool.input_schema);
            assert!(!text.contains("(Appendix"), "{}: {text}", tool.name);
            assert!(!text.contains("(F-"), "{}: {text}", tool.name);
        }
    }
}

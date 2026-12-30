//! The user's own names for sizes (F-102, F-107): `rename_parameter@1`,
//! `delete_parameter@1` and `make_parameter@1`. Hand edits, the agent and
//! MCP clients run the same code (F-902). `set_parameter@1`, which creates
//! and changes one, is in [`crate::core_executor`].
//!
//! None of the three moves the model: a parameter that takes the place of a
//! number holds that number, and a renamed one keeps its value. So the
//! parts keep their versions, their checks and their prints (AD-14).
//!
//! - **Rename.** Every expression that uses the parameter follows: in the
//!   other parameters, in the features, suppressed ones too, in the
//!   skeleton, in the interfaces, in the places of parts (F-117, F-118),
//!   in the moving joints and in the layout the project started from (F-413). Its intent record follows as
//!   well.
//! - **Delete.** Refused while anything uses it, naming every user, so a
//!   parameter in use is never lost.
//! - **Make.** A number of a feature becomes a parameter. Numbers that lie
//!   in line stay in line: every coordinate of the feature on the same axis
//!   with the same value takes the parameter too, else the outline of a
//!   sketch would open as soon as the parameter changes. A feature that
//!   reaches as far to both sides of its origin is centred: the parameter is
//!   then the whole span, and each side takes half of it.

use std::collections::{BTreeMap, BTreeSet};

use acw_core::{ChangeSet, Dimension, Intent, ProjectState, Quantity, expr, pieces};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::core_executor::{THROUGH, author, invalid, rewrite_quantities};
use crate::edit::{COUNTS, apply_set, position, to_input};
use crate::envelope::Outcome;
use crate::error::ToolError;
use crate::fit_feedback::keeps_number;
use crate::policy::Context;
use crate::tools::ParameterUnit;
use crate::tools::delete_parameter::{DeleteParameterInput, DeletedParameter};
use crate::tools::make_parameter::{MadeParameter, MakeParameterInput};
use crate::tools::rename_parameter::{RenameParameterInput, RenamedParameter};

/// How many users an error names at most; it counts the rest.
const USERS_NAMED: usize = 8;

/// The id of the record of why a parameter exists (F-207).
pub(crate) fn intent_record(name: &str) -> String {
    format!("parameter.{name}")
}

/// What uses a parameter itself, not through another parameter.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Users {
    /// The features, as `part/feature`.
    pub features: Vec<String>,
    /// The other parameters.
    pub parameters: Vec<String>,
    /// The skeleton's elements (F-117).
    pub elements: Vec<String>,
    /// The interfaces (F-118).
    pub interfaces: Vec<String>,
    /// The places of parts, by their offset or turn.
    pub places: Vec<String>,
    /// The moving joints, by how far they go (F-111).
    pub joints: Vec<String>,
    /// The rules of the project's layout (F-413).
    pub rules: Vec<String>,
    /// The slots of the project's layout, by their offset or turn.
    pub slots: Vec<String>,
}

impl Users {
    /// Each user in words, the features first.
    pub(crate) fn named(&self) -> Vec<String> {
        let of = |what: &'static str, names: &[String]| {
            names
                .iter()
                .map(move |name| format!("{what}{name}"))
                .collect::<Vec<_>>()
        };
        [
            of("", &self.features),
            of("the parameter ", &self.parameters),
            of("the skeleton's ", &self.elements),
            of("the interface ", &self.interfaces),
            of("the place ", &self.places),
            of("the moving joint ", &self.joints),
            of("the layout's rule ", &self.rules),
            of("the layout's slot ", &self.slots),
        ]
        .concat()
    }
}

/// What uses each parameter itself, by the parameter's name. A parameter
/// without an entry is used by nothing.
pub fn all_users(model: &ProjectState) -> BTreeMap<String, Users> {
    let mut all: BTreeMap<String, Users> = BTreeMap::new();
    let params = model.params();
    for user in params.names() {
        for name in params.uses(user) {
            all.entry(name)
                .or_default()
                .parameters
                .push(user.to_string());
        }
    }
    for part in model.part_ids() {
        // A part that follows another one has the other's features.
        for feature in pieces::own(model, part) {
            let Some(id) = feature.get("id").and_then(Value::as_str) else {
                continue;
            };
            let mut names = BTreeSet::new();
            rewrite_quantities(&mut feature.clone(), &mut |text| {
                names.extend(names_in(text));
                None
            });
            for name in names {
                all.entry(name)
                    .or_default()
                    .features
                    .push(format!("{part}/{id}"));
            }
        }
        let cuts = model.part(part).and_then(pieces::Split::read);
        for cut in cuts.into_iter().flat_map(|split| split.cuts) {
            for name in names_in(&cut.at) {
                let of = &mut all.entry(name).or_default().features;
                of.push(format!("{part}/{}", cut.id));
            }
        }
    }
    let names_of = |quantities: Vec<(String, &str)>| -> BTreeSet<String> {
        quantities
            .iter()
            .flat_map(|(_, text)| names_in(text))
            .collect()
    };
    for (element, held) in model.skeleton() {
        for name in names_of(held.quantities()) {
            all.entry(name)
                .or_default()
                .elements
                .push(element.to_string());
        }
    }
    for (interface, held) in model.interfaces() {
        for name in names_of(held.quantities()) {
            all.entry(name)
                .or_default()
                .interfaces
                .push(interface.to_string());
        }
    }
    for (place, held) in model.placements() {
        for name in names_of(held.quantities()) {
            all.entry(name).or_default().places.push(place.to_string());
        }
    }
    for (joint, held) in model.joints() {
        for name in names_of(held.quantities()) {
            all.entry(name).or_default().joints.push(joint.to_string());
        }
    }
    for (rule, quantity) in model.layout().quantities() {
        for name in names_in(quantity) {
            let rules = &mut all.entry(name).or_default().rules;
            if rules.last().is_none_or(|last| last != rule) {
                rules.push(rule.to_string());
            }
        }
    }
    for slot in &model.layout().slots {
        for name in names_of(slot.quantities()) {
            all.entry(name).or_default().slots.push(slot.id.clone());
        }
    }
    all
}

/// The parameters an expression uses; none for a text that is no
/// expression.
fn names_in(text: &str) -> BTreeSet<String> {
    expr::parse(text).map(|e| e.names()).unwrap_or_default()
}

/// What uses the parameter `name` itself.
pub(crate) fn users(model: &ProjectState, name: &str) -> Users {
    all_users(model).remove(name).unwrap_or_default()
}

/// The unit of a parameter's value, or `None` for one that is no length,
/// angle or plain number.
pub(crate) fn unit_of(value: Quantity) -> Option<ParameterUnit> {
    match value.dimension {
        d if d == Dimension::LENGTH => Some(ParameterUnit::Mm),
        d if d == Dimension::ANGLE => Some(ParameterUnit::Deg),
        d if d == Dimension::NONE => Some(ParameterUnit::None),
        _ => None,
    }
}

fn known(model: &ProjectState, name: &str) -> Result<String, ToolError> {
    model
        .params()
        .source(name)
        .map(str::to_string)
        .ok_or_else(|| invalid("name", format!("there is no parameter {name:?}")))
}

/// Whether a new parameter may be called `name`, or why not.
pub(crate) fn check_new_name(name: &str) -> Result<(), String> {
    acw_core::params::check_name(name).map_err(|e| e.to_string())?;
    // Appendix B, 4.3: the word a hole's depth and a cut's distance take. A
    // parameter of that name in one of them would cut the part through.
    if name == THROUGH {
        return Err(
            "\"through\" is what a hole's depth says when it goes through; take another name"
                .to_string(),
        );
    }
    // F-103: every expression knows it already.
    if name == acw_core::params::SCALE {
        return Err(
            "\"scale\" is the project's own scale, 7 at 1:7, which set_scale sets; take another \
             name"
                .to_string(),
        );
    }
    Ok(())
}

/// Whether `name` is free for a parameter, for the error at `field`.
fn free(model: &ProjectState, field: &str, name: &str) -> Result<(), ToolError> {
    check_new_name(name).map_err(|why| invalid(field, why))?;
    match model.params().source(name) {
        Some(source) => Err(invalid(
            field,
            format!("there is a parameter {name:?} already: {source}"),
        )),
        None => Ok(()),
    }
}

/// The parts of `features`, given as `part/feature`.
fn parts_of(features: &[String]) -> Vec<String> {
    let parts: BTreeSet<&str> = features
        .iter()
        .filter_map(|f| f.split_once('/').map(|(part, _)| part))
        .collect();
    parts.into_iter().map(str::to_string).collect()
}

pub fn rename_parameter(
    input: &RenameParameterInput,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let (name, to) = (input.name.as_str(), input.to.as_str());
    let source = known(model, name)?;
    free(model, "to", to)?;
    let used = users(model, name);
    let follow =
        |source: &str| expr::renamed(source, name, to).map_err(|e| invalid("to", e.to_string()));

    let mut change = ChangeSet::default()
        .remove_parameter(name)
        .set_parameter(to, &source);
    for other in &used.parameters {
        let source = model.params().source(other).unwrap_or_default();
        change = change.set_parameter(other, &follow(source)?);
    }
    for part in parts_of(&used.features) {
        let Some(mut graph) = model.part(&part).cloned() else {
            continue; // users() read the parts of this model
        };
        let mut failed = None;
        if let Some(features) = graph.get_mut("features") {
            rewrite_quantities(features, &mut |text| match follow(text) {
                Ok(new) => (new != text).then_some(new),
                Err(err) => {
                    // A text that is no expression uses no parameter.
                    failed = expr::parse(text).is_ok().then_some(err);
                    None
                }
            });
        }
        if let Some(err) = failed {
            return Err(err);
        }
        // Where the part is cut (F-803).
        if let Some(mut split) = pieces::Split::read(&graph) {
            for cut in &mut split.cuts {
                cut.at = follow(&cut.at)?;
            }
            graph[pieces::SPLIT] = json!(split);
        }
        change = change.set_part(&part, graph);
    }
    for element in &used.elements {
        if let Some(mut renamed) = model.skeleton_element(element).cloned() {
            for quantity in renamed.quantities_mut() {
                *quantity = follow(quantity)?;
            }
            change = change.set_element(element, renamed);
        }
    }
    for interface in &used.interfaces {
        if let Some(mut renamed) = model.interface(interface).cloned() {
            for quantity in renamed.quantities_mut() {
                *quantity = follow(quantity)?;
            }
            change = change.set_interface(interface, renamed);
        }
    }
    for place in &used.places {
        if let Some(mut renamed) = model.placement(place).cloned() {
            for quantity in renamed.quantities_mut() {
                *quantity = follow(quantity)?;
            }
            change = change.set_placement(place, renamed);
        }
    }
    for joint in &used.joints {
        if let Some(mut renamed) = model.joint(joint).cloned() {
            for quantity in renamed.quantities_mut() {
                *quantity = follow(quantity)?;
            }
            change = change.set_joint(joint, renamed);
        }
    }
    // A rule the user let go of follows as well, though it counts as no user.
    let mut layout = model.layout().clone();
    for quantity in layout.quantities_mut() {
        if names_in(quantity).contains(name) {
            *quantity = follow(quantity)?;
        }
    }
    if let Some(size) = layout.sizes.remove(name) {
        layout.sizes.insert(to.to_string(), size);
    }
    if layout != *model.layout() {
        change = change.set_layout(layout);
    }
    if let Some(intent) = model.intent(&intent_record(name)) {
        change.intents.insert(intent_record(name), None);
        change = change.add_intent(&intent_record(to), intent.clone());
    }
    let mut after = model.clone();
    after
        .apply(&change)
        .map_err(|e| invalid("to", e.to_string()))?;

    let mut outcome = Outcome::measured(&RenamedParameter {
        name: to.to_string(),
        was: name.to_string(),
        used_by: used.features.clone(),
        parameters: used.parameters,
        elements: used.elements,
        interfaces: used.interfaces,
        places: used.places,
        joints: used.joints,
        rules: used.rules,
        slots: used.slots,
    });
    outcome.affected = parts_of(&used.features);
    outcome.change = serde_json::to_value(&change).ok();
    Ok(outcome)
}

pub fn delete_parameter(
    input: &DeleteParameterInput,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let name = input.name.as_str();
    let source = known(model, name)?;
    let used = users(model, name);
    let all = used.named();
    if !all.is_empty() {
        let more = all.len().saturating_sub(USERS_NAMED);
        let named = all[..all.len() - more].join(", ");
        let rest = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        let then = if used.slots.is_empty() {
            "give them a value of their own first"
        } else {
            "a slot always follows its layout, so the parameter stays"
        };
        return Err(invalid(
            "name",
            format!("{name} is in use by {named}{rest}; {then}"),
        ));
    }
    let mut change = ChangeSet::default().remove_parameter(name);
    // The reason goes with it, or a later parameter of the name takes it over.
    let record = intent_record(name);
    if model.intent(&record).is_some() {
        change.intents.insert(record, None);
    }
    // So does what the layout says of it (F-413).
    let mut layout = model.layout().clone();
    if layout.sizes.remove(name).is_some() {
        change = change.set_layout(layout);
    }
    let mut outcome = Outcome::measured(&DeletedParameter {
        name: name.to_string(),
        value: source,
    });
    outcome.change = serde_json::to_value(&change).ok();
    Ok(outcome)
}

/// One size of a feature that [`make_parameter`] can name: a number that
/// uses no parameter yet, with every other number of the feature that lies
/// in line with it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Size {
    /// The first of its numbers, as `make_parameter` takes it, such as
    /// `distance_mm` or `entities[right].line.from_mm[0]`.
    pub field: String,
    /// What the parameter would hold, such as `60 mm`.
    pub value: String,
    /// The axis of the sketch or the face the numbers lie along, for the
    /// coordinates of points.
    pub axis: Option<Axis>,
    /// The numbers lie as far to one side of the origin as to the other, and
    /// the size is the whole span.
    pub centred: bool,
    /// How many numbers of the feature follow the parameter.
    pub places: usize,
}

/// An axis of the frame a point's coordinates are in (Appendix B, 4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    X,
    Y,
}

/// The sizes of a feature of the graph that can become a parameter, in the
/// order its fields stand in.
pub fn sizes(feature: &Value) -> Vec<Size> {
    lines(feature, &to_input(feature))
        .into_iter()
        .map(|line| Size {
            field: line.numbers[0].path.clone(),
            value: line.value,
            axis: line.axis,
            centred: line.centred,
            places: line.numbers.len(),
        })
        .collect()
}

/// A number in a feature's inputs.
struct Number {
    /// Its place, as the user and the model write it.
    path: String,
    /// The same place as a JSON pointer.
    pointer: String,
    /// The field it stands in, without its path: numbers of one field line
    /// up, whatever entity or point they belong to.
    field: String,
    axis: Option<Axis>,
    value: Quantity,
    /// The number as the graph writes it.
    text: String,
}

/// Numbers of one feature that lie in line, and what a parameter for them
/// holds.
struct Line {
    axis: Option<Axis>,
    value: String,
    centred: bool,
    numbers: Vec<Number>,
}

/// The lines of `feature`, whose inputs are `input`. The joint between two
/// pieces has none: the rules engine sizes both of its ends, which have to
/// match (AD-04, F-507). The size of a feature whose correction from a print
/// holds at any size is none either: the correction would follow a slider to
/// a size that no print showed (F-904).
fn lines(feature: &Value, input: &Value) -> Vec<Line> {
    let mut numbers = Vec::new();
    if feature["type"] != "split_joint" {
        collect(input, "", "", &mut numbers);
    }
    numbers.retain(|n| !keeps_number(feature, &n.path));
    // What the joint of an interface gives a feature is the interface's to
    // name (F-118).
    if feature["type"] == "pin" && feature["at"].get("interface").is_some() {
        numbers.retain(|n| !matches!(n.field.as_str(), "diameter_mm" | "length_mm"));
    }
    let mut lines: Vec<Line> = Vec::new();
    for number in numbers {
        let at = lines.iter().position(|line| {
            let first = &line.numbers[0];
            let same = match number.axis {
                Some(axis) => {
                    first.axis == Some(axis) && first.value.value.abs() == number.value.value.abs()
                }
                None => {
                    first.axis.is_none()
                        && first.field == number.field
                        && first.value == number.value
                }
            };
            same && first.value.dimension == number.value.dimension
        });
        match at {
            Some(at) => lines[at].numbers.push(number),
            None => lines.push(Line {
                axis: number.axis,
                value: number.text.clone(),
                centred: false,
                numbers: vec![number],
            }),
        }
    }
    for line in &mut lines {
        let first = line.numbers[0].value.value;
        line.centred = line.numbers.iter().any(|n| n.value.value == -first);
        if line.centred {
            // Twice a double is exact, so half of it is the number again.
            line.value = format!("{} mm", 2.0 * first.abs());
        }
    }
    lines
}

/// Every number in `value` that uses no parameter and is not zero: a zero
/// says where the origin is, not how large something is.
fn collect(value: &Value, path: &str, pointer: &str, out: &mut Vec<Number>) {
    match value {
        Value::Object(map) => {
            for (key, item) in map {
                let path = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                let pointer = format!("{pointer}/{key}");
                let unit = if key.ends_with("_mm") {
                    " mm"
                } else if key.ends_with("_deg") {
                    " deg"
                } else if COUNTS.contains(&key.as_str()) {
                    ""
                } else {
                    collect(item, &path, &pointer, out);
                    continue;
                };
                let mut push = |path: String, pointer: String, axis, item: &Value| {
                    if let Some((value, text)) = plain(item, unit) {
                        // How a plane leans is no turn of a shape on it.
                        let own = path == "on.tilt.angle_deg";
                        let field = if own { path.clone() } else { key.clone() };
                        out.push(Number {
                            path,
                            pointer,
                            field,
                            axis,
                            value,
                            text,
                        });
                    }
                };
                match item.as_array().map(Vec::as_slice) {
                    Some([x, y]) => {
                        for (i, axis, item) in [(0, Axis::X, x), (1, Axis::Y, y)] {
                            let at = format!("{path}[{i}]");
                            push(at, format!("{pointer}/{i}"), Some(axis), item);
                        }
                    }
                    Some(_) => {}
                    None => push(path, pointer, None, item),
                }
            }
        }
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                // Rule 8 of the architecture: an entry goes by its id.
                if let Some(id) = item.get("id").and_then(Value::as_str) {
                    collect(
                        item,
                        &format!("{path}[{id}]"),
                        &format!("{pointer}/{i}"),
                        out,
                    );
                }
            }
        }
        _ => {}
    }
}

/// The value and the text of an input that is a number, or an expression of
/// numbers alone.
fn plain(item: &Value, unit: &str) -> Option<(Quantity, String)> {
    let text = match item {
        Value::Number(n) => format!("{}{unit}", n.as_f64()?),
        Value::Object(map) => map.get("expr")?.as_str()?.to_string(),
        _ => return None,
    };
    let value = expr::parse(&text).ok()?.eval(&|_| None).ok()?;
    (value.value != 0.0).then_some((value, text))
}

pub fn make_parameter(
    input: &MakeParameterInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let (part, id, name) = (input.part.as_str(), input.id.as_str(), input.name.as_str());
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
    free(model, "name", name)?;

    let feature = &features[index];
    crate::traced::the_users_own(feature, ctx)?;
    let mut fields = to_input(feature);
    let mut lines = lines(feature, &fields);
    let field = input.field.as_str();
    let Some(at) = lines
        .iter()
        .position(|line| line.numbers.iter().any(|n| n.path == field))
    else {
        let known: Vec<&str> = lines.iter().map(|l| l.numbers[0].path.as_str()).collect();
        return Err(invalid(
            "field",
            if keeps_number(feature, field) {
                format!(
                    "{id} carries a correction from a print that does not say for which {field} \
                     it holds: a slider would take it to another size"
                )
            } else if known.is_empty() {
                format!("{id} has no number that could become a parameter")
            } else {
                format!(
                    "{id} has no number of its own at {field}; the ones it has are {}",
                    known.join(", ")
                )
            },
        ));
    };
    let line = lines.swap_remove(at);

    // The numbers go through set_feature's own path, so every rule of the
    // feature's add tool holds here too (Appendix A, 2.1).
    let first = line.numbers[0].value.value;
    let mut touched: BTreeSet<&str> = BTreeSet::new();
    for number in &line.numbers {
        let source = match (line.centred, number.value.value < 0.0) {
            (true, true) => format!("-{name} / 2"),
            (true, false) => format!("{name} / 2"),
            (false, _) => name.to_string(),
        };
        if let Some(slot) = fields.pointer_mut(&number.pointer) {
            *slot = json!({ "expr": source });
        }
        touched.extend(number.pointer.split('/').nth(1));
    }
    let set: Map<String, Value> = touched
        .into_iter()
        .filter_map(|key| Some((key.to_string(), fields.get(key)?.clone())))
        .collect();
    features[index] = apply_set(part, feature, &set).map_err(|mut err| {
        // Its fields are this tool's `field`.
        err.field = Some("field".into());
        err
    })?;

    let mut change = ChangeSet::default()
        .set_parameter(name, &line.value)
        .set_part(part, graph);
    if let Some(intent) = &input.intent {
        change = change.add_intent(
            &intent_record(name),
            Intent {
                part: None,
                feature: None,
                text: intent.as_str().to_string(),
                author: author(ctx.actor),
                // The command path stamps the time (NF-09).
                at: String::new(),
            },
        );
    }
    let value = if line.centred {
        2.0 * first.abs()
    } else {
        first
    };
    let mut outcome = Outcome::measured(&MadeParameter {
        value_resolved: value,
        unit: unit_of(line.numbers[0].value).unwrap_or(ParameterUnit::None),
        used_by: vec![format!("{part}/{id}")],
        fields: line.numbers.into_iter().map(|n| n.path).collect(),
    });
    outcome.affected = vec![part.to_string()];
    outcome.change = serde_json::to_value(&change).ok();
    Ok(outcome)
}

//! `set_skeleton@1` and `place_part@1`: the project's skeleton and where
//! its parts stand (F-111, F-117). Hand edits, the agent and MCP clients
//! run the same code (F-902).
//!
//! The core proposes the change and resolves every expression. Where a
//! part comes to stand may need the part's rebuild, for a face that holds
//! it, so the rebuild gate finds that out: it refuses a change that leaves
//! a place without its element or its face, measures the new place, and
//! lists the places the change moves (F-119; `crate::geometry`).

use acw_core::carried;
use acw_core::component::Spec;
use acw_core::layout::Slot;
use acw_core::skeleton::FrameKind;
use acw_core::{ChangeSet, Element, Error, Intent, Placement, ProjectState, Why};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use crate::component;
use crate::core_executor::{author, from_core};
use crate::edit::{input_quantity, to_graph};
use crate::envelope::Outcome;
use crate::error::{ErrorCode, ToolError};
use crate::mirrored::no_place_mirrors;
use crate::motion::{joints_that, nothing_turns};
use crate::policy::Context;
use crate::steering::follow;
use crate::tools::place_part::{PlaceMeasure, PlacePartInput};
use crate::tools::set_skeleton::{ElementKind, ElementMeasure, SetSkeletonInput};
use crate::types;

/// `set_skeleton@1`: an element comes, changes or goes.
pub fn set_skeleton(
    input: &SetSkeletonInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let name = input.name.as_str();
    let places: Vec<String> = places_on(model, name);
    let mut measure = ElementMeasure {
        name: name.to_string(),
        kind: None,
        point_mm: None,
        direction_unit: None,
        size_mm: None,
        places: Vec::new(),
        interfaces: Vec::new(),
        joints: Vec::new(),
    };
    let mut change = ChangeSet::default();
    match element(input)? {
        Some(element) => {
            let values = model.params().evaluate();
            let frame = element
                .resolve(name, &values)
                .map_err(|err| at_input(err, &element))?;
            let room = element
                .room(name, &values)
                .map_err(|err| at_input(err, &element))?;
            measure.kind = Some(match frame.kind {
                FrameKind::Plane => ElementKind::Plane,
                FrameKind::Axis => ElementKind::Axis,
                FrameKind::Point => ElementKind::Point,
                FrameKind::Space => ElementKind::Space,
            });
            measure.size_mm = room.map(|[from, to]| std::array::from_fn(|i| to[i] - from[i]));
            measure.point_mm = Some(frame.point);
            measure.direction_unit = frame.direction;
            measure.places = places;
            measure.interfaces = interfaces_on(model, name);
            measure.joints = joints_that(model, |joint| joint.is_at_element(name));
            let moves = model
                .skeleton_element(name)
                .is_some_and(|was| *was != element);
            change = change.set_element(name, element.clone());
            if moves {
                // The lengths of a steering are for where it stands (F-412).
                change = follow(change, name, ctx, model).map_err(|(steering, err)| {
                    let field = match &element {
                        Element::Plane { .. } => "plane",
                        Element::Axis { .. } => "axis",
                        Element::Point { .. } => "point_mm",
                        Element::Space { .. } => "space",
                    };
                    let message = format!("{steering} would fail there: {}", err.message);
                    let mut refused = ToolError::invalid(field, message);
                    refused.why.clone_from(&err.why);
                    refused
                })?;
            }
        }
        None => {
            if model.skeleton_element(name).is_none() {
                return Err(ToolError::invalid(
                    "name",
                    format!(
                        "the skeleton has no {name:?} to remove; to make one, give plane, axis, \
                         point_mm or space"
                    ),
                ));
            }
            // What stands on it would stand nowhere (F-106).
            if let Some((first, placement)) = model
                .placements()
                .find(|(_, placement)| placement.on.skeleton() == Some(name))
            {
                let mut err = ToolError::new(
                    ErrorCode::RefNotFound,
                    format!(
                        "{} on {name:?}: place {} on another element first, or take {} out",
                        match places.as_slice() {
                            [_] => format!("{first} stands"),
                            all => format!("{} stand", all.join(", ")),
                        },
                        if places.len() == 1 { "it" } else { "them" },
                        if places.len() == 1 { "it" } else { "them" },
                    ),
                )
                .in_part(&placement.part)
                .at_reference(name);
                err.field = Some("name".into());
                return Err(err);
            }
            // What lies on it would lie nowhere (F-118).
            let interfaces = interfaces_on(model, name);
            if !interfaces.is_empty() {
                let mut err = ToolError::new(
                    ErrorCode::RefNotFound,
                    format!(
                        "on {name:?} lies what two parts share, {}: put it on another plane with \
                         set_interface first",
                        interfaces.join(", ")
                    ),
                )
                .at_reference(name);
                err.field = Some("name".into());
                return Err(err);
            }
            nothing_turns(model, name, "name", |joint| joint.is_at_element(name))?;
            no_place_mirrors(model, name, "name", |on| on.across == name)?;
            change = change.remove_element(name);
        }
    }
    if let Some(intent) = &input.intent {
        change = change.add_intent(
            &format!("skeleton.{name}"),
            record(None, intent.as_str(), ctx),
        );
    }
    let mut outcome = Outcome::measured(&measure);
    outcome.change = serde_json::to_value(&change).ok();
    Ok(outcome)
}

/// `place_part@1`: a part comes to a place, moves there, or leaves it. With a
/// `component` of `library`, the part is that component by itself (F-404).
pub fn place_part(
    input: &PlacePartInput,
    ctx: &Context,
    model: &ProjectState,
    library: &[Spec],
) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    let place = input.place();
    let was = model.placement(place);
    // A place whose part is gone, as after a merge of the files, can still
    // be taken out.
    let leaves = input.on.is_none() && was.is_some_and(|was| was.part == part);
    if model.part(part).is_none() && !leaves && input.component.is_none() {
        return Err(ToolError::invalid(
            "part",
            format!("there is no part {part:?}"),
        ));
    }
    if let Some(was) = was
        && was.part != part
    {
        return Err(ToolError::invalid(
            "place",
            format!(
                "{place:?} is where {} stands; give the place another name",
                was.part
            ),
        )
        .in_part(part));
    }
    let mut change = ChangeSet::default();
    let mut measure_place = None;
    let mut carried = None;
    if let Some(component) = &input.component {
        let (with_it, spec) = carry(part, component.as_str(), input, ctx, model, library)?;
        change = with_it;
        carried = Some(spec);
    }
    match placement(input)? {
        Some(placement) => {
            // The part may be one this call makes.
            let mut with_it = model.clone();
            with_it.apply(&change).map_err(from_core)?;
            placement
                .mount(place, &with_it, &model.params().evaluate())
                .map_err(at_place)?;
            change = change.set_placement(place, placement);
            measure_place = Some(place.to_string());
        }
        None => {
            if was.is_none() {
                return Err(ToolError::invalid(
                    "place",
                    format!(
                        "{part} has no place {place:?} to leave; to put it there, give on, what \
                         it stands on"
                    ),
                )
                .in_part(part));
            }
            nothing_follows(model, place, "place")?;
            no_place_mirrors(model, place, "place", |on| on.mirrored == place)?;
            nothing_turns(model, place, "place", |joint| joint.names(place))?;
            change = change.remove_placement(place);
        }
    }
    if let Some(intent) = &input.intent {
        change = change.add_intent(
            &format!("place.{place}"),
            record(Some(part), intent.as_str(), ctx),
        );
    }
    let mut outcome = Outcome::measured(&PlaceMeasure {
        place: place.to_string(),
        part: part.to_string(),
        origin_mm: None,
        bbox_mm: None,
        component: carried.as_ref().map(component::made),
    });
    if let Some(spec) = &carried {
        change = component::without_unused(change, model);
        outcome.quotes_outside_text = component::from_outside(spec, library);
        outcome.warnings = component::warnings(spec, library, part, part);
    }
    outcome.change = serde_json::to_value(&change).ok();
    outcome.affected = vec![part.to_string()];
    outcome.measure_place = measure_place;
    Ok(outcome)
}

/// The change that makes `part` the component `id` and nothing else, and the
/// component's sizes as the project will hold them.
fn carry(
    part: &str,
    id: &str,
    input: &PlacePartInput,
    ctx: &Context,
    model: &ProjectState,
    library: &[Spec],
) -> Result<(ChangeSet, Spec), ToolError> {
    let (change, spec) = component::chosen(ChangeSet::default(), model, library, id)?;
    let length = input.length_mm.as_ref();
    let length = length.map(|length| to_graph("length_mm", &json!(length)));
    if let Some(length) = &length {
        component::long_enough(&spec, length, model)?;
    }
    let Some(graph) = model.part(part) else {
        let name = crate::add::new_part_name(model, part, None)?;
        let why = crate::add::feature_record(model, part, part);
        let said = input.intent.as_ref().map(|intent| intent.as_str());
        let mut said = record(Some(part), said.unwrap_or("To build around it"), ctx);
        said.feature = Some(part.to_string());
        let mut graph = carried::graph(part, id, &why);
        if let Some(name) = name {
            graph["name"] = json!(name);
        }
        set_length(&mut graph, length);
        let change = change.set_part(part, graph).add_intent(&why, said);
        return Ok((change, spec));
    };
    match carried::carried(model, part) {
        // It keeps the length it has, unless the call gives another.
        Some(now) if now.component == id && length.is_none() => Ok((change, spec)),
        Some(_) => {
            let mut graph = graph.clone();
            graph["features"][0]["component"] = json!(id);
            set_length(&mut graph, length);
            Ok((change.set_part(part, graph), spec))
        }
        None => Err(ToolError::invalid(
            "component",
            format!(
                "{part} is a part to make already; the component needs a part of its own, under \
                 another id"
            ),
        )
        .in_part(part)),
    }
}

/// Let the component that is the whole part of `graph` have the length
/// `length`, or its own without one.
pub(crate) fn set_length(graph: &mut Value, length: Option<Value>) {
    if let Some(feature) = graph["features"][0].as_object_mut() {
        feature.remove("length");
        feature.extend(length.map(|length| ("length".to_string(), length)));
    }
}

/// Refuse to take the component at `place` away while another part has holes
/// for it: they would stand nowhere (F-106).
pub(crate) fn nothing_follows(
    model: &ProjectState,
    place: &str,
    field: &str,
) -> Result<(), ToolError> {
    let drilled = carried::drilled_for(model, place);
    let Some((part, feature)) = drilled.first() else {
        return Ok(());
    };
    let holes: Vec<String> = drilled
        .iter()
        .map(|(part, feature)| format!("{feature} of {part}"))
        .collect();
    let mut err = ToolError::new(
        ErrorCode::RefNotFound,
        format!(
            "{} {} drilled for the component at {place:?}: put another component there, or \
             delete {} first",
            holes.join(", "),
            if holes.len() == 1 { "is" } else { "are" },
            if holes.len() == 1 { "it" } else { "them" },
        ),
    )
    .in_part(part)
    .at_feature(feature)
    .at_reference(place);
    err.field = Some(field.into());
    Err(err)
}

/// The places on an element of the skeleton, in order.
pub fn places_on(model: &ProjectState, element: &str) -> Vec<String> {
    model
        .placements()
        .filter(|(_, placement)| {
            let across = placement.on.mirrored().map(|on| on.across.as_str());
            placement.on.skeleton() == Some(element) || across == Some(element)
        })
        .map(|(id, _)| id.to_string())
        .collect()
}

/// The interfaces on an element of the skeleton, in order (F-118).
pub fn interfaces_on(model: &ProjectState, element: &str) -> Vec<String> {
    model
        .interfaces()
        .filter(|(_, interface)| interface.on.skeleton == element)
        .map(|(name, _)| name.to_string())
        .collect()
}

pub(crate) fn record(part: Option<&str>, text: &str, ctx: &Context) -> Intent {
    Intent {
        part: part.map(str::to_string),
        feature: None,
        text: text.to_string(),
        author: author(ctx.actor),
        // The command path stamps the time (NF-09).
        at: String::new(),
    }
}

/// The element a call describes, as `skeleton.json` holds it, or `None`
/// for a call that removes it.
fn element(input: &SetSkeletonInput) -> Result<Option<Element>, ToolError> {
    let (kind, fields) = if let Some(plane) = &input.plane {
        ("plane", fields_of(plane))
    } else if let Some(axis) = &input.axis {
        ("axis", fields_of(axis))
    } else if let Some(point) = &input.point_mm {
        ("point", fields_of(&json!({ "at_mm": point })))
    } else if let Some(space) = &input.space {
        ("space", fields_of(space))
    } else {
        return Ok(None);
    };
    let mut fields = fields;
    fields.insert("kind".into(), json!(kind));
    read(fields, "name").map(Some)
}

/// The placement a call describes, as `assembly.json` holds it, or `None`
/// for a call that takes the part out.
fn placement(input: &PlacePartInput) -> Result<Option<Placement>, ToolError> {
    if input.on.is_none() {
        return Ok(None);
    }
    let mut fields = fields_of(input);
    // The place's name, and what the part is rather than where.
    for field in ["place", "intent", "component", "length"] {
        fields.remove(field);
    }
    // Zeros say nothing, so the file leaves them out.
    for (field, zero) in [("offset", "0 mm"), ("turn", "0 deg")] {
        if fields
            .get(field)
            .and_then(Value::as_array)
            .is_some_and(|all| all.iter().all(|one| one == zero))
        {
            fields.remove(field);
        }
    }
    read(fields, "on").map(Some)
}

/// An input's fields as the project's files store them: units out of the
/// names, numbers into quantities with their unit.
pub(crate) fn fields_of<T: Serialize>(input: &T) -> Map<String, Value> {
    match serde_json::to_value(input).map(|value| to_graph("", &value)) {
        Ok(Value::Object(fields)) => fields,
        Ok(_) | Err(_) => Map::new(),
    }
}

fn read<T: DeserializeOwned>(fields: Map<String, Value>, field: &str) -> Result<T, ToolError> {
    serde_json::from_value(Value::Object(fields))
        .map_err(|err| ToolError::invalid(field, err.to_string()))
}

/// An element as `set_skeleton@1` takes it, but for its name: what the
/// window's form starts from.
pub fn element_input(element: &Element) -> Map<String, Value> {
    let mut input = Map::new();
    match element {
        Element::Plane { plane, offset } => {
            let mut fields = Map::new();
            fields.insert("plane".into(), json!(plane));
            if let Some(offset) = offset {
                fields.insert("offset_mm".into(), input_quantity(&json!(offset), "mm"));
            }
            input.insert("plane".into(), Value::Object(fields));
        }
        Element::Axis { axis, through } => {
            let through = input_quantity(&json!(through), "mm");
            input.insert(
                "axis".into(),
                json!({ "axis": axis, "through_mm": through }),
            );
        }
        Element::Point { at } => {
            input.insert("point_mm".into(), input_quantity(&json!(at), "mm"));
        }
        Element::Space { from, to } => {
            let corner = |at| input_quantity(&json!(at), "mm");
            input.insert(
                "space".into(),
                json!({ "from_mm": corner(from), "to_mm": corner(to) }),
            );
        }
    }
    input
}

/// A placement as `place_part@1` takes it, but for the place's name. A
/// mirrored place has nothing of its own but its part: `mirror_part@1` made it.
pub fn place_input(placement: &Placement) -> Map<String, Value> {
    let Ok(Value::Object(mut input)) = serde_json::to_value(placement) else {
        return Map::new();
    };
    if placement.on.mirrored().is_some() {
        input.remove("on");
    }
    for (field, name, unit) in [("offset", "offset_mm", "mm"), ("turn", "turn_deg", "deg")] {
        if let Some(value) = input.remove(field) {
            input.insert(name.into(), input_quantity(&value, unit));
        }
    }
    input
}

/// The place of a layout's slot as `place_part@1` takes it, but for the
/// component and why it is there.
pub fn slot_input(slot: &Slot) -> Map<String, Value> {
    let mut input = place_input(&slot.place);
    if let Some(length) = &slot.length {
        input.insert("length_mm".into(), input_quantity(&json!(length), "mm"));
    }
    input
}

/// The core's error on an element, at the input's own field.
pub(crate) fn at_input(err: Error, element: &Element) -> ToolError {
    let field = match &err {
        Error::Skeleton { field, .. } => match element {
            Element::Plane { .. } => "plane.offset_mm".to_string(),
            Element::Axis { .. } => with_unit("axis.", field, "_mm"),
            Element::Point { .. } => format!("point_mm{}", index(field)),
            Element::Space { .. } => with_unit("space.", field, "_mm"),
        },
        _ => "name".to_string(),
    };
    let message = match &err {
        Error::Skeleton { message, .. } => message.clone(),
        other => other.to_string(),
    };
    let mut out = ToolError::invalid(field, message);
    out.why = Why::of(&err);
    out
}

/// The core's error on a placement, at the input's own field.
pub(crate) fn at_place(err: Error) -> ToolError {
    let field = match &err {
        Error::Placement { field, .. } if field.starts_with("offset") => {
            with_unit("", field, "_mm")
        }
        Error::Placement { field, .. } if field.starts_with("turn") => with_unit("", field, "_deg"),
        Error::Placement { field, .. } => field.clone(),
        Error::PlacementReference { fault, .. } => fault.field().to_string(),
        _ => "on".to_string(),
    };
    let mut err = from_core(err);
    err.field = Some(field);
    err
}

/// `through[1]` as an input names it: `axis.through_mm[1]`.
fn with_unit(prefix: &str, field: &str, unit: &str) -> String {
    let index = index(field);
    let name = field.strip_suffix(index).unwrap_or(field);
    format!("{prefix}{name}{unit}{index}")
}

/// The `[1]` of `through[1]`.
fn index(field: &str) -> &str {
    field.find('[').map_or("", |at| &field[at..])
}

/// One line on an element for the model's summary, such as
/// `axis Y through 215 mm, 0 mm, 30 mm` (F-307): its values as written, so
/// the model sees which parameters it hangs on.
pub fn element_line(element: &Element) -> String {
    match element {
        Element::Plane { plane, offset } => {
            let plane = json!(plane);
            let plane = plane.as_str().unwrap_or_default();
            match offset {
                Some(offset) => format!("plane {plane} offset {offset}"),
                None => format!("plane {plane}"),
            }
        }
        Element::Axis { axis, through } => format!(
            "axis {} through {}",
            json!(axis).as_str().unwrap_or_default(),
            through.join(", ")
        ),
        Element::Point { at } => format!("point {}", at.join(", ")),
        Element::Space { from, to } => {
            format!("space from {} to {}", from.join(", "), to.join(", "))
        }
    }
}

/// One line on a place for the model's summary, such as
/// `wheel by bore.wall on front_axle, offset 0 mm, track / 2, 0 mm`.
pub fn place_line(placement: &Placement) -> String {
    use acw_core::assembly::Anchor;
    if let Some(on) = placement.on.mirrored() {
        return format!(
            "{} in the mirror image of {}, across {}",
            placement.part, on.mirrored, on.across
        );
    }
    let by = match &placement.anchor {
        None => String::new(),
        Some(Anchor::Axis(anchor)) => {
            format!(
                " by its axis {}",
                json!(anchor.axis).as_str().unwrap_or_default()
            )
        }
        Some(Anchor::Face(anchor)) => format!(" by {}", anchor.face),
    };
    let on = match placement.on.interface() {
        Some(name) => format!("interface {name}"),
        None => placement.on.name().to_string(),
    };
    let mut line = format!("{}{by} on {on}", placement.part);
    if placement.flip {
        line.push_str(", flipped");
    }
    for (what, values) in [("offset", &placement.offset), ("turn", &placement.turn)] {
        if let Some(values) = values {
            line.push_str(&format!(", {what} {}", values.join(", ")));
        }
    }
    line
}

/// Where a part stands, for `place_part@1`'s measurements: its origin, and
/// the box around its own box.
pub(crate) fn stands(
    pose: &acw_core::Pose,
    size: Option<([f64; 3], [f64; 3])>,
) -> Map<String, Value> {
    let mut measure = Map::new();
    measure.insert("origin_mm".into(), json!(pose.move_mm));
    if let Some((min, max)) = size {
        let (min, max) = pose.box_of(min, max);
        let bbox = types::BBox {
            min,
            max,
            size: std::array::from_fn(|i| max[i] - min[i]),
        };
        measure.insert("bbox_mm".into(), json!(bbox));
    }
    measure
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a form starts from makes the same element and place again.
    #[test]
    fn an_element_and_a_place_come_back_from_their_inputs() {
        for written in [
            json!({ "plane": { "plane": "XY" } }),
            json!({ "plane": { "plane": "YZ", "offset_mm": { "expr": "wheelbase / 2" } } }),
            json!({ "axis": { "axis": "Y", "through_mm": [{ "expr": "wheelbase / 2" }, 0.0, 30.5] } }),
            json!({ "point_mm": [1.0, -2.0, { "expr": "axle_h" }] }),
            json!({ "space": {
                "from_mm": [-72.0, 0.0, { "expr": "floor" }],
                "to_mm": [72.0, 49.0, { "expr": "floor + 25 mm" }],
            } }),
        ] {
            let mut input = written.clone();
            input["name"] = json!("axle");
            let input: SetSkeletonInput = serde_json::from_value(input).unwrap();
            let made = element(&input).unwrap().unwrap();
            assert_eq!(Value::Object(element_input(&made)), written);
        }
        for written in [
            json!({ "part": "nose", "on": { "skeleton": "nose_tip" } }),
            json!({
                "part": "wheel",
                "on": { "interface": "hub" },
                "anchor": { "face": "bore.wall" },
                "offset_mm": [0.0, { "expr": "track / 2" }, 0.0],
                "turn_deg": [0.0, 0.0, 90.0],
                "flip": true
            }),
        ] {
            let input: PlacePartInput = serde_json::from_value(written.clone()).unwrap();
            let made = placement(&input).unwrap().unwrap();
            assert_eq!(Value::Object(place_input(&made)), written);
        }
    }
}

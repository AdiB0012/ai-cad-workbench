//! `set_interface@1` and `apply_interface@1`: what two parts share where
//! they meet (F-118, F-119; architecture, "Interfaces between parts").
//!
//! The interface is one entry of the project. A part's feature goes `at` it
//! and holds no position, so a change of the interface moves both sides in
//! one change set, and the gate rebuilds each part that takes a side.
//!
//! The feature does hold what the joint gives its side, such as a hole's
//! kind and size or a hook's width, for everything that reads a part's file. So a change of
//! the joint writes these into every feature that takes a side.

use std::collections::BTreeSet;

use acw_core::interface::{
    HOLE_POINTS, Joint, Made, Outline, Side, Taken, Thread, held, seat_in, taken_by,
};
use acw_core::{ChangeSet, Error, Interface, Placement, ProjectState, Why};
use serde_json::{Map, Value, json};

use crate::add::{self, Added};
use crate::assembly::{fields_of, record};
use crate::envelope::Outcome;
use crate::error::{ErrorCode, ToolError};
use crate::fit_feedback::keep_correction;
use crate::motion::nothing_turns;
use crate::policy::Context;
use crate::sketch;
use crate::tools::apply_interface::{self, ApplyInterfaceInput, Item, SideMeasure};
use crate::tools::set_interface::{InterfaceMeasure, JointKind, SetInterfaceInput};
use crate::types::Length;

/// The id of the record of why an interface exists (F-207).
fn intent_record(name: &str) -> String {
    format!("interface.{name}")
}

/// `set_interface@1`: an interface comes, changes or goes.
pub fn set_interface(
    input: &SetInterfaceInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let name = input.name.as_str();
    let taken = taken_by(model, name);
    let was = model.interface(name);
    let mut measure = InterfaceMeasure {
        name: name.to_string(),
        origin_mm: None,
        direction_unit: None,
        used_by: Vec::new(),
        places: Vec::new(),
    };
    let mut affected = Vec::new();
    let mut warnings = Vec::new();
    let mut change = ChangeSet::default();
    if input.removes() {
        if was.is_none() {
            return Err(ToolError::invalid(
                "name",
                format!(
                    "the project has no interface {name:?} to remove; to make one, say what the \
                     two parts share"
                ),
            ));
        }
        in_use(model, name, &taken)?;
        change = change.remove_interface(name);
        if model.intent(&intent_record(name)).is_some() {
            change.intents.insert(intent_record(name), None);
        }
    } else {
        let interface = interface(input, was)?;
        let lies = interface
            .resolve(name, model, &model.params().evaluate())
            .map_err(at_input)?;
        measure.origin_mm = Some(lies.pose.move_mm);
        measure.direction_unit = Some(lies.pose.rotation.map(|row| row[2]));
        if let Some(joint) = &interface.joint {
            known_size(joint)?;
        }
        change = followed(change, model, name, was, &interface, &taken)?;
        measure.used_by = taken
            .iter()
            .map(|t| format!("{}/{}", t.part, t.feature))
            .collect();
        measure.places = places_on(model, name);
        affected = taken.iter().map(|t| t.part.clone()).collect();
        affected.dedup();
        let sized = change.parts.keys().cloned().collect::<BTreeSet<String>>();
        change = change.set_interface(name, interface);
        // F-501: a hole that the new joint sizes from a default fit table is
        // flagged, as when it was added.
        let sized = taken.iter().filter(|t| sized.contains(&t.part));
        warnings.extend(sized.filter_map(|t| {
            add::fit_warning(model, &t.part, &t.feature, &change, &[t.feature.as_str()])
        }));
        if let Some(intent) = &input.intent {
            change = change.add_intent(&intent_record(name), record(None, intent.as_str(), ctx));
        }
    }
    let mut outcome = Outcome::measured(&measure);
    outcome.change = serde_json::to_value(&change).ok();
    outcome.affected = affected;
    outcome.warnings = warnings;
    Ok(outcome)
}

/// Refuse to take away an interface that a part's feature or place needs.
fn in_use(model: &ProjectState, name: &str, taken: &[Taken]) -> Result<(), ToolError> {
    let features = taken.iter().map(|t| format!("{} of {}", t.feature, t.part));
    let places = places_on(model, name)
        .into_iter()
        .map(|place| format!("the place {place}"));
    let users: Vec<String> = features.chain(places).collect();
    if users.is_empty() {
        return nothing_turns(model, name, "name", |joint| joint.is_at_interface(name));
    }
    let mut err = ToolError::new(
        ErrorCode::RefNotFound,
        format!(
            "{name:?} is in use by {}: delete those features, and place the parts elsewhere first",
            users.join(", ")
        ),
    )
    .at_reference(name);
    err.field = Some("name".into());
    Err(err)
}

/// The places on an interface, in order.
pub fn places_on(model: &ProjectState, name: &str) -> Vec<String> {
    model
        .placements()
        .filter(|(_, placement)| placement.on.interface() == Some(name))
        .map(|(id, _)| id.to_string())
        .collect()
}

/// The interface a call describes, as `interfaces.json` holds it: what the
/// call leaves out stays as it `was`.
fn interface(input: &SetInterfaceInput, was: Option<&Interface>) -> Result<Interface, ToolError> {
    let mut fields = match was.map(serde_json::to_value) {
        Some(Ok(Value::Object(fields))) => fields,
        _ => Map::new(),
    };
    let mut given = fields_of(input);
    given.remove("name");
    given.remove("intent");
    if let Some(outline) = &input.outline {
        let shape = given.remove("outline").unwrap_or_default();
        match (outline.is_none(), outline.d_mm.is_some()) {
            (true, _) => fields.remove("outline"),
            (_, true) => given.insert("outline".into(), json!({ "circle": shape })),
            (_, false) => given.insert("outline".into(), json!({ "rect": shape })),
        };
    }
    if let Some(joint) = &input.joint
        && joint.kind == JointKind::Screws
        && joint.into.is_none()
        && let Some(Value::Object(joint)) = given.get_mut("joint")
    {
        // Another size alone leaves what holds the screws.
        let into = match was.and_then(|was| was.joint.as_ref()) {
            Some(Joint::Screws { into, .. }) => *into,
            _ => Thread::HeatInsert,
        };
        joint.insert("into".into(), json!(into));
    }
    fields.extend(given);
    // Screws and pins point nowhere, so places that stay for them say it no
    // longer. Along the first axis says nothing either.
    let points_nowhere = input.holes.is_none()
        && (input.joint.as_ref())
            .is_some_and(|joint| matches!(joint.kind, JointKind::Screws | JointKind::Pins));
    let holes = fields.get_mut("holes").and_then(Value::as_array_mut);
    for hole in holes.into_iter().flatten().filter_map(Value::as_object_mut) {
        if points_nowhere || hole.get("toward") == Some(&json!("0 deg")) {
            hole.remove("toward");
        }
    }
    // Zeros say nothing, so the file leaves them out.
    for (field, zero) in [("at", json!(["0 mm", "0 mm"])), ("turn", json!("0 deg"))] {
        if fields.get(field) == Some(&zero) {
            fields.remove(field);
        }
    }
    if input.holes.as_ref().is_some_and(Vec::is_empty) {
        fields.remove("holes");
        fields.remove("joint");
    }
    if !fields.contains_key("on") {
        return Err(ToolError::invalid(
            "on",
            "a new interface needs on, the plane of the skeleton it lies on, such as \
             {\"skeleton\": \"deck\"}; set_skeleton makes one",
        ));
    }
    let read: Interface = serde_json::from_value(Value::Object(fields))
        .map_err(|err| ToolError::invalid("name", err.to_string()))?;
    match read.problem() {
        None => Ok(read),
        Some(problem) => Err(ToolError::invalid(
            if read.holes.is_empty() || read.joint.is_some() {
                "holes"
            } else {
                "joint"
            },
            problem,
        )),
    }
}

/// Refuse a size the standard parts lack before a part asks for it: the
/// message then says which sizes there are (AD-04).
fn known_size(joint: &Joint) -> Result<(), ToolError> {
    let Joint::Screws { size, into } = joint else {
        return Ok(());
    };
    use acw_core::graph::HoleKind;
    use acw_rules::standard::NutStyle;
    let parts = acw_rules::standard::builtin().map_err(|e| ToolError::denied(e.to_string()))?;
    let thread = size.split('x').next().unwrap_or(size);
    let held = match into.hole() {
        HoleKind::HeatInsert => parts.insert(size).map(drop),
        HoleKind::CaptiveNut => parts.nut(NutStyle::Hex, thread).map(drop),
        _ => Ok(()),
    };
    parts
        .thread(thread)
        .map(drop)
        .and(held)
        .map_err(|e| ToolError::invalid("joint.size", e.to_string()))
}

/// `change` with every feature that takes a side of the interface made as
/// its new joint says.
fn followed(
    mut change: ChangeSet,
    model: &ProjectState,
    name: &str,
    was: Option<&Interface>,
    now: &Interface,
    taken: &[Taken],
) -> Result<ChangeSet, ToolError> {
    let had = was.and_then(|was| was.joint.as_ref());
    let holes = |t: &&Taken| t.side.is_some();
    if let Some(first) = taken.iter().find(holes) {
        let kind = |joint: Option<&Joint>| joint.map(Joint::kind);
        if had.is_some() && kind(had) != kind(now.joint.as_ref()) {
            return Err(ToolError::invalid(
                if now.joint.is_none() {
                    "holes"
                } else {
                    "joint.kind"
                },
                format!(
                    "{} of {} makes what {name:?} asks for now, {}, and each kind of joint has \
                     features of its own: delete the features that take a side of it first",
                    first.feature,
                    first.part,
                    kind(had).unwrap_or_default(),
                ),
            )
            .in_part(&first.part)
            .at_feature(&first.feature));
        }
    }
    let Some(joint) = now.joint.as_ref().filter(|joint| had != Some(*joint)) else {
        return Ok(change);
    };
    let parts: BTreeSet<&str> = taken.iter().map(|t| t.part.as_str()).collect();
    for part in parts {
        let Some(mut graph) = model.part(part).cloned() else {
            continue; // taken_by() read the parts of this model
        };
        let mut wrote = false;
        for t in taken.iter().filter(|t| t.part == part) {
            let (Some(side), Some(features)) = (
                t.side,
                graph.get_mut("features").and_then(Value::as_array_mut),
            ) else {
                continue;
            };
            let Some(at) = crate::edit::position(features, &t.feature) else {
                continue;
            };
            let type_name = features[at]["type"].as_str().unwrap_or_default();
            let sides = joint.side(side);
            if let Some(made) = sides.iter().find(|made| made.type_name() == type_name) {
                features[at] = made_so(&features[at], made);
                wrote = true;
            }
        }
        if wrote {
            change = change.set_part(part, graph);
        }
    }
    Ok(change)
}

/// What a side has, as the fields a feature of the graph holds.
fn made(side: &Made<'_>) -> Map<String, Value> {
    let words = side.words().into_iter();
    let sizes = side
        .sizes()
        .into_iter()
        .map(|(field, mm)| (field, json!(mm)));
    let fields = words.chain(sizes);
    fields.map(|(field, value)| (field.into(), value)).collect()
}

/// `feature`, which takes a side of an interface, as its new joint makes it.
fn made_so(feature: &Value, side: &Made<'_>) -> Value {
    let mut out = feature.as_object().cloned().unwrap_or_default();
    for field in held(feature) {
        out.remove(*field);
    }
    out.extend(made(side));
    // F-904: a correction is for the fit the print showed.
    keep_correction(feature, &mut out);
    Value::Object(out)
}

/// `apply_interface@1`: a part takes a side of an interface, or draws its
/// outline.
pub fn apply_interface(
    input: &ApplyInterfaceInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let (part, name) = (input.part.as_str(), input.interface.as_str());
    if model.part(part).is_none() {
        return Err(ToolError::invalid(
            "part",
            format!("there is no part {part:?}"),
        ));
    }
    let Some(interface) = model.interface(name) else {
        let known: Vec<&str> = model.interfaces().map(|(name, _)| name).collect();
        let known = if known.is_empty() {
            "it has none yet; set_interface makes one".to_string()
        } else {
            format!("it has {}", known.join(", "))
        };
        return Err(ToolError::invalid(
            "interface",
            format!("the project has no interface {name:?}: {known}"),
        ));
    };
    let place = placed(input, model)?;
    let mut with_place = model.clone();
    if let Some(place) = &place {
        with_place
            .apply(&ChangeSet::default().set_placement(part, place.clone()))
            .map_err(|err| ToolError::invalid("part", err.to_string()))?;
    }
    // A part that stands where the app cannot tell the interface in it is
    // refused here, with what to do.
    seat_in(&with_place, &with_place.params().evaluate(), name, part)
        .map_err(|why| ToolError::invalid("part", why).in_part(part))?;
    let side = match input.side {
        apply_interface::Side::Base => Side::Base,
        apply_interface::Side::Attached => Side::Attached,
    };
    let features = match (input.item(), &interface.joint, &interface.outline) {
        (Item::Holes, Some(joint), _) => {
            let at = json!({ "interface": name, "item": HOLE_POINTS, "side": side });
            let one = |made_: &Made<'_>| {
                let mut fields = made(made_);
                fields.insert("at".into(), at.clone());
                (made_.type_name(), fields)
            };
            joint.side(side).iter().map(one).collect()
        }
        (Item::Outline, _, Some(_)) => {
            let outline = json!([{ "id": "o", "outline": { "interface": name } }]);
            vec![("sketch", Map::from_iter([("entities".into(), outline)]))]
        }
        (item, _, _) => {
            let what = match item {
                Item::Holes => "holes",
                Item::Outline => "outline",
            };
            return Err(ToolError::invalid(
                "item",
                format!("interface {name:?} has no {what}; set_interface gives it some"),
            ));
        }
    };
    let added = one_or_two(input, features, ctx, model)?;
    Ok(measured(input, model, added, place))
}

/// What a call that takes a side adds.
struct Sided {
    /// The type of the feature the call names.
    kind: &'static str,
    added: Added,
    /// The id of the second feature its joint needs.
    with: Option<String>,
}

/// Adds `features`, which one side of a joint has, to the call's part. The
/// first gets the call's id, and the ridge or the groove that clicks in
/// beside it `<id>_catch`. That one comes before it in the part: a slot may
/// divide the face that both are on.
fn one_or_two(
    input: &ApplyInterfaceInput,
    features: Vec<(&'static str, Map<String, Value>)>,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Sided, ToolError> {
    let mut before = model.clone();
    let mut change = ChangeSet::default();
    let mut with = None;
    let mut first = None;
    for (i, (kind, mut fields)) in features.into_iter().enumerate().rev() {
        let id = match i {
            0 => input.id.as_str().to_string(),
            _ => format!("{}_catch", input.id.as_str()),
        };
        let common = json!({
            "part": input.part, "id": id, "intent": input.intent, "on": input.on,
            "body": input.body,
        });
        if let Value::Object(common) = common {
            fields.extend(common.into_iter().filter(|(_, value)| !value.is_null()));
        }
        let mut added = add::added(kind, &fields, ctx, &before)?;
        added
            .change
            .intents
            .extend(std::mem::take(&mut change.intents));
        before
            .apply(&added.change)
            .map_err(|err| ToolError::invalid("id", err.to_string()))?;
        if i == 0 {
            first = Some((kind, added));
        } else {
            change = added.change;
            with = Some(id);
        }
    }
    let (kind, added) =
        first.ok_or_else(|| ToolError::denied("the joint of the interface makes nothing"))?;
    Ok(Sided { kind, added, with })
}

/// The place a call makes for a part that stands nowhere: on the interface,
/// with the call's point at the interface's middle.
fn placed(
    input: &ApplyInterfaceInput,
    model: &ProjectState,
) -> Result<Option<Placement>, ToolError> {
    let part = input.part.as_str();
    if let Some((id, held)) = model.placements().find(|(_, held)| held.part == part) {
        return match &input.at_mm {
            None => Ok(None),
            Some(_) => Err(ToolError::invalid(
                "at_mm",
                format!(
                    "{part} stands already, at {id:?} on {:?}, so where the interface lies in it \
                     is known; leave at_mm out",
                    held.on.name()
                ),
            )
            .in_part(part)),
        };
    }
    if input.at_mm.is_none() && input.side == apply_interface::Side::Base {
        return Err(ToolError::invalid(
            "at_mm",
            format!(
                "{part} stands nowhere yet, so the app cannot tell where the interface lies in \
                 it: place it on the skeleton with place_part first, or give at_mm, the point of \
                 it that goes to the interface's middle"
            ),
        )
        .in_part(part));
    }
    let mut place = json!({ "part": part, "on": { "interface": input.interface } });
    let back = |mm: &Length| match json!(mm) {
        Value::Number(n) => json!(-n.as_f64().unwrap_or_default()),
        given => match given.get("expr").and_then(Value::as_str) {
            Some(expr) => json!({ "expr": format!("-({expr})") }),
            None => given,
        },
    };
    if let Some(at) = &input.at_mm {
        let offset = crate::edit::to_graph("offset_mm", &json!(at.each_ref().map(back)));
        let zero = |one: &Value| matches!(one.as_str(), Some("0 mm" | "-0 mm"));
        if !offset.as_array().is_some_and(|all| all.iter().all(zero)) {
            place["offset"] = offset;
        }
    }
    serde_json::from_value(place)
        .map(Some)
        .map_err(|err| ToolError::invalid("at_mm", err.to_string()))
}

/// What a call that takes a side reports: the rules engine's numbers and the
/// ids of the holes, beside what the rebuild measures.
fn measured(
    input: &ApplyInterfaceInput,
    model: &ProjectState,
    sided: Sided,
    place: Option<Placement>,
) -> Outcome {
    let Sided {
        kind,
        mut added,
        with,
    } = sided;
    let placed = place.is_some();
    if let Some(place) = place {
        added.change = added.change.set_placement(input.part.as_str(), place);
    }
    let change = added.change.clone();
    let built = add::built(model, &added);
    let feature = built
        .as_ref()
        .and_then(|(request, _)| add::feature_in(request, input.id.as_str()));
    let number = |key: &str| feature.as_ref().and_then(|f| f.get(key)?.as_f64());
    let points = feature.as_ref().and_then(|f| f.get("points")?.as_array());
    let ids = points
        .into_iter()
        .flatten()
        .filter_map(|p| p.get("id")?.as_str());
    let through = feature.as_ref().is_some_and(|f| f["through"] == true);
    let measure = SideMeasure {
        made: kind.to_string(),
        with: with.clone(),
        holes: ids.map(str::to_string).collect(),
        kind: feature
            .as_ref()
            .and_then(|f| Some(f.get("kind")?.as_str()?.to_string())),
        d_mm: number("diameter_mm"),
        depth_mm: number("depth_mm")
            .or(number("length_mm"))
            .filter(|_| !through),
        thickness_mm: number("thickness_mm"),
        fit_source: None,
        area_mm2: feature
            .as_ref()
            .filter(|_| kind == "sketch")
            .and_then(|sketch| sketch::measure(sketch).area_mm2),
        place: placed.then(|| input.part.as_str().to_string()),
        volume_mm3: None,
        volume_change_mm3: None,
        bbox_mm: None,
        faces_made: Vec::new(),
    };
    let own = Outcome::measured(&measure);
    // With a second feature the names of both count as made.
    let mut outcome = add::rebuilt(added, with.is_some());
    outcome.measure = own.measure;
    if kind == "sketch" {
        // A sketch has no volume, and its part may have no body yet.
        outcome.measure_from = None;
    } else if let Some((_, fits)) = &built {
        add::fit_measure(&mut outcome, fits, input.id.as_str());
    }
    if let Some(with) = &with {
        let part = input.part.as_str();
        outcome
            .warnings
            .extend(add::fit_warning(model, part, with, &change, &[with]));
    }
    outcome
}

/// The core's error on an interface, at the input's own field.
fn at_input(err: Error) -> ToolError {
    let why = Why::of(&err);
    let mut out = match err {
        Error::Interface {
            field,
            message,
            gone,
            ..
        } => {
            let field = input_field(&field);
            match gone {
                Some(element) => {
                    let mut err =
                        ToolError::new(ErrorCode::RefNotFound, message).at_reference(element);
                    err.field = Some(field);
                    err
                }
                None => ToolError::invalid(field, message),
            }
        }
        other => ToolError::invalid("name", other.to_string()),
    };
    out.why = why;
    out
}

/// `holes[1].at[0]` as an input names it: `holes[1].at_mm[0]`.
pub(crate) fn input_field(field: &str) -> String {
    let (path, last) = field.rsplit_once('.').unwrap_or(("", field));
    let (name, index) = last.split_at(last.find('[').unwrap_or(last.len()));
    let name = match name {
        "turn" | "toward" => format!("{name}_deg"),
        "skeleton" => name.to_string(),
        other => format!("{other}_mm"),
    };
    // An outline's two shapes are one object in the call.
    match path {
        "" => format!("{name}{index}"),
        "outline.rect" | "outline.circle" => format!("outline.{name}{index}"),
        path => format!("{path}.{name}{index}"),
    }
}

/// An interface as `set_interface@1` takes it, but for its name: what the
/// window's form starts from.
pub fn interface_input(interface: &Interface) -> Map<String, Value> {
    let Ok(mut written) = serde_json::to_value(interface) else {
        return Map::new();
    };
    // The file names the shape of the outline; the call's sizes say it.
    if let Some(outline) = &interface.outline {
        written["outline"] = match outline {
            Outline::Rect(rect) => json!(rect),
            Outline::Circle(circle) => json!(circle),
        };
    }
    match crate::edit::to_input(&written) {
        Value::Object(fields) => fields,
        _ => Map::new(),
    }
}

/// One line on an interface for the model's summary (F-307), such as
/// `on deck at front_x, 0 mm, 2 screws M3 into heat_insert at a (-15 mm,
/// 0 mm), b (15 mm, 0 mm), outline 40 mm x 30 mm; base chassis; attached
/// mount`. The whole pattern is in it, since a call that moves one hole gives
/// them all.
pub fn interface_line(interface: &Interface, taken: &[Taken]) -> String {
    let mut line = format!("on {}", interface.on.skeleton);
    if let Some(at) = &interface.at {
        line.push_str(&format!(" at {}", at.join(", ")));
    }
    if let Some(turn) = &interface.turn {
        line.push_str(&format!(" turned {turn}"));
    }
    let word = |value: Value| value.as_str().unwrap_or_default().to_string();
    let count = interface.holes.len();
    match &interface.joint {
        None => {}
        Some(Joint::Screws { size, into }) => line.push_str(&format!(
            ", {count} screws {size} into {}",
            word(json!(into))
        )),
        Some(Joint::Pins {
            diameter,
            length,
            fit,
        }) => line.push_str(&format!(
            ", {count} pins {diameter} x {length} {}",
            word(json!(fit))
        )),
        Some(joint) => {
            line.push_str(&format!(", {count} {}", joint.kind()));
            for (field, size) in joint.sizes() {
                line.push_str(&format!(" {field} {size}"));
            }
            let words = serde_json::to_value(joint).unwrap_or_default();
            for field in ["use", "fit"] {
                if let Some(word) = words[field].as_str() {
                    line.push_str(&format!(" {field} {word}"));
                }
            }
        }
    }
    let points = interface.joint.as_ref().is_some_and(Joint::points);
    for (i, hole) in interface.holes.iter().enumerate() {
        let before = if i == 0 { " at" } else { "," };
        line.push_str(&format!("{before} {} ({})", hole.id, hole.at.join(", ")));
        if points {
            let toward = hole.toward.as_deref().unwrap_or("0 deg");
            line.push_str(&format!(" toward {toward}"));
        }
    }
    match &interface.outline {
        None => {}
        Some(Outline::Rect(rect)) => {
            line.push_str(&format!(", outline {} x {}", rect.length, rect.width));
            if let Some(radius) = &rect.corner_radius {
                line.push_str(&format!(", corners {radius}"));
            }
        }
        Some(Outline::Circle(circle)) => line.push_str(&format!(", outline round {}", circle.d)),
    }
    for side in Side::BOTH {
        let of = taken.iter().filter(|t| t.side == Some(side));
        let parts: BTreeSet<&str> = of.map(|t| t.part.as_str()).collect();
        if !parts.is_empty() {
            let parts: Vec<&str> = parts.into_iter().collect();
            line.push_str(&format!("; {} {}", side.word(), parts.join(", ")));
        }
    }
    line
}

/// `err`, with the interface offered when what failed is a feature that
/// names a face of another part: a part never does (F-119), since that part
/// could change without anyone asking this one.
pub(crate) fn names_another_part(mut err: ToolError, model: &ProjectState) -> ToolError {
    let Some(Foreign {
        part,
        owner,
        face,
        by_name,
    }) = foreign_face(&err, model)
    else {
        return err;
    };
    let shared = model
        .interfaces()
        .find(|(name, _)| taken_by(model, name).iter().any(|t| t.part == owner))
        .map(|(name, _)| name);
    let advice = match shared {
        Some(name) => format!(
            "take a side of the interface {name:?} with apply_interface, which {owner} takes too"
        ),
        None => format!(
            "define where {part} and {owner} meet with set_interface, and give each its side with \
             apply_interface"
        ),
    };
    err.message = if by_name {
        format!(
            "{face:?} is a face of {owner}, and a part never names another part's faces: {advice}"
        )
    } else {
        // Two parts may have a feature of one name, so this can be a slip in
        // the name of a face of its own: what went wrong is said first.
        format!(
            "{}; if you mean the face of {owner}, a part never names another part's faces: {advice}",
            err.message
        )
    };
    err.bare = None;
    err
}

/// A face that a failing feature names and its own part lacks.
struct Foreign {
    part: String,
    /// The part that has a feature of that name.
    owner: String,
    face: String,
    /// The reference names the other part itself, as in `chassis/floor.end`.
    by_name: bool,
}

fn foreign_face(err: &ToolError, model: &ProjectState) -> Option<Foreign> {
    let part = err.part.as_deref()?;
    let field = err.field.as_deref()?;
    let features = |part: &str| model.part(part)?.get("features")?.as_array();
    let own = features(part)?;
    let feature = own
        .iter()
        .find(|f| f["id"].as_str() == err.feature.as_deref())?;
    let face = crate::edit::field_at(feature, field)?.as_str()?;
    let first = face.split(['.', '/', '[']).next()?;
    if first == face || crate::edit::position(own, first).is_some() {
        return None;
    }
    let mut others = model.part_ids().filter(|other| *other != part);
    let by_name = model.part(first).is_some();
    let owner = if by_name {
        first
    } else {
        others.find(|other| {
            features(other).is_some_and(|all| crate::edit::position(all, first).is_some())
        })?
    };
    (owner != part).then(|| Foreign {
        part: part.to_string(),
        owner: owner.to_string(),
        face: face.to_string(),
        by_name,
    })
}

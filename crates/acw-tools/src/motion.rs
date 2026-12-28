//! `set_moving_joint@1`: what turns, slides or swings between the placed
//! parts (F-111; architecture, "Moving joints").
//!
//! The core holds the joint and works out where the parts stand once it is
//! moved ([`acw_core::motion`]). Where a joint at a face lies comes from the
//! part's rebuild, so the rebuild gate finds that out, and refuses a change
//! that takes a joint's place, face or element away ([`crate::geometry`]).

use acw_core::motion::{At, Kind, MovingJoint};
use acw_core::{ChangeSet, Error, ProjectState, Why};
use serde_json::{Map, Value, json};

use crate::assembly::{fields_of, record};
use crate::core_executor::from_core;
use crate::edit::input_quantity;
use crate::envelope::Outcome;
use crate::error::{ErrorCode, ToolError};
use crate::policy::Context;
use crate::tools::set_moving_joint::{MotionKind, MotionMeasure, SetMovingJointInput};

/// The id of the record of why a joint exists (F-207).
fn intent_record(name: &str) -> String {
    format!("joint.{name}")
}

/// `set_moving_joint@1`: a joint comes, changes or goes.
pub fn set_moving_joint(
    input: &SetMovingJointInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let name = input.name.as_str();
    let mut measure = MotionMeasure {
        name: name.to_string(),
        kind: input.kind,
        point_mm: None,
        direction_unit: None,
        range_deg: None,
        range_mm: None,
        carries: Vec::new(),
        in_loop_with: Vec::new(),
        travel_deg: None,
        travel_mm: None,
        travel_ends_at: None,
    };
    let Some(kind) = input.kind else {
        if model.joint(name).is_none() {
            return Err(ToolError::invalid(
                "name",
                format!(
                    "the project has no moving joint {name:?} to remove; to make one, give its \
                     kind and what it moves"
                ),
            ));
        }
        let mut outcome = Outcome::measured(&measure);
        let change = without(ChangeSet::default(), model, &[name.to_string()]);
        outcome.change = serde_json::to_value(&change).ok();
        return Ok(outcome);
    };
    let joint = joint(input, kind)?;
    let at = |err| at_input(joint.kind, err);
    let part = joint.links(name, model).map_err(at)?.part.clone();
    // Where a face lies only the rebuild says: the gate looks at it.
    let range = joint
        .resolve(name, model, &model.params().evaluate())
        .map_err(at)?;
    let range = range.filter(|range| !range.free);
    let range = range.map(|range| [range.lowest, range.highest]);
    match kind {
        MotionKind::Slider => measure.range_mm = range,
        _ => measure.range_deg = range,
    }
    let mut change = ChangeSet::default().set_joint(name, joint);
    let mut after = model.clone();
    after
        .apply(&change)
        .map_err(|err| ToolError::invalid("name", err.to_string()))?;
    let moves = input.moves.as_ref().map_or("", |moves| moves.as_str());
    measure.carries = acw_core::motion::carried(&after, moves);
    if let Some(intent) = &input.intent {
        change = change.add_intent(&intent_record(name), record(None, intent.as_str(), ctx));
    }
    let mut outcome = Outcome::measured(&measure);
    outcome.change = serde_json::to_value(&change).ok();
    outcome.affected = vec![part];
    outcome.measure_joint = Some(name.to_string());
    Ok(outcome)
}

/// `change` that takes the joints `names` away as well, with the records of
/// why they were there.
pub(crate) fn without(mut change: ChangeSet, model: &ProjectState, names: &[String]) -> ChangeSet {
    for name in names {
        change = change.remove_joint(name);
        if model.intent(&intent_record(name)).is_some() {
            change.intents.insert(intent_record(name), None);
        }
    }
    change
}

/// The joints that `uses` says yes to, in order.
pub(crate) fn joints_that(
    model: &ProjectState,
    uses: impl Fn(&MovingJoint) -> bool,
) -> Vec<String> {
    model
        .joints()
        .filter(|(_, joint)| uses(joint))
        .map(|(name, _)| name.to_string())
        .collect()
}

/// Refuse to take away what the joints that `uses` says yes to need: they
/// would turn about nothing (F-106). `gone` is its name and `field` the
/// call's own.
pub(crate) fn nothing_turns(
    model: &ProjectState,
    gone: &str,
    field: &str,
    uses: impl Fn(&MovingJoint) -> bool,
) -> Result<(), ToolError> {
    let joints = joints_that(model, uses);
    if joints.is_empty() {
        return Ok(());
    }
    let mut err = ToolError::new(
        ErrorCode::RefNotFound,
        format!(
            "{gone:?} is in use by {} {}: change or remove {} with set_moving_joint first",
            if joints.len() == 1 {
                "the moving joint"
            } else {
                "the moving joints"
            },
            joints.join(", "),
            if joints.len() == 1 { "it" } else { "them" },
        ),
    )
    .at_reference(gone);
    err.field = Some(field.into());
    Err(err)
}

/// The joint a call describes, as `assembly.json` holds it.
fn joint(input: &SetMovingJointInput, kind: MotionKind) -> Result<MovingJoint, ToolError> {
    let mut fields = fields_of(input);
    fields.remove("name");
    fields.remove("intent");
    let range = fields.remove("range");
    let tilt = fields.remove("tilt");
    if let Some(Value::Array(ends)) = range
        && let Ok([lowest, highest]) = <[Value; 2]>::try_from(ends)
    {
        fields.insert("lowest".into(), lowest);
        fields.insert("highest".into(), highest);
    }
    if let Some(tilt) = tilt {
        fields.insert("highest".into(), tilt);
    }
    let read: MovingJoint = serde_json::from_value(Value::Object(fields))
        .map_err(|err| ToolError::invalid("kind", err.to_string()))?;
    debug_assert_eq!(json!(read.kind), json!(kind));
    match read.problem() {
        None => Ok(read),
        Some(problem) => Err(ToolError::invalid(
            if read.on.as_ref() == Some(&read.moves) {
                "on"
            } else {
                "kind"
            },
            problem,
        )),
    }
}

/// The core's error on a joint, at the input's own field.
fn at_input(kind: Kind, err: Error) -> ToolError {
    let field = match &err {
        Error::Joint { field, .. } => input_field(kind, field),
        Error::JointReference { field, .. } => (*field).to_string(),
        _ => "name".to_string(),
    };
    let why = Why::of(&err);
    let mut out = from_core(err);
    out.field = Some(field);
    out.why = why;
    out
}

/// `highest` as an input names it: `range_deg[1]`.
pub(crate) fn input_field(kind: Kind, field: &str) -> String {
    let unit = match kind {
        Kind::Slider => "mm",
        _ => "deg",
    };
    match (kind, field) {
        (Kind::Ball, "highest") => "tilt_deg".to_string(),
        (_, "lowest") => format!("range_{unit}[0]"),
        (_, "highest") => format!("range_{unit}[1]"),
        (_, other) => other.to_string(),
    }
}

/// A joint as `set_moving_joint@1` takes it, but for its name: what the
/// window's form starts from.
pub fn joint_input(joint: &MovingJoint) -> Map<String, Value> {
    let Ok(Value::Object(mut input)) = serde_json::to_value(joint) else {
        return Map::new();
    };
    let unit = if joint.kind == Kind::Slider {
        "mm"
    } else {
        "deg"
    };
    let quantity = |value: Option<Value>| value.map(|value| input_quantity(&value, unit));
    let lowest = quantity(input.remove("lowest"));
    let highest = quantity(input.remove("highest"));
    match (lowest, highest) {
        (Some(lowest), Some(highest)) => {
            input.insert(format!("range_{unit}"), json!([lowest, highest]));
        }
        (None, Some(tilt)) => {
            input.insert("tilt_deg".into(), tilt);
        }
        (_, None) => {}
    }
    input
}

/// One line on a joint for the model's summary (F-307), such as
/// `revolute: upright_fl on chassis at king_pin.wall, -30 deg to 30 deg`.
pub fn joint_line(joint: &MovingJoint) -> String {
    let kind = json!(joint.kind);
    let mut line = format!("{}: {}", kind.as_str().unwrap_or_default(), joint.moves);
    if let Some(on) = &joint.on {
        line.push_str(&format!(" on {on}"));
    }
    let spot = |at: &At| match at {
        At::Axis(at) => format!("its axis {}", json!(at.axis).as_str().unwrap_or_default()),
        At::Face(at) => at.face.clone(),
        At::Skeleton(at) => at.skeleton.clone(),
        At::Interface(at) => format!("interface {}", at.interface),
    };
    if let Some(at) = &joint.at {
        line.push_str(&format!(" at {}", spot(at)));
    }
    if let Some(on_at) = &joint.on_at {
        line.push_str(&format!(" to {}", spot(on_at)));
    }
    match (&joint.lowest, &joint.highest) {
        (Some(lowest), Some(highest)) => line.push_str(&format!(", {lowest} to {highest}")),
        (None, Some(tilt)) => line.push_str(&format!(", tilts {tilt}")),
        (_, None) => {}
    }
    line
}

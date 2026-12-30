//! `set_steering@1` (F-412): from the king pins, the axles and the wanted
//! lock to the arms, the rods and the turn of the servo. Hand edits, the
//! agent and MCP clients run the same code (F-902).
//!
//! **A steering is parameters and points.** The rules engine works its
//! lengths out ([`acw_rules::steering`]), and the call writes them as
//! parameters named after the steering, so the uprights, the rack and the
//! rods are drawn with them (F-102). The two lengths no formula gives, the
//! arms and the travel, are functions of the expression language
//! ([`acw_core::expr::Func::Steering`]), and everything else is a formula
//! over them. So a longer wheelbase or a larger lock moves the arms without
//! another call, and a lock the servo cannot reach is refused wherever it is
//! changed. The points where the rods are hinged stand in the skeleton
//! (F-117).
//!
//! **Wheels and king pins lean.** Camber and toe are parameters the uprights
//! are drawn with. A king pin that leans goes through the two ball joints of
//! its upright, and through the skeleton's king pin half way between them, so
//! caster and king-pin angle move the points of the four ball joints. The
//! linkage lies in one level plane, so the lengths are worked out with the
//! king pins where they cross that plane.
//!
//! **What belongs to a steering** is known by its arms: the parameter
//! `<name>_arm` holds a call of such a function, and that call says which
//! others there are ([`Own`]). A call with the same name writes all of it
//! anew, and takes away what it has no use for. A name the user gave to
//! something else is never written over, nor taken away.
//!
//! **It stands at elements of the skeleton**, whose coordinates its formulas
//! take over. So a change of such an element works the steering out anew
//! ([`follow`]).

use acw_core::component::{self};
use acw_core::expr::{self, Expr, Func, Length};
use acw_core::graph::BaseAxis;
use acw_core::linear::difference;
use acw_core::skeleton::Point3;
use acw_core::{ChangeSet, Dimension, Element, Evaluation, ProjectState, carried};
use acw_rules::steering::{self, Car, Drive, Linkage};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::assembly::{interfaces_on, places_on, record};
use crate::core_executor::invalid;
use crate::edit::{input_quantity, to_graph};
use crate::envelope::Outcome;
use crate::error::ToolError;
use crate::motion::nothing_turns;
use crate::parameter::{check_new_name, intent_record, users};
use crate::policy::Context;
use crate::tools::set_steering::{SetSteeringInput, SteeringDrive, SteeringMeasure};
use crate::types::Id;

/// What a steering can write: its parameters, by what follows its name, and
/// what each of them is.
const PARAMETERS: [(&str, &str); 20] = [
    ("lock", "How far the inner front wheel turns"),
    (
        "ackermann",
        "The share of the Ackermann condition: 1 lets both front wheels roll without slip in a \
         turn, and 0 turns them alike",
    ),
    ("turn", "How far the servo turns each way"),
    ("servo", "How far the servo can turn each way"),
    ("rod", "How long the rods are, from hinge to hinge"),
    ("apart", "How far apart the two holes of the rocker are"),
    ("behind", "How far the steering is behind the king pins"),
    ("rise", "How far the rods are above the front axle"),
    ("kingpins", "How far apart the king pins are"),
    ("wheelbase", "How far apart the axles are"),
    (
        "angle",
        "Which way the steering arms point: 0 is straight back, and above 0 leans inward. They \
         point at the middle of the rear axle, or away from it in front of the king pins",
    ),
    (
        "outer",
        "How far the outer front wheel turns when the inner one is at full lock",
    ),
    (
        "arm",
        "How long the steering arms are, from the king pin to the rod",
    ),
    ("travel", "How far the rack slides each way"),
    ("rack", "How far apart the two joints of the rack are"),
    (
        "camber",
        "How far the front wheels lean: below 0 their tops lean in",
    ),
    (
        "toe",
        "How far the front wheels point in with the steering straight ahead",
    ),
    ("caster", "How far the king pins lean back at the top"),
    ("kingpin_angle", "How far the king pins lean in at the top"),
    (
        "balls",
        "How far the upper ball joint of an upright is above the lower one",
    ),
];

/// How the wheels and their king pins stand, each with the field that says it.
const ANGLES: [(&str, &str); 4] = [
    ("camber", "camber_deg"),
    ("toe", "toe_deg"),
    ("caster", "caster_deg"),
    ("kingpin_angle", "kingpin_deg"),
];

/// The horn is one more: what it is depends on what it moves.
const HORN: &str = "horn";

/// The points it writes.
const POINTS: [(&str, &str); 8] = [
    ("arm_left", "Where the rod is hinged on the left upright"),
    ("arm_right", "Where the rod is hinged on the right upright"),
    ("rod_left", "The other end of the left rod"),
    ("rod_right", "The other end of the right rod"),
    ("lower_left", "The lower ball joint of the left upright"),
    ("lower_right", "The lower ball joint of the right upright"),
    ("upper_left", "The upper ball joint of the left upright"),
    ("upper_right", "The upper ball joint of the right upright"),
];

/// Where a steering is: the names and the places its call gives.
struct Site<'m> {
    /// The points of the two king pins, the left one first.
    pins: [Point3; 2],
    at: &'m Point3,
    /// The heights of an upright's two ball joints, the lower one first, once
    /// the call names them.
    balls: Option<[&'m str; 2]>,
    /// How high the front axle is, as far as anything says it.
    axle: Option<String>,
    /// The axis across the car, 0 for X and 1 for Y, and the one along it.
    across: usize,
    along: usize,
    /// 1 when the car drives the positive way of its axis, else -1.
    forward: f64,
    /// 1 when the left king pin lies the positive way of the right one, else
    /// -1.
    left: f64,
    /// The distances as expressions: of the king pins, of the axles, and how
    /// far the steering lies behind the king pins.
    kingpins: String,
    wheelbase: String,
    behind: String,
    rack: bool,
}

/// `set_steering@1`: a steering comes, changes or goes.
pub fn set_steering(
    input: &SetSteeringInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let name = input.name.as_str();
    if input.removes() {
        let drafts = Drafts::new(name, model);
        if drafts.own.is_none() {
            return Err(invalid(
                "name",
                format!(
                    "there is no steering {name:?} to remove; to make one, give kingpins, rear, \
                     at, lock_deg and the servo"
                ),
            ));
        }
        let (change, _) = drafts.done(input, ctx)?;
        let mut outcome = Outcome::measured(&removed());
        outcome.change = serde_json::to_value(&change).ok();
        return Ok(outcome);
    }
    let drafts = drafted(input, Axle::Found, model, &model.params().evaluate())?;
    let (change, after) = drafts.done(input, ctx)?;
    let mut outcome = Outcome::measured(&measured(name, &after, &after.params().evaluate())?);
    outcome.change = serde_json::to_value(&change).ok();
    Ok(outcome)
}

/// Where the height of the front axle comes from. No call names that axle.
enum Axle {
    /// The skeleton is searched for it, and without one it stays as it was.
    Found,
    /// It is known from a steering that is there. One that has none gets none.
    Kept(Option<String>),
}

/// The parameters and the points that `input` asks for.
fn drafted<'m>(
    input: &'m SetSteeringInput,
    axle: Axle,
    model: &'m ProjectState,
    values: &Evaluation,
) -> Result<Drafts<'m>, ToolError> {
    let name = input.name.as_str();
    let mut drafts = Drafts::new(name, model);
    let mut site = Site::of(input, model, values)?;
    let middle = |[low, high]: [&str; 2]| format!("(({low}) + ({high})) / 2");
    site.axle = match axle {
        Axle::Found => (site.balls.map(middle))
            .or_else(|| front_axle(input, model, values))
            .or_else(|| axle_of(name, model)),
        Axle::Kept(axle) => axle.map(|axle| site.balls.map_or(axle, middle)),
    };
    if let Some(axle) = &site.axle {
        drafts.put("rise", &difference(&site.at[2], axle))?;
    }
    let source = |field: &str, value: &serde_json::Value| {
        let written = to_graph(field, value);
        written.as_str().unwrap_or_default().to_string()
    };
    let lock = source("lock_deg", &json!(input.lock_deg));
    drafts.put("lock", &lock)?;
    let share = input.ackermann_pct.unwrap_or(100.0) / 100.0;
    drafts.put("ackermann", &share.to_string())?;
    drafts.leans(input, &mut site)?;
    let kingpins = drafts.short("kingpins", &site.kingpins)?;
    let wheelbase = drafts.short("wheelbase", &site.wheelbase)?;
    let behind = drafts.short("behind", &site.behind)?;
    let p = |role: &str| format!("{name}_{role}");
    let (lock, share, arm, angle) = (p("lock"), p("ackermann"), p("arm"), p("angle"));
    // Both sides times the distance: in front of the king pins, the arms
    // point the other way.
    drafts.put(
        "angle",
        &format!("atan2({share} * {kingpins} / 2 * {behind}, {wheelbase} * {behind})"),
    )?;
    drafts.put(
        "outer",
        &format!(
            "atan2(sin({lock}), cos({lock}) + {share} * {kingpins} / {wheelbase} * sin({lock}))"
        ),
    )?;
    let most = most_turn(input, model)?;
    // What the call says holds. A servo by itself keeps a reserve.
    let turns = input
        .turn_deg
        .unwrap_or_else(|| most.min(steering::TURN_DEG));
    let car = format!("{kingpins}, {wheelbase}, {share}, {lock}, {behind}");
    // How far inward of its king pin a rod starts, and along the car.
    let (inward, along) = (
        format!("{arm} * sin({angle})"),
        format!("{arm} * cos({angle})"),
    );
    if site.rack {
        if input.apart_mm.is_some() {
            return Err(invalid("apart_mm", "a rack has no holes to be apart"));
        }
        let Some(length) = &input.rod_mm else {
            return Err(invalid(
                "rod_mm",
                "say how long the rods of the rack are: as long as the wishbones, and a wheel \
                 steers least while it moves up and down",
            ));
        };
        let rod = p("rod");
        drafts.put("rod", &source("rod_mm", &json!(length)))?;
        let (horn, turn) = (p(HORN), p("turn"));
        if let Some(length) = &input.horn_mm {
            drafts.put(HORN, &source("horn_mm", &json!(length)))?;
            drafts.put("servo", &format!("{most} deg"))?;
            let with = format!("{car}, {rod}, {horn}, {}", p("servo"));
            drafts.put("arm", &format!("rack_arm({with})"))?;
            drafts.put("travel", &format!("rack_travel({with})"))?;
            let travel = p("travel");
            drafts.put(
                "turn",
                &format!("atan2({travel}, sqrt({horn} ^ 2 - {travel} ^ 2))"),
            )?;
        } else {
            drafts.put("turn", &format!("{turns} deg"))?;
            drafts.put("arm", &format!("rack_arm({car}, {rod})"))?;
            drafts.put("travel", &format!("rack_travel({car}, {rod})"))?;
            drafts.put(HORN, &format!("{} / sin({turn})", p("travel")))?;
        }
        drafts.put(
            "rack",
            &format!("{kingpins} - 2 * ({inward} + sqrt({rod} ^ 2 - ({behind} - {along}) ^ 2))"),
        )?;
    } else {
        for (field, given) in [
            ("rod_mm", input.rod_mm.is_some()),
            ("horn_mm", input.horn_mm.is_some()),
        ] {
            if given {
                return Err(invalid(
                    field,
                    "a rocker's holes and its rods follow from the lock; leave it out",
                ));
            }
        }
        drafts.put("turn", &format!("{turns} deg"))?;
        let apart = input.apart_mm.as_ref();
        let apart = apart.map_or("0 mm".into(), |mm| source("apart_mm", &json!(mm)));
        drafts.put("apart", &apart)?;
        let with = format!("{car}, {}, {}", p("apart"), p("turn"));
        drafts.put("arm", &format!("rocker_arm({with})"))?;
        drafts.put(HORN, &format!("rocker_horn({with})"))?;
        drafts.put(
            "rod",
            &format!(
                "sqrt(({behind} - {along} - {} * {behind} / abs({behind})) ^ 2 + ({kingpins} / 2 \
                 - {inward} - {} / 2) ^ 2)",
                p(HORN),
                p("apart")
            ),
        )?;
    }
    drafts.points(&site, &behind)?;
    Ok(drafts)
}

/// A steering of the project, as the window shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Steering {
    pub name: String,
    /// The call that makes it, as far as its parameters and its points say
    /// it, with the servo's turn in place of the servo.
    pub input: Map<String, Value>,
    /// Whether that call makes it as it is. False once something of it was
    /// changed by hand: then it stays as it is when the car changes.
    pub as_made: bool,
    /// None while a value of it does not evaluate.
    pub measure: Option<SteeringMeasure>,
}

/// What a steering gives an upright that is drawn for it, each an expression
/// over the project's parameters, so that the upright follows it (F-404). An
/// upright has its origin on the line of the axle, half way between its two
/// ball joints.
#[derive(Debug, Clone, PartialEq)]
pub struct ForUpright {
    pub name: String,
    /// `rear` where the arms point to the rear, else `front`.
    side: &'static str,
    /// How long the arm is, and how far it leans inward.
    arm: String,
    angle: String,
    /// How far above the axle its rod is hinged.
    height: Option<String>,
    /// From the axle to each ball joint, once the king pins lean.
    joint_h: Option<String>,
    /// Those of [`ANGLES`] that the steering has, with their parameters.
    leans: Vec<(&'static str, String)>,
}

impl ForUpright {
    /// The value `size` in what it gives, when it has one.
    pub fn size(&self, size: &str) -> Option<String> {
        match size {
            "side" => Some(self.side.to_string()),
            "arm" => Some(self.arm.clone()),
            "angle" => Some(self.angle.clone()),
            "height" => self.height.clone(),
            "joint_h" => self.joint_h.clone(),
            _ => {
                let lean = self.leans.iter().find(|(role, _)| *role == size);
                lean.map(|(_, source)| source.clone())
            }
        }
    }
}

/// Whether `size` is an angle of the wheels or the king pins: one a steering
/// without it has at 0.
pub fn leans(size: &str) -> bool {
    ANGLES.iter().any(|(role, _)| *role == size)
}

/// The steerings of `model` that come out, by name, as an upright takes them.
pub fn for_uprights(model: &ProjectState) -> Vec<ForUpright> {
    let values = model.params().evaluate();
    let arms = model
        .params()
        .names()
        .filter_map(|name| name.strip_suffix("_arm"));
    arms.filter_map(|name| for_upright(name, model, &values))
        .collect()
}

fn for_upright(name: &str, model: &ProjectState, values: &Evaluation) -> Option<ForUpright> {
    let own = Own::of(name, model)?;
    let p = |role: &str| format!("{name}_{role}");
    let value = |role: &str, dimension: Dimension| {
        let value = values.value(&p(role))?;
        (value.dimension == dimension).then_some(value.value)
    };
    value("arm", Dimension::LENGTH)?;
    // An arm in front of its king pin leans by as much the other way.
    let angle = value("angle", Dimension::ANGLE)?;
    let (side, angle) = match angle {
        _ if angle.to_radians().cos() > 0.0 => ("rear", p("angle")),
        _ if angle > 0.0 => ("front", format!("180 deg - {}", p("angle"))),
        _ => ("front", format!("-180 deg - {}", p("angle"))),
    };
    let has = |role: &str| own.parameters.contains(&role).then(|| p(role));
    Some(ForUpright {
        name: name.to_string(),
        side,
        arm: p("arm"),
        angle,
        height: has("rise"),
        joint_h: has("balls").map(|balls| format!("{balls} / 2")),
        leans: ANGLES
            .iter()
            .filter_map(|(role, _)| Some((*role, has(role)?)))
            .collect(),
    })
}

/// Where an axis or a point of the skeleton is.
fn through(element: &Element) -> Option<&Point3> {
    match element {
        Element::Axis { through, .. } => Some(through),
        Element::Point { at } => Some(at),
        Element::Plane { .. } | Element::Space { .. } => None,
    }
}

/// What can be the front axle of `call`, each with its height: the axes across
/// the car through the king pins, and the king pins themselves where they are
/// points. One that is an axis is at every height.
fn front_axles<'m>(
    call: &SetSteeringInput,
    model: &'m ProjectState,
    values: &Evaluation,
) -> [Vec<(&'m str, &'m str, f64)>; 2] {
    let stands = |id: &str| Some(model.skeleton_element(id)?.resolve(id, values).ok()?.point);
    let pins = call
        .kingpins
        .as_ref()
        .map(|pins| pins.each_ref().map(Id::as_str));
    let Some((ids, Some(left), Some(right))) =
        pins.map(|ids| (ids, stands(ids[0]), stands(ids[1])))
    else {
        return [Vec::new(), Vec::new()];
    };
    let across = across(left, right);
    let taken = [&call.at, &call.rear].map(|id| id.as_ref().map(Id::as_str));
    let there = |of: &dyn Fn(&str, &Element) -> bool| {
        let known = model.skeleton().filter(|(id, element)| of(id, element));
        let high = known.filter_map(|(id, element)| {
            let at = stands(id).filter(|at| (at[1 - across] - left[1 - across]).abs() < 1e-6)?;
            Some((id, through(element)?[2].as_str(), at[2]))
        });
        high.collect()
    };
    [
        there(&|id, element| {
            let way = [BaseAxis::X, BaseAxis::Y][across];
            matches!(element, Element::Axis { axis, .. } if *axis == way)
                && !taken.contains(&Some(id))
        }),
        there(&|id, element| matches!(element, Element::Point { .. }) && ids.contains(&id)),
    ]
}

/// How high the front axle of `call` is. None when nothing says it, and when
/// two axles there are not at one height.
fn front_axle(
    call: &SetSteeringInput,
    model: &ProjectState,
    values: &Evaluation,
) -> Option<String> {
    let axles = front_axles(call, model, values);
    let axles = axles.iter().find(|axles| !axles.is_empty())?;
    let (_, height, at) = axles[0];
    let level = axles.iter().all(|(_, _, other)| (other - at).abs() < 1e-6);
    level.then(|| height.to_string())
}

/// How high the front axle is for the steering `name`, as its arms are
/// written.
fn axle_of(name: &str, model: &ProjectState) -> Option<String> {
    let Element::Point { at } = model.skeleton_element(&format!("{name}_arm_left"))? else {
        return None;
    };
    let axle = at[2].strip_suffix(&format!(" + {name}_rise"))?;
    Some(axle.to_string())
}

/// The steerings of `model`, by name.
pub fn steerings(model: &ProjectState, values: &Evaluation) -> Vec<Steering> {
    let arms = model
        .params()
        .names()
        .filter_map(|name| name.strip_suffix("_arm"));
    arms.filter_map(|name| {
        let input = asked(name, model)?;
        Some(Steering {
            name: name.to_string(),
            as_made: call_of(&input, model, values).is_some(),
            input,
            measure: measured(name, model, values).ok(),
        })
    })
    .collect()
}

/// `input` as a call, when making it would change nothing.
fn call_of(
    input: &Map<String, Value>,
    model: &ProjectState,
    values: &Evaluation,
) -> Option<SetSteeringInput> {
    let call: SetSteeringInput = serde_json::from_value(Value::Object(input.clone())).ok()?;
    let axle = Axle::Kept(axle_of(call.name.as_str(), model));
    let nothing = drafted(&call, axle, model, values).ok()?.changes_nothing();
    nothing.then_some(call)
}

/// `change` with the steerings that stand at the element `moved` worked out
/// anew for where the change puts it, also those whose front axle it is. One
/// that somebody changed by hand stays as it is.
pub(crate) fn follow(
    change: ChangeSet,
    moved: &str,
    ctx: &Context,
    model: &ProjectState,
) -> Result<ChangeSet, (String, ToolError)> {
    let values = model.params().evaluate();
    let as_made = steerings(model, &values)
        .into_iter()
        .filter(|it| it.as_made);
    let mut change = change;
    for steering in as_made {
        let fails = |err: ToolError| (steering.name.clone(), err);
        let not_read = |err: String| fails(invalid("name", err));
        let call: SetSteeringInput = serde_json::from_value(Value::Object(steering.input.clone()))
            .map_err(|err| not_read(err.to_string()))?;
        let mut axle = axle_of(&steering.name, model);
        let is_axle = front_axles(&call, model, &values)
            .iter()
            .flatten()
            .any(|(id, height, _)| *id == moved && axle.as_deref() == Some(height));
        let named = |field: &str| match steering.input.get(field) {
            Some(Value::Array(ids)) => ids.iter().any(|id| id == moved),
            Some(id) => id == moved,
            None => false,
        };
        if !is_axle && !["kingpins", "rear", "at", "balls"].into_iter().any(named) {
            continue;
        }
        let mut after = model.clone();
        after
            .apply(&change)
            .map_err(|err| not_read(err.to_string()))?;
        if is_axle {
            let now = after.skeleton_element(moved).and_then(through);
            axle = now.map(|at| at[2].clone());
        }
        let values = after.params().evaluate();
        let drafts = drafted(&call, Axle::Kept(axle), &after, &values).map_err(fails)?;
        (change, _) = drafts.onto(change, None, ctx).map_err(fails)?;
    }
    Ok(change)
}

/// The call that made the steering `name`, as far as the project says it, or
/// None when there is no such steering. The elements of the skeleton it names
/// are found by what the steering's own points and parameters say of them:
/// two that say the same make the same steering. What cannot be told, as
/// after a change by hand, is left out.
fn asked(name: &str, model: &ProjectState) -> Option<Map<String, Value>> {
    let own = Own::of(name, model)?;
    let source = |role: &str| model.params().source(&format!("{name}_{role}"));
    let point = |role: &str| match model.skeleton_element(&format!("{name}_{role}"))? {
        Element::Point { at } => Some(at),
        _ => None,
    };
    let is_own = |id: &str| {
        let role = id.strip_prefix(name).and_then(|id| id.strip_prefix('_'));
        role.is_some_and(|role| own.points.contains(&role))
    };
    // The axes first: a rear axle says more than a king pin that stands there.
    let mut others: Vec<(&str, &Point3, Option<BaseAxis>)> = model
        .skeleton()
        .filter(|(id, _)| !is_own(id))
        .filter_map(|(id, element)| match element {
            Element::Axis { axis, through } => Some((id, through, Some(*axis))),
            Element::Point { at } => Some((id, at, None)),
            _ => None,
        })
        .collect();
    others.sort_by_key(|(_, _, axis)| match axis {
        Some(BaseAxis::X | BaseAxis::Y) => 0,
        Some(BaseAxis::Z) => 1,
        None => 2,
    });
    // An end of a rod is written as where it starts from, and what is added.
    let starts = |from: &Point3, end: &Point3| {
        (0..2).all(|i| {
            let rest = end[i].strip_prefix(from[i].as_str());
            rest.is_some_and(|rest| rest.starts_with(' '))
        })
    };
    let pin = |side: &str| {
        let arm = point(&format!("arm_{side}"))?;
        let from = others
            .iter()
            .filter(|(_, at, axis)| matches!(axis, None | Some(BaseAxis::Z)) && starts(at, arm));
        from.max_by_key(|(_, at, _)| at[0].len() + at[1].len())
    };
    let (left, right) = (pin("left"), pin("right"));
    let is_rack = own.length == Length::RackArm;
    let at = point("rod_left").and_then(|rod| {
        others.iter().find(|(_, at, axis)| {
            at[2] == rod[2]
                && match axis {
                    Some(BaseAxis::X) => is_rack && at[1] == rod[1],
                    Some(BaseAxis::Y) => is_rack && at[0] == rod[0],
                    Some(BaseAxis::Z) => !is_rack && starts(at, rod),
                    None => false,
                }
        })
    });
    let wheelbase = match own.with.get(1) {
        Some(Expr::Name(wheelbase)) => source("wheelbase")
            .filter(|_| own.parameters.contains(&"wheelbase"))
            .or(Some(wheelbase.as_str())),
        _ => None,
    };
    let rear = left
        .zip(right)
        .zip(wheelbase)
        .and_then(|((left, right), wheelbase)| {
            let behind = others.iter().filter(|(_, at, _)| {
                (0..2).any(|i| {
                    let pin = &left.1[i];
                    let ways = [difference(pin, &at[i]), difference(&at[i], pin)];
                    ways.iter().any(|way| way == wheelbase)
                })
            });
            // The shaft that drives the axle may meet it there, and runs along
            // the car.
            let across = if left.1[0] == right.1[0] {
                BaseAxis::Y
            } else {
                BaseAxis::X
            };
            behind.min_by_key(|(_, _, axis)| *axis != Some(across))
        });
    let mut input = Map::new();
    let mut put = |field: &str, value: Value| input.insert(field.into(), value);
    put("name", json!(name));
    if let Some((left, right)) = left.zip(right) {
        put("kingpins", json!([left.0, right.0]));
    }
    for (field, element) in [("rear", rear), ("at", at)] {
        if let Some((id, _, _)) = element {
            put(field, json!(id));
        }
    }
    let share: Option<f64> = source("ackermann").and_then(|share| share.parse().ok());
    if let Some(share) = share {
        put("ackermann_pct", json!(rounded(share * 100.0)));
    }
    // A bought horn turns as far as its rack needs, and the servo can more.
    let bought = own.parameters.contains(&"servo");
    let turn = if bought { "servo" } else { "turn" };
    let quantities = [
        ("lock_deg", "lock", true),
        ("turn_deg", turn, true),
        ("rod_mm", "rod", is_rack),
        ("horn_mm", HORN, bought),
        ("apart_mm", "apart", !is_rack),
    ];
    let angles = ANGLES.map(|(role, field)| (field, role, own.parameters.contains(&role)));
    for (field, role, is_asked) in quantities.into_iter().chain(angles) {
        if let Some(source) = source(role).filter(|_| is_asked) {
            let unit = &field[field.len() - 3..];
            put(
                field,
                input_quantity(&json!(source), unit.trim_start_matches('_')),
            );
        }
    }
    if let (Some(lower), Some(upper)) = (point("lower_left"), point("upper_left"))
        && own.points.contains(&"lower_left")
    {
        let level = |ball: &Point3| {
            let mut level = others
                .iter()
                .filter(|(_, _, axis)| *axis != Some(BaseAxis::Z));
            level.find(|(_, at, _)| at[2] == ball[2])
        };
        if let (Some(lower), Some(upper)) = (level(lower), level(upper)) {
            put("balls", json!([lower.0, upper.0]));
        }
    }
    Some(input)
}

/// How far the servo of the call may turn each way, in degrees: what the
/// call says, and no more than the servo can.
fn most_turn(input: &SetSteeringInput, model: &ProjectState) -> Result<f64, ToolError> {
    let can = match &input.servo {
        None => None,
        Some(servo) => {
            let place = servo.as_str();
            // A part is named by its place or by itself, as the call has it.
            let place = model
                .placements()
                .find(|(id, placed)| *id == place || placed.part == place)
                .map_or(place, |(id, _)| id);
            let spec: component::Spec =
                carried::spec_at(model, place).map_err(|why| invalid("servo", why))?;
            let can = spec.electrical.as_ref().and_then(|data| data.turn_deg);
            if can.is_none() && input.turn_deg.is_none() {
                return Err(invalid(
                    "turn_deg",
                    format!(
                        "nobody wrote down how far {} turns: give turn_deg from its data sheet, \
                         or measure it",
                        spec.model
                    ),
                ));
            }
            can
        }
    };
    let can = can.map(|deg| deg.min(steering::MOST_TURN_DEG));
    match (input.turn_deg, can) {
        (Some(wanted), Some(can)) if wanted > can => Err(invalid(
            "turn_deg",
            format!("the servo turns {can} degrees each way, not {wanted}"),
        )),
        (Some(wanted), _) => Ok(wanted),
        (None, can) => Ok(can.unwrap_or(steering::TURN_DEG)),
    }
}

/// The axis on which the two king pins are apart, 0 for X and 1 for Y.
fn across(left: [f64; 3], right: [f64; 3]) -> usize {
    usize::from((left[1] - right[1]).abs() >= (left[0] - right[0]).abs())
}

impl<'m> Site<'m> {
    fn of(
        input: &SetSteeringInput,
        model: &'m ProjectState,
        values: &Evaluation,
    ) -> Result<Self, ToolError> {
        // Every element has a point; its direction says what it is good for.
        let element = |field: &str, id: Option<&Id>| {
            let id = id.map(Id::as_str).unwrap_or_default();
            let element = model.skeleton_element(id).ok_or_else(|| {
                let axes = model.skeleton().filter(|(_, it)| it.is_axis_or_point());
                let names: Vec<&str> = axes.map(|(name, _)| name).collect();
                invalid(
                    field,
                    format!(
                        "the skeleton has no {id:?}; its axes and points are {}",
                        names.join(", ")
                    ),
                )
            })?;
            let (point, axis) = match element {
                Element::Axis { axis, through } => (through, Some(*axis)),
                Element::Point { at } => (at, None),
                Element::Plane { .. } | Element::Space { .. } => {
                    return Err(invalid(field, format!("{id:?} is no axis and no point")));
                }
            };
            let frame = element
                .resolve(id, values)
                .map_err(|err| invalid(field, err.to_string()))?;
            Ok((point, axis, frame.point))
        };
        let [left_id, right_id] = match &input.kingpins {
            Some([left, right]) => [Some(left), Some(right)],
            None => [None, None],
        };
        let (left_pin, left_axis, left) = element("kingpins[0]", left_id)?;
        let (right_pin, right_axis, right) = element("kingpins[1]", right_id)?;
        for (field, axis) in [("kingpins[0]", left_axis), ("kingpins[1]", right_axis)] {
            if axis.is_some_and(|axis| axis != BaseAxis::Z) {
                return Err(invalid(
                    field,
                    "a king pin is upright: an axis along Z, or a point",
                ));
            }
        }
        let across = across(left, right);
        let along = 1 - across;
        let word = ["X", "Y"][across];
        if (left[along] - right[along]).abs() > 1e-6 {
            return Err(invalid(
                "kingpins",
                "one king pin stands further forward than the other",
            ));
        }
        let (at_point, at_axis, at) = element("at", input.at.as_ref())?;
        let rack = match (at_axis, across) {
            (Some(BaseAxis::Y), 1) | (Some(BaseAxis::X), 0) => true,
            (Some(BaseAxis::Z), _) => false,
            _ => {
                return Err(invalid(
                    "at",
                    format!(
                        "a rack slides along an axis across the car, along {word} here, and a \
                         rocker turns about an upright one, along Z"
                    ),
                ));
            }
        };
        if !rack && (at[across] - f64::midpoint(left[across], right[across])).abs() > 1e-6 {
            return Err(invalid(
                "at",
                "the rocker has to turn half way between the two king pins, or the wheels turn \
                 further to one side",
            ));
        }
        let (rear_point, _, rear) = element("rear", input.rear.as_ref())?;
        let forward = left[along] - rear[along];
        if forward.abs() < 1e-6 {
            return Err(invalid(
                "rear",
                "the rear axle is where the king pins are; name the other one",
            ));
        }
        let balls = match &input.balls {
            None => None,
            Some([lower, upper]) => {
                let mut heights = [("", 0.0); 2];
                for (i, id) in [lower, upper].into_iter().enumerate() {
                    let field = format!("balls[{i}]");
                    let (point, axis, stands) = element(&field, Some(id))?;
                    if axis == Some(BaseAxis::Z) {
                        return Err(invalid(&field, "an upright axis is at every height"));
                    }
                    heights[i] = (point[2].as_str(), stands[2]);
                }
                let [(low, bottom), (high, top)] = heights;
                if top - bottom < 1e-6 {
                    return Err(invalid(
                        "balls",
                        "name the lower ball joint first, and then the one above it",
                    ));
                }
                Some([low, high])
            }
        };
        let forward = forward.signum();
        let side = (left[across] - right[across]).signum();
        let way = |ahead: &'m Point3, back: &'m Point3, axis: usize, sign: f64| {
            if sign > 0.0 {
                difference(&ahead[axis], &back[axis])
            } else {
                difference(&back[axis], &ahead[axis])
            }
        };
        Ok(Self {
            pins: [left_pin.clone(), right_pin.clone()],
            at: at_point,
            balls,
            axle: None,
            across,
            along,
            forward,
            left: side,
            kingpins: way(left_pin, right_pin, across, side),
            wheelbase: way(left_pin, rear_point, along, forward),
            behind: way(left_pin, at_point, along, forward),
            rack,
        })
    }
}

/// The parameters and the points of a steering as the call writes them.
struct Drafts<'m> {
    name: &'m str,
    model: &'m ProjectState,
    /// What a steering of this name made already.
    own: Option<Own>,
    set: Vec<(String, String)>,
    points: Vec<(String, Element)>,
}

/// What of the project a steering made itself, by what follows its name, as
/// the call in `<name>_arm` tells. The user can have named something else that
/// way, such as a `steering_servo` of a steering without a bought horn.
struct Own {
    length: Length,
    /// What the function in `<name>_arm` is given.
    with: Vec<Expr>,
    parameters: Vec<&'static str>,
    points: Vec<&'static str>,
}

impl Own {
    fn of(name: &str, model: &ProjectState) -> Option<Self> {
        let (length, with) = steers(model, name)?;
        let own = |role: &str| format!("{name}_{role}");
        let given = |role: &str| with.contains(&Expr::Name(own(role)));
        // The ball joints stand by the angle of the king pins.
        let leans = ["lower_left", "lower_right", "upper_left", "upper_right"]
            .into_iter()
            .any(|role| match model.skeleton_element(&own(role)) {
                Some(Element::Point { at }) => {
                    let tall = own("balls");
                    at.iter().any(|at| {
                        expr::parse(at).is_ok_and(|at| at.names().contains(tall.as_str()))
                    })
                }
                _ => false,
            });
        let there = |role: &str| model.params().source(&own(role)).is_some();
        // The arms are that much above the axle.
        let rises = axle_of(name, model).is_some();
        let has = |role: &str| match role {
            "kingpins" | "wheelbase" | "behind" | "servo" | "apart" => given(role),
            "travel" | "rack" => length == Length::RackArm,
            "rise" => rises,
            // They come together.
            "camber" | "toe" => leans || (there("camber") && there("toe")),
            "caster" | "kingpin_angle" | "balls" => leans,
            _ => true,
        };
        let parameters = PARAMETERS.iter().map(|(role, _)| *role).chain([HORN]);
        let points = POINTS.iter().map(|(role, _)| *role);
        Some(Self {
            length,
            parameters: parameters.filter(|role| has(role)).collect(),
            points: points
                .filter(|role| leans || role.starts_with("arm") || role.starts_with("rod"))
                .collect(),
            with,
        })
    }
}

/// What `<name>_arm` calls, for a steering.
fn steers(model: &ProjectState, name: &str) -> Option<(Length, Vec<Expr>)> {
    let source = model.params().source(&format!("{name}_arm"))?;
    match expr::parse(source).ok()? {
        Expr::Call(Func::Steering(length), with) => Some((length, with)),
        _ => None,
    }
}

impl<'m> Drafts<'m> {
    fn new(name: &'m str, model: &'m ProjectState) -> Self {
        Self {
            name,
            model,
            own: Own::of(name, model),
            set: Vec::new(),
            points: Vec::new(),
        }
    }

    /// Whether the parameter, or the point, `<name>_<role>` is the steering's.
    fn made(&self, role: &str) -> bool {
        let own = self.own.as_ref();
        own.is_some_and(|own| own.parameters.contains(&role) || own.points.contains(&role))
    }

    /// Whether the model has all of it already, and nothing it has no use for.
    fn changes_nothing(&self) -> bool {
        let known = |role: &str| (self.made(role), format!("{}_{role}", self.name));
        let roles = PARAMETERS.iter().map(|(role, _)| *role).chain([HORN]);
        roles.map(known).all(|(made, name)| {
            let set = self.set.iter().find(|(set, _)| *set == name);
            let has = self.model.params().source(&name).filter(|_| made);
            has == set.map(|(_, source)| source.as_str())
        }) && POINTS
            .iter()
            .map(|(role, _)| known(role))
            .all(|(made, name)| {
                let set = self.points.iter().find(|(set, _)| *set == name);
                let has = self.model.skeleton_element(&name).filter(|_| made);
                has == set.map(|(_, point)| point)
            })
    }

    /// Refuses a name that something else has already.
    fn free(&self, role: &str, taken: bool, what: &str) -> Result<(), ToolError> {
        if taken && !self.made(role) {
            let name = format!("{}_{role}", self.name);
            return Err(invalid(
                "name",
                format!(
                    "there is {what} {name:?} already that no steering made; rename it, or give \
                     the steering another name"
                ),
            ));
        }
        Ok(())
    }

    /// The parameter `<name>_<role>`.
    fn put(&mut self, role: &str, source: &str) -> Result<(), ToolError> {
        let name = format!("{}_{role}", self.name);
        let taken = self.model.params().source(&name).is_some();
        self.free(role, taken, "a parameter")?;
        if !taken {
            check_new_name(&name).map_err(|why| invalid("name", why))?;
        }
        self.set.push((name, source.to_string()));
        Ok(())
    }

    /// `source` where it is one parameter, else a parameter that holds it:
    /// the formulas use it more than once.
    fn short(&mut self, role: &str, source: &str) -> Result<String, ToolError> {
        if matches!(expr::parse(source), Ok(Expr::Name(_))) {
            return Ok(source.to_string());
        }
        self.put(role, source)?;
        Ok(format!("{}_{role}", self.name))
    }

    /// How the wheels and their king pins stand: the angles, the points of
    /// the ball joints, and the king pins of `site` where they cross the
    /// height of the linkage.
    fn leans(&mut self, input: &SetSteeringInput, site: &mut Site<'_>) -> Result<(), ToolError> {
        let p = |role: &str| format!("{}_{role}", self.name);
        let (caster, kingpin, tall) = (p("caster"), p("kingpin_angle"), p("balls"));
        let angles = input.angles();
        let [wheel @ .., _, _] = ANGLES;
        let [_, _, pin @ ..] = ANGLES;
        let mut put = |of: [(&str, &str); 2]| {
            of.into_iter().try_for_each(|(role, field)| {
                let given = angles.iter().find(|(name, _)| *name == field);
                let given = given.and_then(|(_, angle)| *angle);
                let source = given.map(|angle| to_graph(field, &json!(angle)));
                let source = source.as_ref().and_then(|source| source.as_str());
                self.put(role, source.unwrap_or("0 deg"))
            })
        };
        if site.balls.is_some() || angles.iter().any(|(_, angle)| angle.is_some()) {
            put(wheel)?;
        }
        let Some([low, high]) = site.balls else {
            return Ok(());
        };
        put(pin)?;
        self.put("balls", &difference(high, low))?;
        // Where a king pin is `up` above its middle.
        let plus = |sign: f64| if sign > 0.0 { "+" } else { "-" };
        let (along, across, forward) = (site.along, site.across, site.forward);
        let leant = |pin: &Point3, sign: f64, up: &str, way: f64| {
            let mut at = pin.clone();
            at[along] = format!(
                "{} {} {up} * tan({caster})",
                pin[along],
                plus(-forward * way)
            );
            at[across] = format!(
                "{} {} {up} * tan({kingpin})",
                pin[across],
                plus(-sign * way)
            );
            at
        };
        let sides = [("left", site.left), ("right", -site.left)];
        for (pin, (side, sign)) in site.pins.iter().zip(sides) {
            for (end, height, way) in [("lower", low, -1.0), ("upper", high, 1.0)] {
                let mut at = leant(pin, sign, &format!("{tall} / 2"), way);
                at[2] = height.to_string();
                self.point(&format!("{end}_{side}"), at)?;
            }
        }
        let rise = difference(&site.at[2], &format!("(({low}) + ({high})) / 2"));
        if rise != "0 mm" {
            let up = format!("({rise})");
            for (pin, (_, sign)) in site.pins.iter_mut().zip(sides) {
                *pin = leant(pin, sign, &up, 1.0);
            }
            site.kingpins = format!("{} - 2 * {up} * tan({kingpin})", site.kingpins);
            site.behind = format!("{} - {up} * tan({caster})", site.behind);
        }
        Ok(())
    }

    /// The point `<name>_<role>`.
    fn point(&mut self, role: &str, at: Point3) -> Result<(), ToolError> {
        let name = format!("{}_{role}", self.name);
        let taken = self.model.skeleton_element(&name).is_some();
        self.free(role, taken, "an element")?;
        self.points.push((name, Element::Point { at }));
        Ok(())
    }

    /// The two ends of each rod, at the height of the rack or the rocker. The
    /// arms have it as what they are above the front axle, where that is known.
    fn points(&mut self, site: &Site<'_>, behind: &str) -> Result<(), ToolError> {
        let p = |role: &str| format!("{}_{role}", self.name);
        let plus = |sign: f64| if sign > 0.0 { "+" } else { "-" };
        let mut made = Vec::new();
        for (side, pin, sign) in [
            ("left", &site.pins[0], site.left),
            ("right", &site.pins[1], -site.left),
        ] {
            let mut arm = site.at.clone();
            if let Some(axle) = &site.axle {
                arm[2] = format!("{axle} + {}", p("rise"));
            }
            arm[site.along] = format!(
                "{} {} {} * cos({})",
                pin[site.along],
                plus(-site.forward),
                p("arm"),
                p("angle")
            );
            arm[site.across] = format!(
                "{} {} {} * sin({})",
                pin[site.across],
                plus(-sign),
                p("arm"),
                p("angle")
            );
            made.push((format!("arm_{side}"), arm));
            let mut rod = site.at.clone();
            if site.rack {
                // Half way between the king pins, whatever the axis runs
                // through.
                rod[site.across] = format!(
                    "{} {} ({} - {}) / 2",
                    pin[site.across],
                    plus(-sign),
                    self.distance(site),
                    p("rack")
                );
            } else {
                rod[site.along] = format!(
                    "{} {} {} * {behind} / abs({behind})",
                    site.at[site.along],
                    plus(site.forward),
                    p(HORN)
                );
                rod[site.across] =
                    format!("{} {} {} / 2", site.at[site.across], plus(sign), p("apart"));
            }
            made.push((format!("rod_{side}"), rod));
        }
        for (role, at) in made {
            self.point(&role, at)?;
        }
        Ok(())
    }

    /// The distance of the king pins as the formulas write it.
    fn distance(&self, site: &Site<'_>) -> String {
        let own = format!("{}_kingpins", self.name);
        if self.set.iter().any(|(name, _)| *name == own) {
            own
        } else {
            site.kingpins.clone()
        }
    }

    /// The change and the model after it: what the steering had before and
    /// has no use for any more goes, unless something else uses it.
    fn done(
        self,
        input: &SetSteeringInput,
        ctx: &Context,
    ) -> Result<(ChangeSet, ProjectState), ToolError> {
        self.onto(ChangeSet::default(), Some(input), ctx)
    }

    /// The same after `change`, which the model has already. Without a call of
    /// the user's, what stays as it is keeps its record.
    fn onto(
        self,
        mut change: ChangeSet,
        input: Option<&SetSteeringInput>,
        ctx: &Context,
    ) -> Result<(ChangeSet, ProjectState), ToolError> {
        let known = PARAMETERS.iter().copied();
        let horn = [(HORN, "How far from the servo's axis its rod is hinged")];
        for (role, what) in known.chain(horn) {
            let name = format!("{}_{role}", self.name);
            let was = self.model.params().source(&name);
            if let Some((_, source)) = self.set.iter().find(|(set, _)| *set == name) {
                if input.is_none() && was == Some(source) {
                    continue;
                }
                change = change.set_parameter(&name, source);
                if input.is_none() && was.is_some() {
                    continue;
                }
                let text = match input.and_then(|input| input.intent.as_ref()) {
                    Some(why) if role == "lock" => {
                        format!("{}. {what}", why.as_str().trim_end_matches('.'))
                    }
                    _ => what.to_string(),
                };
                change = change.add_intent(&intent_record(&name), record(None, &text, ctx));
            } else if was.is_some() && self.made(role) {
                change = change.remove_parameter(&name);
                change.intents.insert(intent_record(&name), None);
            }
        }
        for (role, what) in POINTS {
            let name = format!("{}_{role}", self.name);
            let was = self.model.skeleton_element(&name);
            if let Some((_, point)) = self.points.iter().find(|(set, _)| *set == name) {
                if input.is_none() && was == Some(point) {
                    continue;
                }
                change = change.set_element(&name, point.clone());
                if input.is_some() || was.is_none() {
                    let about = format!("skeleton.{name}");
                    change = change.add_intent(&about, record(None, what, ctx));
                }
            } else if was.is_some() && self.made(role) {
                self.unused(&name)?;
                change = change.remove_element(&name);
                change.intents.insert(format!("skeleton.{name}"), None);
            }
        }
        let mut after = self.model.clone();
        after
            .apply(&change)
            .map_err(|err| invalid("name", err.to_string()))?;
        for (name, gone) in &change.parameters {
            if gone.is_none()
                && let Some(user) = users(&after, name).named().first()
            {
                return Err(invalid(
                    "name",
                    format!("{name} is in use by {user}, and this steering has none"),
                ));
            }
        }
        let (before, values) = (self.model.params().evaluate(), after.params().evaluate());
        for (role, field) in ANGLES {
            let name = format!("{}_{role}", self.name);
            if values
                .value(&name)
                .is_some_and(|value| value.dimension != Dimension::ANGLE)
            {
                return Err(invalid(field, "that is no angle, such as 8 or 8 deg"));
            }
        }
        for (name, err) in &values.errors {
            // A lock or a length that is wrong is said once, where it is.
            if before.errors.contains_key(name) || matches!(err, acw_core::Error::Upstream { .. }) {
                continue;
            }
            return Err(self.refused(name, err));
        }
        Ok((change, after))
    }

    /// The field of the call that the parameter `name` fails for.
    fn refused(&self, name: &str, err: &acw_core::Error) -> ToolError {
        let role = name.strip_prefix(&format!("{}_", self.name));
        let field = match err {
            acw_core::Error::Steering(why) => match &**why {
                acw_rules::Error::Steering { field, .. } => match *field {
                    "wheelbase" => "rear",
                    field => field,
                },
                _ => "lock_deg",
            },
            _ => match role {
                Some("rod") => "rod_mm",
                Some(HORN) => "horn_mm",
                Some("apart") => "apart_mm",
                Some(role) => ANGLES
                    .iter()
                    .find(|(angle, _)| *angle == role)
                    .map_or("lock_deg", |(_, field)| field),
                None => "name",
            },
        };
        ToolError::invalid_value(field, err)
    }

    /// Refuses to take a point away that something stands on or turns about.
    fn unused(&self, point: &str) -> Result<(), ToolError> {
        let mut on = places_on(self.model, point);
        on.extend(interfaces_on(self.model, point));
        if let Some(first) = on.first() {
            return Err(invalid(
                "name",
                format!("{first} is on {point:?}; put it on another element first"),
            ));
        }
        nothing_turns(self.model, point, "name", |joint| {
            joint.is_at_element(point)
        })
    }
}

fn removed() -> SteeringMeasure {
    SteeringMeasure {
        drive: None,
        lock_deg: None,
        outer_deg: None,
        off_deg: None,
        arm_mm: None,
        arm_deg: None,
        rod_mm: None,
        rack_mm: None,
        travel_mm: None,
        horn_mm: None,
        turn_deg: None,
        parameters: Vec::new(),
        points: Vec::new(),
        top_view: None,
    }
}

/// The linkage of the steering `name`, as its parameters have it.
pub fn linkage_of(name: &str, model: &ProjectState, values: &Evaluation) -> Option<Linkage> {
    let (length, with) = steers(model, name)?;
    let with: Option<Vec<f64>> = with
        .iter()
        .map(|arg| Some(arg.eval(&|name| values.value(name)).ok()?.value))
        .collect();
    let with = with?;
    let [
        kingpins_mm,
        wheelbase_mm,
        share,
        lock_deg,
        behind_mm,
        drive @ ..,
    ] = with.as_slice()
    else {
        return None;
    };
    let car = Car {
        kingpins_mm: *kingpins_mm,
        wheelbase_mm: *wheelbase_mm,
        share: *share,
        lock_deg: *lock_deg,
        behind_mm: *behind_mm,
    };
    let drive = match (length, drive) {
        (Length::RackArm, [rod_mm, ..]) => Drive::Rack { rod_mm: *rod_mm },
        (Length::RockerArm, [apart_mm, turn_deg]) => Drive::Rocker {
            apart_mm: *apart_mm,
            turn_deg: *turn_deg,
        },
        _ => return None,
    };
    Linkage::new(car, drive).ok()
}

fn measured(
    name: &str,
    model: &ProjectState,
    values: &Evaluation,
) -> Result<SteeringMeasure, ToolError> {
    let not_out = || invalid("name", "the steering does not come out");
    let linkage = linkage_of(name, model, values).ok_or_else(not_out)?;
    let own = Own::of(name, model).ok_or_else(not_out)?;
    let value = |role: &str, dimension: Dimension| {
        let value = values.value(&format!("{name}_{role}"))?;
        (value.dimension == dimension).then(|| rounded(value.value))
    };
    let (mm, deg) = (
        |role| value(role, Dimension::LENGTH),
        |role| value(role, Dimension::ANGLE),
    );
    let is_rack = own.length == Length::RackArm;
    let written = |roles: &[&str], there: &dyn Fn(&str) -> bool| {
        let names = roles.iter().map(|role| format!("{name}_{role}"));
        let mut names: Vec<String> = names.collect();
        names.retain(|name| there(name));
        names.sort_unstable();
        names
    };
    Ok(SteeringMeasure {
        drive: Some(if is_rack {
            SteeringDrive::Rack
        } else {
            SteeringDrive::Rocker
        }),
        lock_deg: deg("lock"),
        outer_deg: deg("outer"),
        off_deg: Some(rounded(linkage.worst_deg())),
        arm_mm: mm("arm"),
        // In front of the king pins the arms point the other way, and lean
        // outward by the same angle.
        arm_deg: Some(rounded(linkage.arm_deg())),
        rod_mm: mm("rod"),
        rack_mm: mm("rack").filter(|_| is_rack),
        travel_mm: mm("travel").filter(|_| is_rack),
        horn_mm: mm(HORN),
        turn_deg: deg("turn"),
        parameters: written(&own.parameters, &|name| {
            model.params().source(name).is_some()
        }),
        points: written(&own.points, &|name| model.skeleton_element(name).is_some()),
        top_view: Some(linkage.top_view().rounded(10.0)),
    })
}

/// Four decimals: a tenth of a micrometre.
fn rounded(value: f64) -> f64 {
    (value * 1e4).round() / 1e4
}

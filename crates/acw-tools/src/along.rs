//! A component that a part to make brings along, as a ready-made mount does
//! its motor, against the one the plan or the model has by itself (F-404,
//! F-407; architecture, "Components to build around").
//!
//! **It counts as the plan's.** One that stands where the approved plan has a
//! component is that one ([`for_plan`], [`as_planned`]). Beside that place, the
//! check says with which numbers `place_part` puts its part right
//! ([`put_there`]): a model that has to guess them moves it to and fro. What
//! the plan asserts of the component is measured all the same ([`instead`]).
//!
//! **One component stands at one place.** When a model puts a mount where the
//! same motor stands by itself, that motor goes out in the same change, and no
//! other one is put where a mount holds one ([`one_each`]). Otherwise it takes
//! out and puts back the two in turns, since each of them fails a check of its
//! own. What the project had before the build stays, with a note: that is the
//! user's to take out (F-209).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use acw_checks::spaces::{Extent, misfit};
use acw_core::assembly::{Apart, Placement, Pose};
use acw_core::carried::{self, Brought};
use acw_core::component::{Spec, at_length};
use acw_core::expr::{self, Expr};
use acw_core::layout::{from_place, way_to};
use acw_core::{ChangeSet, Dimension, Evaluation, ProjectState};
use serde_json::{Value, json};

use crate::core_executor::{from_core, invalid};
use crate::delete::{delete_part, only_in};
use crate::envelope::Warning;
use crate::error::ToolError;
use crate::layout::{OFF_MM, as_long, length, meant};
use crate::motion::joints_that;
use crate::policy::Context;
use crate::ready::fill::plain;
use crate::slots::{BROUGHT, Followed, TWICE};
use crate::spaces::of_spec;
use crate::tools::delete_part::DeletePartInput;
use crate::tools::submit_plan::{Assertion, PlanComponent, SubmitPlanInput};
use crate::types::Id;
use crate::verify::round;

/// How far two components have to reach into each other, along each axis, to
/// be one that stands there twice.
const SHARED_MM: f64 = 0.5;

/// What a part to make brings along, and how it stands beside the place that
/// it may be meant for. `None` where only a build tells.
pub(crate) type Along<'s> = (Brought<'s>, Option<Apart>);

/// What the parts to make bring along for the components of `plan` that stand
/// nowhere by themselves, by the plan's names for them. Each one brought is
/// for one of the plan's: where it stands right, then the nearest. One that
/// fills a slot of the layout is for that slot, and one that stood where it
/// does before the build is meant only if that is the place.
pub(crate) fn for_plan<'s>(
    plan: &SubmitPlanInput,
    before: Option<&ProjectState>,
    state: &'s ProjectState,
) -> BTreeMap<String, Along<'s>> {
    let missing: Vec<&PlanComponent> = plan
        .bought()
        .filter(|one| carried::at(state, one.part.as_str()).is_err())
        .filter(|one| state.layout().slot(one.part.as_str()).is_none())
        .collect();
    if missing.is_empty() {
        return BTreeMap::new();
    }
    let values = state.params().evaluate();
    let slots = state.layout().slots.iter();
    let in_slots: Vec<Brought> = slots
        .filter_map(|slot| Some(state.layout().brings(&slot.id, state, &values)?.0))
        .collect();
    let was = before.map_or_else(Vec::new, |before| {
        carried::brought(before, &before.params().evaluate())
    });
    let mut left: Vec<Option<Brought>> = carried::brought(state, &values)
        .into_iter()
        .filter(|it| !in_slots.contains(it))
        .map(Some)
        .collect();
    let mut pairs = Vec::new();
    for one in missing {
        let Ok((meant, place)) = meant(one, state) else {
            continue;
        };
        let part = one.part.as_str();
        for (at, it) in left.iter().enumerate() {
            let Some(it) = it
                .as_ref()
                .filter(|it| it.component == one.component.as_str())
            else {
                continue;
            };
            let apart = from_place(it, part, &place, &meant, &values);
            let right = apart.is_some_and(|apart| is_there(&apart));
            if !right && was.contains(it) {
                continue;
            }
            // On one space, two may stand one above the other.
            let far = |far: fn(&Apart) -> f64| apart.as_ref().map_or(f64::INFINITY, far);
            let (off_mm, higher) = (far(Apart::off_mm), far(|apart| apart.higher));
            pairs.push((!right, off_mm.max(OFF_MM), higher, part, at, apart));
        }
    }
    pairs.sort_by(|one, other| {
        let right = one.0.cmp(&other.0);
        right
            .then(one.1.total_cmp(&other.1))
            .then(one.2.total_cmp(&other.2))
    });
    let mut found = BTreeMap::new();
    for (_, _, _, part, at, apart) in pairs {
        if !found.contains_key(part)
            && let Some(it) = left[at].take()
        {
            found.insert(part.to_string(), (it, apart));
        }
    }
    found
}

/// What the plan's checks about a component are measured on while a part
/// brings it along, since no part of its name is there then.
pub(crate) struct Instead {
    /// The part that brings it, by the plan's name for the component.
    by: BTreeMap<String, String>,
    /// The model with each of them by itself too, where it is.
    alone: ProjectState,
}

/// That for the components of `plan` that its assertions name. `None` where
/// each of them stands by itself, or nowhere.
pub(crate) fn instead(
    plan: &SubmitPlanInput,
    before: Option<&ProjectState>,
    state: &ProjectState,
) -> Option<Instead> {
    let named = plan.assertions.iter().flat_map(|a| [&a.part, &a.to_part]);
    let named: BTreeSet<&str> = named.flatten().map(|part| part.as_str()).collect();
    let mut missing = plan
        .bought()
        .filter(|one| named.contains(one.part.as_str()) && state.part(one.part.as_str()).is_none())
        .peekable();
    missing.peek()?;
    let values = state.params().evaluate();
    let mut along = for_plan(plan, before, state);
    let (mut by, mut alone) = (BTreeMap::new(), state.clone());
    for one in missing {
        let part = one.part.as_str();
        let in_slot = state.layout().brings(part, state, &values);
        let in_slot = in_slot.filter(|(it, _)| it.component == one.component.as_str());
        let Some(it) = in_slot
            .map(|(it, _)| it)
            .or_else(|| Some(along.remove(part)?.0))
        else {
            continue;
        };
        by.insert(part.to_string(), it.part.to_string());
        if let Some(there) = it
            .pose
            .and_then(|pose| set_down(one, it.length.as_deref(), &pose, &alone).ok())
        {
            alone = there;
        }
    }
    (!by.is_empty()).then_some(Instead { by, alone })
}

impl Instead {
    /// The part that `part` of the plan stands for: the one that brings it.
    pub(crate) fn part<'a>(&'a self, part: &'a str) -> &'a str {
        self.by.get(part).map_or(part, String::as_str)
    }

    /// `a` as it is measured, and on which model. How it goes together with
    /// the others is asked of the part that brings it, since the two are one
    /// there. A size, a hole or a distance is its own, as it would be by
    /// itself.
    pub(crate) fn of<'a>(
        &'a self,
        a: &'a Assertion,
        state: &'a ProjectState,
    ) -> (Cow<'a, Assertion>, &'a ProjectState) {
        let brings = |part: &Option<Id>| self.by.get(part.as_ref()?.as_str());
        if !a.kind.is_of_assembly() {
            let its = brings(&a.part).or_else(|| brings(&a.to_part));
            return (Cow::Borrowed(a), its.map_or(state, |_| &self.alone));
        }
        let Some(by) = brings(&a.part).and_then(|by| Id::try_from(by.as_str()).ok()) else {
            return (Cow::Borrowed(a), state);
        };
        let mut of_it = a.clone();
        of_it.part = Some(by);
        (Cow::Owned(of_it), state)
    }
}

/// `state` with the plan's component `one` by itself at `pose`.
fn set_down(
    one: &PlanComponent,
    length: Option<&str>,
    pose: &Pose,
    state: &ProjectState,
) -> Result<ProjectState, String> {
    let part = one.part.as_str();
    let number = |number: f64| json!((number * 1e6).round() / 1e6);
    let there = json!({
        "part": part, "component": one.component,
        "at_mm": pose.move_mm.map(number), "turn_deg": pose.turn_deg().map(number),
    });
    let there: PlanComponent = serde_json::from_value(there).map_err(|err| err.to_string())?;
    let (mut with, place) = meant(&there, state)?;
    let why = crate::add::feature_record(&with, part, part);
    let mut said = crate::assembly::record(Some(part), "To measure it", &Context::user());
    said.feature = Some(part.to_string());
    let mut graph = carried::graph(part, one.component.as_str(), &why);
    crate::assembly::set_length(&mut graph, length.map(|length| json!(length)));
    let change = ChangeSet::default().set_part(part, graph);
    let change = change.add_intent(&why, said);
    let change = change.set_placement(part, place);
    with.apply(&change).map_err(|err| err.to_string())?;
    Ok(with)
}

/// Whether that is at the place, as near as a component by itself has to be.
fn is_there(apart: &Apart) -> bool {
    apart.alike && apart.beside.iter().all(|by| by.abs() <= OFF_MM)
}

/// Whether what a part brings along for `one` stands as the plan says, and is
/// as long. In a space it may stand higher, on the floor of its mount, as long
/// as it fits in.
pub(crate) fn as_planned(
    one: &PlanComponent,
    (it, apart): &Along,
    state: &ProjectState,
) -> Result<(), String> {
    let (part, id, mount) = (one.part.as_str(), one.component.as_str(), it.part);
    let Some((apart, pose)) = (*apart).zip(it.pose) else {
        return Err(format!(
            "{mount} holds {id}, but nobody knows whether at {part}: {}",
            unseen(mount, id)
        ));
    };
    let values = state.params().evaluate();
    if !is_there(&apart) {
        let off = match apart.alike {
            true => format!(
                "{} mm beside where the plan has {part}",
                round(apart.off_mm())
            ),
            false => format!("turned another way than the plan has {part}"),
        };
        let (meant, place) = meant(one, state)?;
        let mend = put_there(it, part, &place, &meant, &values).unwrap_or_else(|| {
            format!(
                "Turn {mount} until it does. Where it cannot hold it that way, leave {mount} as \
                 it stands, place no second {id}, and tell the user, whose plan it is"
            )
        });
        return Err(format!("{mount} holds {id}, but {off}. {mend}"));
    }
    let spec = carried::spec_of(state, id)?;
    let made = at_length(spec.clone(), it.length.as_deref(), &values)?;
    if let Some(length) = length(one) {
        as_long(&made, &at_length(spec, length.as_str(), &values)?)?;
    }
    let Some(space) = &one.space else {
        return Ok(());
    };
    let space = space.as_str();
    let element = state.skeleton_element(space);
    let room = element.and_then(|element| element.room(space, &values).ok()?);
    let reach = of_spec(&made, &pose);
    let wrong = room
        .zip(reach)
        .and_then(|(room, (itself, zones))| misfit(itself, &zones, room));
    wrong.map_or(Ok(()), |wrong| {
        let who = format!("{id} in {mount}");
        Err(crate::spaces::told(&who, space, &wrong))
    })
}

/// What to do about a component whose place nobody knows before a build.
/// Wherever such a part goes, that stays so.
pub(crate) fn unseen(mount: &str, id: &str) -> String {
    format!(
        "In {mount}, put {id} on a base plane or on the start or end face of an extrusion, and \
         hold {mount} by its origin, an axis or such a face"
    )
}

/// How `place_part` puts the part that holds `it` so that `it` comes to
/// `place`, the place `id`, with the numbers in the form the tool takes. That
/// is all the call needs beside the part and what it stands on, since it
/// replaces the place. What the user or the model wrote as an expression
/// stays one. None where the part
/// would have to tip over, and for one turned the wrong way on another part.
pub(crate) fn put_there(
    it: &Brought,
    id: &str,
    place: &Placement,
    state: &ProjectState,
    values: &Evaluation,
) -> Option<String> {
    let Some((turn, way)) = way_to(it, id, place, state, values) else {
        let apart = from_place(it, id, place, state, values)?;
        let back = crate::spaces::moved(apart.beside.map(|by| -by), "further along");
        return (apart.alike && !back.is_empty()).then(|| format!("Move {} {back}", it.part));
    };
    let held = state.placement(it.place)?;
    let of = |all: &Option<[String; 3]>, axis: usize| all.as_ref().map(|all| all[axis].clone());
    let offset: Vec<Value> = (0..3)
        .map(|axis| further(of(&held.offset, axis), way[axis], Dimension::LENGTH, "mm"))
        .collect();
    let mut set = json!({ "offset_mm": offset });
    if held.turn.is_some() || plain(turn) != "0" {
        let turns: Vec<Value> = (0..3)
            .map(|axis| {
                let by = if axis == 2 { turn } else { 0.0 };
                further(of(&held.turn, axis), by, Dimension::ANGLE, "deg")
            })
            .collect();
        set["turn_deg"] = json!(turns);
    }
    if let Some(anchor) = &held.anchor {
        set["anchor"] = json!(anchor);
    }
    if held.flip {
        set["flip"] = json!(true);
    }
    let at = match it.place == it.part {
        true => String::new(),
        false => format!(", at its place {}", it.place),
    };
    Some(format!(
        "Put {} right with place_part, on {} as before{at}, with {set}",
        it.part,
        held.on.name()
    ))
}

/// `source`, a length or an angle of the graph, and `by` more, as a tool takes
/// it.
fn further(source: Option<String>, by: f64, dimension: Dimension, unit: &str) -> Value {
    let source = source.unwrap_or_else(|| format!("0 {unit}"));
    let number = |source: &str| match expr::parse(source) {
        Ok(Expr::Number(number)) if number.dimension == dimension => Some(number.value),
        _ => None,
    };
    let tidy = |number: f64| (number * 1e4).round() / 1e4 + 0.0;
    if let Some(number) = number(&source) {
        let sum = match dimension {
            // The same way round, as one says it: 270 degrees are -90.
            Dimension::ANGLE => number + by - 360.0 * ((number + by - 180.0) / 360.0).ceil(),
            _ => number + by,
        };
        // `40`, as a model writes it, and not `40.0`.
        let sum = tidy(sum);
        return serde_json::from_str(&plain(sum)).unwrap_or(json!(sum));
    }
    // `a + 3 mm` and 2 mm more are `a + 5 mm`.
    let last = [(" + ", 1.0), (" - ", -1.0)]
        .into_iter()
        .filter_map(|(sign, way)| {
            let (head, tail) = source.rsplit_once(sign)?;
            Some((head, way * number(tail)?))
        });
    let (head, had) = last
        .max_by_key(|(head, _)| head.len())
        .unwrap_or((&source, 0.0));
    let sum = match tidy(had + by) {
        0.0 => head.to_string(),
        less if less < 0.0 => format!("{head} - {} {unit}", plain(-less)),
        more => format!("{head} + {} {unit}", plain(more)),
    };
    json!({ "expr": sum })
}

/// A part brings the component of a place along, and the same one stands there
/// by itself too: that one goes out as the part comes, and none is put beside
/// the one a part brings. `kept` is the project as the user has it. In the
/// slots of the layout that holds for everyone, elsewhere for a model.
pub(crate) fn one_each(
    before: &ProjectState,
    kept: &ProjectState,
    after: &mut ProjectState,
    followed: &mut Followed,
    ctx: &Context,
) -> Result<(), ToolError> {
    let now = pairs(after, ctx);
    if now.is_empty() {
        return Ok(());
    }
    let was = pairs(before, ctx);
    for pair in now {
        if was.contains(&pair) {
            continue;
        }
        let Pair {
            place,
            by,
            component,
            slot,
            beside,
            ..
        } = &pair;
        let there = match slot {
            true => format!("the slot {place:?}"),
            false => format!("the place {place:?}"),
        };
        let note = |code: &str, said: String| {
            let note = Warning::new(code).in_part(by).at_reference(place);
            note.saying(said)
        };
        if let Some(mend) = beside {
            let said = format!(
                "{by} brings {component} along, and the one at {there} reaches into it. The \
                 project needs one of them. {mend}"
            );
            followed.notes.push(note(TWICE, said));
            continue;
        }
        // A part brought it before, so what came is the one by itself, new or
        // from elsewhere.
        if pair.was_brought([before, after]) {
            let then = match slot {
                true => "so no other one goes there",
                false => "and that one counts, so place none there by itself",
            };
            let feature = &pair.held.1;
            return Err(invalid(
                "component",
                format!(
                    "{by} brings {component} along to {there}, {then}; for another one, set the \
                     component of that part with set_feature. Where another part has to be drilled \
                     for it, take {feature} out of {by} first"
                ),
            )
            .in_part(by));
        }
        let by_model = ctx.actor.is_model();
        let part = after.placement(place).map(|held| held.part.clone());
        let part = part.unwrap_or_default();
        let ours = !by_model || only_in(after, &part, kept);
        let gone = ours.then(|| without(after, place, ctx)).flatten();
        let Some(gone) = gone else {
            let then = way_out(&pair, &part, after, by_model.then_some(ours));
            let said = format!(
                "{by} brings {component} along to {there}, where another one stands by itself: \
                 {then}"
            );
            followed.notes.push(note(TWICE, said));
            continue;
        };
        after.apply(&gone).map_err(from_core)?;
        followed.gone.extend(gone.parts.keys().cloned());
        followed.change = std::mem::take(&mut followed.change).then(&gone);
        let said = format!(
            "{by} brings {component} along, so the one that stood at {there} by itself was taken \
             out, and nothing is to be put back there. Its holes go into {by}. Where another part \
             has to be drilled for it, take {} out of {by}, and place it by itself again",
            pair.held.1
        );
        followed.notes.push(note(BROUGHT, said));
    }
    Ok(())
}

/// How one of the two at the place of `pair` goes, where the one by itself, the
/// part `part`, cannot go out with the change. `ours` is for a model alone:
/// whether the open build made that part.
fn way_out(pair: &Pair, part: &str, state: &ProjectState, ours: Option<bool>) -> String {
    let (place, by) = (&pair.place, &pair.by);
    let (feature, by_model) = (&pair.held.1, ours.is_some());
    let with = |tool: &str| match by_model {
        true => format!(" with {tool}"),
        false => String::new(),
    };
    let click = match ours {
        Some(false) => ", which the user confirms",
        _ => "",
    };
    let out = format!("take the part {part} out{}{click}", with("delete_part"));
    // No other part's hole can go by what `by` holds.
    let drilled = carried::drilled_for(state, place);
    if !drilled.is_empty() {
        let holes = drilled.iter().map(|(of, id)| format!("{id} of {of}"));
        let holes: Vec<String> = holes.collect();
        let (holes, are) = (
            holes.join(", "),
            if holes.len() == 1 { "is" } else { "are" },
        );
        return format!(
            "{holes} {are} drilled for that one. Keep it, and take {feature} out of {by}{}; or \
             delete {holes}, and {out}",
            with("delete_feature")
        );
    }
    let joints = joints_that(state, |joint| joint.names(place));
    if !joints.is_empty() {
        return format!(
            "let {} go by the place {} of {by}{}, and {out}",
            joints.join(", "),
            pair.held.0,
            with("set_moving_joint")
        );
    }
    let mut places = state.placements().filter(|(_, held)| held.part == part);
    if places.nth(1).is_some() {
        let how = match by_model {
            true => ": place_part without `on` does that",
            false => "",
        };
        return format!("take {part} away from {place}{how}");
    }
    out
}

/// A component that stands by itself at `place`, and the one like it that the
/// part `by` brings along to there.
#[derive(Debug, Clone, PartialEq)]
struct Pair {
    place: String,
    by: String,
    /// The place of that part, and the feature that holds the component.
    held: (String, String),
    component: String,
    /// The place is a slot of the layout.
    slot: bool,
    /// For one beside the place that reaches into the one there: what to do.
    beside: Option<String>,
}

impl Pair {
    fn of(it: &Brought, place: &str, slot: bool, beside: Option<String>) -> Self {
        Self {
            place: place.to_string(),
            by: it.part.to_string(),
            held: (it.place.to_string(), it.feature.clone()),
            component: it.component.clone(),
            slot,
            beside,
        }
    }

    /// Whether a part brought the component to where it is now before the
    /// change already.
    fn was_brought(&self, [before, after]: [&ProjectState; 2]) -> bool {
        let values = before.params().evaluate();
        if self.slot {
            let brings = before.layout().brings(&self.place, before, &values);
            return brings.is_some();
        }
        let now = carried::brought(after, &after.params().evaluate());
        let this = |it: &&Brought| (it.place, &it.feature) == (&self.held.0, &self.held.1);
        let was = carried::brought(before, &values);
        now.iter().find(this).is_some_and(|it| was.contains(it))
    }
}

/// Every component of `state` that stands at a place by itself while a part
/// brings one along to there. In a slot of the layout that is one of the
/// slot's kind; anywhere else the same component, and for a model alone.
fn pairs(state: &ProjectState, ctx: &Context) -> Vec<Pair> {
    let values = state.params().evaluate();
    let in_slots = state.layout().doubled(state, &values).into_iter();
    let mut found: Vec<Pair> = in_slots
        .map(|(slot, it)| Pair::of(&it, &slot.id, true, None))
        .collect();
    if !ctx.actor.is_model() {
        return found;
    }
    let brought = carried::brought(state, &values);
    if brought.is_empty() {
        return found;
    }
    for (place, held) in state.placements() {
        let Ok(alone) = carried::at(state, place) else {
            continue;
        };
        if found.iter().any(|pair| pair.place == place) {
            continue;
        }
        let alike = brought.iter().filter(|it| it.component == alone.component);
        found.extend(alike.filter_map(|it| {
            let apart = from_place(it, place, held, state, &values)?;
            if !reach_in(it, place, state, &values)? {
                return None;
            }
            let there = is_there(&apart) && apart.past <= OFF_MM;
            let beside = (!there).then(|| mended(it, place, held, state, &values));
            Some(Pair::of(it, place, false, beside))
        }));
    }
    found
}

/// What to do about `it`, which reaches into the one like it at `place`.
fn mended(
    it: &Brought,
    place: &str,
    held: &Placement,
    state: &ProjectState,
    values: &Evaluation,
) -> String {
    let part = &held.part;
    match put_there(it, place, held, state, values) {
        Some(mend) => format!(
            "To have it where {part} stands: {mend}; {part} then goes out by itself. To have it \
             where it is in {}, take {part} out with delete_part",
            it.part
        ),
        None => format!(
            "{} cannot hold it as {part} stands: take one of the two out with delete_part",
            it.part
        ),
    }
}

/// Whether `it` and the component at `place` take up the same room, in part.
fn reach_in(it: &Brought, place: &str, state: &ProjectState, values: &Evaluation) -> Option<bool> {
    let set = |spec: Spec| at_length(spec, it.length.as_deref(), values).ok();
    let one = set(carried::spec_of(state, &it.component).ok()?)?;
    let other = carried::set_at(state, values, place).ok()?;
    let (one, _) = of_spec(&one, &it.pose?)?;
    let (other, _) = of_spec(&other, &carried::stands(state, values, place).ok()?)?;
    Some(shared(one, other))
}

fn shared(one: Extent, other: Extent) -> bool {
    let along = |([low, high], [from, to]): ([f64; 2], [f64; 2])| high.min(to) - low.max(from);
    one.into_iter()
        .zip(other)
        .all(|both| along(both) > SHARED_MM)
}

/// The change that takes the component at `place` out, when it stands nowhere
/// else and nothing hangs on it.
fn without(state: &ProjectState, place: &str, ctx: &Context) -> Option<ChangeSet> {
    let part = state.placement(place)?.part.clone();
    let places = state.placements().filter(|(_, held)| held.part == part);
    if places.count() != 1 || !joints_that(state, |joint| joint.names(place)).is_empty() {
        return None;
    }
    let input = DeletePartInput {
        part: Id::try_from(part.as_str()).ok()?,
        intent: None,
    };
    let gone = delete_part(&input, ctx, state).ok()?.change?;
    serde_json::from_value(gone).ok()
}

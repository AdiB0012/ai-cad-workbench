//! Whether the placed parts can be put together, as the tools ask (F-112;
//! architecture, "Putting the parts together"): what `check_collisions@1`
//! tells of [`Gate::taken_apart`], and what Verify makes of it (F-204, AD-18).
//!
//! **A finding is a warning.** Only straight ways are looked at, and a hand
//! may tilt a part in, so what a build brings about is said to the model and
//! to the user and fails nothing. A plan that asks for `can_be_assembled`
//! wants more, and fails on it.
//!
//! **Two things that are in each other are a collision,** and no finding
//! here. A check does not say that all goes together while there is one.

use std::collections::BTreeSet;

use acw_core::ProjectState;

use crate::collisions::{
    SPELLED_OUT, both, listed, nowhere, places_of, sentence, stands_alone, touched, who,
};
use crate::geometry::{
    AssemblyOrder, Collision, Collisions, Gate, Meets, NoWay, NotCompared, Side, Unreachable,
};
use crate::tools::check_collisions::{
    CollisionsMeasure, LISTED, PlacesNotCompared, StuckFinding, StuckKind, Thing,
};
use crate::tools::submit_plan::Assertion;
use crate::verify::{Check, Depth, Status, round};

/// The check of a build that no assertion of the plan asks for, as
/// `assembly.collisions` is.
const OF_BUILD: &str = "assembly.order";

/// Adds to `measure`, which tells of the collisions `found`, what cannot be
/// put in where it stands. With `places`, only what is stuck at one of them or
/// because of one.
pub(crate) fn tell(
    measure: &mut CollisionsMeasure,
    found: &Collisions,
    order: &AssemblyOrder,
    model: &ProjectState,
    places: Option<&BTreeSet<String>>,
) {
    let asked = |one: &&Unreachable| places.is_none_or(|places| concerns(one, model, places));
    let stuck: Vec<&Unreachable> = order.findings.iter().filter(asked).collect();
    let not_looked_at: Vec<&NotCompared> = (order.not_looked_at.iter())
        .filter(|one| order.waits || !found.not_compared.contains(one))
        .collect();
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    measure.stuck_count = count(stuck.len());
    measure.stuck = stuck.into_iter().take(LISTED).map(finding).collect();
    measure.not_looked_at_count = count(not_looked_at.len());
    measure.not_looked_at = (not_looked_at.into_iter())
        .take(LISTED)
        .map(|one| PlacesNotCompared {
            places: one.places.clone(),
            reason: one.message.clone(),
        })
        .collect();
}

/// Whether `found` is about one of `places`. What its own part is in the way
/// of is so wherever the part stands, and named at the first place only.
fn concerns(found: &Unreachable, model: &ProjectState, places: &BTreeSet<String>) -> bool {
    let own = found.by.iter().all(|by| by.place == found.what.place);
    let stands = |place: &String| {
        let at = model.placement(place);
        at.is_some_and(|at| at.part == found.what.part)
    };
    sides(found).any(|side| places.contains(&side.place)) || (own && places.iter().any(stands))
}

/// What is stuck, then what is in its way.
fn sides(found: &Unreachable) -> impl Iterator<Item = &Side> {
    std::iter::once(&found.what).chain(&found.by)
}

fn finding(found: &Unreachable) -> StuckFinding {
    let thing = |side: &Side| Thing {
        place: side.place.clone(),
        part: side.part.clone(),
        item: side.item.clone(),
    };
    // A part may have several bodies in the way.
    let mut by: Vec<Thing> = Vec::new();
    for one in found.by.iter().map(thing) {
        if !by.contains(&one) {
            by.push(one);
        }
    }
    StuckFinding {
        kind: match found.kind {
            NoWay::Screw => StuckKind::Screw,
            NoWay::Insert => StuckKind::Insert,
            NoWay::Bought => StuckKind::Bought,
            NoWay::Part => StuckKind::Part,
        },
        what: thing(&found.what),
        by,
        free_mm: found.tool.map(|tool| tool.free_mm),
        needs_mm: found.tool.map(|tool| tool.needs_mm),
    }
}

/// Whether the assertion `a` holds: everything can be put in where it stands,
/// or everything that has to do with its part. The parts are taken apart once
/// the build is done.
pub(crate) fn asserted(
    a: &Assertion,
    state: &ProjectState,
    gate: &mut Gate,
    depth: Depth,
) -> Check {
    let id = a.id.as_str();
    let places = match places_of(a, state) {
        Ok(places) => places,
        Err(check) => return check,
    };
    if depth == Depth::Quick {
        let why = "whether everything can be put in is looked at once the build is done";
        return Check::new(id, Status::Pending, None, Some(why.into()));
    }
    let order = gate.taken_apart(state);
    let asked = |one: &&Unreachable| {
        let places = places.as_ref();
        places.is_none_or(|places| concerns(one, state, places))
    };
    let stuck: Vec<&Unreachable> = order.findings.iter().filter(asked).collect();
    let overlaps = overlaps(state, gate, places.as_ref());
    let overlaps: Vec<&Collision> = overlaps.iter().collect();
    let said = |listed: String| Some(listed).filter(|listed| !listed.is_empty());
    let why = both(
        said(listed(&stuck, said_of)),
        said(listed(&overlaps, sentence)),
    );
    let left_out = left_out(state);
    if why.is_some() {
        return Check::new(id, Status::Failed, None, both(why, left_out));
    }
    let of_it = |one: &&NotCompared| {
        let places = places.as_ref().filter(|_| !order.waits);
        places.is_none_or(|places| one.places.iter().any(|at| places.contains(at)))
    };
    if let Some(one) = order.not_looked_at.iter().find(of_it) {
        let why = Some(not_known(one));
        return Check::new(id, Status::Unchecked, None, both(why, left_out));
    }
    let status = if stands_alone(a, state) && left_out.is_some() {
        Status::Unchecked
    } else {
        Status::Passed
    };
    Check::new(id, status, None, left_out)
}

/// What the build from `before` to `state` brought about that cannot be put
/// in: a warning. What was so before stays a note. Whatever came of it, it
/// says which parts have no place and were not looked at. None when the build
/// left every place as it was, or nothing stands there that has to be put in.
pub(crate) fn of_build(
    before: Option<&ProjectState>,
    state: &ProjectState,
    gate: &mut Gate,
) -> Option<Check> {
    let before = before?;
    if touched(before, state, gate).is_empty() {
        return None;
    }
    let left_out = left_out(state);
    let now = gate.taken_apart(state);
    let was = if now.findings.is_empty() && now.not_looked_at.is_empty() {
        AssemblyOrder::default()
    } else {
        gate.taken_apart(before)
    };
    let (old, new): (Vec<&Unreachable>, Vec<&Unreachable>) = (now.findings.iter())
        .partition(|now| was.findings.iter().any(|was| same_mistake(now, was)));
    if !new.is_empty() {
        let why = both(Some(listed(&new, said_of)), left_out);
        return Some(Check::new(OF_BUILD, Status::Warned, None, why));
    }
    if !overlaps(state, gate, None).is_empty() {
        return None;
    }
    let mut unknown = now.not_looked_at.iter();
    if let Some(one) = unknown.find(|one| now.waits || !was.not_looked_at.contains(one)) {
        let why = both(Some(not_known(one)), left_out);
        return Some(Check::new(OF_BUILD, Status::Unchecked, None, why));
    }
    let bought = now.screw_count + now.insert_count;
    if state.placements().nth(1).is_none() && bought == 0 && old.is_empty() {
        return None;
    }
    let mut so_before: Vec<String> = Vec::new();
    if !old.is_empty() {
        so_before.push(listed(&old, said_of));
    }
    so_before.extend(now.not_looked_at.first().map(not_known));
    let note =
        (!so_before.is_empty()).then(|| format!("as before this build: {}", so_before.join("; ")));
    Some(Check::new(
        OF_BUILD,
        Status::Passed,
        None,
        both(note, left_out),
    ))
}

/// The things that are in each other at one of `places`, or anywhere.
pub(crate) fn overlaps(
    state: &ProjectState,
    gate: &mut Gate,
    places: Option<&BTreeSet<String>>,
) -> Vec<Collision> {
    let found = gate.collisions(state, state.clearance_mm(), places, true);
    (found.findings.into_iter())
        .filter(|one| matches!(one.how, Meets::Overlap { .. }))
        .collect()
}

/// Whether `now` is the mistake that `was` there before: the same thing is
/// stuck, and something that was in its way still is. Inside one part it is
/// so at every place, and which of them names it may change.
fn same_mistake(now: &Unreachable, was: &Unreachable) -> bool {
    let within = |one: &Unreachable| one.by.iter().all(|by| by.place == one.what.place);
    let name = |side: &Side| (side.part.clone(), side.item.clone(), side.body.clone());
    let own = within(now) && within(was);
    let place = |side: &Side| (!own).then(|| side.place.clone());
    let same = |a: &Side, b: &Side| name(a) == name(b) && place(a) == place(b);
    now.kind == was.kind
        && same(&now.what, &was.what)
        && (now.by.is_empty() || now.by.iter().any(|by| was.by.iter().any(|b| same(by, b))))
}

/// Why nobody knows whether everything can be put in.
fn not_known(one: &NotCompared) -> String {
    let named = one.places.len().min(SPELLED_OUT);
    let mut places = one.places[..named].join(", ");
    if one.places.len() > named {
        places = format!("{places} and {} more", one.places.len() - named);
    }
    format!("{places} could not be looked at: {}", one.message)
}

/// What an answer says of the parts that stand nowhere, in words the model can
/// repeat. None when every part has a place.
fn left_out(model: &ProjectState) -> Option<String> {
    let (who, one) = nowhere(model)?;
    let it = if one { "it" } else { "they" };
    Some(format!("{who}, so whether {it} can be put in is not known"))
}

/// What is stuck and what is in its way, in a sentence the model can repeat.
fn said_of(found: &Unreachable) -> String {
    let what = who(&found.what);
    let mut by: Vec<String> = Vec::new();
    for name in found.by.iter().map(who) {
        if !by.contains(&name) {
            by.push(name);
        }
    }
    let more = by.len().saturating_sub(SPELLED_OUT);
    by.truncate(SPELLED_OUT);
    if more > 0 {
        by.push(format!("{more} more"));
    }
    let is = if by.len() == 1 { "is" } else { "are" };
    let by = match by.as_slice() {
        [] => "something".to_string(),
        [one] => one.clone(),
        [others @ .., last] => format!("{} and {last}", others.join(", ")),
    };
    let Some(tool) = found.tool else {
        return format!("{what} has no straight way in: {by} {is} in the way");
    };
    let (none, name) = if found.kind == NoWay::Insert {
        ("no soldering iron", "iron")
    } else {
        ("no key", "key")
    };
    format!(
        "{none} reaches {what}: {by} {is} in the way after {} mm, and the {name} needs {} mm",
        round(tool.free_mm),
        round(tool.needs_mm)
    )
}

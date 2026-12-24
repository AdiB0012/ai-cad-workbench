//! How placed parts go together, as the tools ask (F-112): what
//! `check_collisions@1` tells of [`Gate::collisions`], the clearance the user
//! sets with `set_clearance@1`, and what Verify makes of it (F-204, AD-18).
//!
//! **What was so before the build stays a note.** A build that adds a nose is
//! not asked to move a wheel it found in the chassis. It is the build's own
//! when the two things did not meet in the committed model, or meet worse
//! now.

use std::collections::{BTreeMap, BTreeSet};

use acw_core::{ChangeSet, ProjectState};

use crate::envelope::Outcome;
use crate::error::ToolError;
use crate::geometry::{Collision, Collisions, Gate, Meets, NotCompared, Placed, Side};
use crate::tools::check_collisions::{
    CheckCollisionsInput, CollisionFinding, CollisionKind, CollisionSide, CollisionsMeasure,
    LISTED, PlacesNotCompared,
};
use crate::tools::set_clearance::{ClearanceMeasure, SetClearanceInput};
use crate::tools::submit_plan::Assertion;
use crate::verify::{Check, Depth, Status, round};

/// The check of a build that no assertion of the plan asks for. An
/// assertion's id holds no period, so the two cannot meet.
const OF_BUILD: &str = "assembly.collisions";

/// How many findings a check spells out.
const SPELLED_OUT: usize = 5;

/// An overlap this much larger (mm³, and a share of it) or a gap this much
/// smaller (mm) than before the build is worse, and not the kernel's noise.
const WORSE_MM3: f64 = 0.01;
const WORSE_SHARE: f64 = 0.001;
const WORSE_GAP_MM: f64 = 0.001;

/// `check_collisions@1` on `model`: every pair that is near enough is
/// compared now unless its answer is kept.
pub(crate) fn check_collisions(
    gate: &mut Gate,
    model: &ProjectState,
    input: &CheckCollisionsInput,
) -> Result<Outcome, ToolError> {
    if model.placements().next().is_none() {
        return Err(ToolError::invalid(
            "places",
            "no part has a place in the project yet; place_part gives it one",
        ));
    }
    let mut asked: BTreeSet<String> = BTreeSet::new();
    for (n, place) in input.places.iter().flat_map(|p| p.iter()).enumerate() {
        let place = place.as_str();
        if model.placement(place).is_none() {
            return Err(ToolError::invalid(
                format!("places[{n}]"),
                format!("no part stands at a place {place:?}"),
            ));
        }
        asked.insert(place.to_string());
    }
    // 0 asks for overlaps alone, whatever the project's clearance is.
    let clearance_mm = match input.clearance_mm {
        Some(mm) => Some(mm).filter(|mm| *mm > 0.0),
        None => model.clearance_mm(),
    };
    let places = input.places.as_ref().map(|_| &asked);
    let found = gate.collisions(model, clearance_mm, places, true);
    Ok(Outcome::measured(&told(&found)))
}

/// `set_clearance@1`: the air the user wants between any two placed parts.
pub(crate) fn set_clearance(input: &SetClearanceInput) -> Outcome {
    let mut outcome = Outcome::measured(&ClearanceMeasure {
        clearance_mm: input.clearance_mm,
    });
    let change = ChangeSet::default().set_clearance(input.clearance_mm);
    outcome.change = serde_json::to_value(change).ok();
    outcome
}

fn told(found: &Collisions) -> CollisionsMeasure {
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    // Two places touch once, however many of their screws do.
    let mut touching: Vec<[String; 2]> = Vec::new();
    for touch in &found.touching {
        let pair = [touch.a.place.clone(), touch.b.place.clone()];
        if pair[0] != pair[1] && !touching.contains(&pair) {
            touching.push(pair);
        }
    }
    CollisionsMeasure {
        clearance_mm: found.clearance_mm,
        findings: found.findings.iter().take(LISTED).map(finding).collect(),
        finding_count: count(found.findings.len()),
        touching_count: count(touching.len()),
        touching: touching.into_iter().take(LISTED).collect(),
        not_compared: found
            .not_compared
            .iter()
            .take(LISTED)
            .map(|one| PlacesNotCompared {
                places: one.places.clone(),
                reason: one.message.clone(),
            })
            .collect(),
        not_compared_count: count(found.not_compared.len()),
    }
}

fn finding(collision: &Collision) -> CollisionFinding {
    let side = |side: &Side| CollisionSide {
        place: side.place.clone(),
        part: side.part.clone(),
        item: side.item.clone(),
        faces: side.faces.clone(),
    };
    let (a, b) = (side(&collision.a), side(&collision.b));
    match &collision.how {
        Meets::Overlap {
            volume_mm3,
            size_mm,
            deep_mm,
            at_mm,
            ..
        } => CollisionFinding {
            kind: CollisionKind::Overlap,
            a,
            b,
            at_mm: *at_mm,
            volume_mm3: Some(*volume_mm3),
            size_mm: Some(*size_mm),
            deep_mm: Some(*deep_mm),
            gap_mm: None,
        },
        Meets::Close {
            gap_mm,
            from_mm,
            to_mm,
        } => CollisionFinding {
            kind: CollisionKind::TooClose,
            a,
            b,
            at_mm: std::array::from_fn(|i| (from_mm[i] + to_mm[i]) / 2.0),
            volume_mm3: None,
            size_mm: None,
            deep_mm: None,
            gap_mm: Some(*gap_mm),
        },
    }
}

/// Whether the assertion `a` holds: its part, or every part without one,
/// keeps clear of the others where it stands. The parts are compared once
/// the build is done: on the way there, one may stand where another goes
/// next.
pub(crate) fn asserted(
    a: &Assertion,
    state: &ProjectState,
    gate: &mut Gate,
    depth: Depth,
) -> Check {
    let id = a.id.as_str();
    let mut places = None;
    if let Some(part) = &a.part {
        let part = part.as_str();
        if state.part(part).is_none() {
            return Check::failed(id, None, format!("there is no part {part:?}"));
        }
        let of_part = |(place, at): (&str, &acw_core::Placement)| {
            (at.part == part).then(|| place.to_string())
        };
        places = Some(
            state
                .placements()
                .filter_map(of_part)
                .collect::<BTreeSet<_>>(),
        );
    }
    if places
        .as_ref()
        .map_or(state.placements().next().is_none(), BTreeSet::is_empty)
    {
        let who = a.part.as_ref().map_or("no part", |part| part.as_str());
        let has = if a.part.is_some() {
            "has no place"
        } else {
            "has a place"
        };
        return Check::failed(
            id,
            None,
            format!("{who} {has} in the project: place_part gives it one"),
        );
    }
    if depth == Depth::Quick {
        let why = "the placed parts are compared once the build is done";
        return Check::new(id, Status::Pending, None, Some(why.into()));
    }
    // The plan may ask for more air than the user does, and never for less:
    // a model that writes a smaller number would pass its own work (AD-18).
    let clearance_mm = [a.min_mm.filter(|mm| *mm > 0.0), state.clearance_mm()]
        .into_iter()
        .flatten()
        .reduce(f64::max);
    let found = gate.collisions(state, clearance_mm, places.as_ref(), true);
    judged(
        id,
        &found.findings.iter().collect::<Vec<_>>(),
        &found.not_compared.iter().collect::<Vec<_>>(),
    )
}

/// How the parts that the build from `before` to `state` placed, moved or
/// changed go together with the others. None when there are none.
pub(crate) fn of_build(
    before: Option<&ProjectState>,
    state: &ProjectState,
    gate: &mut Gate,
) -> Option<Check> {
    let before = before?;
    state.placements().next()?;
    let stood: BTreeMap<String, Placed> = gate.places(before).into_iter().collect();
    let mut changed: BTreeMap<&str, bool> = BTreeMap::new();
    let mut places = BTreeSet::new();
    for (place, stands) in gate.places(state) {
        let Some(placement) = state.placement(&place) else {
            continue;
        };
        let part = placement.part.as_str();
        let moved = before.placement(&place).is_none_or(|was| was.part != part)
            || stood.get(&place) != Some(&stands);
        if moved
            || *changed
                .entry(part)
                .or_insert_with(|| Gate::differs(before, state, part))
        {
            places.insert(place);
        }
    }
    if places.is_empty() {
        return None;
    }
    let now = gate.collisions(state, state.clearance_mm(), Some(&places), true);
    if now.pair_count == 0 && now.not_compared.is_empty() && state.placements().nth(1).is_none() {
        return None;
    }
    if now.findings.is_empty() && now.not_compared.is_empty() {
        return Some(Check::passed(OF_BUILD, None));
    }
    let was = gate.collisions(before, state.clearance_mm(), Some(&places), true);
    let (old, new): (Vec<&Collision>, Vec<&Collision>) = now
        .findings
        .iter()
        .partition(|now| was.findings.iter().any(|was| no_worse(now, was)));
    let not_compared: Vec<&NotCompared> = now
        .not_compared
        .iter()
        .filter(|one| !was.not_compared.contains(one))
        .collect();
    if new.is_empty() && not_compared.is_empty() {
        let note =
            (!old.is_empty()).then(|| format!("as before this build: {}", spelled_out(&old)));
        return Some(Check::new(OF_BUILD, Status::Passed, None, note));
    }
    Some(judged(OF_BUILD, &new, &not_compared))
}

fn judged(id: &str, findings: &[&Collision], not_compared: &[&NotCompared]) -> Check {
    if !findings.is_empty() {
        return Check::failed(id, None, spelled_out(findings));
    }
    match not_compared.first() {
        Some(one) => Check::new(
            id,
            Status::Unchecked,
            None,
            Some(format!(
                "{} could not be compared: {}",
                one.places.join(" and "),
                one.message
            )),
        ),
        None => Check::passed(id, None),
    }
}

/// Whether `now` is what `was` before, or less of it.
fn no_worse(now: &Collision, was: &Collision) -> bool {
    let sides = |c: &Collision| {
        [&c.a, &c.b].map(|side| (side.place.clone(), side.item.clone(), side.body.clone()))
    };
    sides(now) == sides(was)
        && match (&now.how, &was.how) {
            (
                Meets::Overlap {
                    volume_mm3: now, ..
                },
                Meets::Overlap {
                    volume_mm3: was, ..
                },
            ) => *now <= was * (1.0 + WORSE_SHARE) + WORSE_MM3,
            (Meets::Close { gap_mm: now, .. }, Meets::Close { gap_mm: was, .. }) => {
                *now >= was - WORSE_GAP_MM
            }
            (Meets::Close { .. }, Meets::Overlap { .. }) => true,
            (Meets::Overlap { .. }, Meets::Close { .. }) => false,
        }
}

/// The findings in a sentence each, the worst first.
fn spelled_out(findings: &[&Collision]) -> String {
    let mut said: Vec<String> = findings
        .iter()
        .take(SPELLED_OUT)
        .map(|one| sentence(one))
        .collect();
    if let Some(more) = findings
        .len()
        .checked_sub(SPELLED_OUT)
        .filter(|more| *more > 0)
    {
        said.push(format!("{more} more"));
    }
    said.join("; ")
}

fn sentence(found: &Collision) -> String {
    let who = |side: &Side| match &side.item {
        Some(item) => format!("{item} in {}", side.place),
        None => side.place.clone(),
    };
    let at = |at: [f64; 3]| {
        let [x, y, z] = at.map(round);
        format!("at {x}, {y}, {z}")
    };
    let (a, b) = (who(&found.a), who(&found.b));
    match &found.how {
        Meets::Overlap {
            volume_mm3,
            size_mm,
            deep_mm,
            at_mm,
            ..
        } => {
            let [l, w, h] = size_mm.map(round);
            format!(
                "{a} and {b} overlap by {} mm³, {} mm deep, {l} x {w} x {h} mm, {}",
                round(*volume_mm3),
                round(*deep_mm),
                at(*at_mm)
            )
        }
        Meets::Close {
            gap_mm, from_mm, ..
        } => {
            format!(
                "{a} and {b} are only {} mm apart {}",
                round(*gap_mm),
                at(*from_mm)
            )
        }
    }
}

//! How placed parts go together, as the tools ask (F-112): what
//! `check_collisions@1` tells of [`Gate::collisions`], the clearance the user
//! sets with `set_clearance@1`, and what Verify makes of it (F-204, AD-18).
//!
//! **What was so before the build stays a note.** A build that adds a nose is
//! not asked to move a wheel it found in the chassis. It is the build's own
//! when the two things did not meet in the committed model, or meet worse
//! now.
//!
//! **A part without a place is not free of the others.** Nothing is compared
//! with it, so every answer names it: an answer that only says "none" reads
//! as if it had been checked too.
//!
//! **What cannot be put in comes with the same answer** ([`crate::apart`]):
//! whether a car can be built is one question to the user. What the parts meet
//! while the joints move ([`crate::on_the_way`]) comes when it is asked for.

use std::collections::{BTreeMap, BTreeSet};

use acw_checks::spaces::Remedy;
use acw_core::assembly::{On, OnSkeleton, Placement};
use acw_core::skeleton::Element;
use acw_core::{ChangeSet, ProjectState, pieces};

use crate::envelope::{Outcome, Warning};
use crate::error::ToolError;
use crate::geometry::{Collision, Collisions, Gate, Meets, NotCompared, Placed, Side, bends};
use crate::spaces::NoRoom;
use crate::tools::check_collisions::{
    CheckCollisionsInput, CollisionFinding, CollisionKind, CollisionSide, CollisionsMeasure,
    KeptFor, LISTED, NoRoomFinding, PlacesNotCompared, TooLong,
};
use crate::tools::set_clearance::{ClearanceMeasure, SetClearanceInput};
use crate::tools::submit_plan::Assertion;
use crate::types::BaseAxis;
use crate::verify::{Check, Depth, Status, round};

/// The check of a build that no assertion of the plan asks for. An
/// assertion's id holds no period, so the two cannot meet.
const OF_BUILD: &str = "assembly.collisions";

/// How many findings a check spells out, and how many parts a sentence names.
pub(crate) const SPELLED_OUT: usize = 5;

/// An overlap this much larger (mm³, and a share of it) or a gap this much
/// smaller (mm) than before the build is worse, and not the kernel's noise.
const WORSE_MM3: f64 = 0.01;
const WORSE_SHARE: f64 = 0.001;
const WORSE_GAP_MM: f64 = 0.001;

/// The parts of `model` that stand nowhere, by their ids: nothing is compared
/// with them. The whole part stands for its pieces and what joins them
/// (F-803).
pub fn not_placed(model: &ProjectState) -> Vec<&str> {
    let placed: BTreeSet<&str> = model.placements().map(|(_, at)| at.part.as_str()).collect();
    model
        .part_ids()
        .filter(|part| !placed.contains(part) && pieces::stands_for(model, part).is_none())
        .collect()
}

/// What an answer about collisions says of the parts that stand nowhere, in
/// words the model can repeat. None when every part has a place.
pub(crate) fn left_out(model: &ProjectState) -> Option<String> {
    let (who, one) = nowhere(model)?;
    let rest = if one {
        "so nothing was compared with it: whether it runs into another part is not known"
    } else {
        "so nothing was compared with them: whether they run into another part is not known"
    };
    Some(format!("{who}, {rest}"))
}

/// The parts that stand nowhere, as a sentence begins with them, and whether
/// it is one alone. None when every part has a place.
pub(crate) fn nowhere(model: &ProjectState) -> Option<(String, bool)> {
    let parts = not_placed(model);
    let who = match parts.as_slice() {
        [] => return None,
        [one] => return Some((format!("{one} has no place yet"), true)),
        [named @ .., last] if parts.len() <= SPELLED_OUT => {
            format!("{} and {last}", named.join(", "))
        }
        _ => format!(
            "{} and {} more",
            parts[..SPELLED_OUT].join(", "),
            parts.len() - SPELLED_OUT
        ),
    };
    Some((format!("{who} have no place yet"), false))
}

/// `check_collisions@1` on `model`: every pair that is near enough is
/// compared now unless its answer is kept, and the assembly is taken apart.
pub(crate) fn check_collisions(
    gate: &mut Gate,
    model: &ProjectState,
    input: &CheckCollisionsInput,
) -> Result<Outcome, ToolError> {
    if model.placements().next().is_none() {
        return Err(ToolError::invalid(
            "places",
            "no part has a place in the project yet, so nothing can be compared; place_part \
             gives it one",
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
    let mut measure = told(&found, &not_placed(model));
    let no_room = crate::spaces::no_room(gate, model);
    let no_room = no_room
        .iter()
        .filter(|one| places.is_none_or(|places| places.contains(&one.place)));
    let no_room: Vec<&NoRoom> = no_room.collect();
    measure.no_room_count = u32::try_from(no_room.len()).unwrap_or(u32::MAX);
    measure.no_room = no_room
        .into_iter()
        .take(LISTED)
        .map(no_room_there)
        .collect();
    let order = gate.taken_apart(model);
    crate::apart::tell(&mut measure, &found, &order, model, places);
    let (on_the_way, moving) = if input.moving {
        let (ways, nothing_moved) = crate::on_the_way::tell(gate, model, clearance_mm, places);
        (Some(ways), nothing_moved)
    } else {
        (None, crate::on_the_way::in_place_only(model))
    };
    measure.on_the_way = on_the_way;
    let mut outcome = Outcome::measured(&measure);
    outcome
        .warnings
        .extend(left_out(model).map(|why| Warning::new("PARTS_NOT_PLACED").saying(why)));
    outcome.warnings.extend(moving);
    Ok(outcome)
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

fn told(found: &Collisions, not_placed: &[&str]) -> CollisionsMeasure {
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
        no_room: Vec::new(),
        no_room_count: 0,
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
        not_placed: not_placed
            .iter()
            .take(LISTED)
            .map(ToString::to_string)
            .collect(),
        not_placed_count: count(not_placed.len()),
        stuck: Vec::new(),
        stuck_count: 0,
        not_looked_at: Vec::new(),
        not_looked_at_count: 0,
        on_the_way: None,
    }
}

fn no_room_there(found: &NoRoom) -> NoRoomFinding {
    let misfit = &found.misfit;
    NoRoomFinding {
        place: found.place.clone(),
        part: found.part.clone(),
        space: found.space.clone(),
        zone: misfit.zone.map(KeptFor::from),
        too_long: (misfit.too_long.iter())
            .map(|one| TooLong {
                axis: [BaseAxis::X, BaseAxis::Y, BaseAxis::Z][one.axis],
                needs_mm: one.needs_mm,
                has_mm: one.has_mm,
            })
            .collect(),
        move_mm: misfit.move_mm,
        fits_turned: misfit.fits_turned,
    }
}

fn finding(collision: &Collision) -> CollisionFinding {
    let side = |side: &Side| CollisionSide {
        place: side.place.clone(),
        part: side.part.clone(),
        item: side.item.clone(),
        faces: side.faces.clone(),
    };
    let mut finding = CollisionFinding {
        kind: CollisionKind::Overlap,
        a: side(&collision.a),
        b: side(&collision.b),
        at_mm: [0.0; 3],
        volume_mm3: None,
        size_mm: None,
        deep_mm: None,
        gap_mm: None,
        zone: None,
        needs_mm: None,
        has_mm: None,
        move_mm: None,
    };
    match &collision.how {
        Meets::Overlap {
            volume_mm3,
            size_mm,
            deep_mm,
            at_mm,
            remedy,
            ..
        } => {
            finding.at_mm = *at_mm;
            finding.volume_mm3 = Some(*volume_mm3);
            finding.size_mm = Some(*size_mm);
            finding.deep_mm = Some(*deep_mm);
            match remedy {
                Some(Remedy::TooLong { needs_mm, has_mm }) => {
                    finding.needs_mm = Some(*needs_mm);
                    finding.has_mm = Some(*has_mm);
                }
                Some(Remedy::Move { by_mm }) => finding.move_mm = Some(*by_mm),
                None => {}
            }
        }
        Meets::KeepOut {
            zone,
            volume_mm3,
            size_mm,
            deep_mm,
            at_mm,
            ..
        } => {
            finding.kind = CollisionKind::KeepOut;
            finding.zone = Some(KeptFor::from(*zone));
            finding.at_mm = *at_mm;
            finding.volume_mm3 = Some(*volume_mm3);
            finding.size_mm = Some(*size_mm);
            finding.deep_mm = Some(*deep_mm);
        }
        Meets::Close {
            gap_mm,
            from_mm,
            to_mm,
        } => {
            finding.kind = CollisionKind::TooClose;
            finding.at_mm = std::array::from_fn(|i| (from_mm[i] + to_mm[i]) / 2.0);
            finding.gap_mm = Some(*gap_mm);
        }
    }
    finding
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
    let places = match places_of(a, state) {
        Ok(places) => places,
        Err(check) => return check,
    };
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
    let left_out = left_out(state);
    let check = judged(
        id,
        &found.findings.iter().collect::<Vec<_>>(),
        &found.not_compared.iter().collect::<Vec<_>>(),
        left_out.clone(),
    );
    // With nothing else in place, nothing was compared. That is no pass
    // while the parts it could run into have no place.
    if stands_alone(a, state) && check.status == Status::Passed && left_out.is_some() {
        return Check::new(id, Status::Unchecked, None, left_out);
    }
    check
}

/// The places that the assertion `a` is about, or None for all of them. The
/// check it fails when its part, or every part, stands nowhere.
pub(crate) fn places_of(
    a: &Assertion,
    state: &ProjectState,
) -> Result<Option<BTreeSet<String>>, Check> {
    let nowhere = |who: &str| {
        let why = format!("{who} in the project: place_part gives it one");
        Check::failed(a.id.as_str(), None, why)
    };
    let Some(part) = a.part.as_ref().map(|part| part.as_str()) else {
        return match state.placements().next() {
            Some(_) => Ok(None),
            None => Err(nowhere("no part has a place")),
        };
    };
    if state.part(part).is_none() {
        let why = format!("there is no part {part:?}");
        return Err(Check::failed(a.id.as_str(), None, why));
    }
    let places: BTreeSet<String> = (state.placements())
        .filter(|(_, at)| at.part == part)
        .map(|(place, _)| place.to_string())
        .collect();
    if places.is_empty() {
        return Err(nowhere(&format!("{part} has no place")));
    }
    Ok(Some(places))
}

/// Whether nothing stands beside what the assertion `a` is about.
pub(crate) fn stands_alone(a: &Assertion, state: &ProjectState) -> bool {
    let others = (state.placements())
        .filter(|(_, at)| a.part.as_ref().is_none_or(|part| at.part != part.as_str()))
        .count();
    others < if a.part.is_some() { 1 } else { 2 }
}

/// The places that the build from `before` to `state` added or moved, and
/// those whose part it changed: its shape, or whether it is soft, which says
/// whether it may be stretched over another.
pub(crate) fn touched(
    before: &ProjectState,
    state: &ProjectState,
    gate: &mut Gate,
) -> BTreeSet<String> {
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
            || *changed.entry(part).or_insert_with(|| {
                Gate::differs(before, state, part) || bends(before, part) != bends(state, part)
            })
        {
            places.insert(place);
        }
    }
    places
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
    let places = touched(before, state, gate);
    // A part the build made or changed may have no place. Then it is left
    // out, and the model reads so before it writes of collisions.
    let places = if !places.is_empty() {
        Some(places)
    } else if not_placed(state)
        .into_iter()
        .any(|part| Gate::reshaped(before, state, part))
    {
        None
    } else {
        return None;
    };
    let left_out = left_out(state);
    let now = gate.collisions(state, state.clearance_mm(), places.as_ref(), true);
    let alone = state.placements().nth(1).is_none();
    if now.pair_count == 0 && now.not_compared.is_empty() && alone && left_out.is_none() {
        return None;
    }
    if now.findings.is_empty() && now.not_compared.is_empty() {
        return Some(Check::new(OF_BUILD, Status::Passed, None, left_out));
    }
    let was = gate.collisions(before, state.clearance_mm(), places.as_ref(), true);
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
        return Some(Check::new(
            OF_BUILD,
            Status::Passed,
            None,
            both(note, left_out),
        ));
    }
    Some(judged(OF_BUILD, &new, &not_compared, left_out))
}

/// Whether `part` stands in the way of something in `after` that it did not
/// in `before`, or stands worse: of another part, or of a bought part in it. A
/// part without a place is held against its own bought parts alone, as if it
/// stood somewhere.
pub(crate) fn in_the_way(
    gate: &mut Gate,
    before: &ProjectState,
    after: &ProjectState,
    part: &str,
) -> bool {
    let placed = |state: &ProjectState| -> BTreeSet<String> {
        let at = state.placements().filter(|(_, at)| at.part == part);
        at.map(|(place, _)| place.to_string()).collect()
    };
    let (mut before, mut after) = (before.clone(), after.clone());
    if placed(&after).is_empty() {
        let zero = || "0 mm".to_string();
        let stand = ChangeSet::default()
            .set_element(
                ALONE,
                Element::Point {
                    at: [zero(), zero(), zero()],
                },
            )
            .set_placement(
                ALONE,
                Placement {
                    part: part.to_string(),
                    anchor: None,
                    on: On::Skeleton(OnSkeleton {
                        skeleton: ALONE.to_string(),
                    }),
                    offset: None,
                    turn: None,
                    flip: false,
                },
            );
        if before.apply(&stand).is_err() || after.apply(&stand).is_err() {
            return false;
        }
    }
    let places = placed(&after);
    let clearance_mm = after.clearance_mm();
    let now = gate.collisions(&after, clearance_mm, Some(&places), true);
    if now.findings.is_empty() {
        return false;
    }
    let was = gate.collisions(&before, clearance_mm, Some(&places), true);
    let known = |now: &Collision| was.findings.iter().any(|was| no_worse(now, was));
    !now.findings.iter().all(known)
}

/// The name of the place that a part without one gets for
/// [`in_the_way`]: no name of the user's, who gives none a number in front.
const ALONE: &str = "only_for_this_look";

/// A check of how parts go together. Whatever came of it, it says which
/// parts it `left_out`.
fn judged(
    id: &str,
    findings: &[&Collision],
    not_compared: &[&NotCompared],
    left_out: Option<String>,
) -> Check {
    let (status, why) = if !findings.is_empty() {
        (Status::Failed, Some(spelled_out(findings)))
    } else if let Some(one) = not_compared.first() {
        let places = one.places.join(" and ");
        let why = format!("{places} could not be compared: {}", one.message);
        (Status::Unchecked, Some(why))
    } else {
        (Status::Passed, None)
    };
    Check::new(id, status, None, both(why, left_out))
}

/// Two remarks in one line, or the one there is.
pub(crate) fn both(first: Option<String>, second: Option<String>) -> Option<String> {
    match (first, second) {
        (Some(first), Some(second)) => Some(format!("{first}; {second}")),
        (first, second) => first.or(second),
    }
}

/// Whether `now` is what `was` before, or less of it.
pub(crate) fn no_worse(now: &Collision, was: &Collision) -> bool {
    let sides = |c: &Collision| {
        let mut sides =
            [&c.a, &c.b].map(|side| (side.place.clone(), side.item.clone(), side.body.clone()));
        // A zone names its component first, wherever that stands in the list.
        sides.sort();
        sides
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
            (
                Meets::KeepOut {
                    number,
                    volume_mm3: now,
                    ..
                },
                Meets::KeepOut {
                    number: of,
                    volume_mm3: was,
                    ..
                },
                // Another zone of the component is another finding.
            ) => number == of && *now <= was * (1.0 + WORSE_SHARE) + WORSE_MM3,
            (Meets::Close { .. }, Meets::Overlap { .. } | Meets::KeepOut { .. })
            | (Meets::KeepOut { .. }, Meets::Overlap { .. }) => true,
            _ => false,
        }
}

/// The findings in a sentence each, the worst first.
fn spelled_out(findings: &[&Collision]) -> String {
    listed(findings, sentence)
}

/// What `sentence` says of each finding, and how many more there are.
pub(crate) fn listed<T>(findings: &[&T], sentence: impl Fn(&T) -> String) -> String {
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

/// A thing by its name: a part by its place, a bought part with where it is. A
/// component that stands by itself has its part's id, and goes by its place.
pub(crate) fn who(side: &Side) -> String {
    match &side.item {
        Some(item) if *item != side.part => format!("{item} in {}", side.place),
        _ => side.place.clone(),
    }
}

/// What would make room for the component of an overlap, in words (F-407).
fn helps(found: &Collision, remedy: Option<&Remedy>) -> String {
    let who = |side: &Side| side.item.as_ref().map(|_| who(side));
    let Some(who) = who(&found.a).or_else(|| who(&found.b)) else {
        return String::new();
    };
    match remedy {
        None => String::new(),
        Some(Remedy::TooLong { needs_mm, has_mm }) => format!(
            "; {who} is {} mm long and {} mm are free there: {} mm too long",
            round(*needs_mm),
            round(*has_mm),
            round(needs_mm - has_mm)
        ),
        Some(Remedy::Move { by_mm }) => {
            format!(
                "; {who} is free {}",
                crate::spaces::moved(*by_mm, "further along")
            )
        }
    }
}

pub(crate) fn sentence(found: &Collision) -> String {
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
            remedy,
            ..
        } => {
            let [l, w, h] = size_mm.map(round);
            format!(
                "{a} and {b} overlap by {} mm³, {} mm deep, {l} x {w} x {h} mm, {}{}",
                round(*volume_mm3),
                round(*deep_mm),
                at(*at_mm),
                helps(found, remedy.as_ref())
            )
        }
        Meets::KeepOut {
            zone,
            deep_mm,
            at_mm,
            ..
        } => format!(
            "{b} is {} mm deep in {} of {a}, {}",
            round(*deep_mm),
            zone.words().replace(" its ", " the "),
            at(*at_mm)
        ),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// F-404: a component can keep two spaces free for the same thing. What
    /// lies in the second one is new, however much lay in the first before.
    #[test]
    fn each_zone_is_compared_with_itself() {
        let side = |place: &str, item: Option<&str>| Side {
            place: place.into(),
            part: place.into(),
            item: item.map(str::to_string),
            body: None,
            faces: vec![],
        };
        let lies_in = |number: usize, volume_mm3: f64| Collision {
            a: side("motor", Some("motor")),
            b: side("chassis", None),
            how: Meets::KeepOut {
                zone: acw_rules::component::ZoneKind::Cables,
                number,
                volume_mm3,
                size_mm: [5.0; 3],
                deep_mm: 5.0,
                at_mm: [0.0; 3],
                shape: None,
            },
        };
        assert!(no_worse(&lies_in(0, 80.0), &lies_in(0, 100.0)));
        assert!(!no_worse(&lies_in(0, 200.0), &lies_in(0, 100.0)));
        assert!(!no_worse(&lies_in(1, 80.0), &lies_in(0, 100.0)));
    }
}

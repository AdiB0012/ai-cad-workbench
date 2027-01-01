//! What the placed parts meet while the joints move, as the tools ask (F-113;
//! architecture, "Parts that meet on the way"): what `check_collisions@1`
//! tells of [`Gate::on_the_way`] when it is asked to, and whether a plan's
//! `moves_freely` holds (F-204, AD-18).
//!
//! **Only when asked.** A look at every joint may take a minute for a whole
//! car, so an answer without it says that the parts were compared where they
//! stand, and a build is not held against it unless its plan says so. The
//! window looks in the background after every change.

use std::collections::BTreeSet;

use acw_core::ProjectState;
use acw_core::motion::{Asked, HALF, Kind};

use crate::apart::overlaps;
use crate::collisions::{both, left_out, listed, places_of, sentence, who};
use crate::envelope::Warning;
use crate::geometry::{Collision, Gate, OnTheWay, OnTheWays, Passes, Side};
use crate::tools::check_collisions::{
    CollisionSide, LISTED, MovedTo, OnTheWayFinding, OnTheWayMeasure, PlacesNotCompared,
};
use crate::tools::submit_plan::Assertion;
use crate::verify::{Check, Depth, Status, round};

/// Whether a joint of `model` moves anything.
fn moves(model: &ProjectState) -> bool {
    model.joints().any(|(_, joint)| joint.kind != Kind::Fixed)
}

/// What an answer about where the parts stand leaves open. None when nothing
/// moves.
pub(crate) fn in_place_only(model: &ProjectState) -> Option<Warning> {
    let why = "the parts were compared where they stand, and joints move some of them: \
               moving: true looks at what they meet on the way";
    moves(model).then(|| Warning::new("COMPARED_IN_PLACE").saying(why))
}

/// What the parts of `model` meet while the joints move, for
/// `check_collisions@1`: with `places`, only what one of them has to do with.
/// Where no joint moves anything, an empty list does not say that the parts
/// clear each other, and the warning says so.
pub(crate) fn tell(
    gate: &mut Gate,
    model: &ProjectState,
    clearance_mm: Option<f64>,
    places: Option<&BTreeSet<String>>,
) -> (OnTheWayMeasure, Option<Warning>) {
    let found = gate.on_the_way(model, clearance_mm, places, &BTreeSet::new(), true);
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let not_compared = unknown(&found);
    let nothing_moved = found.moving_count == 0 && found.waiting_parts.is_empty();
    let warning = nothing_moved.then(|| {
        Warning::new("NOTHING_MOVED").saying(
            "no joint moves a placed part, so nothing was moved: whether parts collide once \
             they move is not known. set_moving_joint says what moves",
        )
    });
    let measure = OnTheWayMeasure {
        moving_count: count(found.moving_count),
        finding_count: count(found.findings.len()),
        findings: found.findings.iter().take(LISTED).map(finding).collect(),
        nearest: found.nearest.as_ref().map(finding),
        not_compared_count: count(not_compared.len()),
        not_compared: not_compared.into_iter().take(LISTED).collect(),
    };
    (measure, warning)
}

/// What nobody can say anything about, with the reason: also a part that does
/// not rebuild, for which every joint waits.
fn unknown(found: &OnTheWays) -> Vec<PlacesNotCompared> {
    let known = found.not_compared.iter().map(|one| PlacesNotCompared {
        places: one.places.clone(),
        reason: one.message.clone(),
    });
    let waiting: Vec<String> = found.waiting_parts.iter().cloned().collect();
    let waits = (!waiting.is_empty()).then(|| PlacesNotCompared {
        places: waiting,
        reason: "does not rebuild, so no joint was moved".into(),
    });
    known.chain(waits).collect()
}

fn finding(found: &OnTheWay) -> OnTheWayFinding {
    let side = |side: &Side| CollisionSide {
        place: side.place.clone(),
        part: side.part.clone(),
        item: side.item.clone(),
        faces: side.faces.clone(),
    };
    let (at_mm, gap_mm) = match found.how {
        Passes::Hit { at_mm } => (at_mm, None),
        Passes::Close {
            gap_mm,
            from_mm,
            to_mm,
        } => {
            let middle = std::array::from_fn(|i| f64::midpoint(from_mm[i], to_mm[i]));
            (middle, Some(gap_mm))
        }
    };
    OnTheWayFinding {
        a: side(&found.a),
        b: side(&found.b),
        at_mm,
        gap_mm,
        moved: moved(&found.asked),
    }
}

/// What to move, and how far, as the tools and the summary write it.
pub fn moved(asked: &[Asked]) -> Vec<MovedTo> {
    asked.iter().map(moved_to).collect()
}

fn moved_to(asked: &Asked) -> MovedTo {
    match asked {
        Asked::Joint { joint, position } => MovedTo {
            joint: Some(joint.clone()),
            position: Some(position.iter().copied().map(thousandth).collect()),
            ..MovedTo::default()
        },
        Asked::Lift { place, up_mm } => MovedTo {
            place: Some(place.clone()),
            up_mm: Some(thousandth(*up_mm)),
            ..MovedTo::default()
        },
    }
}

fn thousandth(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0 + 0.0
}

/// Whether the assertion `a` holds: no two parts, or none with its part, run
/// into each other or come too near while a joint moves, or two together. Two
/// that overlap where they stand do not go past each other freely either.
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
    if !moves(state) {
        let why = "nothing moves in the project: set_moving_joint says what does";
        return Check::failed(id, None, why);
    }
    if depth == Depth::Quick {
        let why = "what the parts meet while they move is looked at once the build is done";
        return Check::new(id, Status::Pending, None, Some(why.into()));
    }
    // As for no_collisions: a plan may ask for more air than the user, and
    // never for less.
    let clearance_mm = [a.min_mm.filter(|mm| *mm > 0.0), state.clearance_mm()]
        .into_iter()
        .flatten()
        .reduce(f64::max);
    let left_out = left_out(state);
    let at_rest = overlaps(state, gate, places.as_ref());
    let at_rest: Vec<&Collision> = at_rest.iter().collect();
    let found = gate.on_the_way(state, clearance_mm, places.as_ref(), &BTreeSet::new(), true);
    let findings: Vec<&OnTheWay> = found.findings.iter().collect();
    let said = |listed: String| Some(listed).filter(|listed| !listed.is_empty());
    let why = both(
        said(listed(&at_rest, sentence)),
        said(listed(&findings, |one| said_of(one, state))),
    );
    if why.is_some() {
        return Check::new(id, Status::Failed, None, both(why, left_out));
    }
    if let Some(one) = unknown(&found).first() {
        let why = format!(
            "{} could not be moved: {}",
            one.places.join(" and "),
            one.reason
        );
        return Check::new(id, Status::Unchecked, None, both(Some(why), left_out));
    }
    let nearest = found.nearest.as_ref().map(|one| said_of(one, state));
    Check::new(id, Status::Passed, None, both(nearest, left_out))
}

/// What two parts do on the way, in a sentence the model can repeat.
fn said_of(found: &OnTheWay, state: &ProjectState) -> String {
    let (a, b) = (who(&found.a), who(&found.b));
    let at = |at: [f64; 3]| {
        let [x, y, z] = at.map(round);
        format!("at {x}, {y}, {z}")
    };
    let (what, at) = match found.how {
        Passes::Hit { at_mm } => (format!("{a} and {b} run into each other"), at(at_mm)),
        Passes::Close {
            gap_mm, from_mm, ..
        } => (
            format!("{a} and {b} come as near as {} mm", round(gap_mm)),
            at(from_mm),
        ),
    };
    let with: Vec<String> = found.asked.iter().map(|one| position(one, state)).collect();
    format!("{what} {at}, with {}", with.join(" and "))
}

/// Where a joint is, or how far a part is lifted, such as "steer at 8.5 mm".
fn position(asked: &Asked, state: &ProjectState) -> String {
    match asked {
        Asked::Lift { place, up_mm } => {
            let way = if *up_mm < 0.0 { "down" } else { "up" };
            format!("{place} {} mm {way}", round(up_mm.abs()))
        }
        Asked::Joint { joint, position } => {
            let first = round(position.first().copied().unwrap_or(0.0));
            let kind = state.joint(joint).map(|joint| joint.kind);
            match kind {
                Some(Kind::Ball) => format!("{joint} tilted by {first}°"),
                Some(Kind::Slider) => format!("{joint} at {first} mm"),
                // The rod of a shock slides, and no joint of the project's
                // has its name.
                None if joint.contains(HALF) => format!("{joint} at {first} mm"),
                _ => format!("{joint} at {first}°"),
            }
        }
    }
}

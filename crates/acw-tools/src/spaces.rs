//! What stands in a space of the skeleton and does not fit it (F-407;
//! architecture, "Components to build around"): what `check_collisions@1`
//! lists as `no_room`, what the window warns of, and Verify's
//! `assembly.spaces`.
//!
//! A component that stands on a space has to stay in it, at its real size and
//! with the room it keeps free. Its spec alone says that, so it is known before
//! anything is rebuilt. A part to make may stand on a space as well and go
//! round it, as a tray round its battery does, so its size says nothing here.
//!
//! These are findings of the assembly. They hold no commit (AD-17), and what
//! was so before a build stays a note, as for collisions.

use acw_checks::spaces::{Extent, Misfit, extent, misfit};
use acw_core::assembly::Pose;
use acw_core::component::Spec;
use acw_core::skeleton::Room;
use acw_core::{ProjectState, carried};
use acw_rules::component::ZoneKind;
use serde::Serialize;

use crate::collisions::{both, listed};
use crate::geometry::{Gate, Placed};
use crate::verify::{Check, Depth, Status, round};

/// The check of a build that no assertion of the plan asks for.
const OF_BUILD: &str = "assembly.spaces";

/// How much further out (mm) something sticks than before the build is worse.
const WORSE_MM: f64 = 0.001;

/// A component that does not fit the space it stands in.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NoRoom {
    pub place: String,
    pub part: String,
    pub space: String,
    #[serde(flatten)]
    pub misfit: Misfit,
}

/// A component that stands on a space.
struct OnSpace<'s> {
    place: &'s str,
    part: &'s str,
    component: &'s str,
    space: &'s str,
    room: Room,
}

/// Every component that stands on a space, by place. What stands on no space
/// is left out: the place says that itself.
fn on_spaces(state: &ProjectState) -> Vec<OnSpace<'_>> {
    let values = state.params().evaluate();
    state
        .placements()
        .filter_map(|(place, held)| {
            let space = held.on.skeleton()?;
            Some(OnSpace {
                place,
                part: held.part.as_str(),
                component: carried::carried(state, &held.part)?.component,
                space,
                room: state.skeleton_element(space)?.room(space, &values).ok()??,
            })
        })
        .collect()
}

/// The components that do not fit the space they stand on, by place.
pub fn no_room(gate: &mut Gate, state: &ProjectState) -> Vec<NoRoom> {
    let all = on_spaces(state);
    if all.is_empty() {
        return Vec::new();
    }
    let stands: std::collections::BTreeMap<String, Placed> =
        gate.places(state).into_iter().collect();
    all.into_iter()
        .filter_map(|one| {
            let Some(Placed::At(pose)) = stands.get(one.place) else {
                return None;
            };
            let spec = state.component(one.component)?;
            let spec = acw_core::component::pinned(one.component, spec).ok()?;
            let (itself, zones) = of_spec(&spec, pose)?;
            Some(NoRoom {
                place: one.place.to_string(),
                part: one.part.to_string(),
                space: one.space.to_string(),
                misfit: misfit(itself, &zones, one.room)?,
            })
        })
        .collect()
}

/// How far the component `spec` reaches where it stands at `pose`, and the
/// zones it keeps free there.
pub(crate) fn of_spec(spec: &Spec, pose: &Pose) -> Option<(Extent, Vec<(ZoneKind, Extent)>)> {
    let takes = spec.takes();
    let blocks = takes.iter().map(|(_, block)| block);
    let itself = extent(blocks, pose.rotation, pose.move_mm)?;
    let zones = spec.keeps_free().into_iter().filter_map(|free| {
        let reach = extent(&free.blocks, pose.rotation, pose.move_mm)?;
        Some((free.zone, reach))
    });
    Some((itself, zones.collect()))
}

/// Verify's check that every component the build from `before` to `state` left
/// on a space fits in it. None when none stands on one.
pub(crate) fn of_build(
    before: Option<&ProjectState>,
    state: &ProjectState,
    gate: &mut Gate,
    depth: Depth,
) -> Option<Check> {
    let before = before?;
    if depth != Depth::Full || on_spaces(state).is_empty() {
        return None;
    }
    let now = no_room(gate, state);
    if now.is_empty() {
        return Some(Check::new(OF_BUILD, Status::Passed, None, None));
    }
    let was = no_room(gate, before);
    let (old, new): (Vec<&NoRoom>, Vec<&NoRoom>) = now
        .iter()
        .partition(|now| was.iter().any(|was| no_worse(now, was)));
    let note =
        (!old.is_empty()).then(|| format!("as before this build: {}", listed(&old, sentence)));
    if new.is_empty() {
        return Some(Check::new(OF_BUILD, Status::Passed, None, note));
    }
    let why = both(Some(listed(&new, sentence)), note);
    Some(Check::new(OF_BUILD, Status::Failed, None, why))
}

fn no_worse(now: &NoRoom, was: &NoRoom) -> bool {
    let out = |of: &NoRoom| of.misfit.out_mm.into_iter().flatten().collect::<Vec<_>>();
    (&now.place, &now.part, &now.space) == (&was.place, &was.part, &was.space)
        && (!now.misfit.sticks_out || was.misfit.sticks_out)
        && out(now)
            .iter()
            .zip(out(was))
            .all(|(now, was)| *now <= was + WORSE_MM)
}

/// What is wrong, by how much, and what would help, in one sentence.
pub fn sentence(found: &NoRoom) -> String {
    let who = found.place.as_str();
    told(who, &found.space, &found.misfit)
}

pub(crate) fn told(who: &str, space: &str, misfit: &Misfit) -> String {
    const AXES: [&str; 3] = ["X", "Y", "Z"];
    let with = match misfit.zone {
        Some(zone) => format!("{who} with {}", zone.words()),
        None => who.to_string(),
    };
    if misfit.too_long.is_empty() {
        let by = misfit.move_mm.unwrap_or_default();
        return format!(
            "{with} stands out of {space}; {} it is in",
            moved(by, "further along")
        );
    }
    let long: Vec<String> = misfit
        .too_long
        .iter()
        .map(|one| {
            format!(
                "needs {} mm along {} and {space} has {}: {} mm too long",
                round(one.needs_mm),
                AXES[one.axis],
                round(one.has_mm),
                round(one.needs_mm - one.has_mm)
            )
        })
        .collect();
    let turned = if misfit.fits_turned {
        "; turned a quarter turn about Z it fits"
    } else {
        ""
    };
    format!("{with} {}{turned}", long.join(", and "))
}

/// A move in words, such as `9 mm further along -X and 1 mm further along +Z`.
pub(crate) fn moved(by_mm: [f64; 3], word: &str) -> String {
    let ways: Vec<String> = ["X", "Y", "Z"]
        .iter()
        .zip(by_mm)
        .filter(|(_, by)| by.abs() >= 0.0005)
        .map(|(axis, by)| {
            let sign = if by < 0.0 { "-" } else { "+" };
            format!("{} mm {word} {sign}{axis}", round(by.abs()))
        })
        .collect();
    ways.join(" and ")
}

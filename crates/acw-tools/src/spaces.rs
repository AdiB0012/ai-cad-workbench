//! What stands in a space of the skeleton and does not fit it (F-407;
//! architecture, "Components to build around"): what `check_collisions@1`
//! lists as `no_room`, what the window warns of, and Verify's
//! `assembly.spaces`.
//!
//! A part that stands on a space has to stay in it. For a component that
//! stands by itself that is its real size with the room it keeps free, from its
//! spec alone, so it is known before anything is rebuilt. For any other part it
//! is the box of its bodies and bought parts, when the part is turned by right
//! angles: at another angle that box says more than the part takes.
//!
//! These are findings of the assembly. They hold no commit (AD-17), and what
//! was so before a build stays a note, as for collisions.

use acw_checks::spaces::{Extent, Misfit, around, extent, misfit};
use acw_core::ProjectState;
use acw_core::assembly::Pose;
use acw_core::component::Spec;
use acw_core::skeleton::Room;
use acw_rules::component::ZoneKind;
use serde::Serialize;
use serde_json::Value;

use crate::collisions::{both, listed};
use crate::geometry::{Gate, Placed};
use crate::verify::{Check, Depth, Status, round};

/// The check of a build that no assertion of the plan asks for.
const OF_BUILD: &str = "assembly.spaces";

/// How much further out (mm) something sticks than before the build is worse.
const WORSE_MM: f64 = 0.001;

/// A part that does not fit the space it stands in.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NoRoom {
    pub place: String,
    pub part: String,
    pub space: String,
    #[serde(flatten)]
    pub misfit: Misfit,
}

/// Every place on a space whose part does not fit in it, by place. What waits
/// for a rebuild is left out, and a space that is no space either: the place
/// says that itself.
pub fn no_room(gate: &mut Gate, state: &ProjectState) -> Vec<NoRoom> {
    let values = state.params().evaluate();
    let on_spaces: Vec<(&str, &str, &str, Room)> = state
        .placements()
        .filter_map(|(place, held)| {
            let name = held.on.skeleton()?;
            let room = state.skeleton_element(name)?.room(name, &values).ok()??;
            Some((place, held.part.as_str(), name, room))
        })
        .collect();
    if on_spaces.is_empty() {
        return Vec::new();
    }
    let stands: std::collections::BTreeMap<String, Placed> =
        gate.places(state).into_iter().collect();
    on_spaces
        .into_iter()
        .filter_map(|(place, part, space, room)| {
            let Some(Placed::At(pose)) = stands.get(place) else {
                return None;
            };
            let (itself, zones) = reach(gate, state, part, pose)?;
            Some(NoRoom {
                place: place.to_string(),
                part: part.to_string(),
                space: space.to_string(),
                misfit: misfit(itself, &zones, room)?,
            })
        })
        .collect()
}

/// How far `part` reaches in the project where it stands, and the zones it
/// keeps free there. None while that is not known.
fn reach(
    gate: &mut Gate,
    state: &ProjectState,
    part: &str,
    pose: &Pose,
) -> Option<(Extent, Vec<(ZoneKind, Extent)>)> {
    if let Some(carried) = acw_core::carried::carried(state, part) {
        let spec =
            acw_core::component::pinned(carried.component, state.component(carried.component)?);
        return of_spec(&spec.ok()?, pose);
    }
    let right = pose.rotation.iter().flatten().all(|c| {
        let near = |of: f64| (c.abs() - of).abs() < 1e-9;
        near(0.0) || near(1.0)
    });
    if !right {
        return None;
    }
    let boxes = gate.kept_boxes(state, part)?;
    let reached = boxes
        .into_iter()
        .map(|(min, max)| {
            let (min, max) = pose.box_of(min, max);
            std::array::from_fn(|i| [min[i], max[i]])
        })
        .reduce(around)?;
    Some((reached, Vec::new()))
}

/// The same of the component `spec` that stands at `pose`.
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

/// Verify's check that everything the build from `before` to `state` left on a
/// space fits in it. None when nothing stands on one.
pub(crate) fn of_build(
    before: Option<&ProjectState>,
    state: &ProjectState,
    gate: &mut Gate,
    depth: Depth,
) -> Option<Check> {
    let before = before?;
    let on_a_space = |state: &ProjectState| {
        let values = state.params().evaluate();
        state.placements().any(|(_, held)| {
            let name = held.on.skeleton();
            name.and_then(|name| state.skeleton_element(name)?.room(name, &values).ok()?)
                .is_some()
        })
    };
    if depth != Depth::Full || !on_a_space(state) {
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

/// Whether the rebuild `result` says where the part's things are: the boxes of
/// its bodies and bought parts, in its own space.
pub(crate) fn boxes_in(result: &Value) -> Vec<([f64; 3], [f64; 3])> {
    ["bodies", "standard_parts"]
        .into_iter()
        .filter_map(|group| result.get(group)?.as_object())
        .flat_map(|group| group.values())
        .filter(|one| !crate::geometry::is_imported(one))
        .filter_map(|one| {
            let bbox = one.get("bbox_mm")?;
            Some((
                crate::geometry::point(bbox.get("min")?)?,
                crate::geometry::point(bbox.get("max")?)?,
            ))
        })
        .collect()
}

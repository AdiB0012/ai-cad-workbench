//! A bought component in a part's feature graph (F-407; Appendix B, 4.3
//! and 5.3): the faces it has, and the points of its mounting interface that
//! a part's holes are drilled at.
//!
//! The numbers come from the component's spec ([`Spec`]), which the project
//! pins in `components.lock` (F-402), never from a model (AD-04). A refusal
//! names a component by its id: a project from another computer may pin any
//! text as its maker's name (NF-12).

pub use acw_rules::component::Component as Spec;
use acw_rules::component::solid::{Linked, Solid, Standing};
use acw_rules::component::{Feature, MountingHole};

use crate::graph::HoleKind;
use crate::params::Evaluation;
use crate::units::Dimension;

/// The spec that `components.lock` holds as `spec` under `id` (F-402), or that
/// it cannot be read. The file may come with a project from another computer,
/// and what is wrong with it is told in its own words, so the message leaves
/// that out: it goes to the model without a mark (NF-12).
pub fn pinned(id: &str, spec: &serde_json::Value) -> Result<Spec, String> {
    Spec::pinned(id, spec).map_err(|_| UNREADABLE.to_string())
}

/// `spec` with its two ends as far apart as `length` says, an expression over
/// the project's parameters: a shock stands in each place as far pushed
/// together as the place needs. As far as they go without one.
pub fn at_length(spec: Spec, length: Option<&str>, values: &Evaluation) -> Result<Spec, String> {
    let Some(source) = length else {
        return Ok(spec);
    };
    let length = values
        .resolve(source, Dimension::LENGTH)
        .map_err(|err| format!("length {source:?}: {err}"))?;
    spec.at_length(length)
}

/// What a refusal says of a spec in `components.lock` that cannot be read.
pub const UNREADABLE: &str = "the sizes components.lock holds of this component cannot be read; \
                              name the component again to take the library's";

/// The mounting holes, as a hole's `at.item` names them.
pub const HOLES: &str = "mount.holes";

/// The shaft's axis, as a hole's `at.item` names it. A component that turns
/// has one, whether its shaft sticks out of it, as a motor's, or goes into
/// it, as a wheel's.
pub const SHAFT: &str = "shaft";

/// The middle of the component, as a hole's `at.item` names it: where the
/// shaft of a round one is that nobody has measured, or whatever else goes
/// through there.
pub const MIDDLE: &str = "middle";

/// The sides of a square body, as on a map: X runs east and Y north.
const SIDES: [&str; 4] = ["east", "north", "west", "south"];

/// The faces a component has, each as what follows its feature's id in the
/// name, in the order of the spec:
///
/// - `.seat` is the face it is mounted by, `.bottom` the end of a body that
///   reaches below it, and `.top` the far end;
/// - `.outer` is a round body's side, and `.side[east]` to
///   `.side[south]` a square one's;
/// - the ears have `.side[flange.east]` and so on and `.face[flange]`, the
///   boss `.side[boss]` and `.face[boss]`, the shaft `.side[shaft]`,
///   `.side[shaft.flat]` and `.face[shaft]`, and a second shaft out of the
///   far end the same with `shaft_far`;
/// - a wheel has `.bore`, `.side[rim]` round the room inside its rim, whose
///   end is the `.seat`, and `.side[hex]` and `.face[hex]`;
/// - a mounting hole has `[m1].wall`, and `[m1].floor` when it ends in the
///   component;
/// - a component with two ends says itself what the faces of its bars are,
///   such as `.side[housing]`, `.side[spring]` and `.side[rod]` of a shock,
///   whose eyes have `.side[m1]`, `.face[m1]` on the mounting face and
///   `.face[m1_far]`, or `.side[m1_end]` where nobody knows the eye.
pub fn faces(solid: &Solid) -> Vec<String> {
    match solid {
        Solid::Standing(standing) => standing_faces(standing),
        Solid::Linked(Linked { pieces, .. }) => pieces
            .iter()
            .flat_map(|piece| piece.bars.iter().chain(&piece.bores))
            .flat_map(|bar| [&bar.side, &bar.low, &bar.high])
            .flatten()
            .cloned()
            .collect(),
    }
}

fn standing_faces(solid: &Standing) -> Vec<String> {
    let mut made: Vec<String> = Vec::new();
    let sinks = solid.body.from_mm < 0.0;
    if !sinks || solid.flange.is_some() || solid.rim_d_mm.is_some() {
        made.push(".seat".into());
    }
    if sinks {
        made.push(".bottom".into());
    }
    made.push(".top".into());
    if solid.body.d_mm.is_some() {
        made.push(".outer".into());
    } else {
        made.extend(SIDES.map(|side| format!(".side[{side}]")));
    }
    if solid.flange.is_some() {
        made.extend(SIDES.map(|side| format!(".side[flange.{side}]")));
        made.push(".face[flange]".into());
    }
    if solid.boss.is_some() {
        made.extend([".side[boss]".into(), ".face[boss]".into()]);
    }
    for (name, shaft) in [("shaft", &solid.shaft), ("shaft_far", &solid.shaft_far)] {
        let Some(shaft) = shaft else { continue };
        made.push(format!(".side[{name}]"));
        if shaft.flat.is_some() {
            made.push(format!(".side[{name}.flat]"));
        }
        made.push(format!(".face[{name}]"));
    }
    if solid.rim_d_mm.is_some() {
        made.push(".side[rim]".into());
    }
    if solid.hex.is_some() {
        made.extend([".side[hex]".into(), ".face[hex]".into()]);
    }
    if solid.bore_d_mm.is_some() {
        made.push(".bore".into());
    }
    for hole in &solid.holes {
        made.push(format!("[{}].wall", hole.id));
        if hole.floor {
            made.push(format!("[{}].floor", hole.id));
        }
    }
    made
}

/// The points in the component's own frame that its `item` stands for, for a
/// part's hole of `kind` and `size`, each with the id its hole goes by. The
/// hole at the middle goes by the shaft's id, so its walls keep their names
/// once the shaft is known.
pub fn points(
    spec: &Spec,
    item: &str,
    kind: HoleKind,
    size: Option<&str>,
) -> Result<Vec<(String, [f64; 2])>, String> {
    let at = |hole: &MountingHole| (hole.id.clone(), [hole.x_mm, hole.y_mm]);
    match item {
        HOLES => Ok(holes_for(spec, kind, size)?.iter().map(at).collect()),
        SHAFT => Ok(vec![(SHAFT.into(), [shaft_for(spec)?, 0.0])]),
        MIDDLE => Ok(vec![(SHAFT.into(), [0.0, 0.0])]),
        one if is_hole_id(one) => Ok(vec![at(&hole_for(spec, one, kind, size)?)]),
        other => Err(format!(
            "{other:?} is not something a component is mounted by; it is {HOLES:?}, {SHAFT:?}, \
             {MIDDLE:?} or one mounting hole, such as \"m1\""
        )),
    }
}

/// The mounting holes that a part's holes of `kind` and `size` are made for:
/// every one for a plain hole, and those of the size's thread for a hole by
/// kind. The error says what fits the component instead.
pub fn holes_for(
    spec: &Spec,
    kind: HoleKind,
    size: Option<&str>,
) -> Result<Vec<MountingHole>, String> {
    let title = &spec.id;
    let holes = spec.mounting_holes();
    if holes.is_empty() {
        let hidden = [Feature::Mount, Feature::Eyes];
        return Err(if hidden.iter().any(|holes| spec.unknown.contains(holes)) {
            format!(
                "nobody knows where the mounting holes of {title} are; measure them on the real \
                 one and add them in the component library"
            )
        } else {
            format!("{title} has no mounting holes")
        });
    }
    if kind == HoleKind::Plain {
        return Ok(holes);
    }
    // A heat insert is `M3x5.7`: its thread, then its length.
    let asked = size.unwrap_or_default().split('x').next().unwrap_or("");
    let fitting: Vec<MountingHole> = holes
        .iter()
        .filter(|h| h.thread == asked)
        .cloned()
        .collect();
    if fitting.is_empty() {
        return Err(format!(
            "{title} has no mounting hole for {asked}; its holes take {}",
            threads(&holes).join(" and ")
        ));
    }
    if kind != HoleKind::Clearance && fitting.iter().any(|h| h.depth_mm.is_some()) {
        return Err(format!(
            "the {asked} holes of {title} are threaded: the screw goes through this part into \
             them, so make clearance holes"
        ));
    }
    Ok(fitting)
}

/// The screws that `holes` take, each once.
pub fn threads(holes: &[MountingHole]) -> Vec<&str> {
    let mut threads: Vec<&str> = Vec::new();
    for hole in holes {
        if !threads.contains(&hole.thread.as_str()) {
            threads.push(&hole.thread);
        }
    }
    threads
}

/// Whether a hole's `at.item` names one mounting hole: `m1`, `m2` and so on.
pub fn is_hole_id(item: &str) -> bool {
    item.strip_prefix('m')
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// The one mounting hole `id` of `spec`, when a part's holes of `kind` and
/// `size` fit it: a shock hangs on two parts, one at each eye.
pub fn hole_for(
    spec: &Spec,
    id: &str,
    kind: HoleKind,
    size: Option<&str>,
) -> Result<MountingHole, String> {
    let holes = holes_for(spec, kind, size)?;
    let ids: Vec<&str> = holes.iter().map(|hole| hole.id.as_str()).collect();
    let named = ids.join(", ");
    (holes.iter().find(|hole| hole.id == id).cloned()).ok_or_else(|| {
        format!(
            "{} has no such mounting hole {id:?}; it has {named}",
            spec.id
        )
    })
}

/// How far from the middle of the component, along its length, the axis of
/// its shaft lies. A wheel or a gear has a hole for a shaft instead, in its
/// middle, and a boss stands round the shaft.
pub fn shaft_for(spec: &Spec) -> Result<f64, String> {
    if let Some(shaft) = &spec.shaft {
        return Ok(shaft.offset_mm.unwrap_or(0.0));
    }
    // What turns about the middle of its mounting face.
    let on_axis = spec.boss.is_some()
        || spec.bore.is_some()
        || spec.hex.is_some()
        || spec.bearings.is_some()
        || (spec.span.is_some() && !spec.lies());
    if on_axis {
        return Ok(0.0);
    }
    Err(if spec.unknown.contains(&Feature::Shaft) {
        format!(
            "nobody knows the shaft of {}; measure it on the real one and add it in the \
             component library",
            spec.id
        )
    } else {
        format!("{} has no shaft", spec.id)
    })
}

/// How wide the shaft is that a hole on its axis lets through, where it is
/// known: a motor's, or the bar of a drive shaft.
pub fn shaft_wide(spec: &Spec) -> Option<f64> {
    if let Some(shaft) = &spec.shaft {
        return Some(shaft.diameter_mm);
    }
    let bar = spec.rod.as_ref().filter(|_| !spec.lies())?;
    Some(bar.diameter_mm)
}

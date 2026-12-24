//! A bought component in a part's feature graph (F-407; Appendix B, 4.3
//! and 5.3): the faces it has, and the points of its mounting interface that
//! a part's holes are drilled at.
//!
//! The numbers come from the component's spec ([`Spec`]), which the project
//! pins in `components.lock` (F-402), never from a model (AD-04). A refusal
//! names a component by its id: a project from another computer may pin any
//! text as its maker's name (NF-12).

pub use acw_rules::component::Component as Spec;
use acw_rules::component::solid::Solid;
use acw_rules::component::{Feature, MountingHole};

use crate::graph::HoleKind;

/// The spec that `components.lock` holds as `spec` under `id` (F-402), or that
/// it cannot be read. The file may come with a project from another computer,
/// and what is wrong with it is told in its own words, so the message leaves
/// that out: it goes to the model without a mark (NF-12).
pub fn pinned(id: &str, spec: &serde_json::Value) -> Result<Spec, String> {
    Spec::pinned(id, spec).map_err(|_| UNREADABLE.to_string())
}

/// What a refusal says of a spec in `components.lock` that cannot be read.
pub const UNREADABLE: &str = "the sizes components.lock holds of this component cannot be read; \
                              name the component again to take the library's";

/// The mounting holes, as a hole's `at.item` names them.
pub const HOLES: &str = "mount.holes";

/// The shaft's axis, as a hole's `at.item` names it.
pub const SHAFT: &str = "shaft";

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
///   `.side[shaft.flat]` and `.face[shaft]`, and a wheel's hole `.bore`;
/// - a mounting hole has `[m1].wall`, and `[m1].floor` when it ends in the
///   component.
pub fn faces(solid: &Solid) -> Vec<String> {
    let mut made: Vec<String> = Vec::new();
    let sinks = solid.body.from_mm < 0.0;
    if !sinks || solid.flange.is_some() {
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
    if let Some(shaft) = &solid.shaft {
        made.push(".side[shaft]".into());
        if shaft.flat.is_some() {
            made.push(".side[shaft.flat]".into());
        }
        made.push(".face[shaft]".into());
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
        return Err(if spec.unknown.contains(&Feature::Mount) {
            format!(
                "nobody knows where the mounting holes of {title} are; measure them on the real \
                 one and add them in Settings, Component library"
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

/// How far from the middle of the component, along its length, the axis of
/// its shaft lies. A wheel or a gear has a hole for a shaft instead, in its
/// middle, and a boss stands round the shaft.
pub fn shaft_for(spec: &Spec) -> Result<f64, String> {
    if let Some(shaft) = &spec.shaft {
        return Ok(shaft.offset_mm.unwrap_or(0.0));
    }
    if spec.boss.is_some() || spec.bore.is_some() {
        return Ok(0.0);
    }
    Err(if spec.unknown.contains(&Feature::Shaft) {
        format!(
            "nobody knows the shaft of {}; measure it on the real one and add it in Settings, \
             Component library",
            spec.id
        )
    } else {
        format!("{} has no shaft", spec.id)
    })
}

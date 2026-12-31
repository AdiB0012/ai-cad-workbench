//! A bought component that stands in the project by itself (F-404, F-407;
//! architecture, "Components to build around"): the motor, the servo and the
//! battery have their places on the skeleton before anything is built around
//! them.
//!
//! Such a component is a part that holds nothing but one `component` feature,
//! as it comes: on the XY plane, in the middle. So its place, its look in the
//! window, its price on the shopping list and one undo for all of it are those
//! of any part. It has no body, so nobody prints it.
//!
//! **Another part takes its mounting holes** ([`crate::graph::PlacedRef`]):
//! where the component lies in that part follows from where both stand
//! ([`seat_in`]), as for an interface. The holes go along when either moves,
//! and nobody copies a hole pattern (AD-04).
//!
//! **A part to make can bring its component along** ([`brought`]), as a
//! housing does its differential. It then stands where it lies in the part
//! that holds it, and has no place of its own.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::assembly::{Pose, about, standing, unbuilt};
use crate::component;
use crate::graph::{self, CrossPartRef, Feature, HoleAt, PartGraph, PlaneRef, SCHEMA_VERSION};
use crate::mirrored;
use crate::params::Evaluation;
use crate::pieces;
use crate::sketch_frame::{Drawn, SketchFrame};
use crate::state::ProjectState;
use crate::units::Dimension;

/// A part that is a component and nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Carried<'s> {
    pub part: &'s str,
    /// The feature that holds it.
    pub feature: &'s str,
    /// The component's id in `components.lock`.
    pub component: &'s str,
    /// How far apart its two ends are, as its feature says.
    pub length: Option<&'s str>,
}

/// The component that the part `part` of `state` is, if it is one: its only
/// feature places a component as it comes, or a shock pushed together.
pub fn carried<'s>(state: &'s ProjectState, part: &'s str) -> Option<Carried<'s>> {
    of_graph(part, state.part(part)?)
}

/// As [`carried`], for the feature graph of the part `part`.
pub fn of_graph<'s>(part: &'s str, graph: &'s Value) -> Option<Carried<'s>> {
    let features = graph.get("features")?.as_array()?;
    let [feature] = features.as_slice() else {
        return None;
    };
    let moved = ["at", "turn", "offset", "reverse", "suppressed"];
    let as_it_comes = feature["type"] == "component"
        && feature["on"] == json!({ "plane": "XY" })
        && moved
            .iter()
            .all(|field| matches!(&feature[*field], Value::Null | Value::Bool(false)));
    as_it_comes.then_some(Carried {
        part,
        feature: feature["id"].as_str()?,
        component: feature["component"].as_str()?,
        length: feature["length"].as_str(),
    })
}

/// Every part of `state` that is a component, by its id.
pub fn all(state: &ProjectState) -> impl Iterator<Item = Carried<'_>> {
    state.part_ids().filter_map(|part| carried(state, part))
}

/// The feature graph of a part `part` that is the component `id`. The record
/// `intent` says why it is there (F-207).
pub fn graph(part: &str, id: &str, intent: &str) -> Value {
    json!({
        "schema_version": SCHEMA_VERSION,
        "part": part,
        "bodies": [],
        "features": [{
            "id": part, "type": "component", "intent": intent, "component": id,
            "on": { "plane": "XY" },
        }],
    })
}

/// The component that stands at `place`.
pub fn at<'s>(state: &'s ProjectState, place: &str) -> Result<Carried<'s>, String> {
    let held = state
        .placement(place)
        .ok_or_else(|| format!("no component stands at a place {place:?}"))?;
    carried(state, &held.part).ok_or_else(|| {
        format!(
            "{} at {place:?} is no component that stands by itself, so it has no mounting holes",
            held.part
        )
    })
}

/// The spec of the component at `place`, as `components.lock` pins it.
pub fn spec_at(state: &ProjectState, place: &str) -> Result<component::Spec, String> {
    spec_of(state, at(state, place)?.component)
}

/// The spec of the component `id`, as `components.lock` pins it.
pub fn spec_of(state: &ProjectState, id: &str) -> Result<component::Spec, String> {
    let spec = state
        .component(id)
        .ok_or_else(|| format!("components.lock has no component {id:?}"))?;
    component::pinned(id, spec)
}

/// As [`spec_at`], with its two ends as far apart as they are there.
pub fn set_at(
    state: &ProjectState,
    values: &Evaluation,
    place: &str,
) -> Result<component::Spec, String> {
    let length = at(state, place)?.length;
    component::at_length(spec_at(state, place)?, length, values)
}

/// Where the component at `place` stands in the project, without any rebuild.
pub fn stands(state: &ProjectState, values: &Evaluation, place: &str) -> Result<Pose, String> {
    let (base, pose) = unbuilt(state, values, place, "the component")?;
    Ok(base.then(&pose))
}

/// Where the component at `place` lies in the part `part`: a point of the
/// component's own space, in the part's. The message says what stands in the
/// way, as for an interface.
pub fn seat_in(
    state: &ProjectState,
    values: &Evaluation,
    place: &str,
    part: &str,
) -> Result<Pose, String> {
    at(state, place)?;
    let component = stands(state, values, place)?;
    let places: Vec<&str> = state
        .placements()
        .filter(|(_, held)| held.part == part)
        .map(|(id, _)| id)
        .collect();
    match places.as_slice() {
        [] => Err(format!(
            "{part} stands nowhere yet, so the app cannot tell where the component at {place:?} \
             lies in it; put the part in its place with place_part"
        )),
        [id] => {
            let what = format!("the component at {place:?}");
            let (base, pose) = unbuilt(state, values, id, &what)?;
            Ok(component.seen_from(&base.then(&pose)).tidy())
        }
        all => Err(format!(
            "{part} stands in {} places, and the component at {place:?} would lie elsewhere in \
             it at each",
            all.len()
        )),
    }
}

/// A component that lies in a part to make, where that part stands.
#[derive(Debug, Clone, PartialEq)]
pub struct Brought<'s> {
    /// The part it lies in, and the place of it.
    pub part: &'s str,
    pub place: &'s str,
    /// The feature that holds it.
    pub feature: String,
    /// The component's id in `components.lock`.
    pub component: String,
    /// How far apart its two ends are, as its feature says.
    pub length: Option<String>,
    /// Where it stands in the project. `None` where only the rebuild of the
    /// part tells: when the component lies on a face, or a face holds the
    /// part, that is no flat end of an extrusion.
    pub pose: Option<Pose>,
}

/// A component that lies in a part to make, whether that stands anywhere or
/// not.
#[derive(Debug, Clone, PartialEq)]
pub struct Held {
    pub feature: String,
    pub component: String,
    pub length: Option<String>,
    /// Where it lies in the part's own space, if that shows without a build.
    pub lies: Option<Pose>,
}

/// The components that lie in the part `part`. In a part that was mirrored,
/// what came before that is left out, and so is a part that is a component and
/// nothing else.
pub fn held_in(state: &ProjectState, values: &Evaluation, part: &str) -> Vec<Held> {
    if carried(state, part).is_some() {
        return Vec::new();
    }
    let own = pieces::own(state, part);
    let image = own.iter().rposition(|f| f["type"] == mirrored::IMAGE);
    let own = &own[image.map_or(0, |at| at + 1)..];
    let mut held = own
        .iter()
        .filter(|f| f["type"] == "component")
        .filter_map(|f| match serde_json::from_value(f.clone()) {
            Ok(Feature::Component(it)) if !it.suppressed => Some(it),
            _ => None,
        })
        .peekable();
    if held.peek().is_none() {
        return Vec::new();
    }
    let drawn = state.part(part).map(|graph| Drawn::new(graph, values));
    held.map(|it| Held {
        lies: drawn.and_then(|drawn| lies(&it, &drawn.until(&it.id), values)),
        feature: it.id,
        component: it.component,
        length: it.length,
    })
    .collect()
}

/// The components that the placed parts of `state` bring along ([`held_in`]),
/// one for each place such a part has.
pub fn brought<'s>(state: &'s ProjectState, values: &Evaluation) -> Vec<Brought<'s>> {
    let mut found = Vec::new();
    for (place, held) in state.placements() {
        let part = held.part.as_str();
        let held_here = held_in(state, values, part);
        if held_here.is_empty() {
            continue;
        }
        let stands = standing(state, values, place);
        found.extend(held_here.into_iter().map(|it| Brought {
            part,
            place,
            pose: stands.zip(it.lies).map(|(stands, lies)| stands.then(&lies)),
            feature: it.feature,
            component: it.component,
            length: it.length,
        }));
    }
    found
}

/// Where the component of the feature `it` lies in its part, as the worker
/// puts it there (Appendix B, 4.2). It comes after the features `drawn`.
fn lies(it: &graph::Component, drawn: &Drawn, values: &Evaluation) -> Option<Pose> {
    let number = |source: &Option<String>, dimension| match source {
        Some(source) => values.resolve(source, dimension).ok(),
        None => Some(0.0),
    };
    let plane = match &it.on {
        PlaneRef::Base(on) => {
            SketchFrame::base(on.plane, number(&on.offset, Dimension::LENGTH)?).pose()
        }
        PlaneRef::Face(on) => drawn.face(&on.face)?.pose(),
    };
    let [x, y] = match &it.at {
        Some([x, y]) => [
            values.resolve(x, Dimension::LENGTH).ok()?,
            values.resolve(y, Dimension::LENGTH).ok()?,
        ],
        None => [0.0; 2],
    };
    let turned = Pose {
        rotation: about(2, number(&it.turn, Dimension::ANGLE)?),
        move_mm: [x, y, number(&it.offset, Dimension::LENGTH)?],
    };
    // Turned over, its first axis stays.
    let over = Pose {
        rotation: about(0, if it.reverse { 180.0 } else { 0.0 }),
        move_mm: [0.0; 3],
    };
    Some(plane.then(&turned).then(&over))
}

/// The places of the components that the features of `graph` have holes for,
/// each once.
pub fn named_in(graph: &PartGraph) -> BTreeSet<&str> {
    let holes = graph.features.iter().filter_map(|feature| match feature {
        Feature::Hole(hole) => Some(&hole.at),
        _ => None,
    });
    holes
        .filter_map(|at| match at {
            HoleAt::CrossPart(CrossPartRef::Placed(on)) => Some(on.placed.as_str()),
            _ => None,
        })
        .collect()
}

/// The features that have holes for the component at `place`, as their part's
/// id and their own, suppressed ones too. A mirrored part has those of its
/// original, and none for this component itself; a piece has the whole part's.
pub fn drilled_for(state: &ProjectState, place: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for part in state.part_ids() {
        for feature in pieces::own(state, part) {
            if feature["at"]["placed"] == place
                && let Some(id) = feature["id"].as_str()
            {
                found.push((part.to_string(), id.to_string()));
            }
        }
    }
    found
}

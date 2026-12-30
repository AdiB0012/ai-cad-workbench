//! What a stage of a run rests on (F-215): a later stage cannot stay when
//! the earlier one it builds on goes.
//!
//! A stage rests on an earlier one when both change the same thing, or when
//! something it made or changed uses a thing the earlier one made or changed:
//! a parameter in an expression, an interface or a component's place a part
//! has holes for, a component, a file, a plane a part stands on, the part or
//! the place it is the mirror image of, the part it is a piece of. What is used in between counts too, so
//! a size that follows from a changed one is a tie.
//!
//! The ties decide which ticks go together. They are no proof that what stays
//! builds: [`CommandPath::accept_stages`](crate::CommandPath::accept_stages)
//! builds it before it is kept.

use std::collections::BTreeSet;

use acw_core::assembly::On;
use acw_core::graph::PartGraph;
use acw_core::motion::At;
use acw_core::pieces::{self, Split};
use acw_core::{ChangeSet, ProjectState, carried, expr, interface, mirrored};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::core_executor::rewrite_quantities;

/// What kind of thing a [`Thing`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Part,
    Parameter,
    Element,
    Interface,
    Place,
    Joint,
    Cable,
    Component,
    Target,
    File,
    Blueprint,
    Print,
    /// Why something is as it is. It goes along with the thing it is about.
    Intent,
    /// A setting of the project as a whole, by its field in the change set.
    Project,
}

/// Something of the project that a change can make, change or take away.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Thing {
    pub kind: Kind,
    pub name: String,
}

impl Thing {
    fn new(kind: Kind, name: &str) -> Self {
        Self {
            kind,
            name: name.into(),
        }
    }
}

/// Everything `change` makes, changes or takes away. It names every field of
/// a change set, so that a new one cannot be forgotten.
fn touched(change: &ChangeSet) -> BTreeSet<Thing> {
    let ChangeSet {
        parameters,
        parts,
        intents,
        targets,
        default_target,
        components,
        prints,
        skeleton,
        interfaces,
        placements,
        joints,
        cables,
        clearance_mm,
        plan,
        scale,
        export_resolution,
        references,
        blueprints,
        decisions,
        prices,
        plates,
        variants,
        layout,
    } = change;
    let mut all = BTreeSet::new();
    let mut add = |kind, names: &mut dyn Iterator<Item = &String>| {
        all.extend(names.map(|name| Thing::new(kind, name)));
    };
    add(Kind::Parameter, &mut parameters.keys());
    add(Kind::Part, &mut parts.keys());
    add(Kind::Intent, &mut intents.keys());
    add(Kind::Target, &mut targets.keys());
    add(Kind::Component, &mut components.keys());
    add(Kind::Element, &mut skeleton.keys());
    add(Kind::Interface, &mut interfaces.keys());
    add(Kind::Place, &mut placements.keys());
    add(Kind::Joint, &mut joints.keys());
    add(Kind::Cable, &mut cables.keys());
    add(Kind::File, &mut references.keys());
    add(Kind::Blueprint, &mut blueprints.keys());
    all.extend(
        prints
            .keys()
            .map(|id| Thing::new(Kind::Print, &id.to_string())),
    );
    let whole = [
        (DEFAULT_TARGET, default_target.is_some()),
        ("clearance", clearance_mm.is_some()),
        ("plan", plan.is_some()),
        (SCALE, scale.is_some()),
        ("export_resolution", export_resolution.is_some()),
        ("decisions", decisions.is_some()),
        ("prices", prices.is_some()),
        ("plates", plates.is_some()),
        ("variants", variants.is_some()),
        ("layout", layout.is_some()),
    ];
    let set = whole.into_iter().filter(|(_, set)| *set);
    all.extend(set.map(|(name, _)| Thing::new(Kind::Project, name)));
    all
}

const DEFAULT_TARGET: &str = "default_target";
const SCALE: &str = "scale";

/// What `thing` uses itself, as `state` holds it.
fn uses(thing: &Thing, state: &ProjectState) -> Vec<Thing> {
    let name = thing.name.as_str();
    let mut used = Vec::new();
    match thing.kind {
        Kind::Part => part_uses(name, state, &mut used),
        Kind::Parameter => {
            let names = state.params().uses(name);
            used.extend(names.iter().map(|name| Thing::new(Kind::Parameter, name)));
        }
        Kind::Element => {
            if let Some(element) = state.skeleton_element(name) {
                parameters(element.quantities(), &mut used);
            }
        }
        Kind::Interface => {
            if let Some(interface) = state.interface(name) {
                used.push(Thing::new(Kind::Element, &interface.on.skeleton));
                parameters(interface.quantities(), &mut used);
            }
        }
        Kind::Place => {
            if let Some(place) = state.placement(name) {
                used.push(Thing::new(Kind::Part, &place.part));
                match &place.on {
                    On::Skeleton(on) => used.push(Thing::new(Kind::Element, &on.skeleton)),
                    On::Interface(on) => used.push(Thing::new(Kind::Interface, &on.interface)),
                    On::Mirrored(on) => {
                        used.push(Thing::new(Kind::Place, &on.mirrored));
                        used.push(Thing::new(Kind::Element, &on.across));
                    }
                }
                parameters(place.quantities(), &mut used);
            }
        }
        Kind::Joint => {
            if let Some(joint) = state.joint(name) {
                let places = std::iter::once(&joint.moves).chain(&joint.on);
                used.extend(places.map(|place| Thing::new(Kind::Place, place)));
                used.extend([&joint.at, &joint.on_at].into_iter().flatten().filter_map(
                    |at| match at {
                        At::Skeleton(on) => Some(Thing::new(Kind::Element, &on.skeleton)),
                        At::Interface(on) => Some(Thing::new(Kind::Interface, &on.interface)),
                        At::Axis(_) | At::Face(_) => None,
                    },
                ));
                parameters(joint.quantities(), &mut used);
            }
        }
        Kind::Cable => {
            if let Some(cable) = state.cable(name) {
                let ends = [&cable.from, &cable.to];
                used.extend(ends.map(|end| Thing::new(Kind::Place, &end.place)));
            }
        }
        Kind::Blueprint => {
            if let Some(blueprint) = state.blueprint(name) {
                used.push(Thing::new(Kind::File, &blueprint.file));
            }
        }
        Kind::Print => {
            if let Some(print) = name.parse().ok().and_then(|id| state.print(id)) {
                used.push(Thing::new(Kind::Part, &print.part));
            }
        }
        Kind::Project if name == DEFAULT_TARGET => {
            let target = state.default_target();
            used.extend(target.map(|target| Thing::new(Kind::Target, target)));
        }
        Kind::Component | Kind::Target | Kind::File | Kind::Intent | Kind::Project => {}
    }
    used
}

/// What a part takes from the project beside its own graph.
fn part_uses(part: &str, state: &ProjectState, used: &mut Vec<Thing>) {
    let Some(graph) = state.part(part) else {
        return;
    };
    used.push(match state.own_target(part) {
        Some(target) => Thing::new(Kind::Target, target),
        None => Thing::new(Kind::Project, DEFAULT_TARGET),
    });
    if let Some(original) = mirrored::original_in(graph) {
        used.push(Thing::new(Kind::Part, original));
    }
    if let Some(whole) = pieces::whole_in(graph) {
        used.push(Thing::new(Kind::Part, whole));
    }
    let cuts = Split::read(graph).unwrap_or_default().cuts;
    parameters(cuts.iter().map(|cut| ((), cut.at.as_str())), used);
    let features = graph.get("features").and_then(Value::as_array);
    for feature in features.into_iter().flatten() {
        let mut texts = Vec::new();
        rewrite_quantities(&mut feature.clone(), &mut |text| {
            texts.push(text.to_owned());
            None
        });
        parameters(texts.iter().map(|text| ((), text.as_str())), used);
        if let Some(component) = feature["component"].as_str() {
            used.push(Thing::new(Kind::Component, component));
        }
        let files = [&feature["file"], &feature["drawn_over"]];
        for file in files.into_iter().filter_map(Value::as_str) {
            used.push(Thing::new(Kind::File, file));
            // A file of a thing at its real size follows the scale (F-103).
            used.push(Thing::new(Kind::Project, SCALE));
        }
    }
    if let Ok(graph) = PartGraph::deserialize(graph) {
        let interfaces = interface::named_in(&graph).into_iter();
        used.extend(interfaces.map(|name| Thing::new(Kind::Interface, name)));
        let places = carried::named_in(&graph).into_iter();
        used.extend(places.map(|name| Thing::new(Kind::Place, name)));
    }
}

/// The parameters of `quantities`, each an expression beside its field.
fn parameters<'q, F>(quantities: impl IntoIterator<Item = (F, &'q str)>, used: &mut Vec<Thing>) {
    for (_, text) in quantities {
        let names = expr::parse(text).map(|e| e.names()).unwrap_or_default();
        used.extend(names.iter().map(|name| Thing::new(Kind::Parameter, name)));
    }
}

/// What a change touches, and all that this uses in the model it led to,
/// directly or not.
pub struct Reach {
    touched: BTreeSet<Thing>,
    used: BTreeSet<Thing>,
}

impl Reach {
    /// `after` is the model with `change` in it.
    pub fn of(change: &ChangeSet, after: &ProjectState) -> Self {
        let touched = touched(change);
        let mut used = touched.clone();
        let mut open: Vec<Thing> = touched.iter().cloned().collect();
        while let Some(thing) = open.pop() {
            for next in uses(&thing, after) {
                if used.insert(next.clone()) {
                    open.push(next);
                }
            }
        }
        Self { touched, used }
    }

    /// What it takes from the change `earlier`, the parts first; nothing when
    /// it can stand without it.
    pub fn takes_from(&self, earlier: &Self) -> Vec<Thing> {
        self.used.intersection(&earlier.touched).cloned().collect()
    }
}

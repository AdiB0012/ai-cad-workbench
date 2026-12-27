//! Bought components in a project (F-400, F-404, F-407; Appendix A, 2.31):
//! `find_components@1` lists the library's, and `add_component@1` puts one
//! into a part.
//!
//! - **Nobody but the spec gives a size** (AD-04). The model names a
//!   component; its spec holds the numbers. A size nobody has measured, or
//!   nobody knows, comes with a `COMPONENT_UNMEASURED` warning wherever the
//!   component is used.
//! - **The project keeps the spec** (F-402). `components.lock` pins the
//!   whole spec of each component something is made with, so a project
//!   rebuilds without the library, and a size the user changes in the
//!   library changes no project by itself. Setting a feature's `component`
//!   again takes the library's spec of now, for every part that uses it.
//! - **What nothing uses any more goes.** The change that takes away the
//!   last feature of a component takes its spec out too, so one undo brings
//!   both back.

use std::collections::BTreeSet;

pub use acw_core::component::Spec;
use acw_core::gist::Named;
use acw_core::{ChangeSet, ProjectState};
use acw_rules::component::{Basis, MountingHole, Shape, Unmeasured};
use serde_json::{Value, json};

use crate::add::{added, rebuilt};
use crate::envelope::{Outcome, Warning};
use crate::error::ToolError;
use crate::policy::Context;
use crate::tools::add_component::{AddComponentInput, MountHoles};
use crate::tools::find_components::{
    ComponentCategory, FindComponentsInput, FoundComponent, FoundComponents,
};

/// A component with sizes nobody has checked on the real part.
pub const UNMEASURED: &str = "COMPONENT_UNMEASURED";

/// A component the library holds other sizes for than the project.
pub const OUTDATED: &str = "COMPONENT_OUTDATED";

/// How many components one answer lists: a long library fills no window.
const LISTED: usize = 20;

/// `find_components@1` in `library`.
pub fn find(input: &FindComponentsInput, library: &[Spec]) -> Outcome {
    let words: Vec<String> = input
        .text
        .iter()
        .flat_map(|text| text.split_whitespace())
        .map(str::to_lowercase)
        .collect();
    let mut found: Vec<(usize, &Spec)> = library
        .iter()
        .filter_map(|spec| {
            let kind = json!(spec.category);
            let kind = kind.as_str().unwrap_or_default().replace('_', " ");
            let text = format!("{} {} {kind}", spec.id, spec.title()).to_lowercase();
            let hits = words.iter().filter(|word| text.contains(*word)).count();
            (words.is_empty() || hits > 0).then_some((hits, spec))
        })
        .collect();
    // The library's own order stays between those that match alike.
    found.sort_by_key(|(hits, _)| std::cmp::Reverse(*hits));
    Outcome::measured(&FoundComponents {
        more_count: found.len().saturating_sub(LISTED),
        components: found
            .into_iter()
            .take(LISTED)
            .map(|(_, spec)| listed(spec))
            .collect(),
    })
}

fn listed(spec: &Spec) -> FoundComponent {
    let (unknown, open): (Vec<_>, Vec<_>) = spec
        .unmeasured()
        .into_iter()
        .partition(|size| size.basis == Basis::Unknown);
    let words = |sizes: Vec<Unmeasured>| -> Vec<String> {
        sizes.iter().map(|s| s.size.words().to_string()).collect()
    };
    let holes: Vec<String> = groups(&spec.mounting_holes())
        .iter()
        .map(|group| {
            let how = match (group.depth_mm, group.diameter_mm) {
                (Some(depth), _) => format!("threaded, {depth} mm deep"),
                (None, Some(wide)) => format!("plain, {wide} mm wide"),
                (None, None) => "plain".into(),
            };
            format!("{} x {}, {how}", group.ids.len(), group.thread)
        })
        .collect();
    FoundComponent {
        id: spec.id.clone(),
        name: spec.title(),
        category: ComponentCategory::from(spec.category),
        body: body(spec),
        holes: (!holes.is_empty()).then(|| holes.join("; ")),
        shaft: spec
            .shaft
            .as_ref()
            .map(|s| format!("{} mm round, {} mm long", s.diameter_mm, s.length_mm)),
        not_measured: words(open),
        not_known: words(unknown),
    }
}

/// The body's size in words.
fn body(spec: &Spec) -> String {
    let [x, y] = spec.envelope.across_mm();
    let tall = spec.envelope.tall_mm();
    match spec.envelope.shape {
        Shape::Cylinder => format!("{x} mm round, {tall} mm long"),
        Shape::Box => format!("{x} x {y} x {tall} mm"),
    }
}

/// The mounting holes, those of one kind together.
fn groups(holes: &[MountingHole]) -> Vec<MountHoles> {
    let mut groups: Vec<MountHoles> = Vec::new();
    for hole in holes {
        let same = |g: &&mut MountHoles| {
            g.thread == hole.thread
                && g.depth_mm == hole.depth_mm
                && g.diameter_mm == hole.diameter_mm
        };
        match groups.iter_mut().find(same) {
            Some(group) => group.ids.push(hole.id.clone()),
            None => groups.push(MountHoles {
                ids: vec![hole.id.clone()],
                thread: hole.thread.clone(),
                depth_mm: hole.depth_mm,
                diameter_mm: hole.diameter_mm,
            }),
        }
    }
    groups
}

/// Whether `library` holds the component a project names so.
pub(crate) fn knows(library: &[Spec], named: &Named) -> bool {
    holds(library, &named.id, &named.maker, &named.model)
}

fn holds(library: &[Spec], id: &str, maker: &str, model: &str) -> bool {
    library
        .iter()
        .any(|own| own.id == id && own.maker == maker && own.model == model)
}

/// `add_component@1`: the feature, and the component's spec from `library`
/// when the project does not pin it yet. A part that is built with it
/// already keeps the sizes the project has.
pub fn add(
    input: &AddComponentInput,
    ctx: &Context,
    model: &ProjectState,
    library: &[Spec],
) -> Result<Outcome, ToolError> {
    let id = input.component.as_str();
    let mut added = added("component", input, ctx, model)?;
    let spec = match pinned(model, id)? {
        Some(spec) => spec,
        None => {
            let spec = in_library(library, id)?;
            added.change = added.change.set_component(id, written(spec)?);
            spec.clone()
        }
    };
    let mut outcome = rebuilt(added, false);
    if let Some(at) = &mut outcome.measure_from {
        at.faces_only = true;
    }
    // NF-12: the name of a component the user's library does not hold came
    // with the project.
    outcome.quotes_outside_text = !holds(library, &spec.id, &spec.maker, &spec.model);
    let measure = &mut outcome.measure;
    measure.insert("name".into(), json!(spec.title()));
    measure.insert("body".into(), json!(body(&spec)));
    let holes = groups(&spec.mounting_holes());
    if !holes.is_empty() {
        measure.insert("holes".into(), json!(holes));
    }
    if let Some(shaft) = &spec.shaft {
        measure.insert("shaft_d_mm".into(), json!(shaft.diameter_mm));
    }
    if let Some(boss) = &spec.boss {
        measure.insert("boss_d_mm".into(), json!(boss.diameter_mm));
    }
    let (part, feature) = (input.part.as_str(), input.id.as_str());
    outcome
        .warnings
        .extend(warnings(&spec, library, part, feature));
    Ok(outcome)
}

/// What to know about the component that `feature` of `part` places: which
/// of its sizes nobody has measured, and that the library holds others.
pub(crate) fn warnings(spec: &Spec, library: &[Spec], part: &str, feature: &str) -> Vec<Warning> {
    let at = |code: &str, message: String| {
        Warning::new(code)
            .in_part(part)
            .at_feature(feature)
            .saying(message)
    };
    let mut out = Vec::new();
    if let Some(message) = unmeasured(spec, &spec.id) {
        out.push(at(UNMEASURED, message));
    }
    if newer(spec, library).is_some() {
        out.push(at(
            OUTDATED,
            format!(
                "the library holds other sizes of {id} now; set component of {feature:?} to \
                 {id:?} again to take them",
                id = spec.id
            ),
        ));
    }
    out
}

/// Which sizes of `spec` nobody has checked on the real part, as a sentence
/// that calls the component `who` (F-414). None once every one is measured.
///
/// `who` is an id, not the maker's name: a project from another computer may
/// pin any text as a name, and a verdict or a warning goes to the model
/// without a mark (NF-12).
pub fn unmeasured(spec: &Spec, who: &str) -> Option<String> {
    let (unknown, open): (Vec<_>, Vec<_>) = spec
        .unmeasured()
        .into_iter()
        .partition(|size| size.basis == Basis::Unknown);
    let list = |sizes: &[Unmeasured]| {
        let words: Vec<&str> = sizes.iter().map(|s| s.size.words()).collect();
        match words.split_last() {
            Some((last, [])) => (*last).to_string(),
            Some((last, others)) => format!("{} and {last}", others.join(", ")),
            None => String::new(),
        }
    };
    let checked = (!open.is_empty()).then(|| {
        format!(
            "nobody has measured {} of {who} on the real part yet",
            list(&open)
        )
    });
    let missing = (!unknown.is_empty())
        .then(|| format!("{who} has {}, and nobody knows its size", list(&unknown)));
    let parts: Vec<String> = [checked, missing].into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join("; "))
}

/// The library's spec of the component `spec` pins, where it gives another
/// shape or another word on what is measured. A price or a note changes
/// nothing that is built.
pub fn newer<'l>(spec: &Spec, library: &'l [Spec]) -> Option<&'l Spec> {
    let now = library.iter().find(|entry| entry.id == spec.id)?;
    let same = now.solid().ok() == spec.solid().ok()
        && now.mounting_holes() == spec.mounting_holes()
        && now.unmeasured() == spec.unmeasured()
        && now.unknown == spec.unknown;
    (!same).then_some(now)
}

/// The spec `components.lock` holds under `id`, if it does.
pub fn pinned(model: &ProjectState, id: &str) -> Result<Option<Spec>, ToolError> {
    model
        .component(id)
        .map(|spec| acw_core::component::pinned(id, spec))
        .transpose()
        .map_err(|why| ToolError::invalid("component", why))
}

/// `library` as `model` sees it: a component it places already has the sizes
/// its `components.lock` holds, since [`add`] draws it with those. A spec
/// that does not read is left to `add` to refuse.
pub(crate) fn in_project(library: &[Spec], model: &ProjectState) -> Vec<Spec> {
    library
        .iter()
        .map(|spec| match pinned(model, &spec.id) {
            Ok(Some(pinned)) => pinned,
            _ => spec.clone(),
        })
        .collect()
}

fn in_library<'l>(library: &'l [Spec], id: &str) -> Result<&'l Spec, ToolError> {
    library.iter().find(|spec| spec.id == id).ok_or_else(|| {
        ToolError::invalid(
            "component",
            format!(
                "the library has no component {id:?}; find_components lists the ones it has, and \
                 the user adds one in the component library"
            ),
        )
    })
}

fn written(spec: &Spec) -> Result<Value, ToolError> {
    serde_json::to_value(spec)
        .map_err(|e| ToolError::denied(format!("the component cannot be written: {e}")))
}

/// `change` with the library's spec of the component `id` pinned, for a
/// feature that takes it by name again. A project that came from another
/// computer keeps what it has of a component the library lacks.
pub(crate) fn taken(
    change: ChangeSet,
    model: &ProjectState,
    library: &[Spec],
    id: &str,
) -> Result<ChangeSet, ToolError> {
    match in_library(library, id) {
        Ok(spec) => Ok(change.set_component(id, written(spec)?)),
        Err(_) if model.component(id).is_some() => Ok(change),
        Err(err) => Err(err),
    }
}

/// `change` to `model`, also taking out each component it leaves without a
/// feature.
pub(crate) fn without_unused(mut change: ChangeSet, model: &ProjectState) -> ChangeSet {
    if model.components().next().is_none() && change.components.is_empty() {
        return change;
    }
    let mut after = model.clone();
    // A change that does not apply is refused by the gate, with its reason.
    if after.apply(&change).is_err() {
        return change;
    }
    let used = in_use(&after);
    let unused: Vec<String> = after
        .components()
        .map(|(id, _)| id.to_string())
        .filter(|id| !used.contains(id))
        .collect();
    for id in unused {
        change = change.remove_component(&id);
    }
    change
}

/// The components some feature places, a suppressed one included.
fn in_use(model: &ProjectState) -> BTreeSet<String> {
    placed(model).map(|(_, _, of)| of.to_string()).collect()
}

/// Every feature of `model` that places the component `of`, as its part's id
/// and its own, a suppressed one included.
pub(crate) fn places<'m>(
    model: &'m ProjectState,
    of: &'m str,
) -> impl Iterator<Item = (&'m str, &'m str)> {
    placed(model).filter_map(move |(part, feature, id)| (id == of).then_some((part, feature)))
}

/// Every component a feature of `model` places: the part, the feature and the
/// component's id.
fn placed(model: &ProjectState) -> impl Iterator<Item = (&str, &str, &str)> {
    model
        .part_ids()
        .filter_map(|part| Some((part, model.part(part)?.get("features")?.as_array()?)))
        .flat_map(|(part, features)| features.iter().map(move |feature| (part, feature)))
        .filter(|(_, feature)| feature["type"] == "component")
        .filter_map(|(part, feature)| {
            Some((
                part,
                feature["id"].as_str()?,
                feature["component"].as_str()?,
            ))
        })
}

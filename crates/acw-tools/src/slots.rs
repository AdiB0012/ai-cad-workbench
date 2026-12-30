//! What a change puts into the slots of the layout a project started from, and
//! what follows from it (F-413; architecture, "Layouts to start from").
//!
//! **A size follows the component.** A layout's parameters such as how wide
//! the tyres are were taken from the components it proposes
//! ([`acw_core::layout::SlotSize`]). When another one comes into the slot, or
//! the same one with the sizes the user has measured, the parameter takes its
//! size from that one, in the same change: one undo step. One that was set by
//! hand stays, with a note, and so does one that the new component leaves open.
//! All of them wait while another shock in the car could not be so long.
//!
//! **A slot holds one component.** A part that was made for one, such as a
//! housing for a differential, brings it along. Where one stood by itself,
//! that one goes out as the part comes, and none is put beside the one a part
//! brings. For a model, the one that stood there stays, with a note: taking a
//! part out waits for the user's click (F-209).
//!
//! The command path runs this on every change, whichever tool made it.

use std::collections::BTreeSet;

use acw_core::component::Spec;
use acw_core::expr::{self, Expr};
use acw_core::layout::{Layout, Slot, SlotSize};
use acw_core::{ChangeSet, Dimension, Evaluation, Intent, ProjectState, carried, pieces};
use serde_json::{Value, json};

use crate::core_executor::{author, from_core, invalid};
use crate::delete::delete_part;
use crate::envelope::Warning;
use crate::error::ToolError;
use crate::motion::joints_that;
use crate::parameter::intent_record;
use crate::policy::Context;
use crate::ready::fill::{component_mm, plain};
use crate::tools::delete_part::DeletePartInput;
use crate::types::Id;

/// Sizes of the layout follow the component in a slot.
pub const SIZES: &str = "SLOT_SIZES";
/// They wait, since something else could not be as long as they say.
pub const SIZES_WAIT: &str = "SLOT_SIZES_WAIT";
/// One was set by hand, and stays.
pub const SIZE_KEPT: &str = "SLOT_SIZE_KEPT";
/// One is of the component before, since the new one has no such size yet.
pub const SIZE_UNKNOWN: &str = "SLOT_SIZE_UNKNOWN";
/// The component that stood in the slot by itself went out: a part brings it.
pub const BROUGHT: &str = "SLOT_BROUGHT";
/// It stayed, because something hangs on it or a model made the change.
pub const TWICE: &str = "SLOT_TWICE";

/// What follows from a change.
#[derive(Debug, Default)]
pub(crate) struct Followed {
    /// The change with all of it.
    pub change: ChangeSet,
    pub notes: Vec<Warning>,
    /// The parts it took out.
    pub gone: Vec<String>,
}

/// `change`, a step from `before`, with what follows in the slots. None when
/// nothing does.
pub(crate) fn follow(
    before: &ProjectState,
    change: &ChangeSet,
    ctx: &Context,
) -> Result<Option<Followed>, ToolError> {
    let fills =
        !(change.parts.is_empty() && change.placements.is_empty() && change.components.is_empty());
    if before.layout().is_empty() || !fills {
        return Ok(None);
    }
    let mut after = before.clone();
    // The gate says what is wrong with a change that does not apply.
    if after.apply(change).is_err() || after.layout().is_empty() {
        return Ok(None);
    }
    let mut followed = Followed {
        change: change.clone(),
        ..Followed::default()
    };
    one_each(before, &mut after, &mut followed, ctx)?;
    sizes(before, &mut after, &mut followed, ctx)?;
    Ok((followed.change != *change || !followed.notes.is_empty()).then_some(followed))
}

/// `state` with the sizes of its layout from what a change of `before` put
/// into its slots.
pub(crate) fn sized(
    before: &ProjectState,
    mut state: ProjectState,
    ctx: &Context,
) -> Result<ProjectState, ToolError> {
    sizes(before, &mut state, &mut Followed::default(), ctx)?;
    Ok(state)
}

/// A part that brings the component of a slot takes the place of the one that
/// stood there by itself.
fn one_each(
    before: &ProjectState,
    after: &mut ProjectState,
    followed: &mut Followed,
    ctx: &Context,
) -> Result<(), ToolError> {
    let layout = after.layout().clone();
    let twice = |state: &ProjectState| -> Vec<(String, String, String)> {
        let doubled = layout.doubled(state, &state.params().evaluate());
        let doubled = doubled.into_iter();
        doubled
            .map(|(slot, it)| (slot.id.clone(), it.part.to_string(), it.component))
            .collect()
    };
    let now = twice(after);
    if now.is_empty() {
        return Ok(());
    }
    let was = twice(before);
    let values = before.params().evaluate();
    for (slot, by, component) in now {
        if was.iter().any(|(one, ..)| *one == slot) {
            continue;
        }
        // A part brought it before, so what came is the one by itself, new or
        // from elsewhere.
        if layout.brings(&slot, before, &values).is_some() {
            return Err(invalid(
                "component",
                format!(
                    "{by} brings {component} along to the slot {slot:?}, so no other one goes \
                     there; for another one, set the component of that part with set_feature"
                ),
            )
            .in_part(&by));
        }
        let by_model = ctx.actor.is_model();
        let gone = if by_model {
            None
        } else {
            without(after, &slot, ctx)
        };
        let Some(gone) = gone else {
            let then = if by_model {
                format!("take the part {slot} out with delete_part, which the user confirms")
            } else {
                format!("let what hangs on it go by {by}, and take the part {slot} out")
            };
            let said = format!(
                "{by} brings {component} along to the slot {slot:?}, where another one stands by \
                 itself: {then}"
            );
            let note = Warning::new(TWICE).in_part(&by).at_reference(&slot);
            followed.notes.push(note.saying(said));
            continue;
        };
        after.apply(&gone).map_err(from_core)?;
        followed.gone.extend(gone.parts.keys().cloned());
        followed.change = std::mem::take(&mut followed.change).then(&gone);
        let said = format!(
            "{by} brings {component} along, so the one that stood in the slot {slot:?} by itself \
             was taken out"
        );
        let note = Warning::new(BROUGHT).in_part(&by).at_reference(&slot);
        followed.notes.push(note.saying(said));
    }
    Ok(())
}

/// The change that takes the component at the place `slot` out, when it
/// stands nowhere else and nothing hangs on it.
fn without(state: &ProjectState, slot: &str, ctx: &Context) -> Option<ChangeSet> {
    let part = state.placement(slot)?.part.clone();
    let places = state.placements().filter(|(_, held)| held.part == part);
    if places.count() != 1 || !joints_that(state, |joint| joint.names(slot)).is_empty() {
        return None;
    }
    let input = DeletePartInput {
        part: Id::try_from(part.as_str()).ok()?,
        intent: None,
    };
    let gone = delete_part(&input, ctx, state).ok()?.change?;
    serde_json::from_value(gone).ok()
}

/// The parameters that are a size of what is in a slot take it from there.
/// Those that something else in the car could not stand yet wait: with one of
/// four shocks swapped for a much shorter one, the other three cannot be as
/// short as that.
fn sizes(
    before: &ProjectState,
    after: &mut ProjectState,
    followed: &mut Followed,
    ctx: &Context,
) -> Result<(), ToolError> {
    let mut waits = BTreeSet::new();
    let mut stuck = BTreeSet::new();
    let (found, tried) = loop {
        let found = taken(before, after, &waits, ctx);
        if found.change == ChangeSet::default() {
            break (found, None);
        }
        let mut tried = after.clone();
        tried.apply(&found.change).map_err(from_core)?;
        let cannot: Vec<String> = too_far(&tried)
            .difference(&too_far(after))
            .cloned()
            .collect();
        if cannot.is_empty() {
            break (found, Some(tried));
        }
        // The sizes of those very slots, and all of them where that is not it.
        let layout = after.layout();
        let of = |slot: &Slot| after.placement(&slot.id).map(|held| &held.part);
        let there = |slot: &Slot| of(slot).is_some_and(|part| cannot.contains(part));
        let known = waits.len();
        let links = layout.sizes.values().map(|size| &size.slot);
        let theirs = links
            .clone()
            .filter(|named| alike(layout, named).any(there));
        waits.extend(theirs.cloned());
        if waits.len() == known {
            waits.extend(links.cloned());
        }
        stuck.extend(cannot);
    };
    let Found {
        change,
        set,
        from,
        notes,
    } = found;
    followed.notes.extend(notes);
    if let Some(tried) = tried {
        *after = tried;
        followed.change = std::mem::take(&mut followed.change).then(&change);
    }
    if let Some(slot) = from {
        let said = format!(
            "sizes of the layout follow what is in its slots: {}",
            set.join(", ")
        );
        followed
            .notes
            .push(Warning::new(SIZES).at_reference(slot).saying(said));
    }
    // It is said once, as the component comes that they wait with.
    let values = [before, &*after].map(|state| state.params().evaluate());
    let layout = after.layout();
    let mut said = BTreeSet::new();
    for size in layout
        .sizes
        .values()
        .filter(|one| waits.contains(&one.slot))
    {
        let is = gives(layout, size, after, &values[1]);
        let was = gives(layout, size, before, &values[0]);
        let Some((slot, spec)) = is.filter(|(_, is)| was.is_none_or(|(_, was)| was != *is)) else {
            continue;
        };
        if spec.title() == size.of || !said.insert(slot.clone()) {
            continue;
        }
        let stuck: Vec<&str> = stuck.iter().map(String::as_str).collect();
        let note = Warning::new(SIZES_WAIT).at_reference(&slot).saying(format!(
            "the sizes of the layout stay as they are: with those of {} in the slot {slot:?}, {} \
             could not be as long as the layout says. They follow once that is another one too",
            spec.title(),
            stuck.join(", ")
        ));
        followed.notes.push(note);
    }
    Ok(())
}

/// What the sizes of a layout take from its slots.
#[derive(Default)]
struct Found {
    change: ChangeSet,
    /// Each parameter with what it was and is.
    set: Vec<String>,
    /// The first slot that gave one.
    from: Option<String>,
    notes: Vec<Warning>,
}

/// The sizes that follow what is in the slots of `after`, but for those of
/// the slots `waits`.
fn taken(
    before: &ProjectState,
    after: &ProjectState,
    waits: &BTreeSet<String>,
    ctx: &Context,
) -> Found {
    let mut layout = after.layout().clone();
    let values = after.params().evaluate();
    let values_before = before.params().evaluate();
    let mut found = Found::default();
    let mut change = ChangeSet::default();
    let mut moved = BTreeSet::new();
    for (name, size) in &after.layout().sizes {
        if waits.contains(&size.slot) {
            continue;
        }
        let Some((slot, spec)) = gives(&layout, size, after, &values) else {
            continue;
        };
        let title = spec.title();
        let Some(mm) = component_mm(&spec, &size.size) else {
            // It is said as this one comes, and only of a size that follows.
            let was = gives(&layout, size, before, &values_before);
            let same = was.is_some_and(|(_, was)| was == spec);
            let source = after.params().source(name);
            if !same && title != size.of && source.is_some_and(|it| reads_as(it, &size.value)) {
                let said = format!(
                    "{name} stays {}, as it is at {}: for {title} in the slot {slot:?} the \
                     library has no such size yet",
                    size.value, size.of
                );
                let note = Warning::new(SIZE_UNKNOWN).at_reference(name);
                found.notes.push(note.saying(said));
            }
            continue;
        };
        let now = format!("{} mm", plain(mm));
        if now == size.value && title == size.of {
            continue;
        }
        let Some(link) = layout.sizes.get_mut(name) else {
            continue;
        };
        let was = std::mem::replace(&mut link.value, now.clone());
        let source = after.params().source(name);
        let follows = source.is_some_and(|source| reads_as(source, &was));
        if !follows || source != before.params().source(name) {
            // Somebody set it, now or before.
            let other = source.filter(|source| now != was && !reads_as(source, &now));
            if let Some(source) = other {
                let said = format!(
                    "{name} was set to {source} by hand and stays, though it is {now} at the \
                     component in the slot {slot:?}"
                );
                let note = Warning::new(SIZE_KEPT).at_reference(name);
                found.notes.push(note.saying(said));
            }
            continue;
        }
        let record = intent_record(name);
        if let Some(why) = after.intent(&record).filter(|_| title != size.of) {
            let why = Intent {
                text: why.text.replace(&size.of, &title),
                author: author(ctx.actor),
                // The command path stamps the time (NF-09).
                at: String::new(),
                ..why.clone()
            };
            change = change.add_intent(&record, why);
        }
        link.of = title;
        moved.insert(size.slot.clone());
        if now == was {
            continue;
        }
        change = change.set_parameter(name, &now);
        found.set.push(format!("{name} {was} to {now}"));
        found.from.get_or_insert(slot);
    }
    if layout == *after.layout() {
        return found;
    }
    let slots = moved.iter().flat_map(|named| alike(&layout, named));
    for (part, graph) in slots.filter_map(|slot| as_long_as_its_slot(slot, after)) {
        change = change.set_part(&part, graph);
    }
    found.change = change.set_layout(layout);
    found
}

/// The part in `slot` as long as the slot says again, where a swap made it
/// longer or shorter than that while the sizes waited: `(shock_l) - 12.5 mm`
/// is what [`crate::swap`] writes then.
fn as_long_as_its_slot(slot: &Slot, state: &ProjectState) -> Option<(String, Value)> {
    let says = slot.length.as_deref()?;
    let held = carried::at(state, &slot.id).ok()?;
    let has = held.length?;
    let inner = has.trim_start_matches('(');
    if inner.len() == has.len() || !inner.starts_with(&format!("{says})")) {
        return None;
    }
    let mut graph = state.part(held.part)?.clone();
    graph["features"][0]["length"] = json!(says);
    Some((held.part.to_string(), graph))
}

/// The parts that hold a component longer or shorter than it can be.
fn too_far(state: &ProjectState) -> BTreeSet<String> {
    let values = state.params().evaluate();
    let is_too_far = |feature: &Value| {
        let spec = carried::spec_of(state, feature["component"].as_str()?).ok()?;
        let [least, most] = spec.lengths_mm()?;
        let mm = values.resolve(feature["length"].as_str()?, Dimension::LENGTH);
        let mm = mm.ok()?;
        Some(mm < least - 1e-6 || mm > most + 1e-6)
    };
    let parts = state.part_ids().filter(|part| {
        let own = pieces::own(state, part).iter();
        own.filter(|feature| feature["type"] == "component" && feature["suppressed"] != true)
            .any(|feature| is_too_far(feature) == Some(true))
    });
    parts.map(str::to_string).collect()
}

/// Whether `source` is the length `mm`, however it is written: `42mm` and
/// `4.2 cm` are `42 mm`. A formula is the user's own, whatever comes out.
fn reads_as(source: &str, mm: &str) -> bool {
    let number = |source: &str| match expr::parse(source) {
        Ok(Expr::Number(number)) => Some(number),
        _ => None,
    };
    source == mm
        || number(source).zip(number(mm)).is_some_and(|(one, other)| {
            one.dimension == other.dimension && (one.value - other.value).abs() < 1e-9
        })
}

/// The component that `size` is taken from, and the slot it is in: the first
/// one that holds one, of the slot it names and those that are to hold the
/// same as that.
fn gives(
    layout: &Layout,
    size: &SlotSize,
    state: &ProjectState,
    values: &Evaluation,
) -> Option<(String, Spec)> {
    alike(layout, &size.slot).find_map(|slot| {
        let id = layout.holds(&slot.id, state, values)?;
        Some((slot.id.clone(), carried::spec_of(state, &id).ok()?))
    })
}

/// The slot `named` and those that are to hold the same as it, in the order
/// of the layout.
fn alike<'l>(layout: &'l Layout, named: &str) -> impl Iterator<Item = &'l Slot> {
    let named = layout.slot(named);
    layout.slots.iter().filter(move |slot| {
        named.is_some_and(|named| {
            slot.id == named.id || (slot.proposed.is_some() && slot.proposed == named.proposed)
        })
    })
}

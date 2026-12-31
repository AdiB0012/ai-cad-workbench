//! One bought component in place of another (F-405): what was made for the
//! old one follows, and what no longer fits is said before anything changes.
//!
//! `set_feature` with another `component`, and `place_part` with one on a
//! place where another stands, are the swap: the window's and the
//! assistant's alike (AC-23). It is one change, so one undo takes all of it
//! back (F-107), and nothing changes when the rebuild refuses it.
//!
//! The same component with other sizes is a swap too: one that the user has
//! measured in the library, put into its own place to take these (F-402).
//!
//! **What follows** ([`follow`]), in the part that holds the component and in
//! the parts beside one that stands by itself:
//!
//! - A hole at its mounting holes takes the size of the new one's thread,
//!   where that is another, and the screws, nuts and inserts in it do too. A
//!   screw keeps its length unless it would end on the ground of the new
//!   one's thread.
//! - The plain hole round its shaft keeps the play it has to what goes
//!   through. Where nobody knows that of one of the two it is never made
//!   smaller, and it stays in the middle.
//! - A shock stands as far pushed together as its place needs.
//! - A ready-made part is made again for the new one ([`crate::ready::again`]).
//! - In a project that started from a layout, its sizes ([`crate::slots`]).
//!   They go first: a shock that follows one of them is as long as that says.
//!
//! The numbers are those of the two specs and the rules engine (AD-04).
//!
//! **What does not** ([`misfits`]) is measured on the rebuilt parts, each as
//! a warning that the old component did not have. A pocket somebody drew with
//! numbers of their own is the usual one: nothing says that it was made for
//! the component, so the app does not touch it.

pub mod others;

use std::collections::{BTreeMap, BTreeSet};

use acw_core::carried;
use acw_core::component::{HOLES, MIDDLE, SHAFT, Spec, is_hole_id, shaft_for, threads};
use acw_core::{ChangeSet, Dimension, ProjectState, pieces};
use acw_rules::component::{Feature, MountingHole, ShaftSide};
use acw_rules::fit::FitClass;
use acw_rules::standard::{self, Head};
use serde_json::{Map, Value, json};

use crate::component;
use crate::edit::{apply_set, position, to_input};
use crate::envelope::{Outcome, Warning};
use crate::error::ToolError;
use crate::geometry::{Collision, Gate, Meets};
use crate::mounting::{self, Held, Wrong};
use crate::policy::Context;
use crate::ready::again::{Swapped, again};
use crate::ready::fill::plain;
use crate::registry::Executor;

/// The part's hole stands beside the new one's mounting hole.
pub const HOLE_OFF: &str = "SWAP_HOLE_OFF";
/// The part's hole is too narrow for the screw, or ends too soon.
pub const HOLE_NARROW: &str = "SWAP_HOLE_NARROW";
pub const HOLE_SHALLOW: &str = "SWAP_HOLE_SHALLOW";
/// One screw alone holds it, or none.
pub const ONE_SCREW: &str = "SWAP_ONE_SCREW";
pub const NO_SCREW: &str = "SWAP_NO_SCREW";
/// Its own part is where a piece of it goes.
pub const IN_THE_WAY: &str = "SWAP_IN_THE_WAY";
/// Its opening is narrower than it, by too little to be in the way.
pub const TIGHT: &str = "SWAP_TIGHT";
/// It meets something else, that lies in a space it keeps free, or it does
/// not fit the space it stands in.
pub const HITS: &str = "SWAP_HITS";
pub const KEEPS_FREE: &str = "SWAP_KEEPS_FREE";
pub const NO_ROOM: &str = "SWAP_NO_ROOM";
/// A screw goes through it so near to an edge that too little is left.
pub const EDGE: &str = "SWAP_EDGE";
/// A screw ends on the ground of its thread before it holds.
pub const SCREW_LONG: &str = "SWAP_SCREW_LONG";
/// Its shaft comes out less far.
pub const SHAFT_SHORT: &str = "SWAP_SHAFT_SHORT";
/// Its two ends cannot be as far apart as they were.
pub const LENGTH: &str = "SWAP_LENGTH";
/// Nobody knows the size of the new one that this rests on.
pub const MEASURE: &str = "SWAP_MEASURE";
/// What the user had set by hand for the old one is what the new one needs.
pub const RESET: &str = "SWAP_RESET";
/// What the user changed by hand stays as it is.
pub const KEPT: &str = "SWAP_KEPT";
/// The ready-made part is not made for the new one.
pub const NOT_REMADE: &str = "SWAP_NOT_REMADE";
/// What could not be measured.
pub const UNCHECKED: &str = "SWAP_UNCHECKED";

/// The least play all round between a hole and the boss of a motor (mm), as
/// the ready-made mount has it.
const LEAST_PLAY_MM: f64 = 1.0;
/// Lengths closer than this are one.
const SAME_MM: f64 = 1e-6;
/// A screw this much too long touches the ground of its thread, and no more.
const TOUCHES_MM: f64 = 0.05;
/// A shaft that comes out this much less is no shorter one: makers give
/// theirs to half a millimetre.
const SHAFT_MM: f64 = 0.5;

/// The component that another one took the place of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwapAt {
    pub part: String,
    pub feature: String,
    /// The two components, as the library calls them.
    pub was: String,
    pub is: String,
}

/// `outcome`, a change of the part `part`, with what follows a component it
/// swaps. One that swaps none comes back as it is.
pub(crate) fn follow(
    mut outcome: Outcome,
    part: &str,
    ctx: &Context,
    model: &ProjectState,
    executor: &dyn Executor,
) -> Result<Outcome, ToolError> {
    let Some(change) = &outcome.change else {
        return Ok(outcome);
    };
    let Ok(change) = serde_json::from_value::<ChangeSet>(change.clone()) else {
        return Ok(outcome);
    };
    let mut after = model.clone();
    // The gate refuses a change that does not apply, with its reason.
    if after.apply(&change).is_err() {
        return Ok(outcome);
    }
    let Some((feature, old, new)) = swapped(model, &after, part) else {
        return Ok(outcome);
    };
    let alone = after.clone();
    let others = if old.id == new.id {
        holding(&after, &new.id, (part, &feature))
    } else {
        Vec::new()
    };
    let swapped = SwapAt {
        part: part.to_string(),
        feature: feature.clone(),
        was: old.id.clone(),
        is: new.id.clone(),
    };
    let mut swap = Swap {
        before: model,
        after,
        change,
        part,
        feature,
        old,
        new,
        ctx,
        executor,
        owns: BTreeSet::new(),
        warnings: Vec::new(),
    };
    // First the sizes of the layout, since what follows may go by them.
    if let Some(slots) = crate::slots::follow(model, model, &swap.change, ctx)? {
        swap.after = model.clone();
        swap.change = ChangeSet::default();
        swap.apply(slots.change)?;
        // The command path knows what the user had before the build, and says
        // what stays there twice.
        let once = slots.notes.into_iter();
        swap.warnings = once.filter(|one| one.code != crate::slots::TWICE).collect();
        outcome.affected.extend(slots.gone);
    }
    swap.follows()?;
    // The project holds the sizes of a component once, so with new ones what
    // was made for it follows in every other part too.
    for (part, feature) in &others {
        swap.part = part;
        swap.feature.clone_from(feature);
        swap.follows()?;
    }
    let Swap {
        after,
        change,
        warnings,
        ..
    } = swap;
    let change = component::without_unused(change, model);
    outcome.followed = followed(&alone, &after);
    let changed = change.parts.keys().cloned();
    outcome.affected.extend(changed);
    outcome.warnings.extend(warnings);
    outcome.change = serde_json::to_value(&change).ok();
    outcome.swapped = Some(swapped);
    Ok(outcome)
}

/// The component of `part` that is another one in `after`, or the same one
/// with the sizes somebody has measured since: its feature, and the two
/// specs, as far apart at their ends as their places say.
fn swapped(
    before: &ProjectState,
    after: &ProjectState,
    part: &str,
) -> Option<(String, Spec, Spec)> {
    let features = features(before, part)?;
    features.iter().find_map(|was| {
        let id = was["id"].as_str().filter(|_| was["type"] == "component")?;
        let is = feature(after, part, id)?;
        let [old, new] = [was, is].map(|feature| feature["component"].as_str());
        let itself = old? == new?;
        let old = component::pinned(before, old?).ok()??;
        let new = component::pinned(after, new?).ok()??;
        if itself && component::built_alike(&old, &new) {
            return None;
        }
        Some((id.to_string(), old, new))
    })
}

/// The features that hold the component `id`, but for the one `at`, each with
/// its part. A mirror image and a piece have theirs from their original.
fn holding(state: &ProjectState, id: &str, at: (&str, &str)) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for part in state.part_ids() {
        for one in pieces::own(state, part) {
            if let Some(feature) = one["id"].as_str()
                && one["type"] == "component"
                && one["component"] == id
                && (part, feature) != at
            {
                found.push((part.to_string(), feature.to_string()));
            }
        }
    }
    found
}

fn features<'s>(state: &'s ProjectState, part: &str) -> Option<&'s Vec<Value>> {
    state.part(part)?.get("features")?.as_array()
}

fn feature<'s>(state: &'s ProjectState, part: &str, id: &str) -> Option<&'s Value> {
    let features = features(state, part)?;
    features.get(position(features, id)?)
}

/// A swap on its way: what follows goes into `change` and `after`.
struct Swap<'a> {
    before: &'a ProjectState,
    after: ProjectState,
    change: ChangeSet,
    part: &'a str,
    feature: String,
    old: Spec,
    new: Spec,
    ctx: &'a Context,
    executor: &'a dyn Executor,
    /// The features of a ready-made part, which its form sizes.
    owns: BTreeSet<(String, String)>,
    warnings: Vec<Warning>,
}

impl Swap<'_> {
    fn apply(&mut self, change: ChangeSet) -> Result<(), ToolError> {
        self.after
            .apply(&change)
            .map_err(crate::core_executor::from_core)?;
        self.change = std::mem::take(&mut self.change).then(&change);
        Ok(())
    }

    /// Puts `now` in the place of the feature `id` of `part`.
    fn put(&mut self, part: &str, id: &str, now: Value) -> Result<(), ToolError> {
        let Some(mut graph) = self.after.part(part).cloned() else {
            return Ok(());
        };
        if let Some(features) = graph["features"].as_array_mut()
            && let Some(at) = position(features, id)
        {
            features[at] = now;
        }
        self.apply(ChangeSet::default().set_part(part, graph))
    }

    fn at(&self, code: &str, part: &str, id: &str) -> Warning {
        Warning::new(code).in_part(part).at_feature(id)
    }

    /// What was made for the old one in this part follows, and in the parts
    /// beside one that stands by itself.
    fn follows(&mut self) -> Result<(), ToolError> {
        self.length()?;
        self.made_again()?;
        self.holes()
    }

    /// The new one's ends stand as far apart as the old one's did, where it
    /// can be pushed together so far.
    fn length(&mut self) -> Result<(), ToolError> {
        let given = |state: &ProjectState| {
            let feature = feature(state, self.part, &self.feature)?;
            feature["length"].as_str().map(str::to_string)
        };
        let (was, is) = (given(self.before), given(&self.after));
        // The call says how long it is.
        if is != was {
            return Ok(());
        }
        let ends = self.old.lengths_mm().zip(self.new.lengths_mm());
        let Some(([_, longest], [least, most])) = ends else {
            // It says how long the case is of a differential that nobody has
            // measured, or how far a shock is pushed together. For what has
            // one length of its own, it says nothing.
            let still = self.old.hides_its_case() && self.new.hides_its_case();
            return if still {
                Ok(())
            } else {
                self.as_long_as(was, None)
            };
        };
        let values = self.after.params().evaluate();
        let resolved = was
            .as_deref()
            .map(|text| values.resolve(text, Dimension::LENGTH));
        let had = match resolved {
            Some(Ok(mm)) => mm,
            Some(Err(_)) => return Ok(()),
            None => longest,
        };
        let has = had.clamp(least, most);
        let length = if (has - had).abs() < SAME_MM {
            // What it follows from still says it.
            was.clone().or((has < most - SAME_MM).then(|| mm(has)))
        } else {
            self.warnings.push(
                self.at(LENGTH, self.part, &self.feature)
                    .of(has)
                    .saying(format!(
                        "it stood {} from end to end, and {} goes from {} to {}: it is {} now",
                        mm(had),
                        self.new.id,
                        mm(least),
                        mm(most),
                        mm(has)
                    )),
            );
            // One tied to a parameter stays tied.
            let tied = was.as_deref().filter(|text| {
                acw_core::expr::parse(text).is_ok_and(|text| !text.names().is_empty())
            });
            match tied {
                Some(source) => {
                    let id = self.feature.clone();
                    let Some(now) = self.resized(self.part, &id, source, (had, has))? else {
                        return Ok(());
                    };
                    now["expr"].as_str().map(str::to_string)
                }
                None => (has < most - SAME_MM).then(|| mm(has)),
            }
        };
        self.as_long_as(was, length)
    }

    /// Gives the component the `length` it has at its place, which was `was`.
    fn as_long_as(&mut self, was: Option<String>, length: Option<String>) -> Result<(), ToolError> {
        if length == was {
            return Ok(());
        }
        let (part, id) = (self.part, self.feature.clone());
        let Some(mut now) = feature(&self.after, part, &id).cloned() else {
            return Ok(());
        };
        if let Some(fields) = now.as_object_mut() {
            fields.remove("length");
            fields.extend(length.map(|length| ("length".to_string(), json!(length))));
        }
        self.put(part, &id, now)
    }

    /// The ready-made part that holds it is made again.
    fn made_again(&mut self) -> Result<(), ToolError> {
        let of = Swapped {
            before: self.before,
            after: &self.after,
            part: self.part,
            feature: &self.feature,
            component: &self.new.id,
        };
        match again(&of, self.ctx, self.executor) {
            None => Ok(()),
            Some(Ok(again)) => {
                self.owns.extend(again.owns);
                self.warnings.extend(again.warnings);
                self.apply(again.change)
            }
            Some(Err(why)) => {
                self.warnings.push(
                    self.at(NOT_REMADE, self.part, &self.feature)
                        .saying(format!(
                            "{} is a ready-made part that is not made for {}, so its shape stays \
                             as it is: {why}",
                            self.part, self.new.id
                        )),
                );
                Ok(())
            }
        }
    }

    /// Every hole at the component takes what the new one needs, and what
    /// stands in it.
    fn holes(&mut self) -> Result<(), ToolError> {
        let mut hanging: Vec<(String, String)> = features(&self.after, self.part)
            .into_iter()
            .flatten()
            .filter(|f| f["type"] == "hole" && f["at"]["component"] == self.feature.as_str())
            .filter_map(|f| Some((self.part.to_string(), f["id"].as_str()?.to_string())))
            .collect();
        if carried::carried(&self.after, self.part).is_some() {
            let places = self.after.placements();
            for (place, _) in places.filter(|(_, held)| held.part == self.part) {
                hanging.extend(carried::drilled_for(&self.after, place));
            }
        }
        // The thread each hole is for now: two that were for two patterns of
        // the old one cannot both be for one of the new one.
        let mut taken: Vec<(String, String, String, String)> = Vec::new();
        for (part, id) in hanging {
            let Some(hole) = feature(&self.after, &part, &id).cloned() else {
                continue;
            };
            let item = hole["at"]["item"].as_str().unwrap_or_default().to_string();
            // The form of a ready-made part sized its holes. What the user put
            // into them since follows as in any other.
            let made = self.owns.contains(&(part.clone(), id.clone()));
            if [SHAFT, MIDDLE].contains(&item.as_str()) {
                if !made {
                    self.round_the_shaft(&part, &id, &hole, &item)?;
                }
                continue;
            }
            let before = feature(self.before, &part, &id).filter(|_| made);
            let Some((was, mut is)) = self.threads_of(before.unwrap_or(&hole), &item) else {
                continue;
            };
            if made && let Some(now) = thread_of(&hole) {
                is = now;
            }
            if hole["kind"] != "plain" && item == HOLES {
                let other = taken
                    .iter()
                    .find(|(at, _, before, now)| *at == part && *before != was && *now == is);
                if let Some((_, other, _, _)) = other {
                    let mut err = ToolError::invalid(
                        "component",
                        format!(
                            "{other} and {id} of {part} are drilled for two sizes of screw, and {} \
                             takes {is} alone: delete one of the two first",
                            self.new.id
                        ),
                    );
                    err.part = Some(part);
                    return Err(err);
                }
                taken.push((part.clone(), id.clone(), was.clone(), is.clone()));
            }
            if !made && was != is {
                self.drilled_for(&part, &id, &hole, (&was, &is))?;
            }
            self.at_screws(&part, &id, &hole, &item, (&was, &is))?;
        }
        Ok(())
    }

    /// The thread the hole `hole` was for, and the one it is for now. None
    /// where the new one has no holes the app knows, or not this one: the
    /// rebuild refuses the hole then, and says why.
    fn threads_of(&self, hole: &Value, item: &str) -> Option<(String, String)> {
        let [old, new] = [&self.old, &self.new].map(Spec::mounting_holes);
        if is_hole_id(item) {
            let of = |holes: &[MountingHole]| {
                let hole = holes.iter().find(|hole| hole.id == item)?;
                Some(hole.thread.clone())
            };
            return Some((of(&old)?, of(&new)?));
        }
        let was = match thread_of(hole) {
            Some(thread) => thread,
            // A plain hole goes round every one of them.
            None => match threads(&old).as_slice() {
                [one] => (*one).to_string(),
                _ => return None,
            },
        };
        let has = threads(&new);
        if has.contains(&was.as_str()) {
            return Some((was.clone(), was));
        }
        let count = |holes: &[MountingHole], thread: &str| {
            holes.iter().filter(|hole| hole.thread == thread).count()
        };
        let wide = thread_mm(&was);
        // As many holes, then the nearest size.
        let is = has.into_iter().min_by(|a, b| {
            let off = |thread: &str| {
                let holes = count(&new, thread).abs_diff(count(&old, &was));
                let far = (thread_mm(thread).unwrap_or(0.0) - wide.unwrap_or(0.0)).abs();
                (holes, far)
            };
            let ((one, near), (other, far)) = (off(a), off(b));
            one.cmp(&other).then(near.total_cmp(&far))
        })?;
        Some((was, is.to_string()))
    }

    /// The hole `id` at mounting holes goes from the thread `was` to `is`.
    fn drilled_for(
        &mut self,
        part: &str,
        id: &str,
        hole: &Value,
        (was, is): (&str, &str),
    ) -> Result<(), ToolError> {
        if hole["kind"] == "plain" {
            let more = thread_mm(is).zip(thread_mm(was)).map(|(is, was)| is - was);
            return more.map_or(Ok(()), |more| self.widen(part, id, more));
        }
        let size = sized(hole["kind"] == "heat_insert", is);
        let set = Map::from_iter([("size".to_string(), json!(size))]);
        let now = apply_set(part, hole, &set)?;
        self.put(part, id, now)
    }

    /// What stands in the hole `id` at mounting holes goes from the thread
    /// `was` to `is`.
    fn at_screws(
        &mut self,
        part: &str,
        id: &str,
        hole: &Value,
        item: &str,
        (was, is): (&str, &str),
    ) -> Result<(), ToolError> {
        let standing: Vec<Value> = features(&self.after, part)
            .into_iter()
            .flatten()
            .filter(|f| f["type"] == "standard_part" && f["at"]["hole"] == id)
            .cloned()
            .collect();
        for stands in standing {
            let own = stands["id"].as_str().unwrap_or_default().to_string();
            let sized_by_form = self.owns.contains(&(part.to_string(), own.clone()));
            if sized_by_form || thread_of(&stands).as_deref() != Some(was) {
                continue;
            }
            let mut set = Map::new();
            if was != is {
                let insert = stands["kind"] == "heat_insert";
                set.insert("size".into(), json!(sized(insert, is)));
            }
            if stands["kind"] == "screw"
                && let Some((had, long)) = self.screw_long(part, &stands, hole, item, is)
                && let Some(source) = stands["length"].as_str()
                && let Some(long) = self.resized(part, &own, source, (had, long))?
            {
                set.insert("length_mm".into(), long);
            }
            if set.is_empty() {
                continue;
            }
            let now = apply_set(part, &stands, &set)?;
            self.put(part, &own, now)?;
        }
        Ok(())
    }

    /// How long the screw `stands` is, and has to be in the thread `is`, where
    /// that is another length: one it is sold in, as near as can be to the
    /// one it has, that does not end on the ground of the new one's thread.
    fn screw_long(
        &self,
        part: &str,
        stands: &Value,
        hole: &Value,
        item: &str,
        is: &str,
    ) -> Option<(f64, f64)> {
        let values = self.after.params().evaluate();
        let had = values
            .resolve(stands["length"].as_str()?, Dimension::LENGTH)
            .ok()?;
        let head = match stands["style"].as_str() {
            None | Some("socket_head") => Head::SocketHead,
            Some("button_head") => Head::ButtonHead,
            Some("countersunk") => Head::Countersunk,
            Some(_) => return None,
        };
        let tables = standard::builtin().ok()?;
        let sold = &tables.screw(head, is).ok()?.1.lengths_mm;
        let holes = self.new.mounting_holes();
        let deep = holes
            .iter()
            .filter(|h| h.thread == is && (item == HOLES || h.id == item))
            .filter_map(|h| h.depth_mm)
            .min_by(f64::total_cmp);
        let wall = wall_under(&self.after, part, stands, hole, &values);
        let most = deep.zip(wall).map(|(deep, wall)| deep + wall + SAME_MM);
        let fits = |long: &&f64| most.is_none_or(|most| **long <= most);
        if thread_of(stands).as_deref() == Some(is) && fits(&&had) {
            return None;
        }
        let near = |a: &&f64, b: &&f64| (**a - had).abs().total_cmp(&(**b - had).abs());
        // With none that fits, the shortest: the measurement says how much
        // too long that is.
        let long = *sold.iter().filter(fits).min_by(near).or(sold.first())?;
        ((long - had).abs() > SAME_MM).then_some((had, long))
    }

    /// The hole round the shaft of the old one lets that of the new one
    /// through.
    fn round_the_shaft(
        &mut self,
        part: &str,
        id: &str,
        hole: &Value,
        item: &str,
    ) -> Result<(), ToolError> {
        let known = shaft_for(&self.new).is_ok();
        let centred = |spec: &Spec| shaft_for(spec).is_ok_and(|x| x.abs() < SAME_MM);
        // Where the new one's is, nobody knows. A round body that turned
        // about its middle keeps its hole there.
        let to = match (item, known) {
            (SHAFT, false) if centred(&self.old) => Some(MIDDLE),
            (MIDDLE, true) if shaft_for(&self.old).is_err() => Some(SHAFT),
            _ => None,
        };
        if let Some(to) = to {
            let mut now = hole.clone();
            now["at"]["item"] = json!(to);
            self.put(part, id, now)?;
        }
        if hole["kind"] != "plain" {
            return Ok(());
        }
        let values = self.after.params().evaluate();
        let wide = hole["diameter"]
            .as_str()
            .map(|d| values.resolve(d, Dimension::LENGTH));
        let Some(Ok(wide)) = wide else {
            return Ok(());
        };
        // One too narrow for the old one's boss goes round the shaft alone,
        // such as one in a wall further out.
        let boss = self.old.boss.as_ref().map(|boss| boss.diameter_mm);
        let alone = boss.is_some_and(|boss| wide < boss - SAME_MM);
        let (was, is) = [&self.old, &self.new]
            .map(|spec| through(spec, alone))
            .into();
        let least = is.mm.map(|mm| mm + self.play());
        let needs = match (was.mm, is.mm) {
            (Some(old), Some(new)) if was.sure && is.sure && wide >= old - SAME_MM => {
                new + (wide - old)
            }
            _ => wide.max(least.unwrap_or(wide)),
        };
        if !is.sure {
            let what = is.missing;
            self.warnings
                .push(self.at(MEASURE, part, id).of(needs).saying(format!(
                    "nobody knows {what} of {}: the hole is {} wide until somebody measures it",
                    self.new.id,
                    mm(needs)
                )));
        }
        self.widen(part, id, needs - wide)
    }

    /// The play between a hole and what goes through it (mm), over both sides:
    /// twice the loose fit of what the project is made for, and never less
    /// than the ready-made mount has.
    fn play(&self) -> f64 {
        let target = self.after.default_target();
        let target = target.and_then(|name| crate::target::pinned(&self.after, name).ok());
        let loose = target.map(|target| target.fit_table.clearance_mm(FitClass::Loose));
        loose.map_or(LEAST_PLAY_MM, |loose| LEAST_PLAY_MM.max(2.0 * loose))
    }

    /// The length `source` of the feature `id` of `part` goes from `was` to
    /// `is` (mm) and stays tied to what it goes by. A parameter that nothing
    /// else uses takes the new number, and there is nothing left to do. Else
    /// the answer is what the feature's own field holds now.
    fn resized(
        &mut self,
        part: &str,
        id: &str,
        source: &str,
        (was, is): (f64, f64),
    ) -> Result<Option<Value>, ToolError> {
        if let Some(own) = self.after.params().source(source) {
            let users = crate::parameter::users(&self.after, source);
            let alone = users.features == [format!("{part}/{id}")]
                && users.parameters.is_empty()
                && users.elements.is_empty()
                && users.interfaces.is_empty();
            // One that follows from others keeps doing so.
            let is_number = acw_core::expr::parse(own).is_ok_and(|own| own.names().is_empty());
            if alone && is_number {
                self.apply(ChangeSet::default().set_parameter(source, &mm(is)))?;
                return Ok(None);
            }
        }
        let follows = acw_core::expr::parse(source).is_ok_and(|expr| !expr.names().is_empty());
        let now = if follows {
            let sign = if is < was { "-" } else { "+" };
            format!("({source}) {sign} {}", mm((is - was).abs()))
        } else {
            mm(is)
        };
        Ok(Some(json!({ "expr": now })))
    }

    /// Makes the plain hole `id` of `part` wider by `more` mm, or narrower.
    fn widen(&mut self, part: &str, id: &str, more: f64) -> Result<(), ToolError> {
        if more.abs() < SAME_MM {
            return Ok(());
        }
        let Some(hole) = feature(&self.after, part, id).cloned() else {
            return Ok(());
        };
        let Some(source) = hole["diameter"].as_str() else {
            return Ok(());
        };
        let values = self.after.params().evaluate();
        let wide = values
            .resolve(source, Dimension::LENGTH)
            .map_err(|err| ToolError::invalid_value("component", &err))?;
        let source = source.to_string();
        let Some(value) = self.resized(part, id, &source, (wide, wide + more))? else {
            return Ok(());
        };
        let set = Map::from_iter([("diameter_mm".to_string(), value)]);
        let hole = apply_set(part, &hole, &set)?;
        self.put(part, id, hole)
    }
}

/// What of a component goes through the hole round its shaft.
struct Through {
    /// How wide it is, as far as anybody knows.
    mm: Option<f64>,
    /// Whether nothing wider may be there.
    sure: bool,
    missing: &'static str,
}

/// `alone`: the shaft goes through and the boss does not.
fn through(spec: &Spec, alone: bool) -> Through {
    let unknown = |feature: Feature| spec.unknown.contains(&feature);
    let boss = spec.boss.as_ref().filter(|_| !alone);
    let boss = boss.map(|boss| boss.diameter_mm);
    // A shaft out of the far end does not go through the mount.
    let shaft = spec.shaft.as_ref().filter(|s| s.side != ShaftSide::Away);
    let shaft = shaft.map(|shaft| shaft.diameter_mm);
    let mm = boss
        .into_iter()
        .chain(shaft)
        .chain(acw_core::component::shaft_wide(spec))
        .reduce(f64::max);
    let (no_boss, no_shaft) = (!alone && unknown(Feature::Boss), unknown(Feature::Shaft));
    Through {
        mm,
        sure: mm.is_some() && !no_boss && (!no_shaft || boss.is_some()),
        missing: match (no_boss, no_shaft) {
            (true, true) => "the shaft and the boss round it",
            (true, false) => "the boss round the shaft",
            _ => "the shaft",
        },
    }
}

/// The screw's width that a thread is named by.
fn thread_mm(thread: &str) -> Option<f64> {
    Some(standard::builtin().ok()?.thread(thread).ok()?.1.d_mm)
}

/// The thread of a hole or a standard part with a size, such as `M3` for an
/// insert `M3x5.7`.
fn thread_of(feature: &Value) -> Option<String> {
    let thread = feature["size"].as_str()?.split('x').next()?;
    (!thread.is_empty()).then(|| thread.to_string())
}

/// The size of a hole or a standard part for the thread `thread`: an insert's
/// is the one its thread alone stands for.
fn sized(insert: bool, thread: &str) -> String {
    let named = || Some(standard::builtin().ok()?.insert(thread).ok()?.0.to_string());
    let insert = insert.then(named).flatten();
    insert.unwrap_or_else(|| thread.to_string())
}

/// How thick the part is under the heads of the screws `stands` in `hole`,
/// where the numbers alone say it: both go by the ends of one extrusion.
fn wall_under(
    state: &ProjectState,
    part: &str,
    stands: &Value,
    hole: &Value,
    values: &acw_core::Evaluation,
) -> Option<f64> {
    let block = |on: &Value| {
        let (feature, side) = on["face"].as_str()?.rsplit_once('.')?;
        ["start", "end"]
            .contains(&side)
            .then(|| feature.to_string())
    };
    let (rests, starts) = (block(&stands["on"])?, block(&hole["on"])?);
    if rests != starts || !stands["offset"].is_null() || stands["reverse"] == true {
        return None;
    }
    let block = feature(state, part, &rests).filter(|f| f["type"] == "extrude")?;
    values
        .resolve(block["distance"].as_str()?, Dimension::LENGTH)
        .ok()
}

/// What `after` has otherwise than `alone`, the project with the new component
/// and nothing that follows, a line each.
fn followed(alone: &ProjectState, after: &ProjectState) -> Vec<String> {
    let mut lines = Vec::new();
    let values = [alone, after].map(|state| state.params().evaluate());
    let names: BTreeSet<&String> = values.iter().flat_map(|all| all.values.keys()).collect();
    for name in names {
        let [was, is] = [0, 1].map(|at| {
            let value = values[at].value(name)?;
            Some(match value.dimension {
                Dimension::LENGTH => mm(value.value),
                _ => plain(value.value),
            })
        });
        if was != is {
            let said = |text: Option<String>| text.unwrap_or_else(|| "none".into());
            lines.push(format!("{name}: {} to {}", said(was), said(is)));
        }
    }
    for part in after.part_ids() {
        // A mirror image and a piece have what their original has.
        for now in pieces::own(after, part) {
            let Some(id) = now["id"].as_str() else {
                continue;
            };
            match feature(alone, part, id) {
                None => lines.push(format!("{part}/{id}: new")),
                Some(was) if was != now => {
                    lines.push(format!("{part}/{id}: {}", differs(was, now)))
                }
                Some(_) => {}
            }
        }
        for was in pieces::own(alone, part) {
            if let Some(id) = was["id"].as_str()
                && feature(after, part, id).is_none()
            {
                lines.push(format!("{part}/{id}: gone"));
            }
        }
    }
    lines
}

/// The fields a feature has otherwise, as its add tool names them.
fn differs(was: &Value, now: &Value) -> String {
    let mut said = Vec::new();
    fields(&to_input(was), &to_input(now), "", &mut said);
    said.join(", ")
}

/// Adds to `said` each field of `was` and `now` that is not the same in both,
/// one within another by its path, as in `at.item shaft to middle`.
fn fields(was: &Value, now: &Value, path: &str, said: &mut Vec<String>) {
    if was == now {
        return;
    }
    let text = |value: &Value| match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.as_f64().map_or_else(|| number.to_string(), plain),
        other => other.to_string(),
    };
    match (was, now) {
        (Value::Object(was), Value::Object(now)) => {
            let names: BTreeSet<&String> = was.keys().chain(now.keys()).collect();
            for name in names {
                let [was, now] = [was, now].map(|of| of.get(name).unwrap_or(&Value::Null));
                let dot = if path.is_empty() { "" } else { "." };
                fields(was, now, &format!("{path}{dot}{name}"), said);
            }
        }
        (Value::Array(_), _) | (_, Value::Array(_)) => said.push(format!("{path} changed")),
        (was, now) => said.push(format!("{path} {} to {}", text(was), text(now))),
    }
}

/// A length for an expression and a sentence alike.
fn mm(length: f64) -> String {
    format!("{} mm", plain(length))
}

/// What of the project no longer fits the component that took a place at
/// `at` between `before` and `after`, each once. One that took new sizes did
/// so in every part that holds it.
pub(crate) fn misfits(
    before: &ProjectState,
    after: &ProjectState,
    at: &SwapAt,
    gate: &mut Gate,
) -> Vec<Warning> {
    let mut found = misfits_at(before, after, at, gate);
    if at.was == at.is {
        for (part, feature) in holding(after, &at.is, (&at.part, &at.feature)) {
            let at = SwapAt {
                part,
                feature,
                ..at.clone()
            };
            for one in misfits_at(before, after, &at, gate) {
                if !found.contains(&one) {
                    found.push(one);
                }
            }
        }
    }
    found
}

/// As [`misfits`], for the one place `at`. What was wrong with the old one in
/// the same way is left out.
fn misfits_at(
    before: &ProjectState,
    after: &ProjectState,
    at: &SwapAt,
    gate: &mut Gate,
) -> Vec<Warning> {
    let mut found = Vec::new();
    let about = |code: &str| Warning::new(code).in_part(&at.part).at_feature(&at.feature);
    let (Some((_, old, new)), Some(now)) = (
        swapped(before, after, &at.part),
        feature(after, &at.part, &at.feature),
    ) else {
        return found;
    };
    if now["suppressed"] == true {
        return found;
    }
    let unchecked = |why: String, found: &mut Vec<Warning>| {
        found.push(about(UNCHECKED).saying(why));
    };
    // How it is held: in its own part, or by those beside each of its places.
    let mut held: [Vec<Held>; 2] = Default::default();
    let places: Vec<&str> = after
        .placements()
        .filter(|(_, held)| held.part == at.part)
        .map(|(place, _)| place)
        .collect();
    let mut looks: Vec<[Result<Held, ToolError>; 2]> = Vec::new();
    if let Some(alone) = carried::carried(after, &at.part) {
        for place in &places {
            let is = mounting::held_there(place, alone, after, gate);
            let was = match carried::carried(before, &at.part) {
                Some(was) => mounting::held_there(place, was, before, gate),
                None => Ok(Held::default()),
            };
            looks.push([was, is]);
        }
    } else {
        let was = mounting::held_in(&at.part, &at.feature, &old.id, before, gate);
        let is = mounting::held_in(&at.part, &at.feature, &new.id, after, gate);
        looks.push([was, is]);
    }
    for [was, is] in looks {
        match is {
            Ok(is) => {
                let was = was.unwrap_or_default();
                let new = is.wrong.iter().filter(|one| !was.wrong.contains(one));
                found.extend(new.map(|one| wrong(one, &about)));
                held[0].push(was);
                held[1].push(is);
            }
            Err(err) => unchecked(err.message.clone(), &mut found),
        }
    }
    let was = beside(before, at, &old, &held[0]);
    for ((part, id), left) in beside(after, at, &new, &held[1]) {
        let Some(least) = Gate::least_wall_mm(after, &part) else {
            continue;
        };
        let had = was.get(&(part.clone(), id.clone())).copied();
        if left >= least - TOUCHES_MM || had.is_some_and(|had| left >= had - TOUCHES_MM) {
            continue;
        }
        let warning = Warning::new(EDGE).in_part(part).at_feature(&id).of(left);
        let said = mm(warning.mm.unwrap_or(left));
        found.push(warning.saying(format!(
            "{id} stands too close to an edge or to another hole: {said} of the part are left \
             beside it, and a wall needs {}",
            mm(least)
        )));
    }
    let was = too_long(before, at, &old, &held[0]);
    for ((part, id), more) in too_long(after, at, &new, &held[1]) {
        let had = was.get(&(part.clone(), id.clone())).copied().unwrap_or(0.0);
        if more <= had + TOUCHES_MM {
            continue;
        }
        let warning = Warning::new(SCREW_LONG)
            .in_part(part)
            .at_feature(&id)
            .of(more);
        let by = mm(warning.mm.unwrap_or(more));
        found.push(warning.saying(format!(
            "the screws {id} are {by} too long: they end on the ground of the threads of {}",
            new.id
        )));
    }
    if let Some(short) = shaft(&old, &new, &held[1]) {
        found.push(about(SHAFT_SHORT).of(short.0).saying(short.1));
    }
    if places.is_empty() {
        return found;
    }
    // What it meets, and what lies in the spaces it keeps free.
    let places: BTreeSet<String> = places.into_iter().map(str::to_string).collect();
    let is = gate.collisions(after, after.clearance_mm(), Some(&places), true);
    let was = if is.findings.is_empty() && is.not_compared.is_empty() {
        None
    } else {
        Some(gate.collisions(before, after.clearance_mm(), Some(&places), true))
    };
    let known = |now: &Collision| {
        let was = was.iter().flat_map(|was| &was.findings);
        was.into_iter()
            .any(|was| crate::collisions::no_worse(now, was))
    };
    for hit in is.findings.iter().filter(|hit| !known(hit)) {
        // How much of its own part is in its way is measured above.
        let own = hit.a.place == hit.b.place && !matches!(hit.how, Meets::KeepOut { .. });
        let its = |side: &crate::geometry::Side| {
            side.part == at.part && side.item.as_deref() == Some(at.feature.as_str())
        };
        if own && (its(&hit.a) || its(&hit.b)) {
            continue;
        }
        // Two things that only come too close do not go into each other.
        let (code, deep) = match &hit.how {
            Meets::Overlap { deep_mm, .. } => (HITS, Some(*deep_mm)),
            Meets::Close { .. } => (HITS, None),
            Meets::KeepOut { deep_mm, .. } => (KEEPS_FREE, Some(*deep_mm)),
        };
        let other = if its(&hit.a) { &hit.b } else { &hit.a };
        let named = match &other.item {
            Some(item) if *item != other.part => format!("{}/{item}", other.place),
            _ => other.place.clone(),
        };
        let mut warning = about(code)
            .at_reference(named)
            .saying(crate::collisions::sentence(hit));
        if let Some(deep) = deep {
            warning = warning.of(deep);
        }
        found.push(warning);
    }
    let not_known = |one: &&crate::geometry::NotCompared| {
        was.as_ref()
            .is_none_or(|was| !was.not_compared.contains(one))
    };
    if let Some(one) = is.not_compared.iter().find(not_known) {
        let which = one.places.join(" and ");
        unchecked(
            format!("{which} could not be compared: {}", one.message),
            &mut found,
        );
    }
    // Whether it fits the space it stands in.
    let was = crate::spaces::no_room(gate, before);
    for one in crate::spaces::no_room(gate, after) {
        if one.part == at.part && !was.iter().any(|was| crate::spaces::no_worse(&one, was)) {
            let long = one.misfit.too_long.iter().map(|l| l.needs_mm - l.has_mm);
            let mut warning = about(NO_ROOM)
                .at_reference(&one.space)
                .saying(crate::spaces::sentence(&one));
            warning.mm = long.reduce(f64::max);
            found.push(warning);
        }
    }
    found
}

/// One reason why it is not held, as a warning.
fn wrong(one: &Wrong, about: &dyn Fn(&str) -> Warning) -> Warning {
    let warning = match one {
        Wrong::HoleOff { hole, mm, .. } => about(HOLE_OFF).at_reference(hole).of(*mm),
        Wrong::HoleShallow { hole, mm, .. } => about(HOLE_SHALLOW).at_reference(hole).of(*mm),
        Wrong::HoleNarrow { hole, mm, .. } => about(HOLE_NARROW).at_reference(hole).of(*mm),
        Wrong::OneScrew { hole, .. } => about(ONE_SCREW).at_reference(hole),
        Wrong::NoScrew { .. } => about(NO_SCREW),
        Wrong::InTheWay { piece, .. } => about(IN_THE_WAY).at_reference(*piece),
        Wrong::Tight { piece, mm } => about(TIGHT).at_reference(*piece).of(*mm),
        Wrong::Unknown(_) => about(UNCHECKED),
    };
    warning.saying(one.to_string())
}

/// A hole made for the component `at`: the part it is in, that part's
/// features and the hole itself.
type Drilled<'s> = (&'s str, &'s [Value], &'s Value);

/// Every hole at the component `at`, in its own part and in those beside it.
fn drilled<'s>(state: &'s ProjectState, at: &SwapAt) -> Vec<Drilled<'s>> {
    let is_there = |place: &str| {
        let held = state.placement(place);
        held.is_some_and(|held| held.part == at.part)
    };
    let mut found = Vec::new();
    for part in state.part_ids() {
        // A mirror image and a piece have those of their original.
        let all = pieces::own(state, part);
        let on = all.iter().filter(|hole| {
            let own = part == at.part && hole["at"]["component"] == at.feature.as_str();
            let beside = hole["at"]["placed"].as_str().is_some_and(is_there);
            hole["type"] == "hole" && hole["suppressed"] != true && (own || beside)
        });
        found.extend(on.map(|hole| (part, all, hole)));
    }
    found
}

/// The mounting holes of `spec` that `hole` is drilled at, for screws of
/// `thread` where that is given.
fn drilled_at<'h>(
    holes: &'h [MountingHole],
    hole: &Value,
    thread: Option<&str>,
) -> impl Iterator<Item = &'h MountingHole> {
    let item = hole["at"]["item"].as_str().unwrap_or_default().to_string();
    let thread = thread.map(str::to_string);
    holes.iter().filter(move |one| {
        thread.as_ref().is_none_or(|thread| *thread == one.thread)
            && (item == HOLES || one.id == item)
    })
}

/// How much too long each screw at the component `at` is for its threads: past
/// the ground of the thread, by the screw's part and its own id.
fn too_long(
    state: &ProjectState,
    at: &SwapAt,
    spec: &Spec,
    held: &[Held],
) -> BTreeMap<(String, String), f64> {
    let holes = spec.mounting_holes();
    let values = state.params().evaluate();
    let mut found = BTreeMap::new();
    for (part, all, hole) in drilled(state, at) {
        for screw in all.iter().filter(|f| f["at"]["hole"] == hole["id"]) {
            let of = |field: &str| {
                let text = screw[field].as_str()?;
                values.resolve(text, Dimension::LENGTH).ok()
            };
            let (Some(long), Some(id)) = (of("length"), screw["id"].as_str()) else {
                continue;
            };
            let goes_in = long - of("offset").unwrap_or(0.0);
            let ends = drilled_at(&holes, hole, screw["size"].as_str()).filter_map(|h| {
                let thick = held.iter().find_map(|held| held.at.under_mm.get(&h.id))?;
                Some(goes_in - thick - h.depth_mm?)
            });
            if let Some(more) = ends.reduce(f64::max).filter(|more| *more > TOUCHES_MM) {
                found.insert((part.to_string(), id.to_string()), more);
            }
        }
    }
    found
}

/// How much of its part is left beside each hole at the component `at`, where
/// that is least, by the hole's part and its own id.
fn beside(
    state: &ProjectState,
    at: &SwapAt,
    spec: &Spec,
    held: &[Held],
) -> BTreeMap<(String, String), f64> {
    let holes = spec.mounting_holes();
    let mut found = BTreeMap::new();
    for (part, _, hole) in drilled(state, at) {
        let size = hole["size"]
            .as_str()
            .and_then(|size| size.split('x').next());
        // One that is not there broke out of the part, or lies beside it.
        let left = drilled_at(&holes, hole, size)
            .filter_map(|h| held.iter().find_map(|held| held.at.left_mm.get(&h.id)))
            .map(|left| left.unwrap_or(0.0))
            .reduce(f64::min);
        if let (Some(left), Some(id)) = (left, hole["id"].as_str()) {
            found.insert((part.to_string(), id.to_string()), left);
        }
    }
    found
}

/// By how much the new one's shaft is shorter, and what to know of it.
fn shaft(old: &Spec, new: &Spec, held: &[Held]) -> Option<(f64, String)> {
    let (was, is) = (old.shaft.as_ref()?, new.shaft.as_ref()?);
    let shorter = was.length_mm - is.length_mm;
    if was.side != is.side || shorter <= SHAFT_MM {
        return None;
    }
    let thick = held
        .iter()
        .flat_map(|held| held.at.under_mm.values())
        .copied()
        .max_by(f64::total_cmp)
        .filter(|_| is.side != ShaftSide::Away);
    let out = thick.map(|thick| is.length_mm - thick);
    let id = &new.id;
    let shorter_by = mm((shorter * 100.0).round() / 100.0);
    Some((
        shorter,
        match out {
            Some(out) if out <= 0.0 => format!(
                "the shaft of {id} is {shorter_by} shorter and ends in the part: nothing can sit \
                 on it"
            ),
            Some(out) => format!(
                "the shaft of {id} is {shorter_by} shorter and stands {} out of the part: check \
                 what sits on it",
                mm((out * 100.0).round() / 100.0)
            ),
            None => {
                format!("the shaft of {id} is {shorter_by} shorter: check what sits on it")
            }
        },
    ))
}

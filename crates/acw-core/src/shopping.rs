//! What the whole project needs, counted from its parts: how many pieces of
//! each part, and which screws, nuts, inserts, bearings, shafts and
//! components (F-706, AC-09; architecture, "Shopping list").
//!
//! It is read from the feature graphs, not from a rebuild, as the lists of
//! [`crate::gist`] are, and nothing of it is stored: it follows every edit
//! and every undo.
//!
//! **A bought part counts for what is to be bought**, whether or not it
//! stands in the model. A hole for a heat insert, a nut's pocket and a
//! bearing's seat are each made for one standard part, so each asks for
//! one. Where that part stands in the hole too, it counts once.
//!
//! **A screw counts by the thread it ends in**: a heat insert, a nut, a
//! printed thread, or a threaded hole of a component. So a screw through
//! three parts counts once. A thread that no screw of the model is there
//! for asks for a screw whose length nobody chose yet. The screws of a
//! flange ([`add_joint`](acw_rules::split)) have the length its lugs give.
//!
//! **A part that the user marked as bought** ([`ProjectState::is_bought`])
//! is on the list itself, by its name, as often as the project holds it.
//! What stands in it is on the list beside it, such as the ball joints at the
//! ends of a steel rod.
//!
//! **A clearance hole asks for nothing by itself.** The screw in it may be
//! counted at its thread, or its thread may be missing. [`Needed::passing`]
//! names the threads with more clearance holes than screws, so a person can
//! look.

use std::collections::{BTreeMap, HashMap};

use acw_rules::joint::{DovetailEnd, PinEnd};
use acw_rules::split::{Shape as SplitShape, kind::flange_screw_mm};
use acw_rules::standard::builtin;
use serde::Serialize;

use crate::display;
use crate::gist::{self, Bought, Graph, Holder, Item, Put};
use crate::graph::{Feature, HoleKind, StandardKind};
use crate::params::Evaluation;
use crate::state::ProjectState;

/// What is to be bought.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Needed {
    /// Each kind once, in the order of [`gist::bought`]. A screw whose
    /// length nobody chose has none; its [`Bought::at`] names the threads
    /// of its size.
    pub items: Vec<Bought>,
    /// The threads with more clearance holes than screws, thinnest first.
    pub passing: Vec<Passing>,
}

/// The clearance holes for one thread, where there are more of them than
/// screws in the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Passing {
    /// Such as `M3`.
    pub thread: String,
    pub holes: u32,
    /// The screws of that thread in the list, of every length and head.
    pub screws: u32,
    /// The features that make the holes.
    pub at: Vec<Holder>,
}

/// How many pieces of each part the project holds: one for each place it
/// stands at (F-111), and one while it has none. The loose pin and the
/// bow-tie key of a joint (F-507) are made at least as often as the joint
/// has holes or slots for them, however many of them stand somewhere. A piece
/// of a split part stands nowhere itself: there are as many of it as of the
/// whole part (F-803).
pub fn pieces(state: &ProjectState, values: &Evaluation) -> BTreeMap<String, u32> {
    let mut stands: BTreeMap<String, u32> = BTreeMap::new();
    for (_, placement) in state.placements() {
        *stands.entry(placement.part.clone()).or_default() += 1;
    }
    for piece in state.part_ids() {
        let whole = crate::pieces::whole(state, piece);
        if let Some(places) = whole.and_then(|whole| stands.get(whole).copied()) {
            stands.insert(piece.to_string(), places);
        }
    }
    let mut pieces = BTreeMap::new();
    for part in state.part_ids() {
        let places = stands.get(part).copied().unwrap_or(1);
        let count = loose(state, part, values, &stands).unwrap_or(1);
        pieces.insert(part.to_string(), places.max(count));
    }
    pieces
}

/// How many pieces the joint that `part` was made for takes. `None` for a
/// part no joint made. `add_joint` calls the part after the joint, `<id>_pin`
/// or `<id>_key`, and the features of the first piece `<id>_holes_a`, and
/// `<id>_slot_a1` and so on; an id never changes (D-03).
fn loose(
    state: &ProjectState,
    part: &str,
    values: &Evaluation,
    stands: &BTreeMap<String, u32>,
) -> Option<u32> {
    let (joint, pin) = match (part.strip_suffix("_pin"), part.strip_suffix("_key")) {
        (Some(joint), _) => (joint, true),
        (_, Some(joint)) => (joint, false),
        _ => return None,
    };
    let holes = format!("{joint}_holes_a");
    let slots = format!("{joint}_slot_a");
    let mut count = 0u32;
    for piece in state.part_ids().filter(|piece| *piece != part) {
        let graph = Graph::of(state, piece, values);
        let mut own = 0u32;
        for feature in graph.features.iter().flatten() {
            let id = feature.common().id;
            if feature.common().suppressed {
                continue;
            }
            own += match feature {
                Feature::AlignmentPin(f) if pin && f.end == PinEnd::Hole && id == holes => {
                    graph.at(&f.at).unwrap_or(1)
                }
                Feature::Dovetail(f) if !pin && f.end == DovetailEnd::Slot => {
                    let number = id.strip_prefix(&slots).unwrap_or_default();
                    u32::from(!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
                }
                _ => 0,
            };
        }
        count = count.saturating_add(own.saturating_mul(stands.get(piece).copied().unwrap_or(1)));
    }
    (count > 0).then_some(count)
}

/// What the project needs besides its printed parts. A suppressed feature
/// needs nothing.
pub fn needed(state: &ProjectState, values: &Evaluation) -> Needed {
    let pieces = pieces(state, values);
    let mut items: Vec<Bought> = Vec::new();
    // By thread, such as `M3`: where a screw ends, where one goes through.
    let mut ends: BTreeMap<String, Vec<Holder>> = BTreeMap::new();
    let mut through: BTreeMap<String, Vec<Holder>> = BTreeMap::new();
    let mut names = display::of_parts(state);
    for part in state.part_ids() {
        let times = pieces.get(part).copied().unwrap_or(1);
        if state.is_bought(part) {
            items.push(Bought {
                item: Item::part(part, names.remove(part).unwrap_or_default()),
                count: times,
                // It is the part itself, and no feature asks for it.
                at: Vec::new(),
            });
        }
        for Want {
            feature,
            what,
            count,
        } in of_part(&Graph::of(state, part, values))
        {
            if taken(state, part, &feature) {
                continue;
            }
            let holder = Holder {
                part: part.to_string(),
                feature,
                count: count.saturating_mul(times),
            };
            match what {
                What::Item(item) => {
                    if let Some(thread) = thread_in(&item) {
                        ends.entry(thread).or_default().push(holder.clone());
                    }
                    gist::add(&mut items, item, holder);
                }
                What::End(thread) => ends.entry(thread).or_default().push(holder),
                What::Through(thread) => through.entry(thread).or_default().push(holder),
            }
        }
    }
    let sum = |at: &[Holder]| at.iter().fold(0u32, |sum, h| sum.saturating_add(h.count));
    let mut screws: BTreeMap<String, u32> = BTreeMap::new();
    for known in items.iter().filter(|b| b.item.kind == SCREW) {
        let count = screws
            .entry(known.item.size.clone().unwrap_or_default())
            .or_default();
        *count = count.saturating_add(known.count);
    }
    for (thread, at) in ends {
        let known = screws.entry(thread.clone()).or_default();
        let open = sum(&at).saturating_sub(*known);
        if open > 0 {
            *known = known.saturating_add(open);
            let item = Item::standard(StandardKind::Screw, None, &thread, None);
            match items.iter_mut().find(|b| b.item == item) {
                // A placed screw whose length does not evaluate.
                Some(same) => {
                    same.count = same.count.saturating_add(open);
                    same.at.extend(at);
                }
                None => items.push(Bought {
                    item,
                    count: open,
                    at,
                }),
            }
        }
    }
    gist::sort(&mut items);
    let mut passing: Vec<Passing> = through
        .into_iter()
        .map(|(thread, at)| Passing {
            holes: sum(&at),
            screws: screws.get(&thread).copied().unwrap_or_default(),
            thread,
            at,
        })
        .filter(|passing| passing.holes > passing.screws)
        .collect();
    passing.sort_by(|a, b| width(&a.thread).total_cmp(&width(&b.thread)));
    Needed { items, passing }
}

/// Whether a piece of a split part takes `feature` from the whole part, which
/// says already what it asks for (F-803).
pub(crate) fn taken(state: &ProjectState, part: &str, feature: &str) -> bool {
    crate::pieces::whole(state, part).is_some()
        && !(crate::pieces::own(state, part).iter()).any(|own| own["id"] == feature)
}

const SCREW: &str = "screw";

/// The number in a thread's name, so that M10 comes after M3.
fn width(thread: &str) -> f64 {
    thread.trim_start_matches('M').parse().unwrap_or(f64::MAX)
}

/// The thread `size` of a hole, as the tables write it and as a screw's
/// [`Item`] names it: a hole may hold `m3` for `M3`.
fn thread(size: &str) -> String {
    let tables = builtin().ok();
    let known = tables.and_then(|tables| tables.thread(size).ok());
    known.map_or(size, |(name, _)| name).to_string()
}

/// The thread a screw ends in when it goes into `item`.
fn thread_in(item: &Item) -> Option<String> {
    let size = item.size.as_deref()?;
    match item.kind {
        "nut" => Some(size.to_string()),
        "heat_insert" => {
            let (_, insert) = builtin().ok()?.insert(size).ok()?;
            Some(insert.thread.clone())
        }
        _ => None,
    }
}

/// What one feature asks for.
struct Want {
    feature: String,
    what: What,
    count: u32,
}

enum What {
    /// Something to buy.
    Item(Item),
    /// A thread that is there already, for a screw.
    End(String),
    /// Clearance holes for a thread.
    Through(String),
}

/// What the features of one part ask for, in one piece of it.
fn of_part(graph: &Graph<'_>) -> Vec<Want> {
    let placed = graph.placed();
    // What stands in a hole, by the hole and the kind; and what stands
    // elsewhere, which may still be meant for a hole of its size.
    let mut inside: HashMap<(&str, &str), u32> = HashMap::new();
    let mut beside: Vec<(&Item, u32)> = Vec::new();
    for one in &placed {
        if let Put::Bought { item, hole } = &one.put {
            match hole {
                Some(hole) => *inside.entry((hole, item.kind)).or_default() += one.count,
                None => beside.push((item, one.count)),
            }
        }
    }
    let mut wants = Vec::new();
    for one in &placed {
        let mut want = |what, count: u32| {
            if count > 0 {
                let feature = one.feature.clone();
                wants.push(Want {
                    feature,
                    what,
                    count,
                });
            }
        };
        let (kind, size, into_component) = match &one.put {
            Put::Bought { item, .. } => {
                want(What::Item(item.clone()), one.count);
                continue;
            }
            Put::Holes {
                kind,
                size,
                into_component,
            } => (*kind, size, *into_component),
        };
        let made_for = match kind {
            HoleKind::HeatInsert => StandardKind::HeatInsert,
            HoleKind::CaptiveNut => StandardKind::Nut,
            HoleKind::BearingSeat => StandardKind::Bearing,
            HoleKind::Tapped => {
                want(What::End(thread(size)), one.count);
                continue;
            }
            HoleKind::Clearance => {
                want(What::Through(thread(size)), one.count);
                if into_component {
                    want(What::End(thread(size)), one.count);
                }
                if let Some((lugs, length)) = flange(graph, &one.feature) {
                    let there = inside.get(&(one.feature.as_str(), SCREW));
                    let item = Item::standard(StandardKind::Screw, None, size, Some(length));
                    let count = one.count.saturating_sub(there.copied().unwrap_or_default());
                    if count > 0 {
                        wants.push(Want {
                            feature: lugs,
                            what: What::Item(item),
                            count,
                        });
                    }
                }
                continue;
            }
            HoleKind::Plain => continue,
        };
        let item = Item::standard(made_for, None, size, None);
        let there = inside.get(&(one.feature.as_str(), item.kind));
        let mut open = one.count.saturating_sub(there.copied().unwrap_or_default());
        for (other, count) in &mut beside {
            if **other == item {
                let taken = open.min(*count);
                open -= taken;
                *count -= taken;
            }
        }
        want(What::Item(item), open);
    }
    wants
}

/// The lugs of a screw flange (F-507) whose screws go through the holes
/// `holes`, by their feature's id, and the length those screws have.
fn flange(graph: &Graph<'_>, holes: &str) -> Option<(String, f64)> {
    let lugs = format!("{}_head_lugs", holes.strip_suffix("_screw_holes")?);
    let Feature::SplitJoint(lug) = graph.feature(&lugs)? else {
        return None;
    };
    let Feature::Hole(hole) = graph.feature(holes)? else {
        return None;
    };
    if lug.shape != SplitShape::Lug || lug.suppressed {
        return None;
    }
    let thick = graph.length(lug.depth.as_deref()?)?;
    let length = flange_screw_mm(hole.size.as_deref()?, builtin().ok()?, thick).ok()?;
    Some((lugs, length))
}

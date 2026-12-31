//! The layout a project started from (F-413; architecture, "Layouts to start
//! from"): the places its bought components go, and the rules that hold it
//! together, such as "the pinion meshes with the spur gear".
//!
//! The rest of a layout is an ordinary project: its sizes are parameters, its
//! planes, axes and spaces are the skeleton, and its open questions are the
//! project plan. [`Layout`] is what no other file of a project holds, and
//! `layout.json` keeps it.
//!
//! **A slot** says where one component goes, by the name of its place. It is
//! filled while a component stands at that place ([`Slot::holds`]), or while a
//! part that was made for one brings it along to there ([`Layout::brings`]),
//! as a housing does its differential. While such a part stands beside the
//! slot instead, the slot says so ([`Layout::beside`]), and so does one whose
//! own component was moved away from its place ([`Layout::moved`]).
//!
//! **A parameter can be a size of what is in a slot** ([`SlotSize`]), such as
//! how wide the tyres are. `acw_tools::slots` sets it again when another
//! component comes there, or the same one with sizes the user has measured.
//!
//! **A rule is checked, not believed.** Its text is for the user and the
//! model. What holds it are its [`Check`]s, over the parameters and the
//! skeleton as they are. So a rule holds at every wheelbase, or says what is
//! wrong at this one ([`Layout::misses`]). A rule the user let go of stays,
//! with the reason, and holds nothing any more.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use acw_rules::component::{Category, Shape};
use acw_rules::gear::{self, GearSpec};
use serde::{Deserialize, Serialize};

use crate::assembly::{Apart, Mount, Placement, Pose, about, product, standing, transposed};
use crate::carried::{self, Brought};
use crate::component;
use crate::display;
use crate::error::Error;
use crate::graph::{BaseAxis, Quantity};
use crate::names::{is_identifier, part_id_problem};
use crate::params::Evaluation;
use crate::skeleton::{Element, Frame, FrameKind};
use crate::state::ProjectState;
use crate::units::Dimension;

/// The schema version of `layout.json` this module reads and writes.
pub const SCHEMA_VERSION: u32 = 1;

/// The most slots, rules and sources a layout has. A car takes about ten of
/// each.
pub const MAX_ENTRIES: usize = 50;

/// The most parameters that are a size of what is in a slot. A component has
/// about four.
const MAX_SIZES: usize = 4 * MAX_ENTRIES;

/// The most characters of a rule, and of the reason it was let go of.
pub const MAX_TEXT_CHARS: usize = 300;

/// How far past a bound a size may lie, in mm: rounding, and nothing anyone
/// can build.
const SLACK_MM: f64 = 1e-6;

/// How far the cosine between two axes may be from 1 where they go the same
/// way: rounding.
const SAME_WAY: f64 = 1e-9;

/// The layout as `layout.json` holds it. A project without one has an empty
/// one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    /// Which of the app's layouts it was, such as `rc_car`.
    pub id: String,
    /// What that one is called.
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<Slot>,
    /// The parameters that are a size of what is in a slot, by their names.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sizes: BTreeMap<String, SlotSize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<Rule>,
    /// Where its proportions were published.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<Published>,
}

/// Where a bought component goes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slot {
    /// The id of the place, and of the part the component becomes.
    pub id: String,
    /// What goes there, in the language the user chose.
    pub name: String,
    /// What goes there: a component of any of these kinds.
    pub kinds: Vec<Category>,
    /// The component of the library that suits it, by its id. The layout's
    /// sizes start from this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed: Option<String>,
    /// The place. Its part is the slot's id.
    pub place: Placement,
    /// How far apart the two ends of the component are there, for one that can
    /// be pushed together, such as a shock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<Quantity>,
    /// The part that is to hold it, which may not exist yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held_by: Option<String>,
}

/// A parameter that is one size of the component in a slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlotSize {
    /// The slot. Those that propose the same component as this one take one
    /// kind, such as the four wheels of a car, and any of them can say it.
    pub slot: String,
    /// Which size, as a layout's file names it, such as `diameter`.
    pub size: String,
    /// What the app wrote into the parameter. One that says something else
    /// was set by hand, and stays.
    pub value: Quantity,
    /// The component it was taken from, as the parameter's reason calls it.
    pub of: String,
}

/// What the layout relies on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    /// The rule in a sentence, in the language the user chose.
    pub text: String,
    /// It is kept while every one of these holds.
    pub checks: Vec<Check>,
    /// Why the user let go of it, once they have. It is checked no more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<String>,
}

/// Where a proportion was published.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Published {
    pub title: String,
    pub url: String,
}

/// One thing that can be measured. A bound that is absent asks for nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Check {
    /// A length, worked out from the parameters.
    Size {
        value: Quantity,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        least: Option<Quantity>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        most: Option<Quantity>,
    },
    /// How far `to` lies past `from` along an axis of the project, both
    /// elements of the skeleton. For a space it counts from the side that is
    /// nearer to the other one.
    Apart {
        from: String,
        to: String,
        along: BaseAxis,
        /// From middle to middle instead.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        middles: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        least: Option<Quantity>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        most: Option<Quantity>,
    },
    /// Two gears with these teeth run evenly on two axes of the skeleton
    /// (F-410).
    Mesh {
        /// The axis the pinion turns on.
        pinion_on: String,
        /// The axis the gear it drives turns on.
        gear_on: String,
        module: Quantity,
        pinion_teeth: Quantity,
        gear_teeth: Quantity,
    },
    /// The component of a slot, once it has one, stands on what the slot
    /// names, held the same way
    /// ([`stands_as`](crate::assembly::Mount::stands_as)), and is as long as
    /// the slot says.
    Stands {
        slot: String,
        /// How far along its axis it may stand from there. Without it, as far
        /// as it likes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slide: Option<Quantity>,
        /// How much further its two ends have to go apart and together from
        /// there, for one that moves as a shock does.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        travel: Option<Quantity>,
    },
}

/// Why a check does not hold.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum Miss {
    /// The length is out of its bounds, in mm.
    Out {
        is_mm: f64,
        #[serde(skip_serializing_if = "Option::is_none")]
        least_mm: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        most_mm: Option<f64>,
    },
    /// The component of the slot stands on something else, or beside its place.
    Elsewhere { slot: String },
    /// Something the check reads is gone or has no value: the sentence says
    /// what.
    Unreadable { message: String },
}

/// Why a component is not in the place that a slot has for it: one that a
/// part holds, which does not fill the slot then, or one that was put into
/// the slot by itself and moved since.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum Beside {
    /// It stands this far beside the slot's place, in mm.
    Off {
        off_mm: f64,
        /// The way there along the project's axes, for who moves it back.
        #[serde(skip)]
        by_mm: [f64; 3],
    },
    /// It is turned another way than the slot has it.
    Turned,
    /// Where it stands shows only once its part is built.
    Unseen,
}

impl From<Apart> for Beside {
    fn from(there: Apart) -> Self {
        match there.alike {
            true => Self::Off {
                off_mm: there.off_mm(),
                by_mm: there.beside,
            },
            false => Self::Turned,
        }
    }
}

impl fmt::Display for Beside {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Off { off_mm, .. } => {
                let off_mm = shown(*off_mm).max(0.01);
                write!(f, "it stands {off_mm} mm beside the slot")
            }
            Self::Turned => write!(f, "it is turned another way than the slot has it"),
            Self::Unseen => write!(
                f,
                "it lies on a face, or a face holds the part, whose place shows only once the \
                 part is built"
            ),
        }
    }
}

impl fmt::Display for Miss {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Out {
                is_mm,
                least_mm,
                most_mm,
            } => {
                write!(f, "it is {} mm, and the layout takes ", shown(*is_mm))?;
                match (least_mm, most_mm) {
                    (Some(least), Some(most)) if shown(*least) == shown(*most) => {
                        write!(f, "{} mm", shown(*least))
                    }
                    (Some(least), Some(most)) => {
                        write!(f, "{} to {} mm", shown(*least), shown(*most))
                    }
                    (Some(least), None) => write!(f, "{} mm or more", shown(*least)),
                    (None, Some(most)) => write!(f, "{} mm or less", shown(*most)),
                    (None, None) => write!(f, "any length"),
                }
            }
            Self::Elsewhere { slot } => {
                write!(f, "{slot:?} does not stand where its slot is")
            }
            Self::Unreadable { message } => write!(f, "{message}"),
        }
    }
}

/// A length in a sentence, to a hundredth (NF-21).
fn shown(mm: f64) -> f64 {
    (mm * 100.0).round() / 100.0 + 0.0
}

/// Why a check cannot be worked out.
fn unreadable(message: impl Into<String>) -> Miss {
    Miss::Unreadable {
        message: message.into(),
    }
}

impl Slot {
    /// The component that stands in the slot by itself: its id in
    /// `components.lock`, while one stands at the slot's place.
    pub fn holds<'s>(&self, state: &'s ProjectState) -> Option<&'s str> {
        Some(carried::at(state, &self.id).ok()?.component)
    }

    /// How far along its axis what stands at the place `held` of the slot's
    /// name is from where the slot has it, in mm, or None when it stands
    /// elsewhere.
    fn past(
        &self,
        held: &Placement,
        state: &ProjectState,
        values: &Evaluation,
    ) -> Result<Option<f64>, Error> {
        // The part the slot's place names may be called otherwise.
        let mut place = self.place.clone();
        place.part.clone_from(&held.part);
        if (&held.on, &held.anchor) != (&place.on, &place.anchor) {
            return Ok(None);
        }
        let there = held.mount(&self.id, state, values)?;
        Ok(there.stands_as(&place.mount(&self.id, state, values)?))
    }

    /// Why the component that was put into the slot by itself is not in its
    /// place, but for what the element leaves free, or `None` where it is.
    fn moved(&self, state: &ProjectState, values: &Evaluation) -> Option<Beside> {
        let held = carried::at(state, &self.id).ok()?;
        // One the project no longer knows stands as it does, one way round.
        let spec = carried::spec_of(state, held.component).ok();
        let mut place = self.place.clone();
        place.part.clone_from(&state.placement(&self.id)?.part);
        let (mount, anchor) = seat(&place.part, &self.id, &place, state, values)?;
        let Some(pose) = standing(state, values, &self.id) else {
            return Some(Beside::Unseen);
        };
        let there = match &spec {
            Some(spec) => closest(pose, spec, &mount, &anchor)?,
            None => mount.from(&anchor, &pose),
        };
        (!there.fits()).then(|| there.into())
    }

    /// How far along its axis `it` stands from the slot's place, in mm, when
    /// that is where it stands.
    fn takes(&self, it: &Brought, state: &ProjectState, values: &Evaluation) -> Option<f64> {
        self.wants(it, state)?;
        let there = from_place(it, &self.id, &self.place, state, values)?;
        there.fits().then_some(there.past)
    }

    /// The spec of the component `it`, when the slot is for one of its kind.
    fn wants(&self, it: &Brought, state: &ProjectState) -> Option<component::Spec> {
        let spec = carried::spec_of(state, &it.component).ok()?;
        self.kinds.contains(&spec.category).then_some(spec)
    }

    /// Why `it`, a component that the slot does not take, may be meant for it
    /// all the same, and how far away it is, in mm. That is so for one of a
    /// kind that the slot is for. A gear and what has no kind of its own are
    /// in many a part, so they count only in the one that the layout has hold
    /// this slot.
    fn beside(
        &self,
        it: &Brought,
        state: &ProjectState,
        values: &Evaluation,
    ) -> Option<(Beside, f64)> {
        let spec = self.wants(it, state)?;
        let common = matches!(spec.category, Category::Gear | Category::Other);
        if common && self.held_by.as_deref() != Some(it.part) {
            return None;
        }
        if it.pose.is_none() {
            return Some((Beside::Unseen, f64::INFINITY));
        }
        let there = from_place(it, &self.id, &self.place, state, values)?;
        Some((there.into(), there.off_mm()))
    }

    /// Every expression of the slot, with the field it is in.
    pub fn quantities(&self) -> Vec<(String, &str)> {
        let length = self.length.as_deref();
        let length = length.map(|length| ("length".to_string(), length));
        self.place.quantities().into_iter().chain(length).collect()
    }
}

/// `place`, the place `id` of a component by itself, as numbers, and what the
/// component of `part` would be held by there. None for a place that mirrors
/// another one.
fn seat(
    part: &str,
    id: &str,
    place: &Placement,
    state: &ProjectState,
    values: &Evaluation,
) -> Option<(Mount, Frame)> {
    // Only a part has a place. Where the place's own is still to come, the
    // one that brings the component is there.
    let mut place = place.clone();
    if state.part(&place.part).is_none() {
        place.part = part.to_string();
    }
    let mount = place.mount(id, state, values).ok()?;
    let anchor = place.anchored(id, state, None).ok()?;
    mount.image.is_none().then_some((mount, anchor))
}

/// How `it`, which a part brings along, stands beside `place`, the place `id`
/// of a component by itself, along the project's axes. One that is the same
/// another way round may be so ([`ways`]). `None` where only a build tells,
/// and for a place that mirrors another one.
pub fn from_place(
    it: &Brought,
    id: &str,
    place: &Placement,
    state: &ProjectState,
    values: &Evaluation,
) -> Option<Apart> {
    let spec = carried::spec_of(state, &it.component).ok()?;
    let pose = whole(it, &spec, values)?;
    let (mount, anchor) = seat(it.part, id, place, state, values)?;
    closest(pose, &spec, &mount, &anchor)
}

/// How a component that stands at `pose` stands beside `mount`, held there by
/// `anchor`: of the ways it may be said to stand ([`ways`]), the one that is
/// most as the place has it.
fn closest(pose: Pose, spec: &component::Spec, mount: &Mount, anchor: &Frame) -> Option<Apart> {
    let there = mount.pose(anchor);
    let all = ways(pose, spec, there).map(|pose| mount.from(anchor, &pose));
    all.reduce(|one, other| {
        let better = other.fits() || (other.alike && !one.fits());
        if better { other } else { one }
    })
}

/// How the part that brings `it` has to be placed anew for it to come to
/// `place`, the place `id`: the turn about Z to add to its own, in degrees,
/// and the way to move it, in mm. In a space it may stay as high as it is.
/// `None` where the part would have to tip over, or only a build tells.
pub fn way_to(
    it: &Brought,
    id: &str,
    place: &Placement,
    state: &ProjectState,
    values: &Evaluation,
) -> Option<(f64, [f64; 3])> {
    let spec = carried::spec_of(state, &it.component).ok()?;
    let pose = whole(it, &spec, values)?;
    let (mount, anchor) = seat(it.part, id, place, state, values)?;
    let there = mount.pose(&anchor);
    let held = state.placement(it.place)?;
    let by = held.mount(it.place, state, values).ok()?;
    let held_by = held.anchored(it.place, state, None).ok()?;
    let in_space = mount.on.kind == FrameKind::Space;
    let fronts = [0.0, 180.0].into_iter().take(if in_space { 2 } else { 1 });
    let round = spec.envelope.shape == Shape::Cylinder;
    let all = fronts.flat_map(|degrees| {
        let to = Pose {
            rotation: product(&about(2, degrees), &there.rotation),
            ..there
        };
        let (by, held_by) = (&by, &held_by);
        ways(pose, &spec, to).filter_map(move |is| by.change(held_by, &is, &to, round))
    });
    let least = all.min_by(|(one, _), (other, _)| one.abs().total_cmp(&other.abs()));
    let (turn, mut way) = least?;
    if in_space {
        way[2] = way[2].max(0.0);
    }
    Some((turn, way))
}

/// Where `it` stands with all of its length, as one put into the slot by
/// itself does: a part that holds a differential nobody has measured draws its
/// case alone. `None` where only a build tells.
fn whole(it: &Brought, spec: &component::Spec, values: &Evaluation) -> Option<Pose> {
    let pose = it.pose?;
    // On the way of a swap the length is still that of the component before.
    let set = component::at_length(spec.clone(), it.length.as_deref(), values);
    let ends_before = set.map_or(0.0, |set| spec.ends_before_mm(&set));
    Some(pose.then(&Pose {
        move_mm: [0.0, 0.0, 0.0 - ends_before],
        ..Pose::AS_MODELED
    }))
}

/// The ways a component that stands at `pose` may be said to stand. One whose
/// shaft comes out on both sides is the same the other way round, in the same
/// room. A round one takes the same room however it is turned about its own
/// axis, so it is said to be turned as `there` where the axes go the same way.
fn ways(pose: Pose, spec: &component::Spec, there: Pose) -> impl Iterator<Item = Pose> + use<> {
    let [low, high] = spec.envelope.span_mm();
    let other = spec.is_alike_both_ways().then(|| {
        pose.then(&Pose {
            rotation: about(0, 180.0),
            move_mm: [0.0, 0.0, low + high],
        })
    });
    let round = spec.envelope.shape == Shape::Cylinder;
    std::iter::once(pose).chain(other).flat_map(move |pose| {
        // In a space its front may be where its back was.
        let fronts = [0.0, 180.0].into_iter().filter(move |_| round);
        let turned = fronts.filter_map(move |degrees| {
            let to = product(&about(2, degrees), &there.rotation);
            let between = product(&transposed(&pose.rotation), &to);
            let along = (between[2][2] - 1.0).abs() < SAME_WAY;
            along.then(|| {
                pose.then(&Pose {
                    rotation: about(2, between[1][0].atan2(between[0][0]).to_degrees()),
                    move_mm: [0.0; 3],
                })
            })
        });
        std::iter::once(pose).chain(turned)
    })
}

impl Layout {
    pub fn is_empty(&self) -> bool {
        self.id.is_empty()
    }

    pub fn slot(&self, id: &str) -> Option<&Slot> {
        self.slots.iter().find(|slot| slot.id == id)
    }

    pub fn rule(&self, id: &str) -> Option<&Rule> {
        self.rules.iter().find(|rule| rule.id == id)
    }

    /// The id of the component in the slot `id`, whether it stands there by
    /// itself or a part brings it along.
    pub fn holds(&self, id: &str, state: &ProjectState, values: &Evaluation) -> Option<String> {
        let alone = self.slot(id)?.holds(state).map(str::to_string);
        alone.or_else(|| Some(self.brings(id, state, values)?.0.component))
    }

    /// The component that a part brings along to the slot `id`, and how far
    /// along the slot's axis it is from the place there, in mm. It is of a
    /// kind the slot takes and stands as one put there by itself would, but
    /// for what the element leaves free
    /// ([`from_place`]). One whose shaft
    /// comes out on both sides may be the other way round in the same room.
    pub fn brings<'s>(
        &self,
        id: &str,
        state: &'s ProjectState,
        values: &Evaluation,
    ) -> Option<(Brought<'s>, f64)> {
        let brought = carried::brought(state, values).into_iter();
        let here = brought.filter_map(|it| {
            let (slot, past) = self.taking(&it, state, values)?;
            (slot.id == id).then_some((it, past))
        });
        here.min_by(|(_, one), (_, other)| one.total_cmp(other))
    }

    /// The slot that `it` stands in, and how far along that one's axis. On an
    /// axis with two slots it is in the nearer one.
    fn taking(
        &self,
        it: &Brought,
        state: &ProjectState,
        values: &Evaluation,
    ) -> Option<(&Slot, f64)> {
        let slots = self.slots.iter();
        slots
            .filter_map(|slot| Some((slot, slot.takes(it, state, values)?)))
            .min_by(|(_, one), (_, other)| one.total_cmp(other))
    }

    /// The empty slots that a part holds a component for, which stands
    /// elsewhere or nobody knows where, by their ids. Each such component is
    /// said of one slot, and each slot says one: first those in the part that
    /// is to hold the slot, then the nearest.
    pub fn beside<'s>(
        &self,
        state: &'s ProjectState,
        values: &Evaluation,
    ) -> BTreeMap<&str, (Brought<'s>, Beside)> {
        let mut full: BTreeSet<&str> = BTreeSet::new();
        let alone = self.slots.iter().filter(|slot| slot.holds(state).is_some());
        full.extend(alone.map(|slot| slot.id.as_str()));
        let mut outside = Vec::new();
        for it in carried::brought(state, values) {
            match self.taking(&it, state, values) {
                Some((slot, _)) => _ = full.insert(&slot.id),
                None => outside.push(Some(it)),
            }
        }
        let empty = self.slots.iter().filter(|slot| !full.contains(&*slot.id));
        let mut pairs: Vec<_> = empty
            .flat_map(|slot| {
                outside
                    .iter()
                    .enumerate()
                    .map(move |(at, it)| (slot, at, it))
            })
            .filter_map(|(slot, at, it)| {
                let it = it.as_ref()?;
                let (why, away) = slot.beside(it, state, values)?;
                let meant = slot.held_by.as_deref() == Some(it.part);
                Some((!meant, away, slot.id.as_str(), at, why))
            })
            .collect();
        pairs.sort_by(|one, other| one.0.cmp(&other.0).then(one.1.total_cmp(&other.1)));
        let mut found = BTreeMap::new();
        for (_, _, slot, at, why) in pairs {
            if found.contains_key(slot) {
                continue;
            }
            if let Some(it) = outside[at].take() {
                found.insert(slot, (it, why));
            }
        }
        found
    }

    /// The slots whose own component no longer stands where the layout has it,
    /// by their ids, such as a battery moved to bring the weight forward. The
    /// slot stays filled: where a component goes is the user's to say.
    pub fn moved(&self, state: &ProjectState, values: &Evaluation) -> BTreeMap<&str, Beside> {
        let filled = self.slots.iter().filter(|slot| slot.holds(state).is_some());
        filled
            .filter_map(|slot| Some((slot.id.as_str(), slot.moved(state, values)?)))
            .collect()
    }

    /// The slots with a component in them that stands there by itself, and
    /// another one that a part brings along to the same place.
    pub fn doubled<'s>(
        &self,
        state: &'s ProjectState,
        values: &Evaluation,
    ) -> Vec<(&Slot, Brought<'s>)> {
        let slots = self.slots.iter().filter(|slot| {
            let held = state.placement(&slot.id);
            let there = held.map(|held| slot.past(held, state, values));
            slot.holds(state).is_some() && matches!(there, Some(Ok(Some(_))))
        });
        slots
            .filter_map(|slot| Some((slot, self.brings(&slot.id, state, values)?.0)))
            .collect()
    }

    /// What is wrong with the layout, in a sentence, or `None` when it can be
    /// kept.
    pub fn problem(&self) -> Option<String> {
        if self.is_empty() {
            return (*self != Self::default()).then(|| "it has no id".to_string());
        }
        if !is_identifier(&self.id) {
            return Some(format!("{:?} is no layout's id: {NOT_AN_ID}", self.id));
        }
        if let Err(reason) = display::tidy(&self.name) {
            return Some(format!("its name: {reason}"));
        }
        for (what, count, most) in [
            ("slots", self.slots.len(), MAX_ENTRIES),
            ("sizes", self.sizes.len(), MAX_SIZES),
            ("rules", self.rules.len(), MAX_ENTRIES),
            ("sources", self.sources.len(), MAX_ENTRIES),
        ] {
            if count > most {
                return Some(format!("it has {count} {what}, and at most {most} fit"));
            }
        }
        let mut ids = BTreeSet::new();
        for slot in &self.slots {
            let id = &slot.id;
            if let Some(reason) = part_id_problem(id) {
                return Some(format!("slot {id:?}: {reason}"));
            }
            if !ids.insert(id) {
                return Some(format!("two slots have the id {id:?}"));
            }
            if slot.place.part != *id {
                return Some(format!("slot {id:?} is a place for {:?}", slot.place.part));
            }
            if slot.place.face().is_some() {
                return Some(format!(
                    "slot {id:?} is held by a face, which no component has"
                ));
            }
            if let Some(reason) = slot.held_by.as_deref().and_then(part_id_problem) {
                return Some(format!("what holds slot {id:?}: {reason}"));
            }
        }
        for (name, size) in &self.sizes {
            if !is_identifier(name) {
                return Some(format!("size {name:?}: {NOT_AN_ID}"));
            }
            if self.slot(&size.slot).is_none() {
                return Some(format!(
                    "size {name:?} is of a slot {:?} that is not there",
                    size.slot
                ));
            }
            for text in [&size.size, &size.value, &size.of] {
                if let Some(reason) = text_problem(text) {
                    return Some(format!("size {name:?}: a text {reason}"));
                }
            }
        }
        let mut ids = BTreeSet::new();
        for rule in &self.rules {
            let id = &rule.id;
            if !is_identifier(id) {
                return Some(format!("rule {id:?}: {NOT_AN_ID}"));
            }
            if !ids.insert(id) {
                return Some(format!("two rules have the id {id:?}"));
            }
            for text in std::iter::once(&rule.text).chain(&rule.left) {
                if let Some(reason) = text_problem(text) {
                    return Some(format!("rule {id:?}: a text {reason}"));
                }
            }
            if rule.checks.is_empty() {
                return Some(format!("rule {id:?} checks nothing"));
            }
            let gone = rule.checks.iter().find_map(|check| match check {
                Check::Stands { slot, .. } if self.slot(slot).is_none() => Some(slot),
                _ => None,
            });
            if let Some(slot) = gone {
                return Some(format!(
                    "rule {id:?} speaks of a slot {slot:?} that is not there"
                ));
            }
        }
        self.sources
            .iter()
            .find(|source| !source.url.starts_with("https://"))
            .map(|source| format!("source {:?} needs an https:// address", source.title))
    }

    /// Every rule the user has not let go of that `state` does not keep, with
    /// the first check that fails.
    pub fn misses(&self, state: &ProjectState) -> Vec<(&Rule, Miss)> {
        let values = state.params().evaluate();
        self.rules
            .iter()
            .filter(|rule| rule.left.is_none())
            .filter_map(|rule| Some((rule, self.miss(rule, state, &values)?)))
            .collect()
    }

    /// The first check of `rule` that `state` fails.
    pub fn miss(&self, rule: &Rule, state: &ProjectState, values: &Evaluation) -> Option<Miss> {
        let mut checks = rule.checks.iter();
        checks.find_map(|check| self.held(check, state, values).err())
    }

    fn held(&self, check: &Check, state: &ProjectState, values: &Evaluation) -> Result<(), Miss> {
        let length = |source: &Quantity| {
            values
                .resolve(source, Dimension::LENGTH)
                .map_err(|err| unreadable(format!("{source}: {err}")))
        };
        let within = |is_mm: f64, least: &Option<Quantity>, most: &Option<Quantity>| {
            let least_mm = least.as_ref().map(length).transpose()?;
            let most_mm = most.as_ref().map(length).transpose()?;
            bounded(is_mm, least_mm, most_mm)
        };
        match check {
            Check::Size { value, least, most } => within(length(value)?, least, most),
            Check::Apart {
                from,
                to,
                along: axis,
                middles,
                least,
                most,
            } => {
                let index = match axis {
                    BaseAxis::X => 0,
                    BaseAxis::Y => 1,
                    BaseAxis::Z => 2,
                };
                let [low, high] = [extent(state, values, from)?, extent(state, values, to)?];
                let middle = |[a, b]: [[f64; 3]; 2]| f64::midpoint(a[index], b[index]);
                let apart = if *middles {
                    middle(high) - middle(low)
                } else {
                    high[0][index] - low[1][index]
                };
                within(apart, least, most)
            }
            Check::Mesh {
                pinion_on,
                gear_on,
                module,
                pinion_teeth,
                gear_teeth,
            } => {
                let apart = between_axes(state, values, pinion_on, gear_on)?;
                let module = length(module)?;
                let spec = |source: &Quantity| {
                    let teeth = values
                        .resolve(source, Dimension::NONE)
                        .map_err(|err| unreadable(format!("{source}: {err}")))?;
                    // A count is a whole number, and MAX_TEETH is far below
                    // what fits.
                    if teeth.fract() != 0.0 || !(1.0..=f64::from(gear::MAX_TEETH)).contains(&teeth)
                    {
                        return Err(unreadable(format!(
                            "{source} is {teeth}, no count of teeth"
                        )));
                    }
                    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    Ok(GearSpec::new(teeth as u32, module))
                };
                let (one, other) = (spec(pinion_teeth)?, spec(gear_teeth)?);
                let [least, most] =
                    gear::reach(&one, &other).map_err(|err| unreadable(err.to_string()))?;
                bounded(apart, Some(least), Some(most))
            }
            Check::Stands {
                slot: id,
                slide,
                travel,
            } => {
                let Some(slot) = self.slot(id) else {
                    return Err(unreadable(format!("the layout has no slot {id:?}")));
                };
                let most = slide.as_ref().map(length).transpose()?;
                let (past, bought) = match state.placement(id) {
                    Some(held) => {
                        let past = slot.past(held, state, values);
                        let past = past.map_err(|err| unreadable(err.to_string()))?;
                        let there = carried::at(state, id).ok();
                        let there = there
                            .map(|it| (it.component.to_string(), it.length.map(str::to_string)));
                        (past, there)
                    }
                    None => match self.brings(id, state, values) {
                        Some((it, past)) => (Some(past), Some((it.component, it.length))),
                        None => return Ok(()),
                    },
                };
                if past.is_none_or(|past| most.is_some_and(|most| past > most + SLACK_MM)) {
                    return Err(Miss::Elsewhere { slot: id.clone() });
                }
                // A part of the user's own is as long as they drew it.
                let (Some(asked), Some((bought, to))) = (&slot.length, bought) else {
                    return Ok(());
                };
                let whole = carried::spec_of(state, &bought).map_err(unreadable)?;
                let ends_mm = whole.lengths_mm();
                let set = component::at_length(whole, to.as_deref(), values).map_err(unreadable)?;
                let asked = Some(length(asked)?);
                // One whose ends nobody has measured is as long as it is.
                let Some([_, is_mm]) = set.lengths_mm() else {
                    return Ok(());
                };
                bounded(is_mm, asked, asked)?;
                let Some(travel) = travel else {
                    return Ok(());
                };
                let [shortest, longest] = ends_mm.unwrap_or([is_mm; 2]);
                let left = (is_mm - shortest).min(longest - is_mm);
                bounded(left, Some(length(travel)?), None)
            }
        }
    }

    /// Every expression of the rules that still hold, with the rule it is in.
    pub fn quantities(&self) -> Vec<(&str, &Quantity)> {
        let rules = self.rules.iter().filter(|rule| rule.left.is_none());
        rules
            .flat_map(|rule| {
                let checks = rule.checks.iter();
                checks
                    .flat_map(Check::quantities)
                    .map(|quantity| (rule.id.as_str(), quantity))
            })
            .collect()
    }

    /// Every expression a parameter's new name has to reach: those of the
    /// slots and of every rule.
    pub fn quantities_mut(&mut self) -> Vec<&mut Quantity> {
        let slots = self.slots.iter_mut();
        let slots = slots.flat_map(|slot| {
            let place = slot.place.quantities_mut().into_iter();
            place.chain(&mut slot.length)
        });
        let checks = self.rules.iter_mut().flat_map(|rule| &mut rule.checks);
        slots
            .chain(checks.flat_map(Check::quantities_mut))
            .collect()
    }

    /// Whether the parameter `name` holds the teeth of a gear that a rule
    /// speaks of.
    pub fn counts_teeth(&self, name: &str) -> bool {
        let mut checks = self.rules.iter().flat_map(|rule| &rule.checks);
        checks.any(|check| match check {
            Check::Mesh {
                pinion_teeth,
                gear_teeth,
                ..
            } => [pinion_teeth, gear_teeth].contains(&&name.to_string()),
            _ => false,
        })
    }
}

impl Check {
    pub fn quantities(&self) -> Vec<&Quantity> {
        match self {
            Self::Size { value, least, most } => {
                std::iter::once(value).chain(least).chain(most).collect()
            }
            Self::Apart { least, most, .. } => least.iter().chain(most).collect(),
            Self::Mesh {
                module,
                pinion_teeth,
                gear_teeth,
                ..
            } => vec![module, pinion_teeth, gear_teeth],
            Self::Stands { slide, travel, .. } => slide.iter().chain(travel).collect(),
        }
    }

    fn quantities_mut(&mut self) -> Vec<&mut Quantity> {
        match self {
            Self::Size { value, least, most } => {
                std::iter::once(value).chain(least).chain(most).collect()
            }
            Self::Apart { least, most, .. } => least.iter_mut().chain(most).collect(),
            Self::Mesh {
                module,
                pinion_teeth,
                gear_teeth,
                ..
            } => vec![module, pinion_teeth, gear_teeth],
            Self::Stands { slide, travel, .. } => slide.iter_mut().chain(travel).collect(),
        }
    }

    /// The elements of the skeleton it reads.
    pub fn elements(&self) -> Vec<&str> {
        match self {
            Self::Apart { from, to, .. } => vec![from, to],
            Self::Mesh {
                pinion_on, gear_on, ..
            } => vec![pinion_on, gear_on],
            Self::Size { .. } | Self::Stands { .. } => Vec::new(),
        }
    }
}

const NOT_AN_ID: &str = "an id is a lower-case letter, then a-z, 0-9 or _";

fn text_problem(text: &str) -> Option<String> {
    let chars = text.chars().count();
    if text.trim().is_empty() {
        return Some("is empty".into());
    }
    (chars > MAX_TEXT_CHARS)
        .then(|| format!("has {chars} characters, and at most {MAX_TEXT_CHARS} fit"))
}

/// Whether a length keeps its bounds.
fn bounded(is_mm: f64, least_mm: Option<f64>, most_mm: Option<f64>) -> Result<(), Miss> {
    let low = least_mm.is_some_and(|least| is_mm < least - SLACK_MM);
    let high = most_mm.is_some_and(|most| is_mm > most + SLACK_MM);
    if low || high {
        return Err(Miss::Out {
            is_mm,
            least_mm,
            most_mm,
        });
    }
    Ok(())
}

fn element<'s>(state: &'s ProjectState, name: &str) -> Result<&'s Element, Miss> {
    state
        .skeleton_element(name)
        .ok_or_else(|| unreadable(format!("the skeleton has no element {name:?}")))
}

/// The least and the greatest corner of an element: one point, for all but a
/// space.
fn extent(state: &ProjectState, values: &Evaluation, name: &str) -> Result<[[f64; 3]; 2], Miss> {
    let read = |err: Error| unreadable(err.to_string());
    let element = element(state, name)?;
    if let Some(room) = element.room(name, values).map_err(read)? {
        return Ok(room);
    }
    let at = element.resolve(name, values).map_err(read)?.point;
    Ok([at, at])
}

/// How far apart two axes of the skeleton that run the same way are.
fn between_axes(
    state: &ProjectState,
    values: &Evaluation,
    one: &str,
    other: &str,
) -> Result<f64, Miss> {
    let frame = |name: &str| {
        let frame = element(state, name)?
            .resolve(name, values)
            .map_err(|err| unreadable(err.to_string()))?;
        match (frame.kind, frame.direction) {
            (FrameKind::Axis, Some(way)) => Ok((frame.point, way)),
            _ => Err(unreadable(format!("{name:?} is no axis"))),
        }
    };
    let ((a, way), (b, other_way)) = (frame(one)?, frame(other)?);
    if way != other_way {
        return Err(unreadable(format!(
            "{one:?} and {other:?} run different ways, so no two gears on them mesh"
        )));
    }
    let across: f64 = (0..3)
        .filter(|&axis| way[axis] == 0.0)
        .map(|axis| (b[axis] - a[axis]).powi(2))
        .sum();
    Ok(across.sqrt())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::state::ChangeSet;

    /// Two axles, a motor beside the rear one with a pinion that meshes, a
    /// bay for the battery, and a rule of each kind.
    fn layout() -> Layout {
        serde_json::from_value(json!({
            "id": "cart",
            "name": "A cart",
            "slots": [
                { "id": "motor", "name": "Motor", "kinds": ["motor_brushless"],
                  "held_by": "motor_mount",
                  "place": { "part": "motor", "anchor": { "axis": "Z" },
                             "on": { "skeleton": "motor_axis" },
                             "offset": ["0 mm", "gap", "0 mm"] } },
                { "id": "battery", "name": "Battery", "kinds": ["battery"],
                  "place": { "part": "battery", "on": { "skeleton": "bay" } } },
            ],
            "rules": [
                { "id": "gears", "text": "The pinion meshes.", "checks": [{
                    "kind": "mesh", "pinion_on": "motor_axis", "gear_on": "rear_axle",
                    "module": "tooth", "pinion_teeth": "drive_pinion_teeth",
                    "gear_teeth": "drive_gear_teeth" }] },
                { "id": "axles", "text": "The axles are a wheelbase apart.", "checks": [{
                    "kind": "apart", "from": "rear_axle", "to": "front_axle", "along": "X",
                    "least": "wheelbase", "most": "wheelbase" }] },
                { "id": "bay", "text": "The battery lies between them, in the middle.", "checks": [
                    { "kind": "apart", "from": "motor_axis", "to": "bay", "along": "X",
                      "least": "20 mm" },
                    { "kind": "apart", "from": "rear_axle", "to": "bay", "along": "Y",
                      "middles": true, "least": "0 mm", "most": "0 mm" }] },
                { "id": "clears", "text": "The floor clears the ground.", "checks": [{
                    "kind": "size", "value": "gap", "least": "5 mm" }] },
                { "id": "motor", "text": "The motor stands on its axis.", "checks": [{
                    "kind": "stands", "slot": "motor", "slide": "2 * gap" }] },
                { "id": "battery", "text": "The battery lies lengthwise.", "checks": [{
                    "kind": "stands", "slot": "battery" }] },
            ],
            "sources": [{ "title": "Rules", "url": "https://example.org/rules" }],
        }))
        .unwrap()
    }

    fn state() -> ProjectState {
        let change: ChangeSet = serde_json::from_value(json!({
            "parameters": {
                "wheelbase": "400 mm", "tooth": "1 mm", "gap": "5 mm",
                "drive_pinion_teeth": "20", "drive_gear_teeth": "60",
            },
            "skeleton": {
                "rear_axle": { "kind": "axis", "axis": "Y",
                               "through": ["-wheelbase / 2", "0 mm", "50 mm"] },
                "front_axle": { "kind": "axis", "axis": "Y",
                                "through": ["wheelbase / 2", "0 mm", "50 mm"] },
                "motor_axis": { "kind": "axis", "axis": "Y", "through": [
                    "-wheelbase / 2 + (drive_pinion_teeth + drive_gear_teeth) * tooth / 2 + 0.2 mm",
                    "0 mm", "50 mm"] },
                "bay": { "kind": "space", "from": ["-70 mm", "-25 mm", "10 mm"],
                         "to": ["70 mm", "25 mm", "40 mm"] },
            },
            "layout": layout(),
        }))
        .unwrap();
        let mut state = ProjectState::new();
        state.apply(&change).unwrap();
        state
    }

    /// The rules `state` misses after `change`, each with what it says.
    fn misses(change: ChangeSet) -> Vec<(String, String)> {
        let mut state = state();
        state.apply(&change).unwrap();
        let misses = state.layout().misses(&state);
        misses
            .into_iter()
            .map(|(rule, miss)| (rule.id.clone(), miss.to_string()))
            .collect()
    }

    fn missed(change: ChangeSet) -> (String, String) {
        let mut all = misses(change);
        assert_eq!(all.len(), 1, "{all:?}");
        all.remove(0)
    }

    #[test]
    fn a_layout_that_is_right_misses_nothing_and_reads_back() {
        assert_eq!(layout().problem(), None);
        assert_eq!(misses(ChangeSet::default()), []);
        let written = serde_json::to_value(layout()).unwrap();
        assert_eq!(serde_json::from_value::<Layout>(written).unwrap(), layout());
        // What follows the parameters keeps every rule.
        for wheelbase in ["300 mm", "600 mm"] {
            assert_eq!(
                misses(ChangeSet::default().set_parameter("wheelbase", wheelbase)),
                []
            );
        }
        assert_eq!(
            misses(ChangeSet::default().set_parameter("drive_pinion_teeth", "14")),
            []
        );
    }

    #[test]
    fn a_rule_says_what_is_wrong() {
        let set = |name, value| ChangeSet::default().set_parameter(name, value);
        let (rule, says) = missed(set("gap", "4 mm"));
        assert_eq!(
            (rule.as_str(), says.as_str()),
            ("clears", "it is 4 mm, and the layout takes 5 mm or more")
        );
        // The nearer sides count, not the middles.
        let (rule, says) = missed(set("wheelbase", "250 mm"));
        assert_eq!(rule, "bay");
        assert!(says.starts_with("it is 14.8 mm"), "{says}");
        let element = |value| serde_json::from_value::<Element>(value).unwrap();
        let axis = |way: &str, x: &str| {
            element(json!({ "kind": "axis", "axis": way, "through": [x, "0 mm", "50 mm"] }))
        };
        let moved = |x| ChangeSet::default().set_element("motor_axis", axis("Y", x));
        // 40 mm is where the teeth touch, and a millimetre more is too much
        // for them.
        let (rule, says) = missed(moved("-161 mm"));
        assert_eq!(rule, "gears");
        assert!(
            says.starts_with("it is 39 mm, and the layout takes 40 to 40."),
            "{says}"
        );
        assert_eq!(missed(moved("-159 mm")).0, "gears");
        let (_, says) =
            missed(ChangeSet::default().set_element("motor_axis", axis("X", "-160 mm")));
        assert!(says.contains("run different ways"), "{says}");
        let gone = misses(ChangeSet::default().remove_element("bay"));
        assert_eq!(gone[0].1, "the skeleton has no element \"bay\"");
        let (rule, says) = missed(set("drive_gear_teeth", "60.5"));
        assert_eq!(rule, "gears");
        assert!(says.contains("no count of teeth"), "{says}");
        let gone = misses(ChangeSet::default().remove_parameter("tooth"));
        assert!(gone[0].1.contains("tooth"), "{gone:?}");
    }

    #[test]
    fn a_slot_is_filled_by_the_component_at_its_place() {
        let mut state = state();
        for slot in layout().slots {
            assert_eq!(slot.holds(&state), None);
            let graph = carried::graph(&slot.id, "bought", "slot.why");
            state
                .apply(
                    &ChangeSet::default()
                        .set_part(&slot.id, graph)
                        .set_placement(&slot.id, slot.place.clone()),
                )
                .unwrap();
            assert_eq!(slot.holds(&state), Some("bought"));
        }
        assert_eq!(state.layout().misses(&state), []);
        // Each place with `change` over the slot's own, and whether the
        // component still stands in its slot there.
        let mut stands = |slot: &str, change: serde_json::Value| {
            let mut place = serde_json::to_value(&layout().slot(slot).unwrap().place).unwrap();
            for (field, value) in change.as_object().unwrap() {
                place[field] = value.clone();
            }
            let place: Placement = serde_json::from_value(place).unwrap();
            state
                .apply(&ChangeSet::default().set_placement(slot, place))
                .unwrap();
            let misses = state.layout().misses(&state);
            if let [(rule, miss)] = &misses[..] {
                assert_eq!(rule.id, slot);
                assert_eq!(*miss, Miss::Elsewhere { slot: slot.into() });
            }
            let values = state.params().evaluate();
            let moved = state.layout().moved(&state, &values).get(slot).copied();
            // What keeps the rule stands in the place. The rule of the motor
            // is the stricter one: it bounds the way along the axis too.
            assert!(moved.is_none() || !misses.is_empty(), "{moved:?}");
            (misses.is_empty(), moved.map(|why| why.to_string()))
        };
        // About its axis a motor is free, so that the cables come out where
        // there is room, and along it a little: the pinion has to reach the
        // gear.
        for (change, held) in [
            (json!({ "offset": ["0 mm", "gap + 7 mm", "0 mm"] }), true),
            (json!({ "offset": ["0 mm", "-gap", "0 mm"] }), true),
            (json!({ "offset": ["0 mm", "3.1 * gap", "0 mm"] }), false),
            (json!({ "offset": ["0 mm", "-1.1 * gap", "0 mm"] }), false),
            (json!({ "turn": ["0 deg", "35 deg", "0 deg"] }), true),
            (json!({ "offset": ["80 mm", "0 mm", "60 mm"] }), false),
            (json!({ "offset": ["0 mm", "gap", "1 mm"] }), false),
            (json!({ "turn": ["0 deg", "0 deg", "180 deg"] }), false),
            (json!({ "flip": true }), false),
            (json!({ "anchor": { "axis": "X" } }), false),
            (json!({ "on": { "skeleton": "bay" } }), false),
            (json!({}), true),
        ] {
            assert_eq!(stands("motor", change.clone()).0, held, "{change}");
        }
        // In a space, a tray lifts it, and it goes in either way round.
        for (change, held) in [
            (json!({ "offset": ["0 mm", "0 mm", "2 mm"] }), true),
            (json!({ "offset": ["0 mm", "0 mm", "-2 mm"] }), false),
            (json!({ "turn": ["0 deg", "0 deg", "180 deg"] }), true),
            (json!({ "offset": ["0 mm", "200 mm", "0 mm"] }), false),
            (json!({ "offset": ["9 mm", "0 mm", "0 mm"] }), false),
            (json!({ "turn": ["0 deg", "0 deg", "90 deg"] }), false),
            (json!({ "turn": ["90 deg", "0 deg", "0 deg"] }), false),
            (json!({}), true),
        ] {
            assert_eq!(stands("battery", change.clone()).0, held, "{change}");
        }
        // One that was moved says how far, so nobody takes it for in place.
        let off = |mm| Some(format!("it stands {mm} mm beside the slot"));
        let turned = || Some(Beside::Turned.to_string());
        for (slot, change, moved) in [
            (
                "battery",
                json!({ "offset": ["9 mm", "0 mm", "0 mm"] }),
                off(9),
            ),
            (
                "battery",
                json!({ "offset": ["0 mm", "0 mm", "-2 mm"] }),
                off(2),
            ),
            (
                "battery",
                json!({ "turn": ["0 deg", "0 deg", "90 deg"] }),
                turned(),
            ),
            (
                "motor",
                json!({ "offset": ["0 mm", "gap", "1 mm"] }),
                off(1),
            ),
            (
                "motor",
                json!({ "offset": ["0 mm", "3.1 * gap", "0 mm"] }),
                None,
            ),
            ("motor", json!({ "anchor": { "axis": "X" } }), turned()),
        ] {
            assert_eq!(stands(slot, change.clone()).1, moved, "{change}");
        }
    }

    /// The shock in a slot is as long as the slot says, whatever else about
    /// it is right.
    #[test]
    fn a_shock_stands_in_its_slot_at_its_length() {
        const SHOCK: &str = "rc4wd-king-dual-spring-110";
        const SHORTER: &str = "rc4wd-bilstein-sz-100";
        const BAR: &str = "rc4me-dogbone-8x150";
        let mut layout = layout();
        let place = json!({ "part": "shock", "on": { "skeleton": "bay" } });
        layout.slots.push(
            serde_json::from_value(json!({
                "id": "shock", "name": "Shock", "kinds": ["shock"], "place": place,
                "length": "18 * gap" }))
            .unwrap(),
        );
        layout.rules.push(
            serde_json::from_value(json!({ "id": "shock", "text": "The shock is half pushed.",
                "checks": [{ "kind": "stands", "slot": "shock", "travel": "3 * gap" }] }))
            .unwrap(),
        );
        assert!(layout.quantities().contains(&("shock", &"3 * gap".into())));
        assert!(layout.quantities_mut().iter().any(|q| *q == "3 * gap"));
        let slot = layout.slot("shock").unwrap();
        let named = slot.quantities();
        assert_eq!(named, [("length".to_string(), "18 * gap")]);
        assert!(layout.quantities_mut().iter().any(|q| *q == "18 * gap"));

        let mut state = state();
        let mut change = ChangeSet::default().set_layout(layout);
        for id in [SHOCK, SHORTER, BAR] {
            let spec = acw_rules::component::builtin_component(id).unwrap();
            change = change.set_component(id, serde_json::to_value(spec.unwrap()).unwrap());
        }
        let stood: Placement = serde_json::from_value(place).unwrap();
        state
            .apply(
                &change
                    .set_part("shock", carried::graph("shock", SHOCK, "slot.why"))
                    .set_placement("shock", stood),
            )
            .unwrap();
        let mut miss = |component: &str, length: Option<&str>| {
            let mut graph = carried::graph("shock", component, "slot.why");
            if let Some(length) = length {
                graph["features"][0]["length"] = json!(length);
            }
            let change = ChangeSet::default().set_part("shock", graph);
            state.apply(&change).unwrap();
            let misses = state.layout().misses(&state);
            misses.first().map(|(_, miss)| miss.clone())
        };
        let out = |is_mm: f64| {
            let asked = Some(90.0);
            Some(Miss::Out {
                is_mm,
                least_mm: asked,
                most_mm: asked,
            })
        };
        assert_eq!(miss(SHOCK, Some("90 mm")), None);
        assert_eq!(miss(SHOCK, Some("gap * 18")), None);
        assert_eq!(miss(SHOCK, Some("95 mm")), out(95.0));
        // Without a length it is pulled out.
        assert_eq!(miss(SHOCK, None), out(110.0));
        assert_eq!(miss(BAR, None), out(150.0));
        // Another shock is as long there, and comes to its end 10 mm further.
        let Some(Miss::Out {
            is_mm,
            least_mm: Some(least_mm),
            most_mm: None,
        }) = miss(SHORTER, Some("90 mm"))
        else {
            panic!("it has no room left");
        };
        assert_eq!((is_mm, least_mm), (10.0, 15.0));
        // The project's file no longer says what it is.
        assert!(matches!(miss("gone", None), Some(Miss::Unreadable { .. })));
        // A part of the user's own is as long as they drew it.
        let printed = json!({ "schema_version": 1, "part": "shock", "bodies": [], "features": [] });
        state
            .apply(&ChangeSet::default().set_part("shock", printed))
            .unwrap();
        assert_eq!(state.layout().misses(&state), []);
    }

    /// A housing brings its differential to the slot that has one, wherever
    /// the axle leaves it free to stand, and the rules hold it to the rest.
    #[test]
    fn a_part_brings_the_component_of_a_slot() {
        let mut layout = layout();
        let place = json!({ "part": "differential", "anchor": { "axis": "Z" },
                            "on": { "skeleton": "rear_axle" },
                            "offset": ["0 mm", "-3 * gap", "0 mm"] });
        layout.slots.push(
            serde_json::from_value(json!({ "id": "differential", "name": "Differential",
                "kinds": ["differential"], "place": place }))
            .unwrap(),
        );
        layout.rules.push(
            serde_json::from_value(
                json!({ "id": "differential", "text": "It sits in the middle.",
                "checks": [{ "kind": "stands", "slot": "differential", "slide": "gap / 5" }] }),
            )
            .unwrap(),
        );
        let bought = |id: &str, side: &str| {
            json!({ "schema_version": 1, "id": id, "maker": "", "model": id,
                "category": "differential",
                "envelope": { "shape": "cylinder", "diameter_mm": 38.0, "length_mm": 30.0,
                              "measured": true },
                "shaft": { "diameter_mm": 10.0, "length_mm": 8.5, "side": side,
                           "measured": true } })
        };
        let mut state = state();
        let motor = acw_rules::component::builtin_component("mabuchi-rs-540sh").unwrap();
        let change = ChangeSet::default()
            .set_layout(layout)
            .set_component("diff", bought("diff", "both"))
            .set_component("one-way", bought("one-way", "away"))
            .set_component("motor", serde_json::to_value(motor.unwrap()).unwrap());
        state.apply(&change).unwrap();
        // The housing with `component` in it, standing `along` the axle.
        let mut with = |component: serde_json::Value, along: &str| {
            let mut feature = json!({ "id": "held", "type": "component", "intent": "why",
                                      "component": "diff" });
            let fields = feature.as_object_mut().unwrap();
            fields.extend(component.as_object().unwrap().clone());
            let sketch = json!({ "id": "s", "type": "sketch", "intent": "why",
                "on": { "plane": "XY" }, "entities": [{ "id": "c", "circle": { "d": "5 mm" } }] });
            let graph = json!({ "schema_version": 1, "part": "housing", "bodies": [],
                                "features": [sketch, feature] });
            let stands: Placement = serde_json::from_value(json!({ "part": "housing",
                "on": { "skeleton": "rear_axle" }, "offset": ["0 mm", along, "0 mm"] }))
            .unwrap();
            let change = ChangeSet::default().set_part("housing", graph);
            state
                .apply(&change.set_placement("housing", stands))
                .unwrap();
            let values = state.params().evaluate();
            let layout = state.layout();
            let brought = layout.brings("differential", &state, &values);
            let held = layout.holds("differential", &state, &values);
            assert_eq!(held, brought.as_ref().map(|(it, _)| it.component.clone()));
            let past = brought.map(|(it, past)| {
                assert_eq!(
                    (it.part, it.place, &*it.feature),
                    ("housing", "housing", "held")
                );
                (past * 1e6).round() / 1e6
            });
            (past, layout.misses(&state).len())
        };
        // The plane XZ faces along -Y, so it is the other way round than in
        // the slot, in the same room. Turned about the axle it is the same.
        let xz = json!({ "plane": "XZ" });
        let middle = json!({ "on": xz, "offset": "-15 mm" });
        assert_eq!(with(middle.clone(), "0 mm"), (Some(0.0), 0));
        let turned = json!({ "on": xz, "offset": "-3 * gap", "turn": "35 deg" });
        assert_eq!(with(turned, "0 mm"), (Some(0.0), 0));
        let as_there = json!({ "on": { "plane": "XZ", "offset": "10 mm" }, "offset": "5 mm",
                               "reverse": true });
        assert_eq!(with(as_there.clone(), "0 mm"), (Some(0.0), 0));
        // Along the axle, as far as the rule lets it.
        assert_eq!(with(middle.clone(), "0.9 mm"), (Some(0.9), 0));
        assert_eq!(with(middle.clone(), "-4 mm"), (Some(4.0), 1));
        // One whose shaft comes out on one side goes one way round.
        let with_id = |mut component: serde_json::Value, id: &str| {
            component["component"] = json!(id);
            component
        };
        assert_eq!(with(with_id(as_there, "one-way"), "0 mm"), (Some(0.0), 0));
        assert_eq!(with(with_id(middle.clone(), "one-way"), "0 mm"), (None, 0));
        // Beside the axle, across it, of another kind, on a face or put away
        // it is not the slot's.
        for other in [
            json!({ "on": xz, "offset": "-15 mm", "at": ["2 mm", "0 mm"] }),
            json!({ "on": { "plane": "YZ" }, "offset": "-15 mm" }),
            with_id(middle.clone(), "motor"),
            with_id(middle.clone(), "nobody"),
            json!({ "on": { "face": "body.end" }, "offset": "-15 mm" }),
            json!({ "on": xz, "offset": "-15 mm", "suppressed": true }),
            json!({ "on": xz, "offset": "nobody" }),
        ] {
            assert_eq!(with(other.clone(), "0 mm"), (None, 0), "{other}");
        }

        // Beside one that stands there by itself, there are two.
        with(middle, "0 mm");
        let values = state.params().evaluate();
        assert_eq!(state.layout().doubled(&state, &values), []);
        let alone = carried::graph("differential", "diff", "slot.why");
        let stands: Placement = serde_json::from_value(place).unwrap();
        let change = ChangeSet::default().set_part("differential", alone);
        state
            .apply(&change.set_placement("differential", stands.clone()))
            .unwrap();
        let twice = state.layout().doubled(&state, &values);
        assert_eq!(twice.len(), 1);
        assert_eq!(
            (&*twice[0].0.id, twice[0].1.part),
            ("differential", "housing")
        );
        // One that was put elsewhere is not in the slot.
        let aside = Placement {
            offset: Some(["90 mm", "0 mm", "0 mm"].map(str::to_string)),
            ..stands
        };
        state
            .apply(&ChangeSet::default().set_placement("differential", aside))
            .unwrap();
        assert_eq!(state.layout().doubled(&state, &values), []);
    }

    /// A mount holds its motor on the front of its wall. Beside the slot, or
    /// where nobody knows, the slot stays empty and says why.
    #[test]
    fn an_empty_slot_says_what_a_part_holds_beside_it() {
        let bought = |id: &str| {
            let spec = acw_rules::component::builtin_component(id).unwrap();
            serde_json::to_value(spec.unwrap()).unwrap()
        };
        const MOTOR: &str = "hobbywing-quicrun-3652sl-g2";
        let mut other = bought(MOTOR);
        other["id"] = json!("camera");
        other["category"] = json!("other");
        let mut layout = layout();
        // Two more slots that would take it, and one of them a camera too.
        for (id, on, held_by) in [
            ("spare", "bay", None),
            ("camera", "front_axle", Some("lookout")),
        ] {
            let mut slot = json!({ "id": id, "name": id, "kinds": ["motor_brushless", "other"],
                "place": { "part": id, "on": { "skeleton": on } } });
            if let Some(held_by) = held_by {
                slot["held_by"] = json!(held_by);
            }
            layout.slots.push(serde_json::from_value(slot).unwrap());
        }
        let mut state = state();
        let change = ChangeSet::default()
            .set_layout(layout)
            .set_component(MOTOR, bought(MOTOR))
            .set_component("camera", other);
        state.apply(&change).unwrap();
        // A mount, the part `part`, holds `component` 20 mm up on its `face`.
        // It stands with that on the axis of the motor, but for `place`.
        let mount = |part: &str, component: &str, face: &str, place: serde_json::Value| {
            let graph = json!({ "schema_version": 1, "part": part, "bodies": [], "features": [
                { "id": "s", "type": "sketch", "intent": "why", "on": { "plane": "XZ" },
                  "entities": [{ "id": "c", "circle": { "d": "50 mm" } }] },
                { "id": "wall", "type": "extrude", "intent": "why", "profile": "s",
                  "distance": "gap", "direction": "reverse", "operation": "new" },
                { "id": "held", "type": "component", "intent": "why", "component": component,
                  "on": { "face": face }, "at": ["0 mm", "20 mm"] }] });
            let mut stands = json!({ "part": part, "on": { "skeleton": "motor_axis" },
                "offset": ["0 mm", "0 mm", "-20 mm"], "turn": ["0 deg", "0 deg", "180 deg"] });
            for (field, value) in place.as_object().unwrap() {
                stands[field] = value.clone();
            }
            ChangeSet::default()
                .set_part(part, graph)
                .set_placement(part, serde_json::from_value(stands).unwrap())
        };
        let said = |state: &ProjectState| -> Vec<(String, String, String)> {
            let values = state.params().evaluate();
            let beside = state.layout().beside(state, &values);
            let lines = beside.into_iter().map(|(slot, (it, why))| {
                assert_eq!(state.layout().holds(slot, state, &values), None);
                (slot.to_string(), it.part.to_string(), why.to_string())
            });
            lines.collect()
        };
        let mut with = |place: serde_json::Value| {
            let change = mount("motor_mount", MOTOR, "wall.start", place);
            state.apply(&change).unwrap();
            let values = state.params().evaluate();
            let held = state.layout().holds("motor", &state, &values);
            (held, said(&state))
        };
        let line = |why: &str| {
            vec![(
                "motor".to_string(),
                "motor_mount".to_string(),
                why.to_string(),
            )]
        };
        // The wall is upright, and the motor's shaft goes through it along the
        // axis, wherever along it the mount stands.
        let filled = (Some(MOTOR.to_string()), vec![]);
        assert_eq!(with(json!({})), filled);
        assert_eq!(
            with(json!({ "offset": ["0 mm", "4 mm", "-20 mm"] })),
            filled
        );
        // Upside down, the motor looks the same way, on the same axis.
        let over = json!({ "offset": ["0 mm", "0 mm", "20 mm"],
                           "turn": ["180 deg", "0 deg", "0 deg"] });
        assert_eq!(with(over), filled);
        let turned = "it is turned another way than the slot has it";
        for (place, why) in [
            (
                json!({ "offset": ["0 mm", "4 mm", "-16 mm"] }),
                "it stands 4 mm beside the slot",
            ),
            (
                json!({ "offset": ["3 mm", "0 mm", "-24 mm"] }),
                "it stands 5 mm beside the slot",
            ),
            (
                json!({ "offset": ["1e-5 mm", "0 mm", "-20 mm"] }),
                "it stands 0.01 mm beside the slot",
            ),
            (json!({ "turn": ["0 deg", "0 deg", "90 deg"] }), turned),
            (json!({ "turn": ["0 deg", "0 deg", "0 deg"] }), turned),
        ] {
            assert_eq!(with(place.clone()), (None, line(why)), "{place}");
        }
        // The back of its wall can hold it there as well, the right way round.
        let by_face = |flip: bool| {
            json!({ "anchor": { "face": "wall.end" }, "turn": ["0 deg", "0 deg", "0 deg"],
                    "flip": flip })
        };
        assert_eq!(with(by_face(true)), filled);
        assert_eq!(with(by_face(false)), (None, line(turned)));

        // On a side of the wall only the kernel knows where it is.
        let hidden = mount("motor_mount", MOTOR, "wall.side[c]", json!({}));
        state.apply(&hidden).unwrap();
        let [(slot, _, why)] = &said(&state)[..] else {
            panic!("one slot says so");
        };
        assert_eq!(slot, "motor");
        assert!(why.contains("once the part is built"), "{why}");
        // A second one like it is said of the next slot that would take it.
        let mut both = state.clone();
        let second = mount("other_mount", MOTOR, "wall.side[c]", json!({}));
        both.apply(&second).unwrap();
        let named = said(&both).into_iter();
        let named: Vec<(String, String)> = named.map(|(slot, part, _)| (slot, part)).collect();
        assert_eq!(named.len(), 2);
        assert_ne!(named[0].1, named[1].1);
        assert_eq!((&*named[0].0, &*named[1].0), ("motor", "spare"));
        // The part that is to hold a slot is said there, though another slot
        // is nearer. Anything else is said at the nearest.
        let away = json!({ "offset": ["0 mm", "0 mm", "30 mm"] });
        let named = mount("lookout", MOTOR, "wall.start", away.clone());
        state.apply(&named).unwrap();
        let slots = |state: &ProjectState| -> Vec<(String, String)> {
            let lines = said(state).into_iter();
            lines.map(|(slot, part, _)| (slot, part)).collect()
        };
        let pair = |slot: &str, part: &str| (slot.to_string(), part.to_string());
        assert_eq!(
            slots(&state),
            [pair("camera", "lookout"), pair("motor", "motor_mount")]
        );
        let nobody = mount(
            "bracket",
            MOTOR,
            "wall.start",
            json!({ "on": { "skeleton": "bay" } }),
        );
        state.apply(&nobody).unwrap();
        assert!(slots(&state).contains(&pair("spare", "bracket")));
        // What has no kind of its own is said only of the part that is to
        // hold the slot.
        for (part, there) in [("lookout", true), ("bracket", false)] {
            let camera = mount(part, "camera", "wall.start", away.clone());
            state.apply(&camera).unwrap();
            assert_eq!(
                slots(&state).iter().any(|(_, by)| by == part),
                there,
                "{part}"
            );
        }
        // Once the slot is full it says nothing.
        let alone = carried::graph("motor", MOTOR, "slot.why");
        let stands = state.layout().slot("motor").unwrap().place.clone();
        let change = ChangeSet::default().set_part("motor", alone);
        state.apply(&change.set_placement("motor", stands)).unwrap();
        assert!(!slots(&state).iter().any(|(slot, _)| slot == "motor"));
    }

    #[test]
    fn a_rule_the_user_let_go_of_is_checked_no_more() {
        let mut left = layout();
        left.rules[3].left = Some("A crawler, not a racer".into());
        let change = ChangeSet::default()
            .set_layout(left.clone())
            .set_parameter("gap", "4 mm");
        assert_eq!(misses(change), []);
        assert!(!left.quantities().iter().any(|(_, text)| *text == "gap"));
        // Its expressions still follow a new name, for the day it is back.
        assert!(left.quantities_mut().iter().any(|text| *text == "gap"));
    }

    #[test]
    fn a_change_of_it_comes_back_with_an_undo() {
        let mut state = state();
        let before = state.clone();
        let mut left = layout();
        left.rules[0].left = Some("Belt drive".into());
        let inverse = state
            .apply(&ChangeSet::default().set_layout(left.clone()))
            .unwrap();
        assert_eq!(state.layout(), &left);
        assert_eq!(before.diff(&state), ChangeSet::default().set_layout(left));
        state.apply(&inverse).unwrap();
        assert_eq!(state, before);
        let inverse = state
            .apply(&ChangeSet::default().set_layout(Layout::default()))
            .unwrap();
        assert!(state.layout().is_empty());
        state.apply(&inverse).unwrap();
        assert_eq!(state, before);
    }

    #[test]
    fn a_layout_that_makes_no_sense_is_refused() {
        let bad = |change: &dyn Fn(&mut Layout)| {
            let mut layout = layout();
            change(&mut layout);
            let err = ProjectState::new().apply(&ChangeSet::default().set_layout(layout));
            assert!(matches!(err, Err(Error::BadLayout { .. })), "{err:?}");
        };
        bad(&|l| l.id = "Car".into());
        bad(&|l| l.id = String::new());
        bad(&|l| l.name = " ".into());
        bad(&|l| l.slots.push(l.slots[0].clone()));
        bad(&|l| l.slots[0].place.part = "servo".into());
        bad(&|l| l.slots[0].held_by = Some("../mount".into()));
        bad(&|l| {
            l.slots[0].place.anchor = serde_json::from_value(json!({ "face": "a.end" })).unwrap();
        });
        let size = |slot: &str| SlotSize {
            slot: slot.into(),
            size: "diameter".into(),
            value: "36 mm".into(),
            of: "A motor".into(),
        };
        let mut sized = layout();
        sized.sizes.insert("motor_d".into(), size("motor"));
        assert_eq!(sized.problem(), None);
        bad(&|l| drop(l.sizes.insert("motor_d".into(), size("servo"))));
        bad(&|l| drop(l.sizes.insert("Motor".into(), size("motor"))));
        bad(&|l| l.rules.push(l.rules[0].clone()));
        bad(&|l| l.rules[0].text = "x".repeat(MAX_TEXT_CHARS + 1));
        bad(&|l| l.rules[0].left = Some(" ".into()));
        bad(&|l| l.rules[0].checks.clear());
        bad(&|l| l.slots.clear());
        bad(&|l| l.rules = vec![l.rules[0].clone(); MAX_ENTRIES + 1]);
        bad(&|l| l.sources[0].url = "http://example.org".into());
    }
}

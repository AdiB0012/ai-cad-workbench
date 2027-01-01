//! What the whole car weighs, where its weight sits and what its axles carry,
//! on the gate (F-406; architecture, "The vehicle's balance").
//!
//! The arithmetic is in [`acw_checks::balance`] and [`acw_checks::cable`].
//! Here is what goes into it:
//!
//! - **A printed part weighs its estimate** ([`crate::mass`]), a component what
//!   its spec says, and a screw, nut, insert, bearing or shaft what its size
//!   comes to ([`acw_core::gist::Item::mass_g`]).
//! - **Only what stands somewhere counts**, at each of its places. So the sum
//!   is the sum of what the centre is the centre of.
//! - **What is not in the sum is named**, with why ([`Uncounted`]): a
//!   component whose spec has no weight, a part that stands nowhere, a screw
//!   that nobody drew. A sum that leaves something out says so.
//!
//! Nothing is rebuilt and nothing is stored: the model holds the wanted split
//! as a parameter ([`WANTED`]) and which components are connected.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use acw_checks::balance::{Load, Rests, Split, Together, together};
use acw_checks::cable;
use acw_core::assembly::{On, Pose};
use acw_core::cables::End;
use acw_core::gist::{self, Item};
use acw_core::shopping::{needed, pieces};
use acw_core::{Dimension, Evaluation, ProjectState, carried};
use acw_rules::component::Component;
use acw_rules::component::room::Plug;
use acw_rules::standard::weight::ACCURACY_PCT;
use serde::Serialize;
use serde_json::Value;

use super::apart::batteries_in;
use super::collisions::components_in;
use super::places::Placed;
use super::vehicle::laid_out;
use super::{Gate, Request, is_imported, point};
use crate::mass::{self, Missing, weigh};

/// The parameter that holds the share of the weight the front axle is to
/// carry, in %, as [`crate::geometry::Vehicle`] has its limits in others.
pub const WANTED: &str = "front_weight_pct";

/// How far the split may lie from the wanted one and still be it, in points: a
/// kitchen scale under each axle tells no closer.
pub const HOLDS_POINTS: f64 = 1.0;

/// What goes with the weight of a car.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Balance {
    /// Something has a place, so there is something to weigh.
    pub placed: bool,
    /// A rebuild is waited for, and what is here is without it.
    pub waits: bool,
    /// All that weighs, where it stands.
    pub all: Option<Together>,
    pub printed: Sum,
    pub components: Sum,
    /// Screws, nuts, heat inserts, bearings and shafts.
    pub standard: Sum,
    /// What is not in the sum.
    pub missing: Vec<Uncounted>,
    pub axles: AxleLoads,
    /// The share the front axle is wanted to carry, in %.
    pub wanted_pct: Option<f64>,
    /// How far the front axle is above it, in points, below zero for too
    /// little. None while it holds, or while nothing is wanted.
    pub off_points: Option<f64>,
    pub batteries: Vec<Battery>,
    pub cables: Vec<CableNow>,
    /// The components a cable can go to.
    pub ends: Vec<EndNow>,
}

/// Several things of one sort.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Sum {
    pub mass_g: f64,
    pub count: u32,
}

impl Sum {
    fn add(&mut self, mass_g: f64, count: u32) {
        self.mass_g += mass_g;
        self.count = self.count.saturating_add(count);
    }
}

/// Something that is not in the sum.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Uncounted {
    pub why: NoWeight,
    /// The part itself, or the one that holds `item`. None for something to
    /// buy that no part holds.
    pub part: Option<String>,
    pub item: Option<Item>,
    pub count: u32,
    /// What all of them weigh, where that is known all the same.
    pub mass_g: Option<f64>,
}

/// Why something is not in the sum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NoWeight {
    /// Nobody said what it weighs: a component whose spec has no weight, a
    /// bought gear, a file somebody brought in.
    Unknown,
    /// The part is made for no printer and material.
    NoTarget,
    /// Its rebuild failed.
    NotBuilt,
    /// Its rebuild is still to come.
    Waits,
    /// It has no body yet.
    Empty,
    /// The estimate cannot be made with its target.
    Refused,
    /// It has no place in the car, or fewer than there are pieces of it.
    Nowhere,
    /// A hole asks for it, and nobody drew it.
    NotDrawn,
}

impl From<Missing> for NoWeight {
    fn from(why: Missing) -> Self {
        match why {
            Missing::Waits => Self::Waits,
            Missing::NotBuilt => Self::NotBuilt,
            Missing::Empty => Self::Empty,
            Missing::NoTarget => Self::NoTarget,
            Missing::Refused => Self::Refused,
        }
    }
}

/// The two axles and what they carry.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AxleLoads {
    /// No two wheels stand behind each other, and the skeleton has no axles
    /// either.
    #[default]
    None,
    /// The car stands on more than two, and what each carries depends on its
    /// springs.
    More,
    Two {
        #[serde(flatten)]
        rests: Rests,
        /// Where each axle's load goes into the ground, in the middle of the
        /// car.
        rear_at_mm: [f64; 3],
        front_at_mm: [f64; 3],
        /// Taken from the wheels, and not from the skeleton.
        from_wheels: bool,
        /// None while nothing weighs.
        split: Option<Split>,
        /// How far the centre of mass is ahead of the rear axle, to the left
        /// of the middle, and above the ground.
        centre: Option<Centre>,
    },
}

/// The centre of mass as a driver sees it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Centre {
    pub ahead_mm: f64,
    pub left_mm: f64,
    pub above_mm: f64,
}

/// A battery in the car: the one heavy thing that can still go somewhere else.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Battery {
    pub place: String,
    pub part: String,
    /// The feature that holds it, for one that sits in a part.
    pub item: Option<String>,
    pub mass_g: Option<f64>,
    /// Its middle.
    pub at_mm: [f64; 3],
    /// By how many points the front axle gains when it goes 10 mm ahead.
    pub points_per_10_mm: Option<f64>,
    /// How far ahead it goes to meet the wanted split, below zero for back.
    /// None where it would have to go past an axle, or nothing is wanted.
    pub to_wanted_mm: Option<f64>,
    /// It stands on the skeleton by itself, so it can be pushed.
    pub moves: bool,
}

/// A component a cable can go to.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EndNow {
    pub place: String,
    pub item: Option<String>,
    pub component: Item,
    /// Its spec says where a cable leaves it. Else it is taken to be its
    /// middle.
    pub plug_known: bool,
}

/// A cable, and how long it has to be.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CableNow {
    pub name: String,
    pub from: End,
    pub to: End,
    pub margin_pct: f64,
    /// None while one of its ends stands nowhere.
    pub run: Option<Run>,
}

/// The way a cable takes.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Run {
    pub way_mm: f64,
    /// The way with its margin, rounded up: the length to cut.
    pub cut_mm: f64,
    pub corners: Vec<[f64; 3]>,
    /// Both specs say where the cable leaves.
    pub plugs_known: bool,
}

/// What one piece of a part brings with it, in the part's own space.
#[derive(Clone, Default)]
struct Piece {
    printed: Option<Load>,
    components: Vec<Load>,
    standard: Vec<(Load, u32)>,
    missing: Vec<Uncounted>,
    waits: bool,
}

/// Something with a plug, where it stands in the project.
struct Socket {
    end: End,
    component: Item,
    plug: cable::Plug,
}

/// The two balances asked for last, the newest first: that of the project and
/// that of a change that waits. A command that alters nothing asks for both
/// again, and to weigh a car of 150 parts takes a tenth of a second (NF-05).
#[derive(Default)]
pub(super) struct Weighed(VecDeque<Known>);

/// A balance with all that it was worked out from.
struct Known {
    state: ProjectState,
    never: BTreeSet<String>,
    /// [`Gate::turns`] at that time.
    turns: u64,
    balance: Balance,
}

impl Gate {
    /// The balance of the car in `state`, from the kept rebuilds. A part in
    /// `never` will have none.
    pub fn balance(&mut self, state: &ProjectState, never: &BTreeSet<String>) -> Balance {
        let turns = self.turns;
        let known = (self.weighed.0.iter())
            .position(|one| one.turns == turns && one.never == *never && one.state == *state);
        let known = match known.and_then(|at| self.weighed.0.remove(at)) {
            Some(known) => known,
            None => Known {
                state: state.clone(),
                never: never.clone(),
                turns,
                balance: self.weigh_all(state, never),
            },
        };
        let balance = known.balance.clone();
        self.weighed.0.truncate(1);
        self.weighed.0.push_front(known);
        balance
    }

    fn weigh_all(&mut self, state: &ProjectState, never: &BTreeSet<String>) -> Balance {
        let values = state.params().evaluate();
        let mut found = Balance::default();
        let mut each: BTreeMap<String, Piece> = BTreeMap::new();
        let mut stand: BTreeMap<String, u32> = BTreeMap::new();
        let (mut loads, mut sockets) = (Vec::new(), Vec::new());
        let mut batteries: Vec<(Battery, Option<Load>)> = Vec::new();
        for (place, placed) in self.places(state) {
            let Some(placement) = state.placement(&place) else {
                continue;
            };
            let part = placement.part.as_str();
            let pose = match placed {
                Placed::At(pose) => pose,
                Placed::Waits if !never.contains(part) => {
                    found.waits = true;
                    // It comes once its part is rebuilt.
                    *stand.entry(part.to_string()).or_default() += 1;
                    continue;
                }
                Placed::Waits | Placed::Nowhere(_) => continue,
            };
            found.placed = true;
            *stand.entry(part.to_string()).or_default() += 1;
            if !each.contains_key(part) {
                let piece = self.piece(state, part, &values, never);
                found.waits |= piece.waits;
                each.insert(part.to_string(), piece);
            }
            let piece = &each[part];
            let there = |load: &Load| Load {
                centre_mm: pose.apply(load.centre_mm),
                ..*load
            };
            if let Some(load) = &piece.printed {
                found.printed.add(load.mass_g, 1);
                loads.push(there(load));
            }
            for load in &piece.components {
                found.components.add(load.mass_g, 1);
                loads.push(there(load));
            }
            for (load, count) in &piece.standard {
                found.standard.add(load.mass_g, *count);
                loads.push(there(load));
            }
            for held in self.held(state, part, &values, &place) {
                let at_mm = pose.apply(held.middle_mm);
                if held.battery {
                    let load = held.mass_g.map(|mass_g| Load {
                        mass_g,
                        centre_mm: at_mm,
                        off_pct: 0.0,
                    });
                    let on_skeleton = matches!(placement.on, On::Skeleton(_));
                    let battery = Battery {
                        place: place.clone(),
                        part: part.to_string(),
                        item: held.item.clone(),
                        mass_g: held.mass_g,
                        at_mm,
                        points_per_10_mm: None,
                        to_wanted_mm: None,
                        moves: held.item.is_none() && on_skeleton,
                    };
                    batteries.push((battery, load));
                }
                sockets.push(Socket {
                    end: End {
                        place: place.clone(),
                        item: held.item,
                    },
                    component: held.component,
                    plug: held
                        .plug
                        .map_or(cable::Plug { at_mm, out: None }, |(plug, seat)| {
                            in_project(&plug, &seat, &pose)
                        }),
                });
            }
        }
        if found.placed {
            found.missing = missing(state, &values, &each, &stand);
        }
        found.all = together(&loads);
        found.axles = self.rest(state, &values, never, &loads, found.all.as_ref());
        let wanted = state.params().source(WANTED).is_some();
        found.wanted_pct = values.resolve(WANTED, Dimension::NONE).ok();
        found.wanted_pct = found.wanted_pct.filter(|_| wanted);
        if let (Some(all), AxleLoads::Two { rests, split, .. }) = (&found.all, &found.axles) {
            let short = split.as_ref().zip(found.wanted_pct);
            let short = short.map(|(split, wanted)| split.front_pct - wanted);
            found.off_points = short.filter(|off| off.abs() > HOLDS_POINTS);
            for (battery, load) in &mut batteries {
                let Some(load) = load else { continue };
                let points = rests.points(load.mass_g, all.mass_g, 10.0);
                battery.points_per_10_mm = Some(points);
                battery.to_wanted_mm = short
                    .map(|off| 0.0 - off / points * 10.0)
                    .filter(|mm| rests.between(load.centre_mm[rests.along] + mm * rests.ahead()));
            }
        }
        found.batteries = batteries.into_iter().map(|(battery, _)| battery).collect();
        found.cables = state
            .cables()
            .map(|(name, cable)| {
                let at = |end: &End| sockets.iter().find(|socket| socket.end == *end);
                let ends = at(&cable.from).zip(at(&cable.to));
                CableNow {
                    name: name.to_string(),
                    from: cable.from.clone(),
                    to: cable.to.clone(),
                    margin_pct: cable.margin_pct(),
                    run: ends.map(|(from, to)| {
                        let corners = cable::way(&from.plug, &to.plug);
                        let way_mm = cable::length_mm(&corners);
                        Run {
                            way_mm,
                            cut_mm: cable::cut_mm(way_mm, cable.margin_pct()),
                            corners,
                            plugs_known: from.plug.out.is_some() && to.plug.out.is_some(),
                        }
                    }),
                }
            })
            .collect();
        found.ends = (sockets.into_iter())
            .map(|socket| EndNow {
                place: socket.end.place,
                item: socket.end.item,
                component: socket.component,
                plug_known: socket.plug.out.is_some(),
            })
            .collect();
        found
    }

    /// What one piece of `part` weighs, and what of it nobody knows.
    fn piece(
        &mut self,
        state: &ProjectState,
        part: &str,
        values: &Evaluation,
        never: &BTreeSet<String>,
    ) -> Piece {
        let mut piece = Piece::default();
        let under = gist::stand_under(state, part, values);
        let lacks = |why, item: Option<&Item>, count| Uncounted {
            why,
            part: Some(part.to_string()),
            item: item.cloned(),
            count,
            mass_g: None,
        };
        // A component by itself needs no rebuild: its spec has it all.
        let alone = carried::carried(state, part).is_some();
        let rebuilt = if alone {
            None
        } else {
            let kept = match Self::request(state, part, values) {
                Request::Made(build) => self.kept(build.key()),
                Request::Absent | Request::Refused(_) => {
                    piece.missing.push(lacks(NoWeight::NotBuilt, None, 1));
                    return piece;
                }
            };
            match kept {
                Some(Ok(rebuilt)) => Some(rebuilt),
                None if !never.contains(part) => {
                    piece.waits = true;
                    piece.missing.push(lacks(NoWeight::Waits, None, 1));
                    return piece;
                }
                None | Some(Err(_)) => {
                    piece.missing.push(lacks(NoWeight::NotBuilt, None, 1));
                    return piece;
                }
            }
        };
        if let Some(rebuilt) = &rebuilt {
            match printed(state, part, rebuilt) {
                // Nobody said what a bought one is made of.
                Ok(_) | Err(Missing::NoTarget | Missing::Refused) if state.is_bought(part) => {
                    piece.missing.push(lacks(NoWeight::Unknown, None, 1));
                }
                Ok(load) => piece.printed = Some(load),
                // A part that only holds bought ones prints nothing.
                Err(Missing::Empty) if !under.is_empty() || has_import(rebuilt) => {}
                Err(why) => piece.missing.push(lacks(why.into(), None, 1)),
            }
            if has_import(rebuilt) {
                piece.missing.push(lacks(NoWeight::Unknown, None, 1));
            }
        }
        let specs: BTreeMap<String, Component> = components_in(state, part).into_iter().collect();
        for (feature, items) in &under {
            let entry = rebuilt.as_ref().map(|r| &r["standard_parts"][feature]);
            let drawn = entry.and_then(|entry| point(entry.get("centre_mm")?));
            for (item, count) in items {
                let spec = item
                    .component
                    .is_some()
                    .then(|| specs.get(feature))
                    .flatten();
                let mass_g = match spec {
                    Some(spec) => spec.mass.as_ref().map(|mass| mass.g),
                    None => item.mass_g(),
                };
                let centre = drawn.or_else(|| spec.filter(|_| alone)?.middle_mm());
                let (Some(mass_g), Some(centre_mm)) = (mass_g, centre) else {
                    piece
                        .missing
                        .push(lacks(NoWeight::Unknown, Some(item), *count));
                    continue;
                };
                // Copies of screws and nuts together have one middle, by their
                // volume. They are of one steel, so it is that of their mass.
                let load = |off_pct| Load {
                    mass_g: mass_g * f64::from(*count),
                    centre_mm,
                    off_pct,
                };
                if item.component.is_some() {
                    piece.components.push(load(0.0));
                } else {
                    piece.standard.push((load(ACCURACY_PCT), *count));
                }
            }
        }
        piece
    }

    /// The components that `part` holds or is, where they are in it at the
    /// place `place`.
    fn held(
        &mut self,
        state: &ProjectState,
        part: &str,
        values: &Evaluation,
        place: &str,
    ) -> Vec<Held> {
        let specs = components_in(state, part);
        if specs.is_empty() {
            return Vec::new();
        }
        let batteries = batteries_in(state, part);
        let under = gist::stand_under(state, part, values);
        let named = |feature: &str| {
            let items = under.get(feature)?;
            items.first().map(|(item, _)| item.clone())
        };
        if let Some(only) = carried::carried(state, part) {
            let spec = carried::set_at(state, values, place).ok();
            let held = spec.zip(named(only.feature)).map(|(spec, component)| Held {
                item: None,
                component,
                battery: !batteries.is_empty(),
                mass_g: spec.mass.as_ref().map(|mass| mass.g),
                middle_mm: spec.middle_mm().unwrap_or_default(),
                plug: Some((spec.plug(), Seat::AS_IT_COMES)),
            });
            return held.into_iter().collect();
        }
        let kept = match Self::request(state, part, values) {
            Request::Made(build) => self.kept(build.key()),
            Request::Absent | Request::Refused(_) => None,
        };
        let Some(Ok(rebuilt)) = kept else {
            return Vec::new();
        };
        let held = specs.into_iter().filter_map(|(feature, spec)| {
            let entry = rebuilt["standard_parts"].get(&feature)?;
            let seat = Seat::of(&feature, entry, &spec);
            Some(Held {
                component: named(&feature)?,
                battery: batteries.contains(&feature),
                mass_g: spec.mass.as_ref().map(|mass| mass.g),
                middle_mm: point(entry.get("centre_mm")?)?,
                plug: seat.map(|seat| (spec.plug(), seat)),
                item: Some(feature),
            })
        });
        held.collect()
    }

    /// What the car stands on, and how `loads` rest there.
    fn rest(
        &mut self,
        state: &ProjectState,
        values: &Evaluation,
        never: &BTreeSet<String>,
        loads: &[Load],
        all: Option<&Together>,
    ) -> AxleLoads {
        let wheels = self.axles_of(state, values, never);
        let (ground, ends) = laid_out(state, values);
        let (rests, middle, from_wheels) = match (wheels.axles.as_slice(), ends) {
            ([rear, front], _) => {
                let across = 1 - wheels.along;
                let side = |axle: &acw_checks::vehicle::Axle| {
                    let sum: f64 = axle.wheels.iter().map(|w| w.middle_mm[across]).sum();
                    sum / axle.wheels.len() as f64
                };
                let rests = Rests {
                    along: wheels.along,
                    rear_mm: rear.at_mm,
                    front_mm: front.at_mm,
                };
                (rests, (side(rear) + side(front)) / 2.0, true)
            }
            ([_, _, _, ..], _) => return AxleLoads::More,
            (_, Some([rear, front])) => {
                let apart = |i: usize| (front[i] - rear[i]).abs();
                let along = usize::from(apart(1) > apart(0));
                let rests = Rests {
                    along,
                    rear_mm: rear[along],
                    front_mm: front[along],
                };
                (rests, (rear[1 - along] + front[1 - along]) / 2.0, false)
            }
            _ => return AxleLoads::None,
        };
        if !rests.stand_apart() {
            return AxleLoads::None;
        }
        // Left of somebody who looks ahead: +Y for a car along +X, and -X for
        // one along +Y.
        let left = if rests.along == 0 { 1.0 } else { -1.0 } * rests.ahead();
        let centre = all.map(|all| Centre {
            ahead_mm: (all.centre_mm[rests.along] - rests.rear_mm) * rests.ahead(),
            left_mm: (all.centre_mm[1 - rests.along] - middle) * left,
            above_mm: all.centre_mm[2] - ground,
        });
        let foot = |mm: f64| {
            let mut at = [ground; 3];
            (at[rests.along], at[1 - rests.along]) = (mm, middle);
            at
        };
        AxleLoads::Two {
            rests,
            rear_at_mm: foot(rests.rear_mm),
            front_at_mm: foot(rests.front_mm),
            from_wheels,
            split: rests.split(loads),
            centre,
        }
    }
}

/// A component in a part, or the part itself.
struct Held {
    item: Option<String>,
    component: Item,
    battery: bool,
    mass_g: Option<f64>,
    /// In the part's space.
    middle_mm: [f64; 3],
    plug: Option<(Plug, Seat)>,
}

/// How a component lies in its part, read off the faces the kernel named.
#[derive(Clone, Copy)]
struct Seat {
    pose: Pose,
    /// How it is turned about its own axis is known. A round body shows it
    /// nowhere.
    turned: bool,
}

impl Seat {
    const AS_IT_COMES: Self = Self {
        pose: Pose::AS_MODELED,
        turned: true,
    };

    fn of(feature: &str, entry: &Value, spec: &Component) -> Option<Self> {
        let frames = entry.get("frames")?;
        let face = |role: &str| {
            let frame = frames.get(format!("{feature}.{role}"))?;
            Some((point(frame.get("point")?)?, point(frame.get("direction")?)?))
        };
        let dot = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| a[i] * b[i]).sum::<f64>();
        let cross = |a: [f64; 3], b: [f64; 3]| -> [f64; 3] {
            std::array::from_fn(|i| {
                let (j, k) = ((i + 1) % 3, (i + 2) % 3);
                a[j] * b[k] - a[k] * b[j]
            })
        };
        let [[_, east], [_, north], [_, high]] = spec.extent_mm();
        let (top, up) = face("top")?;
        // Where the component's origin lies along each of its own axes.
        let lift = dot(top, up) - high;
        let (x, y, aside, turned) = match (face("side[east]"), face("side[north]")) {
            (Some((at_east, x)), Some((at_north, y))) => {
                let aside = [dot(at_east, x) - east, dot(at_north, y) - north];
                (x, y, aside, true)
            }
            _ => {
                let (on_axis, _) = face("outer")?;
                let least = (0..3).min_by(|i, j| up[*i].abs().total_cmp(&up[*j].abs()))?;
                let mut any = [0.0; 3];
                any[least] = 1.0;
                let x = cross(any, up);
                let long = dot(x, x).sqrt();
                let x = x.map(|c| c / long);
                let y = cross(up, x);
                (x, y, [dot(on_axis, x), dot(on_axis, y)], false)
            }
        };
        Some(Self {
            pose: Pose {
                rotation: std::array::from_fn(|i| [x[i], y[i], up[i]]),
                move_mm: std::array::from_fn(|i| x[i] * aside[0] + y[i] * aside[1] + up[i] * lift),
            },
            turned,
        })
    }
}

/// Where a cable leaves a component that lies so in a part at `pose`.
fn in_project(plug: &Plug, seat: &Seat, pose: &Pose) -> cable::Plug {
    let at = |point: [f64; 3]| pose.apply(seat.pose.apply(point));
    match plug.out {
        // On which side of a round body it leaves, its faces do not say.
        Some((way, _)) if !seat.turned && way[2] == 0.0 => cable::Plug {
            at_mm: at([0.0, 0.0, plug.at_mm[2]]),
            out: None,
        },
        Some((way, reach)) => {
            let (foot, tip) = (at([0.0; 3]), at(way));
            let way = std::array::from_fn(|i| tip[i] - foot[i]);
            cable::Plug {
                at_mm: at(plug.at_mm),
                out: Some((way, reach)),
            }
        }
        None => cable::Plug {
            at_mm: at(plug.at_mm),
            out: None,
        },
    }
}

/// What the bodies of `part` weigh, printed for its target.
fn printed(state: &ProjectState, part: &str, rebuilt: &Value) -> Result<Load, Missing> {
    // Whether there is a body says more than for what it would be printed.
    mass::bodies_of(rebuilt).map_err(|why| Missing::from(&why))?;
    let target = match crate::target::made_for(state, part) {
        Some((_, Ok(target))) => target,
        None | Some((_, Err(_))) => return Err(Missing::NoTarget),
    };
    let weight = weigh(rebuilt, &target, None).map_err(|why| Missing::from(&why))?;
    Ok(Load {
        mass_g: weight.mass_g,
        centre_mm: weight.centre_of_mass_mm,
        off_pct: weight.accuracy_pct,
    })
}

/// Whether a file was brought into the part to design around (F-700).
fn has_import(rebuilt: &Value) -> bool {
    let entries = rebuilt.get("standard_parts").and_then(Value::as_object);
    entries.is_some_and(|entries| entries.values().any(is_imported))
}

/// What of the project is not in the sum: what `each` part lacks at every
/// place it has in `stand`, the pieces that stand nowhere, and what nobody
/// drew.
fn missing(
    state: &ProjectState,
    values: &Evaluation,
    each: &BTreeMap<String, Piece>,
    stand: &BTreeMap<String, u32>,
) -> Vec<Uncounted> {
    let mut all: Vec<Uncounted> = Vec::new();
    for (part, piece) in each {
        let places = stand.get(part).copied().unwrap_or_default();
        all.extend(piece.missing.iter().map(|one| Uncounted {
            count: one.count.saturating_mul(places),
            ..one.clone()
        }));
    }
    for (part, count) in pieces(state, values) {
        // Its pieces stand where the whole part does (F-803).
        if acw_core::pieces::whole(state, &part).is_some() {
            continue;
        }
        let left = count.saturating_sub(stand.get(&part).copied().unwrap_or_default());
        if left > 0 {
            all.push(Uncounted {
                why: NoWeight::Nowhere,
                part: Some(part),
                item: None,
                count: left,
                mass_g: None,
            });
        }
    }
    let drawn = gist::bought(state, values);
    for wanted in needed(state, values).items {
        // A part of the project is drawn, and stands in the sum or is named there.
        if wanted.item.part.is_some() {
            continue;
        }
        let there = drawn.iter().find(|one| one.item == wanted.item);
        let left = (wanted.count).saturating_sub(there.map_or(0, |one| one.count));
        if left > 0 {
            all.push(Uncounted {
                why: NoWeight::NotDrawn,
                part: None,
                mass_g: wanted.item.mass_g().map(|g| g * f64::from(left)),
                item: Some(wanted.item),
                count: left,
            });
        }
    }
    all.sort_by_key(|one| one.why);
    all
}

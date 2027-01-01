//! Which placed parts run into each other while a joint moves, and how near
//! they come on the way (F-113; architecture, "Parts that meet on the way").
//!
//! The core moves the joints ([`acw_core::motion::ways`]) and the geometry
//! worker looks at two parts along the whole way. This module says which
//! joints go how far, which parts are to be looked at, and what the answers
//! come to:
//!
//! - **Each joint alone first**, through its whole range, with every other one
//!   in its place.
//! - **Then two together**, such as the steering and the suspension: the one
//!   through its range with the other at either end. Only for two parts which
//!   both joints move past each other. What a joint does alone is not told
//!   again.
//! - **Only what comes near.** Two parts that do not move past each other, or
//!   whose boxes stay apart all the way, are never looked at.
//! - **One way at a time.** Working out where the parts of a linkage go takes
//!   a moment, so the gate does it for one way and lets the window's other
//!   commands through before the next (NF-05).
//!
//! An answer is kept by the two shapes and by how the one goes past the other,
//! so a change asks only about the ways it alters, and an undo about none.
//! Nothing here changes the model or holds a commit (AD-17).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use acw_checks::motion::{self, Items, Swept};
use acw_core::ProjectState;
use acw_core::assembly::Pose;
use acw_core::motion::ways::{Drive, Locked, Track, Walk, Way, drives, locked, walk};
use acw_core::motion::{Asked, HALF, Kind, Link, OpenLoop, moved};
use acw_core::rebuild::sha256_hex;
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::checks::Failed;
use super::collisions::{NotCompared, Side, Solid, Standing, TakenIn, near, settled};
use super::loops::{links, poses, said, said_locked};
use super::places::{Corners, Jointed};
use super::{Gate, Run};
use crate::error::{ErrorCode, ToolError};

/// How many ways one question asks about at most. One takes the worker from
/// some milliseconds to a few seconds.
const BATCH: usize = 4;

/// Two parts that come nearer than this on the way have their smallest gap
/// told, when no clearance asks for more (mm).
const TOLD_MM: f64 = 5.0;

/// Two parts that go past each other by less than this stay as they are (mm).
const STAYS_MM: f64 = 0.02;

/// A gap that lacks no more than this (mm) has the clearance asked for, as
/// where the parts stand.
const ROUNDING_MM: f64 = 1e-6;

/// How many models' ways are remembered: the committed one, one that waits
/// for the user, and the one before a change.
const PLANS: usize = 3;

/// What two parts do on the way. Every point is in the project's space, with
/// the parts where the joints take them then.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Passes {
    /// They run into each other, first at this point.
    Hit { at_mm: [f64; 3] },
    /// They come this near, and no nearer.
    Close {
        gap_mm: f64,
        from_mm: [f64; 3],
        to_mm: [f64; 3],
    },
}

/// Two parts that meet, or nearly, once the joints are moved.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OnTheWay {
    pub a: Side,
    pub b: Side,
    #[serde(flatten)]
    pub how: Passes,
    /// What to move, and how far, to have the parts there: the one that goes
    /// through its range last.
    pub asked: Vec<Asked>,
}

/// How the parts go past each other, as far as it was looked at.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct OnTheWays {
    /// The air asked for between two parts.
    pub clearance_mm: Option<f64>,
    /// Where parts run into each other, the ones that do soonest first, and
    /// then where they come too near, the nearest first.
    pub findings: Vec<OnTheWay>,
    /// Of all that a joint brings nearer to each other and that does not
    /// collide, the two that come nearest, when that is near at all.
    pub nearest: Option<OnTheWay>,
    pub not_compared: Vec<NotCompared>,
    /// How many things move the parts: joints, and wheels that go up and
    /// down.
    pub moving_count: usize,
    /// How many ways of two parts are looked at, as far as they are known.
    pub pair_count: usize,
    /// How many of them wait for the worker, with one more for each way that
    /// is still to be worked out.
    pub waiting_count: usize,
    /// The placed parts that wait for their rebuild.
    pub waiting_parts: BTreeSet<String>,
}

impl OnTheWays {
    /// Every way was looked at.
    pub fn done(&self) -> bool {
        self.waiting_count == 0 && self.waiting_parts.is_empty()
    }

    /// With the same places named once, for the first reason: a list tells its
    /// lines apart by them. Two joints can wait for the same part.
    fn named_once(mut self) -> Self {
        let mut named = BTreeSet::new();
        let first = |one: &NotCompared| named.insert(one.places.clone());
        self.not_compared.retain(first);
        self
    }
}

/// What the gate remembers of the ways it asked about.
#[derive(Default)]
pub(super) struct Passing {
    answers: super::answers::Answers<Swept>,
    /// The one used last at the end.
    plans: Vec<Plan>,
}

/// What the worker is to be asked about some ways.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct WaysQuestion {
    keys: Vec<String>,
    /// How many steps each has.
    steps: Vec<usize>,
}

/// Everything the ways of one model come from.
#[derive(Clone, PartialEq)]
struct Origin {
    links: Vec<Link>,
    placed: BTreeMap<String, Pose>,
    /// The digest of the shape at each place.
    shapes: Vec<(String, String)>,
    clearance_mm: Option<f64>,
}

/// The ways of one model, worked out one after the other.
struct Plan {
    origin: Origin,
    ways: Vec<Planned>,
    drives: Vec<Drive>,
    open: Vec<OpenLoop>,
    locked: Vec<Locked>,
    /// The ways of two drives together were added.
    paired: bool,
}

/// One way, and what is to be looked at on it once that is worked out.
struct Planned {
    way: Way,
    /// Only these pairs of places, by their numbers; every one when `None`.
    only: Option<BTreeSet<(usize, usize)>>,
    looked: Option<Looked>,
}

struct Looked {
    walk: Walk,
    looks: Vec<Look>,
    /// Every pair that goes past each other, near or not.
    passing: BTreeSet<(usize, usize)>,
    /// The box each place goes through, and how far it goes from where it
    /// stands.
    reach: Vec<(Corners, f64)>,
}

/// Two places on one way.
struct Look {
    key: String,
    a: usize,
    b: usize,
    /// Where the second stands as seen from the first, at each step.
    at: Vec<Pose>,
    /// How far the rod of the shock at each is out.
    slides: [Option<Vec<f64>>; 2],
    balls: Vec<Value>,
    within_mm: f64,
    /// What the answer comes to, once it was read.
    read: Option<Arc<Read>>,
}

impl Look {
    /// Whether it is about one of `places`.
    fn concerns(&self, stage: &Stage, places: Option<&BTreeSet<String>>) -> bool {
        let of = |at: usize| places.is_none_or(|all| all.contains(&stage.standing[at].place));
        of(self.a) || of(self.b)
    }

    /// Whether the two do no more against each other than turn about the line
    /// through two points of the project, which is in both of them.
    fn only_turns_about(&self, line: &[[f64; 3]; 2], stage: &Stage) -> bool {
        line.iter().all(|point| {
            let [in_a, in_b] = [self.a, self.b].map(|at| {
                let back = Pose::AS_MODELED.seen_from(&stage.standing[at].pose);
                back.apply(*point)
            });
            let mut steps = self.at.iter();
            steps.all(|at| away(at.apply(in_b), in_a) <= STAYS_MM)
        })
    }
}

/// An answer in the project's space.
struct Read {
    met: Vec<(f64, OnTheWay)>,
    gap: Option<OnTheWay>,
    /// They share space where the way begins.
    standing: bool,
    failed: Option<String>,
}

impl Gate {
    /// Where the parts of `state` run into each other while its joints move,
    /// with `clearance_mm` of air asked for between them, without the parts
    /// `left_out` that never rebuild. With `places`, only what one of them has
    /// to do with. With `run`, what is not kept is worked out now; without, it
    /// waits.
    pub fn on_the_way(
        &mut self,
        state: &ProjectState,
        clearance_mm: Option<f64>,
        places: Option<&BTreeSet<String>>,
        left_out: &BTreeSet<String>,
        run: bool,
    ) -> OnTheWays {
        let mut trouble: BTreeMap<String, ToolError> = BTreeMap::new();
        let (mut out, solids) = match self.plan(state, clearance_mm, left_out, run) {
            Ok(solids) => (OnTheWays::default(), solids),
            Err(waits) => return waits.named_once(),
        };
        out.clearance_mm = clearance_mm;
        if run {
            while self.go_on(&solids) {}
            loop {
                let mut open = self.open_ways(true, &trouble);
                open.retain(|at| self.asked_of(*at, &solids, places));
                let Some((question, call)) = self.ways_call(&open, &solids) else {
                    break;
                };
                let answer = self.geometry.motion(&call);
                if let (Err(err), [key]) = (
                    self.keep_ways(&question, answer, false),
                    question.keys.as_slice(),
                ) {
                    trouble.insert(key.clone(), err);
                }
            }
        }
        let still = self.collisions(state, clearance_mm, None, false);
        self.read_ways(&mut out, &solids, places, &trouble, &still);
        out.named_once()
    }

    /// The next step towards [`Gate::on_the_way`] for the clearance the
    /// project asks for. `Some(None)` when it worked out one more way, which
    /// needs no worker, and `None` when nothing is left.
    pub fn on_the_way_next(
        &mut self,
        state: &ProjectState,
        left_out: &BTreeSet<String>,
    ) -> Option<Option<super::Question>> {
        let solids = self
            .plan(state, state.clearance_mm(), left_out, false)
            .ok()?;
        let open = self.open_ways(false, &BTreeMap::new());
        if let Some((question, call)) = self.ways_call(&open, &solids) {
            let part = call["parts"].as_object()?.values().next()?["part"].as_str()?;
            return Some(Some(super::Question::ways_past(
                part,
                question,
                call.clone(),
            )));
        }
        self.go_on(&solids).then_some(None)
    }

    /// Asks the gate's own worker what [`Gate::on_the_way_next`] asks, and
    /// says whether there was anything to do.
    pub fn move_next(&mut self, state: &ProjectState, left_out: &BTreeSet<String>) -> bool {
        match self.on_the_way_next(state, left_out) {
            None => false,
            Some(None) => true,
            Some(Some(question)) => {
                let answer = self.geometry.motion(question.call());
                // Why a way has no answer shows with it.
                let _ = self.answered(&question, answer);
                true
            }
        }
    }

    /// Whether `state` still asks for one of the ways in `question`, and
    /// nobody has its answer yet.
    pub(super) fn still_asks_ways(
        &mut self,
        state: &ProjectState,
        question: &WaysQuestion,
    ) -> bool {
        let clearance_mm = state.clearance_mm();
        let wanted = self.wanted_pairs(state, clearance_mm, None, Run::Kept);
        let placed = self.places(state);
        let joints = self.joints(state, &placed);
        let origin = Origin {
            links: links(state, &placed, &joints),
            placed: poses(&placed),
            shapes: shapes(&wanted.standing),
            clearance_mm,
        };
        let Passing { answers, plans } = &mut self.passing;
        let plan = plans.iter().find(|plan| plan.origin == origin);
        let looks = plan.into_iter().flat_map(Plan::looks);
        let asks: BTreeSet<&str> = looks.map(|look| look.key.as_str()).collect();
        let mut keys = question.keys.iter();
        keys.any(|key| asks.contains(key.as_str()) && answers.get(key).is_none())
    }

    /// Keeps what the worker said about the ways of `question`.
    pub(super) fn ways_answered(
        &mut self,
        question: &WaysQuestion,
        answer: Result<Value, ToolError>,
    ) -> Result<(), ToolError> {
        self.keep_ways(question, answer, true)
    }

    fn keep_ways(
        &mut self,
        question: &WaysQuestion,
        answer: Result<Value, ToolError>,
        keep_trouble: bool,
    ) -> Result<(), ToolError> {
        let swept = answer.and_then(|answer| {
            motion::read(&answer, &question.steps)
                .map_err(|err| ToolError::new(ErrorCode::WorkerCrashed, err.to_string()))
        });
        self.passing
            .answers
            .keep(&question.keys, swept, keep_trouble)
    }

    /// Finds the plan of `state`, or begins one, and puts it at the end of
    /// the list. Returns the shapes that stand in the assembly, or what
    /// waits and what stands nowhere when nothing can be planned yet.
    fn plan(
        &mut self,
        state: &ProjectState,
        clearance_mm: Option<f64>,
        left_out: &BTreeSet<String>,
        run: bool,
    ) -> Result<Arc<Stage>, Box<OnTheWays>> {
        // The window asks after every part that is rebuilt, and a car of 150
        // parts takes a while to go through.
        if state.joints().next().is_none() {
            return Err(Box::default());
        }
        let run = if run { Run::All } else { Run::Kept };
        let wanted = self.wanted_pairs(state, clearance_mm, None, run);
        let placed = self.places(state);
        let joints = self.joints(state, &placed);
        let mut waits = OnTheWays {
            clearance_mm,
            waiting_parts: wanted.waiting_parts,
            ..OnTheWays::default()
        };
        waits.waiting_parts.retain(|part| !left_out.contains(part));
        // With no rebuild left to come, a joint can only wait for one that
        // failed.
        let in_vain = !left_out.is_empty() && waits.waiting_parts.is_empty();
        for (name, at) in &joints {
            let Some(joint) = state.joint(name) else {
                continue;
            };
            let places = [Some(&joint.moves), joint.on.as_ref()];
            let places: Vec<String> = places.into_iter().flatten().cloned().collect();
            match at {
                Jointed::At { .. } => {}
                Jointed::Waits if in_vain => waits.not_compared.push(NotCompared {
                    places,
                    message: format!(
                        "the joint {name} moves nothing: a part it is at does not rebuild"
                    ),
                }),
                Jointed::Waits => {
                    let parts = places.iter().filter_map(|at| state.placement(at));
                    let parts = parts.map(|at| at.part.clone());
                    waits
                        .waiting_parts
                        .extend(parts.filter(|part| !left_out.contains(part)));
                }
                Jointed::Nowhere(err) => waits.not_compared.push(NotCompared {
                    places,
                    message: format!("the joint {name} moves nothing: {}", err.message),
                }),
            }
        }
        if !waits.waiting_parts.is_empty() {
            return Err(Box::new(waits));
        }
        let origin = Origin {
            links: links(state, &placed, &joints),
            placed: poses(&placed),
            shapes: shapes(&wanted.standing),
            clearance_mm,
        };
        let plans = &mut self.passing.plans;
        let known = plans.iter().position(|plan| plan.origin == origin);
        let plan = known.map_or_else(|| Plan::new(origin), |at| plans.remove(at));
        plans.push(plan);
        if plans.len() > PLANS {
            plans.remove(0);
        }
        let mut not_compared = wanted.not_compared;
        not_compared.extend(waits.not_compared);
        Ok(Arc::new(Stage {
            solids: wanted.solids,
            standing: wanted.standing,
            not_compared,
        }))
    }

    /// Works out one more way of the plan used last, and says whether there
    /// was one left.
    fn go_on(&mut self, stage: &Stage) -> bool {
        let Some(plan) = self.passing.plans.last_mut() else {
            return false;
        };
        let more = plan.go_on(stage);
        let looks = plan.looks().count();
        self.passing.answers.make_room(looks);
        more
    }

    /// The looks of the plan used last that have no answer. A failure is one,
    /// or with `again` only a lasting one and what `trouble` names.
    fn open_ways(
        &mut self,
        again: bool,
        trouble: &BTreeMap<String, ToolError>,
    ) -> Vec<(usize, usize)> {
        let Passing { answers, plans } = &mut self.passing;
        let ways = plans.last().map_or(&[][..], |plan| plan.ways.as_slice());
        let mut open = Vec::new();
        for (nth, planned) in ways.iter().enumerate() {
            let looks = planned.looked.iter().flat_map(|looked| &looked.looks);
            for (look_nth, look) in looks.enumerate() {
                let known = look.read.is_some()
                    || match answers.get(&look.key) {
                        None => false,
                        Some(Err(Failed { lasting: false, .. })) => {
                            !again || trouble.contains_key(&look.key)
                        }
                        Some(_) => true,
                    }
                    || trouble.contains_key(&look.key);
                if !known {
                    open.push((nth, look_nth));
                }
            }
        }
        open
    }

    /// Whether the look `at` is about one of `places`.
    fn asked_of(
        &self,
        at: (usize, usize),
        stage: &Stage,
        places: Option<&BTreeSet<String>>,
    ) -> bool {
        let looked = self.passing.plans.last().and_then(|plan| {
            let looked = plan.ways.get(at.0)?.looked.as_ref()?;
            looked.looks.get(at.1)
        });
        looked.is_none_or(|look| look.concerns(stage, places))
    }

    /// The next of the `open` looks to ask about in one go, with the request
    /// for the worker.
    fn ways_call(&self, open: &[(usize, usize)], stage: &Stage) -> Option<(WaysQuestion, Value)> {
        let plan = self.passing.plans.last()?;
        let look = |(way, nth): (usize, usize)| -> Option<(&Look, usize)> {
            let looked = plan.ways.get(way)?.looked.as_ref()?;
            Some((looked.looks.get(nth)?, looked.walk.from))
        };
        let open: Vec<(&Look, usize)> = open.iter().filter_map(|at| look(*at)).collect();
        let batch = self
            .passing
            .answers
            .batch(&open, |(look, _)| look.key.as_str(), BATCH);
        batch.first()?;
        let mut parts = Map::new();
        let mut ways = Vec::new();
        for (look, from) in &batch {
            let digests = [look.a, look.b].map(|at| &stage.standing[at].solid);
            for digest in digests {
                parts
                    .entry(digest.clone())
                    .or_insert_with(|| stage.solids[digest].call.clone());
            }
            ways.push(json!({
                "a": digests[0], "b": digests[1], "at": look.at, "from": from,
                "a_slide_mm": look.slides[0], "b_slide_mm": look.slides[1],
                "balls": look.balls, "within_mm": look.within_mm,
            }));
        }
        let question = WaysQuestion {
            keys: batch.iter().map(|(look, _)| look.key.clone()).collect(),
            steps: batch.iter().map(|(look, _)| look.at.len()).collect(),
        };
        Some((question, json!({ "parts": parts, "ways": ways })))
    }

    /// Says what the answers there are to the plan used last come to.
    fn read_ways(
        &mut self,
        out: &mut OnTheWays,
        stage: &Stage,
        places: Option<&BTreeSet<String>>,
        trouble: &BTreeMap<String, ToolError>,
        still: &super::Collisions,
    ) {
        let Passing { answers, plans } = &mut self.passing;
        let Some(plan) = plans.last_mut() else {
            return;
        };
        out.not_compared.extend(stage.not_compared.iter().cloned());
        out.not_compared
            .extend(plan.open.iter().map(|open| NotCompared {
                places: open.places.clone(),
                message: said(open),
            }));
        let locked = plan.locked.iter().map(|locked| NotCompared {
            places: locked.places.clone(),
            message: said_locked(locked),
        });
        out.not_compared.extend(locked);
        let moving: BTreeSet<&str> = plan.drives.iter().map(Drive::name).collect();
        out.moving_count = moving.len();
        out.waiting_count = usize::from(!plan.paired);
        let mut told = Told::default();
        // What shares space where it stands is told there, and the end of a
        // drive shaft belongs into its differential. So does a rim into its
        // tyre, as long as the one only turns in the other.
        let mut shares: BTreeSet<[&str; 2]> = BTreeSet::new();
        let mut rings: BTreeMap<[&str; 2], Vec<[[f64; 3]; 2]>> = BTreeMap::new();
        for found in &still.findings {
            shares.extend(either_way(&found.a, &found.b));
        }
        for touch in &still.touching {
            match touch.taken_in {
                None => {}
                Some(TakenIn::Cup) => shares.extend(either_way(&touch.a, &touch.b)),
                Some(TakenIn::Ring(axis)) => {
                    for pair in either_way(&touch.a, &touch.b) {
                        rings.entry(pair).or_default().push(axis);
                    }
                }
            }
        }
        for planned in &mut plan.ways {
            let Some(looked) = &mut planned.looked else {
                out.waiting_count += 1;
                continue;
            };
            for look in &mut looked.looks {
                if !look.concerns(stage, places) {
                    continue;
                }
                out.pair_count += 1;
                let places = [look.a, look.b].map(|at| stage.standing[at].place.clone());
                let why = match (&look.read, trouble.get(&look.key), answers.get(&look.key)) {
                    (Some(_), _, _) => None,
                    (None, Some(err), _) => Some(err.message.clone()),
                    (None, None, Some(Err(failed))) => Some(failed.err.message.clone()),
                    (None, None, None) => {
                        out.waiting_count += 1;
                        continue;
                    }
                    (None, None, Some(Ok(swept))) => {
                        let read = read(
                            &swept,
                            look,
                            &planned.way,
                            &looked.walk,
                            &plan.origin,
                            stage,
                        );
                        look.read = Some(Arc::new(read));
                        None
                    }
                };
                if let Some(message) = why {
                    told.not_compared(places.to_vec(), message);
                    continue;
                }
                let Some(read) = look.read.clone() else {
                    continue;
                };
                if let Some(message) = &read.failed {
                    told.not_compared(places.to_vec(), message.clone());
                }
                let pair = [&*places[0], &*places[1]];
                let belongs = shares.contains(&pair)
                    || rings.get(&pair).is_some_and(|rings| {
                        rings.iter().all(|axis| look.only_turns_about(axis, stage))
                    });
                if read.standing && planned.way.held.is_none() && !belongs {
                    told.not_compared(
                        places.to_vec(),
                        "some of their pieces share space where they stand, so what becomes of \
                         these on the way was not looked at"
                            .into(),
                    );
                }
                told.take((look.a, look.b), &planned.way, &read, out.clearance_mm);
            }
        }
        told.finish(out);
    }
}

/// The two places of a pair, whichever comes first.
fn either_way<'a>(a: &'a Side, b: &'a Side) -> [[&'a str; 2]; 2] {
    [[&a.place, &b.place], [&b.place, &a.place]]
}

/// The shapes that stand in the assembly.
struct Stage {
    solids: BTreeMap<String, Arc<Solid>>,
    standing: Vec<Standing>,
    not_compared: Vec<NotCompared>,
}

fn shapes(standing: &[Standing]) -> Vec<(String, String)> {
    let shapes = standing.iter();
    shapes
        .map(|at| (at.place.clone(), at.solid.clone()))
        .collect()
}

impl Plan {
    fn new(origin: Origin) -> Self {
        let (drives, open) = drives(&origin.links, &origin.placed);
        let locked = locked(&origin.links, &origin.placed, &drives);
        let ways = drives.iter().map(|drive| Planned {
            way: Way {
                drive: drive.clone(),
                held: None,
            },
            only: None,
            looked: None,
        });
        Self {
            ways: ways.collect(),
            origin,
            drives,
            open,
            locked,
            paired: false,
        }
    }

    fn looks(&self) -> impl Iterator<Item = &Look> {
        let looked = self.ways.iter().filter_map(|way| way.looked.as_ref());
        looked.flat_map(|looked| &looked.looks)
    }

    /// Works out the next way, and says whether there was one.
    fn go_on(&mut self, stage: &Stage) -> bool {
        if let Some(next) = self.ways.iter_mut().find(|way| way.looked.is_none()) {
            next.looked = Some(look(&self.origin, &next.way, next.only.as_ref(), stage));
            return true;
        }
        if self.paired {
            return false;
        }
        self.paired = true;
        let together = self.together(stage);
        self.ways.extend(together);
        true
    }

    /// The ways of two drives together, each for the parts that both move
    /// past each other and that could come near.
    fn together(&self, stage: &Stage) -> Vec<Planned> {
        let alone: Vec<(&Drive, &Looked)> = self
            .ways
            .iter()
            .filter_map(|planned| Some((&planned.way.drive, planned.looked.as_ref()?)))
            .collect();
        let reach = self.origin.clearance_mm.unwrap_or(0.0);
        let mut ways = Vec::new();
        for (nth, (one, first)) in alone.iter().enumerate() {
            for (other, second) in alone.iter().skip(nth + 1) {
                let near = |place: usize| {
                    let ((min, max), _) = first.reach[place];
                    let ((low, high), far) = second.reach[place];
                    let grown = far + first.reach[place].1.min(far);
                    [(
                        std::array::from_fn(|i| f64::min(min[i], low[i]) - grown),
                        std::array::from_fn(|i| f64::max(max[i], high[i]) + grown),
                    )]
                };
                let both = first.passing.intersection(&second.passing);
                let both = both.filter(|(a, b)| {
                    super::collisions::near(&near(*a), &near(*b), reach)
                        && stage.standing.len() > *a.max(b)
                });
                let both: BTreeSet<(usize, usize)> = both.copied().collect();
                if both.is_empty() {
                    continue;
                }
                let two = Way::together(one, other).into_iter();
                ways.extend(two.map(|way| Planned {
                    way,
                    only: Some(both.clone()),
                    looked: None,
                }));
            }
        }
        ways
    }
}

/// Moves the parts along `way` and finds those that come near each other.
fn look(
    origin: &Origin,
    way: &Way,
    only: Option<&BTreeSet<(usize, usize)>>,
    stage: &Stage,
) -> Looked {
    let walk = walk(&origin.links, &origin.placed, way);
    let stands: Vec<Stands> = stage
        .standing
        .iter()
        .map(|at| Stands::on(&walk, at, &stage.solids[&at.solid].boxes))
        .collect();
    let mut passing = BTreeSet::new();
    let mut looks = Vec::new();
    for (i, one) in stands.iter().enumerate() {
        for (j, other) in stands.iter().enumerate().skip(i + 1) {
            if !(one.goes || other.goes) || only.is_some_and(|only| !only.contains(&(i, j))) {
                continue;
            }
            let at: Vec<Pose> = one
                .poses
                .iter()
                .zip(&other.poses)
                .map(|(a, b)| settled(&b.seen_from(a)))
                .collect();
            let boxes = &stage.solids[&stage.standing[j].solid].boxes;
            let first = at.get(walk.from).copied().unwrap_or(Pose::AS_MODELED);
            let past = at
                .iter()
                .any(|pose| corners(boxes).any(|c| away(pose.apply(c), first.apply(c)) > STAYS_MM));
            if !(past || one.slides.is_some() || other.slides.is_some()) {
                continue;
            }
            passing.insert((i, j));
            let (balls, joined) = joints_between(origin, stage, i, j);
            let clearance = origin.clearance_mm.unwrap_or(0.0);
            // What a joint holds together is near each other as it is made.
            let within_mm = if joined {
                clearance
            } else {
                clearance.max(TOLD_MM)
            };
            if !one.meets(other, within_mm) {
                continue;
            }
            let slides = [&one.slides, &other.slides].map(|slides| {
                let settle = |by: &f64| (by * 1e6).round() / 1e6 + 0.0;
                let slides = slides.as_ref()?;
                Some(slides.iter().map(settle).collect::<Vec<f64>>())
            });
            let whole = json!([
                stage.standing[i].solid,
                stage.standing[j].solid,
                at,
                walk.from,
                slides,
                balls,
                within_mm
            ]);
            looks.push(Look {
                key: sha256_hex(whole.to_string().as_bytes()),
                a: i,
                b: j,
                at,
                slides,
                balls,
                within_mm,
                read: None,
            });
        }
    }
    Looked {
        reach: stands.iter().map(|at| (at.whole, at.far)).collect(),
        walk,
        looks,
        passing,
    }
}

/// A place all along a way.
struct Stands {
    poses: Vec<Pose>,
    slides: Option<Vec<f64>>,
    /// It does not stay in its place.
    goes: bool,
    /// The boxes of its part at each step, with room for how far they go to
    /// the next one.
    boxes: Vec<Vec<Corners>>,
    /// The box round all of them, and how far any corner goes from where the
    /// part stands.
    whole: Corners,
    far: f64,
}

impl Stands {
    fn on(walk: &Walk, at: &Standing, own: &[Corners]) -> Self {
        let rod = format!("{}{HALF}", at.place);
        let mut goes = false;
        let mut slides = Vec::new();
        let mut poses = Vec::new();
        for step in &walk.steps {
            let pose = step.poses.get(&at.place).copied();
            goes |= pose.is_some();
            let pose = pose.unwrap_or(at.pose);
            let out = step.poses.range(rod.clone()..).next();
            let out = out.filter(|(piece, _)| piece.starts_with(&rod));
            slides.push(out.map_or(0.0, |(_, rod)| rod.seen_from(&pose).move_mm[0]));
            poses.push(pose);
        }
        let slid = slides.iter().any(|by| by.abs() > STAYS_MM);
        let most = slides.iter().fold(0.0_f64, |most, by| most.max(by.abs()));
        let own: Vec<Corners> = own
            .iter()
            .map(|(min, max)| {
                // The rod goes along X of its part.
                (
                    [min[0] - most, min[1], min[2]],
                    [max[0] + most, max[1], max[2]],
                )
            })
            .collect();
        let step_to = |a: &Pose, b: &Pose| {
            let far = corners(&own).map(|c| away(a.apply(c), b.apply(c)));
            far.fold(0.0, f64::max)
        };
        let boxes: Vec<Vec<Corners>> = poses
            .iter()
            .enumerate()
            .map(|(nth, pose)| {
                let beside = [nth.checked_sub(1), Some(nth + 1)];
                let beside = beside.into_iter().flatten().filter_map(|n| poses.get(n));
                // The corners go along an arc, which is at most half as long
                // again as straight.
                let room = beside.map(|next| step_to(pose, next)).fold(0.0, f64::max) * 0.75;
                own.iter()
                    .map(|(min, max)| {
                        let (min, max) = pose.box_of(*min, *max);
                        (min.map(|c| c - room), max.map(|c| c + room))
                    })
                    .collect()
            })
            .collect();
        let whole = boxes.iter().flatten().fold(
            ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]),
            |(low, high), (min, max)| {
                (
                    std::array::from_fn(|i| f64::min(low[i], min[i])),
                    std::array::from_fn(|i| f64::max(high[i], max[i])),
                )
            },
        );
        let far = poses.iter().map(|pose| step_to(&at.pose, pose));
        Self {
            far: far.fold(0.0, f64::max),
            goes: goes || slid,
            slides: slid.then_some(slides),
            poses,
            boxes,
            whole,
        }
    }

    /// Whether the boxes of the two come within `reach` of each other at some
    /// step.
    fn meets(&self, other: &Self, reach: f64) -> bool {
        let steps = self.boxes.iter().zip(&other.boxes);
        near(&[self.whole], &[other.whole], reach)
            && steps.into_iter().any(|(a, b)| near(a, b, reach))
    }
}

/// The corners of some boxes.
fn corners(boxes: &[Corners]) -> impl Iterator<Item = [f64; 3]> {
    boxes.iter().flat_map(|(min, max)| {
        (0..8_usize).map(move |nth| {
            std::array::from_fn(|i| if nth >> i & 1 == 1 { max[i] } else { min[i] })
        })
    })
}

fn away(a: [f64; 3], b: [f64; 3]) -> f64 {
    let square: f64 = a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum();
    square.sqrt()
}

/// The ball joints between two places as the worker takes them, and whether
/// any joint holds the two together.
fn joints_between(origin: &Origin, stage: &Stage, a: usize, b: usize) -> (Vec<Value>, bool) {
    let [a, b] = [a, b].map(|at| &stage.standing[at]);
    let place = |piece: &str| piece.split(HALF).next().unwrap_or_default().to_string();
    let (mut balls, mut joined) = (Vec::new(), false);
    for link in &origin.links {
        let (moves, Some(on)) = (place(&link.moves), link.on.as_deref().map(place)) else {
            continue;
        };
        let turned = moves == b.place && on == a.place;
        if !(turned || moves == a.place && on == b.place) {
            continue;
        }
        joined = true;
        if let (Kind::Ball, Some((own, other)), Some(range)) = (link.kind, link.axles, link.range) {
            let (of_a, of_b) = if turned { (other, own) } else { (own, other) };
            let inside = |at: &Standing, point: [f64; 3]| {
                settled(&Pose {
                    move_mm: Pose::AS_MODELED.seen_from(&at.pose).apply(point),
                    ..Pose::AS_MODELED
                })
                .move_mm
            };
            balls.push(json!({
                "a_mm": inside(a, of_a.point), "b_mm": inside(b, of_b.point),
                "tilt_deg": range.highest,
            }));
        }
    }
    (balls, joined)
}

/// What the worker's answer to `look` says, in the project's space.
fn read(
    swept: &Swept,
    look: &Look,
    way: &Way,
    walk: &Walk,
    origin: &Origin,
    stage: &Stage,
) -> Read {
    let (one, other) = (&stage.standing[look.a], &stage.standing[look.b]);
    let there = |step: f64| {
        let asked = way.asked(walk.at(step));
        let there = moved(&origin.links, &origin.placed, &asked);
        let pose = there.poses.get(&one.place).copied().unwrap_or(one.pose);
        (asked, pose)
    };
    let sides = |items: &Items, a_faces: &[String], b_faces: &[String]| {
        let side =
            |at: &Standing, item: &Option<String>, body: &Option<String>, faces: &[String]| Side {
                place: at.place.clone(),
                part: stage.solids[&at.solid].part.clone(),
                item: item.clone(),
                body: body.clone(),
                faces: faces.to_vec(),
            };
        (
            side(one, &items.a, &items.a_body, a_faces),
            side(other, &items.b, &items.b_body, b_faces),
        )
    };
    let met = swept.met.iter().map(|hit| {
        let (asked, pose) = there(hit.step);
        let (a, b) = sides(&hit.items, &hit.a_faces, &hit.b_faces);
        let how = Passes::Hit {
            at_mm: pose.apply(hit.at_mm),
        };
        (walk.at(hit.step), OnTheWay { a, b, how, asked })
    });
    let gap = swept.gap.as_ref().map(|gap| {
        let (asked, pose) = there(gap.step);
        let (a, b) = sides(&gap.items, &gap.a_faces, &gap.b_faces);
        let how = Passes::Close {
            gap_mm: gap.gap_mm,
            from_mm: pose.apply(gap.from_mm),
            to_mm: pose.apply(gap.to_mm),
        };
        OnTheWay { a, b, how, asked }
    });
    Read {
        met: met.collect(),
        gap,
        standing: !swept.standing.is_empty(),
        failed: swept.failed.first().map(|failed| failed.message.clone()),
    }
}

/// Two places, the drive that brings them together, and whether it goes up
/// from its place.
type Meeting = ((usize, usize), String, bool);

/// What is told of all the ways.
#[derive(Default)]
struct Told {
    /// The first meeting of two places by what moves them, and to which side,
    /// with how much of its travel that takes.
    alone: BTreeMap<Meeting, (f64, OnTheWay)>,
    /// The same for two that move together.
    both: BTreeMap<(usize, usize), (f64, OnTheWay)>,
    /// The smallest gap of two places, by one drive alone and by two.
    gaps: BTreeMap<(usize, usize), (f64, OnTheWay)>,
    close: BTreeMap<(usize, usize), (f64, OnTheWay)>,
    not_compared: BTreeMap<Vec<String>, String>,
}

impl Told {
    fn not_compared(&mut self, places: Vec<String>, message: String) {
        // Two places are listed once, whatever the number of ways.
        self.not_compared.entry(places).or_insert(message);
    }

    fn take(&mut self, pair: (usize, usize), way: &Way, read: &Read, clearance_mm: Option<f64>) {
        fn least<K: Ord>(of: &mut BTreeMap<K, (f64, OnTheWay)>, key: K, by: f64, what: &OnTheWay) {
            let known = of.get(&key).map(|(known, _)| *known);
            if known.is_none_or(|known| by < known - 1e-9) {
                of.insert(key, (by, what.clone()));
            }
        }
        for (at, hit) in &read.met {
            let drive = &way.drive;
            let (side, part) = match drive.track {
                // A ball tilts to every side: the least tilt is told.
                Track::Lean { .. } => (true, at.abs() / drive.highest.abs().max(1e-9)),
                Track::Round { .. } => (true, 1.0),
                Track::Joint { .. } | Track::Lift { .. } => {
                    let end = if *at < 0.0 {
                        drive.lowest
                    } else {
                        drive.highest
                    };
                    (*at >= 0.0, (at / end).abs())
                }
            };
            if way.held.is_none() {
                let key = (pair, drive.name().to_string(), side);
                least(&mut self.alone, key, part, hit);
            } else {
                least(&mut self.both, pair, part, hit);
            }
        }
        if let Some(gap) = &read.gap
            && let Passes::Close { gap_mm, .. } = gap.how
        {
            if clearance_mm.is_some_and(|least| gap_mm < least - ROUNDING_MM) {
                least(&mut self.close, pair, gap_mm, gap);
            }
            least(&mut self.gaps, pair, gap_mm, gap);
        }
    }

    fn finish(self, out: &mut OnTheWays) {
        let hit: BTreeSet<(usize, usize)> = self.alone.keys().map(|(pair, ..)| *pair).collect();
        let mut hits: Vec<(f64, OnTheWay)> = self.alone.into_values().collect();
        let mut both = self.both;
        both.retain(|pair, _| !hit.contains(pair));
        let mut met = hit;
        met.extend(both.keys());
        hits.extend(both.into_values());
        let sort = |list: &mut Vec<(f64, OnTheWay)>| {
            list.sort_by(|(x, a), (y, b)| {
                x.total_cmp(y).then_with(|| (&a.a, &a.b).cmp(&(&b.a, &b.b)))
            });
        };
        sort(&mut hits);
        let apart = |of: BTreeMap<(usize, usize), (f64, OnTheWay)>| -> Vec<(f64, OnTheWay)> {
            let apart = of.into_iter().filter(|(pair, _)| !met.contains(pair));
            apart.map(|(_, gap)| gap).collect()
        };
        let mut close = apart(self.close);
        sort(&mut close);
        let mut gaps = apart(self.gaps);
        sort(&mut gaps);
        out.nearest = gaps.into_iter().next().map(|(_, gap)| gap);
        hits.extend(close);
        out.findings = hits.into_iter().map(|(_, found)| found).collect();
        let not_compared = self.not_compared.into_iter();
        out.not_compared
            .extend(not_compared.map(|(places, message)| NotCompared { places, message }));
    }
}

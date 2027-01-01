//! The ways the parts can go: every joint through its whole range, with the
//! others in their places or at an end of their own (F-113; architecture,
//! "Parts that meet on the way").
//!
//! A [`Drive`] is one thing that moves the parts: a joint, the wheel of a
//! suspension that goes up and down, or a ball that leans to one side. In a
//! tree of joints each joint is one. The joints of a loop move together, so a
//! loop has as many drives as there are ways to move it, and [`drives`] picks
//! those a user would name: the lift of a wheel, and the joint whose own range
//! ends its travel, as a steering rack's does.
//!
//! A [`Way`] is a drive that goes through its travel, alone or with a second
//! one held somewhere. [`walk`] says where the parts stand at each step of it.

use std::collections::{BTreeMap, BTreeSet};

use super::moved::{Graph, place_of};
use super::{Asked, Kind, Link, Moved, OpenLoop, moved};
use crate::assembly::Pose;

/// How far a joint of its own turns or slides from one step to the next.
/// Between two steps the parts go on one screw, so these could be larger; the
/// distance a corner goes shows only below half a turn.
const TURN_DEG: f64 = 15.0;
const SLIDE_MM: f64 = 20.0;

/// The same in a loop, where every part goes its own way, and for a ball that
/// leans round in a circle.
const LOOP_TURN_DEG: f64 = 2.0;
const LOOP_SLIDE_MM: f64 = 1.0;

/// How many steps one side of a way has at most, before it is looked at more
/// closely where the parts turn fast.
const MOST_STEPS: f64 = 60.0;

/// Between two steps of a loop no part turns further than this, in degrees,
/// after so many looks at the step between two.
const FASTEST_DEG: f64 = 4.0;
const CLOSER: usize = 4;

/// A drive that takes the parts of its loop no further than this is none, in
/// millimetres.
const HARDLY_MM: f64 = 0.2;

/// What is held stays when it is off by no more than this, in degrees or
/// millimetres.
const STAYS: f64 = 0.02;

/// How many ways a loop is moved at most: two wheels on one steering rack
/// are three.
const MOST_DRIVES: usize = 4;

/// How far a joint of a loop that turns all the way round goes either way: the
/// two ends would be one position.
const ROUND_DEG: f64 = 179.9;

/// The sides a ball leans to, each with the one across.
const SIDES_DEG: [f64; 4] = [0.0, 45.0, 90.0, 135.0];

/// What moves, and what its position counts.
#[derive(Debug, Clone, PartialEq)]
pub enum Track {
    /// A joint that turns or slides. `zero` is what its position is called in
    /// its place ([`Link::zero`]).
    Joint { joint: String, zero: f64 },
    /// The part at a place goes up and down with its loop.
    Lift { place: String },
    /// A ball tilts to this side, and below 0 to the one across.
    Lean { joint: String, side_deg: f64 },
    /// A ball that is tilted by this much goes round.
    Round { joint: String, tilt_deg: f64 },
}

/// Something that moves the parts, and how far with all else in its place.
#[derive(Debug, Clone, PartialEq)]
pub struct Drive {
    pub track: Track,
    /// Degrees or millimetres from where the parts stand.
    pub lowest: f64,
    pub highest: f64,
    /// Its position is an angle.
    pub turns: bool,
    /// It turns all the way round, so its travel has no end.
    pub free: bool,
    /// Its joint is in a loop.
    in_loop: bool,
}

impl Drive {
    /// What to ask [`moved`] for, to have it at `at`.
    pub fn asked(&self, at: f64) -> Asked {
        match &self.track {
            Track::Joint { joint, zero } => Asked::joint(joint, &[at + zero]),
            Track::Lift { place } => Asked::lift(place, at),
            Track::Lean { joint, side_deg } => {
                let across = if at < 0.0 { 180.0 } else { 0.0 };
                Asked::joint(joint, &[at.abs(), side_deg + across, 0.0])
            }
            Track::Round { joint, tilt_deg } => Asked::joint(joint, &[*tilt_deg, at, 0.0]),
        }
    }

    /// Where it can be held while another one moves: at the ends of its
    /// travel, as long as these are elsewhere than its place. What turns all
    /// the way round has none, and neither has a ball.
    fn ends(&self) -> Vec<f64> {
        if self.free || !matches!(self.track, Track::Joint { .. } | Track::Lift { .. }) {
            return Vec::new();
        }
        let ends = [self.lowest, self.highest].into_iter();
        ends.filter(|end| end.abs() > STAYS).collect()
    }

    /// The joint it is, or the place it lifts.
    pub fn name(&self) -> &str {
        match &self.track {
            Track::Joint { joint, .. } | Track::Lean { joint, .. } | Track::Round { joint, .. } => {
                joint
            }
            Track::Lift { place } => place,
        }
    }

    /// Where it is in `there`, as [`Drive::lowest`] counts.
    fn position(&self, there: &Moved) -> Option<f64> {
        match &self.track {
            Track::Joint { joint, zero } => Some(there.positions.get(joint)?.first()? - zero),
            Track::Lift { place } => there.lifts.get(place).copied(),
            Track::Lean { .. } | Track::Round { .. } => None,
        }
    }
}

/// Every drive of the parts, and the loops that nothing can move since their
/// parts do not meet.
pub fn drives(links: &[Link], placed: &BTreeMap<String, Pose>) -> (Vec<Drive>, Vec<OpenLoop>) {
    let ends: Vec<_> = links
        .iter()
        .map(|link| (link.moves.as_str(), link.on.as_deref()))
        .collect();
    let graph = Graph::of(&ends);
    let rest = moved(links, placed, &[]);
    let mut found = Vec::new();
    for group in &graph.groups {
        match group.as_slice() {
            [one] => found.extend(alone(&links[*one])),
            loop_ => {
                let shut = |open: &OpenLoop| {
                    let joints = loop_.iter().map(|edge| links[*edge].name.as_str());
                    joints.into_iter().any(|name| name == open.joint)
                };
                if !rest.open.iter().any(shut) {
                    let wheels = graph.wheels(loop_, links);
                    found.extend(of_loop(links, placed, loop_, &wheels));
                }
            }
        }
    }
    (found, rest.open)
}

/// Joints of one loop that turn or slide by their own ranges, and that the
/// other parts of the loop hold where they are.
#[derive(Debug, Clone, PartialEq)]
pub struct Locked {
    pub joints: Vec<String>,
    /// The places at these joints that would go along.
    pub places: Vec<String>,
    /// The places of the loop that stand still, since no joint moves them.
    pub still: Vec<String>,
}

/// The joints that nothing moves: none of `drives`, which [`drives`] found,
/// and not they themselves. So whoever looks at the ways of these drives can
/// say what stood still: a push rod that only carries joints and is moved by
/// none stays where it is, and locks the rocker and the arm at its ends.
pub fn locked(links: &[Link], placed: &BTreeMap<String, Pose>, drives: &[Drive]) -> Vec<Locked> {
    let ends: Vec<_> = links
        .iter()
        .map(|link| (link.moves.as_str(), link.on.as_deref()))
        .collect();
    let graph = Graph::of(&ends);
    let rest = moved(links, placed, &[]);
    let gone = |drive: &Drive| {
        [drive.lowest, drive.highest].map(|at| moved(links, placed, &[drive.asked(at)]))
    };
    let looped = drives.iter().filter(|drive| drive.in_loop);
    let there: Vec<Moved> = looped.flat_map(gone).collect();
    let goes = |own: &Drive, there: &[Moved]| {
        let at = |moved: &Moved| own.position(moved).unwrap_or_default();
        let was = at(&rest);
        there.iter().any(|there| (at(there) - was).abs() > STAYS)
    };
    let mut found = Vec::new();
    for group in graph.groups.iter().filter(|group| group.len() > 1) {
        let links = || group.iter().map(|edge| &links[*edge]);
        // Nothing moves a loop that is open or waits for one of its joints,
        // and that is said of the loop or the joint.
        let open = |link: &Link| rest.open.iter().any(|open| open.joint == link.name);
        let waits = |link: &Link| {
            link.kind != Kind::Fixed && (link.axles.is_none() || link.range.is_none())
        };
        if links().any(|link| open(link) || waits(link)) {
            continue;
        }
        let held = |link: &&Link| {
            own_drive(link).is_some_and(|own| {
                let travels = own.highest - own.lowest > STAYS;
                travels && !goes(&own, &there) && !goes(&own, &gone(&own))
            })
        };
        let held: Vec<&Link> = links().filter(held).collect();
        if held.is_empty() {
            continue;
        }
        let places = |stand: bool, of: &mut dyn Iterator<Item = &Link>| -> Vec<String> {
            let sides = of.flat_map(|link| [Some(link.moves.as_str()), link.on.as_deref()]);
            let places: BTreeSet<&str> = sides.flatten().map(place_of).collect();
            let places = places.into_iter();
            let places = places.filter(|place| graph.stands(place) == stand);
            places.map(str::to_string).collect()
        };
        found.push(Locked {
            joints: held.iter().map(|link| link.name.clone()).collect(),
            places: places(false, &mut held.iter().copied()),
            still: places(true, &mut links()),
        });
    }
    found
}

/// The drives of a joint in no loop.
fn alone(link: &Link) -> Vec<Drive> {
    let (Some(range), true) = (link.range, link.axles.is_some()) else {
        return Vec::new();
    };
    let drive = |track, lowest, highest, free| Drive {
        track,
        lowest,
        highest,
        turns: link.kind != Kind::Slider,
        free,
        in_loop: false,
    };
    let joint = link.name.clone();
    match link.kind {
        Kind::Fixed => Vec::new(),
        Kind::Revolute | Kind::Slider => {
            let zero = link.zero;
            let track = Track::Joint { joint, zero };
            vec![drive(track, range.lowest, range.highest, range.free)]
        }
        Kind::Ball => {
            let lean = |side_deg| {
                let joint = joint.clone();
                let track = Track::Lean { joint, side_deg };
                drive(track, -range.highest, range.highest, false)
            };
            let round = Track::Round {
                joint: joint.clone(),
                tilt_deg: range.highest,
            };
            let mut found: Vec<Drive> = SIDES_DEG.into_iter().map(lean).collect();
            found.push(drive(round, -180.0, 180.0, true));
            found
        }
    }
}

/// The drives of a loop: first the lift of each of its `wheels`, and then the
/// joint that moves the rest of it best, as long as one leaves the others
/// where they are.
fn of_loop(
    links: &[Link],
    placed: &BTreeMap<String, Pose>,
    group: &[usize],
    wheels: &[&str],
) -> Vec<Drive> {
    let mut found: Vec<Drive> = Vec::new();
    for place in wheels {
        let far = super::OUT_OF_REACH_MM;
        let lift = Drive {
            track: Track::Lift {
                place: (*place).to_string(),
            },
            lowest: -far,
            highest: far,
            turns: false,
            free: false,
            in_loop: true,
        };
        if let Some((lift, _)) = travelled(links, placed, &found, &lift) {
            found.push(lift);
        }
    }
    let joints = group.iter().filter_map(|edge| own_drive(&links[*edge]));
    let mut joints: Vec<Drive> = joints.collect();
    joints.sort_by(|a, b| a.name().cmp(b.name()));
    while found.len() < MOST_DRIVES {
        let mut best: Option<(usize, f64, Drive)> = None;
        for joint in &joints {
            let Some((drive, far)) = travelled(links, placed, &found, joint) else {
                continue;
            };
            // Its own range says how far it goes, so its name tells the most.
            let own = usize::from(drive.lowest - joint.lowest < STAYS)
                + usize::from(joint.highest - drive.highest < STAYS);
            let better = best.as_ref().is_none_or(|(ends, most, _)| {
                own > *ends || own == *ends && far > most + HARDLY_MM
            });
            if better {
                best = Some((own, far, drive));
            }
        }
        let Some((_, _, drive)) = best else { break };
        joints.retain(|joint| joint.name() != drive.name());
        found.push(drive);
    }
    found
}

/// A joint of a loop that turns or slides, through its own range.
fn own_drive(link: &Link) -> Option<Drive> {
    let range = link.range.filter(|_| link.axles.is_some())?;
    // A shock is pushed and pulls nothing: its length only follows.
    let moves =
        matches!(link.kind, Kind::Revolute | Kind::Slider) && !link.name.contains(super::HALF);
    moves.then(|| Drive {
        track: Track::Joint {
            joint: link.name.clone(),
            zero: link.zero,
        },
        lowest: if range.free { -ROUND_DEG } else { range.lowest },
        highest: if range.free { ROUND_DEG } else { range.highest },
        turns: link.kind == Kind::Revolute,
        free: range.free,
        in_loop: true,
    })
}

/// `drive` with the travel it has while each of `held` stays at 0, and how far
/// it takes a joint of the parts, in millimetres. None when it moves nothing,
/// or takes one of `held` along.
fn travelled(
    links: &[Link],
    placed: &BTreeMap<String, Pose>,
    held: &[Drive],
    drive: &Drive,
) -> Option<(Drive, f64)> {
    let mut far = 0.0_f64;
    let mut end = |to: f64| {
        let mut asked: Vec<Asked> = held.iter().map(|other| other.asked(0.0)).collect();
        asked.push(drive.asked(to));
        let there = moved(links, placed, &asked);
        let stay = |other: &Drive| other.position(&there).is_some_and(|at| at.abs() <= STAYS);
        far = far.max(goes(links, placed, &there));
        held.iter()
            .all(stay)
            .then(|| drive.position(&there))
            .flatten()
    };
    let (lowest, highest) = (end(drive.lowest)?.min(0.0), end(drive.highest)?.max(0.0));
    (far > HARDLY_MM).then(|| {
        let drive = Drive {
            lowest,
            highest,
            // The loop may end what its own range does not.
            free: drive.free && highest - lowest > 2.0 * ROUND_DEG - STAYS,
            ..drive.clone()
        };
        (drive, far)
    })
}

/// How far the joint that goes the furthest is from where it is while the
/// parts stand in their places.
fn goes(links: &[Link], placed: &BTreeMap<String, Pose>, there: &Moved) -> f64 {
    let far = |piece: &str, point: [f64; 3]| {
        let stood = placed.get(super::moved::place_of(piece))?;
        let own = Pose::AS_MODELED.seen_from(stood).apply(point);
        let now = there.poses.get(piece)?.apply(own);
        let off = std::array::from_fn::<f64, 3, _>(|i| now[i] - point[i]);
        Some(off.iter().map(|c| c * c).sum::<f64>().sqrt())
    };
    let sides = links.iter().filter_map(|link| {
        let (moves, on) = link.axles?;
        let on = link.on.as_deref().and_then(|piece| far(piece, on.point));
        far(&link.moves, moves.point)
            .into_iter()
            .chain(on)
            .reduce(f64::max)
    });
    sides.fold(0.0, f64::max)
}

/// A drive that goes through its travel, alone or while another one is held.
#[derive(Debug, Clone, PartialEq)]
pub struct Way {
    pub drive: Drive,
    /// The other one, and where it is meanwhile.
    pub held: Option<(Drive, f64)>,
}

impl Way {
    /// What to ask [`moved`] for, to have the drive at `at`.
    pub fn asked(&self, at: f64) -> Vec<Asked> {
        let held = self.held.iter().map(|(drive, at)| drive.asked(*at));
        held.chain([self.drive.asked(at)]).collect()
    }

    /// The ways of two drives together: each through its travel with the other
    /// one at either end of its own, if that has an end.
    pub fn together(one: &Drive, other: &Drive) -> Vec<Self> {
        let with = |drive: &Drive, held: &Drive| {
            let ends = held.ends().into_iter();
            let ways = ends.map(|end| Self {
                drive: drive.clone(),
                held: Some((held.clone(), end)),
            });
            ways.collect::<Vec<Self>>()
        };
        let mut ways = with(one, other);
        ways.extend(with(other, one));
        ways
    }
}

/// Where the parts stand at one step of a way.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// Where the drive is.
    pub at: f64,
    /// As [`Moved::poses`].
    pub poses: BTreeMap<String, Pose>,
    /// How far each ball is tilted.
    pub tilts: BTreeMap<String, f64>,
}

/// Every step of a way, the lowest position first.
#[derive(Debug, Clone, PartialEq)]
pub struct Walk {
    pub steps: Vec<Step>,
    /// The step at which the drive is at 0, or as near as it gets.
    pub from: usize,
}

impl Walk {
    /// Where the drive is at `step`, which may lie between two.
    pub fn at(&self, step: f64) -> f64 {
        let last = self.steps.len().saturating_sub(1);
        let step = step.clamp(0.0, last as f64);
        let before = step.floor();
        let at = |step: usize| self.steps.get(step.min(last)).map_or(0.0, |step| step.at);
        // It is not below 0 and no larger than the number of steps.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let nth = before as usize;
        at(nth) + (at(nth + 1) - at(nth)) * (step - before)
    }
}

/// Where the parts stand on `way`, step by step. The steps are so close that
/// between two of them every part goes about as on a screw.
pub fn walk(links: &[Link], placed: &BTreeMap<String, Pose>, way: &Way) -> Walk {
    let drive = &way.drive;
    let there = |at: f64| {
        let there = moved(links, placed, &way.asked(at));
        let at = drive.position(&there).unwrap_or(at);
        let balls = links.iter().filter(|link| link.kind == Kind::Ball);
        let tilts = balls.filter_map(|link| {
            Some((
                link.name.clone(),
                *there.positions.get(&link.name)?.first()?,
            ))
        });
        Step {
            at,
            tilts: tilts.collect(),
            poses: there.poses,
        }
    };
    let round = matches!(drive.track, Track::Round { .. });
    let looped = drive.in_loop || way.held.as_ref().is_some_and(|(held, _)| held.in_loop);
    let longest = match (drive.turns, looped || round) {
        (true, false) => TURN_DEG,
        (false, false) => SLIDE_MM,
        (true, true) => LOOP_TURN_DEG,
        (false, true) => LOOP_SLIDE_MM,
    };
    let start = there(0.0);
    let side = |to: f64| -> Vec<Step> {
        // With another drive held, this one may not get as far as alone.
        let end = there(to);
        let far = end.at - start.at;
        if far.abs() < STAYS {
            return Vec::new();
        }
        let count = (far.abs() / longest).ceil().clamp(1.0, MOST_STEPS);
        let mut steps = Vec::new();
        let mut nth = 1.0;
        while nth < count {
            steps.push(there(start.at + far * nth / count));
            nth += 1.0;
        }
        steps.push(end);
        if looped {
            closer(&start, steps, &there)
        } else {
            steps
        }
    };
    let mut steps = side(drive.lowest);
    steps.reverse();
    let from = steps.len();
    let above = side(drive.highest);
    steps.push(start);
    steps.extend(above);
    Walk { steps, from }
}

/// `steps`, which follow on `start`, with more of them where a part turns far
/// from one to the next: a linkage near the end of its reach does.
fn closer(start: &Step, steps: Vec<Step>, there: &dyn Fn(f64) -> Step) -> Vec<Step> {
    let mut steps = steps;
    for _ in 0..CLOSER {
        let mut finer: Vec<Step> = Vec::with_capacity(steps.len());
        let mut added = false;
        for step in steps {
            let before = finer.last().unwrap_or(start);
            if turned(before, &step) > FASTEST_DEG {
                finer.push(there(f64::midpoint(before.at, step.at)));
                added = true;
            }
            finer.push(step);
        }
        steps = finer;
        if !added {
            break;
        }
    }
    steps
}

/// The furthest that a part which moved in both turned between two steps, in
/// degrees.
fn turned(one: &Step, other: &Step) -> f64 {
    let angles = other.poses.iter().filter_map(|(piece, pose)| {
        let turn = pose.seen_from(one.poses.get(piece)?).rotation;
        let trace = turn[0][0] + turn[1][1] + turn[2][2];
        Some(((trace - 1.0) / 2.0).clamp(-1.0, 1.0).acos().to_degrees())
    });
    angles.fold(0.0, f64::max)
}

#[cfg(test)]
mod tests;

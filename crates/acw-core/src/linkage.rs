//! Linkages: parts that hold each other in a loop, as the wishbones, the
//! upright, the push rod, the rocker and the shock of a suspension do (F-111;
//! architecture, "Joints that close a loop").
//!
//! In a tree of joints every part has one way to go, and [`crate::motion`]
//! follows it. In a loop they all depend on each other: whoever moves one has
//! to find where the others go. A [`Linkage`] is one such group. Every piece
//! of it has the six freedoms of a rigid body, every joint says in equations
//! what it takes away, and the piece the user moves adds one more. They are
//! solved together by Newton's method, in small steps from where the parts
//! stand, so the parts go the way real ones do and never jump to the
//! linkage's other solution (Haug, "Computer Aided Kinematics and Dynamics of
//! Mechanical Systems", 1989, chapters 3 and 4).
//!
//! Two things are usual in a suspension and trouble plain Newton: a wishbone
//! on two ball ends is held twice along its own axis, and a push rod between
//! two ball ends may spin about its length. So each step is the shortest one
//! that solves the damped equations (Levenberg and Marquardt; Nocedal and
//! Wright, "Numerical Optimization", 2006, 10.3): what is held twice agrees
//! with itself, and what nothing turns does not turn.

use crate::assembly::{Pose, dot, product, shortest_turn, times};
use crate::motion::{Axle, Kind, Range, about_point, cross, square_to, turn};

/// The two sides of a joint meet when they are this close, in millimetres and
/// in degrees: as much as a user can read (NF-21). Joints that say the same
/// twice, as the two ball ends of a wishbone do, never agree to the last
/// digit, and what is left is shared out between them.
pub const MEETS: f64 = 0.01;

/// Equations that are off by less than this hold. It is far below [`MEETS`],
/// since a position is found again from here.
const CLOSED_MM: f64 = 1e-7;

/// A drive is where it is wanted when it is off by no more than this share of
/// what the joints are off.
const DRIVEN: f64 = 0.01;

/// How Newton's method goes about it.
struct Effort {
    /// After so many rounds the pieces count as unable to get there.
    rounds: usize,
    /// The damping of the equations, as a share of their size.
    damping: f64,
    /// The pieces are as near to each other as they get when a step takes
    /// away no more than this share of what is off, in squares.
    settled: f64,
}

/// To bring parts together that do not meet where they stand. Nothing holds
/// them there, so the damping is enough to keep a linkage from going its way
/// only to close a gap by a little more.
const MEET: Effort = Effort {
    rounds: 60,
    damping: 1e-4,
    settled: 0.1,
};

/// For one small step of the way, which takes three or four rounds.
const FOLLOW: Effort = Effort {
    rounds: 12,
    damping: DAMPING,
    settled: 1e-6,
};

/// How far a piece may turn, in radians, or go, as a share of the linkage's
/// size, in one step. The parts cannot pass the point where the linkage could
/// fold the other way within so little.
const STRIDE: f64 = 0.15;

/// The ends of a joint that has none.
const ANYWHERE: (f64, f64) = (f64::NEG_INFINITY, f64::INFINITY);

/// An end of the travel is found this exactly, in degrees or millimetres.
const EXACT: f64 = 1e-6;

/// The damping of the equations, as a share of their size: enough for one
/// that says the same as others, and too little to slow the rest.
const DAMPING: f64 = 1e-11;

/// A movement of which the joints leave less than this share is none: they
/// decide it already.
const LEFT_FREE: f64 = 1e-5;

/// A joint between two pieces of a linkage. Piece 0 is the one that the
/// others are looked at from, and stands still.
#[derive(Debug, Clone, PartialEq)]
pub struct Tie {
    pub kind: Kind,
    pub moves: usize,
    pub on: usize,
    /// Where the joint is on the piece that moves, in the project and while
    /// every piece stands in its place.
    pub axle: Axle,
    /// The same on the piece it hangs on.
    pub on_axle: Axle,
    /// The positions it can take. None for a fixed joint.
    pub range: Option<Range>,
}

/// What moves a linkage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Drive {
    /// The joint with this number: a revolute one or a slider.
    Joint(usize),
    /// A point of a piece, given where it is while the piece stands in its
    /// place, goes along the unit vector `way`, as a wheel goes up.
    Point {
        piece: usize,
        point: [f64; 3],
        way: [f64; 3],
    },
}

/// Where the pieces are.
#[derive(Debug, Clone, PartialEq)]
pub struct Stand {
    /// The way each piece went from its place.
    pub ways: Vec<Pose>,
    /// The position of each joint: degrees, millimetres, or how far a ball
    /// tilts; 0 for a fixed one.
    pub at: Vec<f64>,
}

/// Why a linkage goes no further.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// The joint with this number is at the end of its range: the highest
    /// position, or the lowest.
    Joint { tie: usize, highest: bool },
    /// No joint is at its end, but the pieces do not reach further: a link is
    /// stretched, or stands in line with the next.
    Reach,
}

/// Joints that cannot all be closed at once.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Open {
    /// The joint whose two sides stay furthest apart.
    pub tie: usize,
    pub gap_mm: f64,
    /// How far its two axes lean from each other, for one that has an axis.
    pub gap_deg: f64,
}

impl Open {
    /// How far the joint is open, as a share of what counts as closed.
    fn share(&self) -> f64 {
        self.gap_mm.max(self.gap_deg) / MEETS
    }
}

/// One equation: what is still off, and how that changes when the pieces
/// turn and go. Turns count at the linkage's size, so both are millimetres.
struct Row {
    off: f64,
    parts: [(usize, [f64; 6]); 2],
}

impl Row {
    /// How it changes when the pieces go by `steps`.
    fn along(&self, steps: &[[f64; 6]]) -> f64 {
        let parts = self.parts.iter();
        let parts = parts.flat_map(|(piece, part)| part.iter().zip(&steps[*piece]));
        parts.map(|(a, b)| a * b).sum()
    }
}

/// Pieces that only two balls hold, as a push rod or a shock. They may spin
/// about the line through the two, and nothing says how far.
#[derive(Debug, Clone)]
struct Idle {
    pieces: Vec<usize>,
    /// The two balls: a piece of the group each, and the point on it.
    ends: [(usize, [f64; 3]); 2],
}

/// Pieces and the joints that tie them into loops.
#[derive(Debug, Clone)]
pub struct Linkage {
    ties: Vec<Tie>,
    /// The middle of each piece's joints. A piece turns about it, so that a
    /// turn alone moves it as little as can be.
    centres: Vec<[f64; 3]>,
    size_mm: f64,
    /// For each joint, a unit vector square to its axis on the piece it hangs
    /// on, and the same on the piece that moves.
    marks: Vec<([f64; 3], [f64; 3])>,
    idle: Vec<Idle>,
    /// How far the joints were open where [`Linkage::rest`] left the pieces,
    /// as a share of [`MEETS`].
    given: f64,
}

impl Linkage {
    /// The linkage of `pieces` pieces, piece 0 among them, tied by `ties`.
    pub fn new(pieces: usize, ties: Vec<Tie>) -> Self {
        let mut ties = ties;
        for tie in &mut ties {
            // An axis has no way of its own: the two sides are given one.
            if dot(tie.axle.direction, tie.on_axle.direction) < 0.0 {
                tie.on_axle.direction = tie.on_axle.direction.map(|c| -c);
            }
        }
        let mut centres = vec![[0.0; 3]; pieces];
        let mut counts = vec![0.0_f64; pieces];
        for tie in &ties {
            for (piece, point) in [(tie.moves, tie.axle.point), (tie.on, tie.on_axle.point)] {
                counts[piece] += 1.0;
                centres[piece] = add(centres[piece], point);
            }
        }
        for (centre, count) in centres.iter_mut().zip(&counts) {
            *centre = centre.map(|c| c / count.max(1.0));
        }
        let far = ties
            .iter()
            .flat_map(|tie| {
                let moves = sub(tie.axle.point, centres[tie.moves]);
                [moves, sub(tie.on_axle.point, centres[tie.on])]
            })
            .fold(0.0_f64, |most, arm| most.max(length(arm)));
        let marks = ties
            .iter()
            .map(|tie| {
                let (from, to) = (tie.axle.direction, tie.on_axle.direction);
                let mark = square_to(to);
                (mark, times(&shortest_turn(to, from), mark))
            })
            .collect();
        Self {
            idle: idle(pieces, &ties),
            ties,
            centres,
            size_mm: far.max(1.0),
            marks,
            given: 0.0,
        }
    }

    /// Where the pieces stand with every joint closed, nearest to their
    /// places. When the places fit each other, that is where they are.
    ///
    /// They fit within [`MEETS`]. What is still off there counts as the shape
    /// of the pieces from here on, so that the linkage moves as one that fits.
    pub fn rest(&mut self) -> Result<Stand, Open> {
        let placed = vec![Pose::AS_MODELED; self.centres.len()];
        let ways = if self.widest(&placed).share() <= 1.0 {
            placed
        } else {
            let met = self.close(&placed, &[], &MEET);
            met.map_err(|ways| self.widest(&ways))?
        };
        self.given = self.widest(&ways).share();
        for (tie, marks) in self.ties.iter_mut().zip(&mut self.marks) {
            let (moves, on) = (&ways[tie.moves], &ways[tie.on]);
            let seen = |way: [f64; 3]| back(moves, times(&on.rotation, way));
            let mut apart = sub(on.apply(tie.on_axle.point), moves.apply(tie.axle.point));
            let way = times(&on.rotation, tie.on_axle.direction);
            if tie.kind == Kind::Slider {
                apart = sub(apart, way.map(|c| c * dot(apart, way)));
            }
            tie.axle.point = add(tie.axle.point, back(moves, apart));
            match tie.kind {
                Kind::Ball => {}
                Kind::Fixed | Kind::Slider => {
                    tie.axle.direction = seen(tie.on_axle.direction);
                    marks.1 = seen(marks.0);
                }
                Kind::Revolute => {
                    let straight = seen(tie.on_axle.direction);
                    marks.1 = times(&shortest_turn(tie.axle.direction, straight), marks.1);
                    tie.axle.direction = straight;
                }
            }
        }
        let at = vec![0.0; self.ties.len()];
        Ok(self.stand(ways, &at))
    }

    /// Whether `drive` can move the linkage while the ones in `held` stay.
    pub fn is_free(&self, stand: &Stand, held: &[Drive], drive: Drive) -> bool {
        self.freedom(stand, held, drive) > LEFT_FREE
    }

    /// The drives that settle where the pieces are, apart from idle spins:
    /// of `asked`, from the last to the first, each that the ones after it
    /// leave free, and then joints of the linkage that stay as they are. A
    /// joint that has little to do with what is asked comes first there. So a
    /// wheel that goes up takes its wishbones along, and does not steer.
    pub fn settled(&self, stand: &Stand, asked: &[Drive]) -> (Vec<Drive>, Vec<Drive>) {
        let mut wanted: Vec<Drive> = Vec::new();
        for drive in asked.iter().rev() {
            if !wanted.contains(drive) && self.is_free(stand, &wanted, *drive) {
                wanted.push(*drive);
            }
        }
        let mut others: Vec<(f64, Drive)> = (0..self.ties.len())
            .filter(|i| matches!(self.ties[*i].kind, Kind::Revolute | Kind::Slider))
            .map(Drive::Joint)
            .filter_map(|drive| {
                let alone = self.freedom(stand, &[], drive);
                let beside = self.freedom(stand, &wanted, drive);
                (beside > LEFT_FREE).then(|| (beside / alone, drive))
            })
            .collect();
        // The order of joints that are as free as each other stays.
        others.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut all = wanted.clone();
        for (_, drive) in others {
            if self.is_free(stand, &all, drive) {
                all.push(drive);
            }
        }
        wanted.reverse();
        let still = all.split_off(wanted.len());
        (wanted, still)
    }

    /// How much of the movement along `drive` the joints leave while the
    /// ones in `held` stay, from 0 to 1.
    fn freedom(&self, stand: &Stand, held: &[Drive], drive: Drive) -> f64 {
        let held: Vec<(Drive, f64)> = held.iter().map(|d| (*d, 0.0)).collect();
        let rows = self.rows(&stand.ways, &held);
        let row = self.lead(&stand.ways, drive, 0.0);
        let whole = across(&row, &row).sqrt();
        if whole <= f64::EPSILON {
            return 0.0;
        }
        // What is left of it once all that the others say is taken away.
        let along: Vec<f64> = rows.iter().map(|other| across(other, &row)).collect();
        let Some(shares) = self.solved(&rows, along, DAMPING) else {
            return 0.0;
        };
        let mut left = vec![[0.0; 6]; self.centres.len()];
        for (row, share) in rows.iter().zip(shares).chain([(&row, -1.0)]) {
            for (piece, part) in &row.parts {
                for (sum, c) in left[*piece].iter_mut().zip(part) {
                    *sum -= c * share;
                }
            }
        }
        let left = left.iter().skip(1).flatten().map(|c| c * c).sum::<f64>();
        left.sqrt() / whole
    }

    /// How far along `drive` the pieces are.
    pub fn position(&self, stand: &Stand, drive: Drive) -> f64 {
        match drive {
            Drive::Joint(tie) => stand.at[tie],
            Drive::Point { piece, point, way } => {
                dot(sub(stand.ways[piece].apply(point), point), way)
            }
        }
    }

    /// Moves `stand` along `drive` to the position `to`, while each of `held`
    /// stays where it is, and says what stopped it on the way. A joint that
    /// was past its end already only goes no further past it.
    pub fn go(&self, stand: &mut Stand, held: &[Drive], drive: Drive, to: f64) -> Option<Stop> {
        let mut wanted: Vec<(Drive, f64)> = held
            .iter()
            .map(|held| (*held, self.position(stand, *held)))
            .collect();
        wanted.push((drive, 0.0));
        let last = wanted.len() - 1;
        let mut bounds = self.bounds(stand);
        for held in held {
            // It stays, so it does not go past its end either.
            if let Drive::Joint(tie) = held {
                bounds[*tie] = ANYWHERE;
            }
        }
        let mut now = self.position(stand, drive);
        let mut step = match drive {
            Drive::Joint(tie) if self.ties[tie].kind == Kind::Revolute => STRIDE.to_degrees(),
            _ => STRIDE * self.size_mm,
        };
        let mut smooth = 0;
        // The nearest position where some joint is past its end.
        let mut past: Option<(f64, Stop)> = None;
        while (to - now).abs() > EXACT / 10.0 {
            let mut next = if (to - now).abs() <= step {
                to
            } else {
                now + step.copysign(to - now)
            };
            if let Some((beyond, stop)) = past {
                if (beyond - now).abs() <= EXACT {
                    return Some(stop);
                }
                next = f64::midpoint(now, beyond);
            }
            wanted[last].1 = next;
            let moved = self
                .close(&stand.ways, &wanted, &FOLLOW)
                .ok()
                .filter(|ways| self.is_near(&stand.ways, ways))
                .map(|ways| self.stand(ways, &stand.at));
            let Some(moved) = moved else {
                step = (next - now).abs() / 2.0;
                smooth = 0;
                if step <= EXACT {
                    return Some(past.map_or(Stop::Reach, |(_, stop)| stop));
                }
                continue;
            };
            if let Some(stop) = outside(&moved.at, &bounds) {
                past = Some((next, stop));
                continue;
            }
            *stand = moved;
            now = next;
            smooth += 1;
            if smooth > 2 {
                step *= 2.0;
            }
        }
        None
    }

    /// The lowest and highest position each joint may take, from `stand` on.
    fn bounds(&self, stand: &Stand) -> Vec<(f64, f64)> {
        let ties = self.ties.iter().zip(&stand.at);
        ties.map(|(tie, at)| match tie.range {
            Some(range) if !range.free => (
                range.lowest.min(*at) - EXACT,
                range.highest.max(*at) + EXACT,
            ),
            _ => ANYWHERE,
        })
        .collect()
    }

    /// The pieces at `ways`, with the position of each joint. `before` is
    /// where the joints were just now: a joint that turns further than half
    /// way round counts on.
    fn stand(&self, mut ways: Vec<Pose>, before: &[f64]) -> Stand {
        for idle in &self.idle {
            idle.settle(&mut ways);
        }
        let at = (0..self.ties.len())
            .map(|i| {
                let at = self.position_of(i, &ways);
                if self.ties[i].kind == Kind::Revolute {
                    at + 360.0 * ((before[i] - at) / 360.0).round()
                } else {
                    at
                }
            })
            .collect();
        Stand { ways, at }
    }

    fn position_of(&self, i: usize, ways: &[Pose]) -> f64 {
        let tie = &self.ties[i];
        let (moves, on) = (&ways[tie.moves], &ways[tie.on]);
        let way = times(&on.rotation, tie.on_axle.direction);
        match tie.kind {
            Kind::Fixed => 0.0,
            Kind::Revolute => self.angle(i, ways).to_degrees(),
            Kind::Slider => dot(self.apart(tie, ways), way) - along(tie),
            Kind::Ball => {
                let own = times(&moves.rotation, tie.axle.direction);
                length(cross(way, own)).atan2(dot(way, own)).to_degrees()
            }
        }
    }

    /// How far joint `i` has turned about its axis, in radians.
    fn angle(&self, i: usize, ways: &[Pose]) -> f64 {
        let tie = &self.ties[i];
        let (on_mark, mark) = self.marks[i];
        let way = times(&ways[tie.on].rotation, tie.on_axle.direction);
        let from = times(&ways[tie.on].rotation, on_mark);
        let to = times(&ways[tie.moves].rotation, mark);
        dot(cross(from, to), way).atan2(dot(from, to))
    }

    /// From the joint's point on the piece it hangs on to the one on the
    /// piece that moves.
    fn apart(&self, tie: &Tie, ways: &[Pose]) -> [f64; 3] {
        let moves = ways[tie.moves].apply(tie.axle.point);
        sub(moves, ways[tie.on].apply(tie.on_axle.point))
    }

    /// Whether each piece only went a little from `from` to `to`.
    fn is_near(&self, from: &[Pose], to: &[Pose]) -> bool {
        let pieces = from.iter().zip(to).zip(&self.centres);
        pieces.into_iter().all(|((from, to), centre)| {
            let went = length(sub(to.apply(*centre), from.apply(*centre)));
            let trace: f64 = (0..3).map(|i| dot(from.rotation[i], to.rotation[i])).sum();
            let turned = ((trace - 1.0) / 2.0).clamp(-1.0, 1.0).acos();
            // Room for what follows the step that was asked for.
            went <= 2.0 * STRIDE * self.size_mm && turned <= 2.0 * STRIDE
        })
    }

    /// The joint that stays open the furthest.
    fn widest(&self, ways: &[Pose]) -> Open {
        let gaps = self.ties.iter().enumerate().map(|(i, tie)| {
            let apart = self.apart(tie, ways);
            let way = times(&ways[tie.on].rotation, tie.on_axle.direction);
            let apart = match tie.kind {
                Kind::Slider => sub(apart, way.map(|c| c * dot(apart, way))),
                _ => apart,
            };
            let own = times(&ways[tie.moves].rotation, tie.axle.direction);
            let lean = length(cross(way, own)).atan2(dot(way, own));
            let lean = match tie.kind {
                Kind::Ball => 0.0,
                Kind::Revolute => lean,
                // Nor does one turn about the axis in the other.
                Kind::Fixed | Kind::Slider => lean.max(self.angle(i, ways).abs()),
            };
            Open {
                tie: i,
                gap_mm: length(apart),
                gap_deg: lean.to_degrees(),
            }
        });
        gaps.reduce(|a, b| if b.share() > a.share() { b } else { a })
            .unwrap_or(Open {
                tie: 0,
                gap_mm: 0.0,
                gap_deg: 0.0,
            })
    }

    /// The pieces with every joint closed and every drive where it is wanted,
    /// from `ways` on. The error is the nearest they came to it.
    ///
    /// Where joints say the same twice and do not quite agree, the steps lead
    /// to where they are off the least. That counts as closed within
    /// [`MEETS`], but only with the drives where they are wanted
    /// ([`DRIVEN`]): one that is off as much as the joints pulls them open.
    fn close(
        &self,
        ways: &[Pose],
        wanted: &[(Drive, f64)],
        effort: &Effort,
    ) -> Result<Vec<Pose>, Vec<Pose>> {
        let mut ways = ways.to_vec();
        let mut rows = self.rows(&ways, wanted);
        for _ in 0..effort.rounds {
            if rows.iter().all(|row| row.off.abs() < CLOSED_MM) {
                return Ok(ways);
            }
            let Some(steps) = self.steps(&rows, effort.damping) else {
                return Err(ways);
            };
            let worth = squares(&rows);
            // How much of it the step takes away, as far as the equations say.
            let gain: f64 = rows.iter().map(|row| -row.off * row.along(&steps)).sum();
            if gain <= effort.settled * worth {
                let (joints, drives) = rows.split_at(rows.len() - wanted.len());
                let driven = most_off(drives) <= DRIVEN * most_off(joints);
                let closed = self.given + self.widest(&ways).share() <= 1.0;
                return if driven && closed {
                    Ok(ways)
                } else {
                    Err(ways)
                };
            }
            let longest = steps.iter().fold(0.0_f64, |most, step| {
                most.max(length([step[0], step[1], step[2]]))
                    .max(length([step[3], step[4], step[5]]))
            });
            let mut share = (4.0 * STRIDE * self.size_mm / longest).min(1.0);
            loop {
                let next = self.stepped(&ways, &steps, share);
                let after = self.rows(&next, wanted);
                if squares(&after) < worth - 1e-4 * share * gain {
                    (ways, rows) = (next, after);
                    break;
                }
                share /= 2.0;
                if share < 1e-6 {
                    return Err(ways);
                }
            }
        }
        Err(ways)
    }

    /// The pieces after `share` of `steps`: each turns about its own centre,
    /// which goes along.
    fn stepped(&self, ways: &[Pose], steps: &[[f64; 6]], share: f64) -> Vec<Pose> {
        let pieces = ways.iter().zip(steps).zip(&self.centres);
        pieces
            .map(|((way, step), centre)| {
                let turns = [step[0], step[1], step[2]].map(|c| c * share / self.size_mm);
                let angle = length(turns);
                let rotation = if angle > 0.0 {
                    let about = turns.map(|c| c / angle);
                    product(&turn(about, angle.to_degrees()), &way.rotation)
                } else {
                    way.rotation
                };
                let goes = [step[3], step[4], step[5]].map(|c| c * share);
                let stands = add(way.apply(*centre), goes);
                Pose {
                    move_mm: sub(stands, times(&rotation, *centre)),
                    rotation,
                }
            })
            .collect()
    }

    /// The shortest step of all pieces that takes away what is off.
    fn steps(&self, rows: &[Row], damping: f64) -> Option<Vec<[f64; 6]>> {
        let off = rows.iter().map(|row| -row.off).collect();
        let shares = self.solved(rows, off, damping)?;
        let mut steps = vec![[0.0; 6]; self.centres.len()];
        for (row, share) in rows.iter().zip(shares) {
            for (piece, part) in &row.parts {
                for (step, c) in steps[*piece].iter_mut().zip(part) {
                    *step += c * share;
                }
            }
        }
        steps[0] = [0.0; 6];
        Some(steps)
    }

    /// The shares of `rows` that make up `right`, by the damped normal
    /// equations and Cholesky's method.
    fn solved(&self, rows: &[Row], mut right: Vec<f64>, damping: f64) -> Option<Vec<f64>> {
        let count = rows.len();
        let mut all = vec![0.0; count * count];
        for i in 0..count {
            for j in 0..=i {
                all[i * count + j] = across(&rows[i], &rows[j]);
            }
        }
        let largest = (0..count).fold(0.0_f64, |most, i| most.max(all[i * count + i]));
        for i in 0..count {
            all[i * count + i] += damping * largest;
        }
        for i in 0..count {
            for j in 0..=i {
                let before: f64 = (0..j)
                    .map(|k| all[i * count + k] * all[j * count + k])
                    .sum();
                let left = all[i * count + j] - before;
                all[i * count + j] = if i == j {
                    if left <= 0.0 {
                        return None;
                    }
                    left.sqrt()
                } else {
                    left / all[j * count + j]
                };
            }
        }
        for i in 0..count {
            let before: f64 = (0..i).map(|k| all[i * count + k] * right[k]).sum();
            right[i] = (right[i] - before) / all[i * count + i];
        }
        for i in (0..count).rev() {
            let after: f64 = (i + 1..count).map(|k| all[k * count + i] * right[k]).sum();
            right[i] = (right[i] - after) / all[i * count + i];
        }
        Some(right)
    }

    /// Every equation of the joints, and of the drives with the position each
    /// is wanted at.
    fn rows(&self, ways: &[Pose], wanted: &[(Drive, f64)]) -> Vec<Row> {
        let mut rows = Vec::new();
        for (i, tie) in self.ties.iter().enumerate() {
            let on = &ways[tie.on];
            let way = times(&on.rotation, tie.on_axle.direction);
            let side = times(&on.rotation, self.marks[i].0);
            let third = cross(way, side);
            let own = times(&ways[tie.moves].rotation, tie.axle.direction);
            match tie.kind {
                Kind::Slider => {
                    rows.push(self.level(tie, ways, side));
                    rows.push(self.level(tie, ways, third));
                }
                _ => {
                    for axis in Pose::AS_MODELED.rotation {
                        rows.push(self.meet(tie, ways, axis));
                    }
                }
            }
            if tie.kind != Kind::Ball {
                rows.push(self.square(tie, own, side));
                rows.push(self.square(tie, own, third));
            }
            if matches!(tie.kind, Kind::Slider | Kind::Fixed) {
                let mark = times(&ways[tie.moves].rotation, self.marks[i].1);
                rows.push(self.square(tie, mark, third));
            }
        }
        rows.extend(
            wanted
                .iter()
                .map(|(drive, to)| self.lead(ways, *drive, *to)),
        );
        rows
    }

    /// The two points of the joint are at one height along `axis`, a
    /// direction of the project.
    fn meet(&self, tie: &Tie, ways: &[Pose], axis: [f64; 3]) -> Row {
        let part = |piece: usize, point: [f64; 3], sign: f64| {
            (piece, self.goes(&ways[piece], piece, point, axis, sign))
        };
        Row {
            off: dot(self.apart(tie, ways), axis),
            parts: [
                part(tie.moves, tie.axle.point, 1.0),
                part(tie.on, tie.on_axle.point, -1.0),
            ],
        }
    }

    /// The same along `axis`, a direction that goes along with the piece the
    /// joint hangs on.
    fn level(&self, tie: &Tie, ways: &[Pose], axis: [f64; 3]) -> Row {
        let mut row = self.meet(tie, ways, axis);
        let turns = cross(axis, self.apart(tie, ways));
        for (sum, c) in row.parts[1].1.iter_mut().zip(turns) {
            *sum += c / self.size_mm;
        }
        row
    }

    /// `own`, a direction of the piece that moves, is square to `other`, one
    /// of the piece it hangs on.
    fn square(&self, tie: &Tie, own: [f64; 3], other: [f64; 3]) -> Row {
        let [x, y, z] = cross(own, other);
        Row {
            off: dot(own, other) * self.size_mm,
            parts: [
                (tie.moves, [x, y, z, 0.0, 0.0, 0.0]),
                (tie.on, [-x, -y, -z, 0.0, 0.0, 0.0]),
            ],
        }
    }

    /// `drive` is at the position `to`.
    fn lead(&self, ways: &[Pose], drive: Drive, to: f64) -> Row {
        match drive {
            Drive::Point { piece, point, way } => Row {
                off: dot(sub(ways[piece].apply(point), point), way) - to,
                parts: [
                    (piece, self.goes(&ways[piece], piece, point, way, 1.0)),
                    (0, [0.0; 6]),
                ],
            },
            Drive::Joint(i) => {
                let tie = &self.ties[i];
                let way = times(&ways[tie.on].rotation, tie.on_axle.direction);
                if tie.kind == Kind::Slider {
                    let mut row = self.level(tie, ways, way);
                    row.off -= along(tie) + to;
                    return row;
                }
                let off = self.angle(i, ways) - to.to_radians();
                let whole = std::f64::consts::TAU;
                let [x, y, z] = way;
                Row {
                    off: (off - whole * (off / whole).round()) * self.size_mm,
                    parts: [
                        (tie.moves, [x, y, z, 0.0, 0.0, 0.0]),
                        (tie.on, [-x, -y, -z, 0.0, 0.0, 0.0]),
                    ],
                }
            }
        }
    }

    /// How a point of a piece goes along `axis` when the piece turns about
    /// its centre and goes.
    fn goes(
        &self,
        way: &Pose,
        piece: usize,
        point: [f64; 3],
        axis: [f64; 3],
        sign: f64,
    ) -> [f64; 6] {
        let arm = times(&way.rotation, sub(point, self.centres[piece]));
        let [a, b, c] = cross(arm, axis).map(|c| c * sign / self.size_mm);
        let [x, y, z] = axis.map(|c| c * sign);
        [a, b, c, x, y, z]
    }
}

impl Idle {
    /// Spins the group so that its first piece turned the shortest way that
    /// its two ends allow. So it stands the same way whatever led there.
    fn settle(&self, ways: &mut [Pose]) {
        let [from, to] = self.ends.map(|(piece, point)| ways[piece].apply(point));
        let [was_from, was_to] = self.ends.map(|(_, point)| point);
        let (line, was) = (sub(to, from), sub(was_to, was_from));
        let (long, was_long) = (length(line), length(was));
        if long <= CLOSED_MM || was_long <= CLOSED_MM {
            return;
        }
        let line = line.map(|c| c / long);
        let wanted = shortest_turn(was.map(|c| c / was_long), line);
        // The spin that takes a direction square to the line from where it
        // is to where it is wanted.
        let mark = square_to(line);
        let is = ways[self.pieces[0]].rotation;
        let back = std::array::from_fn(|i| dot([wanted[0][i], wanted[1][i], wanted[2][i]], mark));
        let now = times(&is, back);
        let spin = dot(cross(now, mark), line).atan2(dot(now, mark));
        let spin = about_point(&turn(line, spin.to_degrees()), from);
        for piece in &self.pieces {
            ways[*piece] = spin.then(&ways[*piece]);
        }
    }
}

/// The groups of pieces that hang between two balls and are tied to nothing
/// else.
fn idle(pieces: usize, ties: &[Tie]) -> Vec<Idle> {
    let balls: Vec<usize> = (0..ties.len())
        .filter(|i| ties[*i].kind == Kind::Ball)
        .collect();
    let mut found: Vec<Idle> = Vec::new();
    for (nth, one) in balls.iter().enumerate() {
        for other in &balls[nth + 1..] {
            // What a piece still hangs together with once the two are gone.
            let group = |start: usize| {
                let mut group = vec![start];
                let mut next = 0;
                while let Some(piece) = group.get(next).copied() {
                    next += 1;
                    for (i, tie) in ties.iter().enumerate() {
                        if i == *one || i == *other {
                            continue;
                        }
                        for (a, b) in [(tie.moves, tie.on), (tie.on, tie.moves)] {
                            if a == piece && !group.contains(&b) {
                                group.push(b);
                            }
                        }
                    }
                }
                group
            };
            for start in [ties[*one].moves, ties[*one].on] {
                let mut group = group(start);
                let end = |tie: &Tie| match (group.contains(&tie.moves), group.contains(&tie.on)) {
                    (true, false) => Some((tie.moves, tie.axle.point)),
                    (false, true) => Some((tie.on, tie.on_axle.point)),
                    _ => None,
                };
                let (Some(a), Some(b)) = (end(&ties[*one]), end(&ties[*other])) else {
                    continue;
                };
                if group.contains(&0) || group.len() >= pieces {
                    continue;
                }
                group.sort_unstable();
                found.push(Idle {
                    pieces: group,
                    ends: [a, b],
                });
            }
        }
    }
    // A group within another, as a rod whose carrier hangs between two balls
    // as well, settles after it.
    found.sort_by_key(|idle| std::cmp::Reverse(idle.pieces.len()));
    found
}

/// The joint that is past its end, if one is.
fn outside(at: &[f64], bounds: &[(f64, f64)]) -> Option<Stop> {
    let ties = at.iter().zip(bounds).enumerate();
    ties.into_iter().find_map(|(tie, (at, (lowest, highest)))| {
        let past = at < lowest || at > highest;
        past.then_some(Stop::Joint {
            tie,
            highest: at > highest,
        })
    })
}

/// How far along a slider's axis its two points lie while the pieces stand in
/// their places: that is its position 0.
fn along(tie: &Tie) -> f64 {
    dot(
        sub(tie.axle.point, tie.on_axle.point),
        tie.on_axle.direction,
    )
}

/// How much two equations say of the same movement. Piece 0 does not move.
fn across(a: &Row, b: &Row) -> f64 {
    let mut sum = 0.0;
    for (piece, part) in a.parts.iter().filter(|(piece, _)| *piece != 0) {
        for (_, other) in b.parts.iter().filter(|(other, _)| other == piece) {
            sum += part.iter().zip(other).map(|(a, b)| a * b).sum::<f64>();
        }
    }
    sum
}

/// What the worst of `rows` is off.
fn most_off(rows: &[Row]) -> f64 {
    rows.iter().fold(0.0, |most, row| most.max(row.off.abs()))
}

/// A direction of the project, as a piece sees it that went by `way`.
fn back(way: &Pose, direction: [f64; 3]) -> [f64; 3] {
    let [x, y, z] = way.rotation;
    std::array::from_fn(|i| dot([x[i], y[i], z[i]], direction))
}

fn squares(rows: &[Row]) -> f64 {
    rows.iter().map(|row| row.off * row.off).sum()
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] + b[i])
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}

fn length(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

#[cfg(test)]
mod tests;

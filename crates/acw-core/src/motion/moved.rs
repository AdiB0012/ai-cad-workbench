//! Where the parts stand once joints are moved, in trees and in loops of
//! joints alike (F-111; architecture, "Moving joints").
//!
//! The parts and the joints between them are a graph. It falls apart into
//! groups that share no more than one part: a joint on its own, which moves
//! what hangs on it, or a loop, whose joints [`crate::linkage`] solves
//! together. Each group moves on the part through which it hangs on the
//! project, so the groups are worked out from the project outwards.

use std::collections::{BTreeMap, BTreeSet};

use super::{Asked, Axle, HALF, Kind, Link, Moved, OpenLoop, Range, Stopped, whole};
use crate::assembly::Pose;
use crate::linkage::{Drive, Linkage, Stop, Tie};

/// The joints as a graph. Piece 0 is the project with every part that no
/// joint moves.
pub(super) struct Graph<'l> {
    /// The other pieces by name, from 1 on.
    pieces: Vec<&'l str>,
    /// For each joint, the piece it moves and the one it hangs on.
    pub(super) edges: Vec<(usize, usize)>,
    /// For each piece the project holds, the joint it hangs by, the piece
    /// beyond it, and how many joints away the project is.
    above: Vec<Option<(usize, usize, usize)>>,
    /// The joints that move together, from the project outwards.
    pub(super) groups: Vec<Vec<usize>>,
}

/// The place a piece belongs to: a shock's rod is a piece of its own.
pub(super) fn place_of(piece: &str) -> &str {
    piece.split_once(HALF).map_or(piece, |(place, _)| place)
}

impl<'l> Graph<'l> {
    /// The graph of `joints`, each given as the piece it moves and the one it
    /// hangs on.
    pub(super) fn of(joints: &[(&'l str, Option<&'l str>)]) -> Self {
        // A shock that no other joint moves stands still, and only its rod
        // goes in and out.
        let inside = |on: Option<&str>, place: &str| on.is_some_and(|on| place_of(on) == place);
        let moved: BTreeSet<&str> = joints
            .iter()
            .map(|(moves, on)| (place_of(moves), *on))
            .filter(|(place, on)| !inside(*on, place))
            .map(|(place, _)| place)
            .collect();
        let mut numbers: BTreeMap<&str, usize> = BTreeMap::new();
        let mut pieces = Vec::new();
        let mut number = |piece: &'l str| {
            if place_of(piece) == piece && !moved.contains(piece) {
                return 0;
            }
            *numbers.entry(piece).or_insert_with(|| {
                pieces.push(piece);
                pieces.len()
            })
        };
        let edges: Vec<(usize, usize)> = joints
            .iter()
            .map(|(moves, on)| (number(moves), on.map_or(0, &mut number)))
            .collect();
        let mut graph = Self {
            above: vec![None; pieces.len() + 1],
            pieces,
            edges,
            groups: Vec::new(),
        };
        let reached = graph.climb();
        graph.group(&reached);
        graph
    }

    /// Finds the way from each piece to the project, the shortest first, and
    /// returns the pieces in that order.
    fn climb(&mut self) -> Vec<usize> {
        let mut near: Vec<Vec<(usize, usize)>> = vec![Vec::new(); self.pieces.len() + 1];
        for (edge, (moves, on)) in self.edges.iter().enumerate() {
            near[*moves].push((edge, *on));
            near[*on].push((edge, *moves));
        }
        let mut reached = vec![0];
        let mut next = 0;
        while let Some(piece) = reached.get(next).copied() {
            next += 1;
            let far = self.above[piece].map_or(0, |(_, _, far)| far);
            for (edge, other) in &near[piece] {
                if *other != 0 && self.above[*other].is_none() {
                    self.above[*other] = Some((*edge, piece, far + 1));
                    reached.push(*other);
                }
            }
        }
        reached
    }

    /// Joins the joints of every loop. A joint beside the ways to the project
    /// closes one, and two loops that share a joint move together.
    fn group(&mut self, reached: &[usize]) {
        fn root(of: &mut [usize], mut edge: usize) -> usize {
            while of[edge] != edge {
                of[edge] = of[of[edge]];
                edge = of[edge];
            }
            edge
        }
        let mut of: Vec<usize> = (0..self.edges.len()).collect();
        for (edge, (moves, on)) in self.edges.iter().enumerate() {
            let (mut a, mut b) = (*moves, *on);
            while a != b {
                let far = |piece: usize| self.above[piece].map_or(0, |(_, _, far)| far);
                let (from, other) = if far(a) >= far(b) { (a, b) } else { (b, a) };
                let Some((by, to, _)) = self.above[from] else {
                    // Neither hangs on the project.
                    break;
                };
                let (one, two) = (root(&mut of, edge), root(&mut of, by));
                of[one] = two;
                (a, b) = (to, other);
            }
        }
        let mut order: Vec<usize> = Vec::new();
        let mut found: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for piece in reached {
            if let Some((by, _, _)) = self.above[*piece] {
                let group = root(&mut of, by);
                if !order.contains(&group) {
                    order.push(group);
                }
            }
        }
        for (edge, (moves, _)) in self.edges.iter().enumerate() {
            if self.above[*moves].is_some() {
                found.entry(root(&mut of, edge)).or_default().push(edge);
            }
        }
        self.groups = order
            .into_iter()
            .filter_map(|group| found.remove(&group))
            .collect();
    }

    /// Whether the place `name` stands still, since no joint moves it.
    pub(super) fn stands(&self, name: &str) -> bool {
        self.number(name).is_none()
    }

    /// Whether the piece `name` hangs on the project, over other parts or
    /// itself. A part that no joint moves stands there.
    pub(super) fn holds(&self, name: &str) -> bool {
        self.number(name)
            .is_none_or(|piece| self.above[piece].is_some())
    }

    /// The places that stand on a loop or hang on one of its pieces.
    fn lifts(&self, placed: &BTreeMap<String, Pose>) -> Vec<Lift<'l>> {
        let pieces = self.pieces.iter().enumerate();
        let lifts = pieces.filter_map(|(nth, place)| {
            let mut piece = nth + 1;
            loop {
                let (by, _, _) = self.above[piece]?;
                let group = self.groups.iter().find(|group| group.contains(&by))?;
                if group.len() > 1 {
                    break;
                }
                piece = self.above[piece]?.1;
            }
            let point = placed.get(*place)?.move_mm;
            Some(Lift {
                place,
                piece,
                point,
            })
        });
        lifts.collect()
    }

    /// The places that turn all the way round on a piece of the loop `group`,
    /// as the wheels of a suspension do, by name.
    pub(super) fn wheels(&self, group: &[usize], links: &[Link]) -> Vec<&'l str> {
        let on_loop = |on: usize| {
            on != 0
                && group.iter().any(|edge| {
                    let (moves, carries) = self.edges[*edge];
                    moves == on || carries == on
                })
        };
        let turning = links.iter().zip(&self.edges).enumerate();
        let turning = turning.filter(|(nth, (link, (_, on)))| {
            let free = link.range.is_some_and(|range| range.free);
            free && !group.contains(nth) && on_loop(*on)
        });
        let mut wheels: Vec<&str> = turning
            .filter_map(|(_, (_, (moves, _)))| Some(self.pieces[moves.checked_sub(1)?]))
            .collect();
        wheels.sort_unstable();
        wheels.dedup();
        wheels
    }

    fn number(&self, name: &str) -> Option<usize> {
        self.pieces
            .iter()
            .position(|piece| *piece == name)
            .map(|at| at + 1)
    }

    /// The pieces of a group: first the one through which it hangs on the
    /// project, then the ones that move.
    fn pieces_of(&self, group: &[usize]) -> Vec<usize> {
        let mut pieces: Vec<usize> = Vec::new();
        for edge in group {
            let (moves, on) = self.edges[*edge];
            for piece in [moves, on] {
                if !pieces.contains(&piece) {
                    pieces.push(piece);
                }
            }
        }
        let far = |piece: &usize| self.above[*piece].map_or(0, |(_, _, far)| far);
        pieces.sort_by_key(|piece| (far(piece), *piece));
        pieces
    }

    /// The places that move when the joint with the number `edge` does.
    pub(super) fn carried(&self, edge: usize) -> BTreeSet<&'l str> {
        let mut found = BTreeSet::new();
        for group in &self.groups {
            let pieces = self.pieces_of(group);
            if group.contains(&edge) || found.contains(&pieces[0]) {
                found.extend(pieces.into_iter().skip(1));
            }
        }
        let places = found.into_iter().map(|piece| self.pieces[piece - 1]);
        places.map(place_of).collect()
    }
}

/// See [`super::moved`].
pub(super) fn moved(links: &[Link], placed: &BTreeMap<String, Pose>, asked: &[Asked]) -> Moved {
    let joints: Vec<(&str, Option<&str>)> = links
        .iter()
        .map(|link| (link.moves.as_str(), link.on.as_deref()))
        .collect();
    let graph = Graph::of(&joints);
    let mut work = Work {
        lifts: graph.lifts(placed),
        graph,
        links,
        asked,
        out: Moved::default(),
    };
    for link in links {
        if let Some(rest) = link.at_rest() {
            let said = link.said(rest);
            work.out.positions.insert(link.name.clone(), said);
        }
    }
    // The way each piece went from its place.
    let mut ways = vec![Pose::AS_MODELED; work.graph.pieces.len() + 1];
    for group in work.graph.groups.clone() {
        let pieces = work.graph.pieces_of(&group);
        let root = ways[pieces[0]];
        let went = match group.as_slice() {
            [one] => vec![work.alone(*one, pieces[0])],
            // The parts of a loop that nobody could work out go along with
            // the one it hangs on.
            _ => (work.looped(&group, &pieces, &root))
                .unwrap_or_else(|| vec![Pose::AS_MODELED; pieces.len() - 1]),
        };
        for (piece, way) in pieces.iter().skip(1).zip(went) {
            ways[*piece] = root.then(&way);
        }
    }
    let Work { graph, mut out, .. } = work;
    for (piece, way) in graph.pieces.iter().zip(ways.iter().skip(1)) {
        let Some(pose) = placed.get(place_of(piece)) else {
            continue;
        };
        let stands = way.then(pose);
        if stands.differs(pose) {
            out.poses.insert((*piece).to_string(), stands);
        }
    }
    out
}

/// A place that can be lifted: the piece of a loop it stands on, and where
/// its part's origin is.
struct Lift<'l> {
    place: &'l str,
    piece: usize,
    point: [f64; 3],
}

struct Work<'l> {
    graph: Graph<'l>,
    links: &'l [Link],
    asked: &'l [Asked],
    lifts: Vec<Lift<'l>>,
    out: Moved,
}

impl Work<'_> {
    /// Notes why `asked` did not go all the way, when it was asked for last.
    fn stops(&mut self, nth: usize, stopped: Option<Stopped>) {
        if nth + 1 == self.asked.len() {
            self.out.stopped = stopped;
        }
    }

    /// The way the one piece on a joint of its own goes. When the joint moves
    /// the piece nearer to the project, `root`, the other one goes the way
    /// back.
    fn alone(&mut self, edge: usize, root: usize) -> Pose {
        let link = &self.links[edge];
        let mut position = link.at_rest();
        for (nth, asked) in self.asked.iter().enumerate() {
            let Asked::Joint {
                joint,
                position: to,
            } = asked
            else {
                continue;
            };
            let Some(held) = link.held(&link.meant(to)).filter(|_| *joint == link.name) else {
                continue;
            };
            self.stops(nth, link.stopped(to));
            let said = link.said(held.clone());
            self.out.positions.insert(link.name.clone(), said);
            position = Some(held);
        }
        let way = link.step(position.as_ref());
        let turned = self.graph.edges[edge].0 == root;
        if turned { back(&way) } else { way }
    }

    /// The way each piece of a loop goes, but for the first, on which the
    /// loop hangs and which itself went by `root`.
    fn looped(&mut self, group: &[usize], pieces: &[usize], root: &Pose) -> Option<Vec<Pose>> {
        let links = self.links;
        let here = |piece: usize| pieces.iter().position(|p| *p == piece);
        let ties: Option<Vec<Tie>> = group
            .iter()
            .map(|edge| {
                let (moves, on) = self.graph.edges[*edge];
                links[*edge].tie(here(moves)?, here(on)?)
            })
            .collect();
        let mut linkage = Linkage::new(pieces.len(), ties?);
        let mut stand = match linkage.rest() {
            Ok(rest) => rest,
            Err(open) => {
                let names = pieces.iter().skip(1);
                let places = names.map(|piece| place_of(self.graph.pieces[*piece - 1]).to_string());
                self.out.open.push(OpenLoop {
                    joint: links[group[open.tie]].name.clone(),
                    gap_mm: open.gap_mm,
                    gap_deg: open.gap_deg,
                    places: places.collect::<BTreeSet<_>>().into_iter().collect(),
                });
                return None;
            }
        };
        // Up is along Z of the project, however the first piece turned.
        let up = root.rotation[2];
        let lift = |lift: &Lift| {
            Some(Drive::Point {
                piece: here(lift.piece).filter(|piece| *piece != 0)?,
                point: lift.point,
                way: up,
            })
        };
        // Each drive once, where it is asked for last.
        let mut drives: Vec<(usize, Drive, f64, Option<Stopped>)> = Vec::new();
        for (nth, asked) in self.asked.iter().enumerate() {
            let drive = match asked {
                Asked::Joint { joint, position } => group
                    .iter()
                    .position(|edge| links[*edge].name == *joint)
                    .and_then(|tie| {
                        let link = &links[group[tie]];
                        let to = link.held(&link.meant(position))?;
                        let [to] = to.as_slice() else { return None };
                        Some((Drive::Joint(tie), *to, link.stopped(position)))
                    }),
                Asked::Lift { place, up_mm } => self
                    .lifts
                    .iter()
                    .find(|lift| lift.place == *place && up_mm.is_finite())
                    .and_then(lift)
                    .map(|drive| (drive, *up_mm, None)),
            };
            if let Some((drive, to, its_end)) = drive {
                drives.retain(|(_, other, _, _)| *other != drive);
                drives.push((nth, drive, to, its_end));
            }
        }
        let wanted: Vec<Drive> = drives.iter().map(|(_, drive, _, _)| *drive).collect();
        let (free, still) = linkage.settled(&stand, &wanted);
        for (nth, drive, to, its_end) in drives {
            if !free.contains(&drive) {
                continue;
            }
            let others = free.iter().chain(&still).copied();
            let held: Vec<Drive> = others.filter(|other| *other != drive).collect();
            let stopped = match linkage.go(&mut stand, &held, drive, to) {
                None => its_end,
                Some(Stop::Reach) => Some(Stopped::Reach),
                Some(Stop::Joint { tie, highest }) => Some(Stopped::Joint {
                    joint: links[group[tie]].name.clone(),
                    highest,
                }),
            };
            self.stops(nth, stopped);
        }
        for (tie, edge) in group.iter().enumerate() {
            let link = &links[*edge];
            let position = match link.kind {
                Kind::Fixed => continue,
                Kind::Ball => {
                    let (moves, on) = self.graph.edges[*edge];
                    let way = |piece| Some(stand.ways[here(piece)?]);
                    let turned = way(moves).zip(way(on));
                    turned.and_then(|(moves, on)| link.angles(&moves.seen_from(&on).rotation))
                }
                _ if link.range.is_some_and(|range| range.free) => Some(vec![whole(stand.at[tie])]),
                _ => Some(vec![stand.at[tie]]),
            };
            if let Some(position) = position {
                let said = link.said(position);
                self.out.positions.insert(link.name.clone(), said);
            }
            if link.kind == Kind::Ball || !linkage.is_free(&stand, &[], Drive::Joint(tie)) {
                self.out.follows.insert(link.name.clone());
            }
        }
        for found in &self.lifts {
            let Some(drive) = lift(found) else { continue };
            if linkage.is_free(&stand, &[], drive) {
                let up = linkage.position(&stand, drive);
                self.out.lifts.insert(found.place.to_string(), up);
            }
        }
        Some(stand.ways.split_off(1))
    }
}

/// The way back.
fn back(way: &Pose) -> Pose {
    Pose::AS_MODELED.seen_from(way)
}

impl Link {
    fn tie(&self, moves: usize, on: usize) -> Option<Tie> {
        let still = Axle {
            point: [0.0; 3],
            direction: [0.0, 0.0, 1.0],
        };
        let fixed = self.kind == Kind::Fixed;
        let (axle, on_axle, range): (Axle, Axle, Option<Range>) = if fixed {
            (still, still, None)
        } else {
            let (axle, on_axle) = self.axles?;
            (axle, on_axle, Some(self.range?))
        };
        Some(Tie {
            kind: self.kind,
            moves,
            on,
            axle,
            on_axle,
            range,
        })
    }

    /// Why the joint does not go to `position`: it is past the joint's own
    /// end.
    fn stopped(&self, position: &[f64]) -> Option<Stopped> {
        let range = self.range.filter(|range| !range.free)?;
        let position = self.meant(position);
        let first = *position.first()?;
        let past = first > range.highest || self.kind != Kind::Ball && first < range.lowest;
        past.then(|| Stopped::Joint {
            joint: self.name.clone(),
            highest: first > range.highest,
        })
    }
}

#[cfg(test)]
mod tests;

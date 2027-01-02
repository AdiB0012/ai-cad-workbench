//! Several parts on one build plate (F-511; architecture, "Several parts on
//! one plate").
//!
//! [`Usable::pack`] lays pieces out on as few plates as it finds, and
//! [`Usable::nearest_free`] says where a piece the user drops comes to lie.
//! Both know a piece by its box as it lies on the plate: X and Y. The packer
//! turns it by nothing or a quarter turn about Z.
//!
//! - **The distance** between two pieces is what a slicer leaves. PrusaSlicer
//!   keeps [`APART_MM`] by default (`ArrangeSettingsView.hpp`, `d_obj`, in
//!   version 2.9.4). Bambu Studio and OrcaSlicer leave less between plain
//!   parts, and [`SUPPORT_REACH_MM`] on each side of a part that gets their
//!   default supports, trees (`ModelArrange.cpp`: `brim_width` 24 mm, halved
//!   in `Arrange.cpp`, `update_selected_items_inflation`; Bambu Studio at
//!   9d78c04, OrcaSlicer 2.5.4 at 74449c7).
//! - **The plate** is the usable area less its margin and its exclusion
//!   zones (F-802). A piece stays [`ZONE_APART_MM`] off a zone, as Bambu
//!   Studio's own arranging does (`Arrange.cpp`, `exclusion_gap`), and one
//!   with supports keeps its reach from the edge and the zones too. Where no
//!   place is left that way, a hair from the zone will do: OrcaSlicer refuses
//!   a plate where a part touches one.
//! - **The corners of a box** may hold nothing of the piece, as those of a long
//!   one on the slant. A zone that reaches only into such a corner is not in
//!   its way ([`Piece::cut_mm`]). Two pieces keep their distance by their
//!   boxes all the same.
//! - **In the middle**: a slicer moves everything it opens to the middle of
//!   its bed, as one ([`Usable::slicer_move`]). So a piece goes on a plate
//!   only if all on it stay clear there, and the plate then lies there. One
//!   that is too large for that lies alone, as near to the middle as it goes.
//! - **As few plates as it finds**: the pieces go down one after the other,
//!   each on the first plate with room, as far to the front as it goes. That
//!   is tried with the pieces in several orders, and the pieces that needed
//!   another plate go first in the next try. The best try counts. The fewest
//!   plates there could be is not worked out, since that takes longer than
//!   anyone waits.
//! - **The same every time** (NF-09): lengths are whole hundredths of a
//!   millimetre, no try is random, and equal pieces go down in the order
//!   they came.

use crate::outline::Turned;
use crate::profile::Usable;
use crate::volume::SLACK_MM;

/// What two pieces keep between them, in mm.
pub const APART_MM: f64 = 6.0;

/// How far around a piece its supports may reach, in mm. Nothing else lies
/// there.
pub const SUPPORT_REACH_MM: f64 = 12.0;

/// What a piece keeps to an exclusion zone, in mm.
pub const ZONE_APART_MM: f64 = 1.0;

/// The least a slicer takes between a piece and an exclusion zone, in mm.
pub(crate) const HAIR_MM: f64 = 0.01;

/// How much less than its distance a piece may keep before anyone says so, in
/// mm. A part that grew by a hair need not be laid out again.
const PLAY_MM: f64 = 0.5;

/// How far a slicer may move a plate before anyone says so, in mm.
const MOVED_MM: f64 = 0.1;

/// How often the pieces that needed one more plate are tried first.
const RETRIES: usize = 24;

/// A length in hundredths of a millimetre.
type Units = i64;

const UNITS_PER_MM: f64 = 100.0;

/// [`HAIR_MM`], the shortest length there is.
const HAIR: Units = 1;

/// Longer than any plate, and far from where a sum could overflow.
const LONGEST_MM: f64 = 1e9;

/// A piece to lay on a plate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    /// Its box along X and Y, in mm.
    pub size_mm: [f64; 2],
    /// Whether it prints with supports, which need room beside it.
    pub supports: bool,
    /// How much of the box's corners holds nothing of it, in mm: front left,
    /// front right, back left and back right. Each is the length, along X and
    /// along Y alike, of what a line across the corner at 45 degrees may cut
    /// off. 0 for a piece of which only the box is known.
    pub cut_mm: [f64; 4],
}

impl Piece {
    /// A piece of which the box is known.
    pub fn boxed(size_mm: [f64; 2], supports: bool) -> Self {
        Self {
            size_mm,
            supports,
            cut_mm: [0.0; 4],
        }
    }

    /// A part as it lies, turned about Z.
    pub fn of(turned: &Turned, supports: bool) -> Self {
        Self {
            size_mm: turned.size_mm,
            supports,
            cut_mm: turned.cut_mm,
        }
    }
}

/// A piece where it lies on a plate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lying {
    /// As it lies: turned when it is.
    pub piece: Piece,
    /// The middle of its box, from the plate's front-left corner.
    pub center_mm: [f64; 2],
}

/// Where [`Usable::pack`] put a piece.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    /// The piece's place in the list it came in.
    pub piece: usize,
    pub center_mm: [f64; 2],
    /// Whether it is turned a quarter turn about Z.
    pub turned: bool,
}

/// Pieces laid out on plates.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Packed {
    /// The pieces on each plate, in the order they came.
    pub plates: Vec<Vec<Spot>>,
    /// The pieces that fit no plate, not even alone.
    pub left: Vec<usize>,
}

/// What keeps a piece from lying where it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InTheWay {
    /// It reaches past the usable area, or into an exclusion zone.
    Plate,
    /// It runs into this piece of the plate, by its place in the list.
    Piece(usize),
    /// It lies nearer to this piece than a slicer puts them.
    TooNear(usize),
}

/// A box along X and Y: its front-left corner and its lengths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rect {
    at: [Units; 2],
    size: [Units; 2],
}

impl Rect {
    fn end(&self, axis: usize) -> Units {
        self.at[axis] + self.size[axis]
    }

    /// Where the corner of a box of `size` may not be, if it is to stay
    /// `gap` away from this one: from and to along each axis, both open.
    fn blocks(&self, size: [Units; 2], gap: Units) -> [[Units; 2]; 2] {
        [0, 1].map(|i| [self.at[i] - size[i] - gap, self.end(i) + gap])
    }
}

/// A piece in hundredths of a millimetre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sized {
    size: [Units; 2],
    /// What its corners leave free, as [`Piece::cut_mm`].
    cut: [Units; 4],
    /// What it keeps free around it.
    reach: Units,
    /// What it keeps free to the plate's edge.
    edge: Units,
    /// What it keeps free to the zones.
    zone: Units,
}

impl Sized {
    /// Turned a quarter turn, or seen with X and Y changed over: for a box
    /// that is the same. Its corners count as full.
    fn turned(self) -> Self {
        Self {
            size: [self.size[1], self.size[0]],
            cut: [0; 4],
            ..self
        }
    }
}

/// A piece on a plate that is being filled.
#[derive(Debug, Clone, Copy)]
struct Put {
    piece: usize,
    turned: bool,
    rect: Rect,
    cut: [Units; 4],
    reach: Units,
    edge: Units,
    zone: Units,
}

/// The area pieces lie on.
#[derive(Debug, Clone)]
struct Area {
    low: [Units; 2],
    high: [Units; 2],
    /// Twice the middle of the bed, so that it is a whole number.
    twice_middle: [Units; 2],
    zones: Vec<Rect>,
}

/// A length a piece takes: rounded up, but not for the kernel's noise.
fn up(mm: f64) -> Units {
    ((mm.clamp(-LONGEST_MM, LONGEST_MM) - SLACK_MM) * UNITS_PER_MM).ceil() as Units
}

/// A length there is room for: rounded down.
fn down(mm: f64) -> Units {
    ((mm.clamp(-LONGEST_MM, LONGEST_MM) + SLACK_MM) * UNITS_PER_MM).floor() as Units
}

fn mm(units: Units) -> f64 {
    units as f64 / UNITS_PER_MM
}

/// What two pieces with these reaches keep between them.
fn gap(a: Units, b: Units) -> Units {
    a + b
}

fn reach(supports: bool) -> Units {
    up(if supports {
        SUPPORT_REACH_MM
    } else {
        APART_MM / 2.0
    })
}

impl Area {
    fn of(usable: &Usable) -> Self {
        let margin = up(usable.edge_margin_mm);
        Self {
            low: [margin; 2],
            high: [down(usable.x_mm) - margin, down(usable.y_mm) - margin],
            twice_middle: usable.middle_mm().map(|v| down(2.0 * v)),
            zones: usable
                .exclusion_zones
                .iter()
                .map(|zone| {
                    let at = [down(zone.x_min_mm), down(zone.y_min_mm)];
                    Rect {
                        at,
                        size: [up(zone.x_max_mm) - at[0], up(zone.y_max_mm) - at[1]],
                    }
                })
                .collect(),
        }
    }

    /// The area with X and Y changed over.
    fn turned(&self) -> Self {
        let swap = |[x, y]: [Units; 2]| [y, x];
        Self {
            low: swap(self.low),
            high: swap(self.high),
            twice_middle: swap(self.twice_middle),
            zones: self
                .zones
                .iter()
                .map(|zone| Rect {
                    at: swap(zone.at),
                    size: swap(zone.size),
                })
                .collect(),
        }
    }

    /// From and to where the corner of `piece` may be, or `None` when the
    /// piece is too long for the area.
    fn corners(&self, piece: &Sized) -> Option<[[Units; 2]; 2]> {
        let along = [0, 1].map(|i| {
            [
                self.low[i] + piece.edge,
                self.high[i] - piece.edge - piece.size[i],
            ]
        });
        along.iter().all(|[from, to]| from <= to).then_some(along)
    }

    /// Where the corner of `piece` may not be for the zones, if all of its
    /// box is full.
    fn by_zones(&self, piece: &Sized) -> Vec<[[Units; 2]; 2]> {
        let zones = self.zones.iter();
        zones.map(|z| z.blocks(piece.size, piece.zone)).collect()
    }

    /// Where the corner of `piece` may not be, beside `others`.
    fn by_pieces(piece: &Sized, others: &[Put]) -> Vec<[[Units; 2]; 2]> {
        let apart = |other: &Put| gap(piece.reach, other.reach);
        let others = others.iter();
        others
            .map(|o| o.rect.blocks(piece.size, apart(o)))
            .collect()
    }

    /// Whether a box at `rect`, whose corners leave `cut` free, is nearer than
    /// `apart` to a zone.
    fn in_a_zone(&self, rect: &Rect, cut: &[Units; 4], apart: Units) -> bool {
        self.zones
            .iter()
            .any(|zone| meet(zone, rect, apart) && !passes(zone, rect, cut, apart))
    }

    /// The corner that puts `piece` as far to the front as it goes, and there
    /// as far to the left. `None` when there is no room.
    ///
    /// A piece that cannot go further left touches the area's edge or
    /// something on it, so those few places along X are all to try. At each,
    /// the piece goes back past whatever is in its way.
    fn front(&self, piece: &Sized, others: &[Put]) -> Option<[Units; 2]> {
        let [[left, right], [front, back]] = self.corners(piece)?;
        let mut blocked = self.by_zones(piece);
        blocked.extend(Self::by_pieces(piece, others));
        blocked.sort_unstable_by_key(|[_, [from, _]]| *from);
        let mut xs: Vec<Units> = std::iter::once(left)
            .chain(blocked.iter().map(|[[_, to], _]| *to))
            .filter(|x| (left..=right).contains(x))
            .collect();
        xs.sort_unstable();
        xs.dedup();
        xs.into_iter()
            .filter_map(|x| {
                let mut y = front;
                for [[x_from, x_to], [y_from, y_to]] in &blocked {
                    if *x_from < x && x < *x_to && *y_from < y && y < *y_to {
                        y = *y_to;
                    }
                }
                (y <= back).then_some([x, y])
            })
            .min_by_key(|[x, y]| (*y, *x))
    }

    /// `piece` on this area beside `others`, as it is and turned, each as far
    /// to the front as it goes.
    fn ways(&self, index: usize, piece: &Sized, others: &[Put]) -> Vec<Put> {
        [(false, *piece), (true, piece.turned())]
            .into_iter()
            .filter_map(|(turned, piece)| {
                let at = self.front(&piece, others)?;
                Some(Put {
                    piece: index,
                    turned,
                    rect: Rect {
                        at,
                        size: piece.size,
                    },
                    cut: piece.cut,
                    reach: piece.reach,
                    edge: piece.edge,
                    zone: piece.zone,
                })
            })
            .collect()
    }

    /// `piece` on this area beside `others`: the way that ends nearest to the
    /// front, among those that leave all of them clear in the middle.
    fn add(&self, index: usize, piece: &Sized, others: &[Put]) -> Option<Put> {
        let mut ways = self.ways(index, piece, others);
        ways.retain(|put| {
            let all: Vec<Put> = others.iter().chain([put]).copied().collect();
            self.in_the_middle(&all).is_some()
        });
        nearest_to_the_front(ways)
    }

    /// `piece` alone on this area: clear in the middle if it can be.
    fn alone(&self, index: usize, piece: &Sized) -> Option<Put> {
        self.add(index, piece, &[])
            .or_else(|| nearest_to_the_front(self.ways(index, piece, &[])))
    }

    /// The free corner nearest `wish` for `piece` beside `others`. Of two
    /// equally near, the one further left, then further to the front.
    ///
    /// The free corners are a closed set, since what blocks one is open. The
    /// one nearest `wish` is `wish` itself, or lies on an edge of what blocks
    /// it or of the area, at the wish's own coordinate along that edge or at
    /// another edge's. Those few points are all to try.
    ///
    /// A piece with free corners may lie in more places than that. Of those
    /// only the points above and the middle of the bed are tried.
    fn nearest(&self, piece: &Sized, others: &[Put], wish: [Units; 2]) -> Option<[Units; 2]> {
        let corners = self.corners(piece)?;
        let zones = self.by_zones(piece);
        let pieces = Self::by_pieces(piece, others);
        let cut = piece.cut != [0; 4];
        let centred = self.centred(piece.size);
        let [xs, ys] = [0, 1].map(|i| {
            let [from, to] = corners[i];
            let mut at: Vec<Units> = zones
                .iter()
                .chain(&pieces)
                .flat_map(|b| b[i])
                .chain([wish[i].clamp(from, to), from, to])
                .chain(cut.then_some(centred[i]))
                .filter(|v| (from..=to).contains(v))
                .collect();
            at.sort_unstable();
            at.dedup();
            at
        });
        let far = |[x, y]: [Units; 2]| {
            let (dx, dy) = (i128::from(x - wish[0]), i128::from(y - wish[1]));
            dx * dx + dy * dy
        };
        let mut best: Option<[Units; 2]> = None;
        for x in xs {
            for y in &ys {
                let at = [x, *y];
                if best.is_some_and(|best| far(best) <= far(at)) {
                    continue;
                }
                let taken = pieces
                    .iter()
                    .any(|[[x0, x1], [y0, y1]]| *x0 < x && x < *x1 && *y0 < *y && *y < *y1);
                let rect = Rect {
                    at,
                    size: piece.size,
                };
                if !taken && !self.in_a_zone(&rect, &piece.cut, piece.zone) {
                    best = Some(at);
                }
            }
        }
        best
    }

    /// The pieces of a plate moved together to the middle of the bed, where
    /// each keeps its distance to the edge and the zones. Where they do not as
    /// they lie, the whole layout is mirrored, which keeps every distance
    /// between them: a box is the same from both sides. `None` when no way
    /// is clear.
    fn in_the_middle(&self, puts: &[Put]) -> Option<Vec<Put>> {
        let [across, along] = [0, 1].map(|i| {
            let low = puts.iter().map(|p| p.rect.at[i]).min().unwrap_or_default();
            let high = puts.iter().map(|p| p.rect.end(i)).max().unwrap_or_default();
            [low, high]
        });
        let ends = [across, along];
        let shift = [0, 1].map(|i| (self.twice_middle[i] - ends[i][0] - ends[i][1]) / 2);
        [[false, false], [true, false], [false, true], [true, true]]
            .into_iter()
            .map(|mirrored| {
                let mut puts = puts.to_vec();
                for put in &mut puts {
                    let [x, y] = [0, 1].map(|i| {
                        let [low, high] = ends[i];
                        let at = if mirrored[i] {
                            low + high - put.rect.end(i)
                        } else {
                            put.rect.at[i]
                        };
                        at + shift[i]
                    });
                    put.rect.at = [x, y];
                }
                puts
            })
            .find(|puts| puts.iter().all(|put| self.is_clear(put)))
    }

    /// Whether `put` keeps its distance to the edge and to every zone.
    fn is_clear(&self, put: &Put) -> bool {
        let rect = &put.rect;
        let inside = [0, 1].iter().all(|&i| {
            rect.at[i] >= self.low[i] + put.edge && rect.end(i) <= self.high[i] - put.edge
        });
        inside && !self.in_a_zone(rect, &put.cut, put.zone)
    }

    /// The corner of a box of `size` in the middle of the bed.
    fn centred(&self, size: [Units; 2]) -> [Units; 2] {
        [0, 1].map(|i| (self.twice_middle[i] - size[i]) / 2)
    }

    /// The room a box at `rect` leaves to the nearest side of the area.
    fn room(&self, rect: &Rect) -> Units {
        let sides = [0, 1].map(|i| (rect.at[i] - self.low[i]).min(self.high[i] - rect.end(i)));
        sides[0].min(sides[1])
    }

    /// `put`, which lies alone and is not clear in the middle, as near to it
    /// as it goes.
    fn near_the_middle(&self, put: &Put) -> Put {
        let piece = Sized {
            size: put.rect.size,
            cut: put.cut,
            reach: put.reach,
            edge: put.edge,
            zone: put.zone,
        };
        let wish = self.centred(piece.size);
        let mut put = *put;
        put.rect.at = self.nearest(&piece, &[], wish).unwrap_or(put.rect.at);
        put
    }
}

/// Of the ways a piece can lie, the one that ends nearest to the front.
fn nearest_to_the_front(ways: Vec<Put>) -> Option<Put> {
    ways.into_iter()
        .min_by_key(|put| (put.rect.end(1), put.rect.end(0), put.turned))
}

/// How well the pieces were laid out: fewer plates first, then the less room
/// they take on them.
type Score = (usize, i128);

/// One way to lay the pieces out.
struct Try {
    plates: Vec<Vec<Put>>,
    score: Score,
}

/// Lays `pieces` down in `order`, each on the first plate with room.
fn lay(area: &Area, pieces: &[Sized], order: &[usize]) -> Try {
    let mut plates: Vec<Vec<Put>> = Vec::new();
    for &index in order {
        let piece = &pieces[index];
        let found = plates
            .iter()
            .enumerate()
            .find_map(|(at, plate)| Some((at, area.add(index, piece, plate)?)));
        match found {
            Some((at, put)) => plates[at].push(put),
            // Whoever calls has seen that it fits an empty plate.
            None => plates.extend(area.alone(index, piece).map(|put| vec![put])),
        }
    }
    let taken = |plate: &Vec<Put>| {
        let end = |i: usize| plate.iter().map(|p| p.rect.end(i)).max().unwrap_or(0);
        i128::from(end(0) - area.low[0]) * i128::from(end(1) - area.low[1])
    };
    let score = (plates.len(), plates.iter().map(taken).sum());
    Try { plates, score }
}

/// The fewest plates the pieces could need: each takes its box and half the
/// distance to the next around it.
fn at_least(area: &Area, pieces: &[Sized], order: &[usize]) -> usize {
    let most = order.iter().map(|i| pieces[*i].reach).max().unwrap_or(0);
    let plate = [0, 1]
        .map(|i| i128::from(area.high[i] - area.low[i] + 2 * most))
        .iter()
        .product::<i128>()
        .max(1);
    let taken: i128 = order
        .iter()
        .map(|i| {
            let piece = &pieces[*i];
            i128::from(piece.size[0] + 2 * piece.reach)
                * i128::from(piece.size[1] + 2 * piece.reach)
        })
        .sum();
    usize::try_from((taken + plate - 1) / plate).unwrap_or(usize::MAX)
}

impl Usable {
    /// Lays `pieces` out on as few plates of this kind as it finds
    /// ([module](self)). A piece may be turned a quarter turn about Z. The
    /// pieces of a plate lie together in its middle, where a slicer leaves
    /// them, but for one that is alone on its plate and too large for that.
    pub fn pack(&self, pieces: &[Piece]) -> Packed {
        let area = Area::of(self);
        let mut left = Vec::new();
        let mut order = Vec::new();
        let sized: Vec<Sized> = pieces
            .iter()
            .enumerate()
            .map(|(index, piece)| match self.sized(&area, piece) {
                Some(piece) => {
                    order.push(index);
                    piece
                }
                None => {
                    left.push(index);
                    Sized {
                        size: [0; 2],
                        cut: [0; 4],
                        reach: 0,
                        edge: 0,
                        zone: 0,
                    }
                }
            })
            .collect();
        if order.is_empty() {
            return Packed {
                plates: Vec::new(),
                left,
            };
        }

        let across = area.turned();
        let turned: Vec<Sized> = sized.iter().map(|p| p.turned()).collect();
        let long = |i: &usize| sized[*i].size[0].max(sized[*i].size[1]);
        let short = |i: &usize| sized[*i].size[0].min(sized[*i].size[1]);
        // The sort is stable, so equal pieces keep the order they came in.
        let by = |key: &dyn Fn(&usize) -> (Units, Units)| {
            let mut order = order.clone();
            order.sort_by_key(|i| std::cmp::Reverse(key(i)));
            order
        };
        let orders = [
            by(&|i| (long(i), short(i))),
            by(&|i| (short(i), long(i))),
            by(&|i| (long(i) * short(i), long(i))),
            by(&|i| (long(i) + short(i), long(i))),
        ];

        let mut best: Option<(Try, bool)> = None;
        let mut take = |found: Try, across: bool| {
            let better = best
                .as_ref()
                .is_none_or(|(best, _)| found.score < best.score);
            if better {
                best = Some((found, across));
            }
        };
        for order in &orders {
            take(lay(&area, &sized, order), false);
            take(lay(&across, &turned, order), true);
        }
        let fewest = at_least(&area, &sized, &order);
        for (area, pieces, is_across) in [(&area, &sized, false), (&across, &turned, true)] {
            let mut order = orders[0].clone();
            for _ in 0..RETRIES {
                let found = lay(area, pieces, &order);
                if found.plates.len() <= fewest {
                    take(found, is_across);
                    break;
                }
                // Whatever needed the last plate goes down first next time.
                let last: Vec<usize> = found
                    .plates
                    .last()
                    .into_iter()
                    .flatten()
                    .map(|p| p.piece)
                    .collect();
                order.retain(|i| !last.contains(i));
                order.splice(0..0, last);
                take(found, is_across);
            }
        }

        let plates = best.map_or_else(Vec::new, |(best, is_across)| {
            best.plates
                .into_iter()
                .map(|mut puts| {
                    if is_across {
                        for put in &mut puts {
                            put.rect.at.reverse();
                            put.rect.size.reverse();
                        }
                    }
                    if let Some(there) = area.in_the_middle(&puts) {
                        puts = there;
                    } else if let [alone] = puts.as_mut_slice() {
                        *alone = area.near_the_middle(alone);
                    }
                    puts.sort_by_key(|put| put.piece);
                    puts.iter()
                        .map(|put| Spot {
                            piece: put.piece,
                            center_mm: middle(put.rect),
                            turned: put.turned,
                        })
                        .collect()
                })
                .collect()
        });
        Packed { plates, left }
    }

    /// The free place nearest `wish_mm` for `piece`, as it lies, on a plate
    /// that holds `others`: the middle of its box. `None` when the plate has
    /// no room for it.
    pub fn nearest_free(
        &self,
        piece: &Piece,
        others: &[Lying],
        wish_mm: [f64; 2],
    ) -> Option<[f64; 2]> {
        let area = Area::of(self);
        let others = puts(others);
        let wish = |piece: &Sized| {
            [0, 1].map(|i| {
                let low = wish_mm[i] - mm(piece.size[i]) / 2.0;
                (low.clamp(-LONGEST_MM, LONGEST_MM) * UNITS_PER_MM).round() as Units
            })
        };
        let mut piece = as_sized(piece)?;
        for (edge, zone) in margins(&piece) {
            (piece.edge, piece.zone) = (edge, zone);
            if let Some(at) = area.nearest(&piece, &others, wish(&piece)) {
                return Some(middle(Rect {
                    at,
                    size: piece.size,
                }));
            }
        }
        None
    }

    /// What is wrong with the way `piece` lies on a plate that holds
    /// `others`, the worst first. Empty when it lies there as a slicer would
    /// put it.
    pub fn in_the_way(&self, piece: &Lying, others: &[Lying]) -> Vec<InTheWay> {
        let area = Area::of(self);
        let mut found = Vec::new();
        let own = puts(std::slice::from_ref(piece));
        let Some(own) = own.first() else {
            return vec![InTheWay::Plate];
        };
        let outside = [0, 1]
            .iter()
            .any(|&i| own.rect.at[i] < area.low[i] || own.rect.end(i) > area.high[i]);
        if outside || area.in_a_zone(&own.rect, &own.cut, HAIR) {
            found.push(InTheWay::Plate);
        }
        let others: Vec<(usize, Put)> = others
            .iter()
            .enumerate()
            .filter_map(|(i, other)| Some((i, *puts(std::slice::from_ref(other)).first()?)))
            .collect();
        for (i, other) in &others {
            if meet(&other.rect, &own.rect, 0) {
                found.push(InTheWay::Piece(*i));
            }
        }
        for (i, other) in &others {
            let apart = gap(own.reach, other.reach) - down(PLAY_MM);
            if meet(&other.rect, &own.rect, apart) && !meet(&other.rect, &own.rect, 0) {
                found.push(InTheWay::TooNear(*i));
            }
        }
        found
    }

    /// How far a slicer moves everything on a plate as one when it opens the
    /// plate's file, in mm: to the right along X and to the back along Y.
    /// `None` when it leaves it where it is, to within a tenth of a
    /// millimetre.
    ///
    /// A slicer keeps the places of its own project files alone. What it
    /// reads from any other 3MF it moves so that the middle of the box round
    /// all of it is the middle of its bed (`Plater.cpp`,
    /// `center_instances_around_point`: Bambu Studio 2.8.2 and 2.9.2.65,
    /// OrcaSlicer 2.5.4, PrusaSlicer 2.9.4). On the command line, as the app
    /// slices, none of them does.
    pub fn slicer_move(&self, lying: &[Lying]) -> Option<[f64; 2]> {
        let known = |l: &Lying| {
            l.center_mm
                .iter()
                .chain(&l.piece.size_mm)
                .all(|v| v.is_finite())
        };
        if lying.is_empty() || !lying.iter().all(known) {
            return None;
        }
        let middle = self.middle_mm();
        let by = [0, 1].map(|i| {
            let half = |l: &Lying| l.piece.size_mm[i] / 2.0;
            let low = lying.iter().map(|l| l.center_mm[i] - half(l));
            let high = lying.iter().map(|l| l.center_mm[i] + half(l));
            let ends = low.fold(f64::MAX, f64::min) + high.fold(f64::MIN, f64::max);
            ((middle[i] - ends / 2.0) * UNITS_PER_MM).round() / UNITS_PER_MM
        });
        by.iter().any(|v| v.abs() >= MOVED_MM).then_some(by)
    }

    /// The pieces of a plate, by their place in the list, that reach past the
    /// usable area or into an exclusion zone once a slicer moved them all
    /// ([`Usable::slicer_move`]). It refuses to slice them there.
    pub fn in_the_slicers_way(&self, lying: &[Lying]) -> Vec<usize> {
        let [dx, dy] = self.slicer_move(lying).unwrap_or_default();
        let there = lying.iter().map(|l| Lying {
            center_mm: [l.center_mm[0] + dx, l.center_mm[1] + dy],
            ..*l
        });
        there
            .enumerate()
            .filter(|(_, l)| self.in_the_way(l, &[]).contains(&InTheWay::Plate))
            .map(|(at, _)| at)
            .collect()
    }

    /// The room that `piece` leaves to the nearest side of the usable area in
    /// the middle of the bed, in hundredths of a millimetre. `None` where it
    /// reaches past the area there, or is nearer than `apart_mm` to a zone.
    pub(crate) fn room_in_the_middle(&self, piece: &Piece, apart_mm: f64) -> Option<i64> {
        let area = Area::of(self);
        let piece = as_sized(piece)?;
        let rect = Rect {
            at: area.centred(piece.size),
            size: piece.size,
        };
        let room = area.room(&rect);
        (room >= 0 && !area.in_a_zone(&rect, &piece.cut, up(apart_mm))).then_some(room)
    }

    /// Whether `piece` is clear of the edge and of every zone in the middle of
    /// the bed, where a slicer puts what lies alone.
    pub fn clears_the_middle(&self, piece: &Piece) -> bool {
        self.room_in_the_middle(piece, HAIR_MM).is_some()
    }

    /// `piece` with the distance to the plate's edge and zones it can keep,
    /// in the middle of the plate if it is clear there at all. `None` when it
    /// fits the plate neither way round.
    fn sized(&self, area: &Area, piece: &Piece) -> Option<Sized> {
        let piece = as_sized(piece)?;
        let tries = margins(&piece).map(|(edge, zone)| Sized {
            edge,
            zone,
            ..piece
        });
        let middle = tries.iter().find(|p| area.add(0, p, &[]).is_some());
        let anywhere = || tries.iter().find(|p| area.alone(0, p).is_some());
        middle.or_else(anywhere).copied()
    }
}

/// Whether two boxes are nearer than `apart` to each other along both axes.
fn meet(a: &Rect, b: &Rect, apart: Units) -> bool {
    [0, 1]
        .iter()
        .all(|&i| a.at[i] < b.end(i) + apart && b.at[i] < a.end(i) + apart)
}

/// Whether `zone`, which reaches into the box `rect`, stays `apart` from what
/// the box holds: it lies within a corner that `cut` leaves free.
///
/// The line across that corner runs at 45 degrees. So the zone's own corner
/// that reaches furthest past it says it all, by how far it lies from the
/// box's corner along X and Y together.
fn passes(zone: &Rect, rect: &Rect, cut: &[Units; 4], apart: Units) -> bool {
    let from_left = zone.end(0) + apart - rect.at[0];
    let from_right = rect.end(0) + apart - zone.at[0];
    let from_front = zone.end(1) + apart - rect.at[1];
    let from_back = rect.end(1) + apart - zone.at[1];
    [
        from_left + from_front,
        from_right + from_front,
        from_left + from_back,
        from_right + from_back,
    ]
    .iter()
    .zip(cut)
    .any(|(reach, cut)| reach <= cut)
}

/// What a piece keeps to the plate's edge and to a zone, the best first: room
/// for its supports, then none for them at a zone, then none at all, then as
/// near as a slicer takes it.
fn margins(piece: &Sized) -> [(Units, Units); 4] {
    let zone = up(ZONE_APART_MM);
    [
        (piece.edge, piece.zone),
        (piece.edge, zone),
        (0, zone),
        (0, HAIR),
    ]
}

fn as_sized(piece: &Piece) -> Option<Sized> {
    let ok = piece.size_mm.iter().all(|s| s.is_finite() && *s >= 0.0);
    let reach = reach(piece.supports);
    ok.then(|| Sized {
        size: piece.size_mm.map(up),
        // The box is rounded up, and its place to the nearest unit: both
        // may take a hair of the corner.
        cut: piece.cut_mm.map(|cut| {
            let cut = if cut.is_finite() { cut } else { 0.0 };
            (down(cut) - 2 * HAIR).max(0)
        }),
        reach,
        edge: if piece.supports { reach } else { 0 },
        zone: if piece.supports {
            reach
        } else {
            up(ZONE_APART_MM)
        },
    })
}

fn puts(lying: &[Lying]) -> Vec<Put> {
    lying
        .iter()
        .enumerate()
        .filter_map(|(index, lying)| {
            let piece = as_sized(&lying.piece)?;
            if !lying.center_mm.iter().all(|c| c.is_finite()) {
                return None;
            }
            let at = [0, 1].map(|i| {
                let low = lying.center_mm[i] - mm(piece.size[i]) / 2.0;
                (low.clamp(-LONGEST_MM, LONGEST_MM) * UNITS_PER_MM).round() as Units
            });
            Some(Put {
                piece: index,
                turned: false,
                rect: Rect {
                    at,
                    size: piece.size,
                },
                cut: piece.cut,
                reach: piece.reach,
                edge: piece.edge,
                zone: piece.zone,
            })
        })
        .collect()
}

/// The middle of a box, in mm. A thousandth holds it exactly.
fn middle(rect: Rect) -> [f64; 2] {
    [0, 1].map(|i| ((2 * rect.at[i] + rect.size[i]) * 5) as f64 / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{ExclusionZone, PrinterProfile};

    fn p1s() -> Usable {
        let text = include_str!("../data/printers/bambu-lab-p1s.toml");
        PrinterProfile::parse("bambu-lab-p1s.toml", text)
            .unwrap()
            .usable
    }

    fn plain(x: f64, y: f64) -> Piece {
        Piece::boxed([x, y], false)
    }

    fn supported(x: f64, y: f64) -> Piece {
        Piece {
            supports: true,
            ..plain(x, y)
        }
    }

    /// The pieces of a plate as they lie.
    fn lying(pieces: &[Piece], plate: &[Spot]) -> Vec<Lying> {
        plate
            .iter()
            .map(|spot| {
                let mut piece = pieces[spot.piece];
                if spot.turned {
                    piece.size_mm.reverse();
                }
                Lying {
                    piece,
                    center_mm: spot.center_mm,
                }
            })
            .collect()
    }

    /// How far off the bed's middle the box round the pieces lies.
    fn off_the_middle(usable: &Usable, plate: &[Lying]) -> [f64; 2] {
        [0, 1].map(|i| {
            let ends = |sign: f64| {
                let end = move |l: &Lying| l.center_mm[i] + sign * l.piece.size_mm[i] / 2.0;
                plate.iter().map(end)
            };
            let (low, high) = (ends(-1.0), ends(1.0));
            (low.fold(f64::MAX, f64::min) + high.fold(f64::MIN, f64::max)) / 2.0
                - usable.middle_mm()[i]
        })
    }

    /// Checks every rule of a layout from its numbers alone, apart from the
    /// packer's own arithmetic.
    fn assert_sound(usable: &Usable, pieces: &[Piece], packed: &Packed) {
        let mut seen: Vec<usize> = packed.left.clone();
        for plate in &packed.plates {
            assert!(!plate.is_empty(), "an empty plate");
            // A slicer leaves it where it is. A piece that is too large to be
            // clear in the middle lies alone.
            let there = lying(pieces, plate);
            let off = off_the_middle(usable, &there);
            if there.len() > 1 || usable.slicer_move(&there).is_none() {
                assert!(off.iter().all(|v| v.abs() < 0.011), "{off:?}");
                assert_eq!(usable.slicer_move(&there), None);
                assert!(usable.in_the_slicers_way(&there).is_empty());
            }
            seen.extend(plate.iter().map(|s| s.piece));
            let boxes: Vec<([f64; 4], bool)> = lying(pieces, plate)
                .iter()
                .map(|l| {
                    let half = l.piece.size_mm.map(|s| s / 2.0);
                    let [x, y] = l.center_mm;
                    (
                        [x - half[0], y - half[1], x + half[0], y + half[1]],
                        l.piece.supports,
                    )
                })
                .collect();
            let margin = usable.edge_margin_mm - 1e-6;
            for (i, (a, supports)) in boxes.iter().enumerate() {
                assert!(a[0] >= margin && a[1] >= margin, "{a:?}");
                assert!(a[2] <= usable.x_mm - margin && a[3] <= usable.y_mm - margin);
                for zone in &usable.exclusion_zones {
                    let apart = (a[0] - zone.x_max_mm)
                        .max(zone.x_min_mm - a[2])
                        .max(a[1] - zone.y_max_mm)
                        .max(zone.y_min_mm - a[3]);
                    assert!(apart >= ZONE_APART_MM - 1e-6, "{a:?} by {}", zone.name);
                }
                for (b, other) in &boxes[..i] {
                    let keep = |s: bool| if s { SUPPORT_REACH_MM } else { APART_MM / 2.0 };
                    let apart = (a[0] - b[2])
                        .max(b[0] - a[2])
                        .max(a[1] - b[3])
                        .max(b[1] - a[3]);
                    assert!(apart >= keep(*supports) + keep(*other) - 1e-6, "{apart}");
                }
            }
        }
        seen.sort_unstable();
        assert_eq!(seen, (0..pieces.len()).collect::<Vec<_>>());
    }

    /// A bar of `x` by `y` mm, turned by `turn` degrees.
    fn slanted(x: f64, y: f64, turn: u16) -> Piece {
        let bar = crate::outline::Outline::of_box([0.0, 0.0], [x, y]);
        Piece::of(&bar.turned(turn), false)
    }

    #[test]
    fn a_zone_may_reach_into_a_corner_that_holds_nothing() {
        // ACW-281: the box of the slanted bar covers the cutter's corner, and
        // the bar does not.
        let usable = p1s();
        let bar = slanted(277.0, 80.2, 45);
        assert!(bar.size_mm.iter().all(|s| (s - 252.57).abs() < 0.01));
        let there = Lying {
            piece: bar,
            center_mm: [128.0, 128.0],
        };
        assert!(usable.in_the_way(&there, &[]).is_empty());
        assert!(usable.in_the_slicers_way(&[there]).is_empty());
        let full = Lying {
            piece: Piece::boxed(bar.size_mm, false),
            ..there
        };
        assert_eq!(usable.in_the_way(&full, &[]), [InTheWay::Plate]);
        // By hand it goes where there is room for it, wherever it is let go.
        for wish in [[128.0, 128.0], [0.0, 0.0], [256.0, 40.0]] {
            let center_mm = usable.nearest_free(&bar, &[], wish).unwrap();
            let there = Lying {
                piece: bar,
                center_mm,
            };
            assert!(usable.in_the_way(&there, &[]).is_empty(), "{center_mm:?}");
        }
        // A thin one reaches into that corner itself.
        let thin = Lying {
            piece: slanted(340.0, 10.0, 45),
            center_mm: [128.0, 128.0],
        };
        assert_eq!(usable.in_the_way(&thin, &[]), [InTheWay::Plate]);
        let other = slanted(340.0, 10.0, 135);
        assert!(
            usable
                .in_the_way(
                    &Lying {
                        piece: other,
                        ..thin
                    },
                    &[]
                )
                .is_empty()
        );
    }

    #[test]
    fn a_free_corner_is_free_to_the_hundredth() {
        // Against the bar's own numbers: a zone with its corner right on the
        // line across the box's corner touches, and a hair off it is clear.
        let mut usable = p1s();
        let bar = slanted(200.0, 40.0, 45);
        let low = 128.0 - bar.size_mm[0] / 2.0;
        let clear = |into: f64| {
            let mut usable = usable.clone();
            usable.exclusion_zones[0].x_max_mm = low + into;
            usable.exclusion_zones[0].y_max_mm = low + into;
            let there = Lying {
                piece: bar,
                center_mm: [128.0, 128.0],
            };
            usable.in_the_way(&there, &[]).is_empty()
        };
        let line = bar.cut_mm[0] / 2.0;
        assert!(line > 14.1 && line < 14.2, "{line}");
        assert!(clear(line - 0.05));
        assert!(!clear(line));
        assert!(!clear(line + 0.05));
        usable.exclusion_zones.clear();
        assert!(usable.nearest_free(&bar, &[], [0.0, 0.0]).is_some());
    }

    #[test]
    fn one_piece_lies_where_its_own_file_puts_it() {
        let usable = p1s();
        for (x, y) in [(40.0, 20.0), (256.0, 195.0), (150.0, 230.0), (12.345, 7.0)] {
            let packed = usable.pack(&[plain(x, y)]);
            let spot = packed.plates[0][0];
            let alone = usable.spot_on_plate(x, y).unwrap();
            for i in [0, 1] {
                assert!(
                    (spot.center_mm[i] - alone[i]).abs() < 0.011,
                    "{x} x {y}: {:?} and {alone:?}",
                    spot.center_mm
                );
            }
        }
    }

    #[test]
    fn pieces_keep_the_slicers_distance_and_lie_in_the_middle() {
        let usable = p1s();
        let pieces = [plain(60.0, 40.0); 4];
        let packed = usable.pack(&pieces);
        assert_sound(&usable, &pieces, &packed);
        assert_eq!(packed.plates.len(), 1);
        let plate = lying(&pieces, &packed.plates[0]);
        // Exactly 6 mm between neighbours, not more.
        let gaps = plate.iter().flat_map(|a| plate.iter().map(move |b| (a, b)));
        assert!(gaps.into_iter().any(|(a, b)| {
            let apart = (a.center_mm[0] - b.center_mm[0]).abs()
                - (a.piece.size_mm[0] + b.piece.size_mm[0]) / 2.0;
            (apart - APART_MM).abs() < 1e-6
        }));
    }

    #[test]
    fn a_piece_with_supports_keeps_its_reach_free() {
        let usable = p1s();
        let pieces = [
            supported(50.0, 50.0),
            supported(50.0, 50.0),
            plain(50.0, 50.0),
        ];
        let packed = usable.pack(&pieces);
        assert_sound(&usable, &pieces, &packed);
        assert_eq!(packed.plates.len(), 1);
        // From the edge too, but not when it would not fit the plate then.
        let wide = usable.pack(&[supported(250.0, 200.0)]);
        assert_eq!((wide.plates.len(), wide.left.len()), (1, 0));
        let corner = usable
            .nearest_free(&supported(20.0, 20.0), &[], [0.0, 256.0])
            .unwrap();
        assert_eq!(corner, [22.0, 234.0]);
    }

    #[test]
    fn a_piece_stays_off_the_zones_as_far_as_it_can() {
        let usable = p1s();
        // Behind the cutter's corner, which is 18 mm wide and 28 mm deep.
        let front = usable.nearest_free(&plain(180.0, 50.0), &[], [0.0, 0.0]);
        assert_eq!(front, Some([90.0, 54.0]));
        // One that is 237.5 mm wide and as deep as the plate leaves less.
        let packed = usable.pack(&[plain(237.5, 256.0)]);
        assert_eq!(packed.plates[0][0].center_mm, [136.76, 128.0]);
        // One that has to touch the corner is refused by the slicer.
        assert_eq!(usable.pack(&[plain(238.0, 256.0)]).left, [0]);
    }

    #[test]
    fn as_few_plates_as_the_pieces_need() {
        let usable = p1s();
        // Four squares of 125 mm fill a plate: 125 + 6 + 125 is its length.
        // The cutter's corner takes the place of one.
        let squares = vec![plain(125.0, 125.0); 7];
        let packed = usable.pack(&squares);
        assert_sound(&usable, &squares, &packed);
        assert_eq!(packed.plates.len(), 3);

        let mut open = usable.clone();
        open.exclusion_zones.clear();
        let squares = vec![plain(125.0, 125.0); 8];
        let packed = open.pack(&squares);
        assert_sound(&open, &squares, &packed);
        assert_eq!(packed.plates.len(), 2);

        // Long pieces lie beside each other, turned where that helps.
        let long = vec![plain(250.0, 28.0), plain(28.0, 250.0), plain(250.0, 28.0)];
        let packed = open.pack(&long);
        assert_sound(&open, &long, &packed);
        assert_eq!(packed.plates.len(), 1);
        assert!(packed.plates[0].iter().any(|s| s.turned));
    }

    #[test]
    fn a_piece_too_long_for_the_plate_is_left() {
        let usable = p1s();
        let pieces = [
            plain(257.0, 10.0),
            plain(30.0, 30.0),
            plain(256.0, 256.0),
            plain(f64::NAN, 3.0),
        ];
        let packed = usable.pack(&pieces);
        assert_sound(&usable, &pieces[..], &packed);
        // The whole plate is no place either: the cutter's corner is in it.
        assert_eq!(packed.left, [0, 2, 3]);
        assert_eq!(usable.pack(&[]), Packed::default());
        // The kernel's rounding is no reason.
        assert!(usable.pack(&[plain(256.0 + 1e-9, 100.0)]).left.is_empty());
    }

    /// Sizes that look drawn by chance and are the same in every run.
    fn sizes(count: usize, seed: u64) -> Vec<Piece> {
        let mut state = seed;
        let mut next = |from: f64, to: f64| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            from + (to - from) * ((state >> 33) as f64 / (1u64 << 31) as f64)
        };
        (0..count)
            .map(|_| Piece {
                cut_mm: [0.0; 4],
                size_mm: [next(5.0, 130.0), next(5.0, 90.0)],
                supports: next(0.0, 1.0) > 0.8,
            })
            .collect()
    }

    #[test]
    fn many_pieces_are_laid_out_soundly_and_the_same_every_time() {
        let mut usable = p1s();
        usable.edge_margin_mm = 2.5;
        // A second zone, in the middle of the back edge.
        usable.exclusion_zones.push(ExclusionZone {
            name: "clip".into(),
            x_min_mm: 110.0,
            y_min_mm: 246.0,
            x_max_mm: 146.0,
            y_max_mm: 256.0,
            cite: Vec::new(),
        });
        for seed in 1..=12 {
            let pieces = sizes(30, seed);
            let packed = usable.pack(&pieces);
            assert_sound(&usable, &pieces, &packed);
            assert_eq!(packed, usable.pack(&pieces));
            assert!(packed.left.is_empty());
            assert!(packed.plates.len() <= 4, "{}", packed.plates.len());
            // Nothing the packer laid down is in its own way.
            for plate in &packed.plates {
                let plate = lying(&pieces, plate);
                for (i, piece) in plate.iter().enumerate() {
                    let mut others = plate.clone();
                    others.remove(i);
                    assert_eq!(usable.in_the_way(piece, &others), []);
                }
            }
        }
    }

    #[test]
    fn a_slicer_moves_everything_to_the_middle_as_one() {
        let usable = p1s();
        let at = |size: [f64; 2], center_mm| Lying {
            piece: plain(size[0], size[1]),
            center_mm,
        };
        // Bambu Studio 2.9.2.65 opened a plate with a piece here at
        // X 209.85 and Y 79.70. The box round both has its middle at 130.85
        // and 79.7.
        let plate = [
            at([20.0, 20.0], [212.7, 31.4]),
            at([50.0, 40.0], [64.0, 118.0]),
        ];
        assert_eq!(usable.slicer_move(&plate), Some([-2.85, 48.3]));
        assert!(usable.in_the_slicers_way(&plate).is_empty());
        // One in the middle stays, also within what nobody sees.
        let near = [at([20.0, 40.0], [128.05, 128.0])];
        assert_eq!(usable.slicer_move(&near), None);
        assert_eq!(usable.slicer_move(&[]), None);
        assert_eq!(
            usable.slicer_move(&[at([20.0, 40.0], [f64::NAN, 9.0])]),
            None
        );
        // Both are clear here, but the slicer moves the first one 10 mm to
        // the left, into the cutter's corner.
        let plate = [
            at([20.0, 20.0], [30.0, 12.0]),
            at([40.0, 232.0], [236.0, 118.0]),
        ];
        assert_eq!(usable.in_the_way(&plate[0], &plate[1..]), []);
        assert_eq!(usable.slicer_move(&plate), Some([-10.0, 10.0]));
        assert_eq!(usable.in_the_slicers_way(&plate), [0]);
    }

    /// ACW-265: these layouts fill a plate from the corner opposite the
    /// cutter's, or need the whole length of it, so the middle is what decides.
    #[test]
    fn a_plate_is_clear_where_the_slicer_moves_it() {
        // Zones in every corner in turn, and one in the middle of an edge.
        let zones = [
            [0.0, 0.0, 18.0, 28.0],
            [238.0, 0.0, 256.0, 28.0],
            [0.0, 228.0, 18.0, 256.0],
            [238.0, 228.0, 256.0, 256.0],
            [110.0, 246.0, 146.0, 256.0],
        ];
        for [x_min_mm, y_min_mm, x_max_mm, y_max_mm] in zones {
            let mut usable = p1s();
            let zone = &mut usable.exclusion_zones[0];
            (zone.x_min_mm, zone.y_min_mm) = (x_min_mm, y_min_mm);
            (zone.x_max_mm, zone.y_max_mm) = (x_max_mm, y_max_mm);
            for seed in 1..=6 {
                let mut pieces = sizes(16, seed);
                for piece in &mut pieces {
                    piece.size_mm = piece.size_mm.map(|s| (s * 1.6).min(200.0));
                }
                let packed = usable.pack(&pieces);
                assert_sound(&usable, &pieces, &packed);
                assert!(packed.left.is_empty());
            }
        }
    }

    #[test]
    fn a_piece_too_large_for_the_middle_lies_alone_and_beside_it() {
        let usable = p1s();
        // Clear in the middle once it is turned, so it is.
        let turned = usable.pack(&[plain(230.0, 205.0)]);
        assert!(turned.plates[0][0].turned);
        assert_eq!(turned.plates[0][0].center_mm, [128.0, 128.0]);
        // In the middle this one reaches into the cutter's corner both ways.
        let pieces = [plain(40.0, 40.0), plain(230.0, 220.0)];
        let packed = usable.pack(&pieces);
        assert_sound(&usable, &pieces, &packed);
        let large = packed.plates.iter().find(|p| p[0].piece == 1).unwrap();
        assert_eq!(large.len(), 1);
        let there = lying(&pieces, large);
        assert_eq!(usable.in_the_way(&there[0], &[]), []);
        assert_eq!(usable.slicer_move(&there), Some([-6.0, 0.0]));
        assert_eq!(usable.in_the_slicers_way(&there), [0]);
        // A smaller one finds room on its left, and the two are clear.
        let pieces = [plain(20.0, 20.0), plain(230.0, 220.0)];
        let packed = usable.pack(&pieces);
        assert_sound(&usable, &pieces, &packed);
        assert_eq!(packed.plates.len(), 1);
    }

    #[test]
    fn the_middle_is_that_of_the_whole_bed() {
        // The Bambu Lab X2D: both extruders reach the plate from 20.5 mm on.
        let mut usable = p1s();
        usable.exclusion_zones.clear();
        usable.x_mm = 235.5;
        usable.corner_mm = [20.5, 0.0];
        usable.bed_middle_mm = Some([107.5, 128.0]);
        let pieces = sizes(12, 3);
        let packed = usable.pack(&pieces);
        assert_sound(&usable, &pieces, &packed);
        assert_eq!(usable.spot_on_plate(100.0, 50.0), Some([107.5, 128.0]));
        // One wider than what is left on both sides of it lies beside it.
        assert_eq!(usable.spot_on_plate(230.0, 50.0), Some([115.0, 128.0]));
        let wide = Lying {
            piece: plain(230.0, 50.0),
            center_mm: [115.0, 128.0],
        };
        assert_eq!(usable.slicer_move(&[wide]), Some([-7.5, 0.0]));
        assert_eq!(usable.in_the_slicers_way(&[wide]), [0]);
    }

    #[test]
    fn a_dropped_piece_comes_to_lie_at_the_nearest_free_place() {
        let usable = p1s();
        let there = [Lying {
            piece: plain(40.0, 40.0),
            center_mm: [128.0, 128.0],
        }];
        let small = plain(20.0, 20.0);
        let at = |wish| usable.nearest_free(&small, &there, wish).unwrap();
        // Free where it was dropped.
        assert_eq!(at([60.0, 60.0]), [60.0, 60.0]);
        // Dropped on the other: beside it, 20 + 6 + 10 mm from its middle.
        assert_eq!(at([140.0, 130.0]), [164.0, 130.0]);
        assert_eq!(at([128.0, 100.0]), [128.0, 92.0]);
        // Dropped beside the plate, or into the cutter's corner.
        assert_eq!(at([400.0, -20.0]), [246.0, 10.0]);
        assert_eq!(at([12.0, 30.0]), [12.0, 39.0]);
        // A full plate has no place.
        let full = [Lying {
            piece: plain(230.0, 230.0),
            center_mm: [140.0, 140.0],
        }];
        assert_eq!(usable.nearest_free(&small, &full, [10.0, 10.0]), None);
        assert_eq!(
            usable.nearest_free(&plain(300.0, 5.0), &[], [10.0, 10.0]),
            None
        );
    }

    #[test]
    fn what_is_in_a_pieces_way_is_named_the_worst_first() {
        let usable = p1s();
        let at = |x: f64, y: f64| Lying {
            piece: plain(20.0, 20.0),
            center_mm: [x, y],
        };
        let others = [at(100.0, 100.0), at(125.0, 100.0), at(200.0, 200.0)];
        let found = |x, y| usable.in_the_way(&at(x, y), &others);
        assert_eq!(found(60.0, 60.0), []);
        assert_eq!(found(10.0, 10.0), [InTheWay::Plate]);
        assert_eq!(found(250.0, 100.0), [InTheWay::Plate]);
        // OrcaSlicer refuses a part that touches the cutter's corner, 18 mm
        // wide, and takes one that lies a hair beside it.
        assert_eq!(found(28.0, 10.0), [InTheWay::Plate]);
        assert_eq!(found(28.01, 10.0), []);
        assert_eq!(
            found(100.0, 110.0),
            [InTheWay::Piece(0), InTheWay::TooNear(1)]
        );
        // A part that grew by a hair is not worth a word.
        assert_eq!(found(74.2, 100.0), []);
        assert_eq!(found(75.0, 100.0), [InTheWay::TooNear(0)]);
        assert_eq!(found(f64::NAN, 100.0), [InTheWay::Plate]);
    }
}

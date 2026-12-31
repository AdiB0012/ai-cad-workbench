//! The cut two pieces meet on, as flat geometry: the outlines of their
//! faces in one frame, and what a joint asks of them. Lengths are in mm.
//!
//! The first piece's face frame (Appendix B, 4.2) is the cut's frame. The
//! second piece faces the first one, so its frame is turned over; a [`Map`]
//! takes places and directions across.

use serde_json::Value;

/// A place, or a direction, in a face's frame.
pub type P = [f64; 2];

/// How close two planes, or two places, count as the same.
const SAME_MM: f64 = 1e-2;
/// How far a wall's outline may leave the straight, or a thickness its
/// middle, for a cut that counts as even.
const EVEN_MM: f64 = 0.05;

pub fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}

/// `p` moved `by` along `way`.
pub fn along(p: P, way: P, by: f64) -> P {
    [p[0] + way[0] * by, p[1] + way[1] * by]
}

pub fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub fn len(a: P) -> f64 {
    a[0].hypot(a[1])
}

/// `a` turned a quarter turn to the left.
pub fn left(a: P) -> P {
    [-a[1], a[0]]
}

/// A direction's angle from the frame's x axis, in degrees, from 0 up to
/// 360.
pub fn degrees(way: P) -> f64 {
    way[1].atan2(way[0]).to_degrees().rem_euclid(360.0)
}

/// The outline of a planar face, as the worker's `outline` query gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct Outline {
    pub origin: [f64; 3],
    pub x: [f64; 3],
    pub y: [f64; 3],
    pub normal: [f64; 3],
    pub section: Section,
    /// The body the face belongs to, and its box.
    pub body: String,
    pub bbox: [[f64; 3]; 2],
}

impl Outline {
    /// Read the worker's answer, or None when it lacks something.
    pub fn read(answer: &Value) -> Option<Self> {
        let outline = answer.get("outline")?;
        let vector = |value: &Value| -> Option<[f64; 3]> {
            let list = value.as_array()?;
            let [a, b, c] = list.as_slice() else {
                return None;
            };
            Some([a.as_f64()?, b.as_f64()?, c.as_f64()?])
        };
        let mut loops = Vec::new();
        for line in outline.get("loops_mm")?.as_array()? {
            let mut points = Vec::new();
            for point in line.as_array()? {
                let [u, v] = point.as_array()?.as_slice() else {
                    return None;
                };
                points.push([u.as_f64()?, v.as_f64()?]);
            }
            loops.push(points);
        }
        let bbox = outline.get("bbox_mm")?;
        Some(Self {
            origin: vector(outline.get("origin_mm")?)?,
            x: vector(outline.get("x")?)?,
            y: vector(outline.get("y")?)?,
            normal: vector(outline.get("normal")?)?,
            section: Section { loops },
            body: outline.get("body")?.as_str()?.to_string(),
            bbox: [vector(bbox.get("min")?)?, vector(bbox.get("max")?)?],
        })
    }
}

/// Closed borders: a place lies in the material when a line from it crosses
/// them an odd number of times.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Section {
    pub loops: Vec<Vec<P>>,
}

impl Section {
    /// Every straight piece of the borders.
    fn edges(&self) -> impl Iterator<Item = (P, P)> + '_ {
        self.loops.iter().flat_map(|line| {
            line.iter()
                .zip(line.iter().cycle().skip(1))
                .map(|(a, b)| (*a, *b))
        })
    }

    pub fn inside(&self, p: P) -> bool {
        let mut inside = false;
        for (a, b) in self.edges() {
            if (a[1] > p[1]) != (b[1] > p[1]) {
                let u = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
                if u > p[0] {
                    inside = !inside;
                }
            }
        }
        inside
    }

    /// How far `p` lies from the nearest border.
    pub fn border_distance(&self, p: P) -> f64 {
        self.edges()
            .map(|(a, b)| {
                let side = sub(b, a);
                let square = dot(side, side);
                let t = if square > 0.0 {
                    (dot(sub(p, a), side) / square).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                len(sub(p, along(a, side, t)))
            })
            .fold(f64::INFINITY, f64::min)
    }

    /// Where the line through `p` along the unit direction `way` crosses the
    /// borders, as lengths from `p`, in order.
    pub fn crossings(&self, p: P, way: P) -> Vec<f64> {
        let across = left(way);
        let mut hits = Vec::new();
        for (a, b) in self.edges() {
            let (da, db) = (dot(sub(a, p), across), dot(sub(b, p), across));
            if (da > 0.0) != (db > 0.0) {
                let t = da / (da - db);
                hits.push(dot(sub(along(a, sub(b, a), t), p), way));
            }
        }
        hits.sort_by(f64::total_cmp);
        hits
    }

    /// For each border 1 where it goes round material, and -1 where it goes
    /// round a hole in it.
    fn signs(&self) -> Vec<f64> {
        let within = |i: usize, p: P| {
            let round = self.loops.iter().enumerate().filter(|(j, other)| {
                *j != i
                    && Self {
                        loops: vec![(*other).clone()],
                    }
                    .inside(p)
            });
            round.count() % 2 == 1
        };
        self.loops
            .iter()
            .enumerate()
            .map(|(i, line)| {
                if line.first().is_some_and(|p| within(i, *p)) {
                    -1.0
                } else {
                    1.0
                }
            })
            .collect()
    }

    /// Each border: half its length, the area in it, and whether it goes
    /// round material (1) or round a hole in it (-1).
    fn rings(&self) -> Vec<(f64, f64, f64)> {
        self.loops
            .iter()
            .zip(self.signs())
            .map(|(line, sign)| {
                let sides = line.iter().zip(line.iter().cycle().skip(1));
                let (border, twice) = sides.fold((0.0, 0.0), |(border, twice), (a, b)| {
                    (border + len(sub(*b, *a)), twice + a[0] * b[1] - b[0] * a[1])
                });
                (border / 2.0, (twice / 2.0).abs(), sign)
            })
            .collect()
    }

    /// The area of the material: each border's own area, less where it lies
    /// inside another.
    pub fn area(&self) -> f64 {
        let rings = self.rings();
        rings.iter().map(|(_, area, sign)| area * sign).sum()
    }

    /// How thick the walls are, where the material is walls of one
    /// thickness, and how long they are together.
    ///
    /// Half the borders is the walls' length and what their ends and corners
    /// add. For walls that meet square that is one thickness for each piece
    /// of the material, such as the two ends of an L, a U or a T, less one
    /// for each hole in it: a closed tube has no ends. So the thickness `t`
    /// solves `area = t x (half - t x (pieces - holes))`. Round and slanted
    /// corners come out close to it.
    ///
    /// A hole that goes less far along the material than the walls are thick
    /// parts no walls, such as a bore for a screw through a solid beam: it
    /// takes its area and no more. Material with less border than a square of
    /// its size, such as a round bar, counts as that square.
    fn walls(&self) -> (f64, f64) {
        let area = self.area();
        let mut rings = self.rings();
        loop {
            let half: f64 = rings.iter().map(|(half, ..)| half).sum();
            if half <= 0.0 || area <= 0.0 {
                return (0.0, 0.0);
            }
            let ends: f64 = rings.iter().map(|(.., sign)| sign).sum();
            let square = half * half - 4.0 * ends * area;
            let (thick, long) = if square > 0.0 {
                let thick = 2.0 * area / (half + square.sqrt());
                (thick, half - ends * thick)
            } else {
                ((area / ends).sqrt(), (area * ends).sqrt())
            };
            let all = rings.len();
            rings.retain(|(half, _, sign)| *sign > 0.0 || *half > thick);
            if rings.len() == all {
                return (thick, long);
            }
        }
    }

    /// The corners of the smallest convex outline round the borders, in
    /// order.
    pub fn hull(&self) -> Vec<P> {
        let mut points: Vec<P> = self.loops.iter().flatten().copied().collect();
        points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        points.dedup();
        let turn = |a: P, b: P, c: P| {
            let (ab, ac) = (sub(b, a), sub(c, a));
            ab[0] * ac[1] - ab[1] * ac[0]
        };
        let half = |points: &mut dyn Iterator<Item = P>| {
            let mut line: Vec<P> = Vec::new();
            for p in points {
                while let [.., a, b] = line.as_slice()
                    && turn(*a, *b, p) <= 0.0
                {
                    line.pop();
                }
                line.push(p);
            }
            line.pop();
            line
        };
        let mut hull = half(&mut points.iter().copied());
        hull.extend(half(&mut points.iter().rev().copied()));
        hull
    }

    /// The middle of the box round the borders.
    fn middle(&self) -> P {
        let mut low = [f64::INFINITY; 2];
        let mut high = [f64::NEG_INFINITY; 2];
        for p in self.loops.iter().flatten() {
            for i in 0..2 {
                low[i] = low[i].min(p[i]);
                high[i] = high[i].max(p[i]);
            }
        }
        [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0]
    }
}

/// A rigid move from one face's frame to another's, which may turn it over.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Map {
    /// Where the first frame's axes point in the second.
    x: P,
    y: P,
    move_by: P,
}

impl Map {
    /// Where the place `p` of the first frame lies in the second.
    pub fn place(&self, p: P) -> P {
        along(along(self.move_by, self.x, p[0]), self.y, p[1])
    }

    /// Where the direction `way` points.
    pub fn way(&self, way: P) -> P {
        along(along([0.0, 0.0], self.x, way[0]), self.y, way[1])
    }

    /// Where the direction at `deg` points, in degrees.
    pub fn turn(&self, deg: f64) -> f64 {
        let (sin, cos) = deg.to_radians().sin_cos();
        degrees(self.way([cos, sin]))
    }

    /// Where the place `p` of the second frame lies in the first.
    fn back(&self, p: P) -> P {
        let from = sub(p, self.move_by);
        [dot(from, self.x), dot(from, self.y)]
    }
}

/// Two faces that meet, in the first one's frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    pub a: Section,
    pub b: Section,
    /// From the cut's frame to the second face's own.
    pub to_b: Map,
    /// The faces lie on each other where the parts are drawn. Otherwise the
    /// second one was laid on the first, middle on middle.
    pub in_place: bool,
}

impl Cut {
    /// The cut between the faces of `a` and `b`. Faces that lie on one plane
    /// and face each other meet as they are drawn, as the pieces of a split
    /// part do; any other two are laid on each other, their middles
    /// together and their first axes the same way.
    pub fn new(a: &Outline, b: &Outline) -> Self {
        let inner = |p: [f64; 3], q: [f64; 3]| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
        let from = [
            a.origin[0] - b.origin[0],
            a.origin[1] - b.origin[1],
            a.origin[2] - b.origin[2],
        ];
        let facing = inner(a.normal, b.normal) < -1.0 + 1e-9;
        if facing && inner(from, a.normal).abs() < SAME_MM {
            let to_b = Map {
                x: [inner(a.x, b.x), inner(a.x, b.y)],
                y: [inner(a.y, b.x), inner(a.y, b.y)],
                move_by: [inner(from, b.x), inner(from, b.y)],
            };
            let cut = Self::through(a, b, to_b, true);
            if cut.overlaps() {
                return cut;
            }
        }
        let (ma, mb) = (a.section.middle(), b.section.middle());
        let to_b = Map {
            x: [1.0, 0.0],
            y: [0.0, -1.0],
            move_by: [mb[0] - ma[0], mb[1] + ma[1]],
        };
        Self::through(a, b, to_b, false)
    }

    fn through(a: &Outline, b: &Outline, to_b: Map, in_place: bool) -> Self {
        let loops = b
            .section
            .loops
            .iter()
            .map(|line| line.iter().map(|p| to_b.back(*p)).collect())
            .collect();
        Self {
            a: a.section.clone(),
            b: Section { loops },
            to_b,
            in_place,
        }
    }

    /// Whether the faces share a place: a border point of one, moved a
    /// little into its own material, lies in the other's.
    fn overlaps(&self) -> bool {
        let meets = |one: &Section, other: &Section| {
            one.edges().any(|(p, q)| {
                let side = sub(q, p);
                let long = len(side);
                long > 1e-6 && {
                    let middle = along(p, side, 0.5);
                    let square = left([side[0] / long, side[1] / long]);
                    [0.1, -0.1]
                        .map(|by| along(middle, square, by))
                        .iter()
                        .any(|at| one.inside(*at) && other.inside(*at))
                }
            })
        };
        meets(&self.a, &self.b) || meets(&self.b, &self.a)
    }

    /// Whether both pieces have material at `p`.
    pub fn solid(&self, p: P) -> bool {
        self.a.inside(p) && self.b.inside(p)
    }

    /// Whether neither piece has material at `p`.
    pub fn clear(&self, p: P) -> bool {
        !self.a.inside(p) && !self.b.inside(p)
    }

    /// How much material there is round `p` in both pieces; 0 outside.
    pub fn margin(&self, p: P) -> f64 {
        if self.solid(p) {
            self.a.border_distance(p).min(self.b.border_distance(p))
        } else {
            0.0
        }
    }

    /// Where the line through `p` along `way` runs in both pieces, as
    /// lengths from `p`: each stretch's start and end.
    pub fn stretches(&self, p: P, way: P) -> Vec<(f64, f64)> {
        let runs = |section: &Section| -> Vec<(f64, f64)> {
            section
                .crossings(p, way)
                .chunks_exact(2)
                .map(|pair| (pair[0], pair[1]))
                .collect()
        };
        let (one, other) = (runs(&self.a), runs(&self.b));
        let mut both = Vec::new();
        for (a0, a1) in &one {
            for (b0, b1) in &other {
                let (low, high) = (a0.max(*b0), a1.min(*b1));
                if high - low > 1e-6 {
                    both.push((low, high));
                }
            }
        }
        both.sort_by(|p, q| p.0.total_cmp(&q.0));
        both
    }

    /// The strip the cut is, when it is one: one stretch of material across
    /// at nearly every place along it.
    pub fn strip(&self) -> Option<Strip> {
        let (origin, way, length) = self.frame()?;
        let across = left(way);
        let mut stations = Vec::new();
        for i in 0..STATIONS {
            let x = length * (i as f64 + 0.5) / STATIONS as f64;
            if let [(low, high)] = self.stretches(along(origin, way, x), across)[..] {
                stations.push(Station { x, low, high });
            }
        }
        if stations.len() < STATIONS * 94 / 100 {
            return None;
        }
        // The ends are left out: a corner's rounding is no change of
        // thickness.
        let inner: Vec<&Station> = stations
            .iter()
            .filter(|s| s.x > 0.04 * length && s.x < 0.96 * length)
            .collect();
        let first = inner.first()?;
        let thickness = inner.iter().map(|s| s.high - s.low).fold(0.0, f64::max);
        // A wing swells and thins little by little. A thickness that jumps is
        // a leg or a rib that stands on the plate, as an L's and a T's do.
        if inner.windows(2).any(|pair| {
            (pair[1].low - pair[0].low).abs() > JUMP * thickness
                || (pair[1].high - pair[0].high).abs() > JUMP * thickness
        }) {
            return None;
        }
        // An end that is thicker than all the rest is a wall that stands
        // on it, as a tub's sides do.
        if stations
            .iter()
            .any(|s| s.high - s.low > THICKER * thickness)
        {
            return None;
        }
        let even = inner.iter().all(|s| {
            (s.low - first.low).abs() <= EVEN_MM && (s.high - first.high).abs() <= EVEN_MM
        });
        Some(Strip {
            origin,
            way,
            length,
            thickness,
            even,
            stations,
        })
    }

    /// The box round the cut that has the smallest area: its corner, its
    /// long side's direction and that side's length. Ties go to the first
    /// side met, and the direction points along the frame's axes, not
    /// against them, so the same cut always gives the same one (NF-09).
    fn frame(&self) -> Option<(P, P, f64)> {
        let hull = self.a.hull();
        let mut best: Option<(f64, P, P, f64)> = None;
        for (p, q) in hull.iter().zip(hull.iter().cycle().skip(1)) {
            let side = sub(*q, *p);
            let long = len(side);
            if long < 1e-6 {
                continue;
            }
            let way = [side[0] / long, side[1] / long];
            let (low, high) = span(&hull, way);
            let (near, far) = span(&hull, left(way));
            let area = (high - low) * (far - near);
            if best.as_ref().is_none_or(|(least, ..)| area < least - 1e-6) {
                let (mut e, mut size) = (way, [high - low, far - near]);
                if size[1] > size[0] + 1e-6 {
                    e = left(way);
                    size = [size[1], size[0]];
                }
                if e[0] < -1e-9 || (e[0].abs() <= 1e-9 && e[1] < 0.0) {
                    e = [-e[0], -e[1]];
                }
                let start = span(&hull, e).0;
                let foot = span(&hull, left(e)).0;
                let origin = along(along([0.0, 0.0], e, start), left(e), foot);
                best = Some((area, origin, e, size[0]));
            }
        }
        best.map(|(_, origin, e, length)| (origin, e, length))
    }

    /// How thick the walls are: the strip's own thickness, or what walls
    /// with this area and these borders have.
    pub fn thickness(&self, strip: Option<&Strip>) -> f64 {
        strip.map_or_else(|| self.a.walls().0, |s| s.thickness)
    }

    /// How long the seam is: a strip's length, or that of the walls, along
    /// their middle.
    pub fn seam(&self, strip: Option<&Strip>) -> f64 {
        strip.map_or_else(|| self.a.walls().1, |s| s.length)
    }

    /// Places along the borders of the first face, about every `step`, with
    /// the direction out of the material and how thick the wall is there.
    pub fn walls(&self, step: f64) -> Vec<Wall> {
        let mut walls = Vec::new();
        for line in &self.a.loops {
            let whole: f64 = line
                .iter()
                .zip(line.iter().cycle().skip(1))
                .map(|(a, b)| len(sub(*b, *a)))
                .sum();
            let count = (whole / step).floor().max(1.0);
            let apart = whole / count;
            let mut next = apart / 2.0;
            let mut walked = 0.0;
            for (a, b) in line.iter().zip(line.iter().cycle().skip(1)) {
                let side = sub(*b, *a);
                let long = len(side);
                while long > 1e-9 && next <= walked + long {
                    let at = along(*a, side, (next - walked) / long);
                    next += apart;
                    let square = left([side[0] / long, side[1] / long]);
                    let Some(out) = [square, [-square[0], -square[1]]].into_iter().find(|out| {
                        !self.a.inside(along(at, *out, 1e-4))
                            && self.a.inside(along(at, *out, -1e-4))
                    }) else {
                        continue;
                    };
                    let inward = [-out[0], -out[1]];
                    let thick = self
                        .stretches(along(at, inward, 1e-4), inward)
                        .into_iter()
                        .find(|(low, high)| *low <= 1e-3 && *high > 0.0)
                        .map(|(_, high)| high);
                    if let Some(thick) = thick {
                        walls.push(Wall { at, out, thick });
                    }
                }
                walked += long;
            }
        }
        walls
    }
}

/// How far `points` reach along `way`: the least and the most.
fn span(points: &[P], way: P) -> (f64, f64) {
    points
        .iter()
        .map(|p| dot(*p, way))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), at| {
            (low.min(at), high.max(at))
        })
}

/// How many places along a cut are looked at to see whether it is a strip.
const STATIONS: usize = 100;
/// How much thicker than the rest an end of a strip may be.
const THICKER: f64 = 1.2;
/// How far a side of a strip may move from one place to the next, as a part
/// of its thickness.
const JUMP: f64 = 0.25;

/// A cut that is one strip of material, such as a plate's edge or a wing's
/// section.
#[derive(Debug, Clone, PartialEq)]
pub struct Strip {
    /// The corner the strip starts at, and the way it runs.
    pub origin: P,
    pub way: P,
    pub length: f64,
    /// Where it is thickest.
    pub thickness: f64,
    /// It has the same thickness all along and lies straight.
    pub even: bool,
    stations: Vec<Station>,
}

/// One place along a strip: where the material starts and ends across it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Station {
    x: f64,
    low: f64,
    high: f64,
}

impl Strip {
    /// Across the strip, to the left of the way it runs.
    pub fn across(&self) -> P {
        left(self.way)
    }

    /// The place `x` along the strip and `y` across it.
    pub fn at(&self, x: f64, y: f64) -> P {
        along(along(self.origin, self.way, x), self.across(), y)
    }

    /// Where the material starts and ends across the strip, over `x` give or
    /// take `half`: the part every place has, and the part any has. None
    /// where one place has no material.
    pub fn sides(&self, x: f64, half: f64) -> Option<Sides> {
        let near = self
            .stations
            .iter()
            .filter(|s| (s.x - x).abs() <= half.max(self.length / STATIONS as f64));
        let mut sides: Option<Sides> = None;
        let mut count = 0;
        for s in near {
            count += 1;
            sides = Some(sides.map_or(
                Sides {
                    common: (s.low, s.high),
                    all: (s.low, s.high),
                },
                |was| Sides {
                    common: (was.common.0.max(s.low), was.common.1.min(s.high)),
                    all: (was.all.0.min(s.low), was.all.1.max(s.high)),
                },
            ));
        }
        sides.filter(|s| count > 0 && s.common.1 > s.common.0)
    }
}

/// How far the material reaches across a stretch of a strip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sides {
    /// Where every place of the stretch has material.
    pub common: (f64, f64),
    /// Where at least one has.
    pub all: (f64, f64),
}

/// A place on the border of a cut.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wall {
    pub at: P,
    /// Out of the material.
    pub out: P,
    /// How thick the wall is behind it.
    pub thick: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<P> {
        vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
    }

    fn face(loops: Vec<Vec<P>>, normal: f64) -> Outline {
        // A face on the plane x = 0, as the pieces of a split part have.
        Outline {
            origin: [0.0; 3],
            x: [0.0, 1.0, 0.0],
            y: [0.0, 0.0, normal],
            normal: [normal, 0.0, 0.0],
            section: Section { loops },
            body: "main".into(),
            bbox: [[0.0; 3], [1.0; 3]],
        }
    }

    fn turned(loops: &[Vec<P>]) -> Vec<Vec<P>> {
        loops
            .iter()
            .map(|line| line.iter().map(|[u, v]| [*u, -*v]).collect())
            .collect()
    }

    fn cut(loops: Vec<Vec<P>>) -> Cut {
        Cut::new(&face(loops.clone(), 1.0), &face(turned(&loops), -1.0))
    }

    #[test]
    fn the_pieces_of_a_split_part_meet_as_they_are_drawn() {
        let plate = cut(vec![rect(-30.0, 0.0, 30.0, 6.0)]);
        assert!(plate.in_place);
        // The second face's frame is turned over about its first axis.
        assert_eq!(plate.to_b.place([10.0, 2.0]), [10.0, -2.0]);
        assert_eq!(plate.to_b.turn(90.0), 270.0);
        assert!(plate.solid([0.0, 3.0]) && plate.clear([0.0, 7.0]));
        assert!((plate.margin([0.0, 2.0]) - 2.0).abs() < 1e-9);
    }

    #[test]
    fn faces_that_do_not_meet_are_laid_on_each_other() {
        let a = face(vec![rect(-30.0, 0.0, 30.0, 6.0)], 1.0);
        // The same face somewhere else, and one that faces the same way.
        let mut moved = face(turned(&[rect(100.0, 50.0, 160.0, 56.0)]), -1.0);
        moved.origin = [40.0, 0.0, 0.0];
        let same_way = face(vec![rect(-30.0, 0.0, 30.0, 6.0)], 1.0);
        let apart = face(turned(&[rect(100.0, 50.0, 160.0, 56.0)]), -1.0);
        for b in [moved, same_way, apart] {
            let cut = Cut::new(&a, &b);
            assert!(!cut.in_place);
            assert!((cut.margin([0.0, 3.0]) - 3.0).abs() < 1e-9);
            // Off the middle too, both pieces have the same material.
            assert!(cut.solid([-29.0, 0.5]) && cut.solid([29.0, 5.5]));
        }
    }

    #[test]
    fn a_plates_edge_is_an_even_strip_and_a_wing_section_is_not() {
        let plate = cut(vec![rect(-30.0, 0.0, 30.0, 6.0)]);
        let strip = plate.strip().unwrap();
        assert!(strip.even);
        assert_eq!((strip.length, strip.thickness), (60.0, 6.0));
        assert_eq!(strip.way, [1.0, 0.0]);
        assert_eq!(strip.at(30.0, 3.0), [0.0, 3.0]);
        assert_eq!(plate.thickness(Some(&strip)), 6.0);
        // A lens 60 long and 8 thick in its middle.
        let lens = |up: f64| {
            (0..40).map(move |i| {
                let x = -30.0 + 1.5 * f64::from(i);
                let y = 4.0 * (1.0 - (x / 30.0).powi(2));
                if up > 0.0 { [x, y] } else { [-x, -y] }
            })
        };
        let wing = cut(vec![lens(-1.0).chain(lens(1.0)).rev().collect()]);
        let strip = wing.strip().unwrap();
        assert!(!strip.even);
        assert!((strip.thickness - 8.0).abs() < 0.1);
        let sides = strip.sides(30.0, 3.0).unwrap();
        assert!(sides.common.1 - sides.common.0 < sides.all.1 - sides.all.0);
    }

    #[test]
    fn a_turned_plate_is_found_along_its_own_side() {
        let (sin, cos) = 30f64.to_radians().sin_cos();
        let turned: Vec<P> = rect(-30.0, 0.0, 30.0, 6.0)
            .into_iter()
            .map(|[u, v]| [u * cos - v * sin, u * sin + v * cos])
            .collect();
        let strip = cut(vec![turned]).strip().unwrap();
        assert!(strip.even);
        assert!((strip.length - 60.0).abs() < 1e-9 && (strip.thickness - 6.0).abs() < 1e-9);
        assert!((degrees(strip.way) - 30.0).abs() < 1e-9);
    }

    #[test]
    fn a_tube_is_no_strip_and_its_walls_say_how_thick_they_are() {
        let tube = cut(vec![
            rect(-30.0, -20.0, 30.0, 20.0),
            rect(-28.0, -18.0, 28.0, 18.0),
        ]);
        assert!(tube.strip().is_none());
        assert!((tube.a.area() - (60.0 * 40.0 - 56.0 * 36.0)).abs() < 1e-9);
        assert!((tube.thickness(None) - 2.0).abs() < 1e-9);
        assert!((tube.seam(None) - 192.0).abs() < 1e-9);
        let walls = tube.walls(4.0);
        assert!(walls.len() > 60);
        for wall in &walls {
            assert!(tube.clear(along(wall.at, wall.out, 0.5)), "{wall:?}");
            assert!(tube.solid(along(wall.at, wall.out, -0.5)), "{wall:?}");
        }
        let thin = walls.iter().filter(|w| (w.thick - 2.0).abs() < 1e-3);
        assert!(thin.count() > 50);
    }

    /// ACW-270: the walls of a tub open at the top are 3 mm thick, not 2.95,
    /// and its seam does not count their ends. A rib across it, walls that
    /// close round two rooms and a solid block come out right as well.
    #[test]
    fn walls_that_end_or_meet_are_as_thick_as_they_are() {
        let tub = vec![
            [0.0, 0.0],
            [100.0, 0.0],
            [100.0, 35.0],
            [97.0, 35.0],
            [97.0, 3.0],
            [3.0, 3.0],
            [3.0, 35.0],
            [0.0, 35.0],
        ];
        let ribbed = vec![
            rect(0.0, 0.0, 100.0, 35.0),
            rect(3.0, 3.0, 48.5, 32.0),
            rect(51.5, 3.0, 97.0, 32.0),
        ];
        let two = vec![rect(0.0, 0.0, 60.0, 3.0), rect(0.0, 20.0, 60.0, 23.0)];
        let block = vec![rect(0.0, 0.0, 40.0, 40.0)];
        for (loops, thick, long) in [
            (vec![tub], 3.0, 164.0),
            (ribbed, 3.0, 287.0),
            (two, 3.0, 120.0),
            (block, 40.0, 40.0),
        ] {
            let cut = cut(loops);
            let (is, runs) = (cut.thickness(None), cut.seam(None));
            assert!((is - thick).abs() < 1e-6, "{is} for {thick}");
            assert!((runs - long).abs() < 1e-6, "{runs} for {long}");
        }
    }

    /// A bore through solid material parts no walls, and a room does, also a
    /// narrow one. A round bar is as thick as it is long.
    #[test]
    fn a_solid_beam_with_bores_stays_as_thick_as_it_is() {
        let round = |x: f64, y: f64, d: f64| -> Vec<P> {
            (0..90)
                .map(|i| {
                    let (sin, cos) = f64::from(4 * i).to_radians().sin_cos();
                    [x + d / 2.0 * cos, y + d / 2.0 * sin]
                })
                .collect()
        };
        let bores = |count: u32| (0..count).map(|i| round(10.0 + 16.0 * f64::from(i), 10.0, 3.0));
        let beam = |inside: Vec<Vec<P>>| {
            let mut loops = vec![rect(0.0, 0.0, 100.0, 20.0)];
            loops.extend(inside);
            loops
        };
        for (loops, thick, long) in [
            (beam(vec![]), 20.0, 100.0),
            (beam(bores(6).collect()), 19.5, 100.5),
            // Two boards of 9 mm, joined at both ends.
            (beam(vec![rect(9.0, 9.0, 91.0, 11.0)]), 9.0, 204.0),
            (vec![round(0.0, 0.0, 40.0)], 35.4, 35.4),
            (vec![rect(0.0, 0.0, 40.0, 40.0)], 40.0, 40.0),
        ] {
            let is = Section { loops }.walls();
            assert!((is.0 - thick).abs() < 0.1, "{is:?}, not {thick}");
            assert!((is.1 - long).abs() < 0.2, "{is:?}, not {long}");
        }
    }

    #[test]
    fn the_hull_goes_round_an_open_tub() {
        let tub = Section {
            loops: vec![vec![
                [0.0, 0.0],
                [40.0, 0.0],
                [40.0, 30.0],
                [38.0, 30.0],
                [38.0, 2.0],
                [2.0, 2.0],
                [2.0, 30.0],
                [0.0, 30.0],
            ]],
        };
        let hull = Section {
            loops: vec![tub.hull()],
        };
        assert_eq!(hull.loops[0].len(), 4);
        assert!(hull.inside([20.0, 20.0]) && !tub.inside([20.0, 20.0]));
    }
}

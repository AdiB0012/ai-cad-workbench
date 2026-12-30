//! What `add_sketch@1` measures, in the core (Appendix A: executor
//! `core`): how many closed loops and open chains a sketch's curves make,
//! and the area its closed loops bound. The same reading says which loops
//! are holes, for the fixes that move a face out of the material
//! ([`crate::recovery`]).
//!
//! The core reads the sketch as the rebuild request sends it, with every
//! quantity resolved to millimetres, and follows the geometry worker's own
//! rules (`workers/acw_geometry/sketch.py`):
//!
//! - Two points closer than [`JOIN_MM`] are one point.
//! - A circle is a closed loop by itself.
//! - A shape, such as a rectangle, is a closed loop by itself, also where
//!   it touches another one. A drawing is a shape with several loops.
//! - Lines, arcs and smooth curves that meet form chains. A closed smooth
//!   curve is a loop by itself. A chain whose every point joins
//!   exactly two curves is a closed loop; any other chain is open.
//! - A loop inside an odd number of other loops is a hole, so the area is
//!   that of the loops at an even depth less that of the loops at an odd
//!   depth. Point entities take no part.
//! - Whether a loop lies inside another is decided on the true lines, arcs,
//!   circles and smooth curves, not on a polygon that stands for them, so a loop however
//!   close to another nests as the worker nests it.
//!
//! The area comes only when the sketch has a closed loop and its curves can
//! be measured: an arc whose three points lie on one line cannot. The
//! rebuild refuses such a sketch anyway.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

use acw_core::spline::Spline;
use serde_json::Value;

use crate::tools::add_sketch::SketchMeasure;

/// Two sketch points closer than this are one point (mm), as in the worker.
pub const JOIN_MM: f64 = 1e-6;

type P = [f64; 2];

/// How often a smooth piece is halved to tell on which side of it a point
/// lies. What is left is far below [`JOIN_MM`].
const HALVES: u32 = 40;

/// One curve of a chain: a line, an arc through three points, or a piece of a
/// smooth curve by its four Bézier points.
#[derive(Debug, Clone, Copy)]
enum Curve {
    Line(P, P),
    Arc(P, P, P),
    Smooth([P; 4]),
}

impl Curve {
    fn ends(&self) -> (P, P) {
        match *self {
            Self::Line(a, b) | Self::Arc(a, _, b) | Self::Smooth([a, _, _, b]) => (a, b),
        }
    }

    /// The same curve run the other way.
    fn reversed(self) -> Self {
        match self {
            Self::Line(a, b) => Self::Line(b, a),
            Self::Arc(a, m, b) => Self::Arc(b, m, a),
            Self::Smooth([a, b, c, d]) => Self::Smooth([d, c, b, a]),
        }
    }

    /// A point on the curve away from its ends.
    fn middle(&self) -> P {
        match *self {
            Self::Line(a, b) => halfway(a, b),
            Self::Arc(_, m, _) => m,
            Self::Smooth(piece) => halves(piece)[0][3],
        }
    }
}

fn halfway(a: P, b: P) -> P {
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}

/// The two halves of a smooth piece (de Casteljau).
fn halves([a, b, c, d]: [P; 4]) -> [[P; 4]; 2] {
    let (ab, bc, cd) = (halfway(a, b), halfway(b, c), halfway(c, d));
    let (abc, bcd) = (halfway(ab, bc), halfway(bc, cd));
    let middle = halfway(abc, bcd);
    [[a, ab, abc, middle], [middle, bcd, cd, d]]
}

/// A closed loop: its signed area, counter-clockwise positive, and what
/// it is made of, for the test of what lies inside it.
#[derive(Debug, Clone)]
struct Loop {
    /// The circle or the shape it is; None for lines, arcs and smooth curves.
    shape: Option<String>,
    area: f64,
    boundary: Boundary,
    /// A point of the loop, for the test against the other loops: the middle
    /// of a circle or a shape without a smooth side, so that it lies off a
    /// loop it touches, or else a point on the loop.
    at: P,
}

/// What a loop is made of.
#[derive(Debug, Clone)]
enum Boundary {
    Circle {
        centre: P,
        r: f64,
    },
    /// Lines, arcs and smooth pieces in order, each run the way the loop goes.
    Curves(Vec<Curve>),
}

impl Boundary {
    /// Whether `drawn` is a piece of this loop of curves.
    fn has(&self, drawn: &Drawn) -> bool {
        match (self, drawn) {
            // Two of them never meet away from their ends.
            (Self::Curves(all), Drawn::Curves(curves)) => curves.first().is_some_and(|curve| {
                let same = [curve.middle(), curve.reversed().middle()];
                all.iter().any(|one| same.contains(&one.middle()))
            }),
            _ => false,
        }
    }

    /// Whether `p` lies inside, by the angle the loop turns about it: a
    /// full turn inside, none outside. `p` lies off the loop.
    fn holds(&self, p: P) -> bool {
        match self {
            Self::Circle { centre, r } => distance(*centre, p) < *r,
            Self::Curves(curves) => {
                let turn: f64 = curves.iter().map(|c| turn_about(*c, p)).sum();
                turn.abs() > PI
            }
        }
    }
}

/// What an entity draws: a curve, a smooth one in its pieces, or a loop by
/// itself with its diameter.
enum Drawn {
    Curves(Vec<Curve>),
    Circle(P, f64),
}

impl Drawn {
    /// None for a point, which draws nothing, and `Some(None)` for an entity
    /// whose numbers do not read.
    fn of(entity: &Value) -> Option<Option<Self>> {
        let at = |shape: &Value, field: &str| point(shape.get(field));
        if let Some(line) = entity.get("line") {
            let ends = at(line, "from_mm").zip(at(line, "to_mm"));
            Some(ends.map(|(a, b)| Self::Curves(vec![Curve::Line(a, b)])))
        } else if let Some(arc) = entity.get("arc") {
            let ends = at(arc, "from_mm").zip(at(arc, "to_mm"));
            let drawn = ends.zip(at(arc, "through_mm"));
            Some(drawn.map(|((a, b), m)| Self::Curves(vec![Curve::Arc(a, m, b)])))
        } else if let Some(spline) = entity.get("spline") {
            let pieces = Spline::from_request(spline).map(|curve| curve.pieces());
            let curves = |pieces: Vec<[P; 4]>| pieces.into_iter().map(Curve::Smooth).collect();
            Some(pieces.map(|pieces| Self::Curves(curves(pieces))))
        } else {
            let circle = entity.get("circle")?;
            let d = circle.get("d_mm").and_then(Value::as_f64);
            Some(
                at(circle, "centre_mm")
                    .zip(d)
                    .map(|(c, d)| Self::Circle(c, d)),
            )
        }
    }
}

/// The loops of a sketch.
struct Loops {
    /// Each closed loop, or None for one that cannot be measured.
    closed: Vec<Option<Loop>>,
    open_chains: u32,
    /// Whether every line and arc could be read.
    complete: bool,
}

impl Loops {
    fn of(feature: &Value) -> Self {
        let shapes = shapes(feature);
        // The curves of each shape apart, and those of no shape.
        let mut curves: BTreeMap<Option<&str>, Vec<Curve>> = BTreeMap::new();
        let mut closed = Vec::new();
        let mut complete = true;
        for entity in entities(feature) {
            let id = id_of(entity);
            match Drawn::of(entity) {
                Some(Some(Drawn::Curves(drawn))) => {
                    let shape = Some(shape_of(id)).filter(|shape| shapes.contains(shape));
                    curves.entry(shape).or_default().extend(drawn);
                }
                Some(Some(Drawn::Circle(c, d))) => {
                    closed.push(Some(circle_loop(id, c, d / 2.0)));
                }
                Some(None) if entity.get("circle").is_some() => closed.push(None),
                Some(None) => complete = false,
                None => {}
            }
        }
        let mut open_chains = 0;
        for (shape, curves) in curves {
            let (chains, open) = chains(&curves);
            closed.extend(chains.iter().map(|chain| closed_loop(shape, chain)));
            open_chains += open;
        }
        Self {
            closed,
            open_chains,
            complete,
        }
    }

    /// The loops, when all of them can be measured.
    fn measured(self) -> Option<Vec<Loop>> {
        let loops: Option<Vec<Loop>> = self.closed.into_iter().collect();
        loops.filter(|_| self.complete)
    }
}

fn entities(feature: &Value) -> &[Value] {
    let entities = feature.get("entities").and_then(Value::as_array);
    entities.map(Vec::as_slice).unwrap_or_default()
}

fn id_of(entity: &Value) -> &str {
    entity.get("id").and_then(Value::as_str).unwrap_or_default()
}

/// The shape a side belongs to: `plate` for `plate.north`. Any other entity's
/// own id.
pub(crate) fn shape_of(id: &str) -> &str {
    id.split_once('.').map_or(id, |(shape, _)| shape)
}

/// The shapes of a resolved sketch whose sides the core drew, and its closed
/// smooth curves: each is a loop by itself. The round side of a circle with a
/// roof has no name of its own.
fn shapes(feature: &Value) -> BTreeSet<&str> {
    let alone = |e: &&Value| {
        let round = e.get("spline").and_then(|s| s.get("closed"));
        id_of(e).contains('.') || round.and_then(Value::as_bool) == Some(true)
    };
    let sides = entities(feature).iter().filter(alone);
    sides.map(|e| shape_of(id_of(e))).collect()
}

/// The measurements of a resolved sketch feature, as the rebuild request
/// holds it: `entities` with `line`, `arc`, `circle`, `spline` or `point`
/// and their numbers under `<name>_mm`.
pub fn measure(feature: &Value) -> SketchMeasure {
    let loops = Loops::of(feature);
    let (closed_loops, open_chains) = (loops.closed.len() as u32, loops.open_chains);
    let area = |loops: Vec<Loop>| (!loops.is_empty()).then(|| bounded_area(&loops));
    SketchMeasure {
        closed_loops,
        open_chains,
        area_mm2: loops.measured().and_then(area),
    }
}

/// Whether the entity `id` of a resolved sketch feature bounds a hole in the
/// face around it, such as the inner circle of a ring. None when it is no
/// piece of a closed loop, or the sketch cannot be measured.
pub(crate) fn is_hole(feature: &Value, id: &str) -> Option<bool> {
    Some(!loops_around(feature, id)?.is_multiple_of(2))
}

/// How many other loops of a resolved sketch feature the loop of the entity
/// `id` lies inside. None as for [`is_hole`].
pub(crate) fn loops_around(feature: &Value, id: &str) -> Option<usize> {
    let drawn = Drawn::of(entities(feature).iter().find(|e| id_of(e) == id)?)??;
    let loops = Loops::of(feature).measured()?;
    let own = |one: &Loop| match &one.shape {
        // A drawing has several loops, and each circle in it goes by its name.
        Some(shape) => shape == id || (shape == shape_of(id) && one.boundary.has(&drawn)),
        None => one.boundary.has(&drawn),
    };
    Some(depth(&loops, loops.iter().position(own)?))
}

fn point(value: Option<&Value>) -> Option<P> {
    match value?.as_array()?.as_slice() {
        [x, y] => {
            let p = [x.as_f64()?, y.as_f64()?];
            p.iter().all(|c| c.is_finite()).then_some(p)
        }
        _ => None,
    }
}

fn distance(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Each point of the curves, joined within [`JOIN_MM`], by the order the
/// curves first meet it.
fn vertex(known: &mut Vec<P>, p: P) -> usize {
    if let Some(i) = known.iter().position(|q| distance(*q, p) < JOIN_MM) {
        return i;
    }
    known.push(p);
    known.len() - 1
}

/// The curves grouped by the points they share: the closed loops, each as
/// its curves in order, and how many chains are open.
fn chains(curves: &[Curve]) -> (Vec<Vec<Curve>>, u32) {
    let mut vertices = Vec::new();
    let ends: Vec<(usize, usize)> = curves
        .iter()
        .map(|c| {
            let (a, b) = c.ends();
            (vertex(&mut vertices, a), vertex(&mut vertices, b))
        })
        .collect();
    let mut at: Vec<Vec<usize>> = vec![Vec::new(); vertices.len()];
    for (i, (a, b)) in ends.iter().enumerate() {
        at[*a].push(i);
        at[*b].push(i);
    }
    let mut seen = vec![false; curves.len()];
    let mut closed = Vec::new();
    let mut open = 0;
    for start in 0..curves.len() {
        if seen[start] {
            continue;
        }
        // Every curve that hangs together with this one.
        let mut group = vec![start];
        seen[start] = true;
        let mut next = 0;
        while next < group.len() {
            let (a, b) = ends[group[next]];
            for v in [a, b] {
                for &other in &at[v] {
                    if !seen[other] {
                        seen[other] = true;
                        group.push(other);
                    }
                }
            }
            next += 1;
        }
        let looped = group.iter().all(|&i| {
            let (a, b) = ends[i];
            a != b && at[a].len() == 2 && at[b].len() == 2
        });
        if looped {
            closed.push(walk(curves, &ends, &at, start));
        } else {
            open += 1;
        }
    }
    (closed, open)
}

/// A closed group's curves in the order they follow each other, each run
/// the way the loop goes.
fn walk(curves: &[Curve], ends: &[(usize, usize)], at: &[Vec<usize>], start: usize) -> Vec<Curve> {
    let mut out = vec![curves[start]];
    let (first, mut here) = ends[start];
    let mut last = start;
    while here != first {
        let Some(&next) = at[here].iter().find(|&&c| c != last) else {
            break;
        };
        let (a, b) = ends[next];
        if a == here {
            out.push(curves[next]);
            here = b;
        } else {
            out.push(curves[next].reversed());
            here = a;
        }
        last = next;
    }
    out
}

fn circle_loop(id: &str, centre: P, r: f64) -> Loop {
    Loop {
        shape: Some(id.to_string()),
        area: PI * r * r,
        boundary: Boundary::Circle { centre, r },
        at: centre,
    }
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}

fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// The arc from `a` through `m` to `b`: the angle it turns about its
/// centre in radians, counter-clockwise positive, and its radius. None
/// when the three points lie on one line, which the worker refuses too.
///
/// Both come from the points alone, without the centre, so an arc of a
/// huge radius keeps its precision: half the turn is the angle at `m`
/// subtracted from a half turn (the inscribed angle), and the radius is
/// the product of the triangle's sides over twice its doubled area.
fn arc_shape(a: P, m: P, b: P) -> Option<(f64, f64)> {
    let (u, v) = (sub(a, m), sub(b, m));
    let twice_area = cross(u, v);
    if twice_area == 0.0 {
        return None;
    }
    // A left turn at `m` is an arc counter-clockwise about its centre.
    let sense = -twice_area.signum();
    let half = twice_area.abs().atan2(-dot(u, v));
    let chord = distance(a, b);
    let r = u[0].hypot(u[1]) * v[0].hypot(v[1]) * chord / (2.0 * twice_area.abs());
    Some((sense * 2.0 * half, r))
}

/// `θ - sin θ`, without the cancellation of the two for a small angle.
fn turn_less_sine(theta: f64) -> f64 {
    if theta.abs() < 1e-3 {
        let t3 = theta * theta * theta;
        t3 / 6.0 - t3 * theta * theta / 120.0 + t3 * t3 * theta / 5040.0
    } else {
        theta - theta.sin()
    }
}

/// Whether `p` lies inside the circle through `a`, `m` and `b`.
fn in_circle(a: P, m: P, b: P, p: P) -> bool {
    let rows = [sub(a, p), sub(m, p), sub(b, p)];
    let lift = |q: P| q[0] * q[0] + q[1] * q[1];
    let det = lift(rows[0]) * cross(rows[1], rows[2]) - lift(rows[1]) * cross(rows[0], rows[2])
        + lift(rows[2]) * cross(rows[0], rows[1]);
    // The determinant is positive inside when the three run
    // counter-clockwise, and negative inside when they run clockwise.
    det * cross(sub(m, a), sub(b, m)) > 0.0
}

/// The angle a curve turns about `p`, in radians: counter-clockwise
/// positive.
///
/// A line turns by the angle its ends make at `p`. An arc turns by the
/// angle of its chord, plus a full turn when `p` lies in the segment
/// between the arc and its chord, since the arc then runs around `p`. One
/// cross product decides both, so a point on the chord gets one answer. A
/// smooth piece turns by the angle of its chord when `p` lies outside its
/// four points, which hold all of it, and else as its two halves do.
fn turn_about(curve: Curve, p: P) -> f64 {
    let (a, b) = curve.ends();
    let (pa, pb) = (sub(a, p), sub(b, p));
    // Positive when `p` lies left of the chord from `a` to `b`.
    let side = cross(pa, pb);
    let chord = side.atan2(dot(pa, pb));
    if let Curve::Smooth(piece) = curve {
        return turn_smooth(piece, p, HALVES);
    }
    let Curve::Arc(a, m, b) = curve else {
        return chord;
    };
    let Some((theta, _)) = arc_shape(a, m, b) else {
        return chord;
    };
    if side == 0.0 && dot(pa, pb) < 0.0 {
        // On the chord: the arc runs half around `p`, its own way.
        return theta.signum() * PI;
    }
    // A counter-clockwise arc bulges right of its chord, a clockwise one
    // left.
    let arc_side = if theta > 0.0 { side < 0.0 } else { side > 0.0 };
    if arc_side && in_circle(a, m, b, p) {
        chord + theta.signum() * 2.0 * PI
    } else {
        chord
    }
}

/// The angle a smooth piece turns about `p`, looked at in halves until each
/// lies on one side of `p`, or `left` times.
fn turn_smooth(piece: [P; 4], p: P, left: u32) -> f64 {
    let around = piece.map(|q| sub(q, p));
    let [a, _, _, b] = around;
    // Whether all four points lie on one side of a line through `p`: then the
    // piece cannot run round it.
    let one_side = around.iter().any(|&way| {
        let sides = around.map(|q| (cross(way, q), dot(way, q)));
        let ahead = sides
            .iter()
            .all(|(side, along)| *side != 0.0 || *along > 0.0);
        ahead && (sides.iter().all(|s| s.0 >= 0.0) || sides.iter().all(|s| s.0 <= 0.0))
    });
    if one_side || left == 0 {
        return cross(a, b).atan2(dot(a, b));
    }
    let halves = halves(piece).map(|half| turn_smooth(half, p, left - 1));
    halves.iter().sum()
}

/// A loop from its curves in order: its signed area by Green's theorem
/// (each line's chord term, each arc's chord term plus the circular segment
/// between the arc and its chord, and each smooth piece's own integral). None when an arc's three
/// points lie on one line.
fn closed_loop(shape: Option<&str>, curves: &[Curve]) -> Option<Loop> {
    let mut area = 0.0;
    for curve in curves {
        let (a, b) = curve.ends();
        area += cross(a, b) / 2.0;
        if let Curve::Arc(a, m, b) = *curve {
            let (theta, r) = arc_shape(a, m, b)?;
            // A counter-clockwise arc bulges right of its chord, out of a
            // counter-clockwise loop, so its segment adds to the area.
            area += r * r / 2.0 * turn_less_sine(theta);
        }
        if let Curve::Smooth([a, b, c, d]) = *curve {
            // The integral of the cubic between the piece and its chord.
            let [b, c, d] = [b, c, d].map(|p| sub(p, a));
            area += 3.0 / 20.0 * (cross(b, c) + cross(b, d) + 2.0 * cross(c, d));
        }
    }
    let first = curves.first()?.middle();
    let boundary = Boundary::Curves(curves.to_vec());
    let at = match shape {
        // A shape without a smooth side is convex, so the mean of its corners
        // lies inside it. Only an outline of a drawing may bend round it.
        Some(_) if !curves.iter().any(|c| matches!(c, Curve::Smooth(_))) => {
            let sum = curves.iter().fold([0.0, 0.0], |[x, y], curve| {
                let ([a, b], _) = curve.ends();
                [x + a, y + b]
            });
            let mean = sum.map(|c| c / curves.len() as f64);
            if boundary.holds(mean) { mean } else { first }
        }
        _ => first,
    };
    Some(Loop {
        shape: shape.map(str::to_string),
        area,
        at,
        boundary,
    })
}

/// How many of the other loops the loop `i` lies inside. As in the worker,
/// only a larger loop can hold another.
fn depth(loops: &[Loop], i: usize) -> usize {
    let this = &loops[i];
    let holds = |(j, other): &(usize, &Loop)| {
        *j != i && other.area.abs() > this.area.abs() && other.boundary.holds(this.at)
    };
    loops.iter().enumerate().filter(holds).count()
}

/// The area the loops bound: a loop inside an odd number of others is a
/// hole in the face around it.
fn bounded_area(loops: &[Loop]) -> f64 {
    let mut total = 0.0;
    for (i, this) in loops.iter().enumerate() {
        let sign = if depth(loops, i).is_multiple_of(2) {
            1.0
        } else {
            -1.0
        };
        total += sign * this.area.abs();
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn line(id: &str, a: P, b: P) -> Value {
        json!({ "id": id, "line": { "from_mm": a, "to_mm": b } })
    }

    fn arc(id: &str, a: P, m: P, b: P) -> Value {
        json!({ "id": id, "arc": { "from_mm": a, "through_mm": m, "to_mm": b } })
    }

    fn circle(id: &str, c: P, d: f64) -> Value {
        json!({ "id": id, "circle": { "centre_mm": c, "d_mm": d } })
    }

    fn sketch(entities: Vec<Value>) -> SketchMeasure {
        measure(&json!({ "id": "s", "type": "sketch", "entities": entities }))
    }

    fn rect(prefix: &str, x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Value> {
        vec![
            line(&format!("{prefix}_a"), [x0, y0], [x1, y0]),
            line(&format!("{prefix}_b"), [x1, y0], [x1, y1]),
            line(&format!("{prefix}_c"), [x1, y1], [x0, y1]),
            line(&format!("{prefix}_d"), [x0, y1], [x0, y0]),
        ]
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9 * b.abs().max(1.0)
    }

    #[test]
    fn the_catalogue_example_bounds_400_mm2() {
        // Appendix A, add_sketch@1: the rail footprint, 50 × 8 mm.
        let m = sketch(vec![
            line("r_in", [20.0, -30.0], [70.0, -30.0]),
            line("r_front", [70.0, -30.0], [70.0, -38.0]),
            line("r_out", [70.0, -38.0], [20.0, -38.0]),
            line("r_rear", [20.0, -38.0], [20.0, -30.0]),
        ]);
        assert_eq!((m.closed_loops, m.open_chains), (1, 0));
        assert!(close(m.area_mm2.unwrap(), 400.0), "{m:?}");
    }

    #[test]
    fn curves_in_any_order_and_direction_still_close() {
        let m = sketch(vec![
            line("c", [10.0, 10.0], [0.0, 10.0]),
            line("a", [0.0, 0.0], [10.0, 0.0]),
            line("d", [0.0, 0.0], [0.0, 10.0]),
            line("b", [10.0, 10.0], [10.0, 0.0]),
        ]);
        assert_eq!((m.closed_loops, m.open_chains), (1, 0));
        assert!(close(m.area_mm2.unwrap(), 100.0), "{m:?}");
    }

    #[test]
    fn a_hole_is_taken_away_and_an_island_in_it_added_back() {
        let mut entities = rect("o", -20.0, -20.0, 20.0, 20.0);
        entities.push(circle("bore", [0.0, 0.0], 20.0));
        let m = sketch(entities.clone());
        assert_eq!((m.closed_loops, m.open_chains), (2, 0));
        assert!(close(m.area_mm2.unwrap(), 1600.0 - PI * 100.0), "{m:?}");
        entities.extend(rect("i", -2.0, -2.0, 2.0, 2.0));
        let m = sketch(entities);
        assert_eq!(m.closed_loops, 3);
        assert!(
            close(m.area_mm2.unwrap(), 1600.0 - PI * 100.0 + 16.0),
            "{m:?}"
        );
    }

    #[test]
    fn a_loop_inside_an_odd_number_of_others_is_a_hole() {
        // A ring with a square window, a pin in the window, and beside it a
        // circle round the same centre as the ring's outside.
        let mut entities = rect("window", -5.0, -5.0, 5.0, 5.0);
        entities.push(circle("outside", [0.0, 0.0], 40.0));
        entities.push(circle("pin", [0.0, 0.0], 4.0));
        entities.push(circle("beside", [30.0, 0.0], 4.0));
        entities.push(json!({ "id": "p", "point": { "at_mm": [1.0, 1.0] } }));
        let mut feature = json!({ "id": "s", "type": "sketch", "entities": entities });
        for (id, hole) in [
            ("outside", Some(false)),
            ("window_a", Some(true)),
            ("window_d", Some(true)),
            ("pin", Some(false)),
            ("beside", Some(false)),
            ("p", None),
            ("gone", None),
        ] {
            assert_eq!(is_hole(&feature, id), hole, "{id}");
        }
        // Nothing is known of a sketch that does not close.
        feature["entities"][3]["line"]["to_mm"] = json!([-5.0, -4.0]);
        assert_eq!(is_hole(&feature, "window_a"), None);
        assert_eq!(is_hole(&feature, "pin"), Some(true));
    }

    /// ACW-218: the rebuild refuses shapes that touch, and guided recovery
    /// asks which one lies inside the other.
    #[test]
    fn a_shape_is_a_loop_by_itself_where_it_touches_another() {
        let shape = |id: &str, x0: f64, y0: f64, x1: f64, y1: f64| {
            vec![
                line(&format!("{id}.south"), [x0, y0], [x1, y0]),
                line(&format!("{id}.east"), [x1, y0], [x1, y1]),
                line(&format!("{id}.north"), [x1, y1], [x0, y1]),
                line(&format!("{id}.west"), [x0, y1], [x0, y0]),
            ]
        };
        let around = |entities: &[Value], id: &str| {
            loops_around(
                &json!({ "id": "s", "type": "sketch", "entities": entities }),
                id,
            )
        };
        // Four lines meet at the corner of the two.
        let mut corner = shape("a", 0.0, 0.0, 10.0, 10.0);
        corner.extend(shape("b", 10.0, 10.0, 20.0, 20.0));
        let m = sketch(corner.clone());
        assert_eq!((m.closed_loops, m.open_chains), (2, 0));
        assert!(close(m.area_mm2.unwrap(), 200.0), "{m:?}");
        assert_eq!(around(&corner, "a.north"), Some(0));
        assert_eq!(around(&corner, "b.south"), Some(0));

        // A window that ends at the side of its frame, and a hole at another.
        let mut frame = shape("frame", 0.0, 0.0, 40.0, 40.0);
        frame.extend(shape("window", 0.0, 10.0, 10.0, 20.0));
        frame.push(circle("hole", [35.0, 20.0], 10.0));
        let m = sketch(frame.clone());
        assert_eq!((m.closed_loops, m.open_chains), (3, 0));
        assert!(close(m.area_mm2.unwrap(), 1500.0 - PI * 25.0), "{m:?}");
        assert_eq!(around(&frame, "frame.west"), Some(0));
        assert_eq!(around(&frame, "window.west"), Some(1));
        assert_eq!(around(&frame, "hole"), Some(1));

        // Lines that belong to no shape still close with each other alone.
        let mut mixed = rect("own", 10.0, 0.0, 20.0, 10.0);
        mixed.extend(shape("a", 0.0, 0.0, 10.0, 10.0));
        let m = sketch(mixed);
        assert_eq!((m.closed_loops, m.open_chains), (2, 0));
    }

    fn spline(id: &str, curve: &Spline) -> Value {
        json!({ "id": id, "spline": curve.to_request() })
    }

    /// F-101: a smooth curve is measured on the curve itself.
    #[test]
    fn a_closed_smooth_curve_is_a_loop_by_itself() {
        let round = |r: f64, count: u32| {
            let points = (0..count).map(|i| {
                let (sin, cos) = (2.0 * PI * f64::from(i) / f64::from(count)).sin_cos();
                [r * cos, r * sin]
            });
            Spline::closed(&points.collect::<Vec<_>>())
        };
        let m = sketch(vec![spline("c", &round(10.0, 60))]);
        assert_eq!((m.closed_loops, m.open_chains), (1, 0));
        assert!((m.area_mm2.unwrap() - PI * 100.0).abs() < 1e-3, "{m:?}");
        // A hole whose points all but lie on it, and an island beside it. The
        // straight lines between the 60 points would cut the hole's edge.
        let entities = vec![
            circle("hole", [0.0, 0.0], 19.99),
            spline("c", &round(10.0, 60)),
            circle("beside", [10.02, 0.0], 0.02),
        ];
        let feature = json!({ "id": "s", "type": "sketch", "entities": entities });
        for (id, around) in [("c", 0), ("hole", 1), ("beside", 0)] {
            assert_eq!(loops_around(&feature, id), Some(around), "{id}");
        }
    }

    #[test]
    fn a_smooth_curve_closes_with_the_lines_it_meets() {
        // The parabola y = x² / 10 from -10 to 10, under a line 10 high.
        let points: Vec<P> = [-10.0, 0.0, 10.0].map(|x| [x, x * x / 10.0]).into();
        let curve = Spline::open(&points, [None, None]);
        for ends in [([10.0, 10.0], [-10.0, 10.0]), ([-10.0, 10.0], [10.0, 10.0])] {
            let bowl = vec![line("lid", ends.0, ends.1), spline("c", &curve)];
            let m = sketch(bowl.clone());
            assert_eq!((m.closed_loops, m.open_chains), (1, 0));
            assert!(close(m.area_mm2.unwrap(), 2.0 / 3.0 * 200.0), "{m:?}");
            let feature = |at: P| {
                let mut entities = bowl.clone();
                entities.push(circle("hole", at, 0.2));
                json!({ "id": "s", "type": "sketch", "entities": entities })
            };
            // Just over the curve, and just under it.
            assert_eq!(is_hole(&feature([5.0, 2.7]), "hole"), Some(true));
            assert_eq!(is_hole(&feature([5.0, 2.3]), "hole"), Some(false));
            assert_eq!(is_hole(&feature([5.0, 2.7]), "c"), Some(false));
        }
        let m = sketch(vec![spline("c", &curve)]);
        assert_eq!((m.closed_loops, m.open_chains), (0, 1));
    }

    #[test]
    fn a_wing_takes_a_hole_for_its_spar() {
        let profile = acw_rules::airfoil::Naca4::of("9312").unwrap();
        let place = acw_core::shape::Place::new([0.0, 0.0], 0.0);
        let sides = acw_core::shape::wing(place, profile, 100.0, 1.0, false);
        let mut entities: Vec<Value> = sides
            .iter()
            .map(|side| match &side.curve {
                acw_core::shape::Curve::Spline(curve) => spline(&format!("w.{}", side.name), curve),
                acw_core::shape::Curve::Line { from, to } => {
                    line(&format!("w.{}", side.name), *from, *to)
                }
                arc => panic!("a wing has no {arc:?}"),
            })
            .collect();
        // Over the chord by the bow of the middle line, 9 % of the chord.
        entities.push(circle("spar", [30.0, 9.0], 4.0));
        entities.push(circle("under", [60.0, -5.0], 4.0));
        let m = sketch(entities.clone());
        assert_eq!((m.closed_loops, m.open_chains), (3, 0));
        let feature = json!({ "id": "s", "type": "sketch", "entities": entities });
        for (id, hole) in [("spar", true), ("under", false), ("w.upper", false)] {
            assert_eq!(is_hole(&feature, id), Some(hole), "{id}");
        }
    }

    #[test]
    fn loops_side_by_side_add_up() {
        let mut entities = rect("a", 0.0, 0.0, 10.0, 10.0);
        entities.extend(rect("b", 20.0, 0.0, 30.0, 5.0));
        entities.push(circle("c", [50.0, 0.0], 2.0));
        let m = sketch(entities);
        assert_eq!((m.closed_loops, m.open_chains), (3, 0));
        assert!(close(m.area_mm2.unwrap(), 100.0 + 50.0 + PI), "{m:?}");
    }

    #[test]
    fn arcs_bulge_out_or_in_and_can_be_major() {
        // A 20 × 10 mm slot: two lines and two half circles, r = 5.
        let slot = vec![
            line("bottom", [-5.0, -5.0], [5.0, -5.0]),
            arc("right", [5.0, -5.0], [10.0, 0.0], [5.0, 5.0]),
            line("top", [5.0, 5.0], [-5.0, 5.0]),
            arc("left", [-5.0, 5.0], [-10.0, 0.0], [-5.0, -5.0]),
        ];
        let m = sketch(slot);
        assert_eq!((m.closed_loops, m.open_chains), (1, 0));
        assert!(close(m.area_mm2.unwrap(), 100.0 + PI * 25.0), "{m:?}");

        // A 10 mm square with a half circle bitten out of its top.
        let bitten = vec![
            line("a", [-5.0, -5.0], [5.0, -5.0]),
            line("b", [5.0, -5.0], [5.0, 5.0]),
            line("c", [5.0, 5.0], [2.0, 5.0]),
            arc("bite", [2.0, 5.0], [0.0, 3.0], [-2.0, 5.0]),
            line("d", [-2.0, 5.0], [-5.0, 5.0]),
            line("e", [-5.0, 5.0], [-5.0, -5.0]),
        ];
        let m = sketch(bitten);
        assert!(close(m.area_mm2.unwrap(), 100.0 - PI * 2.0), "{m:?}");

        // Three quarters of a circle, r = 10, closed by two radii: a major
        // arc, listed clockwise.
        let pac = vec![
            line("r1", [0.0, 0.0], [0.0, 10.0]),
            arc(
                "rim",
                [0.0, 10.0],
                [10.0 * (PI / 4.0).cos(), -10.0 * (PI / 4.0).sin()],
                [-10.0, 0.0],
            ),
            line("r2", [-10.0, 0.0], [0.0, 0.0]),
        ];
        let m = sketch(pac);
        assert_eq!((m.closed_loops, m.open_chains), (1, 0));
        assert!(close(m.area_mm2.unwrap(), 0.75 * PI * 100.0), "{m:?}");
    }

    #[test]
    fn open_curves_are_chains_and_points_take_no_part() {
        let m = sketch(vec![
            line("a", [0.0, 0.0], [10.0, 0.0]),
            line("b", [10.0, 0.0], [10.0, 10.0]),
            line("far", [50.0, 0.0], [60.0, 0.0]),
            json!({ "id": "p", "point": { "at_mm": [1.0, 2.0] } }),
        ]);
        assert_eq!((m.closed_loops, m.open_chains), (0, 2));
        assert_eq!(m.area_mm2, None);

        // A branch leaves the whole group open.
        let mut entities = rect("r", 0.0, 0.0, 10.0, 10.0);
        entities.push(line("spur", [10.0, 10.0], [20.0, 20.0]));
        let m = sketch(entities);
        assert_eq!((m.closed_loops, m.open_chains), (0, 1));

        // Only points: nothing to count.
        let m = sketch(vec![json!({ "id": "p", "point": { "at_mm": [0.0, 0.0] } })]);
        assert_eq!((m.closed_loops, m.open_chains, m.area_mm2), (0, 0, None));
    }

    #[test]
    fn points_closer_than_the_join_are_one() {
        let m = sketch(vec![
            line("a", [0.0, 0.0], [10.0, 0.0]),
            line("b", [10.0 + 1e-7, 0.0], [10.0, 10.0]),
            line("c", [10.0, 10.0], [0.0, 10.0]),
            line("d", [0.0, 10.0], [0.0, 1e-7]),
        ]);
        assert_eq!((m.closed_loops, m.open_chains), (1, 0));
        let m = sketch(vec![
            line("a", [0.0, 0.0], [10.0, 0.0]),
            line("b", [10.001, 0.0], [10.0, 10.0]),
            line("c", [10.0, 10.0], [0.0, 10.0]),
            line("d", [0.0, 10.0], [0.0, 0.0]),
        ]);
        assert_eq!((m.closed_loops, m.open_chains), (0, 1));
    }

    #[test]
    fn a_loop_close_to_another_nests_as_the_worker_nests_it() {
        // A 0.1 mm square 1 µm inside a 100 mm circle, between where a
        // polygon of the circle would put two of its corners.
        let (r, gap, a) = (100.0, 1e-3, PI / 256.0);
        let q = [(r - gap) * a.cos(), (r - gap) * a.sin()];
        let t = [-a.sin() * 0.05, a.cos() * 0.05];
        let n = [-a.cos() * 0.1, -a.sin() * 0.1];
        let at = |p: P, k: f64, d: P| [p[0] + k * d[0], p[1] + k * d[1]];
        let corners = [
            at(q, -1.0, t),
            at(q, 1.0, t),
            at(at(q, 1.0, t), 1.0, n),
            at(at(q, -1.0, t), 1.0, n),
        ];
        let m = sketch(vec![
            circle("rim", [0.0, 0.0], 2.0 * r),
            line("near", corners[0], corners[1]),
            line("b", corners[1], corners[2]),
            line("c", corners[2], corners[3]),
            line("d", corners[3], corners[0]),
        ]);
        assert_eq!(m.closed_loops, 2);
        assert!(close(m.area_mm2.unwrap(), PI * r * r - 0.01), "{m:?}");
    }

    #[test]
    fn a_point_on_an_arc_s_chord_or_in_its_segment_is_inside() {
        // The 20 × 10 mm slot, listed both ways round. The first hole
        // touches the right arc's chord at (5, 0); the second lies in the
        // segment between that arc and its chord.
        let ccw = vec![
            line("bottom", [-5.0, -5.0], [5.0, -5.0]),
            arc("right", [5.0, -5.0], [10.0, 0.0], [5.0, 5.0]),
            line("top", [5.0, 5.0], [-5.0, 5.0]),
            arc("left", [-5.0, 5.0], [-10.0, 0.0], [-5.0, -5.0]),
        ];
        let cw = vec![
            line("bottom", [5.0, -5.0], [-5.0, -5.0]),
            arc("left", [-5.0, -5.0], [-10.0, 0.0], [-5.0, 5.0]),
            line("top", [-5.0, 5.0], [5.0, 5.0]),
            arc("right", [5.0, 5.0], [10.0, 0.0], [5.0, -5.0]),
        ];
        let slot = 100.0 + PI * 25.0;
        for outline in [ccw, cw] {
            let mut on_chord = outline.clone();
            on_chord.push(circle("hole", [3.0, 0.0], 4.0));
            let m = sketch(on_chord);
            assert!(close(m.area_mm2.unwrap(), slot - PI * 4.0), "{m:?}");
            let mut in_segment = outline;
            in_segment.push(circle("hole", [7.0, 0.0], 2.0));
            let m = sketch(in_segment);
            assert!(close(m.area_mm2.unwrap(), slot - PI), "{m:?}");
        }

        // Inside and outside a major arc: the three-quarter circle.
        let pac = vec![
            line("r1", [0.0, 0.0], [0.0, 10.0]),
            arc(
                "rim",
                [0.0, 10.0],
                [10.0 * (PI / 4.0).cos(), -10.0 * (PI / 4.0).sin()],
                [-10.0, 0.0],
            ),
            line("r2", [-10.0, 0.0], [0.0, 0.0]),
        ];
        let mut held = pac.clone();
        held.push(circle("hole", [3.0, -3.0], 2.0));
        assert!(close(sketch(held).area_mm2.unwrap(), 74.0 * PI));
        let mut apart = pac;
        apart.push(circle("apart", [-3.0, 3.0], 2.0));
        assert!(close(sketch(apart).area_mm2.unwrap(), 76.0 * PI));
    }

    #[test]
    fn a_shallow_arc_keeps_its_small_segment() {
        // A 100 × 10 mm plate whose bottom bulges out by 1 µm. The segment
        // of so flat an arc is two thirds of chord times rise.
        let rise = 1e-6;
        let m = sketch(vec![
            arc("bottom", [0.0, 0.0], [50.0, -rise], [100.0, 0.0]),
            line("b", [100.0, 0.0], [100.0, 10.0]),
            line("c", [100.0, 10.0], [0.0, 10.0]),
            line("d", [0.0, 10.0], [0.0, 0.0]),
        ]);
        let area = m.area_mm2.unwrap();
        let expected = 1000.0 + 2.0 / 3.0 * 100.0 * rise;
        assert!((area - expected).abs() < 1e-10, "{area} vs {expected}");
    }

    #[test]
    fn a_straight_arc_has_no_area() {
        let m = sketch(vec![
            line("a", [0.0, 0.0], [10.0, 0.0]),
            arc("flat", [10.0, 0.0], [5.0, 0.0], [0.0, 0.0]),
        ]);
        assert_eq!((m.closed_loops, m.open_chains, m.area_mm2), (1, 0, None));
    }
}

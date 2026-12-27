//! Smooth curves through points (F-101): what the core works out for a spline
//! and for the sides of a wing in a sketch, and how the worker gets it.
//!
//! A curve is a cubic spline that runs through each point and whose curvature
//! has no jump. It is worked out here, not in the kernel, so the same points
//! give the same curve everywhere (AD-04, NF-09): the worker gets the control
//! points and the knots and works out nothing.
//!
//! - **How far apart the knots are.** Between two points lies the square root
//!   of their distance, the centripetal way of E. T. Y. Lee ("Choosing nodes
//!   in parametric curve interpolation", Computer-Aided Design 21, 1989). It
//!   stays near the points where some lie close together and others far
//!   apart, as on a nose cone; even steps and the distance itself swing out
//!   there.
//! - **At an open end** the curve takes the direction it is given, at the
//!   speed it has over the first gap. Without one it leaves as the parabola
//!   through the three nearest points does (C. de Boor, "A Practical Guide to
//!   Splines", chapter IV), as a loft does between its sections.
//! - **A closed curve** comes round without a kink.

use serde_json::{Value, json};

use crate::shape::P;

/// Two points closer than this are one point (mm), as in the worker.
const JOIN_MM: f64 = 1e-6;

/// How many straight steps stand for one gap when the curve is searched for a
/// place where it crosses itself.
const STEPS: usize = 8;

/// The most points a curve takes. A shape that needs more is not drawn by
/// hand.
pub const MOST_POINTS: usize = 100;

/// A smooth curve as the worker takes it.
#[derive(Debug, Clone, PartialEq)]
pub struct Spline {
    /// Where each piece ends, each once, from 0 on.
    pub knots: Vec<f64>,
    /// The control points. An open curve starts at the first and ends at the
    /// last one.
    pub poles: Vec<P>,
    pub closed: bool,
}

/// The places and slopes a curve is worked out from: one of each per knot.
struct Run {
    knots: Vec<f64>,
    points: Vec<P>,
    slopes: Vec<P>,
}

fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1]]
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}

fn scale(a: P, k: f64) -> P {
    [a[0] * k, a[1] * k]
}

fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// How long `a` is, by operations that every system rounds alike.
fn length(a: P) -> f64 {
    (a[0] * a[0] + a[1] * a[1]).sqrt()
}

/// Whether two points of a sketch are one.
pub(crate) fn same(a: P, b: P) -> bool {
    length(sub(a, b)) < JOIN_MM
}

/// The way from `a` to `b`, one long. None when they are one point.
pub(crate) fn toward(a: P, b: P) -> Option<P> {
    let way = sub(b, a);
    let long = length(way);
    (long >= JOIN_MM).then(|| scale(way, 1.0 / long))
}

/// The way an arc from `a` through `m` to `b` would go on at `b`, one long:
/// straight on for three points in line, which the worker refuses.
pub(crate) fn out_of_arc(a: P, m: P, b: P) -> Option<P> {
    let (u, v) = (sub(m, b), sub(a, b));
    let turn = 2.0 * cross(u, v);
    if turn == 0.0 {
        return toward(a, b);
    }
    // From `b` to the middle of the circle, by the two chords that end there.
    let square = |p: P| p[0] * p[0] + p[1] * p[1];
    let x = (v[1] * square(u) - u[1] * square(v)) / turn;
    let y = (u[0] * square(v) - v[0] * square(u)) / turn;
    // Square to it: with the middle on its left for a left turn.
    let left = cross(sub(m, a), sub(b, m)) > 0.0;
    toward([0.0; 2], if left { [y, -x] } else { [-y, x] })
}

/// The values of a system whose row `i` is `low[i]`, `on[i]` and `up[i]`
/// around the diagonal.
fn tridiagonal(low: &[f64], on: &[f64], up: &[f64], right: &[P]) -> Vec<P> {
    let (mut on, mut out) = (on.to_vec(), right.to_vec());
    for i in 1..out.len() {
        let k = low[i] / on[i - 1];
        on[i] -= k * up[i - 1];
        out[i] = sub(out[i], scale(out[i - 1], k));
    }
    for i in (0..out.len()).rev() {
        if i + 1 < out.len() {
            out[i] = sub(out[i], scale(out[i + 1], up[i]));
        }
        out[i] = scale(out[i], 1.0 / on[i]);
    }
    out
}

impl Run {
    /// Through `points`, with `gaps` between their knots, leaving the first
    /// and reaching the last one with the slopes of `ends`.
    fn open(points: &[P], gaps: &[f64], ends: [Option<P>; 2]) -> Self {
        let n = points.len();
        let step = |i: usize| scale(sub(points[i + 1], points[i]), 1.0 / gaps[i]);
        // The slope at the end of the parabola through three points, or
        // through two with the slope at the other end.
        let free = |near: usize, far: usize, other: Option<P>| match other {
            Some(slope) if n == 2 => sub(scale(step(0), 2.0), slope),
            _ if n == 2 => step(0),
            _ => {
                let (a, b) = (gaps[near], gaps[far]);
                let sum = sub(scale(step(near), 2.0 * a + b), scale(step(far), a));
                scale(sum, 1.0 / (a + b))
            }
        };
        let first = ends[0].unwrap_or_else(|| free(0, 1, ends[1]));
        let last = ends[1].unwrap_or_else(|| free(n - 2, n.max(3) - 3, Some(first)));
        let (mut low, mut on, mut up) = (vec![0.0; n], vec![1.0; n], vec![0.0; n]);
        let mut right = vec![[0.0; 2]; n];
        (right[0], right[n - 1]) = (first, last);
        for i in 1..n - 1 {
            let (a, b) = (gaps[i - 1], gaps[i]);
            (low[i], on[i], up[i]) = (b, 2.0 * (a + b), a);
            right[i] = add(scale(step(i - 1), 3.0 * b), scale(step(i), 3.0 * a));
        }
        Self {
            knots: knots(gaps),
            points: points.to_vec(),
            slopes: tridiagonal(&low, &on, &up, &right),
        }
    }

    /// Through `points` and round to the first again.
    fn closed(points: &[P], gaps: &[f64]) -> Self {
        let n = points.len();
        let step = |i: usize| scale(sub(points[(i + 1) % n], points[i]), 1.0 / gaps[i]);
        let (mut low, mut on, mut up) = (vec![0.0; n], vec![0.0; n], vec![0.0; n]);
        let mut right = vec![[0.0; 2]; n];
        for i in 0..n {
            let before = (i + n - 1) % n;
            let (a, b) = (gaps[before], gaps[i]);
            (low[i], on[i], up[i]) = (b, 2.0 * (a + b), a);
            right[i] = add(scale(step(before), 3.0 * b), scale(step(i), 3.0 * a));
        }
        // The first and the last row also reach round to each other. Two
        // plain systems give the answer (Sherman and Morrison's formula).
        let (corner_low, corner_up) = (low[0], up[n - 1]);
        let part = -on[0];
        on[0] -= part;
        on[n - 1] -= corner_low * corner_up / part;
        let mut round = vec![[0.0; 2]; n];
        round[0] = [part, 0.0];
        round[n - 1] = [corner_up, 0.0];
        let plain = tridiagonal(&low, &on, &up, &right);
        let turned = tridiagonal(&low, &on, &up, &round);
        let ends = |v: &[P], axis: usize| v[0][axis] + corner_low / part * v[n - 1][axis];
        let under = 1.0 + ends(&turned, 0);
        let share = [ends(&plain, 0) / under, ends(&plain, 1) / under];
        let slopes = plain
            .iter()
            .zip(&turned)
            .map(|(slope, turned)| sub(*slope, scale(share, turned[0])));
        Self {
            knots: knots(gaps),
            points: points.to_vec(),
            slopes: slopes.collect(),
        }
    }

    /// The polar form of the piece after knot `i`, at three places counted
    /// from that knot: a control point of the curve, for the right three.
    fn polar(&self, i: usize, [x, y, z]: [f64; 3]) -> P {
        let n = self.points.len();
        let (from, to) = (self.points[i], self.points[(i + 1) % n]);
        let (a, b) = (self.slopes[i], self.slopes[(i + 1) % n]);
        let gap = self.knots[i + 1] - self.knots[i];
        let step = scale(sub(to, from), 1.0 / gap);
        let second = scale(sub(sub(scale(step, 3.0), scale(a, 2.0)), b), 1.0 / gap);
        let third = scale(sub(add(a, b), scale(step, 2.0)), 1.0 / (gap * gap));
        let sum = add(
            scale(a, (x + y + z) / 3.0),
            scale(second, (x * y + y * z + z * x) / 3.0),
        );
        add(from, add(sum, scale(third, x * y * z)))
    }

    /// The curve by its control points.
    fn spline(&self, closed: bool) -> Spline {
        let pieces = self.knots.len() as isize - 1;
        let poles = if closed { pieces } else { pieces + 3 };
        // A control point bears on three knots after each other, and any
        // piece near them gives it. The one that starts at the middle knot
        // does here.
        let pole = |k: isize| {
            let piece = if closed {
                k - 1
            } else {
                (k - 1).clamp(0, pieces - 1)
            };
            let from = knot(&self.knots, closed, piece);
            let three = [k - 2, k - 1, k].map(|at| knot(&self.knots, closed, at) - from);
            self.polar(piece.rem_euclid(pieces) as usize, three)
        };
        let mut poles: Vec<P> = (0..poles).map(pole).collect();
        if !closed {
            // To the last digit, so that what meets the curve there does.
            let (first, last) = (0, poles.len() - 1);
            (poles[first], poles[last]) = (self.points[0], self.points[pieces as usize]);
        }
        Spline {
            knots: self.knots.clone(),
            poles,
            closed,
        }
    }
}

/// The knots with `gaps` between them.
fn knots(gaps: &[f64]) -> Vec<f64> {
    let mut at = 0.0;
    let ends = gaps.iter().map(|gap| {
        at += gap;
        at
    });
    [0.0].into_iter().chain(ends).collect()
}

/// Knot `at`, also before the first and behind the last one: an open curve
/// stays at its end there, and a closed one goes round.
fn knot(knots: &[f64], closed: bool, at: isize) -> f64 {
    let pieces = knots.len() as isize - 1;
    if closed {
        let turns = at.div_euclid(pieces) as f64;
        knots[at.rem_euclid(pieces) as usize] + turns * knots[pieces as usize]
    } else {
        knots[at.clamp(0, pieces) as usize]
    }
}

/// The square root of the distance from each point to the next.
fn centripetal(points: &[P], closed: bool) -> Vec<f64> {
    let next = points.iter().cycle().skip(1);
    let gaps = points.iter().zip(next);
    gaps.take(points.len() - usize::from(!closed))
        .map(|(a, b)| length(sub(*b, *a)).sqrt())
        .collect()
}

impl Spline {
    /// Through two or more points, no two after each other in one place. An
    /// end with a direction, one long, runs that way: into the curve at the
    /// first point, and out of it at the last one.
    pub fn open(points: &[P], ends: [Option<P>; 2]) -> Self {
        let gaps = centripetal(points, false);
        // A distance over its square root is the root again.
        let slope = |way: Option<P>, gap: usize| way.map(|way| scale(way, gaps[gap]));
        let ends = [slope(ends[0], 0), slope(ends[1], gaps.len() - 1)];
        Run::open(points, &gaps, ends).spline(false)
    }

    /// Round through three or more points, no two after each other in one
    /// place, the last and the first counted as neighbours.
    pub fn closed(points: &[P]) -> Self {
        Run::closed(points, &centripetal(points, true)).spline(true)
    }

    /// The two halves of an open curve that takes one unit from each point to
    /// the next, parted at the point `at`. Both have the direction and the
    /// curvature of the whole there.
    pub fn even_halves(points: &[P], at: usize) -> [Self; 2] {
        let gaps = vec![1.0; points.len() - 1];
        let whole = Run::open(points, &gaps, [None, None]);
        [0..=at, at..=points.len() - 1].map(|part| {
            let half = Run {
                knots: knots(&gaps[*part.start()..*part.end()]),
                points: whole.points[part.clone()].to_vec(),
                slopes: whole.slopes[part].to_vec(),
            };
            half.spline(false)
        })
    }

    /// The curve as a rebuild request holds it. None when the numbers do not
    /// make a curve.
    pub fn from_request(spline: &Value) -> Option<Self> {
        let numbers = |list: &Value| -> Option<Vec<f64>> {
            let list = list.as_array()?.iter().map(Value::as_f64);
            list.collect::<Option<_>>()
        };
        let poles = spline.get("poles_mm")?.as_array()?.iter().map(|at| {
            let at = numbers(at)?;
            <P>::try_from(at).ok()
        });
        let curve = Self {
            knots: numbers(spline.get("knots")?)?,
            poles: poles.collect::<Option<_>>()?,
            closed: spline.get("closed")?.as_bool()?,
        };
        let pieces = curve.knots.len().checked_sub(1).filter(|n| *n > 0)?;
        let poles = if curve.closed { pieces } else { pieces + 3 };
        (curve.poles.len() == poles && curve.knots.is_sorted_by(|a, b| a < b)).then_some(curve)
    }

    /// The curve for a rebuild request.
    pub fn to_request(&self) -> Value {
        json!({ "knots": self.knots, "poles_mm": self.poles, "closed": self.closed })
    }

    /// The pieces between the knots, each by its four Bézier points: where it
    /// starts, two that shape it, and where it ends.
    pub fn pieces(&self) -> Vec<[P; 4]> {
        let count = self.poles.len();
        let knot = |at: usize| knot(&self.knots, self.closed, at as isize - 3);
        (0..self.knots.len() - 1)
            .map(|piece| {
                let (from, to) = (self.knots[piece], self.knots[piece + 1]);
                [[from; 3], [from, from, to], [from, to, to], [to; 3]].map(|at| {
                    // De Boor's three steps, with a place for each of them.
                    let mut four = [0, 1, 2, 3].map(|i| self.poles[(piece + i) % count]);
                    for (step, at) in (1..=3).zip(at) {
                        for i in (step..=3).rev() {
                            let (low, high) = (knot(piece + i), knot(piece + i + 4 - step));
                            let share = (at - low) / (high - low);
                            four[i] = add(scale(four[i - 1], 1.0 - share), scale(four[i], share));
                        }
                    }
                    four[3]
                })
            })
            .collect()
    }

    /// The first two pieces, by their place in the curve, where it crosses or
    /// touches itself. None for a curve that does not.
    pub fn crosses_itself(&self) -> Option<(usize, usize)> {
        let mut points: Vec<P> = Vec::new();
        for [a, b, c, d] in self.pieces() {
            points.extend((0..STEPS).map(|i| {
                let t = i as f64 / STEPS as f64;
                let s = 1.0 - t;
                let near = add(scale(a, s * s * s), scale(b, 3.0 * s * s * t));
                add(near, add(scale(c, 3.0 * s * t * t), scale(d, t * t * t)))
            }));
        }
        points.push(if self.closed {
            points[0]
        } else {
            self.poles[self.poles.len() - 1]
        });
        let chords: Vec<[P; 2]> = points.windows(2).map(|two| [two[0], two[1]]).collect();
        let last = chords.len() - 1;
        chords.iter().enumerate().find_map(|(i, one)| {
            let others = chords.iter().enumerate().skip(i + 2);
            // Neighbours share an end; so do the last and the first of a
            // closed curve.
            let mut others = others.filter(|(j, _)| !(self.closed && i == 0 && *j == last));
            let (j, _) = others.find(|(_, other)| meet(*one, **other))?;
            Some((i / STEPS, j / STEPS))
        })
    }
}

/// Whether two straight pieces have a point in common.
fn meet([a, b]: [P; 2], [c, d]: [P; 2]) -> bool {
    let apart = |i: usize| a[i].max(b[i]) < c[i].min(d[i]) || c[i].max(d[i]) < a[i].min(b[i]);
    if apart(0) || apart(1) {
        return false;
    }
    let side = |from: P, to: P, at: P| cross(sub(to, from), sub(at, from));
    side(a, b, c) * side(a, b, d) <= 0.0 && side(c, d, a) * side(c, d, b) <= 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOSE: [P; 7] = [
        [0.0, -17.0],
        [22.5, -13.6],
        [25.0, 0.0],
        [15.0, 17.0],
        [-15.0, 17.0],
        [-25.0, 0.0],
        [-22.5, -13.6],
    ];

    fn close(a: P, b: P, within: f64) -> bool {
        length(sub(a, b)) < within
    }

    /// Value, slope and curvature vector at the start and the end of a piece,
    /// `gap` long.
    fn ends([a, b, c, d]: [P; 4], gap: f64) -> [[P; 3]; 2] {
        let slope = |a: P, b: P| scale(sub(b, a), 3.0 / gap);
        let bend = |a: P, b: P, c: P| scale(sub(add(a, c), scale(b, 2.0)), 6.0 / (gap * gap));
        [
            [a, slope(a, b), bend(a, b, c)],
            [d, slope(c, d), bend(b, c, d)],
        ]
    }

    /// The curve runs through `points` at its knots, and its slope and its
    /// curvature have no jump from piece to piece.
    fn smooth_through(curve: &Spline, points: &[P]) {
        let pieces = curve.pieces();
        let gaps: Vec<f64> = curve.knots.windows(2).map(|two| two[1] - two[0]).collect();
        let n = pieces.len();
        for i in 0..n {
            let [start, end] = ends(pieces[i], gaps[i]);
            assert!(close(start[0], points[i], 1e-11), "{i}: {start:?}");
            assert!(close(end[0], points[(i + 1) % points.len()], 1e-11));
            if i + 1 < n || curve.closed {
                let next = ends(pieces[(i + 1) % n], gaps[(i + 1) % n])[0];
                assert!(close(end[1], next[1], 1e-10), "slope after {i}");
                assert!(close(end[2], next[2], 1e-9), "curvature after {i}");
            }
        }
    }

    #[test]
    fn a_closed_curve_runs_through_its_points_and_comes_round_smooth() {
        for points in [&NOSE[..], &NOSE[..4], &NOSE[..3]] {
            let curve = Spline::closed(points);
            assert_eq!(curve.poles.len(), points.len());
            assert_eq!(curve.knots.len(), points.len() + 1);
            smooth_through(&curve, points);
            assert_eq!(curve.crosses_itself(), None);
        }
    }

    #[test]
    fn an_open_curve_runs_through_its_points_the_way_it_is_told() {
        let (up, left) = ([0.0, 1.0], [-1.0, 0.0]);
        for count in 2..=NOSE.len() {
            for way in [[Some(up), None], [None, Some(left)], [Some(up), Some(left)]] {
                let points = &NOSE[..count];
                let curve = Spline::open(points, way);
                assert_eq!(curve.poles.len(), count + 2);
                smooth_through(&curve, points);
                let pieces = curve.pieces();
                let first = sub(pieces[0][1], pieces[0][0]);
                let last = sub(pieces[count - 2][3], pieces[count - 2][2]);
                for (way, runs) in way.into_iter().zip([first, last]) {
                    let runs = scale(runs, 1.0 / length(runs));
                    assert!(way.is_none_or(|way| close(way, runs, 1e-12)), "{count}");
                }
            }
        }
    }

    /// Three points with even gaps and no direction lie on one parabola.
    #[test]
    fn free_ends_leave_as_the_parabola_through_the_nearest_points() {
        let curve = Spline::open(&[[-1.0, 1.0], [0.0, 0.0], [1.0, 1.0]], [None, None]);
        for piece in curve.pieces() {
            let [a, b, c, d] = piece;
            let middle = scale(add(add(a, scale(add(b, c), 3.0)), d), 0.125);
            assert!(
                (middle[1] - middle[0] * middle[0]).abs() < 1e-12,
                "{middle:?}"
            );
        }
    }

    #[test]
    fn a_curve_in_two_halves_is_the_curve() {
        let [one, other] = Spline::even_halves(&NOSE, 3);
        smooth_through(&one, &NOSE[..4]);
        smooth_through(&other, &NOSE[3..]);
        let (before, after) = (
            ends(one.pieces()[2], 1.0)[1],
            ends(other.pieces()[0], 1.0)[0],
        );
        for (before, after) in before.into_iter().zip(after) {
            assert!(close(before, after, 1e-10), "{before:?}, {after:?}");
        }
    }

    #[test]
    fn a_curve_that_crosses_itself_says_where() {
        // A figure of eight, and a loop in an open curve.
        let eight = [[0.0, 0.0], [10.0, 10.0], [10.0, 0.0], [0.0, 10.0]];
        assert_eq!(Spline::closed(&eight).crosses_itself(), Some((0, 2)));
        let noose = [
            [0.0, 0.0],
            [20.0, 0.0],
            [20.0, 10.0],
            [10.0, 10.0],
            [10.0, -10.0],
        ];
        let curve = Spline::open(&noose, [None, None]);
        assert_eq!(curve.crosses_itself(), Some((0, 3)));
        assert_eq!(Spline::open(&NOSE, [None, None]).crosses_itself(), None);
    }

    #[test]
    fn a_request_holds_the_curve() {
        for curve in [Spline::closed(&NOSE), Spline::open(&NOSE, [None, None])] {
            assert_eq!(
                Spline::from_request(&curve.to_request()).as_ref(),
                Some(&curve)
            );
            let mut short = curve.to_request();
            short["poles_mm"].as_array_mut().unwrap().pop();
            assert_eq!(Spline::from_request(&short), None);
        }
        assert_eq!(Spline::from_request(&json!({})), None);
    }
}

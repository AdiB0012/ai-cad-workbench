//! The shapes of a sketch: rectangles, slots and regular polygons, by their
//! sizes (F-101; Appendix B, 4.2), and the outline of a round hole with a
//! roof (F-505). A wing's profile is one too, by its number and its chord.
//!
//! The file keeps a shape as one entity. The core draws it here as the lines
//! and arcs the worker builds, so nobody works out a corner or the middle of
//! an arc by hand (AD-04). The curves run counter-clockwise, seen against
//! the sketch's normal.
//!
//! Each side has a fixed name, so the faces swept from it keep theirs when a
//! size changes (F-106). A rectangle's and a slot's are those of a map with
//! the shape's own first axis pointing east: `south`, `east`, `north` and
//! `west`, and a rounded corner is `north_east` and so on. A polygon's are
//! `s1`, `s2` and so on, from its first corner. A wing has an `upper` and a
//! `lower` side, and `trailing` is its flat tail. The flat sides of a roof are
//! `left` and `right` of the way it points, and `flat` is the level one
//! between them; its round side has no name of its own.

use std::f64::consts::FRAC_1_SQRT_2;

use acw_rules::airfoil::{Naca4, STEPS};
use acw_rules::hole::ROOF_LEAN_DEG;

use crate::graph::RoofShape;
use crate::spline::Spline;

/// A point in the sketch's frame, in mm.
pub type P = [f64; 2];

/// How many sides a regular polygon may have.
pub const POLYGON_SIDES: std::ops::RangeInclusive<u32> = 3..=100;

/// A straight side shorter than this is left out (mm): the kernel draws no
/// such line (`MIN_MM` in `workers/acw_geometry/sketch.py`).
const MIN_MM: f64 = 1e-4;

/// How far a radius may pass the largest that fits and still be that one
/// (mm), so `width / 2` fits whatever the rounding: two sketch points this
/// close are one point (`JOIN_MM` in the worker).
const JOIN_MM: f64 = 1e-6;

/// The straight sides of a rectangle, and the sides of a slot.
pub const SIDES: [&str; 4] = ["south", "east", "north", "west"];

/// The round corners of a rectangle.
pub const CORNERS: [&str; 4] = ["south_east", "north_east", "north_west", "south_west"];

/// The leaning sides of a roof, looking the way it points with the frame's
/// normal up.
pub const ROOF_SIDES: [&str; 2] = ["left", "right"];

/// The level side of a flat roof, between the leaning ones.
pub const ROOF_FLAT: &str = "flat";

/// The sides of a wing. `upper` and `lower` are those of the published
/// profile, also when it lies upside down.
pub const WING_SIDES: [&str; 3] = ["upper", "lower", "trailing"];

/// One line, arc or smooth curve of a shape, run counter-clockwise.
#[derive(Debug, Clone, PartialEq)]
pub enum Curve {
    Line {
        from: P,
        to: P,
    },
    Arc {
        from: P,
        through: P,
        to: P,
    },
    /// A whole circle, which only a drawing has beside other curves.
    Circle {
        centre: P,
        d: f64,
    },
    Spline(Spline),
}

/// One side of a shape, by its name.
#[derive(Debug, Clone, PartialEq)]
pub struct Side {
    /// Empty for the round side of a circle with a roof, which keeps the
    /// name the circle has without one.
    pub name: String,
    pub curve: Curve,
}

/// Where a shape's middle lies and which way its own first axis points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    centre: P,
    /// The first axis of the shape, one long.
    east: P,
}

impl Place {
    /// A shape around `centre`, turned by `angle_deg` from the sketch's
    /// first axis toward its second.
    pub fn new(centre: P, angle_deg: f64) -> Self {
        Self {
            centre,
            east: direction(angle_deg),
        }
    }

    /// A shape in the middle between two points, its first axis from the
    /// first to the second, and how far apart they are (mm). `None` when they
    /// are one point: that gives no direction. Only operations that every
    /// system rounds alike work the direction out (NF-09, AD-14), and one
    /// along an axis of the sketch is exact.
    pub fn between(from: P, to: P) -> Option<(Self, f64)> {
        let [x, y] = [to[0] - from[0], to[1] - from[1]];
        let apart = (x * x + y * y).sqrt();
        (apart >= MIN_MM).then(|| {
            let centre = [(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0];
            let east = [kept(x / apart), kept(y / apart)];
            (Self { centre, east }, apart)
        })
    }

    /// A point of the shape's own frame in the sketch's.
    pub(crate) fn at(&self, [x, y]: P) -> P {
        let ([cx, cy], [cos, sin]) = (self.centre, self.east);
        [cx + (cos * x - sin * y), cy + (sin * x + cos * y)]
    }

    fn line(&self, name: &str, from: P, to: P) -> Side {
        Side {
            name: name.to_owned(),
            curve: Curve::Line {
                from: self.at(from),
                to: self.at(to),
            },
        }
    }

    /// The arc about `centre` from `from` to `to`, a quarter or a half turn
    /// whose middle lies `r` along the unit vector `toward`.
    fn arc(&self, name: &str, from: P, (centre, r, toward): (P, f64, P), to: P) -> Side {
        let middle = [centre[0] + r * toward[0], centre[1] + r * toward[1]];
        Side {
            name: name.to_owned(),
            curve: Curve::Arc {
                from: self.at(from),
                through: self.at(middle),
                to: self.at(to),
            },
        }
    }
}

/// The unit vector at `degrees` from the first axis. A quarter turn is
/// exact. Other turns keep 12 decimals: the last digits of a sine differ
/// between systems, and a part's version is a hash of these numbers (NF-09,
/// AD-14). A shape or a text stays true to form all the same, since one
/// vector turns all of it.
pub(crate) fn direction(degrees: f64) -> P {
    match degrees.rem_euclid(360.0) {
        0.0 => [1.0, 0.0],
        90.0 => [0.0, 1.0],
        180.0 => [-1.0, 0.0],
        270.0 => [0.0, -1.0],
        other => {
            let (sin, cos) = other.to_radians().sin_cos();
            [kept(cos), kept(sin)]
        }
    }
}

/// A coordinate of a unit vector, to 12 decimals.
fn kept(v: f64) -> f64 {
    (v * 1e12).round() / 1e12
}

/// A corner radius that does not fit its rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RadiusTooLarge {
    /// The largest that fits: half the shorter side.
    pub largest_mm: f64,
}

/// A rectangle, `length` along the shape's first axis and `width` across it,
/// with corners of `radius` when there is one. The largest radius that fits
/// takes up the two shorter sides, or all four of a square, and those sides
/// are then not there.
pub fn rect(
    place: Place,
    length: f64,
    width: f64,
    radius: Option<f64>,
) -> Result<Vec<Side>, RadiusTooLarge> {
    let (x, y) = (length / 2.0, width / 2.0);
    let largest_mm = x.min(y);
    let r = match radius {
        None => 0.0,
        Some(r) if r > largest_mm + JOIN_MM => return Err(RadiusTooLarge { largest_mm }),
        // What is left of a side is too short to draw: the corners take it.
        Some(r) if 2.0 * (largest_mm - r) < MIN_MM => largest_mm,
        Some(r) => r,
    };
    // How far a side runs from its middle to its round corner, and how far
    // the side beside it lies out. Where the first is too short to draw, the
    // two corners meet: the rectangle gives up that little, or it would not
    // close.
    let beside = |half: f64| {
        let straight = half - r;
        if radius.is_some() && 2.0 * straight < MIN_MM {
            (0.0, r)
        } else {
            (straight, half)
        }
    };
    // Where the round corners' centres lie, and the sides.
    let ((a, x), (b, y)) = (beside(x), beside(y));
    let k = FRAC_1_SQRT_2;
    let straight = [
        place.line("south", [-a, -y], [a, -y]),
        place.line("east", [x, -b], [x, b]),
        place.line("north", [a, y], [-a, y]),
        place.line("west", [-x, b], [-x, -b]),
    ];
    if radius.is_none() {
        return Ok(straight.into());
    }
    let round = [
        place.arc("south_east", [a, -y], ([a, -b], r, [k, -k]), [x, -b]),
        place.arc("north_east", [x, b], ([a, b], r, [k, k]), [a, y]),
        place.arc("north_west", [-a, y], ([-a, b], r, [-k, k]), [-x, b]),
        place.arc("south_west", [-x, -b], ([-a, -b], r, [-k, -k]), [-a, -y]),
    ];
    let left = [a, b, a, b].map(|half| half > 0.0);
    Ok(straight
        .into_iter()
        .zip(left)
        .zip(round)
        .flat_map(|((side, left), corner)| left.then_some(side).into_iter().chain([corner]))
        .collect())
}

/// A slot with round ends, `between` from the centre of one end to that of
/// the other along the shape's first axis, and `width` across it.
pub fn slot(place: Place, between: f64, width: f64) -> Vec<Side> {
    let (x, r) = (between / 2.0, width / 2.0);
    vec![
        place.line("south", [-x, -r], [x, -r]),
        place.arc("east", [x, -r], ([x, 0.0], r, [1.0, 0.0]), [x, r]),
        place.line("north", [x, r], [-x, r]),
        place.arc("west", [-x, r], ([-x, 0.0], r, [-1.0, 0.0]), [-x, -r]),
    ]
}

/// A circle of diameter `d` with a roof that points `toward_deg` from the
/// frame's first axis: the outline of a round hole that lies on its side and
/// prints without support (F-505). The round wall runs on, without a corner,
/// into two sides that lean [`ROOF_LEAN_DEG`] from the way the roof points.
/// They meet in an edge, or stop at a flat side level with the top the circle
/// had. Nothing of the circle is lost: the roof only adds room above it.
pub fn roofed(centre: P, d: f64, roof: RoofShape, toward_deg: f64) -> Vec<Side> {
    let r = d / 2.0;
    let [cos, sin] = direction(ROOF_LEAN_DEG);
    // The shape's own second axis points the way the roof does.
    let place = Place::new(centre, toward_deg - 90.0);
    let (left, right) = ([-r * cos, r * sin], [r * cos, r * sin]);
    let mut sides = vec![place.arc("", left, ([0.0, 0.0], r, [0.0, -1.0]), right)];
    match roof {
        RoofShape::Teardrop => {
            let edge = [0.0, r / sin];
            sides.push(place.line("right", right, edge));
            sides.push(place.line("left", edge, left));
        }
        RoofShape::Flat => {
            let half = r * (1.0 - sin) / cos;
            sides.push(place.line("right", right, [half, r]));
            sides.push(place.line(ROOF_FLAT, [half, r], [-half, r]));
            sides.push(place.line("left", [-half, r], left));
        }
    }
    sides
}

/// How wide a regular polygon is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Across {
    /// The diameter of the circle that touches every side. With an even
    /// number of sides, the distance between two that face each other.
    Flats(f64),
    /// The diameter of the circle through the corners.
    Corners(f64),
}

/// A regular polygon of `sides` sides, its first corner on the shape's own
/// first axis. Side `s1` starts there.
pub fn polygon(place: Place, sides: u32, across: Across) -> Vec<Side> {
    let step = 360.0 / f64::from(sides);
    let r = match across {
        Across::Flats(d) => d / 2.0 / direction(step / 2.0)[0],
        Across::Corners(d) => d / 2.0,
    };
    let corner = |i: u32| {
        // The last side ends on the first corner itself.
        let [cos, sin] = direction(f64::from(i % sides) * step);
        [r * cos, r * sin]
    };
    (0..sides)
        .map(|i| place.line(&format!("s{}", i + 1), corner(i), corner(i + 1)))
        .collect()
}

/// The profile of a wing `chord` long whose nose lies at the middle of
/// `place` and whose chord runs along the shape's first axis, with a tail
/// `tail` thick, or upside down when `flipped`. Its two sides are smooth
/// curves that meet at the nose without a kink.
pub fn wing(place: Place, profile: Naca4, chord: f64, tail: f64, flipped: bool) -> Vec<Side> {
    let mut outline = profile.outline(tail / chord);
    let mut names = ["upper", "lower"];
    if flipped {
        // Mirrored, the outline runs clockwise: turn it round.
        outline.reverse();
        names.reverse();
    }
    let up = if flipped { -chord } else { chord };
    let points: Vec<P> = outline
        .into_iter()
        .map(|[x, y]| place.at([x * chord, y * up]))
        .collect();
    let (first, last) = (points[0], points[points.len() - 1]);
    let halves = Spline::even_halves(&points, STEPS as usize);
    let sides = names.into_iter().zip(halves);
    let tail = Side {
        name: "trailing".into(),
        curve: Curve::Line {
            from: last,
            to: first,
        },
    };
    let side = |(name, half): (&str, Spline)| Side {
        name: name.to_owned(),
        curve: Curve::Spline(half),
    };
    sides.map(side).chain([tail]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: P, b: P) -> bool {
        (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9
    }

    fn ends(side: &Side) -> (P, P) {
        match &side.curve {
            Curve::Line { from, to } | Curve::Arc { from, to, .. } => (*from, *to),
            Curve::Circle { .. } => panic!("no shape has one"),
            Curve::Spline(spline) => (spline.poles[0], spline.poles[spline.poles.len() - 1]),
        }
    }

    fn names(sides: &[Side]) -> Vec<&str> {
        sides.iter().map(|s| s.name.as_str()).collect()
    }

    fn side<'a>(sides: &'a [Side], name: &str) -> &'a Side {
        sides.iter().find(|s| s.name == name).unwrap()
    }

    /// The sides follow each other, share their ends exactly, and close.
    fn closed(sides: &[Side]) {
        for (i, this) in sides.iter().enumerate() {
            let next = &sides[(i + 1) % sides.len()];
            let (end, start) = (ends(this).1, ends(next).0);
            assert!(close(end, start), "{this:?} then {next:?}");
        }
    }

    /// The area the sides bound, counter-clockwise positive: the corners'
    /// polygon and each arc's segment.
    fn area(sides: &[Side]) -> f64 {
        let cross = |a: P, b: P| a[0] * b[1] - a[1] * b[0];
        sides
            .iter()
            .map(|s| {
                let (a, b) = ends(s);
                let chord = cross(a, b) / 2.0;
                let Curve::Arc { through: m, .. } = s.curve else {
                    return chord;
                };
                let (h, w) = (
                    ((a[0] + b[0]) / 2.0 - m[0]).hypot((a[1] + b[1]) / 2.0 - m[1]),
                    (b[0] - a[0]).hypot(b[1] - a[1]),
                );
                let r = (h * h + w * w / 4.0) / (2.0 * h);
                let theta = 2.0 * (w / 2.0).atan2(r - h);
                chord + r * r / 2.0 * (theta - theta.sin())
            })
            .sum()
    }

    #[test]
    fn a_rectangle_runs_round_its_centre_from_the_south() {
        let sides = rect(Place::new([10.0, 5.0], 0.0), 60.0, 40.0, None).unwrap();
        assert_eq!(names(&sides), SIDES);
        closed(&sides);
        assert_eq!(
            side(&sides, "south").curve,
            Curve::Line {
                from: [-20.0, -15.0],
                to: [40.0, -15.0]
            }
        );
        assert_eq!(
            side(&sides, "east").curve,
            Curve::Line {
                from: [40.0, -15.0],
                to: [40.0, 25.0]
            }
        );
        assert!((area(&sides) - 2400.0).abs() < 1e-9);
    }

    #[test]
    fn round_corners_cut_the_sides_and_keep_their_names() {
        let sides = rect(Place::new([0.0, 0.0], 0.0), 60.0, 40.0, Some(5.0)).unwrap();
        assert_eq!(
            names(&sides),
            [
                "south",
                "south_east",
                "east",
                "north_east",
                "north",
                "north_west",
                "west",
                "south_west"
            ]
        );
        closed(&sides);
        assert_eq!(ends(side(&sides, "south")), ([-25.0, -20.0], [25.0, -20.0]));
        assert_eq!(ends(side(&sides, "west")), ([-30.0, 15.0], [-30.0, -15.0]));
        let Curve::Arc { from, through, to } = side(&sides, "north_east").curve else {
            panic!("a round corner is an arc")
        };
        assert_eq!((from, to), ([30.0, 15.0], [25.0, 20.0]));
        let off = 5.0 * FRAC_1_SQRT_2;
        assert!(close(through, [25.0 + off, 15.0 + off]));
        let want = 2400.0 - (4.0 - std::f64::consts::PI) * 25.0;
        assert!((area(&sides) - want).abs() < 1e-9);
    }

    #[test]
    fn the_largest_radius_takes_up_the_shorter_sides() {
        let place = Place::new([0.0, 0.0], 0.0);
        for r in [20.0, 20.0 + 1e-9, 20.0 - 1e-5] {
            let sides = rect(place, 60.0, 40.0, Some(r)).unwrap();
            assert_eq!(
                names(&sides),
                [
                    "south",
                    "south_east",
                    "north_east",
                    "north",
                    "north_west",
                    "south_west"
                ],
                "{r}"
            );
            closed(&sides);
        }
        // A square's corners then make a circle.
        let sides = rect(place, 40.0, 40.0, Some(20.0)).unwrap();
        assert_eq!(names(&sides), CORNERS);
        closed(&sides);
        assert!((area(&sides) - std::f64::consts::PI * 400.0).abs() < 1e-9);
        // The shorter side can be the length.
        let sides = rect(place, 30.0, 40.0, Some(15.0)).unwrap();
        assert!(names(&sides).contains(&"east") && !names(&sides).contains(&"south"));
        for r in [20.001, 25.0] {
            assert_eq!(
                rect(place, 60.0, 40.0, Some(r)),
                Err(RadiusTooLarge { largest_mm: 20.0 })
            );
        }
    }

    /// Sides that differ by less than the shortest line (PR 125 review): the
    /// longer pair is too short to draw as well, so its corners meet.
    #[test]
    fn a_rectangle_that_is_almost_a_square_closes_at_its_largest_radius() {
        for more in [1e-7, 1e-6, 5e-5, 9.9e-5] {
            for (length, width) in [(40.0, 40.0 + more), (40.0 + more, 40.0)] {
                let sides = rect(Place::new([3.0, 0.0], 30.0), length, width, Some(20.0)).unwrap();
                assert_eq!(names(&sides), CORNERS, "{more}");
                closed(&sides);
            }
        }
        let sides = rect(Place::new([0.0, 0.0], 0.0), 40.0, 40.001, Some(20.0)).unwrap();
        assert_eq!(sides.len(), 6);
        closed(&sides);
    }

    #[test]
    fn a_slot_is_as_long_as_its_centres_and_its_width() {
        let sides = slot(Place::new([0.0, 0.0], 0.0), 10.0, 4.0);
        assert_eq!(names(&sides), SIDES);
        closed(&sides);
        let Curve::Arc { through, .. } = side(&sides, "east").curve else {
            panic!("a slot's end is an arc")
        };
        assert_eq!(through, [7.0, 0.0]);
        assert!((area(&sides) - (40.0 + 4.0 * std::f64::consts::PI)).abs() < 1e-9);
    }

    #[test]
    fn a_quarter_turn_is_exact_and_any_turn_keeps_the_form() {
        let sides = slot(Place::new([1.0, 2.0], 90.0), 10.0, 4.0);
        assert_eq!(ends(side(&sides, "south")), ([3.0, -3.0], [3.0, 7.0]));
        assert_eq!(
            slot(Place::new([1.0, 2.0], -270.0), 10.0, 4.0),
            sides,
            "a turn counts round the circle"
        );
        for deg in [30.0, 45.0, 137.0, -12.5] {
            let sides = rect(Place::new([3.0, -4.0], deg), 60.0, 40.0, Some(5.0)).unwrap();
            closed(&sides);
            let want = 2400.0 - (4.0 - std::f64::consts::PI) * 25.0;
            assert!((area(&sides) - want).abs() < 1e-7, "{deg}");
        }
        // 45 degrees: the first axis points up and to the right.
        let sides = rect(Place::new([0.0, 0.0], 45.0), 20.0, 10.0, None).unwrap();
        let (from, to) = ends(side(&sides, "east"));
        let middle = [(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0];
        assert!(close(middle, [10.0 * FRAC_1_SQRT_2, 10.0 * FRAC_1_SQRT_2]));
    }

    /// ACW-208: a slot between two points is the one that its middle, its
    /// length and its turn give, with the same name on each side.
    #[test]
    fn a_slot_between_two_points_is_the_slot_with_that_length_and_turn() {
        for deg in [0.0, 17.0, 90.0, 135.0, 180.0, -19.653_824, 270.0] {
            let [cos, sin] = direction(deg);
            let (from, to) = ([3.0, -4.0], [3.0 + 74.0 * cos, -4.0 + 74.0 * sin]);
            let (place, apart) = Place::between(from, to).unwrap();
            assert!((apart - 74.0).abs() < 1e-9, "{deg}: {apart}");
            let sides = slot(place, apart, 6.0);
            closed(&sides);
            let middle = [3.0 + 37.0 * cos, -4.0 + 37.0 * sin];
            let given = slot(Place::new(middle, deg), 74.0, 6.0);
            assert_eq!(names(&sides), names(&given));
            for (a, b) in sides.iter().zip(&given) {
                let ((a, b), (c, d)) = (ends(a), ends(b));
                assert!(
                    close(a, c) && close(b, d),
                    "{deg}: {a:?} {b:?}, {c:?} {d:?}"
                );
            }
        }
    }

    #[test]
    fn a_slot_along_an_axis_ends_exactly_at_its_points() {
        let (place, apart) = Place::between([70.0, 25.0], [70.0, -5.0]).unwrap();
        let sides = slot(place, apart, 6.0);
        // It runs down, so its south, on the right hand, is on the left.
        assert_eq!(ends(side(&sides, "south")), ([67.0, 25.0], [67.0, -5.0]));
        let Curve::Arc { through, .. } = side(&sides, "east").curve else {
            panic!("a slot's end is an arc")
        };
        assert_eq!(through, [70.0, -8.0]);
        for to in [[1.0, 2.0], [1.0 + 1e-9, 2.0]] {
            assert_eq!(Place::between([1.0, 2.0], to), None);
        }
    }

    #[test]
    fn a_polygon_starts_at_its_corner_on_the_first_axis() {
        let sides = polygon(Place::new([0.0, 0.0], 0.0), 6, Across::Flats(10.0));
        assert_eq!(names(&sides), ["s1", "s2", "s3", "s4", "s5", "s6"]);
        closed(&sides);
        let (first, second) = ends(&sides[0]);
        let r = 10.0 / 3f64.sqrt();
        assert!(close(first, [r, 0.0]) && close(second, [r / 2.0, 5.0]));
        // Two flats lie along the first axis, as a nut's do.
        let (from, to) = ends(&sides[1]);
        assert!((from[1] - 5.0).abs() < 1e-9 && (to[1] - 5.0).abs() < 1e-9);

        let sides = polygon(Place::new([1.0, 1.0], 45.0), 4, Across::Corners(10.0));
        closed(&sides);
        assert!((area(&sides) - 50.0).abs() < 1e-9);
        // An odd number of sides: the circle inside a triangle.
        let sides = polygon(Place::new([0.0, 0.0], 90.0), 3, Across::Flats(2.0));
        closed(&sides);
        assert!((area(&sides) - 3.0 * 3f64.sqrt()).abs() < 1e-9);
        assert!(close(ends(&sides[0]).0, [0.0, 2.0]));
    }

    /// F-505: a hole keeps its size, and its roof leans 45 degrees.
    #[test]
    fn a_roof_only_adds_room_above_the_circle() {
        let r = 6.5;
        let circle = std::f64::consts::PI * r * r;
        let sides = roofed([1.0, 2.0], 13.0, RoofShape::Teardrop, 90.0);
        assert_eq!(names(&sides), ["", "right", "left"]);
        closed(&sides);
        // The round side is three quarters of the circle, about its centre.
        let Curve::Arc { from, through, to } = sides[0].curve else {
            panic!("the round side is an arc")
        };
        let k = r * FRAC_1_SQRT_2;
        assert!(close(from, [1.0 - k, 2.0 + k]) && close(to, [1.0 + k, 2.0 + k]));
        assert!(close(through, [1.0, 2.0 - r]));
        // The edge stands r times the root of two over the centre.
        assert!(close(ends(&sides[1]).1, [1.0, 2.0 + r * 2f64.sqrt()]));
        // Two triangles over the tangent points, less a quarter of the
        // circle that was there.
        assert!((area(&sides) - (0.75 * circle + r * r)).abs() < 1e-8);

        let sides = roofed([1.0, 2.0], 13.0, RoofShape::Flat, 90.0);
        assert_eq!(names(&sides), ["", "right", "flat", "left"]);
        closed(&sides);
        // The flat side is level with the circle's top, 0.83 r wide.
        let (from, to) = ends(side(&sides, "flat"));
        let half = r * (2f64.sqrt() - 1.0);
        assert!(close(from, [1.0 + half, 8.5]) && close(to, [1.0 - half, 8.5]));
        assert!(area(&sides) > circle);
    }

    #[test]
    fn a_roof_points_where_it_is_told() {
        let edge = |toward| ends(&roofed([0.0, 0.0], 2.0, RoofShape::Teardrop, toward)[1]).1;
        let far = 2f64.sqrt();
        assert!(close(edge(0.0), [far, 0.0]));
        assert!(close(edge(180.0), [-far, 0.0]));
        assert!(close(edge(-90.0), [0.0, -far]));
        assert!(close(edge(45.0), [1.0, 1.0]));
        // Left and right are those of somebody who looks that way.
        let sides = roofed([0.0, 0.0], 2.0, RoofShape::Teardrop, 0.0);
        let (_, foot) = ends(side(&sides, "left"));
        assert!(foot[1] > 0.0);
    }
}

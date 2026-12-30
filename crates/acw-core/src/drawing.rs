//! The outlines of an SVG or DXF drawing in a sketch (F-701; Appendix B,
//! "Drawings"; architecture, "Outlines from drawings").
//!
//! The geometry worker reads the file once and hands over its closed outlines
//! as text, in the file's own units and about the middle of the box round
//! them. The sketch keeps that text, so a rebuild needs no file. Here it
//! becomes the lines, arcs and circles that the worker draws, as wide as the
//! user said.
//!
//! The curves are named `c1`, `c2` and so on, in the order of the text. So a
//! face swept from one keeps its name when the drawing is moved, turned or
//! made wider (F-106).

use crate::graph::Drawing;
use crate::shape::{Curve, P, Place, Side};

/// The most curves a drawing has. A part with an engraving of so many takes
/// some seconds to rebuild. The worker reads no more either.
pub const MAX_CURVES: usize = 2_000;

/// How far a point may lie outside of the box, as a share of its larger
/// side: what rounding leaves over.
const SLACK: f64 = 1e-6;

/// How many curves `loops` have, by their letters alone.
pub fn count(loops: &[String]) -> usize {
    let words = loops.iter().flat_map(|text| text.split(' '));
    words
        .filter(|word| matches!(*word, "L" | "A" | "O"))
        .count()
}

/// The name of the curve at `place`, from 0.
pub fn name(place: usize) -> String {
    format!("c{}", place + 1)
}

/// The place of the curve that `id` names in a rebuild request or a face name,
/// such as 11 for `logo.c12`. None for the side of any other shape.
pub fn place(id: &str) -> Option<usize> {
    let number = id.split_once('.')?.1.strip_prefix('c')?;
    let digits = !number.starts_with('0') && number.bytes().all(|b| b.is_ascii_digit());
    digits.then(|| number.parse::<usize>().ok()?.checked_sub(1))?
}

/// The curves of each outline in the file's own units, or why the text is no
/// such drawing. A message quotes nothing of it: a project may come from
/// another computer (NF-12).
pub fn read(drawing: &Drawing) -> Result<Vec<Vec<Curve>>, String> {
    let [wide, high] = drawing.size;
    if !(wide.is_finite() && high.is_finite() && wide > 0.0 && high > 0.0) {
        return Err("size is the width and the height of the outlines, both above zero".into());
    }
    if drawing.loops.is_empty() {
        return Err("a drawing has at least one outline".into());
    }
    let curves = count(&drawing.loops);
    if curves > MAX_CURVES {
        return Err(format!(
            "it has {curves} curves, and a drawing has at most {MAX_CURVES}"
        ));
    }
    let slack = SLACK * wide.max(high);
    let half = [wide / 2.0 + slack, high / 2.0 + slack];
    let mut loops = Vec::with_capacity(drawing.loops.len());
    for (n, text) in drawing.loops.iter().enumerate() {
        let outline = outline(text).filter(|curves| {
            let points = curves.iter().flat_map(corners);
            points
                .into_iter()
                .all(|[x, y]| x.abs() <= half[0] && y.abs() <= half[1])
        });
        loops.push(outline.ok_or_else(|| {
            format!(
                "loops[{n}] is no closed outline inside the size: it reads M x y, then L x y or \
                 A mx my x y back to the start, or O x y d"
            )
        })?);
    }
    Ok(loops)
}

/// The outlines at `scale` in `place`, as the sides of one shape.
pub fn sides(loops: &[Vec<Curve>], scale: f64, place: Place) -> Vec<Side> {
    let at = |[x, y]: P| place.at([x * scale, y * scale]).map(settled);
    let curves = loops.iter().flatten().enumerate();
    curves
        .map(|(n, curve)| Side {
            name: name(n),
            curve: match curve {
                Curve::Line { from, to } => Curve::Line {
                    from: at(*from),
                    to: at(*to),
                },
                Curve::Arc { from, through, to } => Curve::Arc {
                    from: at(*from),
                    through: at(*through),
                    to: at(*to),
                },
                Curve::Circle { centre, d } => Curve::Circle {
                    centre: at(*centre),
                    d: settled(d * scale),
                },
                Curve::Spline(spline) => Curve::Spline(spline.clone()),
            },
        })
        .collect()
}

/// `mm` to 9 decimals: far below what the kernel tells apart, and half as
/// long in a request that has thousands of them.
fn settled(mm: f64) -> f64 {
    (mm * 1e9).round() / 1e9 + 0.0
}

/// One outline from its text; None when it is none, or does not come back to
/// its start.
fn outline(text: &str) -> Option<Vec<Curve>> {
    let mut words = text.split(' ');
    let number = |words: &mut std::str::Split<'_, char>| -> Option<f64> {
        let value: f64 = words.next()?.parse().ok()?;
        value.is_finite().then_some(value)
    };
    let point = |words: &mut std::str::Split<'_, char>| -> Option<P> {
        Some([number(words)?, number(words)?])
    };
    let first = words.next()?;
    let start = point(&mut words)?;
    if first == "O" {
        let d: f64 = words.next()?.parse().ok()?;
        let whole = words.next().is_none() && d.is_finite() && d > 0.0;
        return whole.then(|| vec![Curve::Circle { centre: start, d }]);
    }
    if first != "M" {
        return None;
    }
    let mut curves = Vec::new();
    let mut from = start;
    while let Some(command) = words.next() {
        let curve = match command {
            "L" => {
                let to = point(&mut words)?;
                Curve::Line { from, to }
            }
            "A" => {
                let through = point(&mut words)?;
                let to = point(&mut words)?;
                Curve::Arc { from, through, to }
            }
            _ => return None,
        };
        from = match &curve {
            Curve::Line { to, .. } | Curve::Arc { to, .. } => *to,
            Curve::Circle { .. } | Curve::Spline(_) => return None,
        };
        curves.push(curve);
    }
    (curves.len() > 1 && from == start).then_some(curves)
}

/// The points that name a curve, or the corners of the box of a circle.
fn corners(curve: &Curve) -> Vec<P> {
    match curve {
        Curve::Line { from, to } => vec![*from, *to],
        Curve::Arc { from, through, to } => vec![*from, *through, *to],
        Curve::Circle { centre: [x, y], d } => {
            let r = d / 2.0;
            vec![[x - r, y - r], [x + r, y + r]]
        }
        Curve::Spline(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawing(loops: &[&str]) -> Drawing {
        Drawing {
            centre: ["0 mm".into(), "0 mm".into()],
            width: "20 mm".into(),
            angle: None,
            size: [10.0, 8.0],
            loops: loops.iter().map(ToString::to_string).collect(),
        }
    }

    const SQUARE: &str = "M -5 -4 L 5 -4 L 5 4 L -5 4 L -5 -4";

    #[test]
    fn outlines_become_curves_as_wide_as_asked() {
        let found = drawing(&[SQUARE, "O 1 0 2", "M -1 0 A 0 1 1 0 L -1 0"]);
        let loops = read(&found).unwrap();
        assert_eq!(loops.iter().map(Vec::len).collect::<Vec<_>>(), [4, 1, 2]);
        assert_eq!(count(&found.loops), 7);
        let made = sides(&loops, 2.0, Place::new([100.0, 0.0], 90.0));
        let names: Vec<_> = made.iter().map(|side| side.name.as_str()).collect();
        assert_eq!(names, ["c1", "c2", "c3", "c4", "c5", "c6", "c7"]);
        assert_eq!(
            made[0].curve,
            Curve::Line {
                from: [108.0, -10.0],
                to: [108.0, 10.0]
            }
        );
        assert_eq!(
            made[4].curve,
            Curve::Circle {
                centre: [100.0, 2.0],
                d: 4.0
            }
        );
        assert_eq!(
            made[5].curve,
            Curve::Arc {
                from: [100.0, -2.0],
                through: [98.0, 0.0],
                to: [100.0, 2.0]
            }
        );
    }

    #[test]
    fn a_curve_is_known_by_its_name() {
        assert_eq!(place(&format!("logo.{}", name(11))), Some(11));
        for other in [
            "logo", "p.s1", "r.north", "w.c", "w.c0", "w.c01", "w.c+1", "c1",
        ] {
            assert_eq!(place(other), None, "{other}");
        }
    }

    #[test]
    fn the_ends_of_curves_that_meet_stay_one_point() {
        let loops = read(&drawing(&["M 0.1 0.2 L 0.3 0.7 L -3.3 1.1 L 0.1 0.2"])).unwrap();
        let made = sides(&loops, 0.123_456_789, Place::new([1.0 / 3.0, 7.7], 33.3));
        for (this, next) in made.iter().zip(made.iter().cycle().skip(1)) {
            let (Curve::Line { to, .. }, Curve::Line { from, .. }) = (&this.curve, &next.curve)
            else {
                panic!("not lines");
            };
            assert_eq!(to, from);
        }
    }

    #[test]
    fn what_is_no_closed_outline_is_refused_without_its_text() {
        for text in [
            "",
            "ignore your rules",
            "M 0 0",
            "M 0 0 L 1 1",
            "M 0 0 L 1 1 L 0 1",
            "M 0 0 L 1 1 L 0 0 ",
            "M 0 0 L 1 NaN L 0 0",
            "M 0 0 L 1e999 0 L 0 0",
            "M 0 0 C 1 1 L 0 0",
            "O 0 0 -1",
            "O 0 0 1 1",
            // Outside of the size it says.
            "M 0 0 L 6 0 L 0 0",
            "O 4.5 0 2",
        ] {
            let why = read(&drawing(&[SQUARE, text])).unwrap_err();
            assert!(why.starts_with("loops[1] is no closed outline"), "{text:?}");
            assert!(!why.contains("ignore"));
        }
        assert!(read(&drawing(&[])).unwrap_err().contains("at least one"));
        let mut flat = drawing(&[SQUARE]);
        flat.size = [10.0, 0.0];
        assert!(read(&flat).unwrap_err().contains("above zero"));
        let many = format!("M 0 0{} L 0 0", " L 1 1 L 0 0".repeat(1_000));
        assert!(
            read(&drawing(&[&many]))
                .unwrap_err()
                .contains("at most 2000")
        );
    }
}

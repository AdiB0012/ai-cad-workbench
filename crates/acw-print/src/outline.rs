//! A part as it lies, seen from above: how much room it takes on the plate
//! when it is turned about Z (F-802; architecture, "Checks and targets").
//!
//! A long, narrow part fits a square plate on the slant that it fits neither
//! along X nor along Y. What counts then is how far the part itself reaches,
//! since the corners of its box may hold nothing. So an [`Outline`] knows
//! beside the box how far the part reaches in each whole degree, where the
//! geometry worker measured it. Of a part it did not measure, the corners of
//! the box count, which never reach less.
//!
//! A turn is in whole degrees, counter-clockwise from above, from the way the
//! part lies on a plate of its own (F-506).

use std::f64::consts::SQRT_2;
use std::sync::Arc;

/// The directions a reach is measured in: one for each whole degree.
pub const WAYS: usize = 360;

/// Opposite reaches may fall short of each other by this much, in mm: the
/// worker rounds them.
const ROUNDING_MM: f64 = 1e-3;

/// A part from above, as it lies.
#[derive(Debug, Clone, PartialEq)]
pub struct Outline {
    min_mm: [f64; 2],
    max_mm: [f64; 2],
    /// How far the part reaches from the origin along 0, 1, 2, ... 359
    /// degrees.
    reach_mm: Option<Arc<[f64]>>,
}

/// An [`Outline`] turned about Z.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Turned {
    /// The box around it, along X and Y.
    pub size_mm: [f64; 2],
    /// The middle of that box, where the origin stayed in its place.
    pub middle_mm: [f64; 2],
    /// How much of the box's corners holds nothing ([`crate::packing::Piece`]).
    pub cut_mm: [f64; 4],
}

impl Outline {
    /// A part of which the box is known.
    pub fn of_box(min_mm: [f64; 2], max_mm: [f64; 2]) -> Self {
        Self {
            min_mm,
            max_mm,
            reach_mm: None,
        }
    }

    /// The same part, with how far it reaches from the origin in each whole
    /// degree, counter-clockwise from +X. Numbers that no part has are left
    /// out, and the box counts.
    #[must_use]
    pub fn reaching(mut self, reach_mm: &[f64]) -> Self {
        let sound = reach_mm.len() == WAYS
            && reach_mm.iter().all(|r| r.is_finite())
            && (0..WAYS / 2).all(|i| reach_mm[i] + reach_mm[i + WAYS / 2] >= -ROUNDING_MM);
        self.reach_mm = sound.then(|| reach_mm.into());
        self
    }

    /// The part's box along X and Y as it lies.
    pub fn size_mm(&self) -> [f64; 2] {
        [0, 1].map(|i| self.max_mm[i] - self.min_mm[i])
    }

    /// How far the part reaches from the origin along `deg` degrees.
    fn reach(&self, deg: usize) -> f64 {
        let deg = deg % WAYS;
        match &self.reach_mm {
            Some(reach) => reach[deg],
            None => self.box_reach(deg),
        }
    }

    /// The same of its box.
    fn box_reach(&self, deg: usize) -> f64 {
        let (sin, cos) = sin_cos(deg);
        let most = |way: f64, i: usize| (way * self.min_mm[i]).max(way * self.max_mm[i]);
        most(cos, 0) + most(sin, 1)
    }

    /// The part turned by `turn_deg`.
    pub fn turned(&self, turn_deg: u16) -> Turned {
        let turn = usize::from(turn_deg) % WAYS;
        // What points along `way` now pointed along `way - turn` before.
        let reach = |way: usize| self.reach(way + WAYS - turn);
        // A quarter turn keeps the box, which the kernel knows to the last
        // digit, while a reach is measured on a mesh.
        let straight = turn.is_multiple_of(90);
        let side = |way: usize| {
            if straight {
                self.box_reach((way + WAYS - turn) % WAYS)
            } else {
                reach(way)
            }
        };
        let [right, back, left, front] = [0, 90, 180, 270].map(side);
        // How far the box's corner lies past the part, along the diagonal:
        // as a length along X and Y together.
        let cut =
            |way: usize, across: f64, along: f64| (across + along - SQRT_2 * reach(way)).max(0.0);
        Turned {
            size_mm: [right + left, back + front],
            middle_mm: [(right - left) / 2.0, (back - front) / 2.0],
            cut_mm: [
                cut(225, left, front),
                cut(315, right, front),
                cut(135, left, back),
                cut(45, right, back),
            ],
        }
    }
}

/// The sine and the cosine of whole degrees: exact along the axes.
fn sin_cos(deg: usize) -> (f64, f64) {
    match deg % WAYS {
        0 => (0.0, 1.0),
        90 => (1.0, 0.0),
        180 => (0.0, -1.0),
        270 => (-1.0, 0.0),
        other => (other as f64).to_radians().sin_cos(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far `points` reach in each whole degree, as the worker says it.
    fn reach(points: &[[f64; 2]]) -> Vec<f64> {
        (0..WAYS)
            .map(|deg| {
                let (sin, cos) = sin_cos(deg);
                let along = points.iter().map(|[x, y]| x * cos + y * sin);
                along.fold(f64::MIN, f64::max)
            })
            .collect()
    }

    fn close(a: &[f64], b: &[f64]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6)
    }

    #[test]
    fn a_quarter_turn_changes_the_sides_over() {
        let bar = Outline::of_box([10.0, -5.0], [110.0, 15.0]);
        let as_it_lies = bar.turned(0);
        assert_eq!(as_it_lies.size_mm, [100.0, 20.0]);
        assert_eq!(as_it_lies.middle_mm, [60.0, 5.0]);
        assert!(close(&as_it_lies.cut_mm, &[0.0; 4]));
        let across = bar.turned(90);
        assert_eq!(across.size_mm, [20.0, 100.0]);
        // (60, 5) turned a quarter turn about the origin.
        assert_eq!(across.middle_mm, [-5.0, 60.0]);
        assert_eq!(bar.turned(180).middle_mm, [-60.0, -5.0]);
        assert_eq!(bar.turned(270).middle_mm, [5.0, -60.0]);
    }

    #[test]
    fn on_the_slant_a_bar_leaves_two_corners_of_its_box_free() {
        // 100 x 20 mm at 45 degrees: 120 / sqrt(2) each way.
        let bar = Outline::of_box([0.0, 0.0], [100.0, 20.0]).turned(45);
        let side = 120.0 / SQRT_2;
        assert!(close(&bar.size_mm, &[side, side]), "{bar:?}");
        // It runs from the front left to the back right, where its own ends
        // cut the corner: 20 / sqrt(2) along each side.
        let (ends, sides) = (20.0 * SQRT_2 / 2.0, 100.0 * SQRT_2 / 2.0);
        assert!(close(&bar.cut_mm, &[ends, sides, sides, ends]), "{bar:?}");
        // The other way round it leaves the other two.
        let other = Outline::of_box([0.0, 0.0], [100.0, 20.0]).turned(135);
        assert!(
            close(&other.cut_mm, &[sides, ends, ends, sides]),
            "{other:?}"
        );
    }

    #[test]
    fn a_reach_counts_in_place_of_the_box() {
        // A bow, narrow at both ends: a rhombus of 100 x 20 mm.
        let points = [[0.0, 10.0], [50.0, 0.0], [100.0, 10.0], [50.0, 20.0]];
        let measured = Outline::of_box([0.0, 0.0], [100.0, 20.0]).reaching(&reach(&points));
        let turned = measured.turned(45);
        let side = 100.0 / SQRT_2;
        assert!(close(&turned.size_mm, &[side, side]), "{turned:?}");
        // Its middle stays the middle of what is there.
        let (x, y) = (50.0, 10.0);
        let there = [(x - y) / SQRT_2, (x + y) / SQRT_2];
        assert!(close(&turned.middle_mm, &there), "{turned:?}");
        // Straight, its box is the kernel's own, and its corners are free.
        let straight = measured.turned(0);
        assert_eq!(straight.size_mm, [100.0, 20.0]);
        assert!(close(&straight.cut_mm, &[10.0; 4]), "{straight:?}");
        // Every turn of the part takes no more room than its box does.
        let boxed = Outline::of_box([0.0, 0.0], [100.0, 20.0]);
        for turn in 0..360 {
            let (part, whole) = (measured.turned(turn), boxed.turned(turn));
            for i in [0, 1] {
                assert!(part.size_mm[i] <= whole.size_mm[i] + 1e-9, "{turn}");
            }
        }
    }

    #[test]
    fn numbers_no_part_has_leave_the_box() {
        let boxed = Outline::of_box([0.0, 0.0], [100.0, 20.0]);
        for reach in [vec![1.0; 12], vec![f64::NAN; WAYS], vec![-1.0; WAYS]] {
            assert_eq!(boxed.clone().reaching(&reach), boxed);
        }
    }
}

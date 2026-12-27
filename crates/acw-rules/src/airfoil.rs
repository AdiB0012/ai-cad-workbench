//! Wing profiles by their NACA number (F-101): from the four digits to the
//! points a smooth outline runs through.
//!
//! The digits of a NACA four-digit profile are three shares of its chord,
//! the straight line from its nose to its tail: the first digit is how far
//! its middle line bows out, in percent; the second where it bows out most,
//! in tenths; and the last two how thick the profile is, in percent. The
//! formulas are those of NASA:
//!
//! - half the thickness at `x`: `5 t (0.2969 √x − 0.1260 x − 0.3516 x² +
//!   0.2843 x³ − 0.1015 x⁴)`, laid off square to the middle line;
//! - the middle line: `m / p² (2 p x − x²)` up to its highest point, and
//!   `m / (1 − p)² (1 − 2 p + 2 p x − x²)` behind it.
//!
//! **The tail** of the published profile is 2.1 % as thick as the profile,
//! which no nozzle prints: 0.1 mm on a wing 45 mm long. A thicker one
//! changes the last of the five terms and nothing else, so the profile keeps
//! its nose and, near enough, its greatest thickness, and grows toward the
//! tail ([`Naca4::outline`]).
//!
//! Sources:
//!
//! - C. L. Ladson, C. W. Brooks, A. S. Hill, D. W. Sproles, "Computer Program
//!   To Obtain Ordinates for NACA Airfoils", NASA Technical Memorandum 4741,
//!   1996, on the four-digit series
//!   (<https://ntrs.nasa.gov/citations/19970008124>, read 2026-12-27).
//! - I. H. Abbott, A. E. von Doenhoff, L. S. Stivers, "Summary of Airfoil
//!   Data", NACA Report 824, 1945, whose tables the tests hold the outline
//!   against (<https://ntrs.nasa.gov/citations/19930090976>, read
//!   2026-12-27).

use std::f64::consts::FRAC_PI_2;

/// A point of a profile, in shares of its chord: the nose at 0, the tail at
/// 1 on the first axis.
pub type P = [f64; 2];

/// The terms of half the thickness, for `√x`, `x`, `x²`, `x³` and `x⁴`.
const TERMS: [f64; 5] = [0.2969, -0.1260, -0.3516, 0.2843, -0.1015];

/// How many points lie on each side, from the nose to the tail. A smooth
/// curve through them is within 0.0001 of the chord of the usual profiles,
/// 5 µm on a wing 45 mm long.
pub const STEPS: u32 = 32;

/// The thickest tail a profile takes, as a share of its own thickness. With
/// a thicker one the back of the profile would bulge.
pub const THICKEST_TAIL: f64 = 0.5;

/// A NACA four-digit profile, in shares of its chord.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Naca4 {
    /// How far the middle line bows out.
    camber: f64,
    /// Where it bows out most.
    camber_at: f64,
    /// The greatest thickness.
    thickness: f64,
}

/// Why four digits name no profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoProfile {
    /// It is not four digits.
    NotFourDigits,
    /// The last two digits are 00.
    NoThickness,
    /// Only one of the first two digits is 0.
    HalfACamber,
}

impl std::fmt::Display for NoProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotFourDigits => "a NACA four-digit profile has four digits, such as 2412",
            Self::NoThickness => {
                "its last two digits are the thickness in percent of the chord, and 00 is none"
            }
            Self::HalfACamber => {
                "its first digit is how far the profile bows out and its second where, so both \
                 are 0, as in 0012, or neither is"
            }
        })
    }
}

impl std::error::Error for NoProfile {}

impl Naca4 {
    /// The profile of a NACA number such as `6412`.
    pub fn of(digits: &str) -> Result<Self, NoProfile> {
        let digits: Option<Vec<u32>> = digits.chars().map(|c| c.to_digit(10)).collect();
        let Some(&[m, p, t1, t2]) = digits.as_deref() else {
            return Err(NoProfile::NotFourDigits);
        };
        let thickness = 10 * t1 + t2;
        if thickness == 0 {
            return Err(NoProfile::NoThickness);
        }
        if (m == 0) != (p == 0) {
            return Err(NoProfile::HalfACamber);
        }
        Ok(Self {
            camber: f64::from(m) / 100.0,
            camber_at: f64::from(p) / 10.0,
            thickness: f64::from(thickness) / 100.0,
        })
    }

    /// The greatest thickness, as a share of the chord.
    pub fn thickness(&self) -> f64 {
        self.thickness
    }

    /// How thick the tail of the published profile is, as a share of the
    /// chord.
    pub fn tail(&self) -> f64 {
        10.0 * self.thickness * TERMS.iter().sum::<f64>()
    }

    /// The thickest tail it takes, as a share of the chord.
    pub fn thickest_tail(&self) -> f64 {
        self.thickness * THICKEST_TAIL
    }

    /// Half the thickness at `x` with a tail `tail` thick.
    fn half(&self, x: f64, tail: f64) -> f64 {
        let [a, b, c, d, e] = TERMS;
        let e = e + (tail - self.tail()) / (10.0 * self.thickness);
        5.0 * self.thickness * (a * x.sqrt() + x * (b + x * (c + x * (d + x * e))))
    }

    /// The middle line at `x`: its height and its slope.
    fn middle(&self, x: f64) -> (f64, f64) {
        let (m, p) = (self.camber, self.camber_at);
        if m == 0.0 {
            return (0.0, 0.0);
        }
        let (k, foot) = if x < p {
            (m / (p * p), 0.0)
        } else {
            (m / ((1.0 - p) * (1.0 - p)), 1.0 - 2.0 * p)
        };
        (k * (foot + x * (2.0 * p - x)), 2.0 * k * (p - x))
    }

    /// The upper and the lower point at `x`.
    fn at(&self, x: f64, tail: f64) -> [P; 2] {
        let (half, (y, slope)) = (self.half(x, tail), self.middle(x));
        // One long, square to the middle line, by operations that every
        // system rounds alike (NF-09).
        let cos = 1.0 / (1.0 + slope * slope).sqrt();
        let (dx, dy) = (half * slope * cos, half * cos);
        [[x - dx, y + dy], [x + dx, y - dy]]
    }

    /// The outline with a tail `tail` thick, as [`STEPS`] and one more points
    /// of each side: the upper side from the tail to the nose, then the lower
    /// one back, the nose once.
    ///
    /// The points lie as a smooth curve needs them, close together at the
    /// nose. Their places along the chord follow a cosine with an even step,
    /// so a curve that takes one unit from each to the next runs round the
    /// nose, where the outline stands upright, at an even speed.
    pub fn outline(&self, tail: f64) -> Vec<P> {
        let (mut upper, mut lower) = (Vec::new(), Vec::new());
        for i in 0..=STEPS {
            let turn = FRAC_PI_2 * f64::from(i) / f64::from(STEPS);
            // The last digits of a cosine differ between systems (AD-14).
            let x = match i {
                STEPS => 1.0,
                _ => 1.0 - (turn.cos() * 1e12).round() / 1e12,
            };
            let [above, below] = self.at(x, tail);
            upper.push(above);
            lower.push(below);
        }
        upper.reverse();
        upper.extend(&lower[1..]);
        upper
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The published upper and lower side at `x`, in percent of the chord,
    /// read from the exact curve: each side's own point over `x`, not the
    /// middle line's.
    fn sides(code: &str, percent: f64) -> [f64; 2] {
        let profile = Naca4::of(code).unwrap();
        let at = |side: usize| {
            let (mut low, mut high) = (0.0, 1.0);
            for _ in 0..60 {
                let middle = (low + high) / 2.0;
                if profile.at(middle, profile.tail())[side][0] * 100.0 < percent {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            profile.at(low, profile.tail())[side][1] * 100.0
        };
        [at(0), at(1)]
    }

    /// NACA Report 824, the table of the NACA 2412, in percent of the chord.
    #[test]
    fn the_2412_has_its_published_sides() {
        let table = [
            (1.25, 2.15, -1.65),
            (2.5, 2.99, -2.27),
            (5.0, 4.13, -3.01),
            (7.5, 4.96, -3.46),
            (10.0, 5.63, -3.75),
            (15.0, 6.61, -4.10),
            (20.0, 7.26, -4.23),
            (25.0, 7.67, -4.22),
            (30.0, 7.88, -4.12),
            (40.0, 7.80, -3.80),
            (50.0, 7.24, -3.34),
            (60.0, 6.36, -2.76),
            (70.0, 5.18, -2.14),
            (80.0, 3.75, -1.50),
            (90.0, 2.08, -0.82),
            (95.0, 1.14, -0.48),
        ];
        for (x, upper, lower) in table {
            let [above, below] = sides("2412", x);
            // Worked out by hand in its day: two in the last digit.
            assert!((above - upper).abs() < 0.021, "{x}: {above}, {upper}");
            assert!((below - lower).abs() < 0.021, "{x}: {below}, {lower}");
        }
    }

    /// NACA Report 824, the table of the NACA 0012, in percent of the chord.
    #[test]
    fn the_0012_has_its_published_thickness() {
        let table = [
            (1.25, 1.894),
            (2.5, 2.615),
            (5.0, 3.555),
            (7.5, 4.200),
            (10.0, 4.683),
            (15.0, 5.345),
            (20.0, 5.737),
            (25.0, 5.941),
            (30.0, 6.002),
            (40.0, 5.803),
            (50.0, 5.294),
            (60.0, 4.563),
            (70.0, 3.664),
            (80.0, 2.623),
            (90.0, 1.448),
            (95.0, 0.807),
            (100.0, 0.126),
        ];
        for (x, half) in table {
            let [above, below] = sides("0012", x);
            assert!((above - half).abs() < 0.0011, "{x}: {above}, {half}");
            assert_eq!(above, -below);
        }
        assert!((Naca4::of("0012").unwrap().tail() - 0.00252).abs() < 1e-12);
    }

    /// The nose's radius is 1.1019 t² (NACA Report 824, section on the
    /// four-digit series): 1.58 % for a profile 12 % thick.
    #[test]
    fn the_nose_is_as_round_as_published() {
        let profile = Naca4::of("0012").unwrap();
        let x = 1e-6;
        let half = profile.half(x, profile.tail());
        assert!((half * half / (2.0 * x) * 100.0 - 1.58).abs() < 0.01);
    }

    #[test]
    fn a_thicker_tail_keeps_the_nose_and_the_thickness() {
        for code in ["6412", "2408", "0021"] {
            let profile = Naca4::of(code).unwrap();
            let t = profile.thickness();
            for tail in [profile.tail(), t / 4.0, profile.thickest_tail()] {
                let outline = profile.outline(tail);
                let (first, last) = (outline[0], outline[outline.len() - 1]);
                let apart = (first[0] - last[0]).hypot(first[1] - last[1]);
                assert!((apart - tail).abs() < 1e-12, "{code}: {apart}, {tail}");
                let thickest = (0..=1000)
                    .map(|i| 2.0 * profile.half(f64::from(i) / 1000.0, tail))
                    .fold(0.0, f64::max);
                assert!((thickest / t - 1.0).abs() < 0.09, "{code}: {thickest}");
                assert!(profile.half(0.01, tail) / profile.half(0.01, 0.0) - 1.0 < 1e-6);
                // It gets thinner all the way behind its thickest place.
                let back: Vec<f64> = (50..=100)
                    .map(|i| profile.half(f64::from(i) / 100.0, tail))
                    .collect();
                assert!(back.is_sorted_by(|a, b| a >= b), "{code}: {tail}");
            }
        }
    }

    #[test]
    fn the_outline_runs_from_the_tail_over_the_nose_and_back() {
        let profile = Naca4::of("0012").unwrap();
        let outline = profile.outline(profile.tail());
        assert_eq!(outline.len() as u32, 2 * STEPS + 1);
        assert_eq!(outline[STEPS as usize], [0.0, 0.0]);
        assert!(outline[0][1] > 0.0 && outline[2 * STEPS as usize][1] < 0.0);
        // Counter-clockwise: over the top toward the nose.
        let twice: f64 = outline
            .iter()
            .zip(outline.iter().cycle().skip(1))
            .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
            .sum();
        // The area of a four-digit profile is the thickness times the
        // integral of its terms, 0.685 t.
        assert!((twice / 2.0 / 0.12 - 0.685).abs() < 0.003, "{twice}");
    }

    #[test]
    fn a_number_that_is_no_profile_is_refused() {
        for (code, why) in [
            ("641", NoProfile::NotFourDigits),
            ("23012", NoProfile::NotFourDigits),
            ("64a2", NoProfile::NotFourDigits),
            ("", NoProfile::NotFourDigits),
            ("6400", NoProfile::NoThickness),
            ("6012", NoProfile::HalfACamber),
            ("0412", NoProfile::HalfACamber),
        ] {
            assert_eq!(Naca4::of(code), Err(why), "{code}");
        }
        assert!(Naca4::of("0012").is_ok() && Naca4::of("9999").is_ok());
    }
}

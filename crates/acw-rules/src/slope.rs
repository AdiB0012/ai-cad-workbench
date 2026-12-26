//! Ends of a run that slope, so that they print without support (F-504,
//! F-507).
//!
//! A rail, a lug or a slot that runs up and down has a flat face at each end
//! of its run, and one of the two hangs level over the plate. Published
//! practice slopes such an end into the wall it grows from: "Designing FDM
//! printed parts for manufacture" by Core Electronics tilts the lower edge of
//! a feature on a wall until it leans 45 degrees, and calls anything flatter
//! a face that needs support
//! (<https://core-electronics.com.au/guides/designing-fdm-printed-parts-for-manufacture/>,
//! read 2026-12-26). It is the limit of the overhang check too
//! (`printability.toml`, after Prusa).
//!
//! The geometry worker sweeps the run on past its end and cuts it off at the
//! planes given here, so it receives finished numbers (AD-04). A plane is
//! given by how fast it falls back, not by an angle, so a face at 45 degrees
//! is one at exactly 45 degrees after every size was rounded.

use serde::{Deserialize, Serialize};

/// The flat end of a run is drawn this far past the furthest place its slope
/// goes to, so that all of it is cut away and no two faces meet on one line
/// by accident.
const PAST_MM: f64 = 1.0;

/// An end of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunEnd {
    Start,
    End,
}

impl RunEnd {
    /// The name the feature graph and the rebuild request use.
    pub fn name(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::End => "end",
        }
    }

    /// Which way along the run it lies: -1 or 1.
    pub fn sign(self) -> f64 {
        match self {
            Self::Start => -1.0,
            Self::End => 1.0,
        }
    }
}

/// A plane that closes a run.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Plane {
    /// How far past the run's flat end it lies at the feature's point; below
    /// zero it lies short of it.
    pub past_mm: f64,
    /// How much of that it loses with each millimetre along the way the
    /// feature points, and along the face's normal: out of the face for a
    /// plug, into it for a socket.
    pub falls: [f64; 2],
}

/// How an end of a run slopes: the run ends at the first of the planes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sloped {
    /// How far past its flat end the run is drawn before the planes cut it.
    pub extend_mm: f64,
    pub planes: Vec<Plane>,
}

impl Sloped {
    /// How far past the flat end the run goes at the place `[ahead, out]` of
    /// its profile.
    pub fn past_mm(&self, [ahead, out]: [f64; 2]) -> f64 {
        self.planes
            .iter()
            .map(|p| p.past_mm - p.falls[0] * ahead - p.falls[1] * out)
            .fold(self.extend_mm, f64::min)
    }

    /// A lug's: it leans back from the wall. The lug grows by its reach
    /// through the root of two along the wall, so that a screw in its middle
    /// keeps as much material on the slope's side as on the others. The slope
    /// goes on inside the wall, down to the lug's root, so that none of its
    /// flat end shows where the wall curves away.
    pub fn lug(wall_mm: f64, reach_mm: f64) -> Self {
        let past_mm = step(wall_mm + up(reach_mm * std::f64::consts::FRAC_1_SQRT_2));
        Self {
            extend_mm: step(past_mm + PAST_MM),
            planes: vec![Plane {
                past_mm,
                falls: [1.0, 0.0],
            }],
        }
    }

    /// A glue tab's: the strip that stands free of the other wall leans back
    /// to the wall it grows from, as a lug does. The whole strip stays as long
    /// as a flat one's.
    pub fn tab(outer_mm: f64, overlap_mm: f64) -> Self {
        Self {
            extend_mm: step(overlap_mm + outer_mm + PAST_MM),
            planes: vec![
                Plane {
                    past_mm: step(overlap_mm),
                    falls: [0.0, 1.0],
                },
                Plane {
                    past_mm: step(overlap_mm + outer_mm),
                    falls: [1.0, 0.0],
                },
            ],
        }
    }

    /// A dovetail's, with the gap `clearance_mm` between the slot and the
    /// tail, whose own is 0: the tail gets shorter towards its top, and the
    /// slot towards its floor, so the roof of a slot that stops inside its
    /// piece leans too.
    pub(crate) fn dovetail(clearance_mm: f64) -> Self {
        // A plane at 45 degrees that moves out by c, square to itself, meets
        // the face c x sqrt(2) further out.
        let past_mm = up(clearance_mm * std::f64::consts::SQRT_2);
        Self {
            extend_mm: step(past_mm + PAST_MM),
            planes: vec![Plane {
                past_mm,
                falls: [0.0, 1.0],
            }],
        }
    }
}

/// `mm` kept to the micrometre, as hole sizes are.
fn step(mm: f64) -> f64 {
    (mm * 1e3).round() / 1e3
}

/// `mm` to the next micrometre up, past what the last digits of a number say.
fn up(mm: f64) -> f64 {
    (mm * 1e3 - 1e-6).ceil() / 1e3
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every plane falls back by a millimetre for each one along one way: it
    /// leans by exactly 45 degrees.
    fn leans_45(sloped: &Sloped) -> bool {
        sloped
            .planes
            .iter()
            .all(|p| p.falls == [1.0, 0.0] || p.falls == [0.0, 1.0])
    }

    #[test]
    fn a_lug_keeps_half_its_reach_beside_the_screw_on_its_slope() {
        let sloped = Sloped::lug(1.5, 12.0);
        assert!(leans_45(&sloped));
        // None of the flat end is left, down to the lug's root in the wall.
        assert_eq!(sloped.extend_mm, 10.986);
        assert!((sloped.past_mm([0.0, 0.0]) - 9.986).abs() < 1e-9);
        // At the wall it goes past the flat end, and the front ends short
        // of the flat end.
        assert!((sloped.past_mm([1.5, 0.0]) - 8.486).abs() < 1e-9);
        assert!((sloped.past_mm([13.5, -4.5]) + 3.514).abs() < 1e-9);
        // The screw lies half the reach out and half the reach from the flat
        // end: the slope passes it half the reach away.
        let along = 6.0 + sloped.past_mm([1.5 + 6.0, 0.0]);
        let away = along * std::f64::consts::FRAC_1_SQRT_2;
        assert!((6.0..6.001).contains(&away), "{away}");
    }

    #[test]
    fn a_tab_leans_from_the_cut_and_from_its_wall() {
        // A 2 mm strip that keeps 0.2 mm from the other wall, 10 mm over it.
        let sloped = Sloped::tab(3.7, 10.0);
        assert!(leans_45(&sloped));
        assert_eq!(sloped.extend_mm, 14.7);
        // Over the other piece it is never shorter than a flat one.
        assert!(sloped.past_mm([3.7, 10.0]).abs() < 1e-9);
        assert!((sloped.past_mm([1.7, 0.0]) - 10.0).abs() < 1e-9);
        // Its root goes on along the wall it grows from, and inside it.
        assert!((sloped.past_mm([0.0, -10.0]) - 13.7).abs() < 1e-9);
        assert!((sloped.past_mm([1.5, -10.0]) - 12.2).abs() < 1e-9);
        assert!((sloped.past_mm([3.7, -10.0]) - 10.0).abs() < 1e-9);
    }

    #[test]
    fn a_slot_keeps_the_fit_from_the_tails_slope() {
        let (tail, slot) = (Sloped::dovetail(0.0), Sloped::dovetail(0.2));
        assert!(leans_45(&tail) && leans_45(&slot));
        // At the face the tail ends where its run does.
        assert_eq!(tail.past_mm([0.0, 0.0]), 0.0);
        assert_eq!(tail.past_mm([0.0, 3.0]), -3.0);
        // The planes lie the fit apart, square to themselves.
        let apart = slot.past_mm([0.0, 1.0]) - tail.past_mm([0.0, 1.0]);
        let gap = apart * std::f64::consts::FRAC_1_SQRT_2;
        assert!((0.2..0.2011).contains(&gap), "{gap}");
    }
}

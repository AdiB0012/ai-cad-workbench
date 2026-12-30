//! How long a cable between two components has to be (F-406; architecture,
//! "The vehicle's balance").
//!
//! The way goes out of the one plug as far as a plug or a bend needs, then
//! along the project's three axes, and into the other. A cable in a car lies
//! along its floor and its walls and not straight through the air, so this is
//! what it takes at least; what stands between the two is not looked at. On
//! top comes the margin, and the length to cut is rounded up.

/// The length to cut goes up in steps of this (mm).
pub const STEP_MM: f64 = 5.0;

/// Where a cable leaves a component, in the project's space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plug {
    pub at_mm: [f64; 3],
    /// The way out, a unit vector, and how far it goes that way before it may
    /// bend.
    pub out: Option<([f64; 3], f64)>,
}

impl Plug {
    /// Where the cable is free to go its way.
    fn free_mm(&self) -> [f64; 3] {
        let Some((way, reach)) = self.out else {
            return self.at_mm;
        };
        std::array::from_fn(|i| self.at_mm[i] + way[i] * reach)
    }
}

/// The corners of the way from `a` to `b`, both plugs among them: along the
/// axis they are furthest apart on first.
pub fn way(a: &Plug, b: &Plug) -> Vec<[f64; 3]> {
    let (from, to) = (a.free_mm(), b.free_mm());
    let mut axes = [0, 1, 2];
    let apart = |i: usize| (to[i] - from[i]).abs();
    axes.sort_by(|i, j| apart(*j).total_cmp(&apart(*i)));
    let mut corners = vec![a.at_mm, from];
    let mut at = from;
    for i in axes {
        at[i] = to[i];
        corners.push(at);
    }
    corners.push(b.at_mm);
    corners.dedup_by(|a, b| length_mm(&[*a, *b]) < 1e-9);
    corners
}

/// How long the way through `corners` is.
pub fn length_mm(corners: &[[f64; 3]]) -> f64 {
    let step = |pair: &[[f64; 3]]| -> f64 {
        let square = |i: usize| (pair[1][i] - pair[0][i]).powi(2);
        (0..3).map(square).sum::<f64>().sqrt()
    };
    corners.windows(2).map(step).sum()
}

/// The length to cut for a way of `way_mm`, with a margin of so many percent.
pub fn cut_mm(way_mm: f64, margin_pct: f64) -> f64 {
    let long = way_mm * (1.0 + margin_pct / 100.0);
    // Arithmetic noise makes no further step.
    ((long - 1e-6) / STEP_MM).ceil().max(0.0) * STEP_MM
}

#[cfg(test)]
mod tests {
    use super::*;

    /// By hand: 10 mm out of the battery, 100 + 40 + 20 mm along the car, and
    /// 5 mm into the speed controller. With 10 % that is 192.5 mm.
    #[test]
    fn a_cable_goes_out_along_the_axes_and_in() {
        let battery = Plug {
            at_mm: [-70.0, 0.0, 10.0],
            out: Some(([1.0, 0.0, 0.0], 10.0)),
        };
        let esc = Plug {
            at_mm: [40.0, 40.0, 25.0],
            out: Some(([0.0, 0.0, 1.0], 5.0)),
        };
        let corners = way(&battery, &esc);
        assert_eq!(
            corners,
            [
                [-70.0, 0.0, 10.0],
                [-60.0, 0.0, 10.0],
                [40.0, 0.0, 10.0],
                [40.0, 40.0, 10.0],
                [40.0, 40.0, 30.0],
                [40.0, 40.0, 25.0],
            ]
        );
        let long = length_mm(&corners);
        assert!((long - 175.0).abs() < 1e-9);
        assert_eq!(cut_mm(long, 10.0), 195.0);
        let back: f64 = length_mm(&way(&esc, &battery));
        assert!((back - long).abs() < 1e-9);
    }

    #[test]
    fn a_plug_nobody_described_starts_in_the_middle() {
        let bare = |x| Plug {
            at_mm: [x, 0.0, 0.0],
            out: None,
        };
        let corners = way(&bare(0.0), &bare(50.0));
        assert_eq!(corners, [[0.0; 3], [50.0, 0.0, 0.0]]);
        assert_eq!(length_mm(&way(&bare(3.0), &bare(3.0))), 0.0);
    }

    #[test]
    fn a_length_to_cut_goes_up_to_the_next_step() {
        assert_eq!(cut_mm(100.0, 0.0), 100.0);
        assert_eq!(cut_mm(100.0, 1.0), 105.0);
        assert_eq!(cut_mm(150.0, 10.0), 165.0);
        assert_eq!(cut_mm(0.0, 10.0), 0.0);
    }
}

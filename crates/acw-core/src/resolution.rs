//! How closely the triangles of a 3MF or STL export follow the true surfaces
//! (F-702; architecture, "Worker API", `export`).
//!
//! The project pins one of three resolutions, so a version always gives the
//! same file (NF-09). It is no geometry: it changes no part's version, and
//! nothing becomes outdated by it (AD-14). STEP holds the exact surfaces and
//! takes none.
//!
//! A round edge becomes a polygon. [`Resolution::sides`] counts its sides
//! and [`Resolution::admits_mm`] says what still goes through a round hole
//! that is cut that way, both for the window to show before the user picks.

use serde::{Deserialize, Serialize};

/// How fine an export's triangles are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    /// The finest one, which every project starts with.
    #[default]
    Fine,
    Standard,
    Coarse,
}

impl Resolution {
    /// Every resolution, the finest first.
    pub const ALL: [Self; 3] = [Self::Fine, Self::Standard, Self::Coarse];

    /// Its name in the project file, in a tool's input and in a file's name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Fine => "fine",
            Self::Standard => "standard",
            Self::Coarse => "coarse",
        }
    }

    /// The farthest a triangle may lie from the true surface, in mm.
    pub fn max_error_mm(self) -> f64 {
        match self {
            Self::Fine => 0.01,
            Self::Standard => 0.05,
            Self::Coarse => 0.1,
        }
    }

    /// What neighbouring facets of a round face may differ by, in degrees.
    pub fn max_turn_deg(self) -> f64 {
        match self {
            Self::Fine => 5.0,
            Self::Standard => 15.0,
            Self::Coarse => 30.0,
        }
    }

    /// How many sides a full circle of the diameter `d_mm` gets. The kernel
    /// cuts a round edge by half of the angle and half of the distance it is
    /// given; the worker gives it a little less than the distance promised,
    /// except at the finest.
    pub fn sides(self, d_mm: f64) -> u32 {
        let given = match self {
            Self::Fine => self.max_error_mm(),
            Self::Standard | Self::Coarse => FIRST_SHARE * self.max_error_mm(),
        };
        let flat = (1.0 - given / d_mm).clamp(-1.0, 1.0);
        let turn = (2.0 * flat.acos()).min(self.max_turn_deg().to_radians() / 2.0);
        // A turn that divides the circle must not round up to one more side.
        let sides = (std::f64::consts::TAU / turn - 1e-9).ceil();
        // At least a triangle, at most what the finest gives a wheel arch.
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let sides = sides.clamp(3.0, 1e6) as u32;
        sides
    }

    /// The largest round pin that goes through a round hole of the diameter
    /// `d_mm` cut this way: the flats of a polygon whose corners lie on the
    /// circle stand inside it.
    pub fn admits_mm(self, d_mm: f64) -> f64 {
        d_mm * (std::f64::consts::PI / f64::from(self.sides(d_mm))).cos()
    }
}

/// How much of the promised distance the worker gives the kernel first
/// (`FIRST_SHARE` in `workers/acw_geometry/facets.py`).
const FIRST_SHARE: f64 = 0.9;

#[cfg(test)]
mod tests {
    use super::*;

    /// The counts `workers/tests/test_resolution.py` finds in the files.
    #[test]
    fn a_circle_gets_as_many_sides_as_the_kernel_gives_it() {
        for (d_mm, fine, standard, coarse) in [
            (3.4, 144, 48, 24),
            (12.0, 144, 48, 26),
            (18.0, 144, 48, 32),
            (40.0, 144, 67, 47),
        ] {
            let sides = Resolution::ALL.map(|resolution| resolution.sides(d_mm));
            assert_eq!(sides, [fine, standard, coarse], "{d_mm} mm");
        }
    }

    #[test]
    fn a_coarser_hole_admits_a_thinner_pin_and_keeps_its_promise() {
        for d_mm in [1.0, 3.4, 8.0, 40.0, 300.0] {
            let admits = Resolution::ALL.map(|resolution| resolution.admits_mm(d_mm));
            assert!(admits[0] > admits[1] && admits[1] > admits[2], "{admits:?}");
            for resolution in Resolution::ALL {
                let inside = (d_mm - resolution.admits_mm(d_mm)) / 2.0;
                assert!(inside <= resolution.max_error_mm(), "{resolution:?} {d_mm}");
            }
        }
        // The clearance hole of an M3 screw, as the window says it.
        assert!((Resolution::Coarse.admits_mm(3.4) - 3.371).abs() < 1e-3);
    }

    #[test]
    fn its_name_is_what_the_files_hold() {
        for resolution in Resolution::ALL {
            let written = serde_json::to_value(resolution).unwrap();
            assert_eq!(written, resolution.name());
        }
    }
}

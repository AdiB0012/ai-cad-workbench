//! Where a sketch on a base plane lies in its part (F-101; Appendix B, 4.2).
//!
//! A base plane may stand off the part's origin, and then turn about a line in
//! it, as a door does on its hinge: a section of a bent tube, or of a handle.
//! The core works out the turned plane, so nobody works out a sine by hand
//! (AD-04), and every computer gets the same numbers (NF-09).

use crate::assembly::{about, times};
use crate::graph::{BaseAxis, BasePlane, SketchOn, SketchPlane};
use crate::params::Evaluation;
use crate::skeleton;
use crate::units::Dimension;

/// A sketch's origin and axes in the part, in mm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SketchFrame {
    pub origin: [f64; 3],
    pub x: [f64; 3],
    pub y: [f64; 3],
    /// The way the plane faces: the first axis crossed with the second.
    pub normal: [f64; 3],
}

/// The two axes that lie in a base plane, in the order of its frame.
pub fn in_plane(plane: BasePlane) -> [BaseAxis; 2] {
    match plane {
        BasePlane::Xy => [BaseAxis::X, BaseAxis::Y],
        BasePlane::Xz => [BaseAxis::X, BaseAxis::Z],
        BasePlane::Yz => [BaseAxis::Y, BaseAxis::Z],
    }
}

impl SketchFrame {
    /// A base plane, `offset` mm along its normal.
    pub fn base(plane: BasePlane, offset: f64) -> Self {
        let [x, y, normal] = skeleton::axes(plane);
        Self {
            origin: normal.map(|c| c * offset + 0.0),
            x,
            y,
            normal,
        }
    }

    /// The base plane `plane` at `offset`, turned by `degrees` about the line
    /// along `axis` that crosses the other axis in the plane at `hinge`. The
    /// turn is right-handed about `axis`. `None` when `axis` is square to the
    /// plane.
    pub fn tilted(
        plane: BasePlane,
        offset: f64,
        axis: BaseAxis,
        degrees: f64,
        hinge: f64,
    ) -> Option<Self> {
        let flat = Self::base(plane, offset);
        let other = match in_plane(plane) {
            [first, _] if first == axis => flat.y,
            [_, second] if second == axis => flat.x,
            _ => return None,
        };
        let turn = about(axis as usize, degrees);
        let to = |digits: f64| move |c: f64| (c * digits).round() / digits + 0.0;
        let turned = |way| times(&turn, way).map(to(1e12));
        // The origin goes round the hinge with everything else.
        let back = times(&turn, other);
        let origin =
            std::array::from_fn(|i| flat.origin[i] + hinge * (other[i] - back[i])).map(to(1e9));
        Some(Self {
            origin,
            x: turned(flat.x),
            y: turned(flat.y),
            normal: turned(flat.normal),
        })
    }

    /// Where a sketch lies on `on`, with these `values` of the parameters.
    /// `None` on a face, which only the kernel knows, and where a number does
    /// not come out.
    pub fn of(on: &SketchOn, values: &Evaluation) -> Option<Self> {
        let SketchOn::Base(SketchPlane {
            plane,
            offset,
            tilt,
        }) = on
        else {
            return None;
        };
        let length = |source: &Option<String>| match source {
            Some(source) => values.resolve(source, Dimension::LENGTH).ok(),
            None => Some(0.0),
        };
        let offset = length(offset)?;
        let Some(tilt) = tilt else {
            return Some(Self::base(*plane, offset));
        };
        let degrees = values.resolve(&tilt.angle, Dimension::ANGLE).ok()?;
        Self::tilted(*plane, offset, tilt.about, degrees, length(&tilt.hinge)?)
    }

    /// A point of the sketch in the part.
    pub fn point(&self, [a, b]: [f64; 2]) -> [f64; 3] {
        std::array::from_fn(|i| self.origin[i] + a * self.x[i] + b * self.y[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XY: BasePlane = BasePlane::Xy;
    const XZ: BasePlane = BasePlane::Xz;
    const YZ: BasePlane = BasePlane::Yz;

    fn near(a: [f64; 3], b: [f64; 3]) {
        let off = a.iter().zip(b).map(|(a, b)| (a - b).abs());
        assert!(off.fold(0.0, f64::max) < 1e-9, "{a:?} is not {b:?}");
    }

    fn tilted(plane: BasePlane, offset: f64, axis: BaseAxis, deg: f64, hinge: f64) -> SketchFrame {
        SketchFrame::tilted(plane, offset, axis, deg, hinge).unwrap()
    }

    #[test]
    fn a_base_plane_stands_off_along_its_normal() {
        assert_eq!(
            SketchFrame::base(XY, 4.0).point([1.0, 2.0]),
            [1.0, 2.0, 4.0]
        );
        assert_eq!(
            SketchFrame::base(XZ, 4.0).point([1.0, 2.0]),
            [1.0, -4.0, 2.0]
        );
        assert_eq!(
            SketchFrame::base(YZ, 4.0).point([1.0, 2.0]),
            [4.0, 1.0, 2.0]
        );
    }

    /// Right-handed, as a place's turn in the assembly.
    #[test]
    fn a_plane_leans_the_way_the_right_hand_turns() {
        let (sin, cos) = 30f64.to_radians().sin_cos();
        near(
            tilted(XY, 0.0, BaseAxis::Y, 30.0, 0.0).normal,
            [sin, 0.0, cos],
        );
        near(
            tilted(XY, 0.0, BaseAxis::X, 30.0, 0.0).normal,
            [0.0, -sin, cos],
        );
        near(
            tilted(XZ, 0.0, BaseAxis::X, 30.0, 0.0).normal,
            [0.0, -cos, -sin],
        );
        near(
            tilted(XZ, 0.0, BaseAxis::Z, 30.0, 0.0).normal,
            [sin, -cos, 0.0],
        );
        near(
            tilted(YZ, 0.0, BaseAxis::Y, 30.0, 0.0).normal,
            [cos, 0.0, -sin],
        );
        near(
            tilted(YZ, 0.0, BaseAxis::Z, 30.0, 0.0).normal,
            [cos, sin, 0.0],
        );
    }

    #[test]
    fn what_lies_on_the_hinge_stays() {
        for (plane, axis, on_hinge) in [
            (XY, BaseAxis::Y, [12.0, 5.0]),
            (XY, BaseAxis::X, [5.0, 12.0]),
            (XZ, BaseAxis::Z, [12.0, 5.0]),
            (XZ, BaseAxis::X, [5.0, 12.0]),
            (YZ, BaseAxis::Z, [12.0, 5.0]),
            (YZ, BaseAxis::Y, [5.0, 12.0]),
        ] {
            let flat = SketchFrame::base(plane, 40.0);
            let leaning = tilted(plane, 40.0, axis, 37.0, 12.0);
            near(leaning.point(on_hinge), flat.point(on_hinge));
            // Everything else goes round it, as far away as it was.
            let (a, b) = (leaning.point([0.0, 0.0]), flat.point([0.0, 0.0]));
            let gone = (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt();
            assert!((gone - 2.0 * 12.0 * 18.5f64.to_radians().sin()).abs() < 1e-8);
        }
    }

    #[test]
    fn the_sections_of_a_bend_lie_on_its_arc() {
        // The middle of the bend stands 50 mm along X, 20 mm up.
        for deg in [0.0, 22.5, 45.0, 90.0, 180.0] {
            let at = tilted(XY, 20.0, BaseAxis::Y, deg, 50.0).point([0.0, 0.0]);
            let (sin, cos) = f64::to_radians(deg).sin_cos();
            near(at, [50.0 - 50.0 * cos, 0.0, 20.0 + 50.0 * sin]);
        }
    }

    #[test]
    fn a_quarter_turn_is_exact() {
        let upright = tilted(XY, 0.0, BaseAxis::X, 90.0, 0.0);
        assert_eq!(upright.x, [1.0, 0.0, 0.0]);
        assert_eq!(upright.y, [0.0, 0.0, 1.0]);
        assert_eq!(upright.normal, [0.0, -1.0, 0.0]);
        assert_eq!(upright, SketchFrame::base(XZ, 0.0));
    }

    #[test]
    fn a_plane_does_not_turn_about_its_normal() {
        for (plane, axis) in [(XY, BaseAxis::Z), (XZ, BaseAxis::Y), (YZ, BaseAxis::X)] {
            assert_eq!(SketchFrame::tilted(plane, 0.0, axis, 30.0, 0.0), None);
        }
    }
}

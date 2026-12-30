//! Blueprints: images laid on a plane at true scale, to design along (F-700,
//! F-704, F-103; architecture, "Files brought in").
//!
//! The user clicks two points on the image and says how far apart they are
//! on the real thing. From that the image has a size: a side view of a car,
//! scaled by its wheelbase, shows every other length of it too. A blueprint
//! belongs to the project and to no part, so it is in no volume, no check,
//! no export and no version.
//!
//! [`Blueprint`] is one as `blueprints.json` holds it, and [`Sheet`] is what
//! it comes to in the project: a rectangle in millimetres.

use serde::{Deserialize, Serialize};

use crate::graph::BasePlane;
use crate::reference::Format;
use crate::skeleton::facing;

/// The schema version of `blueprints.json` this module reads and writes.
pub const SCHEMA_VERSION: u32 = 1;

/// The nearest two points may be that give an image its size, in pixels: a
/// click is off by up to one, which on a shorter line is over a tenth.
pub const MIN_APART_PX: f64 = 10.0;

/// The longest distance between the two points, in mm: 10 km.
pub const MAX_APART_MM: f64 = 1e7;

/// The farthest a blueprint lies from the origin, in mm.
pub const MAX_AWAY_MM: f64 = 1e6;

/// How much of what is behind an image shows through it at most: a
/// blueprint nobody sees is hidden instead.
pub const MIN_OPACITY_PCT: f64 = 5.0;

/// One image on a plane, with its values as the user set them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blueprint {
    /// The image, by its name in `references.lock`.
    pub file: String,
    pub plane: BasePlane,
    /// How far it is moved along the way the plane faces.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset_mm: f64,
    /// Whether it is read from behind the plane: the left side of a car,
    /// where the front view shows its right one.
    #[serde(default, skip_serializing_if = "is_false")]
    pub reverse: bool,
    /// How far it is turned, counter-clockwise as it is read.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub turn_deg: f64,
    /// The two points that give it its size, in pixels from the image's
    /// left and top edge.
    pub from_px: [f64; 2],
    pub to_px: [f64; 2],
    /// How far apart they are.
    pub apart_mm: f64,
    /// Whether `apart_mm` is that of the real thing, so that the
    /// project's scale applies to it (F-103).
    #[serde(default, skip_serializing_if = "is_false")]
    pub full_size: bool,
    /// Where the first point lies on the plane, in the plane's frame.
    #[serde(default)]
    pub at_mm: [f64; 2],
    /// 100 for an image nothing shows through.
    pub opacity_pct: f64,
    /// Whether a click in the view goes through it, and it cannot be moved.
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
}

fn is_zero(value: &f64) -> bool {
    *value == 0.0
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Where an image lies in the project: the corner at its left and top, and
/// the ways its upper edge and its left edge run from there.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Sheet {
    pub corner_mm: [f64; 3],
    /// To the right along the image's width: a unit vector.
    pub right: [f64; 3],
    /// Down along the image's height: a unit vector.
    pub down: [f64; 3],
    pub mm_per_px: f64,
}

impl Sheet {
    /// Where a point of the image lies in the project.
    pub fn place(&self, px: [f64; 2]) -> [f64; 3] {
        let [x, y] = px.map(|p| p * self.mm_per_px);
        std::array::from_fn(|i| self.corner_mm[i] + self.right[i] * x + self.down[i] * y)
    }

    /// The point of the image that lies at `at` in the project, or before or
    /// behind it.
    pub fn pixel(&self, at: [f64; 3]) -> [f64; 2] {
        [self.right, self.down].map(|way| {
            let along: f64 = (0..3).map(|i| (at[i] - self.corner_mm[i]) * way[i]).sum();
            along / self.mm_per_px
        })
    }
}

/// The frame of a base plane (Appendix B, 4.2): its first and its second
/// axis.
fn frame(plane: BasePlane) -> [[f64; 3]; 2] {
    match plane {
        BasePlane::Xy => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        BasePlane::Xz => [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        BasePlane::Yz => [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    }
}

impl Blueprint {
    /// Why it cannot be kept, or None. `pixels` is the size of its image.
    /// The message quotes nothing from outside (NF-12).
    pub fn problem(&self, pixels: Option<[u32; 2]>) -> Option<&'static str> {
        let Some([wide, high]) = pixels else {
            return Some("references.lock has no such image");
        };
        let numbers = [
            self.offset_mm,
            self.turn_deg,
            self.apart_mm,
            self.opacity_pct,
        ];
        let points = [self.from_px, self.to_px, self.at_mm];
        let finite = numbers.iter().chain(points.iter().flatten());
        if !Format::of(&self.file).is_some_and(Format::is_image) {
            return Some("a blueprint shows an image");
        }
        if !finite.into_iter().all(|value| value.is_finite()) {
            return Some("every value is a plain number");
        }
        let on_it = |[x, y]: [f64; 2]| {
            (0.0..=f64::from(wide)).contains(&x) && (0.0..=f64::from(high)).contains(&y)
        };
        if !on_it(self.from_px) || !on_it(self.to_px) {
            return Some("both points lie on the image");
        }
        if self.apart_px() < MIN_APART_PX {
            return Some("the two points are at least 10 pixels apart");
        }
        if !(self.apart_mm > 0.0 && self.apart_mm <= MAX_APART_MM) {
            return Some("the distance is above 0 mm and at most 10 km");
        }
        let away = [self.offset_mm, self.at_mm[0], self.at_mm[1]];
        if away.iter().any(|mm| mm.abs() > MAX_AWAY_MM) {
            return Some("a blueprint lies at most 1 km from the origin");
        }
        if !(MIN_OPACITY_PCT..=100.0).contains(&self.opacity_pct) {
            return Some("the opacity is 5 to 100 percent");
        }
        None
    }

    /// How far apart the two points are on the image.
    fn apart_px(&self) -> f64 {
        let [x, y] = [0, 1].map(|i| self.to_px[i] - self.from_px[i]);
        x.hypot(y)
    }

    /// Where the image lies in a project of this `scale` (F-103).
    pub fn sheet(&self, scale: f64) -> Sheet {
        let distance = self.apart_mm * if self.full_size { scale } else { 1.0 };
        let mm_per_px = distance / self.apart_px();
        let [x, y] = frame(self.plane);
        let facing = facing(self.plane);
        // Read from behind, the plane's first axis runs to the left.
        let across = x.map(|c| if self.reverse { -c } else { c });
        let (sin, cos) = quarter_turns(self.turn_deg);
        let right: [f64; 3] = std::array::from_fn(|i| across[i] * cos + y[i] * sin);
        let down: [f64; 3] = std::array::from_fn(|i| across[i] * sin - y[i] * cos);
        let [px, py] = self.from_px.map(|p| p * mm_per_px);
        let corner_mm = std::array::from_fn(|i| {
            facing[i] * self.offset_mm + x[i] * self.at_mm[0] + y[i] * self.at_mm[1]
                - right[i] * px
                - down[i] * py
        });
        // Adding zero turns a negative zero into a plain one.
        let plain = |v: [f64; 3]| v.map(|c| c + 0.0);
        Sheet {
            corner_mm: plain(corner_mm),
            right: plain(right),
            down: plain(down),
            mm_per_px,
        }
    }
}

/// The sine and the cosine of an angle, exact at each quarter turn, so an
/// image turned by 90 degrees stays square to the plane's axes.
fn quarter_turns(deg: f64) -> (f64, f64) {
    let turn = deg.rem_euclid(360.0);
    match turn {
        0.0 => (0.0, 1.0),
        90.0 => (1.0, 0.0),
        180.0 => (0.0, -1.0),
        270.0 => (-1.0, 0.0),
        _ => turn.to_radians().sin_cos(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Option<[u32; 2]> = Some([1600, 600]);

    fn side_view() -> Blueprint {
        Blueprint {
            file: format!("{}.png", "ab".repeat(32)),
            plane: BasePlane::Xz,
            offset_mm: 0.0,
            reverse: false,
            turn_deg: 0.0,
            from_px: [300.0, 420.0],
            to_px: [1300.0, 420.0],
            apart_mm: 3600.0,
            full_size: true,
            at_mm: [0.0, 0.0],
            opacity_pct: 60.0,
            locked: false,
        }
    }

    fn near(a: [f64; 3], b: [f64; 3]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9)
    }

    #[test]
    fn a_wheelbase_scales_a_side_view_to_the_project() {
        // F-103: 1:7 of a car whose wheelbase is 3600 mm.
        let scale = 1.0 / 7.0;
        let sheet = side_view().sheet(scale);
        assert!(near(sheet.place([300.0, 420.0]), [0.0, 0.0, 0.0]));
        assert!(near(sheet.place([1300.0, 420.0]), [3600.0 / 7.0, 0.0, 0.0]));
        // Up in the image is up in the project.
        assert!(near(sheet.place([300.0, 320.0]), [0.0, 0.0, 360.0 / 7.0]));
        // Already at the size of the model, the scale leaves it alone.
        let drawn = Blueprint {
            full_size: false,
            apart_mm: 514.0,
            ..side_view()
        };
        assert!(near(
            drawn.sheet(scale).place([1300.0, 420.0]),
            [514.0, 0.0, 0.0]
        ));
    }

    #[test]
    fn an_image_reads_the_right_way_round_on_every_plane() {
        // Each base plane, and where the point 100 px right of the first
        // one and the point 100 px above it lie.
        for (plane, reverse, right, up) in [
            (BasePlane::Xy, false, [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            (BasePlane::Xz, false, [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
            (BasePlane::Yz, false, [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            (BasePlane::Xy, true, [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            (BasePlane::Xz, true, [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
            (BasePlane::Yz, true, [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]),
        ] {
            let image = Blueprint {
                plane,
                reverse,
                offset_mm: 5.0,
                at_mm: [20.0, 30.0],
                apart_mm: 1000.0,
                full_size: false,
                ..side_view()
            };
            let sheet = image.sheet(0.5);
            let [x, y] = frame(plane);
            let facing = facing(plane);
            let first: [f64; 3] =
                std::array::from_fn(|i| x[i] * 20.0 + y[i] * 30.0 + facing[i] * 5.0);
            let from = |way: [f64; 3]| std::array::from_fn(|i| first[i] + way[i] * 100.0);
            assert!(near(sheet.place([300.0, 420.0]), first), "{plane:?}");
            assert!(
                near(sheet.place([400.0, 420.0]), from(right)),
                "{plane:?} {reverse}"
            );
            assert!(
                near(sheet.place([300.0, 320.0]), from(up)),
                "{plane:?} {reverse}"
            );
        }
    }

    #[test]
    fn a_turn_goes_round_the_first_point_counter_clockwise() {
        for reverse in [false, true] {
            let turned = Blueprint {
                turn_deg: 90.0,
                full_size: false,
                reverse,
                ..side_view()
            };
            let sheet = turned.sheet(1.0);
            assert!(near(sheet.place([300.0, 420.0]), [0.0; 3]));
            // What was to the right now points up, exactly.
            assert_eq!(sheet.right, [0.0, 0.0, 1.0]);
            assert!(near(sheet.place([1300.0, 420.0]), [0.0, 0.0, 3600.0]));
        }
    }

    #[test]
    fn what_cannot_be_laid_down_says_why() {
        assert_eq!(side_view().problem(SIZE), None);
        assert!(side_view().problem(None).is_some());
        let bad = |edit: fn(&mut Blueprint)| {
            let mut image = side_view();
            edit(&mut image);
            assert!(image.problem(SIZE).is_some(), "{image:?}");
        };
        bad(|b| b.file = format!("{}.step", "ab".repeat(32)));
        bad(|b| b.to_px = [1601.0, 420.0]);
        bad(|b| b.from_px = [-1.0, 420.0]);
        bad(|b| b.to_px = [309.0, 420.0]);
        bad(|b| b.apart_mm = 0.0);
        bad(|b| b.apart_mm = f64::NAN);
        bad(|b| b.apart_mm = 2e7);
        bad(|b| b.at_mm = [0.0, 2e6]);
        bad(|b| b.opacity_pct = 4.0);
        bad(|b| b.opacity_pct = 101.0);
    }
}

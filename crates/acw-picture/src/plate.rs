//! A build plate as it prints (F-810): the printed lines of a sliced job on
//! the plate, seen from above and one corner. The print dialog shows it, so
//! that the user sees the job that goes to the printer and not the model it
//! was made from.
//!
//! A job has millions of lines, so none is kept: each is drawn as it comes,
//! and what is nearer wins. As for a part, the same lines give the same
//! pixels on every computer.

use crate::mesh::Point;
use crate::raster::{Camera, dot, unit};

/// The longest side of the picture, in pixels.
pub const LONGEST: usize = 960;

/// How much finer than the picture the drawing is.
const FINE: usize = 2;

/// Where the picture looks from: above and the front right, so that the
/// height of a part and what holds it up show.
const FROM: Point = [0.6, -1.0, 0.95];

type Colour = [u8; 3];

const PLATE: Colour = [74, 77, 84];
const GRID: Colour = [96, 100, 108];
/// Where the printer does not print.
const BLOCKED: Colour = [116, 72, 70];
const PART: Colour = [176, 203, 236];
const SUPPORT: Colour = [240, 158, 66];
const BRIM: Colour = [128, 146, 168];
/// How much darker a pixel is where one surface ends in front of another,
/// and how far apart the two are for that, in mm.
const EDGE: f64 = 0.45;
const EDGE_MM: f32 = 0.7;

/// The lines of the grid on the plate.
const GRID_MM: f64 = 50.0;
const GRID_WIDE_MM: f64 = 0.5;
/// The plate is this thick, so that it looks like one.
const THICK_MM: f64 = 3.0;
/// What is drawn on the plate lies this far above it.
const ABOVE_MM: f64 = 0.02;

/// A plate from above, in the printer's own coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct Plate {
    /// The front left corner of the area it prints on, and that area's size.
    pub corner_mm: [f64; 2],
    pub size_mm: [f64; 2],
    /// Two corners of each rectangle where nothing may be printed.
    pub blocked_mm: Vec<[[f64; 2]; 2]>,
}

/// A straight line of printed filament.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Printed {
    pub from: [f64; 2],
    pub to: [f64; 2],
    /// The height of its top above the plate.
    pub top_mm: f64,
    pub width_mm: f64,
    pub height_mm: f64,
    pub of: Of,
}

/// What a printed line is part of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Of {
    Part,
    Support,
    /// The rim that holds a part on the plate.
    Brim,
}

/// The picture of a plate, to which the printed lines are added.
#[derive(Debug, Clone)]
pub struct PlatePicture {
    camera: Camera,
    /// Pixels of the drawing for 1 mm, and what its lower left corner has in
    /// the camera's directions, in mm.
    scale: f64,
    low: [f64; 2],
    /// How many pixels the picture is wide and high.
    size: [usize; 2],
    wide: usize,
    high: usize,
    depth: Vec<f32>,
    /// `None` where nothing is.
    colour: Vec<Option<Colour>>,
}

impl PlatePicture {
    /// The empty `plate`, with room for a print that is `height_mm` high.
    /// `None` for a plate without a size.
    pub fn new(plate: &Plate, height_mm: f64) -> Option<Self> {
        let [left, front] = plate.corner_mm;
        let [across, deep] = plate.size_mm;
        let numbers = [left, front, across, deep, height_mm];
        if !numbers.iter().all(|mm| mm.is_finite()) || across <= 0.0 || deep <= 0.0 {
            return None;
        }
        let camera = Camera::from(FROM);
        let mut low = [f64::INFINITY; 2];
        let mut high = [f64::NEG_INFINITY; 2];
        for x in [left, left + across] {
            for y in [front, front + deep] {
                for z in [-THICK_MM, height_mm.max(0.0)] {
                    for (side, along) in [camera.right, camera.up].into_iter().enumerate() {
                        let value = dot([x, y, z], along);
                        low[side] = low[side].min(value);
                        high[side] = high[side].max(value);
                    }
                }
            }
        }
        let extent = [0, 1].map(|side| high[side] - low[side]);
        let scale = LONGEST as f64 / extent[0].max(extent[1]);
        let size = extent.map(|mm| ((mm * scale).ceil() as usize).clamp(1, LONGEST));
        let [wide, high] = size.map(|side| side * FINE);
        let mut picture = Self {
            camera,
            scale: scale * FINE as f64,
            low,
            size,
            wide,
            high,
            depth: vec![f32::NEG_INFINITY; wide * high],
            colour: vec![None; wide * high],
        };
        picture.plate(plate);
        Some(picture)
    }

    fn plate(&mut self, plate: &Plate) {
        let [left, front] = plate.corner_mm;
        let [right, back] = [0, 1].map(|i| plate.corner_mm[i] + plate.size_mm[i]);
        self.flat([left, front], [right, back], 0.0, PLATE);
        self.quad(
            [
                [left, front, -THICK_MM],
                [right, front, -THICK_MM],
                [right, front, 0.0],
                [left, front, 0.0],
            ],
            shaded(PLATE, 0.7),
        );
        self.quad(
            [
                [right, front, -THICK_MM],
                [right, back, -THICK_MM],
                [right, back, 0.0],
                [right, front, 0.0],
            ],
            shaded(PLATE, 0.55),
        );
        let half = GRID_WIDE_MM / 2.0;
        let lines = |size: f64| {
            (1..)
                .map(|n| f64::from(n) * GRID_MM)
                .take_while(move |at| *at < size)
        };
        for x in lines(plate.size_mm[0]).map(|x| left + x) {
            self.flat([x - half, front], [x + half, back], ABOVE_MM / 2.0, GRID);
        }
        for y in lines(plate.size_mm[1]).map(|y| front + y) {
            self.flat([left, y - half], [right, y + half], ABOVE_MM / 2.0, GRID);
        }
        for [from, to] in &plate.blocked_mm {
            self.flat(*from, *to, ABOVE_MM, BLOCKED);
        }
    }

    /// A rectangle at the height `z`.
    fn flat(&mut self, from: [f64; 2], to: [f64; 2], z: f64, colour: Colour) {
        let corners = [
            [from[0], from[1], z],
            [to[0], from[1], z],
            [to[0], to[1], z],
            [from[0], to[1], z],
        ];
        self.quad(corners, colour);
    }

    /// Adds a printed line.
    pub fn print(&mut self, line: &Printed) {
        let along = [0, 1].map(|i| line.to[i] - line.from[i]);
        let length = (along[0] * along[0] + along[1] * along[1]).sqrt();
        let half = line.width_mm / 2.0;
        // The numbers come from a file of another program.
        let numbers = [length, half, line.top_mm, line.height_mm];
        if !numbers.iter().all(|mm| (0.0..1e4).contains(mm)) || length == 0.0 {
            return;
        }
        let colour = match line.of {
            Of::Part => PART,
            Of::Support => SUPPORT,
            Of::Brim => BRIM,
        };
        let along = along.map(|mm| mm / length);
        // Each end is half a width longer, so that no corner stays open.
        let from = [0, 1].map(|i| line.from[i] - along[i] * half);
        let to = [0, 1].map(|i| line.to[i] + along[i] * half);
        let side = [-along[1] * half, along[0] * half];
        let at = |end: [f64; 2], share: f64, z: f64| {
            [end[0] + side[0] * share, end[1] + side[1] * share, z]
        };
        let (top, bottom) = (line.top_mm, line.top_mm - line.height_mm);
        self.quad(
            [
                at(from, -1.0, top),
                at(to, -1.0, top),
                at(to, 1.0, top),
                at(from, 1.0, top),
            ],
            self.lit(colour, [0.0, 0.0, 1.0]),
        );
        // Of its two sides only one is seen.
        let normal = [side[0] / half.max(1e-9), side[1] / half.max(1e-9), 0.0];
        let share = if dot(normal, self.camera.toward) > 0.0 {
            1.0
        } else {
            -1.0
        };
        self.quad(
            [
                at(from, share, bottom),
                at(to, share, bottom),
                at(to, share, top),
                at(from, share, top),
            ],
            self.lit(colour, normal.map(|part| part * share)),
        );
        // Nor more than one of its ends, which closes a wall that ends there.
        let forward = [along[0], along[1], 0.0];
        let (end, share) = if dot(forward, self.camera.toward) > 0.0 {
            (to, 1.0)
        } else {
            (from, -1.0)
        };
        self.quad(
            [
                at(end, -1.0, bottom),
                at(end, 1.0, bottom),
                at(end, 1.0, top),
                at(end, -1.0, top),
            ],
            self.lit(colour, forward.map(|part| part * share)),
        );
    }

    /// `colour` on a surface that faces along `normal`. The light comes from
    /// over the viewer's left shoulder.
    fn lit(&self, colour: Colour, normal: Point) -> Colour {
        let Camera { right, up, toward } = self.camera;
        let light = unit([0, 1, 2].map(|i| toward[i] + 0.6 * up[i] - 0.5 * right[i]));
        shaded(colour, 0.34 + 0.66 * dot(normal, light).max(0.0))
    }

    /// Draws a flat shape with four corners, in turn round it.
    fn quad(&mut self, corners: [Point; 4], colour: Colour) {
        let placed = corners.map(|corner| {
            [
                (dot(corner, self.camera.right) - self.low[0]) * self.scale,
                (dot(corner, self.camera.up) - self.low[1]) * self.scale,
                dot(corner, self.camera.toward),
            ]
        });
        let lowest = placed.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        let highest = placed
            .iter()
            .map(|p| p[1])
            .fold(f64::NEG_INFINITY, f64::max);
        for row in within(lowest, highest, self.high) {
            let y = row as f64 + 0.5;
            // Where the row enters the shape and leaves it, and how near it
            // is there.
            let mut ends: Option<([f64; 2], [f64; 2])> = None;
            for (i, a) in placed.iter().enumerate() {
                let b = placed[(i + 1) % 4];
                if (a[1] <= y) == (b[1] <= y) {
                    continue;
                }
                let share = (y - a[1]) / (b[1] - a[1]);
                let at = [a[0] + (b[0] - a[0]) * share, a[2] + (b[2] - a[2]) * share];
                ends = Some(match ends {
                    None => (at, at),
                    Some((left, right)) => (
                        if at[0] < left[0] { at } else { left },
                        if at[0] > right[0] { at } else { right },
                    ),
                });
            }
            let Some((left, right)) = ends else {
                continue;
            };
            let slope = (right[1] - left[1]) / (right[0] - left[0]).max(1e-9);
            for column in within(left[0], right[0], self.wide) {
                let depth = (left[1] + slope * (column as f64 + 0.5 - left[0])) as f32;
                let pixel = row * self.wide + column;
                if depth >= self.depth[pixel] {
                    self.depth[pixel] = depth;
                    self.colour[pixel] = Some(colour);
                }
            }
        }
    }

    /// Whether one surface ends at this pixel in front of another: without
    /// a line there, a flat top looks like the plate behind it.
    fn is_edge(&self, at: usize) -> bool {
        [1, self.wide].into_iter().any(|step| {
            let (Some(before), Some(after)) = (at.checked_sub(step), self.depth.get(at + step))
            else {
                return false;
            };
            let bend = self.depth[before] - 2.0 * self.depth[at] + after;
            bend.is_finite() && bend < -EDGE_MM
        })
    }

    /// The picture as a PNG file, with nothing behind the plate.
    pub fn png(&self) -> Option<Vec<u8>> {
        let [wide, high] = self.size;
        let mut rgba = Vec::with_capacity(wide * high * 4);
        for row in (0..high).rev() {
            for column in 0..wide {
                let mut sum = [0usize; 3];
                let mut count = 0;
                for i in 0..FINE * FINE {
                    let at = (row * FINE + i / FINE) * self.wide + column * FINE + i % FINE;
                    if let Some(colour) = self.colour[at] {
                        count += 1;
                        let share = if self.is_edge(at) { EDGE } else { 1.0 };
                        for (sum, part) in sum.iter_mut().zip(shaded(colour, share)) {
                            *sum += usize::from(part);
                        }
                    }
                }
                rgba.extend(sum.map(|sum| (sum + count / 2).checked_div(count).unwrap_or(0) as u8));
                rgba.push((255 * count / (FINE * FINE)) as u8);
            }
        }
        crate::png(self.size, png::ColorType::Rgba, &rgba)
    }
}

/// The rows or columns whose middle lies between `low` and `high`, of `all`.
fn within(low: f64, high: f64, all: usize) -> std::ops::Range<usize> {
    let first = |at: f64| (at - 0.5).ceil().clamp(0.0, all as f64) as usize;
    first(low)..first(high)
}

fn shaded(colour: Colour, share: f64) -> Colour {
    colour.map(|part| (f64::from(part) * share).round().clamp(0.0, 255.0) as u8)
}

#[cfg(test)]
mod tests {
    use sha2::{Digest, Sha256};

    use super::*;

    fn plate() -> Plate {
        Plate {
            corner_mm: [-10.0, 5.0],
            size_mm: [200.0, 100.0],
            blocked_mm: vec![[[-10.0, 5.0], [10.0, 25.0]]],
        }
    }

    /// A line of 0.4 by 0.2 mm.
    fn line(from: [f64; 2], to: [f64; 2], top_mm: f64, of: Of) -> Printed {
        Printed {
            from,
            to,
            top_mm,
            width_mm: 0.4,
            height_mm: 0.2,
            of,
        }
    }

    /// The colour at a place in mm: the nearest thing there.
    fn at(picture: &PlatePicture, place: Point) -> Option<Colour> {
        let pixel = |along: Point, side: usize| {
            ((dot(place, along) - picture.low[side]) * picture.scale) as usize
        };
        let camera = picture.camera;
        picture.colour[pixel(camera.up, 1) * picture.wide + pixel(camera.right, 0)]
    }

    #[test]
    fn the_plate_fills_the_picture_with_room_for_the_print() {
        let flat = PlatePicture::new(&plate(), 0.0).unwrap();
        let high = PlatePicture::new(&plate(), 80.0).unwrap();
        assert_eq!(flat.size[0], LONGEST);
        assert!(high.size[1] > flat.size[1], "{:?}", high.size);
        assert_eq!(at(&flat, [50.0, 30.0, 0.0]), Some(PLATE));
        assert_eq!(at(&flat, [40.0, 30.0, 0.0]), Some(GRID));
        assert_eq!(at(&flat, [0.0, 15.0, 0.0]), Some(BLOCKED));
        assert_eq!(at(&high, [50.0, 100.0, 70.0]), None, "behind the plate");
        assert!(high.png().unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));

        let none = |change: fn(&mut Plate)| {
            let mut plate = plate();
            change(&mut plate);
            PlatePicture::new(&plate, 10.0).is_none()
        };
        assert!(none(|plate| plate.size_mm[0] = 0.0));
        assert!(none(|plate| plate.corner_mm[1] = f64::NAN));
        assert!(PlatePicture::new(&plate(), f64::INFINITY).is_none());
    }

    #[test]
    fn the_nearest_line_shows_whatever_came_first() {
        let mut picture = PlatePicture::new(&plate(), 20.0).unwrap();
        let from = |y: f64| ([20.0, y], [80.0, y]);
        // A wall 10 mm high at the front, and a line on the plate behind it.
        for layer in 1..=50 {
            let (start, end) = from(40.0);
            picture.print(&line(start, end, f64::from(layer) * 0.2, Of::Part));
        }
        let (start, end) = from(44.0);
        picture.print(&line(start, end, 0.2, Of::Support));
        let wall = at(&picture, [50.0, 39.8, 5.0]).unwrap();
        let top = at(&picture, [50.0, 40.0, 10.0]).unwrap();
        assert!(wall != PLATE && wall != top, "{wall:?} {top:?}");
        let blue = |colour: Colour| colour[2] > colour[0];
        assert!(blue(wall) && blue(top));
        // The wall is in front of the support, which goes on beside it.
        assert!(blue(at(&picture, [50.0, 44.0, 0.2]).unwrap()));
        picture.print(&line([80.0, 44.0], [90.0, 44.0], 0.2, Of::Support));
        assert!(!blue(at(&picture, [85.0, 44.0, 0.2]).unwrap()));
    }

    #[test]
    fn a_line_that_makes_no_sense_draws_nothing() {
        let empty = PlatePicture::new(&plate(), 20.0).unwrap();
        let mut picture = empty.clone();
        for bad in [
            line([20.0, 40.0], [20.0, 40.0], 0.2, Of::Part),
            line([20.0, 40.0], [1e30, 40.0], 0.2, Of::Part),
            line([20.0, 40.0], [f64::NAN, 40.0], 0.2, Of::Part),
            line([20.0, 40.0], [80.0, 40.0], -5.0, Of::Part),
        ] {
            picture.print(&bad);
        }
        assert!(picture.colour == empty.colour);
        // One beside the plate is cut off at the picture's side.
        picture.print(&line([-250.0, 0.0], [-220.0, 90.0], 0.2, Of::Brim));
        assert_eq!(picture.png(), empty.png());
    }

    #[test]
    fn the_same_lines_give_the_same_pixels_on_every_computer() {
        let mut picture = PlatePicture::new(&plate(), 12.3).unwrap();
        for layer in 1..=40 {
            let top = f64::from(layer) * 0.28;
            picture.print(&line([20.1, 40.3], [71.7, 52.9], top, Of::Part));
            picture.print(&line([71.7, 52.9], [33.3, 71.1], top, Of::Support));
        }
        picture.print(&line([15.0, 35.0], [90.0, 45.0], 0.2, Of::Brim));
        let mut pixels = Sha256::new();
        for (at, colour) in picture.colour.iter().enumerate() {
            pixels.update(colour.unwrap_or_default());
            pixels.update([u8::from(picture.is_edge(at))]);
        }
        let digest: String = pixels
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(
            digest,
            "2a5a9e5cf6f0e262468590ec2aa958370429a680a3b0f8270eca83554710d39e"
        );
    }
}

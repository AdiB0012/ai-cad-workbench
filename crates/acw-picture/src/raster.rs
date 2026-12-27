//! Draws meshes into pixels, without a window or a graphics card: the same
//! picture on every computer (F-206, NF-09). It uses only `+`, `-`, `*`, `/`
//! and square roots, which every processor rounds the same way, and draws
//! in the order it is given.
//!
//! The picture is made at twice its size and then halved, so edges are
//! smooth. Rows count from the bottom until it is halved.

use crate::mesh::{Mesh, Point};

/// The side of a picture in pixels. A model reads an image in tiles of 28
/// pixels, so this one is 20 by 20 tiles: 400 tokens at most.
pub const SIDE: usize = 560;

/// How much finer than the picture the drawing is.
const FINE: usize = 2;
/// The side of the drawing, in its own pixels.
const WIDE: usize = SIDE * FINE;

/// The room left around the part, in pixels of the picture, and below it for
/// the axes.
const MARGIN: f64 = 24.0;
const AXES_ROOM: f64 = 84.0;

type Colour = [u8; 3];

const GROUND: Colour = [252, 252, 253];
const BODY: Colour = [186, 200, 216];
/// Bought parts stand in the part and are not made with it (F-401).
const BOUGHT: Colour = [126, 130, 138];
/// Where a section goes through the part's material.
const CUT: Colour = [240, 140, 50];
const CUT_BOUGHT: Colour = [168, 170, 176];
const LINE: Colour = [28, 30, 36];
/// How strong the line between two smooth faces is, as in the viewport.
const LIGHTER: f64 = 0.3;
const AXES: [Colour; 3] = [[200, 40, 40], [30, 135, 60], [40, 80, 205]];

/// How far a point may lie in front of a section and still count as on it.
const ON_THE_CUT_MM: f64 = 1e-3;

pub(crate) fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// `a` at length 1; a direction of no length stays as it is.
pub(crate) fn unit(a: Point) -> Point {
    let length = dot(a, a).sqrt();
    if length > 0.0 {
        a.map(|along| along / length)
    } else {
        a
    }
}

/// How a picture looks at the part: straight, without perspective.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Camera {
    /// The part's directions that point right and up in the picture, and
    /// out of it, each of length 1.
    pub right: Point,
    pub up: Point,
    pub toward: Point,
}

impl Camera {
    /// Looks at the part from `toward`, with Z up in the picture.
    pub fn from(toward: Point) -> Self {
        let toward = unit(toward);
        let right = unit(cross([0.0, 0.0, 1.0], toward));
        Self {
            right,
            up: cross(toward, right),
            toward,
        }
    }
}

/// What to draw: a mesh, and whether it is of bought parts.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Solid<'a> {
    pub mesh: &'a Mesh,
    pub bought: bool,
}

/// Where the camera's directions put a point in the drawing.
struct Frame {
    camera: Camera,
    /// Pixels of the drawing for 1 mm.
    scale: f64,
    /// What the middle of the part has in the camera's directions, and
    /// where it goes.
    middle: [f64; 2],
    at: [f64; 2],
    /// The part's size across the picture, in mm.
    across: f64,
}

impl Frame {
    /// The frame that shows every point of `solids`.
    fn around(camera: Camera, solids: &[Solid<'_>]) -> Self {
        let mut low = [f64::INFINITY; 2];
        let mut high = [f64::NEG_INFINITY; 2];
        for &point in solids.iter().flat_map(|s| &s.mesh.points) {
            for (side, along) in [camera.right, camera.up].into_iter().enumerate() {
                let value = dot(point, along);
                low[side] = low[side].min(value);
                high[side] = high[side].max(value);
            }
        }
        let size = [0, 1].map(|side| (high[side] - low[side]).max(1e-3));
        let (side, fine) = (SIDE as f64, FINE as f64);
        let room = [side - 2.0 * MARGIN, side - MARGIN - AXES_ROOM];
        Self {
            camera,
            scale: (room[0] / size[0]).min(room[1] / size[1]) * fine,
            middle: [0, 1].map(|side| (low[side] + high[side]) / 2.0),
            at: [
                side / 2.0 * fine,
                (AXES_ROOM + (side - AXES_ROOM - MARGIN) / 2.0) * fine,
            ],
            across: size[0].max(size[1]),
        }
    }

    /// A point's place in the drawing, and how near it is, in mm.
    fn place(&self, point: Point) -> Point {
        [
            (dot(point, self.camera.right) - self.middle[0]) * self.scale + self.at[0],
            (dot(point, self.camera.up) - self.middle[1]) * self.scale + self.at[1],
            dot(point, self.camera.toward),
        ]
    }
}

/// What a pixel shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shows {
    Ground,
    Body,
    Bought,
    Cut,
    CutBought,
}

/// The line that goes through a pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Line {
    None,
    Lighter,
    Full,
}

/// The nearest surface of one mesh behind a pixel.
#[derive(Debug, Clone, Copy)]
struct Nearest {
    depth: f64,
    /// How bright it is; `None` where it is seen from inside the part.
    light: Option<f64>,
}

const NOTHING: Nearest = Nearest {
    depth: f64::NEG_INFINITY,
    light: None,
};

struct Drawing {
    shows: Vec<Shows>,
    depth: Vec<f64>,
    colour: Vec<Colour>,
    line: Vec<Line>,
}

/// The pixels from `low` to `high`, kept in the drawing.
fn span(low: f64, high: f64) -> std::ops::Range<usize> {
    let within = |value: f64| value.max(0.0).min(WIDE as f64) as usize;
    within(low.floor())..within(high.ceil() + 1.0)
}

/// `colour` at `share` of its brightness.
fn lit(colour: Colour, share: f64) -> Colour {
    colour.map(|part| (f64::from(part) * share).round().clamp(0.0, 255.0) as u8)
}

/// `share` of `line` over `ground`.
fn over(ground: Colour, line: Colour, share: f64) -> Colour {
    let mut mixed = ground;
    for (part, over) in mixed.iter_mut().zip(line) {
        *part = (f64::from(*part) * (1.0 - share) + f64::from(over) * share).round() as u8;
    }
    mixed
}

/// The nearest surface of `mesh` behind each pixel. With `cut`, only what
/// lies behind the section.
fn nearest(mesh: &Mesh, frame: &Frame, cut: Option<f64>) -> Vec<Nearest> {
    let mut found = vec![NOTHING; WIDE * WIDE];
    let Camera { right, up, toward } = frame.camera;
    // The light comes from over the viewer's left shoulder, so the three
    // faces of a corner differ.
    let light = unit([0, 1, 2].map(|i| toward[i] + 0.55 * up[i] - 0.35 * right[i]));
    let placed: Vec<Point> = mesh.points.iter().map(|&p| frame.place(p)).collect();
    let bright: Vec<f64> = mesh
        .normals
        .iter()
        .map(|&normal| 0.42 + 0.58 * dot(unit(normal), light).max(0.0))
        .collect();
    for corners in &mesh.triangles {
        let [a, b, c] = corners.map(|at| placed[at]);
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area == 0.0 {
            continue;
        }
        let outside = area > 0.0;
        // A face that lies on the section belongs to the half it bounds: it
        // stays when its material is behind the section.
        let limit = cut.map(|at| {
            if outside {
                at + ON_THE_CUT_MM
            } else {
                at - ON_THE_CUT_MM
            }
        });
        let shades = corners.map(|at| bright[at]);
        let low = |i: usize| a[i].min(b[i]).min(c[i]);
        let high = |i: usize| a[i].max(b[i]).max(c[i]);
        let columns = span(low(0) - 0.5, high(0) - 0.5);
        for row in span(low(1) - 0.5, high(1) - 0.5) {
            let y = row as f64 + 0.5;
            for column in columns.clone() {
                let x = column as f64 + 0.5;
                let share = |from: Point, to: Point| {
                    ((to[0] - from[0]) * (y - from[1]) - (to[1] - from[1]) * (x - from[0])) / area
                };
                let (of_a, of_b, of_c) = (share(b, c), share(c, a), share(a, b));
                // A hair of overlap, so no gap opens between two triangles.
                if of_a.min(of_b).min(of_c) < -1e-9 {
                    continue;
                }
                let depth = of_a * a[2] + of_b * b[2] + of_c * c[2];
                if limit.is_some_and(|limit| depth > limit) {
                    continue;
                }
                let before = &mut found[row * WIDE + column];
                let nearer = if outside {
                    depth >= before.depth
                } else {
                    depth > before.depth
                };
                if nearer {
                    *before = Nearest {
                        depth,
                        light: outside
                            .then(|| of_a * shades[0] + of_b * shades[1] + of_c * shades[2]),
                    };
                }
            }
        }
    }
    found
}

impl Drawing {
    fn new() -> Self {
        let pixels = WIDE * WIDE;
        Self {
            shows: vec![Shows::Ground; pixels],
            depth: vec![f64::NEG_INFINITY; pixels],
            colour: vec![GROUND; pixels],
            line: vec![Line::None; pixels],
        }
    }

    /// Adds a solid. Where the first thing behind the section is the inside
    /// of a surface, the section goes through material.
    fn add(&mut self, solid: Solid<'_>, frame: &Frame, cut: Option<f64>) {
        let (shows, colour, cut_shows, cut_colour) = if solid.bought {
            (Shows::Bought, BOUGHT, Shows::CutBought, CUT_BOUGHT)
        } else {
            (Shows::Body, BODY, Shows::Cut, CUT)
        };
        for (at, found) in nearest(solid.mesh, frame, cut).into_iter().enumerate() {
            if found.depth == f64::NEG_INFINITY {
                continue;
            }
            let (depth, what, colour) = match (found.light, cut) {
                (None, Some(cut)) => (cut, cut_shows, cut_colour),
                (light, _) => (found.depth, shows, lit(colour, light.unwrap_or(0.42))),
            };
            if depth > self.depth[at] {
                self.depth[at] = depth;
                self.shows[at] = what;
                self.colour[at] = colour;
            }
        }
    }

    /// The pixels around the one at `column` and `row`, itself among them.
    fn around(column: usize, row: usize) -> impl Iterator<Item = usize> {
        let near = |at: usize| at.saturating_sub(1)..(at + 2).min(WIDE);
        near(row).flat_map(move |row| near(column).map(move |column| row * WIDE + column))
    }

    /// Draws a mesh's edges where nothing is in front of them.
    fn edges(&mut self, mesh: &Mesh, frame: &Frame, cut: Option<f64>) {
        let slack = frame.across * 2e-3;
        let end = WIDE as f64;
        for edge in &mesh.edges {
            let line = if edge.smooth {
                Line::Lighter
            } else {
                Line::Full
            };
            for ends in edge.points.windows(2) {
                let (from, to) = (frame.place(ends[0]), frame.place(ends[1]));
                // An edge lies on its faces, so near the picture. One of a
                // damaged file that runs far away would take for ever.
                let far = |at: [f64; 3]| at[0].abs().max(at[1].abs()) > 4.0 * end;
                if far(from) || far(to) {
                    continue;
                }
                let steps = (to[0] - from[0])
                    .abs()
                    .max((to[1] - from[1]).abs())
                    .ceil()
                    .max(1.0) as usize;
                for step in 0..=steps {
                    let share = step as f64 / steps as f64;
                    let [x, y, depth] = [0, 1, 2].map(|i| from[i] + (to[i] - from[i]) * share);
                    if cut.is_some_and(|cut| depth > cut + ON_THE_CUT_MM)
                        || !(0.0..end).contains(&x)
                        || !(0.0..end).contains(&y)
                    {
                        continue;
                    }
                    let (column, row) = (x as usize, y as usize);
                    // An edge lies on the border of what it belongs to, so
                    // the farthest of its neighbours says what hides it.
                    let behind = Self::around(column, row)
                        .map(|at| self.depth[at])
                        .fold(f64::INFINITY, f64::min);
                    if depth + slack < behind {
                        continue;
                    }
                    for at in Self::around(column, row) {
                        self.line[at] = self.line[at].max(line);
                    }
                }
            }
        }
    }

    /// Draws the part's outline: where it ends, where a section starts, and
    /// where one surface passes in front of another.
    fn outline(&mut self, frame: &Frame) {
        let jump = frame.across * 0.012;
        for (step, across) in [(1, true), (WIDE, false)] {
            for at in 0..WIDE * WIDE - step {
                let next = at + step;
                if across && next % WIDE == 0 {
                    continue;
                }
                let (here, there) = (self.shows[at], self.shows[next]);
                let border = here != there
                    || here != Shows::Ground
                        && at >= step
                        && self.shows[at - step] != Shows::Ground
                        && (self.depth[at - step] - 2.0 * self.depth[at] + self.depth[next]).abs()
                            > jump;
                if border {
                    self.line[at] = Line::Full;
                    self.line[next] = Line::Full;
                }
            }
        }
    }

    /// Lays the lines over the surfaces.
    fn ink(&mut self) {
        for (colour, line) in self.colour.iter_mut().zip(&self.line) {
            *colour = match line {
                Line::None => continue,
                Line::Lighter => over(*colour, LINE, LIGHTER),
                Line::Full => LINE,
            };
        }
    }

    /// A line of the axes, in pixels of the picture from its lower left.
    fn stroke(&mut self, from: [f64; 2], to: [f64; 2], colour: Colour) {
        let fine = FINE as f64;
        let [from, to] = [from, to].map(|end| end.map(|along| along * fine));
        let steps = (to[0] - from[0])
            .abs()
            .max((to[1] - from[1]).abs())
            .ceil()
            .max(1.0);
        for step in 0..=steps as usize {
            let share = step as f64 / steps;
            let [column, row] =
                [0, 1].map(|i| (from[i] + (to[i] - from[i]) * share).max(0.0) as usize);
            for at in Self::around(column.min(WIDE - 1), row.min(WIDE - 1)) {
                self.colour[at] = colour;
            }
        }
    }

    /// The part's axes in the lower left corner, each named where it
    /// points. One that points at the viewer or away is left out.
    fn axes(&mut self, camera: Camera) {
        const LENGTH: f64 = 32.0;
        const AWAY: f64 = 10.0;
        // Each letter's strokes, in a box from -1 to 1.
        const LETTERS: [&[[[f64; 2]; 2]]; 3] = [
            &[[[-1.0, -1.0], [1.0, 1.0]], [[-1.0, 1.0], [1.0, -1.0]]],
            &[
                [[-1.0, 1.0], [0.0, 0.0]],
                [[1.0, 1.0], [0.0, 0.0]],
                [[0.0, 0.0], [0.0, -1.0]],
            ],
            &[
                [[-1.0, 1.0], [1.0, 1.0]],
                [[1.0, 1.0], [-1.0, -1.0]],
                [[-1.0, -1.0], [1.0, -1.0]],
            ],
        ];
        let start = [40.0, 34.0];
        for axis in 0..3 {
            let along = [camera.right[axis], camera.up[axis]];
            let length = (along[0] * along[0] + along[1] * along[1]).sqrt();
            if length < 0.2 {
                continue;
            }
            let end = [0, 1].map(|i| start[i] + along[i] * LENGTH);
            self.stroke(start, end, AXES[axis]);
            let middle = [0, 1].map(|i| end[i] + along[i] / length * AWAY);
            for [from, to] in LETTERS[axis] {
                let place = |p: &[f64; 2]| [middle[0] + p[0] * 3.5, middle[1] + p[1] * 5.0];
                self.stroke(place(from), place(to), AXES[axis]);
            }
        }
    }

    /// The picture: red, green and blue of each pixel, from the top left.
    fn halved(&self) -> Vec<u8> {
        let mut pixels = Vec::with_capacity(SIDE * SIDE * 3);
        for row in (0..SIDE).rev() {
            for column in 0..SIDE {
                for part in 0..3 {
                    let sum: usize = (0..FINE * FINE)
                        .map(|i| {
                            let (up, along) = (row * FINE + i / FINE, column * FINE + i % FINE);
                            usize::from(self.colour[up * WIDE + along][part])
                        })
                        .sum();
                    let count = FINE * FINE;
                    pixels.push(((sum + count / 2) / count) as u8);
                }
            }
        }
        pixels
    }

    /// The part alone, on a ground that lets through what is behind it.
    fn cut_out(&self) -> CutOut {
        let covered = |at: usize| self.shows[at] != Shows::Ground || self.line[at] != Line::None;
        let mut low = [SIDE; 2];
        let mut high = [0; 2];
        for at in (0..WIDE * WIDE).filter(|at| covered(*at)) {
            for (side, along) in [at % WIDE / FINE, at / WIDE / FINE].into_iter().enumerate() {
                low[side] = low[side].min(along);
                high[side] = high[side].max(along + 1);
            }
        }
        let mut rgba = Vec::new();
        for row in (low[1]..high[1]).rev() {
            for column in low[0]..high[0] {
                let mut sum = [0usize; 3];
                let mut count = 0;
                for i in 0..FINE * FINE {
                    let at = (row * FINE + i / FINE) * WIDE + column * FINE + i % FINE;
                    if covered(at) {
                        count += 1;
                        for (sum, part) in sum.iter_mut().zip(self.colour[at]) {
                            *sum += usize::from(part);
                        }
                    }
                }
                let of_part = |sum: usize| (sum + count / 2).checked_div(count).unwrap_or(0) as u8;
                rgba.extend(sum.map(of_part));
                rgba.push((255 * count / (FINE * FINE)) as u8);
            }
        }
        CutOut {
            size: [0, 1].map(|side| high[side].saturating_sub(low[side])),
            rgba,
        }
    }
}

/// A part without its surroundings.
pub(crate) struct CutOut {
    /// How many pixels it is wide and high.
    pub size: [usize; 2],
    /// Red, green, blue and how much each pixel covers, from the top left.
    pub rgba: Vec<u8>,
}

/// Draws `solids` as `camera` sees them, without the axes and with nothing
/// behind them.
pub(crate) fn cut_out(solids: &[Solid<'_>], camera: Camera) -> CutOut {
    drawn(solids, camera, None).cut_out()
}

/// Draws `solids` as `camera` sees them, filling the picture. With `cut`,
/// the part is cut there, square to the way the camera looks, and what lies
/// before the cut is taken off: `cut` is a depth, larger towards the viewer.
pub(crate) fn draw(solids: &[Solid<'_>], camera: Camera, cut: Option<f64>) -> Vec<u8> {
    let mut drawing = drawn(solids, camera, cut);
    drawing.axes(camera);
    drawing.halved()
}

fn drawn(solids: &[Solid<'_>], camera: Camera, cut: Option<f64>) -> Drawing {
    let frame = Frame::around(camera, solids);
    let mut drawing = Drawing::new();
    for &solid in solids {
        drawing.add(solid, &frame, cut);
    }
    for solid in solids {
        drawing.edges(solid.mesh, &frame, cut);
    }
    drawing.outline(&frame);
    drawing.ink();
    drawing
}

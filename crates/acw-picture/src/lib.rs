//! Pictures of a part, drawn without a window (F-206): from the front, the
//! right, the top and the corner, and one section. The assistant looks at
//! them before it says that a build is done, and the preview card shows the
//! same ones to the user.
//!
//! The pictures are always made the same way: the same meshes give the same
//! pixels, on every computer (NF-09). The views are those of the viewport
//! (`ui/src/lib/viewport/views.ts`), without perspective. A part is drawn as
//! it was modeled, not as it prints or stands in the assembly, since that is
//! what the assistant's tools take.
//!
//! The same meshes go to other programs as one glTF file ([`gltf`], F-703).
//!
//! It is a crate of its own because it is arithmetic alone: it reads no
//! file, and a debug build can optimise it by itself.

pub mod gltf;
mod mesh;
mod plate;
mod raster;

use mesh::{Mesh, Point};
use raster::{Camera, Solid};

pub use plate::{Of, Plate, PlatePicture, Printed};
pub use raster::SIDE;

/// The most triangles that are drawn of one part. A picture shows no more of
/// a finer mesh, and the turn would wait for it.
pub const MAX_TRIANGLES: usize = 4_000_000;

/// Where a picture looks from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum View {
    /// Along +Y.
    Front,
    /// Along -X.
    Right,
    /// Along -Z.
    Top,
    /// From the corner between the front, the right and the top.
    Isometric,
    /// From the front, cut square to Y at this place in mm.
    SectionY(f64),
    /// From the right, cut square to X at this place in mm.
    SectionX(f64),
}

impl View {
    /// The name the window knows the view by.
    pub fn name(self) -> &'static str {
        match self {
            Self::Front => "front",
            Self::Right => "right",
            Self::Top => "top",
            Self::Isometric => "isometric",
            Self::SectionY(_) | Self::SectionX(_) => "section",
        }
    }
}

/// One mesh of the part: the bytes of its file, and whether it is of bought
/// parts, which stand in the part for reference (F-401).
#[derive(Debug, Clone, Copy)]
pub struct Body<'a> {
    pub file: &'a [u8],
    pub bought: bool,
}

/// One picture: a PNG file.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub view: View,
    pub png: Vec<u8>,
}

/// The pictures of one part.
#[derive(Debug, Clone, PartialEq)]
pub struct Pictures {
    /// The part's size along X, Y and Z, in mm.
    pub size_mm: [f64; 3],
    pub pictures: Vec<Picture>,
}

const FRONT: Camera = Camera {
    right: [1.0, 0.0, 0.0],
    up: [0.0, 0.0, 1.0],
    toward: [0.0, -1.0, 0.0],
};
const RIGHT: Camera = Camera {
    right: [0.0, 1.0, 0.0],
    up: [0.0, 0.0, 1.0],
    toward: [1.0, 0.0, 0.0],
};
const TOP: Camera = Camera {
    right: [1.0, 0.0, 0.0],
    up: [0.0, 1.0, 0.0],
    toward: [0.0, 0.0, 1.0],
};
/// From the part to where the isometric view looks from.
const CORNER: Point = [260.0, -260.0, 200.0];

/// How much longer the part has to be along Y than along X to be cut along
/// Y. A round part is as long along both but for the mesh's rounding, and is
/// always cut the same way.
const LONGER: f64 = 1.01;

/// The pictures of the part made of `bodies`. `None` for a part without a
/// body of its own, for one with more than [`MAX_TRIANGLES`], and when a
/// mesh cannot be read: a picture without a piece of the part would mislead.
pub fn of_part(bodies: &[Body<'_>]) -> Option<Pictures> {
    let meshes = read(bodies)?;
    let solids = solids(&meshes);
    let (low, high) = bounds(&solids)?;
    let pictures = views(low, high)
        .into_iter()
        .map(|(view, camera, cut)| {
            let pixels = raster::draw(&solids, camera, cut);
            let png = png([SIDE; 2], png::ColorType::Rgb, &pixels)?;
            Some(Picture { view, png })
        })
        .collect::<Option<_>>()?;
    Some(Pictures {
        size_mm: [0, 1, 2].map(|i| high[i] - low[i]),
        pictures,
    })
}

/// The part made of `bodies` from the corner, as a PNG file with nothing
/// around it and nothing behind it, so it stands on a light and on a dark
/// ground: for the gallery of ready-made parts. `None` as for [`of_part`].
pub fn cut_out(bodies: &[Body<'_>]) -> Option<Vec<u8>> {
    let meshes = read(bodies)?;
    let solids = solids(&meshes);
    bounds(&solids)?;
    let drawn = raster::cut_out(&solids, Camera::from(CORNER));
    png(drawn.size, png::ColorType::Rgba, &drawn.rgba)
}

/// The meshes of `bodies`, each with whether it is of bought parts.
fn read(bodies: &[Body<'_>]) -> Option<Vec<(Mesh, bool)>> {
    let meshes: Vec<(Mesh, bool)> = bodies
        .iter()
        .map(|body| Some((mesh::read(body.file)?, body.bought)))
        .collect::<Option<_>>()?;
    let triangles: usize = meshes.iter().map(|(mesh, _)| mesh.triangles.len()).sum();
    (triangles <= MAX_TRIANGLES).then_some(meshes)
}

fn solids(meshes: &[(Mesh, bool)]) -> Vec<Solid<'_>> {
    meshes
        .iter()
        .map(|(mesh, bought)| Solid {
            mesh,
            bought: *bought,
        })
        .collect()
}

/// The corners of the box around the part's own bodies, without the bought
/// parts in it.
fn bounds(solids: &[Solid<'_>]) -> Option<(Point, Point)> {
    let mut points = solids
        .iter()
        .filter(|s| !s.bought)
        .flat_map(|s| &s.mesh.points);
    let first = *points.next()?;
    Some(points.fold((first, first), |(low, high), point| {
        (
            [0, 1, 2].map(|i| f64::min(low[i], point[i])),
            [0, 1, 2].map(|i| f64::max(high[i], point[i])),
        )
    }))
}

/// The five views of a part between `low` and `high`: each with its camera,
/// and where its section is. The section goes through the middle, along the
/// longer of the part's sides, so it shows the most.
fn views(low: Point, high: Point) -> [(View, Camera, Option<f64>); 5] {
    let middle = [0, 1].map(|i| (low[i] + high[i]) / 2.0);
    let section = if high[1] - low[1] > (high[0] - low[0]) * LONGER {
        (View::SectionX(middle[0]), RIGHT, Some(middle[0]))
    } else {
        (View::SectionY(middle[1]), FRONT, Some(-middle[1]))
    };
    [
        (View::Front, FRONT, None),
        (View::Right, RIGHT, None),
        (View::Top, TOP, None),
        (View::Isometric, Camera::from(CORNER), None),
        section,
    ]
}

/// Pixels as a PNG file, always with the same settings.
fn png(size: [usize; 2], colour: png::ColorType, pixels: &[u8]) -> Option<Vec<u8>> {
    let [wide, high] = size.map(|side| u32::try_from(side).ok());
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, wide?, high?);
    encoder.set_color(colour);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Balanced);
    encoder.set_filter(png::Filter::Adaptive);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(pixels).ok()?;
    writer.finish().ok()?;
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use sha2::{Digest, Sha256};

    use super::*;
    use crate::mesh::tests::{block, joined, turned_out, written};

    /// The picture of `solids` from the view `name`.
    fn seen(solids: &[Solid<'_>], name: &str) -> Vec<u8> {
        let (low, high) = bounds(solids).unwrap();
        let (_, camera, cut) = views(low, high)
            .into_iter()
            .find(|(view, ..)| view.name() == name)
            .unwrap();
        raster::draw(solids, camera, cut)
    }

    fn own(mesh: &Mesh) -> Solid<'_> {
        Solid {
            mesh,
            bought: false,
        }
    }

    /// What a pixel shows, `x` and `y` from 0 to 1 over the part from its
    /// lower left. The part fills the picture's `wide` by `high` mm.
    fn at(pixels: &[u8], [wide, high]: [f64; 2], x: f64, y: f64) -> &'static str {
        let room = [SIDE as f64 - 48.0, SIDE as f64 - 24.0 - 84.0];
        let scale = f64::min(room[0] / wide, room[1] / high);
        let column = SIDE as f64 / 2.0 + (x - 0.5) * wide * scale;
        let row = SIDE as f64 - (84.0 + room[1] / 2.0 + (y - 0.5) * high * scale);
        let start = (row as usize * SIDE + column as usize) * 3;
        match pixels[start..start + 3] {
            [r, g, b] if r > 230 && g > 230 && b > 230 => "ground",
            [r, _, b] if r > 200 && b < 90 => "cut",
            [r, _, b] if b > r + 12 => "body",
            [r, g, b] if r < 60 && g < 60 && b < 60 => "line",
            _ => "bought",
        }
    }

    #[test]
    fn a_part_gets_five_pictures_that_are_the_same_every_time() {
        let part = joined(&[
            block([0.0, 0.0, 0.0], [40.0, 20.0, 5.0]),
            block([30.0, 0.0, 5.0], [40.0, 10.0, 25.0]),
        ]);
        let file = written(&part);
        let bodies = [Body {
            file: &file,
            bought: false,
        }];
        let drawn = of_part(&bodies).unwrap();
        assert_eq!(drawn.size_mm, [40.0, 20.0, 25.0]);
        let views: Vec<View> = drawn.pictures.iter().map(|p| p.view).collect();
        assert_eq!(
            views,
            [
                View::Front,
                View::Right,
                View::Top,
                View::Isometric,
                View::SectionY(10.0),
            ]
        );
        for picture in &drawn.pictures {
            assert!(picture.png.starts_with(b"\x89PNG\r\n\x1a\n"));
        }
        assert_eq!(of_part(&bodies), Some(drawn));
    }

    #[test]
    fn a_picture_has_the_same_pixels_on_every_computer() {
        // A corner that is no whole number, seen across the axes, and an
        // edge between smooth faces: what rounding could change.
        let mut part = joined(&[
            block([0.1, 0.3, 0.0], [40.7, 19.9, 5.3]),
            block([31.7, 0.3, 5.3], [40.7, 9.1, 24.9]),
        ]);
        part.edges[3].smooth = true;
        let mut pixels = Sha256::new();
        for name in ["front", "right", "top", "isometric", "section"] {
            pixels.update(seen(&[own(&part)], name));
        }
        let digest: String = pixels
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(
            digest,
            "e63f5175469e125d504b980f4efc5dda46725e68f30044f52bbea6ffe03ac3f1"
        );
    }

    #[test]
    fn a_cut_out_part_has_nothing_around_it() {
        // Twice as wide as it is high, seen from the corner.
        let part = joined(&[block([0.0, 0.0, 0.0], [40.0, 40.0, 5.0])]);
        let drawn = raster::cut_out(&[own(&part)], Camera::from(CORNER));
        let [wide, high] = drawn.size;
        assert_eq!(drawn.rgba.len(), wide * high * 4);
        assert!(wide > high && wide <= SIDE, "{wide} x {high}");
        let covers = |column: usize, row: usize| drawn.rgba[(row * wide + column) * 4 + 3];
        assert_eq!(covers(wide / 2, high / 2), 255, "the plate");
        for corner in [(0, 0), (wide - 1, 0), (0, high - 1), (wide - 1, high - 1)] {
            assert_eq!(covers(corner.0, corner.1), 0, "{corner:?}");
        }
        // It reaches each side.
        assert!((0..wide).any(|column| covers(column, 0) > 0));
        assert!((0..high).any(|row| covers(0, row) > 0));

        let file = written(&part);
        let bodies = [Body {
            file: &file,
            bought: false,
        }];
        assert!(cut_out(&bodies).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(cut_out(&[]), None);
    }

    #[test]
    fn an_edge_that_runs_far_away_is_left_out() {
        // A damaged file: such a line would take for ever to draw.
        let part = joined(&[block([0.0, 0.0, 0.0], [40.0, 20.0, 5.0])]);
        let mut damaged = joined(&[block([0.0, 0.0, 0.0], [40.0, 20.0, 5.0])]);
        let mut astray = damaged.edges[0].clone();
        astray.points[1] = [1e30; 3];
        damaged.edges.push(astray);
        for view in ["front", "isometric", "section"] {
            assert!(seen(&[own(&part)], view) == seen(&[own(&damaged)], view));
        }
    }

    #[test]
    fn each_view_shows_the_part_from_its_side() {
        // A plate with a rib on its right end, at the front.
        let part = joined(&[
            block([0.0, 0.0, 0.0], [40.0, 20.0, 5.0]),
            block([30.0, 0.0, 5.0], [40.0, 10.0, 25.0]),
        ]);
        let front = seen(&[own(&part)], "front");
        assert_eq!(at(&front, [40.0, 25.0], 0.9, 0.6), "body", "the rib");
        assert_eq!(at(&front, [40.0, 25.0], 0.2, 0.6), "ground");
        assert_eq!(at(&front, [40.0, 25.0], 0.2, 0.1), "body", "the plate");
        // From the right the front is on the left.
        let right = seen(&[own(&part)], "right");
        assert_eq!(at(&right, [20.0, 25.0], 0.2, 0.6), "body");
        assert_eq!(at(&right, [20.0, 25.0], 0.8, 0.6), "ground");
        // From above, the rib's inner edges are lines on the plate.
        let top = seen(&[own(&part)], "top");
        assert_eq!(at(&top, [40.0, 20.0], 0.75, 0.25), "line");
        assert_eq!(at(&top, [40.0, 20.0], 0.75, 0.75), "body");
        assert_ne!(seen(&[own(&part)], "isometric"), top);
    }

    #[test]
    fn a_section_shows_the_material_it_goes_through_and_what_is_behind() {
        // A closed box with a hollow in it, and a rib behind the cut.
        let part = joined(&[
            block([0.0, 0.0, 0.0], [40.0, 20.0, 20.0]),
            turned_out(block([10.0, 5.0, 5.0], [30.0, 15.0, 15.0])),
            block([0.0, 15.0, 20.0], [10.0, 20.0, 40.0]),
        ]);
        let cut = seen(&[own(&part)], "section");
        let size = [40.0, 40.0];
        assert_eq!(at(&cut, size, 0.1, 0.1), "cut", "the wall");
        assert_eq!(at(&cut, size, 0.5, 0.25), "body", "the hollow's back");
        assert_eq!(at(&cut, size, 0.1, 0.75), "body", "the rib behind");
        assert_eq!(at(&cut, size, 0.75, 0.75), "ground");
        assert_eq!(at(&cut, size, 0.25, 0.25), "line", "the hollow's edge");
        // From outside, nothing of the hollow shows.
        let front = seen(&[own(&part)], "front");
        assert_eq!(at(&front, size, 0.25, 0.25), "body");
    }

    #[test]
    fn a_face_on_the_section_belongs_to_the_half_behind_it() {
        // One block ends at the cut, the other starts there.
        let ends = joined(&[
            block([0.0, 0.0, 0.0], [20.0, 10.0, 10.0]),
            block([20.0, 10.0, 0.0], [40.0, 20.0, 10.0]),
        ]);
        let cut = seen(&[own(&ends)], "section");
        assert_eq!(at(&cut, [40.0, 10.0], 0.25, 0.5), "ground", "taken off");
        assert_eq!(at(&cut, [40.0, 10.0], 0.75, 0.5), "body", "not cut");
    }

    #[test]
    fn a_part_is_cut_along_its_longer_side() {
        let view = |x: f64, y: f64| views([0.0; 3], [x, y, 5.0])[4].0;
        assert_eq!(view(40.0, 20.0), View::SectionY(10.0));
        assert_eq!(view(20.0, 40.0), View::SectionX(10.0));
        // A round part, whose mesh is a hair longer along Y.
        assert_eq!(view(40.0, 40.0001), View::SectionY(20.00005));
    }

    #[test]
    fn a_bought_part_is_grey_and_a_picture_needs_a_part_of_its_own() {
        let plate = block([0.0, 0.0, 0.0], [40.0, 20.0, 20.0]);
        let screw = block([10.0, 5.0, 20.0], [30.0, 15.0, 40.0]);
        let both = [
            own(&plate),
            Solid {
                mesh: &screw,
                bought: true,
            },
        ];
        let size = [40.0, 40.0];
        let front = seen(&both, "front");
        assert_eq!(at(&front, size, 0.5, 0.25), "body");
        assert_eq!(at(&front, size, 0.5, 0.75), "bought");
        let cut = seen(&both, "section");
        assert_eq!(at(&cut, size, 0.5, 0.25), "cut");
        assert_eq!(at(&cut, size, 0.5, 0.75), "bought");

        let (plate, screw) = (written(&plate), written(&screw));
        let body = |file, bought| Body { file, bought };
        // The size is the part's own, without the screw.
        let drawn = of_part(&[body(&plate, false), body(&screw, true)]).unwrap();
        assert_eq!(drawn.size_mm, [40.0, 20.0, 20.0]);
        assert_eq!(of_part(&[body(&screw, true)]), None);
        assert_eq!(of_part(&[]), None);
        // A mesh that cannot be read leaves no picture with a hole in it.
        assert_eq!(
            of_part(&[body(&plate, false), body(&screw[..40], true)]),
            None
        );
    }
}

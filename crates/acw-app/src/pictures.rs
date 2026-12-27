//! The pictures of a part (F-206): the meshes the worker left in the
//! project's cache, drawn by [`acw_picture`]. The assistant looks at them
//! before it says that a build is done, and the preview card shows them to
//! the user.

use std::path::Path;

use acw_agent::Look;
use acw_agent::look::{MAX_LOOK_PARTS, Picture, Pictured, View};
use acw_gateway::{Image, MediaType};
use acw_picture::Body;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde::Serialize;

use crate::workbench::{MeshState, PartMesh};

/// The pictures of a build, for the preview card.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LookView {
    pub parts: Vec<PicturedView>,
    /// The other parts the build changed.
    pub others: Vec<String>,
}

/// The pictures of one part.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PicturedView {
    pub part: String,
    pub pictures: Vec<PictureView>,
}

/// One picture.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PictureView {
    /// `front`, `right`, `top`, `isometric` or `section`.
    pub view: &'static str,
    /// Where a section cuts: the axis it is square to, and the place on it.
    pub cut: Option<CutView>,
    /// The PNG file in base64.
    pub png: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct CutView {
    pub axis: &'static str,
    pub at_mm: f64,
}

impl From<Look> for LookView {
    fn from(look: Look) -> Self {
        let picture = |picture: Picture| PictureView {
            view: picture.view.name(),
            cut: match picture.view {
                View::SectionX(at_mm) => Some(CutView { axis: "X", at_mm }),
                View::SectionY(at_mm) => Some(CutView { axis: "Y", at_mm }),
                View::Front | View::Right | View::Top | View::Isometric => None,
            },
            png: BASE64.encode(&picture.image.bytes),
        };
        Self {
            parts: look
                .parts
                .into_iter()
                .map(|pictured| PicturedView {
                    part: pictured.part,
                    pictures: pictured.pictures.into_iter().map(picture).collect(),
                })
                .collect(),
            others: look.others,
        }
    }
}

/// The pictures of the parts a build changed, as it leaves them: the first
/// [`MAX_LOOK_PARTS`] of `parts`, and the names of the others, such as one
/// that has no mesh. A part of sketches alone has nothing to see yet.
pub fn of_build(project: &Path, parts: &[PartMesh]) -> Look {
    let mut look = Look::default();
    for part in parts {
        let whole = part.state == MeshState::Ready && part.error.is_none();
        if whole && part.bodies.iter().all(|body| body.standard_part) {
            continue;
        }
        let room = look.parts.len() < MAX_LOOK_PARTS;
        match room.then(|| of_part(project, part)).flatten() {
            Some(pictured) => look.parts.push(pictured),
            None => look.others.push(part.part.clone()),
        }
    }
    look
}

/// The pictures of `part`, as modeled, from the cache of the project at
/// `project`. `None` for a part without a body, and when one of its meshes
/// is missing or cannot be read.
fn of_part(project: &Path, part: &PartMesh) -> Option<Pictured> {
    if part.error.is_some() {
        return None;
    }
    let files: Vec<Vec<u8>> = part
        .bodies
        .iter()
        .map(|body| {
            let (status, bytes) = crate::mesh::serve(Some(project), &body.handle);
            status.is_success().then_some(bytes)
        })
        .collect::<Option<_>>()?;
    let bodies: Vec<Body<'_>> = files
        .iter()
        .zip(&part.bodies)
        .map(|(file, body)| Body {
            file,
            bought: body.standard_part,
        })
        .collect();
    let drawn = acw_picture::of_part(&bodies)?;
    Some(Pictured {
        part: part.part.clone(),
        size_mm: drawn.size_mm,
        pictures: drawn
            .pictures
            .into_iter()
            .map(|picture| Picture {
                view: picture.view,
                image: Image {
                    media_type: MediaType::Png,
                    bytes: picture.png.into(),
                },
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::BodyMesh;

    /// A part whose meshes are not in any cache.
    fn part(name: &str, state: MeshState, bought: &[bool], error: Option<&str>) -> PartMesh {
        PartMesh {
            part: name.into(),
            state,
            bodies: bought
                .iter()
                .map(|bought| BodyMesh {
                    body: "body".into(),
                    standard_part: *bought,
                    handle: "0".repeat(64),
                    triangles: 12,
                    faces: Vec::new(),
                    edges: Vec::new(),
                    open: false,
                })
                .collect::<Vec<_>>()
                .into(),
            error: error.map(str::to_string),
        }
    }

    #[test]
    fn a_changed_part_that_cannot_be_drawn_is_named() {
        use MeshState::{Building, Failed, Ready};
        let dir = tempfile::TempDir::new().unwrap();
        let look = of_build(
            dir.path(),
            &[
                part("sketches", Ready, &[], None),
                part("screws", Ready, &[true], None),
                part("no_mesh", Ready, &[], Some("body: the mesher failed")),
                part("waits", Building, &[], None),
                part("broken", Failed, &[], Some("the fillet is too large")),
                part("lost_file", Ready, &[false], None),
            ],
        );
        assert!(look.parts.is_empty());
        assert_eq!(look.others, ["no_mesh", "waits", "broken", "lost_file"]);
    }
}

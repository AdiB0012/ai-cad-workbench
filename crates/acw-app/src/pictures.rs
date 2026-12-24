//! The pictures of a part (F-206): the meshes the worker left in the
//! project's cache, drawn by [`acw_picture`]. The assistant looks at them
//! before it says that a build is done, and the preview card shows them to
//! the user.

use std::path::Path;

use acw_agent::look::{Picture, Pictured};
use acw_gateway::{Image, MediaType};
use acw_picture::Body;

use crate::workbench::PartMesh;

/// The pictures of `part`, as modeled, from the cache of the project at
/// `project`. `None` for a part without a body, and when one of its meshes
/// is missing or cannot be read.
pub fn of_part(project: &Path, part: &PartMesh) -> Option<Pictured> {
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

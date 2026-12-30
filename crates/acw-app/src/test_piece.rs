//! The test piece the user looks at (F-513): the blocks it is made of, with
//! a picture of each, and what a print of it says about the real parts.
//!
//! The window asks for it when the user picks a hole, a seat or a joint, and
//! again once the model changes. The workbench remembers the choice for as
//! long as the form is open, so that the slicer works its print time out
//! ([`crate::slicing`]). Nothing of it is in the project.

use std::path::Path;

use acw_core::test_piece::Side;
use acw_picture::Body;
use acw_tools::ToolError;
use acw_tools::geometry::{Block, TestPiece};
use acw_tools::test_piece::{Asked, Tried};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::refusal::Refusal;
use crate::workbench::{BodyMesh, PartMesh};

/// A hole, a seat or one side of a joint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SideId {
    pub part: String,
    pub feature: String,
}

impl From<&Side> for SideId {
    fn from(side: &Side) -> Self {
        Self {
            part: side.part.clone(),
            feature: side.feature.clone(),
        }
    }
}

/// What the user picked, as the tools take it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub part: String,
    pub feature: String,
    #[serde(default)]
    pub point: Option<String>,
    #[serde(default)]
    pub with: Option<SideId>,
}

impl From<Choice> for Asked {
    fn from(choice: Choice) -> Self {
        Self {
            side: Side::new(&choice.part, &choice.feature),
            point: choice.point,
            with: choice.with.map(|with| Side::new(&with.part, &with.feature)),
        }
    }
}

/// The test piece as the window shows it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct TestPieceView {
    /// The blocks, and the loose pin or key that goes with them.
    pub blocks: Vec<BlockView>,
    /// What the print is reported on.
    pub tries: Vec<TriedView>,
    /// Every feature that could be the other side of the joint, the
    /// likeliest first.
    pub others: Vec<SideId>,
    /// The other side, where it is made for another printer or material and
    /// so is no block of this one.
    pub left_out: Option<SideId>,
    /// Printer, nozzle, material and plate.
    pub made_for: Option<String>,
    /// Why there is none. Everything else is empty then.
    pub error: Option<Refusal>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BlockView {
    pub part: String,
    /// What it is cut round. `None` for a pin or a key, which prints whole.
    pub feature: Option<String>,
    pub size_mm: [f64; 3],
    /// Whether it hangs over, so that it prints with supports.
    pub supports: bool,
    /// The block from the corner as it lies on the plate: a PNG file in
    /// base64 with nothing behind it. `None` when it cannot be drawn.
    pub png: Option<String>,
}

/// A hole, a seat or a joint the test piece shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TriedView {
    pub part: String,
    pub feature: String,
    /// What it is: a hole's kind, such as `bearing_seat`, or a joint's
    /// feature type, such as `pin`.
    pub kind: &'static str,
    /// The standard size a hole by kind names, such as `608`.
    pub size: Option<String>,
    pub drawn_mm: f64,
}

/// The view of `piece`, with the meshes from the cache of the project at
/// `project`.
pub fn view(project: &Path, piece: &TestPiece) -> TestPieceView {
    let trial = &piece.trial;
    TestPieceView {
        blocks: piece
            .blocks
            .iter()
            .map(|block| BlockView {
                part: block.part.clone(),
                feature: block.feature.clone(),
                size_mm: block.size_mm,
                supports: block.supports,
                png: picture(project, block).map(|png| BASE64.encode(png)),
            })
            .collect(),
        tries: trial
            .tried
            .iter()
            .map(|Tried { part, point }| TriedView {
                part: part.clone(),
                feature: point.feature.clone(),
                kind: point.kind,
                size: point.size.clone(),
                drawn_mm: point.basis.drawn_mm,
            })
            .collect(),
        others: trial.others.iter().map(SideId::from).collect(),
        left_out: trial.left_out.as_ref().map(SideId::from),
        made_for: Some(piece.target.made_for()),
        error: None,
    }
}

/// The view where there is no test piece.
pub fn refused(err: ToolError) -> TestPieceView {
    TestPieceView {
        error: Some(err.into()),
        ..TestPieceView::default()
    }
}

/// The block as it lies, as a PNG file.
fn picture(project: &Path, block: &Block) -> Option<Vec<u8>> {
    drawn(project, &block.part, &block.built)
}

fn drawn(project: &Path, part: &str, built: &Value) -> Option<Vec<u8>> {
    let bodies = PartMesh::built(part.to_string(), built).bodies;
    let files: Vec<(Vec<u8>, &BodyMesh)> = bodies
        .iter()
        .map(|body| {
            let (status, bytes) = crate::mesh::serve(Some(project), &body.handle);
            status.is_success().then_some((bytes, body))
        })
        .collect::<Option<_>>()?;
    let bodies: Vec<Body<'_>> = files
        .iter()
        .map(|(file, body)| Body {
            file,
            bought: body.standard_part,
        })
        .collect();
    acw_picture::cut_out(&bodies)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_choice_is_read_as_the_window_sends_it() {
        let choice: Choice = serde_json::from_value(json!({
            "part": "mount", "feature": "hinge", "point": null,
            "with": { "part": "arm", "feature": "axle" }
        }))
        .unwrap();
        let asked = Asked::from(choice);
        assert_eq!(asked.side, Side::new("mount", "hinge"));
        assert_eq!(asked.with, Some(Side::new("arm", "axle")));
        let extra = json!({ "part": "mount", "feature": "hinge", "side_mm": 3 });
        assert!(serde_json::from_value::<Choice>(extra).is_err());
    }

    #[test]
    fn a_block_whose_mesh_is_gone_has_no_picture() {
        let dir = tempfile::TempDir::new().unwrap();
        let lost = json!({ "bodies": { "main": { "mesh": {
            "handle": "0".repeat(64), "triangles": 12, "faces": [] } } } });
        assert_eq!(drawn(dir.path(), "mount", &lost), None);
    }
}

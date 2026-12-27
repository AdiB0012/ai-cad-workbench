//! The project's export resolution as its settings page shows it (F-702):
//! what each choice promises, what it makes of a screw's hole, and what the
//! selected part comes to at each.
//!
//! The first two are arithmetic and stand in every snapshot. The third takes
//! three meshes of the part, so the window asks for it, and the second
//! geometry worker answers, which keeps no rebuild waiting (NF-05).

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use acw_core::rebuild::request_key;
use acw_core::{ProjectState, Resolution};
use acw_rules::hole::{self, HoleKind};
use acw_rules::standard;
use acw_tools::resolution::asked;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::geometry::{CHECKS_LIMIT, files_dirs};
use crate::imports::Looker;
use crate::workbench::Failure;

/// The worker's method that says what a part comes to at some resolutions.
pub const SIZES: &str = "export_sizes";

/// The three meshes of a large part may take as long as its checks do.
const SIZES_LIMIT: Duration = CHECKS_LIMIT;

/// How many answers are kept: the page asks again each time it shows.
const KEPT: usize = 16;

/// The screw whose hole the page draws: the one most parts are held by.
const SCREW: &str = "M3";

/// The project's export resolution and what it can be instead.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResolutionView {
    pub now: Resolution,
    /// Every resolution, the finest first.
    pub choices: Vec<Choice>,
    /// The clearance hole of a common screw, from the fit table of what the
    /// project is made for. `None` while it is made for nothing.
    pub hole: Option<ScrewHole>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Choice {
    pub id: Resolution,
    /// The farthest a triangle may lie from the true surface.
    pub max_error_mm: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ScrewHole {
    /// The screw's size, such as `M3`.
    pub screw: String,
    pub screw_d_mm: f64,
    /// The hole as the model has it.
    pub hole_d_mm: f64,
    /// The hole in a file of each resolution, as `choices` lists them.
    pub cut: Vec<CutHole>,
}

/// A round hole as triangles make it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CutHole {
    /// How many flat sides it has.
    pub sides: u32,
    /// The largest round pin that goes through between them.
    pub admits_mm: f64,
}

/// What the settings page shows of `model`.
pub fn view(model: &ProjectState) -> ResolutionView {
    ResolutionView {
        now: model.export_resolution(),
        choices: Resolution::ALL
            .into_iter()
            .map(|id| Choice {
                id,
                max_error_mm: id.max_error_mm(),
            })
            .collect(),
        hole: screw_hole(model),
    }
}

fn screw_hole(model: &ProjectState) -> Option<ScrewHole> {
    let target = acw_tools::target::pinned(model, model.default_target()?).ok()?;
    let parts = standard::builtin().ok()?;
    let sized = hole::hole(parts, HoleKind::Clearance, SCREW, &target.fit_table).ok()?;
    let hole_d_mm = sized.diameter_mm;
    Some(ScrewHole {
        screw: SCREW.to_string(),
        screw_d_mm: sized.held_mm,
        hole_d_mm,
        cut: Resolution::ALL
            .into_iter()
            .map(|resolution| CutHole {
                sides: resolution.sides(hole_d_mm),
                admits_mm: resolution.admits_mm(hole_d_mm),
            })
            .collect(),
    })
}

/// What a part comes to at one resolution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportSize {
    pub id: Resolution,
    /// The farthest a triangle of this part lies from the true surface. It
    /// is above what the resolution promises where the kernel cannot keep to
    /// it, which is at the finest one only.
    pub max_error_mm: f64,
    pub triangles: u64,
    /// The size of its files, by their extension.
    pub bytes: FileBytes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileBytes {
    #[serde(rename = "3mf")]
    pub three_mf: u64,
    pub stl: u64,
}

/// The sizes worked out so far, by the request of the part they are of.
#[derive(Default)]
pub struct Sizes {
    kept: Mutex<VecDeque<(String, Vec<ExportSize>)>>,
}

impl Sizes {
    /// What the part of the `rebuild_part` request `request` comes to at
    /// every resolution, the finest first. `root` is its project's folder.
    pub async fn of(
        &self,
        looker: &Looker,
        root: &Path,
        request: &Value,
    ) -> Result<Vec<ExportSize>, Failure> {
        let key = request_key(request);
        if let Some(sizes) = self.kept(&key) {
            return Ok(sizes);
        }
        let mut call = request.as_object().cloned().unwrap_or_else(Map::new);
        call.insert("files_dirs".into(), json!(files_dirs(root)));
        call.insert(
            "resolutions".into(),
            Resolution::ALL.into_iter().map(asked).collect(),
        );
        let answer = looker
            .ask(SIZES, &Value::Object(call), SIZES_LIMIT)
            .await?
            .map_err(|err| none(err.to_string()))?;
        let sizes = read(&answer).ok_or_else(|| none("the worker did not say the sizes"))?;
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.truncate(KEPT - 1);
        kept.push_front((key, sizes.clone()));
        Ok(sizes)
    }

    fn kept(&self, key: &str) -> Option<Vec<ExportSize>> {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let (_, sizes) = kept.iter().find(|(of, _)| of == key)?;
        Some(sizes.clone())
    }
}

/// Why there are no sizes: the part does not rebuild, has no body or is too
/// large for the time there is.
pub fn none(why: impl Into<String>) -> Failure {
    Failure::new("export_sizes", why)
}

fn read(answer: &Value) -> Option<Vec<ExportSize>> {
    let sizes = answer.get("sizes")?.as_array()?;
    if sizes.len() != Resolution::ALL.len() {
        return None;
    }
    Resolution::ALL
        .into_iter()
        .zip(sizes)
        .map(|(id, size)| {
            Some(ExportSize {
                id,
                max_error_mm: size.get("max_error_mm")?.as_f64()?,
                triangles: size.get("triangles")?.as_u64()?,
                bytes: FileBytes::deserialize(size.get("bytes")?).ok()?,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use acw_core::ChangeSet;

    use super::*;

    fn made_for(material: &str) -> ProjectState {
        let catalog = acw_print::Catalog::builtin().unwrap();
        let mut selection = catalog.default_selection("bambu-lab-p1s").unwrap();
        selection.material = material.into();
        let target = catalog.resolve(&selection).unwrap();
        let mut state = ProjectState::new();
        state
            .apply(
                &ChangeSet::default()
                    .set_target(&target.name(), serde_json::to_value(&target).unwrap())
                    .set_default_target(Some(&target.name())),
            )
            .unwrap();
        state
    }

    #[test]
    fn the_page_shows_the_hole_of_the_project_s_own_fit_table() {
        let mut state = made_for("pla");
        let shown = view(&state);
        assert_eq!(shown.now, Resolution::Fine);
        assert_eq!(shown.choices.len(), 3);
        let hole = shown.hole.unwrap();
        assert_eq!(hole.screw, "M3");
        // 3 mm and the 0.4 mm of air on each side a default table gives.
        assert!((hole.hole_d_mm - 3.8).abs() < 1e-9, "{hole:?}");
        let sides: Vec<u32> = hole.cut.iter().map(|cut| cut.sides).collect();
        assert_eq!(sides, [144, 48, 24]);
        for cut in &hole.cut {
            assert!(cut.admits_mm < hole.hole_d_mm && cut.admits_mm > hole.screw_d_mm);
        }
        state
            .apply(&ChangeSet::default().set_export_resolution(Resolution::Coarse))
            .unwrap();
        assert_eq!(view(&state).now, Resolution::Coarse);
        // A project made for nothing has no fit table to take a hole from.
        assert_eq!(view(&ProjectState::new()).hole, None);
    }

    #[test]
    fn an_answer_that_lacks_a_size_is_none() {
        let size = json!({ "max_error_mm": 0.01, "triangles": 12,
                           "bytes": { "3mf": 900, "stl": 684 } });
        let whole = json!({ "part": "a", "sizes": [size, size, size] });
        let read_back = read(&whole).unwrap();
        assert_eq!(read_back[2].id, Resolution::Coarse);
        assert_eq!(read_back[0].bytes.three_mf, 900);
        assert_eq!(read(&json!({ "part": "a", "sizes": [size, size] })), None);
        assert_eq!(
            read(&json!({ "part": "a", "sizes": [size, size, {}] })),
            None
        );
        assert_eq!(read(&json!({})), None);
    }
}

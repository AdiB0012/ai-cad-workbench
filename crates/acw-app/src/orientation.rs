//! How each part lies on the plate, as the issues panel shows it (F-506;
//! architecture, "Checks and targets").
//!
//! The choice is the user's and is kept with the part. The gate scores the
//! ways a part could lie; the panel lists the best few and picks one with a
//! click. Nothing here turns a part over by itself.

use acw_checks::orientation::Way;
use acw_core::ProjectState;
use acw_rules::orientation::Up;
use acw_tools::ToolError;
use acw_tools::geometry::{PartChecked, PartOrientations};
use acw_tools::tools::score_orientations::few;
use serde::Serialize;

/// How a part lies on the plate, and how it could.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct OrientationView {
    /// The face it was laid on.
    pub face: Option<String>,
    /// The direction of the model that points up, for a part that lies on no
    /// named face: `+Z` as modeled.
    pub up: Option<String>,
    /// The axis the user named as the main load: `X`, `Y` or `Z`.
    pub load: Option<String>,
    /// Why it cannot lie on `face`, in the core's words, such as `it is not
    /// flat`.
    pub lost: Option<String>,
    /// The best few ways, the best first, with the part as modeled and the
    /// way it lies now. Empty while they are not scored.
    pub ways: Vec<Way>,
    /// Whether the first of `ways` is worth turning the part for.
    pub better: bool,
    /// Whether the ways wait for the worker.
    pub scoring: bool,
}

impl OrientationView {
    /// How `part` of `state` was laid down. Its ways come with
    /// [`OrientationView::score`].
    pub fn of(state: &ProjectState, part: &str) -> Self {
        let orientation = acw_tools::orientation::of(state, part).unwrap_or_default();
        let up = match orientation.face {
            Some(_) => None,
            None => Some(orientation.up.unwrap_or(Up::PlusZ).name().to_string()),
        };
        Self {
            face: orientation.face,
            up,
            load: orientation.load.map(|axis| axis.name().to_string()),
            ..Self::default()
        }
    }

    /// Takes the ways `found` for the part whose checks are `checked`. They
    /// wait until the checks have ended. A part the worker could not check
    /// has none, and is not tried: the checks say what is wrong with it. One
    /// that lost its face is, since it needs another way. What the worker
    /// could not measure is not tried again until the part changes.
    pub fn score(&mut self, found: Result<PartOrientations, ToolError>, checked: &PartChecked) {
        let Ok(found) = found else {
            return;
        };
        self.lost = found.lost.map(|lost| lost.why);
        match found.ways {
            None if found.failed.is_some() => {}
            None => {
                let checked = checked.waiting.is_empty() && checked.failed.is_none();
                self.scoring = checked || self.lost.is_some();
            }
            Some(ways) => {
                self.ways = few(ways);
                let now = self.ways.iter().find(|way| way.chosen);
                self.better = match (self.ways.first(), now) {
                    (Some(best), Some(now)) => best.beats(now),
                    // It lies in none of the ways: its face is gone.
                    (Some(_), None) => self.lost.is_some(),
                    (None, _) => false,
                };
            }
        }
    }
}

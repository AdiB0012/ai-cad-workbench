//! How fine the project's 3MF and STL exports are (F-702; architecture,
//! "Worker API", `export`): what the user picks, what the worker is asked
//! for, and what a file's name says of it. The numbers are
//! [`acw_core::Resolution`]'s.

use acw_core::{ChangeSet, Resolution};
use serde_json::{Value, json};

use crate::envelope::Outcome;
use crate::tools::set_export_resolution::{ResolutionMeasure, SetExportResolutionInput};

/// The worker's `resolution` for an export. `None` at the finest, which is
/// what the worker does without one, so such a request stays as it always
/// was (NF-09).
pub fn worker_field(resolution: Resolution) -> Option<Value> {
    (resolution != Resolution::Fine).then(|| asked(resolution))
}

/// `resolution` in the worker's numbers.
pub fn asked(resolution: Resolution) -> Value {
    json!({
        "max_error_mm": resolution.max_error_mm(),
        "max_turn_deg": resolution.max_turn_deg(),
    })
}

/// What a file's name says after the version: nothing at the finest, else
/// the resolution's name. So two resolutions of one version are two files.
pub fn tag(resolution: Resolution) -> String {
    match resolution {
        Resolution::Fine => String::new(),
        Resolution::Standard | Resolution::Coarse => format!("-{}", resolution.name()),
    }
}

/// `set_export_resolution@1`. It is no geometry, so it affects no part
/// (AD-14).
pub(crate) fn set(input: SetExportResolutionInput) -> Outcome {
    let resolution = Resolution::from(input.resolution);
    let mut outcome = Outcome::measured(&ResolutionMeasure {
        resolution: input.resolution,
        max_error_mm: resolution.max_error_mm(),
    });
    let change = ChangeSet::default().set_export_resolution(resolution);
    outcome.change = serde_json::to_value(change).ok();
    outcome
}

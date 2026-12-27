//! The file a slicer works a part's print time out from (F-510;
//! architecture, "Print time and cost").
//!
//! It is the 3MF of `export_slicer_3mf@1`: the part as it lies, in its
//! place on the plate. But no one keeps it, so it goes to the project's
//! cache alone and never to `exports/`. The second worker writes it while
//! the model is free ([`super::Aside`]), after the part's checks.

use acw_core::ProjectState;
use acw_print::Target;
use serde_json::Value;

use super::aside::Question;
use super::checks::Failed;
use super::{Gate, Run};
use crate::error::ToolError;
use crate::resolution;

/// A part as a slicer gets it.
#[derive(Debug, Clone, PartialEq)]
pub struct ToSlice {
    /// The part's version, how fine its triangles are, how it lies, and what
    /// its target puts in the file. A part with the same key gives the same
    /// file.
    pub key: String,
    /// What it is made for.
    pub target: Target,
    /// Whether its box, as it lies, is within the printer's limits. One that
    /// reaches into an exclusion zone may still clear it with its outline
    /// (F-802), so the slicer says.
    pub fits: bool,
    /// The file's name in the project's cache, or why there is none. `None`
    /// while it is still to be written.
    pub file: Option<Result<String, ToolError>>,
}

impl Gate {
    /// `part` of `state` as a slicer gets it, from what the gate kept.
    /// `None` for a part that cannot be printed as it is, since it is made
    /// for nothing, does not rebuild or cannot lie as the user laid it, and
    /// for one whose rebuild is not kept.
    pub fn to_slice(&mut self, state: &ProjectState, part: &str) -> Option<ToSlice> {
        Some(self.slicer_file(state, part, Run::Kept)?.0)
    }

    /// What the worker is to be asked for the file of `part`, for a caller
    /// that lets go of the model meanwhile ([`super::Aside`]). A rebuild that
    /// is not kept is made now. `None` when there is nothing to ask.
    pub fn slicer_file_question(&mut self, state: &ProjectState, part: &str) -> Option<Question> {
        self.slicer_file(state, part, Run::Rebuild)?.1
    }

    /// Lets go of every file, so that each is written again: one may be
    /// gone from the cache, or may not have been written.
    pub fn forget_slicer_files(&mut self) {
        self.files = acw_checks::Kept::default();
    }

    /// Lets go of the file with this [`ToSlice::key`], whose part was sliced:
    /// the caller deletes it.
    pub fn forget_slicer_file(&mut self, key: &str) {
        self.files.forget(key);
    }

    fn slicer_file(
        &mut self,
        state: &ProjectState,
        part: &str,
        run: Run,
    ) -> Option<(ToSlice, Option<Question>)> {
        let request = self.wanted(state, part).ok()?;
        let (name, target) = Self::target_of(state, part).ok()?;
        let rebuilt = match run {
            Run::Kept => self.kept(request.key())?,
            Run::Rebuild | Run::All => self.rebuild(&request),
        }
        .ok()?;
        if acw_checks::orientation::lost(&rebuilt).is_some() {
            return None;
        }
        // A part without a body has no box, and nothing to print.
        let size = acw_checks::orientation::print_size(&rebuilt).ok()?;
        let (_, layout) = super::on_plate(state, part, &request, &rebuilt, &name, &target);
        let fine = resolution::tag(state.export_resolution());
        let key = format!("{}{fine} {} {layout}", request.version(), request.lies());
        let file = self.files.get(&key);
        let question = file.is_none().then(|| {
            Question::slicer_file(
                part,
                &request.request,
                &layout,
                state.export_resolution(),
                &key,
            )
        });
        let part = ToSlice {
            key,
            fits: target.printer.usable.fit(size).excess_mm == [0.0; 3],
            target,
            file: file.map(|kept| kept.map_err(|failed: Failed| failed.err)),
        };
        Some((part, question))
    }
}

/// The name of the file in the worker's answer to its export.
pub(super) fn file_name(answer: &Value) -> Option<String> {
    Some(answer.get("file")?.as_str()?.to_owned())
}

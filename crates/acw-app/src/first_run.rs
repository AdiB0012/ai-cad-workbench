//! The first-run guide (spec section 7, "First run"): from the first start
//! to a motor mount the user can print (AC-16).
//!
//! The guide's steps show what the other slices say: the printer and the
//! model in use, the open project and its parts, the fit tables. The core
//! keeps only what no other slice knows: whether the guide is open, and
//! how long the first printable part took (NF-18). Both stay in the
//! settings file on this computer; nothing is sent (NF-16).

use std::path::Path;
use std::time::UNIX_EPOCH;

use acw_core::ProjectState;
use acw_core::lifecycle::Status;
use acw_core::rebuild::part_version;
use acw_store::layout;
use serde::{Deserialize, Serialize};

use crate::settings::AppSettings;
use crate::workbench::PartView;

/// The guide as the settings file keeps it. A settings file without it is
/// from before the guide: the app was in use already, so the guide opens
/// only when the user asks for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirstRun {
    /// Whether the window shows the guide.
    pub open: bool,
    /// When the app first started, in seconds since 1970-01-01. `None` for
    /// a guide the user opened in an app that was in use before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started: Option<u64>,
    /// How many seconds after the first start the first part was
    /// Print-ready (NF-18, AC-16). `None` until then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub printable_s: Option<u64>,
}

impl FirstRun {
    /// The guide of an app that starts for the first time, at `now`.
    pub fn started(now: u64) -> Self {
        Self {
            open: true,
            started: Some(now),
            printable_s: None,
        }
    }

    /// The guide `kept`, opened or closed. Its measured time stays.
    pub fn shown(kept: Option<Self>, open: bool) -> Self {
        Self {
            open,
            ..kept.unwrap_or(Self {
                open,
                started: None,
                printable_s: None,
            })
        }
    }

    /// When the first start was, while the time to the first printable
    /// part is still to be measured.
    pub fn measuring(&self) -> Option<u64> {
        self.started.filter(|_| self.printable_s.is_none())
    }
}

/// What the window shows of the guide.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct FirstRunView {
    /// Whether the guide is open.
    pub open: bool,
    /// Whether the user picked the printer new projects start with; until
    /// then they start with the built-in default (F-500).
    pub printer_picked: bool,
    /// Seconds from the first start to the first Print-ready part.
    pub printable_s: Option<u64>,
}

/// The guide as `settings` hold it.
pub fn view(settings: &AppSettings) -> FirstRunView {
    FirstRunView {
        open: settings.first_run.is_some_and(|run| run.open),
        printer_picked: settings.printer.is_some(),
        printable_s: settings.first_run.and_then(|run| run.printable_s),
    }
}

/// Whether one of `parts` of the project in `root` can be printed, with a
/// file for the slicer written since `started`: the part passed its checks
/// and lies on the plate of its target (F-900, F-509). A project from
/// before the first start, opened again, does not count by its old files.
pub fn printable(root: &Path, state: &ProjectState, parts: &[PartView], started: u64) -> bool {
    let ready = |part: &PartView| part.lifecycle.status >= Status::PrintReady;
    if !parts.iter().any(ready) {
        return false;
    }
    let exports = root.join(layout::EXPORTS);
    let files = crate::lifecycle::exports(root);
    let values = state.params().evaluate();
    parts.iter().filter(|part| ready(part)).any(|part| {
        let version = part_version(state, &part.id, &values).ok().flatten();
        files.iter().any(|name| {
            crate::lifecycle::slicer_file(name)
                .zip(version.as_deref())
                .is_some_and(|((digits, _), version)| version.starts_with(digits))
                && written(&exports.join(name)).is_some_and(|at| at >= started)
        })
    })
}

/// When the file at `path` was last written, in seconds since 1970-01-01.
fn written(path: &Path) -> Option<u64> {
    let at = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(at.duration_since(UNIX_EPOCH).ok()?.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_and_closing_keeps_the_measured_time() {
        let first = FirstRun::started(100);
        assert_eq!(first.measuring(), Some(100));
        let done = FirstRun {
            printable_s: Some(540),
            ..first
        };
        assert_eq!(done.measuring(), None);
        let closed = FirstRun::shown(Some(done), false);
        assert!(!closed.open);
        assert_eq!(FirstRun::shown(Some(closed), true), done);
    }

    #[test]
    fn a_guide_opened_later_measures_nothing() {
        let opened = FirstRun::shown(None, true);
        assert!(opened.open);
        assert_eq!(opened.measuring(), None);
    }

    #[test]
    fn the_view_says_whether_a_printer_was_picked() {
        assert_eq!(view(&AppSettings::default()), FirstRunView::default());
        let settings = AppSettings {
            printer: Some("bambu-lab-p1s".into()),
            first_run: Some(FirstRun::started(100)),
            ..AppSettings::default()
        };
        assert_eq!(
            view(&settings),
            FirstRunView {
                open: true,
                printer_picked: true,
                printable_s: None,
            }
        );
    }
}

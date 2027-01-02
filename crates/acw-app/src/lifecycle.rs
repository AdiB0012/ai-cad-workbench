//! Each part's lifecycle status, as the project tree shows it (F-900),
//! and its next step, as the bottom panel names it (F-906).
//!
//! The rules are in [`acw_core::lifecycle`]. This module gathers what they
//! read for one part of the open project: its version (AD-14), how its
//! rebuild went, the slicer 3MFs of it in `exports/` (F-509), its check
//! results (F-504, F-802) and its print records (F-903). Nothing here is
//! stored: the status is worked out again for every patch.

use std::path::Path;

use acw_core::lifecycle::{self, Check, Facts, Geometry, Lifecycle, Outcome, Print};
use acw_core::params::Evaluation;
use acw_core::prints::PrintResult;
use acw_core::rebuild;
use acw_core::{ProjectState, Resolution};
use acw_store::layout;
use acw_tools::fit_feedback;
use acw_tools::resolution;
use acw_tools::tools::export::laid_tag;
use serde_json::Value;

use crate::checks::PartChecksView;

/// The number of a version's hex digits a file name in `exports/` carries
/// (architecture, "Manufacturing, printer and part lifecycle").
const NAME_DIGITS: usize = acw_tools::tools::export::VERSION_DIGITS;

/// How the name of a slicer 3MF ends, before its extension.
const PRINT: &str = "-print";

/// How [`laid_tag`] starts, and how long it is.
const LAID: &str = "-laid";
const LAID_LEN: usize = LAID.len() + 4;

/// The names of the files in the project's `exports/`. A project without
/// the folder, or one the app cannot read, has none: the parts then show
/// no Print-ready.
pub fn exports(root: &Path) -> Vec<String> {
    std::fs::read_dir(root.join(layout::EXPORTS))
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
                .filter_map(|entry| entry.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default()
}

/// The version digits in `file` when it is a slicer 3MF, and how the part
/// lies in it, as [`laid_tag`] words it: the names `export_slicer_3mf`
/// gives, `<name>-<digits>-print.3mf`, with the tag before `-print` for a
/// part that was turned (F-506), with how fine its triangles are after the
/// tag (F-702), and with `-<n>` at the end when a slicer saved over the
/// first. A file counts at every resolution, since each holds the part, and
/// so does a sliced one, which `start_print` names `….gcode.3mf` (F-807).
/// What the part was called then says nothing: it may have another name by
/// now (D-03), and a version is of one part alone (AD-14). So the name is
/// read from its end, which `export`'s plain `<name>-<digits>.3mf` does not
/// match.
pub fn slicer_file(file: &str) -> Option<(&str, &str)> {
    let hex = |text: &str| {
        text.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    let rest = file.strip_suffix(".3mf")?;
    let rest = rest.strip_suffix(".gcode").unwrap_or(rest);
    let rest = match rest.rsplit_once('-') {
        Some((first, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => first,
        _ => rest,
    };
    let rest = rest.strip_suffix(PRINT)?;
    let rest = Resolution::ALL
        .into_iter()
        .map(resolution::tag)
        .filter(|tag| !tag.is_empty())
        .find_map(|tag| rest.strip_suffix(tag.as_str()))
        .unwrap_or(rest);
    let at = rest.len().checked_sub(LAID_LEN);
    let (rest, laid) = match at.and_then(|at| rest.split_at_checked(at)) {
        Some((first, tag)) if tag.strip_prefix(LAID).is_some_and(hex) => (first, tag),
        _ => (rest, ""),
    };
    let (name, digits) = rest.rsplit_once('-')?;
    (!name.is_empty() && digits.len() == NAME_DIGITS && hex(digits)).then_some((digits, laid))
}

/// The version digits of the slicer 3MFs among `files` that hold their part
/// as it lies now, `laid` as [`laid_tag`] words it: a file of the part
/// another way up is not the one to print (F-506).
pub fn prepared<'a>(laid: &str, files: &'a [String]) -> Vec<&'a str> {
    files
        .iter()
        .filter_map(|file| slicer_file(file))
        .filter(|(_, tag)| *tag == laid)
        .map(|(digits, _)| digits)
        .collect()
}

/// The lifecycle of `part` in `state`. `values` are the state's
/// parameters, `geometry` how its rebuild went, `checks` the part's row of
/// the checks slice, `files` the names in `exports/`, and `on_prepared` says
/// that the part lies on a build plate whose file is among them (F-511).
pub fn of(
    state: &ProjectState,
    part: &str,
    values: &Evaluation,
    geometry: Geometry,
    checks: Option<&PartChecksView>,
    files: &[String],
    on_prepared: bool,
) -> Lifecycle {
    let build = rebuild::part_build(state, part, values).ok().flatten();
    let version = build.as_ref().map(|b| b.version());
    let laid = build
        .as_ref()
        .map(|b| laid_tag(&b.lies()))
        .unwrap_or_default();
    let required = required(checks, build.as_ref().map(|b| &b.request));
    let points = build.as_ref().map_or(&[][..], |b| &b.points);
    // A target that cannot be used gets no check results.
    let target = state
        .target_of(part)
        .filter(|name| acw_tools::target::pinned(state, name).is_ok());
    // The checks slice holds only results for the version the part has now:
    // the gate keeps them by version and target, and the slice is read
    // again for every patch. Each was measured against the target it names.
    let results: Vec<Check<'_>> = match (version, checks) {
        (Some(version), Some(view)) => view
            .made_for
            .as_ref()
            .map(|made_for| {
                view.results
                    .iter()
                    .map(|result| Check {
                        version,
                        target: &made_for.name,
                        check: result.check.name(),
                        outcome: outcome(result.status, view.accepts(result.check)),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    // F-903, F-904: every print of the part, and whether the user confirmed
    // its fit. The fits are those of the part as it is now, so they speak
    // only for a print of this version; the rules read no other.
    // The next step of a Printed part names its newest print, where the
    // user reports the fit (F-906). A test piece is no print of the part
    // (F-513).
    let prints: Vec<Print<'_>> = state
        .prints_of(part)
        .filter(|(_, record)| !record.test_piece)
        .map(|(id, record)| Print {
            id,
            version: &record.version,
            ok: record.result == PrintResult::Ok,
            on_target: fit_feedback::on_target(state, record),
            fit_confirmed: fit_feedback::fit_confirmed(state, record, points),
        })
        .collect();
    let mut prepared = prepared(&laid, files);
    if on_prepared {
        prepared.extend(version);
    }
    lifecycle::derive(&Facts {
        version,
        target,
        geometry,
        required: &required,
        checks: &results,
        prepared: &prepared,
        prints: &prints,
    })
}

/// The checks a part must pass to count as Checked (F-504): every check
/// this version runs. A check that waits, or failed to measure, has no
/// result, and the part stays Modeled. A check the target cannot measure,
/// such as the minimum wall of a printer without print settings, does not
/// hold the part: else a part made for it could never be Checked. Nor does
/// one that only gives notes, or one about something the part of `request`
/// does not have, such as a text.
fn required(checks: Option<&PartChecksView>, request: Option<&Value>) -> Vec<&'static str> {
    let unmeasurable = |check: &acw_checks::Check| {
        checks.is_some_and(|view| view.not_checked.iter().any(|n| n.check == *check))
    };
    acw_checks::Check::ALL
        .into_iter()
        .filter(|check| check.runs() && !check.only_notes() && !unmeasurable(check))
        .filter(|check| check.applies_to(request.unwrap_or(&Value::Null)))
        .map(acw_checks::Check::name)
        .collect()
}

/// A check's status as the lifecycle counts it: a warning and a failure
/// are both findings (AD-17), a note is none, and neither is what the user
/// answered for (F-900): a warning they `accepted`, or what the supports hold
/// that they print the part with.
fn outcome(status: acw_checks::Status, accepted: bool) -> Outcome {
    match status {
        acw_checks::Status::Pass | acw_checks::Status::Note => Outcome::Pass,
        acw_checks::Status::Warn | acw_checks::Status::Fail if accepted => Outcome::Accepted,
        acw_checks::Status::Warn => Outcome::Warn,
        acw_checks::Status::Fail => Outcome::Fail,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn only_slicer_3mfs_count() {
        let files = names(&[
            // Before parts had names, a file took the part's id.
            "bracket_left-fedcba98-print.3mf",
            "Bracket-0123abcd-print.3mf",
            "Bracket-89abcdef-print-2.3mf",
            "Träger - links-print-00000001-print.3mf",
            // How fine the triangles are takes nothing from it (F-702).
            "Bracket-00000002-standard-print.3mf",
            "bracket-standard-00000003-coarse-print-2.3mf",
            "bracket-00000004-fine-print.3mf",
            "bracket-00000006-print.gcode.3mf",
            "bracket-00000007-print-2.gcode.3mf",
            "bracket-00000005-coarse.3mf",
            "bracket-standard-print.3mf",
            "-0123abcd-print.3mf",
            "0123abcd-print.3mf",
            "print.3mf",
            "ä-print.3mf",
            "bracket-0123abcd.3mf",
            "bracket-0123abcd-2.3mf",
            "bracket-0123abcd.step",
            "bracket-0123ABCD-print.3mf",
            "bracket-0123abc-print.3mf",
            "bracket-0123abcd-print-.3mf",
            "bracket-0123abcd-print-x.3mf",
            "bracket-0123abcd-printed.3mf",
            "bracket-0123abcd-print.3mf.tmp",
        ]);
        assert_eq!(
            prepared("", &files),
            [
                "fedcba98", "0123abcd", "89abcdef", "00000001", "00000002", "00000003", "00000006",
                "00000007",
            ]
        );
    }

    /// F-506: a file of the part another way up does not make it
    /// Print-ready.
    #[test]
    fn only_a_file_of_the_part_as_it_lies_now_counts() {
        let on_end = laid_tag("face:wing.end");
        let on_side = laid_tag("up:-X");
        assert_ne!(on_end, on_side);
        assert_eq!(laid_tag(""), "");
        let files = [
            format!("wing-0123abcd{on_end}-print.3mf"),
            format!("wing-89abcdef{on_side}-print-2.3mf"),
            format!("wing-0123abcd{on_end}.3mf"),
            "wing-fedcba98-print.3mf".to_string(),
            "wing-fedcba98-laidxyz1-print.3mf".to_string(),
            "wing-fedcba98-laid01234-print.3mf".to_string(),
            format!("wing-00000001{on_end}-standard-print.3mf"),
        ];
        assert_eq!(prepared(&on_end, &files), ["0123abcd", "00000001"]);
        assert_eq!(prepared(&on_side, &files), ["89abcdef"]);
        assert_eq!(prepared("", &files), ["fedcba98"]);
        assert!(prepared(&laid_tag("up:-Z"), &files).is_empty());
    }

    #[test]
    fn a_check_the_target_cannot_measure_is_not_required() {
        use crate::checks::{ChecksState, PartChecksView};
        use acw_checks::{Check, NotChecked};

        let all = [
            "overhang",
            "horizontal_hole",
            "bridge",
            "island",
            "trapped_volume",
            "min_wall",
            "smallest_feature",
            "build_volume",
        ];
        // A sharp corner is only a note, so nothing waits for it.
        let plain = json!({ "part": "plate", "features": [{ "type": "sketch", "id": "s" }] });
        assert_eq!(required(None, None), all);
        assert_eq!(required(None, Some(&plain)), all);
        // Letters are checked on a part that has some (ACW-99).
        let text = json!({ "part": "plate", "features": [{ "type": "text", "id": "label" }] });
        let mut with_text = all.to_vec();
        with_text.insert(7, "text_size");
        assert_eq!(required(None, Some(&text)), with_text);
        // And teeth on one with a gear that is printed (F-410).
        let gear = json!({ "part": "spur", "features": [{ "type": "gear", "id": "gear" }] });
        let mut with_teeth = all.to_vec();
        with_teeth.insert(7, "tooth_size");
        assert_eq!(required(None, Some(&gear)), with_teeth);
        assert_eq!(outcome(acw_checks::Status::Note, false), Outcome::Pass);
        let view = PartChecksView {
            part: "plate".into(),
            state: ChecksState::Checked,
            made_for: None,
            results: Vec::new(),
            accepted: Vec::new(),
            with_supports: false,
            not_checked: vec![NotChecked {
                check: Check::MinWall,
                reason: "the printer has no print settings".into(),
            }],
            worst: None,
            error: None,
            fits: None,
            waiting_corrections: Vec::new(),
            components: Vec::new(),
            orientation: Default::default(),
        };
        assert_eq!(
            required(Some(&view), Some(&plain)),
            all.into_iter()
                .filter(|name| *name != "min_wall")
                .collect::<Vec<_>>()
        );
    }

    /// F-900: what the user answered for is no finding. Which failure that
    /// can be is for the gate to say (`acw_tools::acceptance`).
    #[test]
    fn what_the_user_answered_for_is_no_finding() {
        use acw_checks::Status;

        assert_eq!(outcome(Status::Warn, true), Outcome::Accepted);
        assert_eq!(outcome(Status::Warn, false), Outcome::Warn);
        assert_eq!(outcome(Status::Fail, true), Outcome::Accepted);
        assert_eq!(outcome(Status::Fail, false), Outcome::Fail);
        assert_eq!(outcome(Status::Pass, true), Outcome::Pass);
    }

    #[test]
    fn a_project_without_exports_has_none() {
        let dir = tempfile::tempdir().unwrap();
        assert!(exports(dir.path()).is_empty());

        // Folders do not count, files do.
        let folder = dir.path().join(layout::EXPORTS);
        std::fs::create_dir_all(folder.join("sub-0123abcd-print.3mf")).unwrap();
        std::fs::write(folder.join("bracket-0123abcd-print.3mf"), b"3mf").unwrap();
        assert_eq!(exports(dir.path()), ["bracket-0123abcd-print.3mf"]);
    }
}

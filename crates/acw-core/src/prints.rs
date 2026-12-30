//! Print records: the user's word that one version of a part was printed
//! (F-903, D-15; architecture, "Manufacturing, printer and part lifecycle").
//!
//! A record holds the part's version, the target it was made for with the
//! values `targets.lock` pinned then, the result and when it was recorded.
//! It keeps the values, not only the target's name, since a target nothing
//! is made for any more leaves `targets.lock` (AD-13).
//!
//! Whether a record is outdated is never stored: a record is current while
//! its part's version is the one it names (AD-14). Undoing back to the
//! printed geometry makes the print current again.
//!
//! What a record does keep is the edit that took its part away from it
//! ([`PrintRecord::outdated_by`]), for the reprint list (F-905). Nothing
//! else could say it later: the undo history starts again with each session.
//! The commit that makes the edit writes it ([`causes`]), in the same
//! change, so undo takes both back.
//!
//! Once the user has tried the part, the record also holds how its holes,
//! seats and joints fit (F-904). A record whose report confirms every fit
//! makes the part Fit confirmed ([`fit_confirmed`]).
//!
//! A print takes hours, and the user goes on designing meanwhile. So a
//! record keeps the size each hole, seat and joint was printed at, and
//! speaks for each one that is still drawn at that size
//! ([`PrintRecord::shows`]), also once the record as a whole is outdated.
//! A record of the part's version shows them all, also one written before
//! records kept the sizes: the version is the hash of the geometry (AD-14).
//! A hole that was corrected since is drawn at another size, so the same
//! report never corrects it twice.
//!
//! A **test piece** is a small block cut out of the part round one hole,
//! seat or joint, printed before the whole part (F-513). Its record speaks
//! for the features it holds the sizes of and for nothing else: it makes no
//! part printed, and it has no version that could be outdated, since only
//! the size of what it shows counts.
//!
//! A print that went wrong says what the user saw ([`Failure`], F-907), with a
//! photo in `references/` where they gave one. The next print of the part
//! names the one it answers ([`answered`]).
//!
//! Records live in [`ProjectState`] and change through [`ChangeSet`]s like
//! every other item, so recording a print is journaled and one undo step.
//! The project folder keeps them in `prints.jsonl`.
//!
//! [`ChangeSet`]: crate::ChangeSet

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub use acw_rules::feedback::Verdict;
pub use acw_rules::print_failure::Cause;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::display;
use crate::fits::FitPoint;
use crate::names::is_identifier;
use crate::params::Evaluation;
use crate::rebuild::part_version;
use crate::reference::Format;
use crate::state::{ChangeSet, ProjectState};

/// How many hex digits a part's version has: a SHA-256 (AD-14).
pub const VERSION_LEN: usize = 64;

/// The highest record id: the largest whole number the window's
/// JavaScript holds exactly, 2^53 - 1. Ids run from 1.
pub const MAX_ID: u64 = (1 << 53) - 1;

/// Two drawn sizes nearer than this are the same: far below the
/// micrometre sizes are kept to, and above what writing and reading a
/// number can change.
const SAME_SIZE_MM: f64 = 1e-6;

/// True for a record id: a whole number from 1 to [`MAX_ID`].
pub fn is_id(id: u64) -> bool {
    (1..=MAX_ID).contains(&id)
}

/// How the print came out, in the user's words (F-903).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrintResult {
    /// The part came off the plate in one piece and can be used.
    Ok,
    /// The print failed. The record stays as history, but the part does
    /// not count as printed.
    Failed,
}

/// What went wrong with a print, in the user's words (F-907).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Failure {
    pub cause: Cause,
    /// The user's photo of it: the name of its file in `references/`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photo: Option<String>,
}

/// How one hole, seat or joint of a print fits, in the user's words
/// (F-904).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatureFit {
    /// The feature's id in the version that was printed.
    pub feature: String,
    pub fit: Verdict,
    /// The size the user measured on the print, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured_mm: Option<f64>,
}

/// The user's report of how a print fits (F-904). A report with no feature
/// says that a part without sized fits fits as a whole.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FitReport {
    /// One entry per feature reported, in the order of the part's features.
    pub features: Vec<FeatureFit>,
    /// When the user last reported, as RFC 3339. The command path stamps
    /// it (NF-09).
    pub at: String,
}

impl FitReport {
    /// What the report says of `feature`.
    pub fn of(&self, feature: &str) -> Option<&FeatureFit> {
        self.features.iter().find(|f| f.feature == feature)
    }

    /// Whether anything reported does not fit, so a correction is due.
    pub fn is_off(&self) -> bool {
        self.features.iter().any(|f| f.fit != Verdict::Fits)
    }

    /// The sized fits of a part, `points`, the report says nothing of yet.
    /// The part is not Fit confirmed while there are any. A plain hole need
    /// not be reported: its diameter is the design's, and many hold
    /// nothing.
    pub fn missing<'a>(&self, points: &'a [FitPoint]) -> Vec<&'a str> {
        points
            .iter()
            .filter(|p| p.basis.from_table && self.of(&p.feature).is_none())
            .map(|p| p.feature.as_str())
            .collect()
    }
}

/// One print of one part version (D-15).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrintRecord {
    pub part: String,
    /// What the part was called when it was printed (D-03). A record older
    /// than this field has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The part's version when it was printed: its whole geometry hash
    /// (AD-14), as `rebuild::version` gives it.
    pub version: String,
    /// The name of the target the part was made for, in `targets.lock`.
    pub target: String,
    /// The target's values as `targets.lock` pinned them: printer profile,
    /// nozzle, plate, material and fit table (AD-13). What they mean is
    /// `acw-print`'s to say.
    pub pinned: Value,
    pub result: PrintResult,
    /// What the user noted about the print, such as a warped corner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// When it was recorded, as RFC 3339. The command path stamps it; no
    /// tool and no rebuild reads it (NF-09).
    pub at: String,
    /// How many pieces of the part the record is of (F-511). A record from
    /// before there were build plates does not say so: it is of all the
    /// project needs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pieces: Option<u32>,
    /// The size each hole, seat and joint was drawn at when it was
    /// printed, in mm, by feature id: [`FitPoint`]'s basis (F-904).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub drawn_mm: BTreeMap<String, f64>,
    /// How the print fits, once the user has reported it (F-904).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<FitReport>,
    /// The label of the edit that took the part away from the version the
    /// record names, as the undo history shows it (F-905). It says why, not
    /// whether: that is [`PrintRecord::is_outdated`]. `None` while the part
    /// has that version, and when no edit did it, such as an update of the
    /// app, or the record is older than this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outdated_by: Option<String>,
    /// It is a print of a test piece and not of the part: a block round the
    /// holes, seats and joints that [`PrintRecord::drawn_mm`] names (F-513).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub test_piece: bool,
    /// What went wrong, where the user said so (F-907). Only a failed print
    /// has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<Failure>,
    /// The id of the failed print of the part this one is the next try after
    /// (F-907): [`answered`] as it was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<u64>,
}

impl PrintRecord {
    /// What the part was called when it was printed. A later name changes
    /// nothing here; a record without one goes by the part's id.
    pub fn called(&self) -> String {
        let name = self.name.as_deref().and_then(|n| display::tidy(n).ok());
        name.unwrap_or_else(|| display::from_id(&self.part))
    }

    /// Whether the record no longer matches its part: the part's version
    /// is another, or the part is gone (`current` is `None`). Derived each
    /// time, never stored (AD-14). It says nothing of a test piece, which is
    /// of one hole or joint: [`PrintRecord::shows`] does.
    pub fn is_outdated(&self, current: Option<&str>) -> bool {
        current != Some(self.version.as_str())
    }

    /// Whether it is a print of the whole part that came out, in `version`.
    pub fn is_of(&self, version: &str) -> bool {
        self.result == PrintResult::Ok && !self.test_piece && self.version == version
    }

    /// Whether the user could try how the part fits: it came out. One that
    /// broke after they said how it fits did too (F-907).
    pub fn came_out(&self) -> bool {
        self.result == PrintResult::Ok || self.fit.is_some()
    }

    /// Whether the print shows how `point` fits as the part is drawn now,
    /// in version `current`: it came out, and it is a print of that version
    /// or has the feature at the same size. A test piece holds only what it
    /// names.
    pub fn shows(&self, point: &FitPoint, current: &str) -> bool {
        self.came_out()
            && ((!self.test_piece && self.version == current)
                || self
                    .drawn_mm
                    .get(&point.feature)
                    .is_some_and(|mm| (mm - point.basis.drawn_mm).abs() < SAME_SIZE_MM))
    }

    /// Whether the print was made on the printer `printer`, in a material
    /// that builds with the fit tables of `material` (F-501). A correction
    /// holds for that pair alone.
    pub fn is_made_with(&self, printer: &str, material: &str) -> bool {
        let text = |of: &str, key: &str| {
            let value = self.pinned.get(of).and_then(|v| v.get(key));
            value.and_then(Value::as_str)
        };
        text("printer", "id") == Some(printer) && text("fit_table", "material") == Some(material)
    }

    /// Why the record cannot be kept, if it cannot: the rules a journal
    /// entry or a hand-edited `prints.jsonl` must keep. The rest, such as
    /// how long a note may be, is the tool's to check.
    pub fn problem(&self) -> Option<&'static str> {
        if !is_identifier(&self.part) {
            return Some("its part is not a part id");
        }
        if !is_version(&self.version) {
            return Some("its version is not 64 lower-case hex digits");
        }
        if !is_identifier(&self.target) {
            return Some("its target is not a target name");
        }
        if !self.pinned.is_object() {
            return Some("its pinned target values are not a JSON object");
        }
        if self.pieces == Some(0) {
            return Some("it is a print of no piece");
        }
        let above_zero = |mm: f64| mm.is_finite() && mm > 0.0;
        if !self.drawn_mm.keys().all(|id| is_identifier(id)) {
            return Some("its drawn sizes name a feature by no feature id");
        }
        if !self.drawn_mm.values().all(|mm| above_zero(*mm)) {
            return Some("it holds a drawn size that is not above zero");
        }
        if self.test_piece && self.drawn_mm.is_empty() {
            return Some("it is a test piece of nothing");
        }
        if let Some(failure) = &self.failure {
            if self.result != PrintResult::Failed {
                return Some("it says what went wrong with a print that came out");
            }
            let photo = failure.photo.as_deref();
            if photo.is_some_and(|file| !Format::of(file).is_some_and(Format::is_image)) {
                return Some("its photo is no image of the project");
            }
        }
        if self.answers.is_some_and(|id| !is_id(id)) {
            return Some("it answers a print by no record id");
        }
        let Some(fit) = &self.fit else {
            return None;
        };
        // A part that broke in use was tried before, and what the user said
        // of its fits stays on the record.
        if self.result == PrintResult::Failed && self.failure.is_none() {
            return Some("it reports the fit of a failed print");
        }
        let mut seen = BTreeSet::new();
        for reported in &fit.features {
            if !is_identifier(&reported.feature) {
                return Some("its fit report names a feature by no feature id");
            }
            if !seen.insert(&reported.feature) {
                return Some("its fit report names a feature twice");
            }
            if reported.measured_mm.is_some_and(|mm| !above_zero(mm)) {
                return Some("its fit report holds a measured size that is not above zero");
            }
        }
        None
    }
}

/// True for a whole part version: 64 lower-case hex digits.
pub fn is_version(text: &str) -> bool {
    text.len() == VERSION_LEN
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The id the next record takes: one above the highest so far, from 1. A
/// record is never removed but by undo, so an id is never given twice in
/// one history. Ids stop at [`MAX_ID`], so this never overflows; a state
/// that holds [`MAX_ID`] already gets an id it refuses.
pub fn next_id(state: &ProjectState) -> u64 {
    state
        .prints()
        .map(|(id, _)| id)
        .max()
        .map_or(1, |id| id + 1)
}

/// The print that makes `part` printed at `version`: its newest record of
/// that version that came out [`PrintResult::Ok`]. `None` when there is
/// none, so the part is not printed in this version (F-900). A test piece is
/// not the part.
pub fn printed<'a>(
    state: &'a ProjectState,
    part: &str,
    version: &str,
) -> Option<(u64, &'a PrintRecord)> {
    state
        .prints_of(part)
        .filter(|(_, record)| record.is_of(version))
        .last()
}

/// The failed print that the next print of `part` answers (F-907): the newest
/// one of its last go that failed. `None` once the part came out since, and
/// without a failed print. A test piece is no print of the part. What was
/// recorded in one step, such as a build plate, is one go.
pub fn answered(state: &ProjectState, part: &str) -> Option<u64> {
    let prints = || state.prints_of(part).filter(|(_, print)| !print.test_piece);
    let last = &prints().last()?.1.at;
    prints()
        .filter(|(_, print)| print.at == *last && print.result == PrintResult::Failed)
        .map(|(id, _)| id)
        .last()
}

/// What the edit `label` from `before` to `after` adds to the print records
/// (F-905): a record whose part had its version before the edit, and has
/// another one or none after it, keeps the label. Later edits leave the
/// first one's label alone. A record whose part is back at its version
/// keeps none, and a test piece never has one: nobody prints it again for
/// the car. Empty when the edit does neither.
pub fn causes(before: &ProjectState, after: &ProjectState, label: &str) -> ChangeSet {
    let mut change = ChangeSet::default();
    let mut was = Versions::of(before);
    let mut now = Versions::of(after);
    for (id, record) in after.prints().filter(|(_, record)| !record.test_piece) {
        let outdated_by = if !record.is_outdated(now.version(&record.part)) {
            None
        } else if record.outdated_by.is_none() && !record.is_outdated(was.version(&record.part)) {
            Some(label.to_string())
        } else {
            continue;
        };
        if outdated_by != record.outdated_by {
            let record = PrintRecord {
                outdated_by,
                ..record.clone()
            };
            change = change.add_print(id, record);
        }
    }
    change
}

/// The versions of a state's parts, each worked out once, when it is first
/// asked for.
struct Versions<'a> {
    state: &'a ProjectState,
    values: Option<Arc<Evaluation>>,
    known: BTreeMap<String, Option<String>>,
}

impl<'a> Versions<'a> {
    fn of(state: &'a ProjectState) -> Self {
        Self {
            state,
            values: None,
            known: BTreeMap::new(),
        }
    }

    /// The version of `part`, or `None` when it is gone or does not resolve.
    fn version(&mut self, part: &str) -> Option<&str> {
        if !self.known.contains_key(part) {
            let state = self.state;
            let values = self.values.get_or_insert_with(|| state.params().evaluate());
            let version = part_version(state, part, values).ok().flatten();
            self.known.insert(part.to_string(), version);
        }
        self.known.get(part)?.as_deref()
    }
}

/// What the user's prints say of one hole, seat or joint of a part.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Told<'a> {
    /// The record's id.
    pub record: u64,
    pub fit: &'a FeatureFit,
    /// The feature as the part is drawn now.
    pub point: &'a FitPoint,
}

/// What the prints of `part` on `printer` in `material` say of its holes,
/// seats and joints as they are drawn now, `points` of its version
/// `current`: what a correction is worked out from (F-904). A print of that
/// very version counts first, then the newest that shows the feature and
/// was reported on it. In the order of `points`.
pub fn told<'a>(
    state: &'a ProjectState,
    part: &str,
    current: &str,
    points: &'a [FitPoint],
    printer: &str,
    material: &str,
) -> Vec<Told<'a>> {
    let mut records: Vec<(u64, &PrintRecord, &FitReport)> = state
        .prints_of(part)
        .filter(|(_, record)| record.is_made_with(printer, material))
        .filter_map(|(id, record)| Some((id, record, record.fit.as_ref()?)))
        .collect();
    records.sort_by_key(|(id, record, _)| Reverse((record.version == current, *id)));
    points
        .iter()
        .filter_map(|point| {
            records.iter().find_map(|(id, record, fit)| {
                let fit = fit
                    .of(&point.feature)
                    .filter(|_| record.shows(point, current))?;
                Some(Told {
                    record: *id,
                    fit,
                    point,
                })
            })
        })
        .collect()
}

/// Whether `record` confirms the fit of the part whose sized fits are
/// `points` (F-900, F-904): the user reported every one of them, and
/// everything reported fits. `points` are those of the version the record
/// names. A test piece confirms no part.
pub fn fit_confirmed(record: &PrintRecord, points: &[FitPoint]) -> bool {
    record.result == PrintResult::Ok
        && !record.test_piece
        && record
            .fit
            .as_ref()
            .is_some_and(|fit| !fit.is_off() && fit.missing(points).is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ChangeSet;
    use serde_json::json;

    fn record(part: &str, version: char, result: PrintResult) -> PrintRecord {
        PrintRecord {
            part: part.into(),
            name: None,
            version: version.to_string().repeat(VERSION_LEN),
            target: "p1s_pla".into(),
            pinned: json!({"material": {"id": "pla"}}),
            result,
            note: None,
            at: "2026-12-22T10:00:00Z".into(),
            pieces: None,
            drawn_mm: BTreeMap::new(),
            fit: None,
            outdated_by: None,
            test_piece: false,
            failure: None,
            answers: None,
        }
    }

    #[test]
    fn a_record_is_outdated_once_its_part_has_another_version_or_is_gone() {
        let r = record("lid", 'a', PrintResult::Ok);
        let same = "a".repeat(VERSION_LEN);
        let other = "b".repeat(VERSION_LEN);
        assert!(!r.is_outdated(Some(&same)));
        assert!(r.is_outdated(Some(&other)));
        assert!(r.is_outdated(None));
    }

    #[test]
    fn a_version_is_a_whole_lower_case_sha256() {
        assert!(is_version(&"0123456789abcdef".repeat(4)));
        for bad in [
            "",
            "abc",
            &"A".repeat(VERSION_LEN),
            &"g".repeat(VERSION_LEN),
            &"a".repeat(VERSION_LEN + 1),
            &"a".repeat(8),
        ] {
            assert!(!is_version(bad), "{bad}");
        }
    }

    #[test]
    fn printed_is_the_newest_good_print_of_that_version() {
        let mut state = ProjectState::new();
        assert_eq!(next_id(&state), 1);
        let change = ChangeSet::default()
            .add_print(1, record("lid", 'a', PrintResult::Ok))
            .add_print(2, record("lid", 'a', PrintResult::Failed))
            .add_print(3, record("tyre", 'a', PrintResult::Ok))
            .add_print(4, record("lid", 'b', PrintResult::Failed));
        state.apply(&change).unwrap();
        assert_eq!(next_id(&state), 5);
        let a = "a".repeat(VERSION_LEN);
        let b = "b".repeat(VERSION_LEN);
        // The failed print after it does not take the good one's place.
        assert_eq!(printed(&state, "lid", &a).map(|(id, _)| id), Some(1));
        // A failed print alone does not make a part printed.
        assert_eq!(printed(&state, "lid", &b), None);
        assert_eq!(printed(&state, "wing", &a), None);

        state
            .apply(&ChangeSet::default().add_print(5, record("lid", 'a', PrintResult::Ok)))
            .unwrap();
        assert_eq!(printed(&state, "lid", &a).map(|(id, _)| id), Some(5));
    }

    #[test]
    fn recording_a_print_has_an_exact_inverse_and_journals_as_it_is() {
        let mut state = ProjectState::new();
        let before = state.clone();
        let mut noted = record("lid", 'a', PrintResult::Failed);
        noted.note = Some("Warped corner".into());
        let change = ChangeSet::default()
            .add_print(1, record("lid", 'a', PrintResult::Ok))
            .add_print(2, noted);
        let inverse = state.apply(&change).unwrap();
        assert_eq!(inverse.prints[&1], None);
        assert_eq!(inverse.prints[&2], None);
        assert_eq!(before.diff(&state), change);
        assert_eq!(state.prints_of("lid").count(), 2);
        // A change set reads back from the journal as it was (NF-08).
        for set in [&change, &inverse] {
            let text = serde_json::to_string(set).unwrap();
            let back: ChangeSet = serde_json::from_str(&text).unwrap();
            assert_eq!(&back, set, "{text}");
        }
        state.apply(&inverse).unwrap();
        assert_eq!(state, before);
        assert!(state.apply(&inverse).unwrap().is_empty());
        // An id is a whole number, written one way only.
        for bad in [r#"{"prints":{"x":null}}"#, r#"{"prints":{"01":null}}"#] {
            assert!(serde_json::from_str::<ChangeSet>(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_record_that_breaks_a_rule_is_refused_whole() {
        let mut bad_version = record("lid", 'a', PrintResult::Ok);
        bad_version.version = "1a2b3c4d".into();
        let mut bad_part = record("lid", 'a', PrintResult::Ok);
        bad_part.part = "Lid".into();
        let mut bad_target = record("lid", 'a', PrintResult::Ok);
        bad_target.target = "p1s/pla".into();
        let mut bad_pinned = record("lid", 'a', PrintResult::Ok);
        bad_pinned.pinned = json!(null);
        for bad in [bad_version, bad_part, bad_target, bad_pinned] {
            let mut state = ProjectState::new();
            let change = ChangeSet::default()
                .set_parameter("t", "2 mm")
                .add_print(1, bad);
            let err = state.apply(&change).unwrap_err();
            assert!(
                matches!(err, crate::Error::BadPrint { id: 1, .. }),
                "{err:?}"
            );
            assert_eq!(state, ProjectState::new());
        }
    }

    #[test]
    fn an_id_runs_from_1_to_what_javascript_holds_exactly() {
        assert!(is_id(1) && is_id(MAX_ID));
        let mut state = ProjectState::new();
        for id in [0, MAX_ID + 1, u64::MAX] {
            let change = ChangeSet::default().add_print(id, record("lid", 'a', PrintResult::Ok));
            let err = state.apply(&change).unwrap_err();
            assert!(matches!(err, crate::Error::BadPrint { .. }), "{err:?}");
        }
        let last = ChangeSet::default().add_print(MAX_ID, record("lid", 'a', PrintResult::Ok));
        state.apply(&last).unwrap();
        // No overflow: the next id is one the state refuses.
        assert_eq!(next_id(&state), MAX_ID + 1);
        assert!(!is_id(next_id(&state)));
    }

    /// A sized fit, or a plain hole.
    fn point(feature: &str, from_table: bool) -> FitPoint {
        let mut basis = acw_rules::feedback::FitBasis::plain(5.0, 0.0);
        basis.from_table = from_table;
        FitPoint {
            feature: feature.into(),
            kind: "plain",
            size: None,
            basis,
            design_mm: Some(5.0),
            own: false,
            waits_for_mm: None,
        }
    }

    fn reporting(fits: &[(&str, Verdict)]) -> PrintRecord {
        let mut record = record("lid", 'a', PrintResult::Ok);
        record.fit = Some(FitReport {
            features: fits
                .iter()
                .map(|(feature, fit)| FeatureFit {
                    feature: feature.to_string(),
                    fit: *fit,
                    measured_mm: None,
                })
                .collect(),
            at: "2026-12-23T10:00:00Z".into(),
        });
        record
    }

    /// F-900, F-904: every sized fit reported, and nothing off.
    #[test]
    fn a_fit_is_confirmed_once_every_sized_fit_fits() {
        use Verdict::{Fits, TooLoose, TooTight};
        let points = [
            point("inserts", true),
            point("seat", true),
            point("vent", false),
        ];
        let confirmed = |fits: &[(&str, Verdict)]| fit_confirmed(&reporting(fits), &points);
        assert!(confirmed(&[("inserts", Fits), ("seat", Fits)]));
        assert!(confirmed(&[
            ("inserts", Fits),
            ("seat", Fits),
            ("vent", Fits)
        ]));
        assert!(!confirmed(&[("inserts", Fits)]), "the seat is open");
        assert!(!confirmed(&[]));
        assert!(!confirmed(&[("inserts", Fits), ("seat", TooTight)]));
        // A plain hole need not be reported, but one that is off counts.
        assert!(!confirmed(&[
            ("inserts", Fits),
            ("seat", Fits),
            ("vent", TooLoose)
        ]));
        // A part without sized fits is confirmed as a whole.
        assert!(fit_confirmed(&reporting(&[]), &points[2..]));
        assert!(!fit_confirmed(&record("lid", 'a', PrintResult::Ok), &[]));
        let missing = reporting(&[("seat", Fits)]).fit.unwrap();
        assert_eq!(missing.missing(&points), ["inserts"]);
    }

    /// A print of PLA on `printer` with a hole `inserts` drawn 5 mm wide,
    /// reported as `fit`.
    fn printed_on(printer: &str, version: char, fit: Verdict) -> PrintRecord {
        let mut print = reporting(&[("inserts", fit)]);
        print.version = version.to_string().repeat(VERSION_LEN);
        print.pinned = json!({
            "printer": { "id": printer }, "material": { "id": "pla-matt" },
            "fit_table": { "printer": printer, "material": "pla" }
        });
        print.drawn_mm.insert("inserts".into(), 5.0);
        print
    }

    /// F-904: the newest report on a hole as it is drawn now counts, also
    /// from a print of an earlier version, and only from the same printer
    /// and material. A print of the part's own version counts before a
    /// newer one of another.
    #[test]
    fn the_newest_print_that_shows_a_hole_speaks_for_it() {
        let mut state = ProjectState::new();
        let change = ChangeSet::default()
            .add_print(1, printed_on("p1s", 'a', Verdict::Fits))
            .add_print(2, printed_on("p1s", 'b', Verdict::TooTight))
            .add_print(3, printed_on("mini", 'b', Verdict::TooLoose))
            .add_print(4, record("lid", 'b', PrintResult::Ok));
        state.apply(&change).unwrap();
        let mut points = [point("inserts", true), point("seat", true)];
        let say_at = |version: char, points: &[FitPoint], printer: &str, material: &str| {
            let version = version.to_string().repeat(VERSION_LEN);
            let told = told(&state, "lid", &version, points, printer, material);
            told.iter()
                .map(|t| (t.record, t.point.feature.clone(), t.fit.fit))
                .collect::<Vec<_>>()
        };
        let say = |points: &[FitPoint], printer: &str, material: &str| {
            say_at('c', points, printer, material)
        };
        let tight = (2, "inserts".to_string(), Verdict::TooTight);
        assert_eq!(say(&points, "p1s", "pla"), [tight]);
        let loose = (3, "inserts".to_string(), Verdict::TooLoose);
        assert_eq!(say(&points, "mini", "pla"), [loose]);
        assert_eq!(say(&points, "p1s", "petg"), []);
        let fits = (1, "inserts".to_string(), Verdict::Fits);
        assert_eq!(say_at('a', &points, "p1s", "pla"), [fits]);
        // Once the hole is drawn at another size, no print shows it.
        points[0].basis.drawn_mm = 5.1;
        assert_eq!(say(&points, "p1s", "pla"), []);
    }

    /// A record written before records kept the drawn sizes shows every
    /// fit of its own version, and none of another.
    #[test]
    fn a_print_without_sizes_shows_its_own_version() {
        let old = record("lid", 'a', PrintResult::Ok);
        let inserts = point("inserts", true);
        assert!(old.shows(&inserts, &"a".repeat(VERSION_LEN)));
        assert!(!old.shows(&inserts, &"b".repeat(VERSION_LEN)));
        let failed = record("lid", 'a', PrintResult::Failed);
        assert!(!failed.shows(&inserts, &"a".repeat(VERSION_LEN)));
    }

    /// F-907: a part that broke after the user said how it fits still speaks
    /// for its fits, and counts neither as printed nor as confirmed.
    #[test]
    fn a_part_that_broke_later_still_shows_how_it_fit() {
        let a = "a".repeat(VERSION_LEN);
        let points = [point("inserts", true)];
        for verdict in [Verdict::TooTight, Verdict::Fits] {
            let mut broke = printed_on("p1s", 'a', verdict);
            assert!(broke.is_of(&a));
            broke.result = PrintResult::Failed;
            broke.failure = Some(Failure {
                cause: Cause::BrokeElsewhere,
                photo: None,
            });
            assert_eq!(broke.problem(), None);
            assert!(broke.shows(&points[0], &a) && !broke.is_of(&a));
            assert!(!fit_confirmed(&broke, &points));
            let mut state = ProjectState::new();
            state
                .apply(&ChangeSet::default().add_print(1, broke))
                .unwrap();
            assert_eq!(printed(&state, "lid", &a), None);
            let told = told(&state, "lid", &a, &points, "p1s", "pla");
            assert_eq!((told[0].record, told[0].fit.fit), (1, verdict));
        }
    }

    /// F-513: a test piece of a seat speaks for the seat at its size and for
    /// nothing else, and makes no part printed or confirmed.
    #[test]
    fn a_test_piece_speaks_for_its_own_hole_alone() {
        let a = "a".repeat(VERSION_LEN);
        let points = [point("inserts", true), point("seat", true)];
        let mut piece = printed_on("p1s", 'a', Verdict::TooTight);
        piece.test_piece = true;
        assert_eq!(piece.problem(), None);
        assert!(piece.shows(&points[0], &a));
        // Not even of the version it was cut from.
        assert!(!piece.shows(&points[1], &a));
        assert!(!piece.is_of(&a));
        let mut fits = piece.clone();
        fits.fit.as_mut().unwrap().features[0].fit = Verdict::Fits;
        assert!(!fit_confirmed(&fits, &points[..1]));

        let mut state = ProjectState::new();
        let change = ChangeSet::default()
            .add_print(1, printed_on("p1s", 'b', Verdict::Fits))
            .add_print(2, piece.clone());
        state.apply(&change).unwrap();
        assert_eq!(printed(&state, "lid", &a), None);
        // What it shows is newer than what the older print of the part says.
        let c = "c".repeat(VERSION_LEN);
        let told = told(&state, "lid", &c, &points, "p1s", "pla");
        assert_eq!(told.len(), 1);
        assert_eq!((told[0].record, told[0].fit.fit), (2, Verdict::TooTight));
        // An edit of the part leaves its record alone.
        assert!(causes(&state, &state, "Set wall to 3 mm").is_empty());

        let text = serde_json::to_string(&piece).unwrap();
        assert!(text.contains(r#""test_piece":true"#), "{text}");
        assert_eq!(serde_json::from_str::<PrintRecord>(&text).unwrap(), piece);
        let whole = serde_json::to_string(&record("lid", 'a', PrintResult::Ok)).unwrap();
        assert!(!whole.contains("test_piece"), "{whole}");
        piece.fit = None;
        piece.drawn_mm.clear();
        assert_eq!(piece.problem(), Some("it is a test piece of nothing"));
    }

    /// F-907: the next print answers the newest failed one of the last go,
    /// until the part came out.
    #[test]
    fn the_next_print_answers_the_last_one_when_it_failed() {
        use PrintResult::{Failed, Ok};
        let print = |result, at: &str| PrintRecord {
            at: at.into(),
            ..record("lid", 'a', result)
        };
        let mut piece = print(Ok, "4");
        piece.test_piece = true;
        piece.drawn_mm.insert("seat".into(), 5.0);
        let goes = [
            (vec![], None),
            (vec![print(Ok, "1")], None),
            (vec![print(Failed, "2")], Some(2)),
            // On one plate three came out and one did not: that one is open.
            (vec![print(Failed, "3"), print(Ok, "3")], Some(3)),
            // A test piece is no print of the part.
            (vec![piece], Some(3)),
            (vec![print(Failed, "5")], Some(6)),
            (vec![print(Ok, "6")], None),
        ];
        let mut state = ProjectState::new();
        for (go, open) in goes {
            for print in go {
                let id = next_id(&state);
                state
                    .apply(&ChangeSet::default().add_print(id, print))
                    .unwrap();
            }
            assert_eq!(answered(&state, "lid"), open, "{}", next_id(&state));
            assert_eq!(answered(&state, "wing"), None);
        }
    }

    #[test]
    fn what_went_wrong_belongs_to_a_failed_print() {
        let mut failed = record("lid", 'a', PrintResult::Failed);
        failed.failure = Some(Failure {
            cause: Cause::BrokeAlongLayer,
            photo: Some(format!("{}.jpg", "a".repeat(64))),
        });
        failed.answers = Some(1);
        assert_eq!(failed.problem(), None);
        let text = serde_json::to_string(&failed).unwrap();
        assert!(text.contains(r#""cause":"broke_along_layer""#), "{text}");
        assert_eq!(serde_json::from_str::<PrintRecord>(&text).unwrap(), failed);
        // It broke in use, so its fits were tried before.
        let mut tried = reporting(&[("inserts", Verdict::Fits)]);
        tried.result = PrintResult::Failed;
        assert!(tried.problem().is_some());
        tried.failure = Some(Failure {
            cause: Cause::BrokeElsewhere,
            photo: None,
        });
        assert_eq!(tried.problem(), None);

        let mut came_out = failed.clone();
        came_out.result = PrintResult::Ok;
        let mut elsewhere = failed.clone();
        elsewhere.failure.as_mut().unwrap().photo = Some("../secret.jpg".into());
        let mut a_model = failed.clone();
        a_model.failure.as_mut().unwrap().photo = Some(format!("{}.step", "a".repeat(64)));
        let mut answers_nothing = failed;
        answers_nothing.answers = Some(0);
        for bad in [came_out, elsewhere, a_model, answers_nothing] {
            assert!(bad.problem().is_some(), "{bad:?}");
        }
    }

    #[test]
    fn a_report_journals_with_its_measures_and_keeps_its_rules() {
        let mut good = reporting(&[("inserts", Verdict::TooTight)]);
        good.fit.as_mut().unwrap().features[0].measured_mm = Some(3.9);
        let change = ChangeSet::default().add_print(1, good.clone());
        let text = serde_json::to_string(&change).unwrap();
        assert!(text.contains(r#""measured_mm":3.9"#), "{text}");
        assert_eq!(serde_json::from_str::<ChangeSet>(&text).unwrap(), change);
        assert_eq!(good.problem(), None);

        let mut failed = good.clone();
        failed.result = PrintResult::Failed;
        let twice = reporting(&[("seat", Verdict::Fits), ("seat", Verdict::TooTight)]);
        let named = reporting(&[("Seat 1", Verdict::Fits)]);
        let mut zero = good.clone();
        zero.fit.as_mut().unwrap().features[0].measured_mm = Some(0.0);
        let mut unnamed = good.clone();
        unnamed.drawn_mm.insert("Seat 1".into(), 5.0);
        let mut flat = good;
        flat.drawn_mm.insert("seat".into(), 0.0);
        for bad in [failed, twice, named, zero, unnamed, flat] {
            assert!(bad.problem().is_some(), "{bad:?}");
        }
    }
}

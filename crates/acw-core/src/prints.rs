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
//! Once the user has tried the part, the record also holds how its holes,
//! seats and joints fit (F-904). A record whose report confirms every fit
//! makes the part Fit confirmed ([`fit_confirmed`]).
//!
//! Records live in [`ProjectState`] and change through [`ChangeSet`]s like
//! every other item, so recording a print is journaled and one undo step.
//! The project folder keeps them in `prints.jsonl`.
//!
//! [`ChangeSet`]: crate::ChangeSet

use std::collections::BTreeSet;

pub use acw_rules::feedback::Verdict;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::fits::FitPoint;
use crate::names::is_identifier;
use crate::state::ProjectState;

/// How many hex digits a part's version has: a SHA-256 (AD-14).
pub const VERSION_LEN: usize = 64;

/// The highest record id: the largest whole number the window's
/// JavaScript holds exactly, 2^53 - 1. Ids run from 1.
pub const MAX_ID: u64 = (1 << 53) - 1;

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
    /// How the print fits, once the user has reported it (F-904).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<FitReport>,
}

impl PrintRecord {
    /// Whether the record no longer matches its part: the part's version
    /// is another, or the part is gone (`current` is `None`). Derived each
    /// time, never stored (AD-14).
    pub fn is_outdated(&self, current: Option<&str>) -> bool {
        current != Some(self.version.as_str())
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
        let Some(fit) = &self.fit else {
            return None;
        };
        if self.result == PrintResult::Failed {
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
            if reported
                .measured_mm
                .is_some_and(|mm| !mm.is_finite() || mm <= 0.0)
            {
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
/// none, so the part is not printed in this version (F-900).
pub fn printed<'a>(
    state: &'a ProjectState,
    part: &str,
    version: &str,
) -> Option<(u64, &'a PrintRecord)> {
    state
        .prints_of(part)
        .filter(|(_, record)| record.result == PrintResult::Ok && record.version == version)
        .last()
}

/// The newest print of `part` at `version` that came out and whose fit the
/// user reported: what a correction is worked out from (F-904).
pub fn reported<'a>(
    state: &'a ProjectState,
    part: &str,
    version: &str,
) -> Option<(u64, &'a PrintRecord, &'a FitReport)> {
    state
        .prints_of(part)
        .filter(|(_, record)| record.result == PrintResult::Ok && record.version == version)
        .filter_map(|(id, record)| record.fit.as_ref().map(|fit| (id, record, fit)))
        .last()
}

/// Whether `record` confirms the fit of the part whose sized fits are
/// `points` (F-900, F-904): the user reported every one of them, and
/// everything reported fits. `points` are those of the version the record
/// names.
pub fn fit_confirmed(record: &PrintRecord, points: &[FitPoint]) -> bool {
    record.result == PrintResult::Ok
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
            version: version.to_string().repeat(VERSION_LEN),
            target: "p1s_pla".into(),
            pinned: json!({"material": {"id": "pla"}}),
            result,
            note: None,
            at: "2026-12-22T10:00:00Z".into(),
            fit: None,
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
            own: false,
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

    #[test]
    fn a_correction_reads_the_newest_report_on_the_version() {
        let mut state = ProjectState::new();
        let change = ChangeSet::default()
            .add_print(1, reporting(&[("inserts", Verdict::TooTight)]))
            .add_print(2, reporting(&[("inserts", Verdict::Fits)]))
            .add_print(3, record("lid", 'a', PrintResult::Ok))
            .add_print(4, record("lid", 'b', PrintResult::Ok));
        state.apply(&change).unwrap();
        let newest = |c: char| {
            let version = c.to_string().repeat(VERSION_LEN);
            reported(&state, "lid", &version).map(|(id, _, _)| id)
        };
        assert_eq!(newest('a'), Some(2));
        assert_eq!(newest('b'), None);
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
        let mut zero = good;
        zero.fit.as_mut().unwrap().features[0].measured_mm = Some(0.0);
        for bad in [failed, twice, named, zero] {
            assert!(bad.problem().is_some(), "{bad:?}");
        }
    }
}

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
//! Records live in [`ProjectState`] and change through [`ChangeSet`]s like
//! every other item, so recording a print is journaled and one undo step.
//! The project folder keeps them in `prints.jsonl`.
//!
//! [`ChangeSet`]: crate::ChangeSet

use serde::{Deserialize, Serialize};
use serde_json::Value;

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

/// One print of one part version (D-15).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
}

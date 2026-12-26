//! The project's memory: what the user decided beyond one request, such as
//! "always M3 in heat inserts" (F-212, D-17; architecture, "Project
//! memory").
//!
//! A decision is the user's word: the assistant offers one, and only the
//! user's click or hand puts it here. `decisions.json` keeps them with the
//! project, oldest first. A change of them replaces the list whole, so undo
//! brings back exactly the one before.
//!
//! The file says nothing of who decided. A project may come from somebody
//! else, so the app asks its own library which of them this user said
//! (NF-12, [`digest`]).

use serde::{Deserialize, Serialize};

use crate::display;
use crate::rebuild::sha256_hex;

/// The schema version of `decisions.json` this module reads and writes.
pub const SCHEMA_VERSION: u32 = 1;

/// The most decisions a project keeps. Every turn starts with them, so a
/// longer list would take the room of the model (F-307).
pub const MAX_DECISIONS: usize = 20;

/// The most characters of a decision, and of its reason.
pub const MAX_TEXT_CHARS: usize = 200;

/// Something the user decided for the whole project.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    /// What was decided, in one line.
    pub decision: String,
    /// Why, when the user said it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// When it was made or last reworded, in UTC. The command path stamps
    /// one that comes without.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub made: String,
}

impl Decision {
    /// Whether the other one says the same in the same words, whatever its
    /// date.
    pub fn says_as(&self, other: &Self) -> bool {
        self.decision == other.decision && self.why == other.why
    }

    /// The decision as a project holds it, with every text [`tidy`].
    pub fn tidied(&self) -> Self {
        Self {
            decision: tidy(&self.decision),
            why: self.why.as_deref().map(tidy),
            made: self.made.clone(),
        }
    }
}

/// A text as it is kept: one line with single spaces.
pub fn tidy(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether two texts decide the same: capitals, spaces and a full stop at
/// the end tell none apart.
pub fn same(a: &str, b: &str) -> bool {
    let plain = |text: &str| tidy(text).trim_end_matches(['.', '!']).to_lowercase();
    plain(a) == plain(b)
}

/// What is wrong with the list, in a sentence, or `None` when it can be
/// kept.
pub fn problem(decisions: &[Decision]) -> Option<String> {
    if decisions.len() > MAX_DECISIONS {
        return Some(format!(
            "there are {} decisions, and at most {MAX_DECISIONS} fit",
            decisions.len()
        ));
    }
    for (n, entry) in decisions.iter().enumerate() {
        let at = n + 1;
        if let Some(reason) = text_problem(&entry.decision) {
            return Some(format!("decision {at} {reason}"));
        }
        if let Some(reason) = entry.why.as_deref().and_then(text_problem) {
            return Some(format!("the reason of decision {at} {reason}"));
        }
        let twin = decisions[..n]
            .iter()
            .position(|other| same(&other.decision, &entry.decision));
        if let Some(twin) = twin {
            return Some(format!("decisions {} and {at} say the same", twin + 1));
        }
    }
    None
}

/// What is wrong with a decision or its reason.
fn text_problem(text: &str) -> Option<String> {
    let chars = text.chars().count();
    if text.trim().is_empty() {
        return Some("is empty".into());
    }
    if chars > MAX_TEXT_CHARS {
        return Some(format!(
            "has {chars} characters, and at most {MAX_TEXT_CHARS} fit"
        ));
    }
    if let Some(bad) = text.chars().find(|c| display::unseen(*c)) {
        return Some(format!(
            "is one line of plain text, and U+{:04X} is a character nobody sees",
            u32::from(bad)
        ));
    }
    None
}

/// What the library knows a decision by that this user made (NF-12): the
/// SHA-256 of all it says. A word changed in the file makes it another one.
pub fn digest(decision: &Decision) -> String {
    let mut said = Vec::new();
    for text in [
        decision.decision.as_str(),
        decision.why.as_deref().unwrap_or_default(),
        decision.made.as_str(),
    ] {
        said.extend((text.len() as u64).to_le_bytes());
        said.extend(text.as_bytes());
    }
    sha256_hex(&said)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(decision: &str) -> Decision {
        Decision {
            decision: decision.into(),
            ..Decision::default()
        }
    }

    #[test]
    fn a_list_that_cannot_be_kept_says_why() {
        let refused = |list: &[Decision]| problem(list).unwrap();
        assert_eq!(problem(&[]), None);
        assert_eq!(problem(&[said("Always M3"), said("Walls of 2 mm")]), None);
        assert!(refused(&[said(" ")]).contains("decision 1 is empty"));
        assert!(refused(&[said(&"a".repeat(201))]).contains("201 characters"));
        assert!(refused(&[said("Always\nM3")]).contains("U+000A"));
        // Text that turns around would read as another decision.
        assert!(refused(&[said("Always \u{202E}3M")]).contains("U+202E"));
        let many: Vec<Decision> = (0..21).map(|n| said(&format!("Rule {n}"))).collect();
        assert!(refused(&many).contains("at most 20"));
        let mut why = said("Always M3");
        why.why = Some(String::new());
        assert!(refused(&[why]).contains("the reason of decision 1"));
    }

    #[test]
    fn two_that_say_the_same_are_one() {
        assert_eq!(
            problem(&[said("Always M3"), said("PLA only"), said("always  m3.")]).unwrap(),
            "decisions 1 and 3 say the same"
        );
        assert!(!same("Always M3", "Always M4"));
    }

    #[test]
    fn a_digest_holds_every_word() {
        let mut entry = said("Always M3");
        let first = digest(&entry);
        assert_eq!(first.len(), 64);
        entry.why = Some("One key for all".into());
        let second = digest(&entry);
        entry.made = "2026-12-26T10:00:00Z".into();
        let third = digest(&entry);
        assert!(first != second && second != third);
        // Where one text ends and the next begins counts too.
        let (mut a, mut b) = (said("ab"), said("a"));
        a.why = Some("c".into());
        b.why = Some("bc".into());
        assert_ne!(digest(&a), digest(&b));
    }
}

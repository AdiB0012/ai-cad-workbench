//! What the user decided for the open project, as the window lists it, and
//! which of it is really theirs (F-212, NF-12; architecture, "Project
//! memory").
//!
//! `decisions.json` travels with the project, so it may say what somebody
//! else decided. The user's library knows the digest of each decision they
//! made or confirmed on this computer. Only those reach the assistant; any
//! other one waits in the project panel until the user says that it is
//! theirs too.

use std::collections::BTreeMap;

use acw_agent::{Decided, Memory};
use acw_core::Decision;
use acw_core::decisions::digest;
use acw_store::Library;
use serde::Serialize;

/// A decision in the project panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DecisionView {
    pub decision: String,
    pub why: Option<String>,
    /// When it was made or last reworded, in UTC; empty when the file does
    /// not say.
    pub made: String,
    /// The user made it on this computer, or confirmed it here. One that is
    /// not theirs came with the project, and the assistant does not know it.
    pub own: bool,
}

/// Which decisions are the user's own, as far as the library was asked.
#[derive(Debug, Default)]
pub struct Own {
    known: BTreeMap<String, bool>,
}

impl Own {
    /// Asks the library about the decisions it was not asked about yet. One
    /// that cannot answer is asked again the next time.
    pub fn ask(&mut self, decisions: &[Decision], library: Result<&Library, &str>) {
        for digest in decisions.iter().map(digest) {
            if !self.known.contains_key(&digest)
                && let Ok(library) = library
                && let Ok(own) = library.has_own_decision(&digest)
            {
                self.known.insert(digest, own);
            }
        }
    }

    /// Forgets what is not the user's, since another library may say more.
    pub fn ask_again(&mut self) {
        self.known.retain(|_, own| *own);
    }

    /// The user made these decisions, or says that they are theirs. A
    /// library that cannot keep that forgets it with the app: then they are
    /// asked to confirm them in the next session.
    pub fn add<'d>(
        &mut self,
        decisions: impl IntoIterator<Item = &'d Decision>,
        library: Result<&Library, &str>,
    ) {
        let digests: Vec<String> = decisions.into_iter().map(digest).collect();
        if digests.is_empty() {
            return;
        }
        if let Ok(library) = library {
            let _ = library.add_own_decisions(&digests);
        }
        self.known.extend(digests.into_iter().map(|it| (it, true)));
    }

    /// Whether the decision is the user's; one nobody asked about is not.
    fn has(&self, decision: &Decision) -> bool {
        self.known.get(&digest(decision)).copied().unwrap_or(false)
    }

    /// The decisions as the window lists them.
    pub fn view(&self, decisions: &[Decision]) -> Vec<DecisionView> {
        decisions
            .iter()
            .map(|entry| DecisionView {
                decision: entry.decision.clone(),
                why: entry.why.clone(),
                made: entry.made.clone(),
                own: self.has(entry),
            })
            .collect()
    }

    /// What a turn of the assistant starts with: the user's own, each under
    /// its number in the whole list, and how many others there are.
    pub fn memory(&self, decisions: &[Decision]) -> Memory {
        let decided: Vec<Decided> = (1..)
            .zip(decisions)
            .filter(|(_, entry)| self.has(entry))
            .map(|(number, entry)| Decided {
                number,
                decision: entry.decision.clone(),
                why: entry.why.clone(),
            })
            .collect();
        Memory {
            unconfirmed: decisions.len() - decided.len(),
            decided,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(decision: &str) -> Decision {
        Decision {
            decision: decision.into(),
            made: "2026-12-26T10:00:00Z".into(),
            ..Decision::default()
        }
    }

    #[test]
    fn only_what_the_library_knows_reaches_the_assistant() {
        let library = Library::in_memory().unwrap();
        let mut own = Own::default();
        let list = [said("Always M3"), said("PLA only"), said("Walls of 2 mm")];
        own.add([&list[1]], Ok(&library));
        // Another session: a new record, and the same library.
        let mut own = Own::default();
        assert_eq!(own.memory(&list).unconfirmed, 3);
        own.ask(&list, Err("the library is busy"));
        assert_eq!(own.memory(&list).unconfirmed, 3);
        own.ask(&list, Ok(&library));
        let memory = own.memory(&list);
        assert_eq!(memory.unconfirmed, 2);
        assert_eq!((memory.decided.len(), memory.decided[0].number), (1, 2));
        let marks: Vec<bool> = own.view(&list).iter().map(|d| d.own).collect();
        assert_eq!(marks, [false, true, false]);
        // A word changed in the file makes it somebody else's.
        let mut changed = list[1].clone();
        changed.decision.push_str(", from my shop");
        own.ask(std::slice::from_ref(&changed), Ok(&library));
        assert_eq!(own.memory(&[changed]).decided, []);
    }

    #[test]
    fn a_library_that_cannot_keep_them_lasts_for_the_session() {
        let mut own = Own::default();
        let list = [said("Always M3")];
        own.add(&list, Err("the file is read-only"));
        assert_eq!(own.memory(&list).unconfirmed, 0);
        own.ask_again();
        assert_eq!(own.memory(&list).unconfirmed, 0);
    }
}

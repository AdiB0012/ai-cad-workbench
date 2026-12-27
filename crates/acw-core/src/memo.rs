//! What is worked out from the project's state and kept beside it, so that
//! the next look at the state does not work it out again (NF-03).
//!
//! Every command looks at every part several times: for its request, its
//! version, its checks and its numbers. With 150 parts that is most of what a
//! command costs, though it changes one of them.
//!
//! Nothing here is part of the state. Two states are equal whatever was
//! worked out of them, and what is kept is gone as soon as something it was
//! worked out from changes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use crate::rebuild::Build;

/// One thing worked out from the rest of the struct that holds it. Whoever
/// changes the rest puts a new one in its place.
#[derive(Clone)]
pub(crate) struct Memo<T>(OnceLock<T>);

impl<T> Memo<T> {
    pub(crate) fn get(&self, work_out: impl FnOnce() -> T) -> &T {
        self.0.get_or_init(work_out)
    }
}

impl<T> Default for Memo<T> {
    fn default() -> Self {
        Self(OnceLock::new())
    }
}

impl<T> PartialEq for Memo<T> {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl<T> fmt::Debug for Memo<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Memo")
    }
}

/// The builds of a state's parts, by part. A state that is cloned takes them
/// along, and a change then lets go of the ones it touches.
#[derive(Default)]
pub(crate) struct Builds(Mutex<BTreeMap<String, Kept>>);

#[derive(Clone)]
struct Kept {
    build: Arc<Build>,
    /// The records the part's features name: a build stands only while the
    /// state has them all (F-207).
    intents: BTreeSet<String>,
    /// What the part takes from where it and others stand.
    around: Around,
}

/// What a part takes from the parts and interfaces around it.
#[derive(Clone, Default)]
pub(crate) struct Around {
    /// A feature lies on an interface or goes at a component that stands by
    /// itself, whose place in the part follows from where both stand (F-118,
    /// F-404).
    pub(crate) meets: bool,
    /// The parts that are those components.
    pub(crate) parts: BTreeSet<String>,
}

impl Builds {
    fn kept(&self) -> MutexGuard<'_, BTreeMap<String, Kept>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn get(&self, part: &str) -> Option<Arc<Build>> {
        self.kept().get(part).map(|kept| kept.build.clone())
    }

    pub(crate) fn keep(
        &self,
        part: &str,
        build: Arc<Build>,
        intents: BTreeSet<String>,
        around: Around,
    ) {
        let kept = Kept {
            build,
            intents,
            around,
        };
        self.kept().insert(part.to_owned(), kept);
    }

    /// Lets go of every build.
    pub(crate) fn clear(&mut self) {
        self.kept().clear();
    }

    /// Lets go of `part`, and of what is drilled for the component it is.
    pub(crate) fn forget(&mut self, part: &str) {
        self.kept()
            .retain(|id, kept| id != part && !kept.around.parts.contains(part));
    }

    /// Lets go of the parts that take something from where they stand.
    pub(crate) fn forget_meeting(&mut self) {
        self.kept().retain(|_, kept| !kept.around.meets);
    }

    /// Lets go of the parts with a feature that names the record `intent`.
    pub(crate) fn forget_intent(&mut self, intent: &str) {
        self.kept().retain(|_, kept| !kept.intents.contains(intent));
    }
}

impl Clone for Builds {
    fn clone(&self) -> Self {
        Self(Mutex::new(self.kept().clone()))
    }
}

impl PartialEq for Builds {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl fmt::Debug for Builds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Builds")
    }
}

//! The print checks beside the window's commands (NF-05; architecture,
//! "Checks and targets").
//!
//! A large part's checks take a minute. So one thread asks the second
//! geometry worker while the model is free: it takes the question as one
//! command, lets go of the model, and brings the answer as another command
//! (AD-16). [`crate::commands::Bench`] runs the thread; this is what it and
//! the window's commands share.
//!
//! After each change the running check is compared with the model. One the
//! model no longer asks for, since its part changed or its project closed,
//! gets [`OUTDATED_FOR`] to end by itself, then its worker is stopped and
//! the part is checked as it is now. Its answer would never show for the
//! part as it is: the gate keeps answers by the part's version.
//!
//! The slicer that works out a part's print time runs beside the commands in
//! the same way, on a thread of its own ([`crate::slicing`], F-510). Its
//! questions are other ones, so the types here take the question's.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use acw_tools::geometry::Question;

/// How long a check goes on once nobody needs it. Stopping one kills its
/// worker, and the next check then waits about as long for the kernel to
/// load again, so an edit costs a small part's check nothing.
pub const OUTDATED_FOR: Duration = Duration::from_secs(3);

/// How long the app's end waits for the check it stopped.
pub const LAST_CHECK_WAIT: Duration = Duration::from_secs(3);

/// The thread that checks, and the check it is at. A copy is the same one.
pub struct Checker<Q = Question>(Arc<Shared<Q>>);

impl<Q> Clone for Checker<Q> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

struct Shared<Q> {
    /// How long an outdated check goes on.
    outdated_for: Duration,
    state: Mutex<State<Q>>,
    idle: Condvar,
    /// The app ends: no check starts, and the running one stops.
    ended: AtomicBool,
}

struct State<Q> {
    /// Whether the thread runs.
    working: bool,
    running: Option<Arc<Running<Q>>>,
}

/// A question the worker is at.
pub struct Running<Q = Question> {
    question: Q,
    /// Since when the model does not ask for it any more.
    outdated: Mutex<Option<Instant>>,
    checker: Checker<Q>,
}

impl<Q> Running<Q> {
    pub fn question(&self) -> &Q {
        &self.question
    }

    /// Whether the worker is to go on.
    pub fn needed(&self) -> bool {
        let outdated = *self.outdated.lock().unwrap_or_else(PoisonError::into_inner);
        !self.checker.ended()
            && outdated.is_none_or(|since| since.elapsed() < self.checker.0.outdated_for)
    }
}

/// Held by the thread that checks. Dropping it, also by a panic, says that
/// the thread is gone.
pub struct Working<Q = Question>(Checker<Q>);

impl<Q> Drop for Working<Q> {
    fn drop(&mut self) {
        let mut state = self.0.state();
        state.working = false;
        state.running = None;
        self.0.0.idle.notify_all();
    }
}

impl Default for Checker {
    fn default() -> Self {
        Self::letting_outdated_run(OUTDATED_FOR)
    }
}

impl<Q> Checker<Q> {
    /// One whose outdated checks go on for `outdated_for`.
    pub fn letting_outdated_run(outdated_for: Duration) -> Self {
        Self(Arc::new(Shared {
            outdated_for,
            state: Mutex::new(State {
                working: false,
                running: None,
            }),
            idle: Condvar::new(),
            ended: AtomicBool::new(false),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State<Q>> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// For the thread that is to check. `None` when one runs already, and
    /// once the app ends.
    pub fn start(&self) -> Option<Working<Q>> {
        let mut state = self.state();
        if state.working || self.ended() {
            return None;
        }
        state.working = true;
        Some(Working(self.clone()))
    }

    /// Notes the question the worker gets next, while the model is held.
    pub fn asks(&self, question: Q) -> Arc<Running<Q>> {
        let running = Arc::new(Running {
            question,
            outdated: Mutex::new(None),
            checker: self.clone(),
        });
        self.state().running = Some(Arc::clone(&running));
        running
    }

    /// The worker is done with its question.
    pub fn answered(&self) {
        self.state().running = None;
    }

    /// After a change, while the model is held: `asked` says whether the
    /// model still asks a question. One it asks again, such as after an
    /// undo, goes on.
    pub fn follow(&self, asked: impl FnOnce(&Q) -> bool) {
        let Some(running) = self.state().running.clone() else {
            return;
        };
        let asked = asked(&running.question);
        let mut outdated = running
            .outdated
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if asked {
            *outdated = None;
        } else {
            outdated.get_or_insert_with(Instant::now);
        }
    }

    /// Whether the app ends, so nothing is checked any more.
    pub fn ended(&self) -> bool {
        self.0.ended.load(Ordering::Acquire)
    }

    /// Stops the running check for good, as the app ends.
    pub fn end(&self) {
        // Under the lock, so no thread starts after it.
        let _state = self.state();
        self.0.ended.store(true, Ordering::Release);
    }

    /// Waits until the thread is gone, `at_most` that long, and says whether
    /// it is.
    pub fn gone(&self, at_most: Duration) -> bool {
        let (_state, waited) = self
            .0
            .idle
            .wait_timeout_while(self.state(), at_most, |state| state.working)
            .unwrap_or_else(PoisonError::into_inner);
        !waited.timed_out()
    }
}

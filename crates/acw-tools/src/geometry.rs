//! The rebuild gate: a change reaches the model only if every part it
//! touches still rebuilds (F-104, AD-17; architecture, "Rebuild pipeline",
//! step 7).
//!
//! Before the command path commits a hand edit or stages a call of a turn,
//! it gives the state before and after the change to [`Gate::check`]. Each
//! part whose `rebuild_part` request the change alters is rebuilt. If one
//! fails, the change is refused with the failure, which names the part, the
//! feature where the rebuild stopped and, for a reference, the face name.
//! The model stays as it was, so the last good state is always the one
//! shown, and guided recovery starts from the error (F-214).
//!
//! - **Only a change that breaks a part is refused.** A part that already
//!   failed before the change does not block it: a project opened from
//!   files, or with a newer kernel, may hold a broken part, and the user
//!   must be able to edit it step by step.
//! - **Undo and redo are not checked.** They go back to states the model
//!   held before.
//! - **Results are kept.** A rebuild is deterministic (NF-09), so its
//!   result is kept under the request's key ([`request_key`]); asking
//!   again costs nothing. The newest [`KEPT`] results are kept.

use std::collections::{BTreeMap, VecDeque};

use acw_core::ProjectState;
use acw_core::rebuild::{part_request, request_key};
use serde_json::Value;

use crate::core_executor::from_core;
use crate::error::{ErrorCode, ToolError};

/// Rebuilds a part from its `rebuild_part` request (architecture, "Worker
/// API"). The app's geometry worker in a session; a stand-in in tests.
pub trait Geometry {
    /// The worker's result, or the error that stopped the rebuild. The
    /// error names the feature and, for a reference, the face name.
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError>;
}

/// No geometry worker: every rebuild is refused. A session that cannot
/// start the worker can change parameters no part uses, but no part.
pub struct NoWorker;

impl Geometry for NoWorker {
    fn rebuild_part(&mut self, _request: &Value) -> Result<Value, ToolError> {
        Err(ToolError::new(
            ErrorCode::WorkerCrashed,
            "this session has no geometry worker, so no part can be rebuilt",
        ))
    }
}

/// Takes every request as built, without building it: for tests and tools
/// that never touch geometry.
pub struct Unchecked;

impl Geometry for Unchecked {
    fn rebuild_part(&mut self, _request: &Value) -> Result<Value, ToolError> {
        Ok(Value::Null)
    }
}

/// How many rebuild results the gate keeps.
pub const KEPT: usize = 64;

type Outcome = Result<Value, ToolError>;

/// The geometry and the results it gave.
pub struct Gate {
    geometry: Box<dyn Geometry + Send>,
    kept: BTreeMap<String, Outcome>,
    /// The keys in `kept`, oldest first.
    order: VecDeque<String>,
}

/// What a part's request came to in one state.
enum Request {
    /// The state has no such part.
    Absent,
    Made(Value),
    /// The core could not make the request: the graph breaks a rule of
    /// Appendix B, section 6, or a parameter does not resolve.
    Refused(ToolError),
}

impl Gate {
    pub fn new(geometry: Box<dyn Geometry + Send>) -> Self {
        Self {
            geometry,
            kept: BTreeMap::new(),
            order: VecDeque::new(),
        }
    }

    /// Refuse the change from `before` to `after` if it makes a part fail
    /// that rebuilt before it, or that it adds. The error names the part.
    pub fn check(&mut self, before: &ProjectState, after: &ProjectState) -> Result<(), ToolError> {
        let values_before = before.params().evaluate();
        let values_after = after.params().evaluate();
        for id in after.part_ids() {
            let was = Self::request(before, id, &values_before);
            let now = Self::request(after, id, &values_after);
            let failure = match &now {
                Request::Absent => continue,
                Request::Refused(err) => err.clone(),
                Request::Made(request) => {
                    if let Request::Made(old) = &was
                        && request_key(old) == request_key(request)
                    {
                        continue;
                    }
                    match self.rebuild(request) {
                        Ok(_) => continue,
                        Err(err) => err,
                    }
                }
            };
            // A failure that is not the part's own says nothing about the
            // part, so the change cannot be shown to be harmless.
            let worked = match &was {
                Request::Absent => true,
                Request::Refused(_) => false,
                Request::Made(old) => match self.rebuild(old) {
                    Ok(_) => true,
                    Err(err) => !lasting(&err),
                },
            };
            if worked {
                let mut failure = failure;
                failure.part.get_or_insert_with(|| id.to_string());
                return Err(failure);
            }
        }
        Ok(())
    }

    fn request(state: &ProjectState, id: &str, values: &acw_core::Evaluation) -> Request {
        match part_request(state, id, values) {
            Ok(Some(request)) => Request::Made(request),
            Ok(None) => Request::Absent,
            Err(err) => Request::Refused(from_core(err)),
        }
    }

    /// The rebuild's outcome, from the kept results when the same request
    /// was rebuilt before.
    fn rebuild(&mut self, request: &Value) -> Outcome {
        let key = request_key(request);
        if let Some(outcome) = self.kept.get(&key) {
            return outcome.clone();
        }
        let outcome = self.geometry.rebuild_part(request);
        if outcome.as_ref().err().is_none_or(lasting) {
            if self.order.len() == KEPT
                && let Some(oldest) = self.order.pop_front()
            {
                self.kept.remove(&oldest);
            }
            self.order.push_back(key.clone());
            self.kept.insert(key, outcome.clone());
        }
        outcome
    }
}

/// Whether a failure is the part's own: the kernel's verdict at a feature,
/// which every rebuild of the same request repeats. A worker that crashed
/// or ran out of time may do better on the next try, and a failure that
/// names no feature is the worker's, not the part's: a kernel that did not
/// load, or a bug in the worker.
fn lasting(err: &ToolError) -> bool {
    err.feature.is_some()
        && !matches!(
            err.code,
            ErrorCode::WorkerCrashed | ErrorCode::LimitExceeded
        )
}

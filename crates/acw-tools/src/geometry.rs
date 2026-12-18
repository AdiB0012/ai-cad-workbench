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
//! - **A reference that moved is reported** (F-106; Appendix B, 5.4). The
//!   worker says what each face reference resolved to: how many faces,
//!   their kind and, for planar faces, the way they face. When a change
//!   keeps a part working, the gate compares that report with the part's
//!   last good rebuild and warns with `REF_MOVED` for each reference that
//!   now resolves to another number of faces, another kind of face, or a
//!   face that turned. The change still goes through (AD-17). A reference
//!   that vanished stops the rebuild with `REF_NOT_FOUND`.

use std::collections::{BTreeMap, VecDeque};

use acw_core::ProjectState;
use acw_core::rebuild::{part_request, request_key};
use serde_json::Value;

use crate::core_executor::from_core;
use crate::envelope::Warning;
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
    /// A change that passes comes with a `REF_MOVED` warning for each
    /// reference that moved, by part and in the order the rebuild met them.
    pub fn check(
        &mut self,
        before: &ProjectState,
        after: &ProjectState,
    ) -> Result<Vec<Warning>, ToolError> {
        let values_before = before.params().evaluate();
        let values_after = after.params().evaluate();
        let mut warnings = Vec::new();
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
                        Ok(result) => {
                            // A part that did not rebuild before has no
                            // references to compare with.
                            if let Request::Made(old) = &was
                                && let Ok(last) = self.rebuild(old)
                            {
                                warnings.extend(moved(id, &last, &result));
                            }
                            continue;
                        }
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
        Ok(warnings)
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

/// How far a planar face may turn before its reference counts as moved
/// (radians): far above the noise of a kernel normal, far below any turn
/// a person makes.
pub const TURNED_RAD: f64 = 1e-6;

/// What one reference resolved to, from a rebuild's reference report.
struct Resolved<'a> {
    faces: u64,
    kind: &'a str,
    facing: Option<[f64; 3]>,
}

impl<'a> Resolved<'a> {
    fn read(entry: &'a Value) -> Self {
        let facing = entry.get("facing").and_then(Value::as_array).and_then(|v| {
            let c: Vec<f64> = v.iter().filter_map(Value::as_f64).collect();
            <[f64; 3]>::try_from(c).ok()
        });
        Self {
            faces: entry.get("faces").and_then(Value::as_u64).unwrap_or(0),
            kind: entry.get("kind").and_then(Value::as_str).unwrap_or("other"),
            facing,
        }
    }
}

/// A reference in a rebuild's report: its feature and its face name.
type Key<'v> = (&'v str, &'v str);

fn references(result: &Value) -> Vec<(Key<'_>, &Value)> {
    result
        .get("references")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let feature = entry.get("feature")?.as_str()?;
            let reference = entry.get("reference")?.as_str()?;
            Some(((feature, reference), entry))
        })
        .collect()
}

/// The references of `now` that resolve otherwise than in `last`, as
/// `REF_MOVED` warnings of part `part` (Appendix B, 5.4). A reference
/// only one of the two reports has belongs to a feature the change added,
/// removed or rewrote, and is not compared.
fn moved(part: &str, last: &Value, now: &Value) -> Vec<Warning> {
    let before: BTreeMap<Key<'_>, &Value> = references(last).into_iter().collect();
    let mut warnings = Vec::new();
    for ((feature, reference), entry) in references(now) {
        let Some(old) = before.get(&(feature, reference)) else {
            continue;
        };
        let (was, is) = (Resolved::read(old), Resolved::read(entry));
        let mut changes = Vec::new();
        if was.faces != is.faces {
            changes.push(format!(
                "it resolved to {} before this change and to {} now",
                pieces(was.faces),
                pieces(is.faces)
            ));
        }
        if was.kind != is.kind {
            changes.push(format!("its kind changed from {} to {}", was.kind, is.kind));
        } else {
            match (was.facing, is.facing) {
                (Some(a), Some(b)) => {
                    let angle = turned(a, b);
                    if angle > TURNED_RAD {
                        changes.push(format!(
                            "it faced {} and faces {} now, turned by {} deg",
                            vector(a),
                            vector(b),
                            number(angle.to_degrees())
                        ));
                    }
                }
                (Some(_), None) => changes.push("its pieces no longer face one way".to_string()),
                (None, Some(_)) => changes.push("its pieces face one way now".to_string()),
                (None, None) => {}
            }
        }
        if !changes.is_empty() {
            warnings.push(
                Warning::new("REF_MOVED")
                    .in_part(part)
                    .at_feature(feature)
                    .at_reference(reference)
                    .saying(changes.join("; ")),
            );
        }
    }
    warnings
}

fn pieces(n: u64) -> String {
    if n == 1 {
        "1 face".to_string()
    } else {
        format!("{n} faces")
    }
}

/// The angle between two directions, in radians. `atan2` keeps small
/// angles exact where `acos` of a dot product near 1 would lose them.
fn turned(a: [f64; 3], b: [f64; 3]) -> f64 {
    let cross = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let sine = cross.iter().map(|c| c * c).sum::<f64>().sqrt();
    let cosine: f64 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    sine.atan2(cosine)
}

fn vector(v: [f64; 3]) -> String {
    format!("({}, {}, {})", number(v[0]), number(v[1]), number(v[2]))
}

/// A number with at most four decimals and no trailing zeros.
fn number(x: f64) -> String {
    let text = format!("{x:.4}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".to_string()
    } else {
        text.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn report(entries: Value) -> Value {
        json!({ "references": entries })
    }

    #[test]
    fn numbers_read_plainly() {
        assert_eq!(number(180.0), "180");
        assert_eq!(number(0.017_452_4), "0.0175");
        assert_eq!(number(-0.000_01), "0");
        assert_eq!(number(-1.0), "-1");
        assert_eq!(vector([0.0, -0.0, 1.0]), "(0, 0, 1)");
    }

    #[test]
    fn small_turns_are_measured_exactly() {
        let tiny = 1e-7_f64;
        let a = [0.0, 0.0, 1.0];
        let b = [0.0, tiny.sin(), tiny.cos()];
        assert!((turned(a, b) - tiny).abs() < 1e-15);
        assert!(turned(a, b) < TURNED_RAD);
        assert!((turned(a, [0.0, 0.0, -1.0]) - std::f64::consts::PI).abs() < 1e-15);
    }

    #[test]
    fn only_references_both_reports_hold_are_compared() {
        let last = report(json!([
            { "feature": "a", "reference": "p.end", "faces": 1, "kind": "plane", "facing": [0.0, 0.0, 1.0] },
            { "feature": "gone", "reference": "p.end", "faces": 1, "kind": "plane", "facing": [0.0, 0.0, 1.0] },
        ]));
        let now = report(json!([
            { "feature": "new", "reference": "p.end", "faces": 3, "kind": "plane" },
            { "feature": "a", "reference": "p.end", "faces": 2, "kind": "plane" },
        ]));
        let warnings = moved("p", &last, &now);
        assert_eq!(warnings.len(), 1);
        let w = &warnings[0];
        assert_eq!(
            (w.feature.as_deref(), w.reference.as_deref()),
            (Some("a"), Some("p.end"))
        );
        assert_eq!(
            w.message.as_deref(),
            Some(
                "it resolved to 1 face before this change and to 2 faces now; \
                 its pieces no longer face one way"
            )
        );
        // A rebuild without a report, as from a stand-in, has none to compare.
        assert!(moved("p", &Value::Null, &now).is_empty());
        assert!(moved("p", &last, &Value::Null).is_empty());
    }
}

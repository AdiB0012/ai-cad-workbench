//! Printability checks and their results (F-504, F-802, D-10;
//! docs/architecture.md, "Checks and targets").
//!
//! A check result says how a part came out against its manufacturing
//! target: pass, warn or fail, with what was measured and the limit it was
//! measured against. The limits are finished numbers from the target and
//! the rules engine (AD-04); the geometry worker only measures. This crate
//! holds no state and calls no worker: the rebuild gate in `acw-tools` runs
//! the checks and keeps their results.
//!
//! - **Core checks** read only the target and the rebuild result the gate
//!   kept, such as its bounding box. They run at once, also while the
//!   worker is busy or down, so an oversized part shows at once (F-802).
//! - **Worker checks** need the kernel's shapes: the worker's `check`
//!   method measures them, and [`read_answer`] turns its answer into
//!   results.
//!
//! A part is checked as modeled: it prints along its +Z and stands on the
//! plate at its lowest point, until orientations are scored (F-506).
//!
//! A finding never blocks a commit; only a failed rebuild does (AD-17).

use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::sync::OnceLock;

use acw_print::Target;
use acw_rules::printability::{self, Printability};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// A printability check, as `check_printability@1` names it.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Check {
    /// Faces that overhang more steeply than prints without support.
    Overhang,
    /// Walls thinner than the material's minimum wall on the nozzle.
    MinWall,
    /// Details smaller than the nozzle can draw.
    SmallestFeature,
    /// The part's fit in the target's usable volume (F-802).
    BuildVolume,
}

impl Check {
    /// Every check, in the order results list them.
    pub const ALL: [Self; 4] = [
        Self::Overhang,
        Self::MinWall,
        Self::SmallestFeature,
        Self::BuildVolume,
    ];

    /// The check's name in tool inputs and results.
    pub fn name(self) -> &'static str {
        match self {
            Self::Overhang => "overhang",
            Self::MinWall => "min_wall",
            Self::SmallestFeature => "smallest_feature",
            Self::BuildVolume => "build_volume",
        }
    }

    /// Whether the geometry worker measures it. The others read only the
    /// target and the rebuild result.
    pub fn needs_worker(self) -> bool {
        WORKER.contains(&self)
    }

    /// Whether this version runs it.
    pub fn runs(self) -> bool {
        CORE.contains(&self) || WORKER.contains(&self)
    }
}

impl fmt::Display for Check {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The checks that read only the target and the rebuild result.
pub const CORE: &[Check] = &[];

/// The checks the geometry worker measures.
pub const WORKER: &[Check] = &[Check::Overhang];

/// How a check came out. The window shows pass green, warn yellow and fail
/// red (spec section 7).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Status {
    Pass,
    /// It prints, but not as modeled: it needs support, or comes out weak.
    Warn,
    /// It does not print as modeled.
    Fail,
}

/// One check's result (D-10). Lengths are in mm, angles in degrees.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckResult {
    pub check: Check,
    pub status: Status,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_mm: Option<f64>,
    /// The overhang check's steepest overhang, from the vertical.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle_deg: Option<f64>,
    /// The overhang check's limit, from the vertical.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_deg: Option<f64>,
    /// The faces past the limit, by name, sorted. A face no feature named
    /// is not listed: nothing can name it (F-106).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faces: Option<Vec<String>>,
    /// By how much the part exceeds the usable volume along X, Y and Z.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excess_mm: Option<Vec<f64>>,
}

impl CheckResult {
    /// A result with nothing measured yet.
    pub fn new(check: Check, status: Status) -> Self {
        Self {
            check,
            status,
            value_mm: None,
            limit_mm: None,
            angle_deg: None,
            limit_deg: None,
            faces: None,
            excess_mm: None,
        }
    }
}

/// A part's results against one target (D-10): which version of the part
/// was checked, and against what.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartChecks {
    pub part: String,
    /// The part's version: its geometry hash (AD-14).
    pub version: String,
    /// The target's name in `targets.lock`.
    pub target: String,
    /// In the order of [`Check::ALL`].
    pub results: Vec<CheckResult>,
}

/// The worst status among `results`; `None` for none.
pub fn worst(results: &[CheckResult]) -> Option<Status> {
    results.iter().map(|r| r.status).max()
}

/// What can keep a check from running.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The shipped rules do not read: a broken build.
    Rules(acw_rules::Error),
    /// The worker's answer lacks what the check needs.
    Answer(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rules(err) => write!(f, "the printability rules do not read: {err}"),
            Self::Answer(why) => write!(f, "the geometry worker's answer {why}"),
        }
    }
}

impl std::error::Error for Error {}

/// The shipped rules of the checks, read once.
pub fn rules() -> Result<&'static Printability, Error> {
    static RULES: OnceLock<Result<Printability, acw_rules::Error>> = OnceLock::new();
    RULES
        .get_or_init(printability::builtin)
        .as_ref()
        .map_err(|err| Error::Rules(err.clone()))
}

/// The finished numbers a part's checks measure against, from its target
/// and the rules (AD-04).
#[derive(Debug, Clone, PartialEq)]
pub struct Limits {
    /// The steepest overhang that prints without support, from the
    /// vertical.
    pub overhang_max_deg: f64,
}

impl Limits {
    /// The limits for a part made for `target`.
    pub fn of(_target: &Target, rules: &Printability) -> Self {
        Self {
            overhang_max_deg: rules.overhang.max_deg,
        }
    }

    /// What the worker's `check` takes for `check`: its limits, or `None`
    /// for a check the worker does not measure.
    pub fn for_worker(&self, check: Check) -> Option<Value> {
        match check {
            Check::Overhang => Some(json!({ "max_deg": self.overhang_max_deg })),
            Check::MinWall | Check::SmallestFeature | Check::BuildVolume => None,
        }
    }
}

/// The `checks` of a worker request for the worker checks among `wanted`,
/// or `None` when there are none.
pub fn worker_request(limits: &Limits, wanted: &[Check]) -> Option<Value> {
    let checks: Map<String, Value> = wanted
        .iter()
        .filter_map(|&check| Some((check.name().to_string(), limits.for_worker(check)?)))
        .collect();
    (!checks.is_empty()).then_some(Value::Object(checks))
}

/// A check is past its angle limit only beyond this many degrees, as the
/// worker lists faces, so a 45 degree chamfer passes a 45 degree limit.
pub const ANGLE_SLACK_DEG: f64 = 1e-6;

/// The results of the worker checks among `wanted`, from the worker's
/// answer to [`worker_request`]. The worker measured; the status is
/// decided here.
pub fn read_answer(
    limits: &Limits,
    wanted: &[Check],
    answer: &Value,
) -> Result<Vec<CheckResult>, Error> {
    let mut results = Vec::new();
    for &check in wanted.iter().filter(|c| c.needs_worker()) {
        let measured = answer
            .get(check.name())
            .ok_or_else(|| Error::Answer(format!("has no {check}")))?;
        results.push(match check {
            Check::Overhang => overhang(limits, measured)?,
            Check::MinWall | Check::SmallestFeature | Check::BuildVolume => {
                return Err(Error::Answer(format!(
                    "has {check}, which no worker measures"
                )));
            }
        });
    }
    Ok(results)
}

/// An overhang past the limit needs support: the part prints, but not as
/// modeled, so it warns. Nothing about an overhang fails.
fn overhang(limits: &Limits, measured: &Value) -> Result<CheckResult, Error> {
    let angle = measured
        .get("angle_deg")
        .and_then(Value::as_f64)
        .filter(|a| a.is_finite())
        .ok_or_else(|| Error::Answer("gives no overhang angle_deg".into()))?;
    let faces = names(measured)?;
    let status = if angle > limits.overhang_max_deg + ANGLE_SLACK_DEG {
        Status::Warn
    } else {
        Status::Pass
    };
    Ok(CheckResult {
        angle_deg: Some(angle),
        limit_deg: Some(limits.overhang_max_deg),
        faces: Some(faces),
        ..CheckResult::new(Check::Overhang, status)
    })
}

/// The face names an answer lists, sorted and once each.
fn names(measured: &Value) -> Result<Vec<String>, Error> {
    let listed = measured
        .get("faces")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::Answer("lists no faces".into()))?;
    let mut names = listed
        .iter()
        .map(|n| n.as_str().map(str::to_string))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| Error::Answer("lists a face that is not a name".into()))?;
    names.sort();
    names.dedup();
    Ok(names)
}

/// The results of the core checks among `wanted`, from the target and the
/// rebuild result the gate kept.
pub fn core_results(target: &Target, rebuilt: &Value, wanted: &[Check]) -> Vec<CheckResult> {
    wanted
        .iter()
        .filter_map(|&check| core_result(check, target, rebuilt))
        .collect()
}

/// A core check's result; `None` for a check that is no core check.
fn core_result(check: Check, _target: &Target, _rebuilt: &Value) -> Option<CheckResult> {
    match check {
        // The fit in the usable volume (F-802) is the first core check.
        Check::Overhang | Check::MinWall | Check::SmallestFeature | Check::BuildVolume => None,
    }
}

/// How many worker results [`Kept`] holds at least.
pub const KEPT: usize = 256;

/// What a worker check came to: its result, or why it could not run, such
/// as a part with no body. The caller picks the failure's type and which
/// failures to keep: one kept is not tried again until the part or its
/// limits change.
pub type Outcome<E = String> = Result<CheckResult, E>;

/// The worker results kept, by the part's version, the check and the
/// limits it ran with, the one used longest ago going first. A check is
/// deterministic (NF-09), so the same part checked against the same limits
/// is never checked twice (architecture, "Checks and targets").
#[derive(Debug, Clone)]
pub struct Kept<E = String> {
    kept: BTreeMap<String, Outcome<E>>,
    order: VecDeque<String>,
}

impl<E> Default for Kept<E> {
    fn default() -> Self {
        Self {
            kept: BTreeMap::new(),
            order: VecDeque::new(),
        }
    }
}

impl Kept {
    /// The key of `check` on the part `version` against `limits`. The
    /// limits are the finished numbers the worker gets, so a target whose
    /// values change under the same name checks again.
    pub fn key(version: &str, check: Check, limits: &Limits) -> String {
        let numbers = limits.for_worker(check).unwrap_or(Value::Null);
        format!("{version} {check} {numbers}")
    }
}

impl<E: Clone> Kept<E> {
    pub fn get(&mut self, key: &str) -> Option<Outcome<E>> {
        let found = self.kept.get(key).cloned()?;
        self.touch(key);
        Some(found)
    }

    /// Keep `outcome` under `key`; at least `room` outcomes stay.
    pub fn put(&mut self, key: String, outcome: Outcome<E>, room: usize) {
        self.kept.insert(key.clone(), outcome);
        self.touch(&key);
        while self.order.len() > room.max(KEPT) {
            if let Some(old) = self.order.pop_front() {
                self.kept.remove(&old);
            }
        }
    }

    fn touch(&mut self, key: &str) {
        self.order.retain(|k| k != key);
        self.order.push_back(key.to_string());
    }
}

#[cfg(test)]
mod tests;

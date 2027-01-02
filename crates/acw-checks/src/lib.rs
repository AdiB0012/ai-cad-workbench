//! Printability checks and their results (F-504, F-802, D-10;
//! docs/architecture.md, "Checks and targets").
//!
//! A check result says how a part came out against its manufacturing
//! target: pass, note, warn or fail, with what was measured and the limit it
//! was measured against. The limits are finished numbers from the target and
//! the rules engine (AD-04); the geometry worker only measures. This crate
//! holds no state and calls no worker: the rebuild gate in `acw-tools` runs
//! the checks and keeps their results.
//!
//! - **Core checks** read only the target and the rebuild result the gate
//!   kept, such as its bounding box, and the part's request. They run at
//!   once, also while the worker is busy or down, so an oversized part shows
//!   at once (F-802). The fit in the usable volume and the size of a text and
//!   of a gear's teeth are such checks: [`core_results`].
//! - **Worker checks** need the kernel's shapes: the worker's `check`
//!   method measures them, and [`read_answer`] turns its answer into
//!   results.
//!
//! A part is checked the way it lies on the plate: as modeled, its +Z up,
//! or as the user laid it (F-506). [`orientation`] scores the ways to lay
//! it down and says which box the part has as it prints.
//!
//! A check whose limit the target does not give, such as the minimum wall
//! of a printer whose line width is not known, does not run: the part's
//! checks name it with the reason, and it never passes on a guess. The sharp
//! corners of a part whose main load nobody named are no question at all, nor
//! is the size of its text or of its teeth where it has none, so those checks
//! are left out ([`Limits::concerning`]).
//!
//! [`explain`] says what each limit is made of (F-208).
//!
//! What placed parts come to where they stand is no check of a part against a
//! target: [`collisions`] says what counts there, and [`apart`] whether they
//! can be put together (F-112). [`spaces`] says whether a component has the
//! room it needs, before anything is built and after (F-407). [`vehicle`] takes
//! the measures of a vehicle from its wheels and its lowest point (F-411),
//! [`balance`] says what its axles carry, and [`cable`] how long a cable in it
//! has to be (F-406).
//!
//! A finding never blocks a commit; only a failed rebuild does (AD-17). It
//! holds the part's status until the user accepts it, which only a warning
//! allows ([`acceptance`]), or prints the part with the supports that hold it
//! ([`Check::held_by_supports`]).

pub mod acceptance;
pub mod apart;
pub mod balance;
pub mod cable;
pub mod collisions;
pub mod explain;
pub mod motion;
pub mod orientation;
pub mod spaces;
pub mod vehicle;

use std::collections::BTreeMap;
use std::fmt;
use std::sync::OnceLock;

use acw_print::{Target, VolumeVerdict};
use acw_rules::orientation::Axis;
use acw_rules::printability::{self, Printability};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

// The schema lists the names alone, as Appendix A does: `check_printability`'s
// summary says what is checked, and every word of a schema costs the model's
// window (F-307).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Check {
    // Faces that overhang more steeply than prints without support, with
    // nothing on both sides to hold them.
    Overhang,
    // Round holes on their side, too wide for their top to hold.
    HorizontalHole,
    // Level roofs held at both ends, too long to bridge.
    Bridge,
    // Places that start in mid-air.
    Island,
    // Closed hollows whose roof needs support, which nothing takes out.
    TrappedVolume,
    // Walls thinner than the material's minimum wall on the nozzle.
    MinWall,
    // Details smaller than the nozzle can draw.
    SmallestFeature,
    // Text too small to be read once printed.
    TextSize,
    // Teeth of a gear too fine for the nozzle.
    ToothSize,
    // Sharp inside corners across the part's main load.
    SharpCorner,
    // The part's fit in the target's usable volume (F-802).
    BuildVolume,
}

impl Check {
    /// Every check, in the order results list them.
    pub const ALL: [Self; 11] = [
        Self::Overhang,
        Self::HorizontalHole,
        Self::Bridge,
        Self::Island,
        Self::TrappedVolume,
        Self::MinWall,
        Self::SmallestFeature,
        Self::TextSize,
        Self::ToothSize,
        Self::SharpCorner,
        Self::BuildVolume,
    ];

    /// The check's name in tool inputs and results.
    pub fn name(self) -> &'static str {
        match self {
            Self::Overhang => "overhang",
            Self::HorizontalHole => "horizontal_hole",
            Self::Bridge => "bridge",
            Self::Island => "island",
            Self::TrappedVolume => "trapped_volume",
            Self::MinWall => "min_wall",
            Self::SmallestFeature => "smallest_feature",
            Self::TextSize => "text_size",
            Self::ToothSize => "tooth_size",
            Self::SharpCorner => "sharp_corner",
            Self::BuildVolume => "build_volume",
        }
    }

    /// Whether the geometry worker measures it. The others read only the
    /// target, the part's request and its rebuild result.
    pub fn needs_worker(self) -> bool {
        WORKER.contains(&self)
    }

    /// Whether it sees only the box around the part, not its outline or its
    /// faces, so its result cannot tell one part from another of that size.
    pub fn reads_the_box(self) -> bool {
        self == Self::BuildVolume
    }

    /// Whether a finding of it is only a note, which holds nothing: the
    /// part prints as it is, but could be stronger.
    pub fn only_notes(self) -> bool {
        self == Self::SharpCorner
    }

    /// Whether support in the slicer is the way to print a part it warns
    /// about as it is. A closed hollow is none: nothing takes the support
    /// out.
    pub fn needs_support(self) -> bool {
        matches!(self, Self::Overhang | Self::HorizontalHole | Self::Bridge)
    }

    /// Whether a part that prints with supports has nothing left of what it
    /// finds: also of a place that starts in mid-air, which is a failure
    /// without them. Supports make no wall thicker and no part smaller, and
    /// nothing takes them out of a closed hollow.
    pub fn held_by_supports(self) -> bool {
        self.needs_support() || self == Self::Island
    }

    /// Whether a finding of it is a place that hangs over, so a slicer that
    /// makes supports makes one there. The window's own list is `SUPPORT` in
    /// `ui/src/lib/analyze.ts`.
    pub fn hangs(self) -> bool {
        self.held_by_supports() || self == Self::TrappedVolume
    }

    /// Whether the part of `request` has what the check is about: a part
    /// without a text or a printed gear has none that could be too small.
    pub fn applies_to(self, request: &Value) -> bool {
        match self {
            Self::TextSize => of_type(request, "text").next().is_some(),
            Self::ToothSize => printed_gears(request).next().is_some(),
            _ => true,
        }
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

/// The checks that read only the target, the part's request and its rebuild
/// result.
pub const CORE: &[Check] = &[Check::TextSize, Check::ToothSize, Check::BuildVolume];

/// The checks the geometry worker measures.
pub const WORKER: &[Check] = &[
    Check::Overhang,
    Check::HorizontalHole,
    Check::Bridge,
    Check::Island,
    Check::TrappedVolume,
    Check::MinWall,
    Check::SmallestFeature,
    Check::SharpCorner,
];

/// How a check came out. The window shows pass green, warn yellow and fail
/// red (spec section 7); a note is grey and leaves the part green.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Status {
    Pass,
    /// It prints as it is, but could be better: this holds nothing.
    Note,
    /// It prints, but not as it lies: it needs support, or comes out weak.
    Warn,
    /// It does not print as it lies.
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
    /// How many there are: of island the places that start in mid-air, of
    /// trapped_volume the hollows, of text_size the texts too small, of
    /// tooth_size the gears too fine, of sharp_corner the pairs of faces that
    /// meet at one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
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
    /// How many more faces are past the limit that no feature named. Left
    /// out when there are none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unnamed_count: Option<u32>,
    /// build_volume, on a fail: how far the part's box reaches past the
    /// usable volume along X, Y and Z, as it lies; 0 along an axis that
    /// fits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excess_mm: Option<Vec<f64>>,
    /// build_volume: the box of the part as it lies, along X, Y and Z: X
    /// and Y on the plate, Z up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_mm: Option<Vec<f64>>,
    /// build_volume: the usable volume of the target's printer along X, Y
    /// and Z: the plate less its edge margin, and the printable height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usable_mm: Option<Vec<f64>>,
    /// build_volume, on a warning: the exclusion zones of the plate that
    /// leave the box no place, by name. The part fits only if its outline
    /// clears them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zones: Option<Vec<String>>,
    /// build_volume: how far the part is turned about Z where it fits only
    /// like that, counter-clockwise from above. The file for the slicer and
    /// the plates turn it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_deg: Option<u16>,
}

impl CheckResult {
    /// A result with nothing measured yet.
    pub fn new(check: Check, status: Status) -> Self {
        Self {
            check,
            status,
            value_mm: None,
            limit_mm: None,
            count: None,
            angle_deg: None,
            limit_deg: None,
            faces: None,
            unnamed_count: None,
            excess_mm: None,
            size_mm: None,
            usable_mm: None,
            zones: None,
            turn_deg: None,
        }
    }
}

/// A check that did not run because the target lacks what it measures
/// against, with the reason.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NotChecked {
    pub check: Check,
    pub reason: String,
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
    /// The checks asked for that could not run, in the same order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_checked: Vec<NotChecked>,
}

/// The worst status among `results`; `None` for none. A finding of a check
/// in `accepted` counts as a note: the user accepted it, or prints the part
/// with the supports that hold it, so it holds nothing back (F-900). A failure
/// that no supports hold stays one whatever `accepted` says.
pub fn worst(results: &[CheckResult], accepted: &[Check]) -> Option<Status> {
    let status = |result: &CheckResult| match result.status {
        Status::Warn if accepted.contains(&result.check) => Status::Note,
        Status::Fail if result.check.held_by_supports() && accepted.contains(&result.check) => {
            Status::Note
        }
        status => status,
    };
    results.iter().map(status).max()
}

/// What can keep a check from running.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The shipped rules do not read: a broken build.
    Rules(acw_rules::Error),
    /// The worker's answer lacks what the check needs.
    Answer(String),
    /// The part has no body to check, such as a part of standard parts
    /// only (F-401). A tool refuses it as `INVALID_INPUT`.
    NoBody,
    /// The part cannot lie on the face it was laid on, such as one an edit
    /// took away. Nothing else is tried in its place (F-106, F-506).
    Lost(orientation::Lost),
    /// The kept rebuild result lacks what a core check reads.
    Rebuilt(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rules(err) => write!(f, "the app's rules do not read: {err}"),
            Self::Answer(why) => write!(f, "the geometry worker's answer {why}"),
            Self::NoBody => f.write_str("the part has no body to check"),
            Self::Lost(lost) => lost.fmt(f),
            Self::Rebuilt(why) => write!(f, "the rebuild result {why}"),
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

/// The threshold angle at which a slicer makes supports under every overhang
/// the checks warn about, in degrees from the level: what the user sets there,
/// and the app when it slices (F-509, F-510). `None` without the rules.
pub fn support_angle_deg() -> Option<u32> {
    let limit = rules().ok()?.overhang.max_deg;
    Some(acw_print::slice::support_angle_deg(limit))
}

/// The finished numbers a part's checks measure against, from its target
/// and the rules (AD-04).
#[derive(Debug, Clone, PartialEq)]
pub struct Limits {
    /// The steepest overhang that prints without support, from the
    /// vertical.
    pub overhang_max_deg: f64,
    /// How far a ledge may jut out and still print without support, in mm,
    /// from the nozzle. A strip beside a bridge may hang free as far.
    pub max_ledge_mm: f64,
    /// The same for a ledge whose edge hangs free all round.
    pub max_rim_mm: f64,
    /// The widest gap that closes as it prints, in mm: a part starts in
    /// mid-air only over a wider one. From the thinnest layer of the
    /// target's nozzle.
    pub min_gap_mm: f64,
    /// The widest round hole that prints on its side without support, by
    /// its diameter in mm.
    pub hole_max_d_mm: f64,
    /// The longest bridge that prints without support, in mm.
    pub bridge_max_span_mm: f64,
    /// How far a surface may turn at an inside corner before it is sharp,
    /// in degrees.
    pub corner_max_turn_deg: f64,
    /// The axis of the model the part is mainly loaded along, as the user
    /// named it (F-506).
    pub load: Option<Axis>,
    /// How far a face may lean from the vertical and still be a wall.
    pub wall_max_lean_deg: f64,
    /// The thinnest wall that prints well, in mm: the material's minimum
    /// wall in perimeters, times the line width of the target's nozzle.
    /// Why it is not known, where the target holds no line width.
    pub min_wall_mm: Result<f64, String>,
    /// The thinnest detail that prints at all, in mm, from the nozzle.
    pub smallest_feature_mm: f64,
    /// How wide the thinnest stroke or hole of a text must be to be read
    /// once printed, in mm, from the nozzle.
    pub text_detail_mm: f64,
    /// The least module of a gear whose teeth print well, in mm, from the
    /// nozzle (F-410).
    pub tooth_module_mm: f64,
}

impl Limits {
    /// The limits for a part made for `target` and mainly loaded along
    /// `load`, if the user named that.
    pub fn of(target: &Target, load: Option<Axis>, rules: &Printability) -> Self {
        let nozzle_mm = target.nozzle.diameter_mm;
        // The target's own rules hold it to one of its printer's nozzles.
        let layer_mm = target
            .printer
            .nozzle(nozzle_mm, target.nozzle.material)
            .map_or(0.0, |nozzle| nozzle.min_layer_mm);
        let perimeters = target.material.min_wall.perimeters;
        let min_wall_mm = match target.print_defaults() {
            Some(defaults) => Ok(f64::from(perimeters) * defaults.line_width_mm),
            None => Err(format!(
                "the line width of the {} with a {} mm nozzle is not known, so its minimum wall \
                 of {perimeters} perimeters has no length: an imported printer holds no print \
                 settings, and a target pinned before they shipped gets them with set_target \
                 refresh",
                // NF-12: an imported printer's name came from a slicer's
                // file, and this reason reaches the model.
                target.printer.label(),
                nozzle_mm
            )),
        };
        Self {
            overhang_max_deg: rules.overhang.max_deg,
            max_ledge_mm: rules.ledge.nozzles * nozzle_mm,
            max_rim_mm: rules.ledge.rim_nozzles * nozzle_mm,
            min_gap_mm: rules.island.gap_layers * layer_mm,
            hole_max_d_mm: rules.horizontal_hole.max_d_mm,
            bridge_max_span_mm: rules.bridge.max_span_mm,
            corner_max_turn_deg: rules.sharp_corner.max_turn_deg,
            load,
            wall_max_lean_deg: rules.walls.max_lean_deg,
            min_wall_mm,
            smallest_feature_mm: rules.smallest_feature.nozzles * nozzle_mm,
            text_detail_mm: rules.text.detail_nozzles * nozzle_mm,
            tooth_module_mm: rules.tooth.module_nozzles * nozzle_mm,
        }
    }

    /// The checks among `wanted` that say something at all about the part of
    /// `request`. Corners are weak where a load turns, so a part whose main
    /// load nobody named has none to note, and a part without a text or a
    /// printed gear has none that could be too small.
    pub fn concerning(&self, request: &Value, wanted: &[Check]) -> Vec<Check> {
        let loaded = |check: Check| check != Check::SharpCorner || self.load.is_some();
        wanted
            .iter()
            .copied()
            .filter(|&check| loaded(check) && check.applies_to(request))
            .collect()
    }

    /// Why `check` cannot run against these limits, or `None`.
    pub fn unknown(&self, check: Check) -> Option<&str> {
        match (check, &self.min_wall_mm) {
            (Check::MinWall, Err(why)) => Some(why),
            (Check::SharpCorner, _) if self.load.is_none() => {
                Some("the part's main load is not known: name its axis with set_orientation load")
            }
            _ => None,
        }
    }

    /// The limits that say what hangs over and what holds it. The worker
    /// tells holes, bridges and islands from overhangs by them.
    fn hang(&self) -> Map<String, Value> {
        [
            ("max_deg", self.overhang_max_deg),
            ("max_ledge_mm", self.max_ledge_mm),
            ("max_rim_mm", self.max_rim_mm),
            ("min_gap_mm", self.min_gap_mm),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_string(), json!(value)))
        .collect()
    }

    /// The limits that say what prints without support, in the worker's
    /// words.
    pub(crate) fn unsupported(&self) -> Map<String, Value> {
        let mut limits = self.hang();
        limits.insert("max_d_mm".into(), json!(self.hole_max_d_mm));
        limits.insert("max_span_mm".into(), json!(self.bridge_max_span_mm));
        limits
    }

    /// What the worker's `check` takes for `check`: its limits, or `None`
    /// for a check the worker does not measure or that cannot run.
    pub fn for_worker(&self, check: Check) -> Option<Value> {
        let wall =
            |min_mm: f64| json!({ "min_mm": min_mm, "max_lean_deg": self.wall_max_lean_deg });
        let hang = |key: &str, value: f64| {
            let mut limits = self.hang();
            limits.insert(key.into(), json!(value));
            Value::Object(limits)
        };
        match check {
            Check::Overhang => Some(Value::Object(self.hang())),
            Check::HorizontalHole => Some(hang("max_d_mm", self.hole_max_d_mm)),
            Check::Bridge => Some(hang("max_span_mm", self.bridge_max_span_mm)),
            Check::Island => Some(json!({ "min_gap_mm": self.min_gap_mm })),
            Check::TrappedVolume => Some(Value::Object(self.unsupported())),
            Check::MinWall => self.min_wall_mm.as_ref().ok().map(|&mm| wall(mm)),
            Check::SmallestFeature => Some(wall(self.smallest_feature_mm)),
            Check::SharpCorner => self.load.map(
                |load| json!({ "load": load.name(), "max_turn_deg": self.corner_max_turn_deg }),
            ),
            Check::TextSize | Check::ToothSize | Check::BuildVolume => None,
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

/// A length is past its limit only by more than this, in mm, as the worker
/// lists faces, so a wall or a bridge drawn at the limit passes (NF-21).
pub const LENGTH_SLACK_MM: f64 = 1e-6;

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
            // The top of a wide hole and a long bridge sag: both print, but
            // need support to come out true.
            Check::HorizontalHole => longest(check, "widest_mm", limits.hole_max_d_mm, measured)?,
            Check::Bridge => longest(check, "longest_mm", limits.bridge_max_span_mm, measured)?,
            // A layer in mid-air has nothing to lie on: it does not print.
            Check::Island => counted(check, Status::Fail, measured)?,
            // It prints, with the support left inside for good or without
            // any, sagging.
            Check::TrappedVolume => counted(check, Status::Warn, measured)?,
            Check::SharpCorner => counted(check, Status::Note, measured)?,
            // A wall a little thinner than its perimeters prints, but weak.
            Check::MinWall => {
                let Ok(limit) = limits.min_wall_mm else {
                    return Err(Error::Answer(format!("has {check}, which could not run")));
                };
                thinnest(check, limit, Status::Warn, measured)?
            }
            // A detail thinner than the nozzle does not print at all.
            Check::SmallestFeature => {
                thinnest(check, limits.smallest_feature_mm, Status::Fail, measured)?
            }
            Check::TextSize | Check::ToothSize | Check::BuildVolume => {
                return Err(Error::Answer(format!(
                    "has {check}, which no worker measures"
                )));
            }
        });
    }
    Ok(results)
}

/// An overhang past the limit needs support: the part prints, but not as
/// it lies, so it warns. Nothing about an overhang fails.
fn overhang(limits: &Limits, measured: &Value) -> Result<CheckResult, Error> {
    let angle = measured
        .get("angle_deg")
        .and_then(Value::as_f64)
        .filter(|a| a.is_finite())
        .ok_or_else(|| Error::Answer("gives no overhang angle_deg".into()))?;
    let status = if angle > limits.overhang_max_deg + ANGLE_SLACK_DEG {
        Status::Warn
    } else {
        Status::Pass
    };
    Ok(CheckResult {
        angle_deg: Some(angle),
        limit_deg: Some(limits.overhang_max_deg),
        faces: Some(names(measured)?),
        unnamed_count: unnamed(measured)?,
        ..CheckResult::new(Check::Overhang, status)
    })
}

/// The length an answer gives under `key`; `None` when nothing was there to
/// measure.
fn length(check: Check, key: &str, measured: &Value) -> Result<Option<f64>, Error> {
    let missing = || Error::Answer(format!("gives no {check} {key}"));
    match measured.get(key).ok_or_else(missing)? {
        Value::Null => Ok(None),
        value => value
            .as_f64()
            .filter(|mm| mm.is_finite() && *mm >= 0.0)
            .map(Some)
            .ok_or_else(missing),
    }
}

/// A check of a length that needs support past `limit`: the longest one
/// there is, given under `key`.
fn longest(check: Check, key: &str, limit: f64, measured: &Value) -> Result<CheckResult, Error> {
    let value = length(check, key, measured)?;
    let status = match value {
        Some(mm) if mm > limit + LENGTH_SLACK_MM => Status::Warn,
        _ => Status::Pass,
    };
    Ok(CheckResult {
        value_mm: value,
        limit_mm: Some(limit),
        faces: Some(names(measured)?),
        unnamed_count: unnamed(measured)?,
        ..CheckResult::new(check, status)
    })
}

/// A check that finds places of a kind the part had better not have: it
/// comes out as `any` when there are some.
fn counted(check: Check, any: Status, measured: &Value) -> Result<CheckResult, Error> {
    let count = measured
        .get("count")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| Error::Answer(format!("gives no {check} count")))?;
    Ok(CheckResult {
        count: Some(count),
        faces: Some(names(measured)?),
        unnamed_count: unnamed(measured)?,
        ..CheckResult::new(check, if count > 0 { any } else { Status::Pass })
    })
}

/// A wall check: the thinnest wall against `limit`, `below` when it is
/// thinner. A part with no face that counts as a wall passes, with nothing
/// measured.
fn thinnest(
    check: Check,
    limit: f64,
    below: Status,
    measured: &Value,
) -> Result<CheckResult, Error> {
    let value = length(check, "thinnest_mm", measured)?;
    let status = match value {
        Some(t) if t < limit - LENGTH_SLACK_MM => below,
        _ => Status::Pass,
    };
    Ok(CheckResult {
        value_mm: value,
        limit_mm: Some(limit),
        faces: Some(names(measured)?),
        unnamed_count: unnamed(measured)?,
        ..CheckResult::new(check, status)
    })
}

/// How many faces an answer counts beside the ones it names; `None` for
/// none.
fn unnamed(measured: &Value) -> Result<Option<u32>, Error> {
    let count = measured
        .get("unnamed")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| Error::Answer("does not count the faces without a name".into()))?;
    Ok((count > 0).then_some(count))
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

/// The results of the core checks among `wanted`, from the target, its
/// limits, the part's request and the rebuild result the gate kept. A part
/// with no body has nothing to check: [`Error::NoBody`], as the worker
/// answers for its checks.
pub fn core_results(
    target: &Target,
    limits: &Limits,
    request: &Value,
    rebuilt: &Value,
    wanted: &[Check],
) -> Result<Vec<CheckResult>, Error> {
    let mut results = Vec::new();
    for &check in wanted.iter().filter(|c| CORE.contains(c)) {
        results.push(match check {
            Check::TextSize => text_size(limits, request, rebuilt)?,
            Check::ToothSize => tooth_size(limits, request, rebuilt)?,
            Check::BuildVolume => build_volume(target, rebuilt)?,
            _ => continue,
        });
    }
    Ok(results)
}

/// The features of the type `kind` in `request`.
fn of_type<'v>(request: &'v Value, kind: &'static str) -> impl Iterator<Item = &'v Value> {
    let features = request.get("features").and_then(Value::as_array);
    features
        .into_iter()
        .flatten()
        .filter(move |f| f.get("type").and_then(Value::as_str) == Some(kind))
}

/// The gears of `request` that are printed. Nobody prints a bought one.
fn printed_gears(request: &Value) -> impl Iterator<Item = &Value> {
    of_type(request, "gear").filter(|gear| gear.get("bought") != Some(&json!(true)))
}

/// Whether the nozzle can draw the teeth of the part's gears (F-410), by
/// their module. The result gives the module of the finest gear, and the
/// least one for the nozzle. A gear that a later feature cut away does not
/// count.
fn tooth_size(limits: &Limits, request: &Value, rebuilt: &Value) -> Result<CheckResult, Error> {
    if part_corners(rebuilt)?.is_none() {
        return Err(Error::NoBody);
    }
    let mut finest: Option<f64> = None;
    let (mut faces, mut fine) = (Vec::new(), 0);
    for gear in printed_gears(request) {
        let id = gear.get("id").and_then(Value::as_str).unwrap_or_default();
        let module = gear
            .get("module_mm")
            .and_then(Value::as_f64)
            .filter(|mm| mm.is_finite() && *mm > 0.0)
            .ok_or_else(|| Error::Rebuilt(format!("comes from a gear {id:?} with no module_mm")))?;
        let mut teeth = made_by(rebuilt, id);
        teeth.retain(|name| name.ends_with(".teeth"));
        if teeth.is_empty() {
            continue;
        }
        if module < limits.tooth_module_mm - LENGTH_SLACK_MM {
            fine += 1;
            faces.extend(teeth);
        }
        finest = Some(finest.map_or(module, |known| known.min(module)));
    }
    faces.sort();
    faces.dedup();
    let status = if fine > 0 { Status::Warn } else { Status::Pass };
    Ok(CheckResult {
        value_mm: finest,
        limit_mm: finest.map(|_| limits.tooth_module_mm),
        count: Some(fine),
        faces: Some(faces),
        ..CheckResult::new(Check::ToothSize, status)
    })
}

/// Whether the texts of the part can be read once printed (ACW-99). The
/// thinnest stroke or hole of a text must be as wide as `limits` say, so each
/// text has a smallest height of its own: a text with an "e" needs a larger
/// one than an "L". The result gives the height of the text that misses it by
/// most, and that smallest height.
///
/// The faces come from the rebuild result, so the copies of a text are named
/// with it, and a text that a later feature cut away does not count.
fn text_size(limits: &Limits, request: &Value, rebuilt: &Value) -> Result<CheckResult, Error> {
    if part_corners(rebuilt)?.is_none() {
        return Err(Error::NoBody);
    }
    let mut worst: Option<(f64, f64)> = None;
    let (mut faces, mut small) = (Vec::new(), 0);
    for text in of_type(request, "text") {
        let id = text.get("id").and_then(Value::as_str).unwrap_or_default();
        let size = |key: &str| {
            text.get(key)
                .and_then(Value::as_f64)
                .filter(|mm| mm.is_finite() && *mm > 0.0)
                .ok_or_else(|| Error::Rebuilt(format!("comes from a text {id:?} with no {key}")))
        };
        let (height, detail) = (size("height_mm")?, size("detail_mm")?);
        let made = made_by(rebuilt, id);
        if made.is_empty() {
            continue;
        }
        // The next hundredth up, so a text made as high as the window says
        // passes.
        let needed = limits.text_detail_mm * height / detail;
        let needed = ((needed * 100.0 - LENGTH_SLACK_MM).ceil() / 100.0).max(0.0);
        if height < needed - LENGTH_SLACK_MM {
            small += 1;
            faces.extend(made);
        }
        if worst.is_none_or(|(h, n)| height / needed < h / n) {
            worst = Some((height, needed));
        }
    }
    faces.sort();
    faces.dedup();
    let status = if small > 0 {
        Status::Warn
    } else {
        Status::Pass
    };
    Ok(CheckResult {
        value_mm: worst.map(|(height, _)| height),
        limit_mm: worst.map(|(_, needed)| needed),
        count: Some(small),
        faces: Some(faces),
        ..CheckResult::new(Check::TextSize, status)
    })
}

/// The names of the faces that the feature `id` made, and of their copies,
/// in the bodies of a rebuild result. A copy's name ends in the name of the
/// face it copies (Appendix B, 5.1).
fn made_by(rebuilt: &Value, id: &str) -> Vec<String> {
    let bodies = rebuilt.get("bodies").and_then(Value::as_object);
    let names = bodies
        .into_iter()
        .flat_map(|bodies| bodies.values())
        .filter_map(|body| body.get("names").and_then(Value::as_object))
        .flat_map(|names| names.keys());
    let made = |name: &str| {
        let own = name.rsplit('/').next().unwrap_or(name);
        own.strip_prefix(id)
            .is_some_and(|role| role.starts_with('.'))
    };
    names.filter(|name| made(name)).cloned().collect()
}

/// The fit of the part in the usable volume of the target's printer (F-802),
/// as `acw_print::Usable::fit_turned` decides it. A part past a limit, however
/// it is turned about Z, does not print: it fails, with the excess per axis of
/// its box. A box that fits but finds no place clear of the exclusion zones
/// warns with their names: nobody can say whether the part clears them where
/// its outline is not known, or does not in the middle of the bed.
fn build_volume(target: &Target, rebuilt: &Value) -> Result<CheckResult, Error> {
    let fit = orientation::Lying::of(rebuilt)?.fit(&target.printer.usable);
    let status = match fit.verdict {
        VolumeVerdict::Fits => Status::Pass,
        VolumeVerdict::Zones => Status::Warn,
        VolumeVerdict::TooBig => Status::Fail,
    };
    Ok(CheckResult {
        excess_mm: (status == Status::Fail).then(|| fit.excess_mm.to_vec()),
        size_mm: Some(fit.size_mm.to_vec()),
        usable_mm: Some(fit.limit_mm.to_vec()),
        zones: (status == Status::Warn).then_some(fit.zones),
        turn_deg: (fit.turn_deg != 0).then_some(fit.turn_deg),
        ..CheckResult::new(Check::BuildVolume, status)
    })
}

/// A box, by its lowest and its highest corner.
type Corners = ([f64; 3], [f64; 3]);

/// The box around the bodies of a rebuild result, or `None` for a rebuild
/// with no body. Standard parts are no bodies of the part (F-401): the
/// rebuild lists them apart.
pub(crate) fn part_corners(rebuilt: &Value) -> Result<Option<Corners>, Error> {
    let bodies = rebuilt
        .get("bodies")
        .and_then(Value::as_object)
        .ok_or_else(|| Error::Rebuilt("lists no bodies".into()))?;
    let mut corners: Option<Corners> = None;
    for (name, body) in bodies {
        let corner = |key: &str| {
            body.get("bbox_mm")
                .and_then(|b| b.get(key))
                .and_then(point)
                .ok_or_else(|| Error::Rebuilt(format!("gives body {name:?} no bbox_mm {key}")))
        };
        let (min, max) = (corner("min")?, corner("max")?);
        corners = Some(match corners {
            None => (min, max),
            Some((lo, hi)) => (
                std::array::from_fn(|i| lo[i].min(min[i])),
                std::array::from_fn(|i| hi[i].max(max[i])),
            ),
        });
    }
    Ok(corners)
}

/// The size of that box along X, Y and Z.
pub(crate) fn part_box(rebuilt: &Value) -> Result<Option<[f64; 3]>, Error> {
    let Some((min, max)) = part_corners(rebuilt)? else {
        return Ok(None);
    };
    let size: [f64; 3] = std::array::from_fn(|i| max[i] - min[i]);
    if size.iter().any(|s| !s.is_finite() || *s < 0.0) {
        return Err(Error::Rebuilt(format!(
            "gives a box from {min:?} to {max:?}, which has no size"
        )));
    }
    Ok(Some(size))
}

/// A point `[x, y, z]` of finite numbers.
pub(crate) fn point(value: &Value) -> Option<[f64; 3]> {
    match value.as_array()?.as_slice() {
        [x, y, z] => {
            let p = [x.as_f64()?, y.as_f64()?, z.as_f64()?];
            p.iter().all(|c| c.is_finite()).then_some(p)
        }
        _ => None,
    }
}

/// How many worker results [`Kept`] holds at least.
pub const KEPT: usize = 256;

/// What a worker check came to: its result, or why it could not run, such
/// as a part with no body. The caller picks the failure's type and which
/// failures to keep: one kept is not tried again until the part or its
/// limits change.
pub type Outcome<E = String> = Result<CheckResult, E>;

/// The worker results kept, by the part's version, how it lies on the
/// plate, the check and the limits it ran with, the one used longest ago
/// going first. A check is deterministic (NF-09), so the same part checked
/// against the same limits is never checked twice (architecture, "Checks
/// and targets").
#[derive(Debug, Clone)]
pub struct Kept<E = String, T = CheckResult> {
    /// Each outcome with the turn it was last used in.
    kept: BTreeMap<String, (u64, Result<T, E>)>,
    /// The keys by that turn, so the one used longest ago is found at once,
    /// however many are kept.
    used: BTreeMap<u64, String>,
    turn: u64,
}

impl<E, T> Default for Kept<E, T> {
    fn default() -> Self {
        Self {
            kept: BTreeMap::new(),
            used: BTreeMap::new(),
            turn: 0,
        }
    }
}

impl Kept {
    /// The key of `check` on the part `version` against `limits`, for a
    /// part that lies as `lies` says: empty as modeled. The limits are the
    /// finished numbers the worker gets, so a target whose values change
    /// under the same name checks again.
    pub fn key(version: &str, lies: &str, check: Check, limits: &Limits) -> String {
        let numbers = limits.for_worker(check).unwrap_or(Value::Null);
        format!("{version} {lies} {check} {numbers}")
    }
}

impl<E, T> Kept<E, T> {
    /// How many outcomes are kept.
    pub fn len(&self) -> usize {
        self.kept.len()
    }

    pub fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }
}

impl<E: Clone, T: Clone> Kept<E, T> {
    pub fn get(&mut self, key: &str) -> Option<Result<T, E>> {
        let (used, outcome) = self.kept.get_mut(key)?;
        let found = outcome.clone();
        self.turn += 1;
        if let Some(key) = self.used.remove(used) {
            self.used.insert(self.turn, key);
        }
        *used = self.turn;
        Some(found)
    }

    /// Whether something is kept under `key`. Asking does not count as a use.
    pub fn has(&self, key: &str) -> bool {
        self.kept.contains_key(key)
    }

    /// Keep `outcome` under `key`; at least `room` outcomes stay.
    pub fn put(&mut self, key: String, outcome: Result<T, E>, room: usize) {
        self.turn += 1;
        if let Some((used, _)) = self.kept.insert(key.clone(), (self.turn, outcome)) {
            self.used.remove(&used);
        }
        self.used.insert(self.turn, key);
        while self.used.len() > room.max(KEPT) {
            if let Some((_, oldest)) = self.used.pop_first() {
                self.kept.remove(&oldest);
            }
        }
    }

    /// Lets go of the failures of the part `version` that `drop` picks, of
    /// any check and limits, so the next ask tries those checks again.
    /// Results stay: a check is deterministic (NF-09).
    pub fn forget_failures(&mut self, version: &str, drop: impl Fn(&E) -> bool) {
        let prefix = format!("{version} ");
        self.kept.retain(|key, (used, outcome)| {
            let goes = key.starts_with(&prefix) && matches!(outcome, Err(err) if drop(err));
            if goes {
                self.used.remove(used);
            }
            !goes
        });
    }

    /// Lets go of what is kept under `key`, a result too.
    pub fn forget(&mut self, key: &str) {
        if let Some((used, _)) = self.kept.remove(key) {
            self.used.remove(&used);
        }
    }
}

#[cfg(test)]
mod tests;

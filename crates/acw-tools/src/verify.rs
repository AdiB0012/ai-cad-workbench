//! Verify: the core measures the plan's assertions on the model a turn
//! sees, the staged workspace while it is open (F-204, AD-18; Appendix A,
//! 2.8). The model never marks its own work as done: a result counts as
//! done only when code has measured it.
//!
//! - **Names resolve here, not in the plan.** A plan may name parts,
//!   features and faces its own steps will make, so `submit_plan` checks
//!   only that each assertion can be measured. A name that does not exist
//!   when Verify runs fails its assertion and says so.
//! - **Each kind is measured by code.** `size` reads the part's box from
//!   its rebuild. `hole` reads the hole feature from the graph and its
//!   holes from the rebuild: each hole the feature should make must be
//!   there, and with a bound the kernel measures the diameter of every
//!   hole's wall. `clearance` is the kernel's
//!   shortest distance between two named faces. `fits_target` puts the
//!   part's box in the usable volume of the printer its target pins
//!   (F-802).
//! - **What this version cannot check is said, not passed.** `checks_pass`
//!   needs the print checks (F-504), so Verify reports it as not checked.
//!   So it does for `fits_target` on a part without a usable target, and
//!   for a box that fits the usable volume but finds no place on the plate
//!   clear of its exclusion zones: the box cannot say whether the part's
//!   outline clears them. Each keeps a plan from being shown as done.
//! - **After each step, only what is kept.** [`Depth::Quick`] reads the
//!   rebuilds the gate kept and asks the kernel nothing, so it is cheap
//!   enough to run after every call of a turn. What needs the kernel, and
//!   a hole feature a later step makes, wait for [`Depth::Full`], when the
//!   build is done.

use acw_core::ProjectState;
use serde::Serialize;
use serde_json::{Value, json};

use acw_print::VolumeVerdict;

use crate::geometry::{Gate, all_names, part_size};
use crate::target::{imported_printer, made_for};
use crate::tools::submit_plan::{Assertion, AssertionKind, SubmitPlanInput};
use crate::types::BaseAxis;

/// Two lengths closer than this, in mm, are equal: the kernel's numbers
/// carry rounding noise far below what a print shows (NF-21).
pub const SLACK_MM: f64 = 1e-6;

/// How much Verify measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    /// Only from the rebuilds the gate kept: after each step of a turn.
    /// An assertion that needs the kernel's own measurement, or names a
    /// feature not built yet, is pending.
    Quick,
    /// Every assertion, with the kernel's measurements: once the build is
    /// done.
    Full,
}

/// Where one assertion stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Code measured it, and it holds.
    Passed,
    /// Code measured it, and it does not hold; or what it names is missing.
    Failed,
    /// It needs the kernel's measurement, or what it names is not built
    /// yet: both wait until the build is done ([`Depth::Quick`] only).
    Pending,
    /// This version cannot check it, or what it is checked against is
    /// missing, such as the part's target.
    Unchecked,
}

/// One assertion as Verify found it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Check {
    /// The assertion's id in the plan.
    pub id: String,
    pub status: Status,
    /// The length code measured, in mm: the extent for `size`, the
    /// diameter for `hole`, the distance for `clearance`. `fits_target`
    /// has none: its detail gives the excess along each axis.
    pub measured_mm: Option<f64>,
    /// Why it failed, waits or was not checked, in the core's words.
    pub detail: Option<String>,
}

impl Check {
    fn new(id: &str, status: Status, measured_mm: Option<f64>, detail: Option<String>) -> Self {
        Self {
            id: id.to_string(),
            status,
            measured_mm,
            detail,
        }
    }

    fn passed(id: &str, measured_mm: Option<f64>) -> Self {
        Self::new(id, Status::Passed, measured_mm, None)
    }

    fn failed(id: &str, measured_mm: Option<f64>, detail: impl Into<String>) -> Self {
        Self::new(id, Status::Failed, measured_mm, Some(detail.into()))
    }
}

/// The plan's assertions as Verify found them, in the plan's order.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Verdict {
    pub checks: Vec<Check>,
}

impl Verdict {
    /// Every assertion was measured and holds: the result is done.
    pub fn passed(&self) -> bool {
        !self.checks.is_empty() && self.checks.iter().all(|c| c.status == Status::Passed)
    }

    /// Some assertion was measured and does not hold.
    pub fn failed(&self) -> bool {
        self.count(Status::Failed) > 0
    }

    pub fn count(&self, status: Status) -> usize {
        self.checks.iter().filter(|c| c.status == status).count()
    }
}

/// Measures `plan`'s assertions on `state`. With `parts`, only the
/// assertions about those parts. Nothing changes but the results the gate
/// keeps.
pub fn verify(
    plan: &SubmitPlanInput,
    state: &ProjectState,
    gate: &mut Gate,
    depth: Depth,
    parts: Option<&[String]>,
) -> Verdict {
    let checks = plan
        .assertions
        .iter()
        .filter(|a| {
            parts.is_none_or(|parts| {
                a.part
                    .as_ref()
                    .is_some_and(|p| parts.iter().any(|q| q == p.as_str()))
            })
        })
        .map(|a| check(a, state, gate, depth))
        .collect();
    Verdict { checks }
}

fn check(a: &Assertion, state: &ProjectState, gate: &mut Gate, depth: Depth) -> Check {
    let id = a.id.as_str();
    match a.kind {
        AssertionKind::ChecksPass => {
            return Check::new(
                id,
                Status::Unchecked,
                None,
                Some("the print checks (F-504) do not run in this version".into()),
            );
        }
        AssertionKind::Size
        | AssertionKind::Hole
        | AssertionKind::Clearance
        | AssertionKind::FitsTarget => {}
    }
    // submit_plan made sure every assertion names its part.
    let Some(part) = a.part.as_ref().map(|p| p.as_str()) else {
        return Check::failed(id, None, "the assertion names no part");
    };
    let result = match gate.rebuilt(state, part) {
        Ok(Some(result)) => result,
        Ok(None) => return Check::failed(id, None, format!("there is no part {part:?}")),
        Err(err) => {
            return Check::failed(
                id,
                None,
                format!("part {part:?} does not rebuild: {}", err.message),
            );
        }
    };
    match a.kind {
        AssertionKind::Size => size(a, part, &result),
        AssertionKind::FitsTarget => fits_target(id, part, state, &result),
        AssertionKind::Hole => hole(a, part, state, &result, gate, depth),
        _ => clearance(a, part, state, gate, depth),
    }
}

fn size(a: &Assertion, part: &str, result: &Value) -> Check {
    let id = a.id.as_str();
    let Some((_, bbox)) = part_size(result) else {
        return Check::failed(id, None, format!("part {part:?} has no body"));
    };
    let (index, axis) = match a.axis {
        Some(BaseAxis::X) => (0, "X"),
        Some(BaseAxis::Y) => (1, "Y"),
        Some(BaseAxis::Z) => (2, "Z"),
        None => return Check::failed(id, None, "a size assertion names its axis"),
    };
    let Some(extent) = bbox["size"][index].as_f64() else {
        return Check::failed(id, None, format!("part {part:?} has no size along {axis}"));
    };
    bounded(id, extent, a, &format!("its extent along {axis}"))
}

/// Whether the part's box fits the usable volume of its target's printer
/// (F-802). It reads the box of the kept rebuild, so it needs no kernel and
/// holds after each step as after the build. A part without a usable
/// target is not checked: a target is the user's choice (F-800), not
/// something the model fixes by building.
fn fits_target(id: &str, part: &str, state: &ProjectState, result: &Value) -> Check {
    let unchecked = |detail: String| Check::new(id, Status::Unchecked, None, Some(detail));
    let target = match made_for(state, part) {
        Some((_, Ok(target))) => target,
        // NF-12: an imported printer's name and plates came from a
        // slicer's file, and the error may quote them. A verdict comes from
        // the core and quotes no outside text, so it leaves the error out.
        Some((name, Err(_))) if imported_printer(state, &name) => {
            return unchecked(format!(
                "part {part:?} is made for a target whose imported printer cannot be used \
                 until the target is set again"
            ));
        }
        Some((name, Err(err))) => {
            return unchecked(format!(
                "part {part:?} is made for the target {name:?}, which cannot be used until \
                 it is set again: {err}"
            ));
        }
        None => {
            return unchecked(format!(
                "part {part:?} has no manufacturing target: neither it nor the project names one"
            ));
        }
    };
    let Some((_, bbox)) = part_size(result) else {
        return Check::failed(id, None, format!("part {part:?} has no body"));
    };
    let size = [0, 1, 2].map(|i| bbox["size"][i].as_f64().unwrap_or(f64::NAN));
    let fit = target.printer.usable.fit(size);
    // NF-12: the name of a printer imported from a slicer came from the
    // slicer's file, so the verdict calls it the imported printer.
    let printer = if target.printer.imported.is_some() {
        "imported printer"
    } else {
        target.printer.name.as_str()
    };
    let problem = || fit.problem().map(|p| format!("on the {printer}, {p}"));
    match fit.verdict {
        // A part that fits only once turned says so.
        VolumeVerdict::Fits => Check::new(id, Status::Passed, None, fit.note()),
        VolumeVerdict::TooBig => Check::new(id, Status::Failed, None, problem()),
        VolumeVerdict::Zones => Check::new(id, Status::Unchecked, None, problem()),
    }
}

fn hole(
    a: &Assertion,
    part: &str,
    state: &ProjectState,
    result: &Value,
    gate: &mut Gate,
    depth: Depth,
) -> Check {
    let id = a.id.as_str();
    let Some(feature) = a.feature.as_ref().map(|f| f.as_str()) else {
        return Check::failed(id, None, "a hole assertion names its feature");
    };
    let found = state
        .part(part)
        .and_then(|graph| graph["features"].as_array())
        .and_then(|features| features.iter().find(|f| f["id"] == feature));
    let Some(found) = found else {
        // After a step, a feature a later step makes is not there yet.
        if depth == Depth::Quick {
            return Check::new(
                id,
                Status::Pending,
                None,
                Some(format!("feature {feature:?} is not built yet")),
            );
        }
        return Check::failed(
            id,
            None,
            format!("part {part:?} has no feature {feature:?}"),
        );
    };
    if found["suppressed"] == true {
        return Check::failed(id, None, format!("feature {feature:?} is suppressed"));
    }
    // The holes the feature makes, by point, each with its wall's name.
    let names = final_names(result);
    let Some(holes) = holes_of(state, part, found, &names) else {
        return Check::failed(
            id,
            None,
            format!(
                "feature {feature:?} is of type {} and makes no holes: a hole is an add_hole \
                 feature, or an extrude that cuts circles",
                found["type"].as_str().unwrap_or("unknown")
            ),
        );
    };
    // An extrude cuts plain holes, without a size.
    let (kind, size) = if found["type"] == "hole" {
        (found["kind"].as_str(), found["size"].as_str())
    } else {
        (Some("plain"), None)
    };
    if let Some(want) = a.hole_kind {
        let want = serde_json::to_value(want).unwrap_or_default();
        let want = want.as_str().unwrap_or_default();
        if kind != Some(want) {
            return Check::failed(
                id,
                None,
                format!(
                    "feature {feature:?} makes {} holes, and the plan says {want}",
                    kind.unwrap_or("unknown")
                ),
            );
        }
    }
    if let Some(want) = &a.size
        && size != Some(want.as_str())
    {
        return Check::failed(
            id,
            None,
            format!(
                "feature {feature:?} has size {}, and the plan says {}",
                size.unwrap_or("none"),
                want.as_str()
            ),
        );
    }
    // The holes the assertion is about: the one at its point, or every
    // hole of the feature. Each must be built: its wall is in the part.
    let walls: Vec<String> = match &a.point {
        Some(point) => holes
            .iter()
            .filter(|(p, _)| p == point.as_str())
            .map(|(_, wall)| wall.clone())
            .collect(),
        None => holes.iter().map(|(_, wall)| wall.clone()).collect(),
    };
    let missing = match &a.point {
        Some(point) if walls.is_empty() => Some(point.as_str()),
        _ => holes
            .iter()
            .find(|(_, wall)| walls.contains(wall) && !names.contains(wall))
            .map(|(p, _)| p.as_str()),
    };
    if let Some(point) = missing {
        return Check::failed(
            id,
            None,
            format!("feature {feature:?} made no hole at point {point:?}"),
        );
    }
    if walls.is_empty() {
        return Check::failed(id, None, format!("feature {feature:?} made no hole"));
    }
    if a.min_mm.is_none() && a.max_mm.is_none() {
        return Check::passed(id, None);
    }
    if depth == Depth::Quick {
        return Check::new(
            id,
            Status::Pending,
            None,
            Some("the diameter is measured when the build is done".into()),
        );
    }
    // Each hole is measured: circles cut by one extrude may differ. The
    // first hole out of bounds fails the check.
    let mut diameters = Vec::new();
    for wall in &walls {
        let measure = json!({ "what": "radius", "refs": [{ "face": wall, "expect": "all" }] });
        let diameter = match gate.query(state, part, measure) {
            Ok(found) => match found["radius_mm"].as_f64() {
                Some(radius) => 2.0 * radius,
                None => {
                    return Check::failed(
                        id,
                        None,
                        format!("the kernel gave no radius for {wall}"),
                    );
                }
            },
            Err(err) => {
                return Check::failed(
                    id,
                    None,
                    format!("{wall} could not be measured: {}", err.message),
                );
            }
        };
        let check = bounded(id, diameter, a, &format!("the diameter of {wall}"));
        if check.status == Status::Failed {
            return check;
        }
        diameters.push(diameter);
    }
    let (low, high) = diameters
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), d| {
            (lo.min(*d), hi.max(*d))
        });
    if high - low <= SLACK_MM {
        Check::passed(id, Some(low))
    } else {
        Check::new(
            id,
            Status::Passed,
            None,
            Some(format!(
                "the diameters of its holes run from {} to {} mm",
                round(low),
                round(high)
            )),
        )
    }
}

fn clearance(
    a: &Assertion,
    part: &str,
    state: &ProjectState,
    gate: &mut Gate,
    depth: Depth,
) -> Check {
    let id = a.id.as_str();
    let (Some(from), Some(to)) = (&a.reference, &a.to) else {
        return Check::failed(id, None, "a clearance assertion names two faces");
    };
    if depth == Depth::Quick {
        return Check::new(
            id,
            Status::Pending,
            None,
            Some("the distance is measured when the build is done".into()),
        );
    }
    let (from, to) = (from.as_str(), to.as_str());
    // An alias points at a face name; the worker knows only face names.
    let aliases = state
        .part(part)
        .and_then(|graph| graph["aliases"].as_object());
    let named = |face: &str| -> String {
        aliases
            .and_then(|a| a.get(face))
            .and_then(Value::as_str)
            .unwrap_or(face)
            .to_string()
    };
    let measure = json!({
        "what": "distance",
        "refs": [
            { "face": named(from), "expect": "all" },
            { "face": named(to), "expect": "all" },
        ],
    });
    match gate.query(state, part, measure) {
        Ok(found) => match found["distance_mm"].as_f64() {
            Some(distance) => bounded(
                id,
                distance,
                a,
                &format!("the distance from {from} to {to}"),
            ),
            None => Check::failed(id, None, "the kernel gave no distance"),
        },
        Err(err) => Check::failed(
            id,
            None,
            format!(
                "the distance from {from} to {to} could not be measured: {}",
                err.message
            ),
        ),
    }
}

/// The holes `feature` makes, as (point id, wall name): an add_hole
/// feature's `<id>[<point>].wall` for each of its points, or an extrude
/// cut's `<id>.side[<circle>]` for each circle of its profile (Appendix B,
/// 5.1). Whether each was built is for the caller to see in the part's
/// names. Points that come from elsewhere, such as an interface, are known
/// only by the names the rebuild carries. `None` for a feature that makes
/// no holes. Holes come from extrudes too, because this version's
/// `add_hole` waits for the fit table (F-503).
fn holes_of(
    state: &ProjectState,
    part: &str,
    feature: &Value,
    names: &[String],
) -> Option<Vec<(String, String)>> {
    let id = feature["id"].as_str()?;
    let sketch = |sid: &str| {
        state
            .part(part)?
            .get("features")?
            .as_array()?
            .iter()
            .find(|f| f["id"] == sid && f["type"] == "sketch")
            .cloned()
    };
    let entities = |sketch: &Value, kind: &str| -> Vec<String> {
        sketch["entities"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|e| e.get(kind).is_some())
            .filter_map(|e| e["id"].as_str().map(str::to_string))
            .collect()
    };
    match feature["type"].as_str()? {
        "hole" => {
            let points: Vec<String> = match &feature["at"] {
                Value::Array(points) => points
                    .iter()
                    .filter_map(|p| p["id"].as_str().map(str::to_string))
                    .collect(),
                Value::Object(at) if at.get("sketch").is_some_and(Value::is_string) => {
                    let sid = at["sketch"].as_str().unwrap_or_default();
                    entities(&sketch(sid)?, "point")
                }
                _ => {
                    let prefix = format!("{id}[");
                    names
                        .iter()
                        .filter_map(|name| {
                            let point = name.strip_prefix(&prefix)?.strip_suffix("].wall")?;
                            Some(point.to_string())
                        })
                        .collect()
                }
            };
            Some(
                points
                    .into_iter()
                    .map(|p| {
                        let wall = format!("{id}[{p}].wall");
                        (p, wall)
                    })
                    .collect(),
            )
        }
        "extrude" if feature["operation"] == "cut" => {
            let circles = entities(&sketch(feature["profile"].as_str()?)?, "circle");
            if circles.is_empty() {
                return None;
            }
            Some(
                circles
                    .into_iter()
                    .map(|c| {
                        let wall = format!("{id}.side[{c}]");
                        (c, wall)
                    })
                    .collect(),
            )
        }
        _ => None,
    }
}

/// Whether `measured` lies within the assertion's bounds, give or take
/// [`SLACK_MM`].
fn bounded(id: &str, measured: f64, a: &Assertion, what: &str) -> Check {
    let low = a.min_mm.is_some_and(|min| measured < min - SLACK_MM);
    let high = a.max_mm.is_some_and(|max| measured > max + SLACK_MM);
    if !low && !high {
        return Check::passed(id, Some(measured));
    }
    let wanted = match (a.min_mm, a.max_mm) {
        (Some(min), Some(max)) => format!("{min} to {max} mm"),
        (Some(min), None) => format!("at least {min} mm"),
        (None, Some(max)) => format!("at most {max} mm"),
        (None, None) => String::new(),
    };
    Check::failed(
        id,
        Some(measured),
        format!("{what} is {} mm; the plan wants {wanted}", round(measured)),
    )
}

/// A length as people read it: to the thousandth of a millimetre.
fn round(mm: f64) -> String {
    let text = format!("{mm:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".into()
    } else {
        text.into()
    }
}

/// The face names the part has at the end of its rebuild: what its bodies
/// carry. A result without the bodies' names falls back to the names each
/// feature made.
fn final_names(result: &Value) -> Vec<String> {
    let bodies = result["bodies"].as_object();
    let carried: Option<Vec<String>> = bodies.and_then(|bodies| {
        let mut names = std::collections::BTreeSet::new();
        let mut any = false;
        for body in bodies.values() {
            let Some(counts) = body["names"].as_object() else {
                continue;
            };
            any = true;
            for (name, count) in counts {
                if count.as_u64().is_none_or(|n| n > 0) {
                    names.insert(name.clone());
                }
            }
        }
        any.then(|| names.into_iter().collect())
    });
    carried.unwrap_or_else(|| {
        let mut names = all_names(result);
        names.sort();
        names
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_read_to_the_thousandth() {
        assert_eq!(round(240.0), "240");
        assert_eq!(round(3.25), "3.25");
        assert_eq!(round(0.0001), "0");
        assert_eq!(round(-0.0001), "0");
        assert_eq!(round(39.99999), "40");
    }

    #[test]
    fn a_verdict_is_done_only_when_every_check_passed() {
        let verdict = |statuses: &[Status]| Verdict {
            checks: statuses
                .iter()
                .map(|s| Check::new("a", *s, None, None))
                .collect(),
        };
        assert!(verdict(&[Status::Passed, Status::Passed]).passed());
        assert!(!verdict(&[]).passed());
        assert!(!verdict(&[Status::Passed, Status::Unchecked]).passed());
        assert!(!verdict(&[Status::Passed, Status::Unchecked]).failed());
        assert!(!verdict(&[Status::Pending]).passed());
        assert!(verdict(&[Status::Passed, Status::Failed]).failed());
    }
}

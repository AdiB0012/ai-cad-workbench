//! Verify's check of a bought component in a part (F-204, F-404, AD-18):
//! the part's holes stand where the component's mounting holes are and let
//! the screws through, and nothing of the part is where its shaft, its boss
//! or its body stands.
//!
//! The kernel measures and this module judges, against the spec the project
//! pins. The model writes no assertion for it, so it cannot leave it out.
//!
//! - **A hole counts as made for a mounting hole** when it stands near it.
//!   One that stops the screw, or stands to the side by more than the two
//!   holes leave the screw to move, fails the check.
//! - **Not every mounting hole needs one.** A motor with two hole patterns
//!   is held by one of them, and a strap may hold a servo. But a single
//!   screw where the component has several holes lets it turn, so that
//!   fails.
//! - **A component without mounting holes**, such as a battery, only has to
//!   have its room.

use std::collections::BTreeSet;

use acw_core::ProjectState;
use acw_core::component::Spec;
use acw_rules::component::MountingHole;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::component;
use crate::error::{ErrorCode, ToolError};
use crate::geometry::Gate;
use crate::verify::{Check, Status, round};

/// An axis may be this far off beside what the holes allow: a print shows
/// nothing below it (NF-21), and no hole is narrower for it.
const AXIS_MM: f64 = 0.05;

/// A part takes this much of a shaft's or a body's room before it counts as
/// in the way (mm³): the kernel's numbers carry noise, and a corner that
/// touches is no obstacle.
const ROOM_MM3: f64 = 0.5;

/// A hole that ends in the part holds its screw from one width of the screw
/// on: less, and what the hole ends at is in the way.
const GRIP: f64 = 1.0;

/// The checks of every component that the parts in `parts` hold, as
/// `components.<part>.<feature>`.
pub(crate) fn checks(parts: &BTreeSet<&str>, state: &ProjectState, gate: &mut Gate) -> Vec<Check> {
    let mut checks = Vec::new();
    for part in parts {
        let features = state.part(part).and_then(|graph| graph.get("features"));
        for feature in features.and_then(Value::as_array).into_iter().flatten() {
            if feature["type"] != "component" || feature["suppressed"] == true {
                continue;
            }
            let (Some(id), Some(of)) = (feature["id"].as_str(), feature["component"].as_str())
            else {
                continue;
            };
            checks.push(check(part, id, of, state, gate));
        }
    }
    checks
}

fn check(part: &str, feature: &str, of: &str, state: &ProjectState, gate: &mut Gate) -> Check {
    let (status, detail) = match measured(part, feature, of, state, gate) {
        Ok(Ok(note)) => (Status::Passed, note),
        Ok(Err(why)) => (Status::Failed, Some(why)),
        Err(err) => (
            match err.code {
                ErrorCode::WorkerCrashed | ErrorCode::LimitExceeded => Status::Unchecked,
                _ => Status::Failed,
            },
            Some(format!("it could not be measured: {}", err.message)),
        ),
    };
    Check {
        id: format!("components.{part}.{feature}"),
        status,
        measured_mm: None,
        detail,
    }
}

/// What the kernel found at the component, judged. The outer error is a
/// measurement that did not come.
fn measured(
    part: &str,
    feature: &str,
    of: &str,
    state: &ProjectState,
    gate: &mut Gate,
) -> Result<Result<Option<String>, String>, ToolError> {
    let spec = component::pinned(state, of)?.ok_or_else(|| {
        ToolError::invalid("component", format!("the project holds no sizes of {of:?}"))
    })?;
    let screws = screws(spec.mounting_holes())?;
    let pins: Map<String, Value> = screws
        .iter()
        .map(|screw| (screw.hole.id.clone(), json!(screw.pin_mm)))
        .collect();
    let asked = json!({ "what": "mounting", "component": feature, "pins_mm": pins });
    let found = gate.query(state, part, asked)?;
    Ok(judge(&spec, feature, &screws, &found["mounting"]))
}

/// The screw of one mounting hole.
struct Screw {
    hole: MountingHole,
    /// What its thread is named by: 3 mm for M3.
    d_mm: f64,
    /// What has to go into the part: the whole screw where it ends in the
    /// component, or the core of its thread where it runs through the
    /// component and may be threaded into the part.
    pin_mm: f64,
}

fn screws(holes: Vec<MountingHole>) -> Result<Vec<Screw>, ToolError> {
    let threads = acw_rules::standard::builtin()
        .map_err(|err| ToolError::denied(format!("the thread sizes cannot be read: {err}")))?;
    holes
        .into_iter()
        .map(|hole| {
            let (_, thread) = threads
                .thread(&hole.thread)
                .map_err(|err| ToolError::invalid("component", err.to_string()))?;
            let core = if hole.diameter_mm.is_some() {
                thread.pitch_mm
            } else {
                0.0
            };
            Ok(Screw {
                hole,
                d_mm: thread.d_mm,
                pin_mm: thread.d_mm - core,
            })
        })
        .collect()
}

/// What the part has at one mounting hole, as the kernel measured it
/// (`workers/acw_geometry/mounting.py`).
#[derive(Debug, Clone, Default, Deserialize)]
struct Found {
    id: String,
    /// How thick the part is there. None beside the part.
    wall_mm: Option<f64>,
    /// How deep the screw goes in. None where it goes through.
    open_mm: Option<f64>,
    near: Option<Near>,
}

/// The round hole of the part that stands nearest.
#[derive(Debug, Clone, Deserialize)]
struct Near {
    at_mm: [f64; 2],
    off_mm: f64,
    d_mm: f64,
}

/// What the kernel's answer means for `spec`, placed by `feature`: what to
/// know about a component that is held right, or why it is not.
fn judge(
    spec: &Spec,
    feature: &str,
    screws: &[Screw],
    found: &Value,
) -> Result<Option<String>, String> {
    let here: Vec<Found> = Vec::deserialize(&found["holes"])
        .map_err(|err| format!("the measurement of its holes cannot be read: {err}"))?;
    let nothing = Found::default();
    let met: Vec<(&Screw, &Found, Hole)> = screws
        .iter()
        .map(|screw| {
            let found = here
                .iter()
                .find(|f| f.id == screw.hole.id)
                .unwrap_or(&nothing);
            (screw, found, hole(screw, found))
        })
        .collect();
    // A hole of the part that takes the screw of one mounting hole is not a
    // bad hole for its neighbour in another pattern.
    let taken: Vec<[f64; 2]> = met
        .iter()
        .filter(|(_, _, hole)| *hole == Hole::Open)
        .filter_map(|(_, found, _)| found.near.as_ref().map(|near| near.at_mm))
        .collect();
    let same = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) <= AXIS_MM;
    let mut wrong = Vec::new();
    let mut open = Vec::new();
    let mut without = Vec::new();
    for (screw, found, hole) in met {
        let id = screw.hole.id.as_str();
        let near = found.near.as_ref().map(|near| near.at_mm);
        match hole {
            Hole::Open => open.push(id),
            Hole::Wrong(why) if !near.is_some_and(|at| taken.iter().any(|t| same(*t, at))) => {
                wrong.push(why);
            }
            _ => without.push(id),
        }
    }
    if wrong.is_empty() && open.len() == 1 && screws.len() > 1 {
        wrong.push(format!(
            "only {} of its {} mounting holes has a hole in the part, and one screw lets it turn",
            open[0],
            screws.len()
        ));
    }
    for name in ["boss", "shaft", "body"] {
        if let Some(volume) = found["in_the_way_mm3"][name].as_f64()
            && volume > ROOM_MM3
        {
            wrong.push(format!(
                "{volume:.1} mm³ of the part are where the {name} goes"
            ));
        }
    }
    if !wrong.is_empty() {
        return Err(wrong.join("; "));
    }
    let holes = if screws.is_empty() || without.is_empty() {
        None
    } else if open.is_empty() {
        Some("no hole of the part goes with its mounting holes".to_string())
    } else {
        Some(format!(
            "held at {}, not at {}",
            open.join(", "),
            without.join(", ")
        ))
    };
    let notes: Vec<String> = [holes, component::unmeasured(spec, feature)]
        .into_iter()
        .flatten()
        .collect();
    Ok((!notes.is_empty()).then(|| notes.join("; ")))
}

/// What the part has at one mounting hole.
#[derive(Debug, Clone, PartialEq)]
enum Hole {
    /// A hole that takes the screw.
    Open,
    /// A hole made for it that does not.
    Wrong(String),
    /// None.
    Unused,
}

fn hole(screw: &Screw, found: &Found) -> Hole {
    let Some(wall) = found.wall_mm else {
        return Hole::Unused;
    };
    let Some(near) = &found.near else {
        // An opening that is not round, such as a slot, has no axis to be
        // off: the screw goes through, or there is no hole.
        return if found.open_mm.is_none() {
            Hole::Open
        } else {
            Hole::Unused
        };
    };
    let Screw { hole, d_mm, .. } = screw;
    let (id, thread) = (&hole.id, &hole.thread);
    let play = |wide: f64| ((wide - d_mm) / 2.0).max(0.0);
    // The screw moves within the component's own hole, and within the
    // part's where it runs through it; a thread, an insert or a nut in the
    // part leaves it none.
    let through = found.open_mm.is_none();
    let lets =
        AXIS_MM + hole.diameter_mm.map_or(0.0, play) + if through { play(near.d_mm) } else { 0.0 };
    if near.off_mm > lets {
        return Hole::Wrong(format!(
            "the hole at {id} is {} off its {thread} hole",
            mm(near.off_mm)
        ));
    }
    let Some(deep) = found.open_mm else {
        return Hole::Open;
    };
    if hole.diameter_mm.is_some() && deep >= GRIP * d_mm {
        return Hole::Open;
    }
    Hole::Wrong(if deep > AXIS_MM {
        format!(
            "an {thread} screw goes only {} into the hole at {id}, and the part is {} thick there",
            mm(deep),
            mm(wall)
        )
    } else {
        format!(
            "the hole at {id} is {} wide, too narrow for its {thread} screw",
            mm(near.d_mm)
        )
    })
}

/// A length for a sentence, to the hundredth.
fn mm(length: f64) -> String {
    format!("{} mm", round((length * 100.0).round() / 100.0))
}

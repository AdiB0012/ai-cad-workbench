//! Where a piece gets its number (F-803): on a flat face that nobody sees
//! once the pieces are together, with room for the figure all round.
//!
//! The face at a cut comes first, since the next piece covers it. Then the
//! underside of the part, then its other flat faces, the largest first, and
//! its top last. The figure is as high as there is room for, between what
//! prints so it can be read and [`HIGHEST_MM`].

use acw_core::ProjectState;
use acw_core::pieces::{CUT, NUMBER};
use acw_rules::lettering;
use serde_json::{Value, json};

use crate::add;
use crate::error::ToolError;
use crate::geometry::{Gate, feature_of, lasting};
use crate::joints::{Outline, P, along};
use crate::policy::Context;

/// How deep the figure is cut: three layers of 0.2 mm, which is as deep as
/// the sources of the text check ask for (`printability.toml`).
const DEEP_MM: f64 = 0.6;
/// The highest figure. A larger one is no easier to read.
const HIGHEST_MM: f64 = 8.0;
/// What stays free round the figure.
const ROUND_MM: f64 = 1.0;
/// How many faces are looked at.
const FACES: usize = 6;
/// Into how many steps the longer side of a face is divided to find a place.
const STEPS: f64 = 60.0;

/// A place for a figure on a face, in the face's frame.
struct Spot {
    face: String,
    at: P,
    height_mm: f64,
}

/// Engraves `number` on `part` of `after`. The face it is on, or None when no
/// face has room for it.
pub fn engrave(
    gate: &mut Gate,
    after: &mut ProjectState,
    ctx: &Context,
    (part, number): (&str, u32),
    intent: &str,
) -> Result<Option<String>, ToolError> {
    let limits = Gate::limits_now(after, part)?;
    let wall_mm = limits
        .min_wall_mm
        .clone()
        .unwrap_or(2.0 * limits.smallest_feature_mm);
    let said = number.to_string();
    let letters = lettering::builtin().map_err(|e| ToolError::denied(e.to_string()))?;
    let drawn = letters
        .lay_out(&said, 1.0, acw_rules::lettering::TextAlign::Center)
        .map_err(|e| ToolError::denied(e.to_string()))?;
    // The height at which its thinnest line can be read, to the tenth.
    let least = (limits.text_detail_mm / drawn.detail_mm * 10.0 - 1e-9).ceil() / 10.0;
    for face in faces(gate, after, part)? {
        let Some(outline) = outline(gate, after, part, &face)? else {
            continue;
        };
        let Some(spot) = spot(&outline, face, least, drawn.width_mm) else {
            continue;
        };
        let across = spot.height_mm * drawn.width_mm / 2.0;
        if !thick(gate, after, part, &spot, across, DEEP_MM + wall_mm)? {
            continue;
        }
        let fields = json!({
            "part": part,
            "id": NUMBER,
            "intent": intent,
            "body": outline.body,
            "on": { "face": spot.face, "expect": "all" },
            "text": said,
            "style": "engraved",
            "height_mm": spot.height_mm,
            "depth_mm": DEEP_MM,
            "at_mm": spot.at.map(|v| (v * 100.0).round() / 100.0),
        });
        let added = add::added("text", &fields, ctx, after)?;
        let mut trial = after.clone();
        trial
            .apply(&added.change)
            .map_err(crate::core_executor::from_core)?;
        // The worker has the last word: a curved wall behind the face may be
        // thinner between the places asked about.
        match gate.rebuilt(&trial, part) {
            Ok(Some(_)) => {
                *after = trial;
                return Ok(Some(spot.face));
            }
            Err(err) if !lasting(&err) => return Err(err),
            _ => {}
        }
    }
    Ok(None)
}

/// The flat faces of `part` that may hold its number, the most hidden first.
fn faces(gate: &mut Gate, model: &ProjectState, part: &str) -> Result<Vec<String>, ToolError> {
    let listed = gate.query(model, part, json!({ "what": "faces" }))?;
    let mut found: Vec<(u8, f64, String)> = Vec::new();
    for entry in listed["faces"].as_array().into_iter().flatten() {
        let (Some(name), Some(area)) = (entry["name"].as_str(), entry["area_mm2"].as_f64()) else {
            continue;
        };
        if entry["kind"] != "plane" || entry["imported"] == true || entry["standard_part"] == true {
            continue;
        }
        let rises = entry["facing"][2].as_f64();
        let seen = match rises {
            _ if feature_of(name).starts_with(CUT) => 0,
            Some(up) if up < -0.99 => 1,
            Some(up) if up > 0.99 => 3,
            _ => 2,
        };
        found.push((seen, area, name.to_string()));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)).then(a.2.cmp(&b.2)));
    Ok(found
        .into_iter()
        .take(FACES)
        .map(|(_, _, name)| name)
        .collect())
}

fn outline(
    gate: &mut Gate,
    model: &ProjectState,
    part: &str,
    face: &str,
) -> Result<Option<Outline>, ToolError> {
    let refs = json!([{ "face": face, "expect": "all" }]);
    match gate.query(model, part, json!({ "what": "outline", "refs": refs })) {
        Ok(answer) => Ok(Outline::read(&answer)),
        // A name that stands for faces in two planes has no outline.
        Err(err) if err.code == crate::error::ErrorCode::InvalidInput => Ok(None),
        Err(err) => Err(err),
    }
}

/// The place on the face with the most room, and how high a figure goes there
/// that is `width` times as wide as it is high.
fn spot(outline: &Outline, face: String, least: f64, width: f64) -> Option<Spot> {
    let points = outline.section.loops.iter().flatten();
    let [mut low, mut high] = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
    for point in points {
        for i in 0..2 {
            low[i] = low[i].min(point[i]);
            high[i] = high[i].max(point[i]);
        }
    }
    let step = ((high[0] - low[0]).max(high[1] - low[1]) / STEPS).max(0.5);
    if !step.is_finite() {
        return None;
    }
    // A circle round the figure, so it has room whichever way it reads.
    let round = 1.0_f64.hypot(width) / 2.0;
    let most = round * HIGHEST_MM + ROUND_MM;
    let mut best: Option<(f64, P)> = None;
    let count = |i: usize| ((high[i] - low[i]) / step).floor() as usize;
    for a in 0..=count(0) {
        for b in 0..=count(1) {
            // From the middle of the face outwards both ways, so a face with
            // room all over gets it near its middle.
            let at = [
                walk(a, low[0], high[0], step),
                walk(b, low[1], high[1], step),
            ];
            if !outline.section.inside(at) {
                continue;
            }
            let room = outline.section.border_distance(at).min(most);
            if best.is_none_or(|(known, _)| room > known + 1e-6) {
                best = Some((room, at));
            }
        }
    }
    let (room, at) = best?;
    let height = ((room - ROUND_MM) / round * 10.0 + 1e-6).floor() / 10.0;
    (height >= least).then(|| Spot {
        face,
        at,
        height_mm: height.min(HIGHEST_MM.max(least)),
    })
}

/// The `n`th place between `low` and `high`, going out from the middle.
fn walk(n: usize, low: f64, high: f64, step: f64) -> f64 {
    let by = n.div_ceil(2) as f64 * step;
    let middle = f64::midpoint(low, high);
    if n.is_multiple_of(2) {
        middle + by
    } else {
        middle - by
    }
}

/// Whether the part is `deep` mm thick behind the figure.
fn thick(
    gate: &mut Gate,
    model: &ProjectState,
    part: &str,
    spot: &Spot,
    across: f64,
    deep: f64,
) -> Result<bool, ToolError> {
    let ways: [P; 5] = [[0.0, 0.0], [1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]];
    let reach = across.max(spot.height_mm / 2.0);
    let points: Vec<[f64; 3]> = ways
        .into_iter()
        .map(|way| along(spot.at, way, reach))
        .flat_map(|[u, v]| [[u, v, -deep / 2.0], [u, v, -deep]])
        .collect();
    let what = json!({
        "what": "inside",
        "refs": [{ "face": spot.face, "expect": "all" }],
        "points_mm": points,
    });
    let answer = gate.query(model, part, what)?;
    let inside = answer["inside"].as_array();
    Ok(inside.is_some_and(|all| all.iter().all(|one| *one == Value::Bool(true))))
}

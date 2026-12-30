//! How far a flat face moves when one of the sizes beside it grows, so that
//! the window can let the user drag it without knowing what the feature is
//! (ACW-151; F-107, AD-04).
//!
//! A size that is a plain number moves its face alone, and a table says how
//! far. A parameter changes everything that uses it: the middle of a plate
//! that is drawn from one side, or the plate a boss stands on. There the
//! face's way is worked out from the part as it is built with a slightly
//! larger parameter.

use acw_core::names::{FaceName, Role, Tail};
use acw_core::params::Evaluation;
use acw_core::resized::{Resized, SizedPart};
use acw_core::{Dimension, ProjectState};
use serde_json::Value;

use crate::sketch::{is_hole, shape_of};

/// How much the parameter grows to see where the faces go, in mm.
const STEP: f64 = 0.01;

/// Two directions, or a way and none, that differ by less are the same.
const SAME: f64 = 1e-9;

/// How far `face` moves along its outward normal for each millimetre `size`
/// grows alone. A face of a cut or a hole looks into it, so it moves the
/// other way than the same face of a body does.
pub(crate) fn alone(part: &SizedPart, size: &Resized, face: &FaceName) -> Option<f64> {
    let request = part.request(&face.feature)?;
    let Tail::Role(role) = &face.tail else {
        return None;
    };
    let kind = request["type"].as_str()?;
    if size.feature == face.feature {
        return match (kind, size.size.as_str(), role) {
            ("extrude", "distance_mm", Role::Start | Role::End) => {
                let way = if is_cut(request) { -1.0 } else { 1.0 };
                match (request["direction"].as_str(), role) {
                    (Some("symmetric"), _) => Some(way / 2.0),
                    (_, Role::End) => Some(way),
                    _ => None,
                }
            }
            ("hole", "depth_mm", Role::Floor | Role::Seat) => Some(-1.0),
            ("pin" | "alignment_pin", "length_mm", Role::Top) => Some(1.0),
            ("pin" | "alignment_pin", "length_mm", Role::Floor) => Some(-1.0),
            ("dovetail" | "text", "depth_mm", Role::Top) => Some(1.0),
            ("dovetail" | "text", "depth_mm", Role::Floor) => Some(-1.0),
            // A gear's first face stays on its plane.
            ("gear", "width_mm", Role::End) => Some(1.0),
            // An outward wall grows round the shape: its inside stays.
            ("shell", "thickness_mm", Role::Inner(_)) if !is_outward(request) => Some(1.0),
            _ => None,
        };
    }
    // A shape grows round its middle, so each of two sides takes half.
    let Role::Side(curve) = role else {
        return None;
    };
    let (shape, side) = curve.split_once('.')?;
    let (of, name) = size.size.split_once('.')?;
    let flat = matches!(
        (name, side),
        ("length_mm", "east") | ("width_mm", "north") | ("across_flats_mm", "s1")
    );
    if kind != "extrude" || of != shape || !flat {
        return None;
    }
    Some(outwards(request, part.request(&size.feature)?, curve)? / 2.0)
}

/// As [`alone`], for the size that is the parameter `name`: how far `face`,
/// which may be a copy's, moves when everything that uses it grows with it.
/// `None` where it stays, or where the core cannot tell without the kernel.
pub(crate) fn with_parameter(
    state: &ProjectState,
    id: &str,
    (part, values): (&SizedPart, &Evaluation),
    name: &str,
    face: &FaceName,
) -> Option<f64> {
    let now = values.value(name)?;
    if now.dimension != Dimension::LENGTH {
        return None;
    }
    let mut params = state.params().clone();
    params.set(name, &format!("{} mm", now.value + STEP)).ok()?;
    let values = params.evaluate();
    let grown = SizedPart::of(state, id, &values)?;
    let change = Change {
        was: part,
        now: &grown,
    };
    let own = change.original(face)?;
    if change.wraps() {
        return None;
    }
    let moves = (change.run(own)? / STEP * 1e6).round() / 1e6;
    (moves != 0.0).then_some(moves)
}

/// A part, and as it is once a parameter has grown.
struct Change<'a> {
    was: &'a SizedPart<'a>,
    now: &'a SizedPart<'a>,
}

impl Change<'_> {
    fn requests(&self, feature: &str) -> Option<(&Value, &Value)> {
        Some((self.was.request(feature)?, self.now.request(feature)?))
    }

    /// The face that `face` is a copy of, or itself. `None` when the copies
    /// move beside what they copy.
    fn original<'f>(&self, face: &'f FaceName) -> Option<&'f FaceName> {
        let Tail::Copy(original) = &face.tail else {
            return Some(face);
        };
        let (was, now) = self.requests(&face.feature)?;
        // An axis or a plane that is a face's or an edge's goes with it.
        let still = was["linear"].is_object() || was["plane"]["plane"].is_string();
        (still && was == now).then(|| self.original(original))?
    }

    /// Whether a wall round the outside changes: it moves the faces of the
    /// features before it, which keep their names.
    fn wraps(&self) -> bool {
        let mut features = self.was.requests();
        features.any(|was| {
            is_outward(was) && was["id"].as_str().and_then(|id| self.now.request(id)) != Some(was)
        })
    }

    /// How far `face` moves along its outward normal, in mm.
    fn run(&self, face: &FaceName) -> Option<f64> {
        if self.was.same_up_to(self.now, &face.feature) {
            return Some(0.0);
        }
        let Tail::Role(role) = &face.tail else {
            return None;
        };
        let (was, now) = self.requests(&face.feature)?;
        // What its feature stands on carries it along.
        let carried = match (was["type"].as_str()?, role) {
            ("extrude", Role::Side(curve)) => {
                let profile = was["profile"].as_str()?;
                self.plane(profile)?;
                let (drawn, redrawn) = self.requests(profile)?;
                // An interface's outline can also move as a whole (F-118).
                if drawn["seat"] != redrawn["seat"] {
                    return None;
                }
                return Some(outwards(was, drawn, curve)? * slide(drawn, redrawn, curve)?);
            }
            ("extrude", Role::Start | Role::End) => {
                let along = (was["direction"] == "reverse") == (*role == Role::Start);
                let way = if along == is_cut(was) { -1.0 } else { 1.0 };
                way * self.plane(was["profile"].as_str()?)?
            }
            ("hole", Role::Floor | Role::Seat)
            | ("pin" | "alignment_pin" | "dovetail" | "text", Role::Top | Role::Floor) => {
                self.plane(&face.feature)?
            }
            // Built into its plane, a gear's last face looks away from it.
            ("gear", Role::Start | Role::End) => {
                let along = (was["reverse"] == true) == (*role == Role::Start);
                let way = if along { 1.0 } else { -1.0 };
                let offset = |of: &Value| of["offset_mm"].as_f64().unwrap_or(0.0);
                way * (self.plane(&face.feature)? + offset(now) - offset(was))
            }
            // The inside of a wall looks the other way than its outside.
            ("shell", Role::Inner(outside)) if !is_outward(was) => -self.run(outside)?,
            _ => return None,
        };
        let sizes = self.was.sizes(&face.feature);
        let own = sizes.iter().filter_map(|size| {
            let grown = now.get(&size.size)?.as_f64()? - size.now;
            Some(alone(self.was, size, face)? * grown)
        });
        Some(carried + own.sum::<f64>())
    }

    /// How far the plane that `feature` stands on moves along its normal.
    fn plane(&self, feature: &str) -> Option<f64> {
        let (was, now) = self.requests(feature)?;
        if let Some(face) = was["on"]["face"].as_str() {
            return self.run(self.original(&FaceName::parse(face).ok()?)?);
        }
        // A tilted plane that moves also slides along itself.
        if was["on"]["frame"].is_object() || now["on"]["frame"].is_object() {
            return (was["on"] == now["on"]).then_some(0.0);
        }
        let offset = |of: &Value| of["on"]["offset_mm"].as_f64();
        Some(offset(now)? - offset(was)?)
    }
}

fn is_cut(extrude: &Value) -> bool {
    extrude["operation"] == "cut"
}

/// Whether a feature is a shell whose wall stands round the shape.
fn is_outward(feature: &Value) -> bool {
    feature["type"] == "shell" && feature["direction"] == "outward"
}

/// 1 when the face that `extrude` sweeps from `curve` of `sketch` looks away
/// from the middle of the curve's shape, and -1 when it looks to it.
fn outwards(extrude: &Value, sketch: &Value, curve: &str) -> Option<f64> {
    let into = is_hole(sketch, curve)? != is_cut(extrude);
    Some(if into { -1.0 } else { 1.0 })
}

/// How far the straight side `curve` of a shape moves away from where the
/// middle of the shape was. `None` when it turns, or is no side of a shape.
fn slide(was: &Value, now: &Value, curve: &str) -> Option<f64> {
    // Which side of a line in a drawing is inside, its middle does not say.
    if acw_core::drawing::place(curve).is_some() {
        return None;
    }
    let (from, to) = line(was, curve)?;
    let (new_from, new_to) = line(now, curve)?;
    let [x, y] = [to[0] - from[0], to[1] - from[1]];
    let long = x.hypot(y);
    let normal = [y / long, -x / long];
    let off = |p: [f64; 2]| normal[0] * (p[0] - from[0]) + normal[1] * (p[1] - from[1]);
    if (off(new_to) - off(new_from)).abs() > SAME {
        return None;
    }
    let sides = was["entities"].as_array()?.iter().filter_map(|e| {
        let id = e["id"].as_str()?;
        (shape_of(id) == shape_of(curve)).then(|| line(was, id))?
    });
    // Every side counts alike, so their middle lies inside the shape.
    let middle: f64 = sides.map(|(a, b)| off(a) + off(b)).sum();
    (middle.abs() > SAME).then(|| -middle.signum() * off(new_from))
}

/// The ends of the line `id` of a resolved sketch.
fn line(sketch: &Value, id: &str) -> Option<([f64; 2], [f64; 2])> {
    let entities = sketch["entities"].as_array()?;
    let line = &entities.iter().find(|e| e["id"] == id)?["line"];
    let end = |key: &str| Some([line[key][0].as_f64()?, line[key][1].as_f64()?]);
    Some((end("from_mm")?, end("to_mm")?))
}

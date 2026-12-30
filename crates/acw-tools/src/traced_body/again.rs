//! A body along lines, read back from its features: what goes with it when
//! one of its lines is drawn anew (F-700, F-101; Appendix A, 2.53).
//!
//! The loft follows its lines by itself, as far as they reach. The rest is in
//! its sections, and changes with the line here: where the first and the last
//! one stand, how large each is, and the outline of those that have the shape
//! of the front view. What the user changed in a section stays: curves of
//! their own, and numbers with a parameter in them.

use acw_core::rebuild;

use super::{LEAST_LENGTH_MM, LEAST_MM, LEAST_STEP_MM, LOOKS, Lines, Room, WALLS, outline, sizes};
use crate::add::feature_in;
use crate::body::{Sizes, across, because};
use crate::core_executor::from_core;
use crate::edit::{position, to_graph};
use crate::error::ToolError;
use crate::recovery::features_of;
use crate::traced::{self, Line};
use crate::types::BaseAxis;
use acw_core::graph::Traced;
use acw_core::shape::P;
use acw_core::{ChangeSet, ProjectState, Why};
use serde_json::Value;

/// How near two outlines are that count as one, as a share of half their
/// size: a section keeps its points to the micrometre.
const SAME_OUTLINE: f64 = 3e-3;

/// A body along lines, as its features have it.
struct Body {
    lines: Lines,
    flat_at_mm: Option<f64>,
    /// The least room its walls need between the lines.
    least: f64,
    sections: Vec<Section>,
}

#[derive(Clone)]
struct Section {
    id: String,
    at_mm: f64,
    /// Whether its place is a number, and not one the user made follow a
    /// parameter.
    moves: bool,
    /// Its outline, 1 to each side of its middle. None once the user drew it
    /// in another way.
    points: Option<Vec<P>>,
}

/// The features of a part, as the model holds them and as a rebuild request
/// has them.
#[derive(Clone, Copy)]
pub(crate) struct Made<'a> {
    pub(crate) features: &'a [Value],
    pub(crate) request: &'a Value,
}

/// Whether a section of a body in `made` has the outline of the front view
/// `front`. A section does not say where its shape is from, and one that the
/// user changed since has it no more.
pub(crate) fn shapes(front: &Line, lines: &[Line], made: Made) -> bool {
    lofts(made.request)
        .filter_map(|loft| Body::read(loft, lines, made))
        .any(|body| body.has(front))
}

fn lofts(request: &Value) -> impl Iterator<Item = &Value> {
    let features = request["features"].as_array().into_iter().flatten();
    features.filter(|f| f["guides"].as_array().is_some_and(|all| !all.is_empty()))
}

/// The lines of `lines` that the loft follows.
fn followed(loft: &Value, lines: &[Line]) -> Vec<Line> {
    let guides = loft["guides"].as_array().into_iter().flatten();
    guides
        .filter_map(|guide| {
            lines
                .iter()
                .find(|line| guide["line"] == line.feature.as_str())
        })
        .cloned()
        .collect()
}

/// Whether an expression in `value` names something besides the project's
/// scale.
fn has_parameter(value: &Value) -> bool {
    match value {
        Value::String(text) => text
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|word| {
                word.starts_with(|c: char| c.is_alphabetic() || c == '_')
                    && !["mm", "deg", acw_core::params::SCALE].contains(&word)
            }),
        Value::Array(items) => items.iter().any(has_parameter),
        Value::Object(fields) => {
            let numbers = fields.iter().filter(|(key, _)| *key != "id");
            numbers.map(|(_, value)| value).any(has_parameter)
        }
        _ => false,
    }
}

impl Body {
    /// The body of `loft`. None for a loft that no `add_traced_body` made.
    fn read(loft: &Value, lines: &[Line], made: Made) -> Option<Self> {
        let profiles = loft["profiles"].as_array()?.iter();
        let sketches: Vec<Value> = profiles
            .map(|id| feature_in(made.request, id.as_str()?))
            .collect::<Option<_>>()?;
        let flat_at_mm = sketches.iter().find_map(|sketch| {
            let mut entities = sketch["entities"].as_array()?.iter();
            let under = entities.find(|entity| entity["id"] == "under")?;
            under["line"]["from_mm"][1].as_f64()
        });
        let lines = Lines::of(followed(loft, lines), flat_at_mm.is_some()).ok()?;
        let room = Room {
            lines: &lines,
            flat_at_mm,
        };
        let sections = sketches
            .iter()
            .map(|sketch| Section::read(sketch, &room, made.features))
            .collect::<Option<_>>()?;
        let face = format!("{}.", loft["id"].as_str()?);
        let mut features = made.request["features"].as_array()?.iter();
        let wall = features.find_map(|f| {
            let mut open = f["open"].as_array()?.iter();
            let of_loft =
                |open: &Value| open["face"].as_str().is_some_and(|f| f.starts_with(&face));
            open.any(of_loft).then(|| f["thickness_mm"].as_f64())?
        });
        Some(Self {
            flat_at_mm,
            least: (WALLS * wall.unwrap_or_default()).max(LEAST_MM),
            sections,
            lines,
        })
    }

    fn room(&self) -> Room<'_> {
        Room {
            lines: &self.lines,
            flat_at_mm: self.flat_at_mm,
        }
    }

    /// Whether a section has the outline of the front view `front`.
    fn has(&self, front: &Line) -> bool {
        outline(front, self.flat_at_mm.is_some())
            .is_ok_and(|shape| self.sections.iter().any(|section| section.has(&shape)))
    }

    /// Its sections where they stand between the lines of `room`. An end that
    /// stood as far out as the lines let it goes with them; one that the user
    /// set before that stays, as long as the lines reach it.
    fn stand(&self, room: &Room) -> Result<Vec<Section>, ToolError> {
        let places = || self.sections.iter().map(|section| section.at_mm);
        let first = places().fold(f64::INFINITY, f64::min);
        let last = places().fold(f64::NEG_INFINITY, f64::max);
        let was = self.room();
        let reach = self.lines.shared([None; 2])?;
        // A wall that got thicker since makes the body no shorter.
        let ends = |at: f64| {
            let least = was.least(at).min(self.least);
            let old = was.ends(reach, least).unwrap_or(reach);
            let new = room.ends(room.lines.shared([None; 2])?, least)?;
            Ok::<_, ToolError>((old, new))
        };
        let near = 2.0 * (reach[1] - reach[0]) / LOOKS as f64 + 0.02;
        let (old, new) = ends(first)?;
        let from = match (first - old[0]).abs() < near {
            true => new[0],
            false => first.max(new[0]),
        };
        let (old, new) = ends(last)?;
        let to = match (last - old[1]).abs() < near {
            true => new[1],
            false => last.min(new[1]),
        };
        let place = |section: &Section| {
            let at = section.at_mm;
            let at_mm = match () {
                () if at == first && section.moves => from,
                () if at == last && section.moves => to,
                () => at,
            };
            // Its neighbours are the ends.
            let inside = match () {
                () if at == first => at_mm >= from - 0.01,
                () if at == last => at_mm <= to + 0.01,
                () => (from + LEAST_STEP_MM..=to - LEAST_STEP_MM).contains(&at),
            };
            if !inside || to - from < LEAST_LENGTH_MM {
                let section = section.id.clone();
                let message = format!(
                    "the section {section:?} of a body along this line stands at {at} mm, and the \
                     body would run from {from} to {to} mm; draw the line further, past it"
                );
                return Err(because("lines", Why::SectionBeyond { section }, message));
            }
            Ok(Section {
                at_mm,
                ..section.clone()
            })
        };
        self.sections.iter().map(place).collect()
    }
}

impl Section {
    fn read(sketch: &Value, room: &Room, features: &[Value]) -> Option<Self> {
        let axis = room.lines.axis;
        let on = &sketch["on"];
        if on["plane"] != across(axis).0 {
            return None;
        }
        // The plane XZ faces against Y.
        let turn = if axis == BaseAxis::Y { -1.0 } else { 1.0 };
        let at_mm = turn * on["offset_mm"].as_f64().unwrap_or_default() + 0.0;
        let id = sketch["id"].as_str()?;
        let written = &features[position(features, id)?];
        let curves = &written["entities"];
        let points = laid(sketch, curves, room, at_mm).filter(|_| !has_parameter(curves));
        Some(Self {
            id: id.to_owned(),
            at_mm,
            moves: !has_parameter(&written["on"]["offset"]),
            points,
        })
    }

    fn has(&self, shape: &[P]) -> bool {
        self.points.as_ref().is_some_and(|points| {
            let near = |(a, b): (&P, &P)| (0..2).all(|i| (a[i] - b[i]).abs() < SAME_OUTLINE);
            points.len() == shape.len() && points.iter().zip(shape).all(near)
        })
    }
}

/// The points of a section freed from its size: what [`Room::entities`] laid
/// between the edges there. `written` are its curves in the model.
fn laid(sketch: &Value, written: &Value, room: &Room, at_mm: f64) -> Option<Vec<P>> {
    let entities = sketch["entities"].as_array()?;
    let flat = room.flat_at_mm.is_some();
    let (mut points, _) = traced::drawn(entities.first()?)?;
    let skin = &written[0]["spline"];
    let as_made = if flat {
        entities.len() == 2 && skin["start_angle"] == "90 deg" && skin["end_angle"] == "270 deg"
    } else {
        // It comes back to its first point.
        points.pop();
        entities.len() == 1 && skin["closed"] == true
    };
    if !as_made {
        return None;
    }
    let edges = room.at(at_mm);
    let middle = [0, 1].map(|i| (edges.low[i] + edges.high[i]) / 2.0);
    let freed = |at: &P| {
        let level = (at[0] - middle[0]) * 2.0 / edges.wide();
        let up = if flat {
            (at[1] - edges.low[1]) / edges.tall()
        } else {
            (at[1] - middle[1]) * 2.0 / edges.tall()
        };
        [level, up]
    };
    Some(points.iter().map(freed).collect())
}

/// `change` draws the line `line` of `part` anew. The same with the sections
/// of every body along it, which go with the line. A refusal names `lines` as
/// its field.
pub(crate) fn redraw(
    change: ChangeSet,
    before: &ProjectState,
    part: &str,
    line: &str,
) -> Result<ChangeSet, ToolError> {
    let mut after = before.clone();
    after.apply(&change).map_err(from_core)?;
    let build = rebuild::part_build(before, part, &before.params().evaluate());
    let (Ok(Some(build)), Some(mut graph)) = (build, after.part(part).cloned()) else {
        // What does not resolve is refused with its own reason later on.
        return Ok(change);
    };
    let made = Made {
        features: features_of(before, part),
        request: &build.request,
    };
    let (old, new) = (traced::lines(before, part), traced::lines(&after, part));
    let find = |lines: &[Line]| lines.iter().find(|one| one.feature == line).cloned();
    let (Some(old_line), Some(new_line)) = (find(&old), find(&new)) else {
        return Ok(change);
    };
    for loft in lofts(made.request) {
        let Some(body) = Body::read(loft, &old, made) else {
            continue;
        };
        let flat = body.flat_at_mm.is_some();
        let shape = if old_line.edge == Traced::Front && body.has(&old_line) {
            Some((outline(&old_line, flat)?, outline(&new_line, flat)?))
        } else if followed(loft, &old).contains(&old_line) {
            None
        } else {
            continue;
        };
        let lines = Lines::of(followed(loft, &new), flat)?;
        let room = Room {
            lines: &lines,
            flat_at_mm: body.flat_at_mm,
        };
        let sizes = sizes(&after, part, &lines);
        let stand = body.stand(&room)?;
        for (was, section) in body.sections.iter().zip(&stand) {
            let points = match &shape {
                Some((old, new)) if was.has(old) => Some(new),
                _ => section.points.as_ref(),
            };
            let features = graph["features"].as_array_mut();
            let at = features.and_then(|all| {
                let at = position(all, &section.id)?;
                all.get_mut(at)
            });
            if let Some(feature) = at {
                write(feature, was, section, points, (&room, &sizes));
            }
        }
    }
    Ok(change.set_part(part, graph))
}

/// Writes what is new of `section`, which was `was`, into its sketch.
fn write(
    feature: &mut Value,
    was: &Section,
    section: &Section,
    points: Option<&Vec<P>>,
    (room, sizes): (&Room, &Sizes),
) {
    if was.at_mm != section.at_mm {
        feature["on"] = to_graph("on", &room.stands(section.at_mm, sizes));
    }
    if let Some(points) = points {
        let entities = room.entities(points, room.at(section.at_mm), sizes);
        feature["entities"] = to_graph("entities", &entities);
    }
}

//! Fixes for two sides of a part that meet only along an edge (F-101,
//! F-214). Such a joint has no width: it can be neither printed nor exported,
//! so the worker refuses the feature that makes it (architecture, "Rebuild
//! pipeline"). Each fix here moves the face of one side out of the material
//! until the two hold together over the thinnest wall that prints.

use acw_core::graph::MAIN_BODY;
use acw_core::names::{FaceName, Role, Tail};
use acw_core::rebuild::part_request;
use acw_core::{Dimension, Evaluation, ProjectState};
use serde_json::{Value, json};

use super::{FixAction, Place, Search, Size, Way, expression, position, suppressed, text};
use crate::error::ErrorCode;
use crate::geometry::Gate;
use crate::numbers::{Number, Numbers, copied};
use crate::sketch::is_hole;

/// Two corners this close are one (mm), as in the worker's `touch.py`.
const SAME_MM: f64 = 1e-4;

impl Search {
    /// The two faces of the edge along which alone two sides of the part
    /// meet, when that is the failure (ACW-197): the worker names no edge in
    /// any other `KERNEL_FAILED`. The failed feature's face comes first.
    pub(super) fn edge(&self) -> Option<[FaceName; 2]> {
        let pair = self.error.reference.as_deref()?;
        let (first, second) = pair
            .strip_prefix("edge(")?
            .strip_suffix(')')?
            .split_once(", ")?;
        (self.error.code == ErrorCode::KernelFailed)
            .then_some([FaceName::parse(first).ok()?, FaceName::parse(second).ok()?])
    }

    /// The changes that give the two sides of [`Self::edge`] a joint: the
    /// face of one of them moves out until they hold together over the
    /// thinnest wall that prints for the part's target. The parameter the
    /// refused change sets comes first, then the failed feature's side. None
    /// without a target, since only the rules say how wide a joint must be
    /// (AD-04).
    pub(super) fn joints(&self, at: &Place) -> Vec<Way> {
        let (Some(faces), Ok(limits)) = (self.edge(), Gate::limits_now(&self.after, &at.part))
        else {
            return Vec::new();
        };
        let wall_mm = limits.min_wall_mm.unwrap_or(0.0);
        let width_mm = hundredths_up(wall_mm.max(limits.smallest_feature_mm));
        let values = self.after.params().evaluate();
        let Ok(Some(request)) = part_request(&self.after, &at.part, &values) else {
            return Vec::new();
        };
        let numbers = Numbers {
            state: &self.after,
            part: &at.part,
        };
        let movers_of = |faces: &[FaceName]| -> Vec<Mover> {
            let mover = |face| Mover::of(&numbers, &request, face);
            faces.iter().filter_map(mover).collect()
        };
        let movers = movers_of(&faces);
        let owners = movers
            .iter()
            .map(|mover| format!("{}/{}", at.part, mover.number.owner))
            .collect();
        let changed = self.parameter_set();
        let mut ways: Vec<Way> = Vec::new();
        let mut add = |way: Option<Way>| {
            if let Some(way) = way.filter(|way| !ways.contains(way)) {
                ways.push(way);
            }
        };
        add(changed.and_then(|name| {
            by_parameter(&self.after, name, &movers, width_mm).or_else(|| {
                // It may slide the two along the faces the worker names.
                let beside = movers_of(&round_the_corner(&request, &faces));
                by_parameter(&self.after, name, &beside, width_mm)
            })
        }));
        for mover in &movers {
            // A side of a rectangle grows without a change of its parameters.
            if mover.side.is_none() {
                let own = numbers.parameter(&mover.number, &owners);
                add(own.and_then(|name| by_parameter(&self.after, name, &movers, width_mm)));
            }
            add(mover.by_itself(&numbers, width_mm));
        }
        ways
    }
}

/// The sketch in `request` that the extrusion or the turned body of `face`
/// draws, and the entity of it that `face` is swept from.
fn swept<'r, 'f>(request: &'r Value, face: &'f FaceName) -> Option<(&'r Value, &'f str)> {
    let Tail::Role(Role::Side(name)) = &face.tail else {
        return None;
    };
    let features = request.get("features")?.as_array()?;
    let feature = &features[position(features, &face.feature)?];
    let sketch = &features[position(features, text(feature, "profile")?)?];
    Some((sketch, name))
}

/// Where the corners of two shapes meet, the other side of each at that
/// corner: `b.side[r.west]` for `b.side[r.south]`. Empty for two sketches on
/// different planes, or a face without a straight side of a shape beside it.
fn round_the_corner(request: &Value, faces: &[FaceName; 2]) -> Vec<FaceName> {
    let [Some(one), Some(other)] = faces.each_ref().map(|face| swept(request, face)) else {
        return Vec::new();
    };
    // Parallel planes have the same axes.
    let plane = |(sketch, _): (&Value, &str)| {
        let mut on = sketch.get("on").cloned().unwrap_or_default();
        on.as_object_mut().map(|on| on.remove("offset_mm"));
        on
    };
    let ends = |(sketch, side)| line_ends(sketch, side).into_iter();
    let corner = ends(one).find(|a| ends(other).any(|b| same_place(*a, b)));
    let Some(corner) = corner.filter(|_| plane(one) == plane(other)) else {
        return Vec::new();
    };
    let beside = |face: &FaceName, (sketch, side): (&Value, &str)| {
        let (shape, _) = side.split_once('.')?;
        let next = |id: &&str| {
            *id != side
                && id.split_once('.').is_some_and(|(of, _)| of == shape)
                && line_ends(sketch, id)
                    .iter()
                    .any(|end| same_place(*end, corner))
        };
        let entities = sketch.get("entities")?.as_array()?;
        let next = entities.iter().filter_map(|e| text(e, "id")).find(next)?;
        Some(FaceName {
            tail: Tail::Role(Role::Side(next.to_string())),
            ..face.clone()
        })
    };
    let sides = faces.iter().zip([one, other]);
    sides
        .filter_map(|(face, side)| beside(face, side))
        .collect()
}

/// The two ends of the line `id` of a sketch in a request. Empty for any
/// other entity.
fn line_ends(sketch: &Value, id: &str) -> Vec<[f64; 2]> {
    let line = || {
        let entities = sketch.get("entities")?.as_array()?;
        entities[position(entities, id)?].get("line")
    };
    let end = |line: &Value, field: &str| {
        let point = line.get(field)?.as_array()?;
        Some([point.first()?.as_f64()?, point.get(1)?.as_f64()?])
    };
    line().map_or_else(Vec::new, |line| {
        let ends = ["from_mm", "to_mm"];
        ends.iter().filter_map(|field| end(line, field)).collect()
    })
}

fn same_place(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) <= SAME_MM
}

/// What decides where a face lies whose side of the part meets another only
/// along an edge: the shape an extrusion or a turned body draws.
struct Mover {
    face: FaceName,
    /// The size across the shape there. The shape grows both ways with it, so
    /// the face moves by half of what it gets.
    number: Number,
    entity: String,
    shape: String,
    /// Which side of a rectangle the face is, with the sketch's shape.
    side: Option<(RectSide, Value)>,
    /// The part lies outside the shape there, as round a hole, so it grows
    /// when the shape shrinks.
    outside: bool,
}

/// A side of a rectangle: the way it looks, before the rectangle is turned,
/// and the size across it.
#[derive(Clone, Copy)]
struct RectSide {
    out: [f64; 2],
    size: &'static str,
}

impl RectSide {
    fn of(side: &str) -> Option<Self> {
        let (out, size) = match side {
            "east" => ([1.0, 0.0], "length"),
            "west" => ([-1.0, 0.0], "length"),
            "north" => ([0.0, 1.0], "width"),
            "south" => ([0.0, -1.0], "width"),
            _ => return None,
        };
        Some(Self { out, size })
    }

    /// The way it looks in the sketch, for the `rect` as it is turned.
    fn looks(&self, rect: &Value, values: &Evaluation) -> Option<[f64; 2]> {
        let turn = match text(rect, "angle") {
            Some(source) => values.resolve(source, Dimension::ANGLE).ok()?.to_radians(),
            None => 0.0,
        };
        let ([x, y], (sin, cos)) = (self.out, turn.sin_cos());
        Some([x * cos - y * sin, x * sin + y * cos])
    }
}

impl Mover {
    fn of(numbers: &Numbers<'_>, request: &Value, face: &FaceName) -> Option<Self> {
        let face = copied(face.clone());
        let Tail::Role(Role::Side(name)) = &face.tail else {
            return None;
        };
        let feature = ["extrude", "revolve"]
            .into_iter()
            .find_map(|kind| numbers.feature(&face.feature, kind))?;
        // A round corner has two numbers, and a line has none.
        let sketch = numbers.own_sketch(feature)?;
        let mut drawn = numbers.drawn(sketch, name);
        let number = drawn.pop().filter(|_| drawn.is_empty())?;
        let (entity, shape) = number.entity.clone()?;
        let side = match (shape.as_str(), name.split_once('.')) {
            ("rect", Some((_, side))) => {
                let entities = sketch.get("entities")?.as_array()?;
                let rect = entities[position(entities, &entity)?].get("rect")?;
                Some((RectSide::of(side)?, rect.clone()))
            }
            _ => None,
        };
        let (drawn, _) = swept(request, &face)?;
        let outside = is_hole(drawn, name)? != is_cut_away(numbers.features(), feature);
        Some(Self {
            face,
            number,
            entity,
            shape,
            side,
            outside,
        })
    }

    /// How far out of the material the face lies with these `values` of the
    /// parameters, from a point that stays.
    fn reach(&self, values: &Evaluation) -> Option<f64> {
        let length = |source: &str| values.resolve(source, Dimension::LENGTH).ok();
        let mut reach = length(&self.number.source)? / 2.0;
        if let Some((side, rect)) = &self.side {
            let out = side.looks(rect, values)?;
            for (axis, along) in out.iter().enumerate() {
                reach += length(rect.get("centre")?.get(axis)?.as_str()?)? * along;
            }
        }
        Some(if self.outside { -reach } else { reach })
    }

    /// The way to move the face out by `width_mm` with no parameter: a
    /// rectangle's side alone, or else the number, which may move what lies
    /// opposite as well.
    fn by_itself(&self, numbers: &Numbers<'_>, width_mm: f64) -> Option<Way> {
        let grows_mm = if self.outside { -width_mm } else { width_mm };
        let (set, action) = match &self.side {
            Some((side, rect)) => {
                let values = numbers.state.params().evaluate();
                let out = side.looks(rect, &values)?;
                let centre = |axis: usize| {
                    let source = rect.get("centre")?.get(axis)?.as_str()?;
                    longer(&values, source, out[axis] * grows_mm / 2.0)
                };
                let size = longer(&values, &self.number.source, grows_mm)?;
                (
                    vec![
                        (size_key(side.size), size),
                        ("centre_mm", json!([centre(0)?, centre(1)?])),
                    ],
                    FixAction::Grow {
                        face: self.face.to_string(),
                        by_mm: width_mm,
                    },
                )
            }
            None => {
                let was_mm = numbers.length(&self.number.source)?;
                let value_mm = past(was_mm, was_mm + 2.0 * grows_mm)?;
                let size = numbers.own_size(&self.number, was_mm, value_mm)?;
                (
                    vec![(size_key(self.number.field), json!(value_mm))],
                    FixAction::Join { sizes: vec![size] },
                )
            }
        };
        Some(Way::Redraw {
            sketch: self.number.owner.clone(),
            entity: self.entity.clone(),
            shape: self.shape.clone(),
            set,
            action,
        })
    }
}

/// Whether the part loses what `feature` draws: it cuts, or a `boolean` cuts
/// the helper body it belongs to. Both together leave it in the part.
fn is_cut_away(features: &[Value], feature: &Value) -> bool {
    let cuts = |f: &Value| text(f, "operation") == Some("cut");
    let body_of = |f| text(f, "body").unwrap_or(MAIN_BODY);
    let (mut away, mut body) = (cuts(feature), body_of(feature));
    let at = text(feature, "id").and_then(|id| position(features, id));
    for later in &features[at.unwrap_or(features.len())..] {
        let takes = text(later, "type") == Some("boolean") && text(later, "tool") == Some(body);
        if takes && !suppressed(later) {
            away ^= cuts(later);
            body = body_of(later);
        }
    }
    away
}

/// The parameter `name` as the size that moves the faces of `movers` out by
/// `width_mm` together, as far as it moves them at all.
fn by_parameter(state: &ProjectState, name: &str, movers: &[Mover], width_mm: f64) -> Option<Way> {
    let source = state.params().source(name)?;
    let values = state.params().evaluate();
    let was_mm = values.resolve(name, Dimension::LENGTH).ok()?;
    let mut larger = state.params().clone();
    larger.set(name, &format!("{} mm", was_mm + 1.0)).ok()?;
    let larger = larger.evaluate();
    let rate: f64 = movers
        .iter()
        .filter_map(|mover| Some(mover.reach(&larger)? - mover.reach(&values)?))
        .sum();
    let value_mm = past(was_mm, was_mm + width_mm / rate)?;
    Some(Way::Join {
        size: Size {
            part: None,
            feature: None,
            parameter: Some(name.to_string()),
            field: "value",
            was_mm,
            value_mm,
            expression: expression(source),
        },
    })
}

/// Up to the next whole hundredth, as values show (NF-21).
fn hundredths_up(mm: f64) -> f64 {
    (mm * 100.0 - 1e-6).ceil() / 100.0
}

/// `value_mm` in whole hundredths, a little further from `was_mm` rather than
/// nearer. None for a size that vanishes or cannot be worked out.
fn past(was_mm: f64, value_mm: f64) -> Option<f64> {
    let value_mm = if value_mm > was_mm {
        hundredths_up(value_mm)
    } else {
        (value_mm * 100.0 + 1e-6).floor() / 100.0
    };
    (value_mm.is_finite() && value_mm > 0.0).then_some(value_mm)
}

/// The length `source` with `by_mm` added, as a tool takes it. An expression
/// stays one, so the shape keeps following its parameters (F-102).
fn longer(values: &Evaluation, source: &str, by_mm: f64) -> Option<Value> {
    let by_mm = (by_mm * 1e6).round() / 1e6;
    if let Some(source) = expression(source) {
        let sign = if by_mm < 0.0 { '-' } else { '+' };
        return Some(match by_mm {
            0.0 => json!({ "expr": source }),
            _ => json!({ "expr": format!("{source} {sign} {} mm", by_mm.abs()) }),
        });
    }
    let was_mm = values.resolve(source, Dimension::LENGTH).ok()?;
    Some(json!(((was_mm + by_mm) * 1e6).round() / 1e6))
}

/// The name of a size's field in a tool's input.
fn size_key(field: &str) -> &'static str {
    match field {
        "length" => "length_mm",
        "width" => "width_mm",
        "across_flats" => "across_flats_mm",
        _ => "d_mm",
    }
}

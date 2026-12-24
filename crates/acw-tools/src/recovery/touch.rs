//! Fixes for two sides of a part that meet only along an edge (F-101,
//! F-214). Such a joint has no width: it can be neither printed nor exported,
//! so the worker refuses the feature that makes it (architecture, "Rebuild
//! pipeline"). Each fix here moves the face of one side out of the material
//! until the two hold together over the thinnest wall that prints.

use acw_core::names::{FaceName, Role, Tail};
use acw_core::{Dimension, Evaluation, ProjectState};
use serde_json::{Value, json};

use super::{FixAction, Place, Search, Size, Way, expression, position, suppressed, text};
use crate::error::ErrorCode;
use crate::geometry::Gate;
use crate::numbers::{Number, Numbers, copied};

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
        let numbers = Numbers {
            state: &self.after,
            part: &at.part,
        };
        let movers: Vec<Mover> = faces
            .iter()
            .filter_map(|face| Mover::of(&numbers, face))
            .collect();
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
        add(changed.and_then(|name| by_parameter(&self.after, name, &movers, width_mm)));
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
    /// The face bounds a cut, so the material grows when the shape shrinks.
    cuts: bool,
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
    fn of(numbers: &Numbers<'_>, face: &FaceName) -> Option<Self> {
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
        // A helper body is cut away with the feature that cuts with it.
        let cuts = |f: &Value| text(f, "operation") == Some("cut") && !suppressed(f);
        let body = text(feature, "body");
        let taken = numbers.features().iter().any(|f| {
            text(f, "type") == Some("boolean")
                && cuts(f)
                && body.is_some()
                && text(f, "tool") == body
        });
        let cuts = cuts(feature) || taken;
        Some(Self {
            face,
            number,
            entity,
            shape,
            side,
            cuts,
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
        Some(if self.cuts { -reach } else { reach })
    }

    /// The way to move the face out by `width_mm` with no parameter: a
    /// rectangle's side alone, or else the number, which may move what lies
    /// opposite as well.
    fn by_itself(&self, numbers: &Numbers<'_>, width_mm: f64) -> Option<Way> {
        let grows_mm = if self.cuts { -width_mm } else { width_mm };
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

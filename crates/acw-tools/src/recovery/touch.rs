//! Fixes for two sides of a part that meet only along an edge (F-101,
//! F-214). Such a joint has no width: it can be neither printed nor exported,
//! so the worker refuses the feature that makes it (architecture, "Rebuild
//! pipeline"). Each fix here moves the face of one side out of the material
//! until the two hold together over the thinnest wall that prints.
//!
//! Two shapes of one sketch that touch are the same failure, and the sketch
//! refuses them itself. Loops of a sketch lie apart, so here the two can only
//! move away from each other. Between two pockets that leaves a wall, as with
//! a sketch each. Between two bosses it leaves a gap, which is offered only
//! for two that stood apart before the change: others may be meant as one.

use acw_core::graph::MAIN_BODY;
use acw_core::names::{FaceName, Role, Tail};
use acw_core::rebuild::part_request;
use acw_core::{Dimension, Evaluation, ProjectState};
use serde_json::{Value, json};

use super::{
    Drawn, FixAction, Place, Search, Size, Way, expression, features_of, position, suppressed, text,
};
use crate::error::ErrorCode;
use crate::geometry::Gate;
use crate::numbers::{Number, Numbers, copied, hundredths_up, past, solved};
use crate::sketch::{is_hole, loops_around, shape_of};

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
        let pair = Pair::of(&numbers, &request, &faces);
        let solid = pair.as_ref().is_none_or(|pair| pair.solid);
        if !solid && !self.stood_apart(at, &faces) {
            return Vec::new();
        }
        let movers_of = |faces: &[Option<FaceName>; 2]| -> Vec<Mover> {
            let mover = |(i, face): (usize, &Option<FaceName>)| {
                let mut mover = Mover::of(&numbers, &request, face.as_ref()?)?;
                if let Some(pair) = &pair {
                    mover.outside = pair.shrinks[i];
                }
                Some(mover)
            };
            let mut movers: Vec<Mover> = faces.iter().enumerate().filter_map(mover).collect();
            if let [one, other] = &mut movers[..] {
                let values = self.after.params().evaluate();
                let ways = [one.way_to(other, &values), other.way_to(one, &values)];
                [one.towards, other.towards] = ways;
            }
            movers
        };
        let movers = movers_of(&faces.each_ref().map(|face| Some(face.clone())));
        let owners = movers
            .iter()
            .map(|mover| format!("{}/{}", at.part, mover.number.owner))
            .collect();
        let changed = self.parameter_set();
        let by_parameter = |name: &str, movers: &[Mover]| {
            let size = by_parameter(&self.after, name, movers, width_mm)?;
            Some(Way::Set { size, joins: solid })
        };
        let mut ways: Vec<Way> = Vec::new();
        let mut add = |way: Option<Way>| {
            if let Some(way) = way.filter(|way| !ways.contains(way)) {
                ways.push(way);
            }
        };
        add(changed.and_then(|name| {
            by_parameter(name, &movers).or_else(|| {
                // It may slide the two along the faces the worker names.
                by_parameter(name, &movers_of(&round_the_corner(&request, &faces)))
            })
        }));
        let own = |mover: &Mover| {
            let name = numbers.parameter(&mover.number, &owners)?;
            by_parameter(name, &movers)
        };
        for mover in &movers {
            // A side of a rectangle grows without a change of its parameters.
            if mover.side.is_none() || !solid {
                add(own(mover));
            }
            add(mover.by_itself(&numbers, width_mm, solid));
        }
        // Where more than two shapes of one size meet, one side is not enough.
        for mover in &movers {
            add(own(mover));
        }
        ways
    }

    /// Whether the feature was built from both of the shapes that `faces` are
    /// swept from before the change. The part rebuilt then, so they lay
    /// apart.
    fn stood_apart(&self, at: &Place, faces: &[FaceName; 2]) -> bool {
        let features = features_of(&self.base, &at.part);
        let drawn = |face: &FaceName| {
            let Tail::Role(Role::Side(side)) = &face.tail else {
                return None;
            };
            let built = |id: &str| {
                let feature = &features[position(features, id)?];
                (!suppressed(feature)).then_some(feature)
            };
            let sketch = built(text(built(&face.feature)?, "profile")?)?;
            position(sketch.get("entities")?.as_array()?, shape_of(side))
        };
        self.change.is_some() && faces.iter().all(|face| drawn(face).is_some())
    }
}

/// Two shapes of one sketch that touch.
struct Pair {
    /// Whether each of the two gives way by getting smaller. One that lies
    /// around the other gives way by getting larger.
    shrinks: [bool; 2],
    /// Whether the part is solid between the two, as between two pockets.
    solid: bool,
}

impl Pair {
    /// The shapes that the two faces are swept from, when one sketch draws
    /// both. None for the sides of two features.
    fn of(numbers: &Numbers<'_>, request: &Value, faces: &[FaceName; 2]) -> Option<Self> {
        let [first, second] = faces;
        if first.feature != second.feature {
            return None;
        }
        let ((sketch, one), (_, other)) = (swept(request, first)?, swept(request, second)?);
        if shape_of(one) == shape_of(other) {
            return None;
        }
        let around = [loops_around(sketch, one)?, loops_around(sketch, other)?];
        let most = around[0].max(around[1]);
        let feature = &numbers.features()[position(numbers.features(), &first.feature)?];
        Some(Self {
            // The one inside the other has one loop more around it.
            shrinks: around.map(|loops| loops == most),
            solid: !most.is_multiple_of(2) != is_cut_away(numbers.features(), feature),
        })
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
/// corner: `b.side[r.west]` for `b.side[r.south]`. None for two sketches on
/// different planes, or a face without a straight side of a shape beside it.
fn round_the_corner(request: &Value, faces: &[FaceName; 2]) -> [Option<FaceName>; 2] {
    let [Some(one), Some(other)] = faces.each_ref().map(|face| swept(request, face)) else {
        return [None, None];
    };
    let ends = |(sketch, side)| line_ends(sketch, side).into_iter();
    let corner = ends(one).find(|a| ends(other).any(|b| same_place(*a, b)));
    let Some(corner) = corner.filter(|_| axes(one.0) == axes(other.0)) else {
        return [None, None];
    };
    let beside = |face: &FaceName, (sketch, side): (&Value, &str)| {
        let shape = side.contains('.').then(|| shape_of(side))?;
        let next = |id: &&str| {
            *id != side
                && shape_of(id) == shape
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
    [beside(&faces[0], one), beside(&faces[1], other)]
}

/// What the axes of a sketch in a request come from. Parallel planes have the
/// same ones.
fn axes(sketch: &Value) -> Value {
    let mut on = sketch.get("on").cloned().unwrap_or_default();
    on.as_object_mut().map(|on| on.remove("offset_mm"));
    on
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

fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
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
    /// The shape as the sketch holds it.
    drawn: Value,
    /// The axes the sketch lies on.
    on: Value,
    /// Which side of a rectangle the face is.
    side: Option<RectSide>,
    /// The way from the middle of a circle to where the two sides meet.
    towards: Option<[f64; 2]>,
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
            ("rect", Some((_, side))) => Some(RectSide::of(side)?),
            _ => None,
        };
        let entities = sketch.get("entities")?.as_array()?;
        let drawn = entities[position(entities, &entity)?].get(&shape)?.clone();
        let (as_built, _) = swept(request, &face)?;
        let outside = is_hole(as_built, name)? != is_cut_away(numbers.features(), feature);
        let on = axes(as_built);
        Some(Self {
            face,
            number,
            entity,
            shape,
            drawn,
            on,
            side,
            towards: None,
            outside,
        })
    }

    /// The middle of the shape, with these `values` of the parameters.
    fn centre(&self, values: &Evaluation) -> Option<[f64; 2]> {
        let at = |axis: usize| {
            let source = self.drawn.get("centre")?.get(axis)?.as_str()?;
            values.resolve(source, Dimension::LENGTH).ok()
        };
        Some([at(0)?, at(1)?])
    }

    /// Half the size across the shape.
    fn half(&self, values: &Evaluation) -> Option<f64> {
        let size = values.resolve(&self.number.source, Dimension::LENGTH);
        Some(size.ok()? / 2.0)
    }

    /// The way from the middle of this circle to where it meets `other`, a
    /// circle or a side of a rectangle. None for any other shape, or a circle
    /// that meets a corner.
    fn way_to(&self, other: &Self, values: &Evaluation) -> Option<[f64; 2]> {
        if self.shape != "circle" || self.on != other.on {
            return None;
        }
        let ([x, y], half) = (self.centre(values)?, self.half(values)?);
        let ([to_x, to_y], other_half) = (other.centre(values)?, other.half(values)?);
        if let Some(side) = &other.side {
            let out = side.looks(&other.drawn, values)?;
            let beyond = dot([x - to_x, y - to_y], out) - other_half;
            let meets = (beyond.abs() - half).abs() <= SAME_MM;
            return meets.then(|| out.map(|along| -along * beyond.signum()));
        }
        let long = (to_x - x).hypot(to_y - y);
        if other.shape != "circle" || long <= SAME_MM {
            return None;
        }
        // One circle inside the other meets it on the far side of its middle.
        let inside = long < other_half && half < other_half;
        let along = if inside { -1.0 } else { 1.0 } / long;
        Some([(to_x - x) * along, (to_y - y) * along])
    }

    /// The way the face looks where the two sides meet, out of the shape.
    fn looks(&self, values: &Evaluation) -> Option<[f64; 2]> {
        match &self.side {
            Some(side) => side.looks(&self.drawn, values),
            None => self.towards,
        }
    }

    /// How far out of the material the face lies with these `values` of the
    /// parameters, from a point that stays.
    fn reach(&self, values: &Evaluation) -> Option<f64> {
        let mut reach = self.half(values)?;
        if let Some(out) = self.looks(values) {
            reach += dot(self.centre(values)?, out);
        }
        Some(if self.outside { -reach } else { reach })
    }

    /// The way to move the face out by `width_mm` with no parameter: a
    /// rectangle's side alone, or else the number, which may move what lies
    /// opposite as well. Without `solid`, that leaves a gap and not a wall, so
    /// the size alone says what changes.
    fn by_itself(&self, numbers: &Numbers<'_>, width_mm: f64, solid: bool) -> Option<Way> {
        let grows_mm = if self.outside { -width_mm } else { width_mm };
        let (set, action) = match &self.side {
            Some(side) if solid => {
                let values = numbers.state.params().evaluate();
                let out = side.looks(&self.drawn, &values)?;
                let centre = |axis: usize| {
                    let source = self.drawn.get("centre")?.get(axis)?.as_str()?;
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
            _ => {
                let was_mm = numbers.length(&self.number.source)?;
                let value_mm = past(was_mm, was_mm + 2.0 * grows_mm)?;
                let sizes = vec![numbers.own_size(&self.number, was_mm, value_mm)?];
                (
                    vec![(size_key(self.number.field), json!(value_mm))],
                    match solid {
                        true => FixAction::Join { sizes },
                        false => FixAction::Smaller { sizes },
                    },
                )
            }
        };
        Some(Way::Redraw {
            shapes: vec![Drawn {
                part: numbers.part.to_string(),
                sketch: self.number.owner.clone(),
                entity: self.entity.clone(),
                shape: self.shape.clone(),
                set,
            }],
            parameters: Vec::new(),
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
fn by_parameter(state: &ProjectState, name: &str, movers: &[Mover], width_mm: f64) -> Option<Size> {
    let reached = |values: &Evaluation| -> f64 {
        let reach = |mover: &Mover| mover.reach(values);
        movers.iter().filter_map(reach).sum()
    };
    let now = reached(&state.params().evaluate());
    solved(state, name, |values| Some(reached(values) - now - width_mm))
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

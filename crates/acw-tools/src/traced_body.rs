//! `add_traced_body@1`: a smooth body along lines traced on blueprints
//! (F-101, F-700; Appendix A, 2.53).
//!
//! The lines come from the user ([`crate::traced`]). The caller names sections
//! and says where they stand; how wide and how high each is, the core reads
//! from the lines (AD-04). It writes ordinary features: a sketch for each
//! section, a smooth loft through them that has the lines as its guides, and
//! a shell. So the body follows a line that is drawn anew, or the scale.
//!
//! - **The shape of a section** is a superellipse between an oval and a box
//!   (P. Hein's curve), or half the outline that was traced in the front view.
//!   Between two sections it goes over from the one to the other.
//! - **A body ends where there is room for one.** Lines meet at the tip of a
//!   nose; there the body starts where they are a few walls apart, and the
//!   result says how much is left out.

mod again;

use std::f64::consts::PI;

use acw_core::graph::{BaseAxis as CoreAxis, BasePlane, Traced, Way};
use acw_core::shape::P;
use acw_core::{ChangeSet, ProjectState, Why};
use serde_json::{Value, json};

use crate::body::{Building, Sizes, across, because, between, hundredth, index, letter, wall};
use crate::envelope::{FeatureAt, Outcome};
use crate::error::ToolError;
use crate::policy::Context;
use crate::tools::add_body_over::Opening;
use crate::tools::add_traced_body::{AddTracedBodyInput, Roundness};
use crate::traced::{self, BESIDE, Line, reach};
use crate::types::BaseAxis;

pub(crate) use again::{Made, redraw, shapes};

/// A body is this wide and high at least, and as this many of its walls.
const LEAST_MM: f64 = 2.0;
const WALLS: f64 = 3.0;
/// Two sections stand this far apart at least. One nearer to an end of the
/// body stands at that end.
const LEAST_STEP_MM: f64 = 2.0;
/// The shortest body.
const LEAST_LENGTH_MM: f64 = 5.0;
/// Places along the body at which the room between the lines is looked at.
const LOOKS: usize = 2000;
/// Points round a section.
const ROUND: usize = 16;
/// Points round one with the shape of a traced outline, which may have more
/// corners.
const TRACED_ROUND: usize = 32;

fn invalid(field: &str, message: impl Into<String>) -> ToolError {
    ToolError::invalid(field, message)
}

/// The lines a body follows, each for its own edge.
struct Lines {
    top: Line,
    /// None for a body with a flat underside.
    bottom: Option<Line>,
    side: Line,
    other: Option<Line>,
    front: Option<Line>,
    /// The way the body runs.
    axis: BaseAxis,
}

/// Where a body stands and how much of it there is at each place.
struct Room<'a> {
    lines: &'a Lines,
    flat_at_mm: Option<f64>,
}

/// The edges of a section: across the body and upright.
#[derive(Clone, Copy)]
struct Edges {
    low: P,
    high: P,
}

impl Edges {
    fn wide(&self) -> f64 {
        self.high[0] - self.low[0]
    }

    fn tall(&self) -> f64 {
        self.high[1] - self.low[1]
    }
}

/// A section: its sketch, where it stands and its shape.
struct Station {
    id: String,
    at_mm: f64,
    shape: Option<Roundness>,
}

/// `add_traced_body@1`.
pub(crate) fn add(
    input: &AddTracedBodyInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    if model.part(part).is_none() {
        return Err(invalid("part", format!("there is no part {part:?}")));
    }
    let wall_mm = wall(model, input.wall_mm.as_ref())?;
    let lines = lines(model, input)?;
    let room = Room {
        lines: &lines,
        flat_at_mm: input.flat_at_mm,
    };
    let [first, last] = lines.shared([input.from_mm, input.to_mm])?;
    let least = (WALLS * wall_mm.unwrap_or_default()).max(LEAST_MM);
    let [from, to] = room.ends([first, last], least)?;
    let stations = stations(input, [from, to], lines.axis)?;
    let front = match &lines.front {
        Some(line) => Some(outline(line, input.flat_at_mm.is_some())?),
        None => None,
    };

    let id = input.id.as_str();
    let sizes = sizes(model, part, &lines);
    let mut building = Building::new(model, ctx, (part, id, input.intent.as_str()));
    let mut measured = Vec::new();
    for station in &stations {
        let edges = room.at(station.at_mm);
        let shape = station.shape.or(input.shape);
        let points = match (&front, shape) {
            (Some(front), None) => front.clone(),
            (_, shape) => round(
                shape.unwrap_or(Roundness::Soft),
                front.is_some(),
                input.flat_at_mm.is_some(),
            ),
        };
        building.put(
            "sketch",
            &station.id,
            json!({
                "on": room.stands(station.at_mm, &sizes),
                "entities": room.entities(&points, edges, &sizes),
            }),
        )?;
        measured.push(json!({
            "sketch": station.id,
            "at_mm": station.at_mm,
            "width_mm": hundredth(edges.wide()),
            "height_mm": hundredth(edges.tall()),
        }));
    }
    let profiles: Vec<&str> = stations.iter().map(|station| station.id.as_str()).collect();
    building.put(
        "loft",
        id,
        json!({ "profiles": profiles, "guides": lines.guides(), "operation": "new" }),
    )?;
    if let Some(wall) = &input.wall_mm {
        let default = match input.flat_at_mm {
            Some(_) => Opening::Under,
            None => Opening::End,
        };
        let open = input.open.as_ref();
        let hollow = free(&stations, format!("{id}_hollow"));
        let open = open.map_or(vec![default], |open| open.0.clone());
        building.hollow(id, &hollow, wall, &open)?;
    }
    let Building { body, change, .. } = building;
    Ok(outcome(
        input,
        change,
        json!({
            "body": body,
            "along": lines.axis,
            "from_mm": from,
            "to_mm": to,
            "left_out_mm": hundredth((last - first - (to - from)).max(0.0)),
            "sections": measured,
        }),
    ))
}

fn outcome(input: &AddTracedBodyInput, change: ChangeSet, measured: Value) -> Outcome {
    let part = input.part.as_str().to_owned();
    let mut outcome = Outcome::measured(&measured);
    outcome.change = serde_json::to_value(&change).ok();
    outcome.affected = vec![part.clone()];
    outcome.measure_from = Some(FeatureAt {
        part,
        feature: input.id.as_str().to_owned(),
        whole_part: true,
        faces_only: false,
    });
    outcome
}

/// The lines the call names, or those of the part that no loft follows, each
/// for its own edge.
fn lines(model: &ProjectState, input: &AddTracedBodyInput) -> Result<Lines, ToolError> {
    let part = input.part.as_str();
    let mut traced = traced::lines(model, part);
    if let Some(named) = &input.lines {
        for (i, id) in named.iter().enumerate() {
            if !traced.iter().any(|line| line.feature == id.as_str()) {
                return Err(invalid(
                    &format!("lines[{i}]"),
                    format!(
                        "part {part:?} has no line {:?} that the user traced on a blueprint; a \
                         body follows the user's own lines, so ask for one",
                        id.as_str()
                    ),
                ));
            }
        }
        traced.retain(|line| named.iter().any(|id| id.as_str() == line.feature));
    } else {
        // With a flat underside a traced one has no say.
        let flat = input.flat_at_mm.is_some();
        traced.retain(|line| !line.followed && !(flat && line.edge == Traced::Bottom));
    }
    if let (Some(flat), Some(bottom)) = (
        input.flat_at_mm,
        traced.iter().find(|line| line.edge == Traced::Bottom),
    ) {
        return Err(invalid(
            "flat_at_mm",
            format!(
                "{:?} already says where the underside is, so it is not flat at {flat} mm; leave \
                 out one of the two",
                bottom.feature
            ),
        ));
    }
    Lines::of(traced, input.flat_at_mm.is_some())
}

impl Lines {
    /// `traced`, each for its own edge, for a body with a `flat` underside or
    /// one that has a line for its lower edge.
    fn of(mut traced: Vec<Line>, flat: bool) -> Result<Self, ToolError> {
        let mut take = |edge: Traced| one(&mut traced, edge);
        let (top, bottom) = (take(Traced::Top)?, take(Traced::Bottom)?);
        let (side, other) = (take(Traced::Side)?, take(Traced::OtherSide)?);
        let front = take(Traced::Front)?;
        let missing = |edge: Traced, message: &str| because("lines", Why::NoLine { edge }, message);
        let top = top.ok_or_else(|| {
            missing(
                Traced::Top,
                "no line says where the upper edge runs; ask the user to trace it on a side view",
            )
        })?;
        let side = side.or(other.clone()).ok_or_else(|| {
            missing(
                Traced::Side,
                "no line says how wide the body is; ask the user to trace a side on a top view",
            )
        })?;
        if bottom.is_none() && !flat {
            return Err(missing(
                Traced::Bottom,
                "no line says where the lower edge runs; ask the user to trace it on a side view, or \
             give the height of a flat underside as flat_at_mm",
            ));
        }
        let other = other.filter(|other| other.feature != side.feature);
        let lines = Lines {
            axis: match top.plane {
                BasePlane::Yz => BaseAxis::Y,
                _ => BaseAxis::X,
            },
            top,
            bottom,
            side,
            other,
            front,
        };
        lines.checked()
    }
}

/// The one line for `edge`, taken out of the list.
fn one(traced: &mut Vec<Line>, edge: Traced) -> Result<Option<Line>, ToolError> {
    let names: Vec<&str> = (traced.iter())
        .filter(|line| line.edge == edge)
        .map(|line| line.feature.as_str())
        .collect();
    if names.len() > 1 {
        let lines = names.join(", ");
        let message = format!(
            "several lines trace the same edge: {lines}; name the ones of this body in lines"
        );
        return Err(because("lines", Why::SeveralLines { edge, lines }, message));
    }
    let at = traced.iter().position(|line| line.edge == edge);
    Ok(at.map(|at| traced.remove(at)))
}

impl Lines {
    /// The lines that run along the body, each with the axis of its plane that
    /// does and the one across.
    fn along(&self) -> impl Iterator<Item = (&Line, usize)> {
        let across = usize::from(self.axis == BaseAxis::Y);
        let upright = [Some(&self.top), self.bottom.as_ref()];
        let level = [Some(&self.side), self.other.as_ref()];
        let upright = upright.into_iter().flatten().map(|line| (line, 0));
        let level = level.into_iter().flatten();
        upright.chain(level.map(move |line| (line, across)))
    }

    /// Whether every line lies in a plane that fits the others and runs along
    /// the body, and the two sides on both sides of it.
    fn checked(self) -> Result<Self, ToolError> {
        if let Some(bottom) = &self.bottom
            && bottom.plane != self.top.plane
        {
            return Err(invalid(
                "lines",
                format!(
                    "{:?} and {:?} lie in different planes; the upper and the lower edge are \
                     traced in the same side view",
                    self.top.feature, bottom.feature
                ),
            ));
        }
        if let Some(front) = &self.front
            && front.plane == self.top.plane
        {
            return Err(invalid(
                "lines",
                format!(
                    "{:?} lies in the plane of the side view, so it is no front view of this body",
                    front.feature
                ),
            ));
        }
        for (line, way) in self.along() {
            let turns = line
                .curve
                .windows(2)
                .any(|two| two[1][way] < two[0][way] - 0.01);
            let turned = line.curve[0][way] > line.curve[line.curve.len() - 1][way];
            if turns || turned {
                return Err(invalid(
                    "lines",
                    format!(
                        "{:?} does not run along {} without turning round; the upper edge says \
                         that the body does",
                        line.feature,
                        letter(self.axis)
                    ),
                ));
            }
        }
        if let Some(other) = &self.other
            && self.hand(&self.side) == self.hand(other)
        {
            let (first, second) = (self.side.feature.clone(), other.feature.clone());
            let message = format!(
                "{first:?} and {second:?} lie on the same side of the middle, which is at 0"
            );
            return Err(because("lines", Why::SameSide { first, second }, message));
        }
        Ok(self)
    }

    /// Whether a line in the top view lies on the positive side of the middle.
    fn hand(&self, line: &Line) -> bool {
        let way = usize::from(self.axis == BaseAxis::X);
        line.curve.iter().map(|at| at[way]).sum::<f64>() > 0.0
    }

    /// From where to where the body may reach: where every line does, as far
    /// as the call asks for it.
    fn shared(&self, [start, stop]: [Option<f64>; 2]) -> Result<[f64; 2], ToolError> {
        let ends = self
            .along()
            .map(|(line, way)| traced::span(&line.curve, way));
        let (first, last) = ends.fold((f64::NEG_INFINITY, f64::INFINITY), |all, line| {
            (all.0.max(line.0), all.1.min(line.1))
        });
        let name = letter(self.axis);
        if last - first < LEAST_LENGTH_MM {
            return Err(because(
                "lines",
                Why::NoSharedStretch,
                format!(
                    "the lines do not run side by side: no place along {name} has all of them; \
                     check where the blueprints lie"
                ),
            ));
        }
        let (from, to) = (start.unwrap_or(first), stop.unwrap_or(last));
        for (field, at) in [("from_mm", from), ("to_mm", to)] {
            if at < first - 0.01 || at > last + 0.01 {
                return Err(because(
                    field,
                    between(first, last),
                    format!(
                        "the lines run side by side from {} to {} mm along {name}",
                        hundredth(first),
                        hundredth(last)
                    ),
                ));
            }
        }
        if to - from < LEAST_LENGTH_MM {
            let (field, why) = if stop.is_some() && from + LEAST_LENGTH_MM <= last {
                ("to_mm", between(from + LEAST_LENGTH_MM, last))
            } else {
                ("from_mm", between(first, to - LEAST_LENGTH_MM))
            };
            let message = format!("a body is {LEAST_LENGTH_MM} mm long at least");
            return Err(because(field, why, message));
        }
        Ok([from.max(first), to.min(last)])
    }

    /// The lines as the guides of the loft.
    fn guides(&self) -> Vec<Value> {
        let up = |line: &Line, up: bool| json!({ "line": line.feature, "side": Way::of(CoreAxis::Z, up).name() });
        let level = match self.axis {
            BaseAxis::Y => CoreAxis::X,
            _ => CoreAxis::Y,
        };
        let mut guides = vec![up(&self.top, true)];
        guides.extend(self.bottom.as_ref().map(|line| up(line, false)));
        for line in [Some(&self.side), self.other.as_ref()]
            .into_iter()
            .flatten()
        {
            let side = Way::of(level, self.hand(line)).name();
            let mut guide = json!({ "line": line.feature, "side": side });
            if self.other.is_none() {
                guide["mirrored"] = json!(true);
            }
            guides.push(guide);
        }
        guides
    }
}

impl Room<'_> {
    /// The edges of the section at `at` along the body.
    fn at(&self, at: f64) -> Edges {
        let lines = self.lines;
        let way = usize::from(lines.axis == BaseAxis::Y);
        let side = reach(&lines.side.curve, way, at);
        let other = lines.other.as_ref();
        let other = other.map_or(-side, |line| reach(&line.curve, way, at));
        let low = lines.bottom.as_ref().map(|line| reach(&line.curve, 0, at));
        let low = low.or(self.flat_at_mm).unwrap_or_default();
        let high = reach(&lines.top.curve, 0, at);
        // The line on the positive side is the upper end of the width, also
        // where the two have crossed.
        let [left, right] = if lines.hand(&lines.side) {
            [side, other]
        } else {
            [other, side]
        };
        Edges {
            low: [right, low],
            high: [left, high],
        }
    }

    /// How much room there is at `at`: the smaller of width and height, none
    /// where two lines have crossed.
    fn least(&self, at: f64) -> f64 {
        let edges = self.at(at);
        edges.wide().min(edges.tall())
    }

    /// Where the body starts and ends: as near to `ends` as there is room for
    /// `least` mm of it.
    fn ends(&self, [first, last]: [f64; 2], least: f64) -> Result<[f64; 2], ToolError> {
        let place = |i: usize| first + (last - first) * i as f64 / LOOKS as f64;
        let roomy: Vec<bool> = (0..=LOOKS).map(|i| self.least(place(i)) >= least).collect();
        let name = letter(self.lines.axis);
        let close = |at: f64| {
            let (at, along) = (hundredth(at).to_string(), name.to_owned());
            let message = format!(
                "at {name} {at} mm the lines leave less than {} mm between them, which is too \
                 little for a body; end the body before that (from_mm, to_mm), give a thinner \
                 wall, or check the lines",
                hundredth(least)
            );
            let least = hundredth(least).to_string();
            because("lines", Why::LinesTooClose { along, at, least }, message)
        };
        let from = roomy
            .iter()
            .position(|ok| *ok)
            .ok_or_else(|| close(first))?;
        let to = roomy.iter().rposition(|ok| *ok).unwrap_or(from);
        if let Some(gap) = roomy[from..=to].iter().position(|ok| !ok) {
            return Err(close(place(from + gap)));
        }
        // Whole hundredths, inside of what there is.
        let ends = [
            (place(from) * 100.0 - 1e-6).ceil() / 100.0 + 0.0,
            (place(to) * 100.0 + 1e-6).floor() / 100.0 + 0.0,
        ];
        if ends[1] - ends[0] < LEAST_LENGTH_MM {
            return Err(close(place(from)));
        }
        Ok(ends)
    }

    /// The plane of a section at `at_mm` along the body.
    fn stands(&self, at_mm: f64, sizes: &Sizes) -> Value {
        let axis = self.lines.axis;
        json!({ "plane": across(axis).0, "offset_mm": sizes.offset(axis, at_mm) })
    }

    /// The curves of a section: `points` of a shape one wide and high to each
    /// side, laid between its edges.
    fn entities(&self, points: &[P], edges: Edges, sizes: &Sizes) -> Value {
        let (_, ways) = across(self.lines.axis);
        let flat = self.flat_at_mm.is_some();
        let laid = |at: &P| {
            let level = (edges.low[0] + edges.high[0]) / 2.0 + at[0] * edges.wide() / 2.0;
            let up = if flat {
                edges.low[1] + at[1] * edges.tall()
            } else {
                (edges.low[1] + edges.high[1]) / 2.0 + at[1] * edges.tall() / 2.0
            };
            let mm = [level, up].map(|mm| (mm * 1000.0).round() / 1000.0 + 0.0);
            json!([sizes.at(ways[0], mm[0]), sizes.at(ways[1], mm[1])])
        };
        let points: Vec<Value> = points.iter().map(laid).collect();
        if flat {
            // Upright where it meets the underside, so that the walls of a
            // hollow meet there too.
            json!([
                { "id": "skin", "spline": {
                    "points_mm": points, "start_angle_deg": 90, "end_angle_deg": 270 } },
                { "id": "under", "line": {
                    "from_mm": points[points.len() - 1], "to_mm": points[0] } },
            ])
        } else {
            json!([{ "id": "skin", "spline": { "points_mm": points, "closed": true } }])
        }
    }
}

/// The sections of the body, in their order: those the call names and the two
/// ends.
fn stations(
    input: &AddTracedBodyInput,
    [from, to]: [f64; 2],
    axis: BaseAxis,
) -> Result<Vec<Station>, ToolError> {
    let id = input.id.as_str();
    let named = input.sections.as_ref().map_or(&[][..], |all| &all.0);
    let mut stations = Vec::new();
    for (i, station) in named.iter().enumerate() {
        let at = station.at_mm;
        if at < from - LEAST_STEP_MM || at > to + LEAST_STEP_MM {
            return Err(because(
                &format!("sections[{i}].at_mm"),
                between(from, to),
                format!(
                    "the body runs from {from} to {to} mm along {}",
                    letter(axis)
                ),
            ));
        }
        let near = |end: f64| (at - end).abs() < LEAST_STEP_MM;
        stations.push(Station {
            id: format!("{id}_{}", station.id.as_str()),
            at_mm: match () {
                () if near(from) => from,
                () if near(to) => to,
                () => hundredth(at),
            },
            shape: station.shape,
        });
    }
    stations.sort_by(|a, b| a.at_mm.total_cmp(&b.at_mm));
    if let Some(two) = stations
        .windows(2)
        .find(|two| two[1].at_mm - two[0].at_mm < LEAST_STEP_MM)
    {
        return Err(invalid(
            "sections",
            format!(
                "{} and {} stand less than {LEAST_STEP_MM} mm apart, or at the same end of the \
                 body; leave one out",
                two[0].id, two[1].id
            ),
        ));
    }
    // An end nobody named goes on with the shape of its neighbour.
    let end = |others: &[Station], name: &str, at_mm: f64, shape: Option<Roundness>| Station {
        id: free(others, format!("{id}_{name}")),
        at_mm,
        shape,
    };
    if stations.first().is_none_or(|first| first.at_mm > from) {
        let shape = stations.first().and_then(|first| first.shape);
        stations.insert(0, end(&stations, "start", from, shape));
    }
    if stations.last().is_none_or(|last| last.at_mm < to) {
        let shape = stations.last().and_then(|last| last.shape);
        stations.push(end(&stations, "end", to, shape));
    }
    Ok(stations)
}

/// `name`, or with a number behind it where the caller gave a section that
/// name: `skin_start_2`.
fn free(stations: &[Station], name: String) -> String {
    let taken = |name: &str| stations.iter().any(|station| station.id == name);
    if !taken(&name) {
        return name;
    }
    let mut n = 2;
    while taken(&format!("{name}_{n}")) {
        n += 1;
    }
    format!("{name}_{n}")
}

/// The points of a superellipse, from its middle on the positive side round
/// over the top: 1 to each side, or with a flat underside its upper half, 1
/// high.
fn round(shape: Roundness, beside_traced: bool, flat: bool) -> Vec<P> {
    let power = match shape {
        Roundness::Round => 2.0,
        Roundness::Soft => 2.5,
        Roundness::Boxy => 4.0,
    };
    let count = if beside_traced { TRACED_ROUND } else { ROUND };
    let turn = |k: usize| 2.0 * PI * k as f64 / count as f64;
    let at = |k: usize| {
        let (sin, cos) = turn(k).sin_cos();
        // The quarters to the last digit, so that both halves are alike.
        [cos, sin].map(|c| {
            if c.abs() < 1e-9 {
                0.0
            } else {
                c.signum() * c.abs().powf(2.0 / power)
            }
        })
    };
    if flat {
        (0..=count / 2).map(at).collect()
    } else {
        (0..count).map(at).collect()
    }
}

/// The same points on half an outline from the front view and its mirror
/// image. With a flat underside what lies below its widest place is left out.
fn outline(line: &Line, flat: bool) -> Result<Vec<P>, ToolError> {
    let odd = |message: String| because("lines", Why::NotFromTheMiddle, message);
    let (low, high) = traced::span(&line.curve, 0);
    let side = if high >= -low { 1.0 } else { -1.0 };
    let wide = high.max(-low);
    let (bottom, top) = traced::span(&line.curve, 1);
    let widest = line
        .curve
        .iter()
        .max_by(|a, b| (a[0] * side).total_cmp(&(b[0] * side)));
    let level = if flat {
        widest.map_or(bottom, |at| at[1])
    } else {
        (bottom + top) / 2.0
    };
    let end = line.curve[line.curve.len() - 1];
    if !flat && end[0].abs() > BESIDE * wide {
        return Err(odd(format!(
            "{:?} ends beside the middle; half an outline ends in the middle of the bottom, or \
             the body has a flat underside, given as flat_at_mm",
            line.feature
        )));
    }
    let half = top - level;
    // By their angle round the middle, from the top down.
    let round = |at: &P| {
        let at = [(at[0] * side / wide).max(0.0), (at[1] - level) / half];
        (at[1].atan2(at[0]), at)
    };
    let mut turned: Vec<(f64, P)> = line.curve.iter().map(round).collect();
    if turned.windows(2).any(|two| two[1].0 > two[0].0 + 1e-3) {
        return Err(odd(format!(
            "{:?} folds back; seen from the middle of the body, half an outline goes round it \
             once, from the top to the bottom",
            line.feature
        )));
    }
    // The ends lie on the middle, wherever the clicks were.
    let last = turned.len() - 1;
    turned[0] = (PI / 2.0, [0.0, turned[0].1[1]]);
    if !flat {
        turned[last] = (-PI / 2.0, [0.0, turned[last].1[1]]);
    }
    let at = |angle: f64| {
        let next = turned
            .partition_point(|(turn, _)| *turn > angle)
            .min(last)
            .max(1);
        let ((from, a), (to, b)) = (turned[next - 1], turned[next]);
        let share = ((from - angle) / (from - to).max(1e-12)).clamp(0.0, 1.0);
        [0, 1].map(|i| a[i] + (b[i] - a[i]) * share)
    };
    let count = TRACED_ROUND;
    let points = (0..if flat { count / 2 + 1 } else { count }).map(|k| {
        let turn = 2.0 * PI * k as f64 / count as f64;
        // The left half is the right one's mirror image.
        let left = turn > PI / 2.0 + 1e-9 && turn < 1.5 * PI - 1e-9;
        let [x, y] = at(match () {
            () if left => PI - turn,
            () if turn > PI => turn - 2.0 * PI,
            () => turn,
        });
        [if left { -x } else { x }, y]
    });
    Ok(points.collect())
}

/// How the sections follow the project's scale: as the lines do. Their
/// numbers at two scales say which place stays where it is.
fn sizes(model: &ProjectState, part: &str, lines: &Lines) -> Sizes {
    let mut sizes = Sizes {
        one_to: model.one_to(),
        around: [None; 3],
    };
    let mut other = model.clone();
    let half = ChangeSet::default().set_scale(model.scale() / 2.0);
    if other.apply(&half).is_err() {
        return sizes;
    }
    let there = traced::lines(&other, part);
    // The upper edge says it for the places along the body and for heights,
    // the side for widths. In the plane XY a coordinate is that of its axis.
    let across = usize::from(lines.axis == BaseAxis::X);
    for (line, axis, way) in [
        (&lines.top, index(lines.axis), 0),
        (&lines.top, 2, 1),
        (&lines.side, across, across),
    ] {
        let moved = there.iter().find(|one| one.feature == line.feature);
        sizes.around[axis] = moved.and_then(|moved| stays(line, moved, way));
    }
    sizes
}

/// The coordinate `way` that does not move as `line` turns to `half`, the same
/// line at half the scale. None for a line that does not follow the scale, or
/// not as a whole.
fn stays(line: &Line, half: &Line, way: usize) -> Option<f64> {
    let pairs = line.points.iter().zip(&half.points);
    let moves = pairs.clone().any(|(a, b)| (a[way] - b[way]).abs() > 1e-6);
    let mut still = pairs.map(|(a, b)| 2.0 * b[way] - a[way]);
    let first = still.next().filter(|_| moves)?;
    let first = (first * 1000.0).round() / 1000.0 + 0.0;
    still.all(|at| (at - first).abs() < 2e-3).then_some(first)
}

//! Lines the user traced on blueprints (F-700, F-101; Appendix A, 2.52):
//! `trace_line@1`, and how the rest of the app reads them.
//!
//! - **The points are the user's.** The window sends the places clicked on
//!   the image and works out nothing. Where they lie in the project follows
//!   from the blueprint here (AD-04), and only the user moves them: a model
//!   may not call `trace_line`, nor edit the sketch it writes.
//! - **A line is a sketch** with one curve, on the plane of its blueprint. It
//!   stays where it is when the blueprint is moved or goes. It keeps the
//!   image it was drawn over, so the license of the image goes with it
//!   (F-709), and which edge of the body it is (`traced`).
//! - **A line along the body never turns round**, so that at each place it
//!   says one height or width.
//! - **It follows the scale with its blueprint** (F-103). On one of the real
//!   thing the points hold its sizes, each divided by `scale`.

use acw_core::graph::{BasePlane, Traced, Way};
use acw_core::params::SCALE;
use acw_core::shape::P;
use acw_core::spline::Spline;
use acw_core::why::View;
use acw_core::{Blueprint, ChangeSet, ProjectState, Why, mirrored, rebuild, skeleton};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::add::{added, feature_in, record};
use crate::body::{Sizes, because};
use crate::edit::{edit_record, plain_name, position, to_graph};
use crate::envelope::Outcome;
use crate::error::ToolError;
use crate::policy::Context;
use crate::references::without_unused;
use crate::tools::trace_line::{LineMeasure, TraceLineInput};
use crate::traced_body::{Made, redraw, shapes};

/// The one curve of a traced line's sketch.
const CURVE: &str = "edge";
/// Straight steps that stand for one gap between two points of a line.
const STEPS: usize = 24;
/// How far a line may run back before it counts as turning round (mm). The
/// worker allows a little more.
const SLACK_MM: f64 = 0.005;
/// How far from the middle half an outline may start or end, or reach over
/// it, as a share of its width: a click is never quite on it.
pub(crate) const BESIDE: f64 = 0.1;

/// A line the user traced, as the model holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// Its sketch.
    pub feature: String,
    pub edge: Traced,
    /// The image it was drawn over.
    pub file: Option<String>,
    pub plane: BasePlane,
    pub offset_mm: f64,
    /// The places it runs through, in the frame of its plane.
    pub points: Vec<P>,
    /// Places all along it, close enough for the straight steps between them
    /// to stand for the curve.
    pub curve: Vec<P>,
    /// Whether a body runs along it or, for the front view, has its outline.
    pub followed: bool,
}

impl Line {
    /// Where a place on its plane lies in the part.
    pub fn place(&self, at: P) -> [f64; 3] {
        let [x, y, out] = skeleton::axes(self.plane);
        std::array::from_fn(|i| x[i] * at[0] + y[i] * at[1] + out[i] * self.offset_mm + 0.0)
    }

    /// The place of the line `along_mm` along a body whose edge to `side` it
    /// is, in the part. None for a side that is no axis of its plane.
    pub fn beside(&self, side: Way, along_mm: f64) -> Option<[f64; 3]> {
        let (_, ways) = plane(self.plane);
        let across = ways
            .into_iter()
            .position(|axis| axis == side.axis() as usize)?;
        let mut at = [along_mm; 2];
        at[across] = reach(&self.curve, 1 - across, along_mm);
        Some(self.place(at))
    }
}

/// How far across a line lies at `at` along its way.
pub(crate) fn reach(curve: &[P], way: usize, at: f64) -> f64 {
    let across = 1 - way;
    let next = curve.partition_point(|p| p[way] < at);
    if next == 0 {
        return curve[0][across];
    }
    let Some(b) = curve.get(next) else {
        return curve[curve.len() - 1][across];
    };
    let a = curve[next - 1];
    let share = (at - a[way]) / (b[way] - a[way]).max(1e-12);
    a[across] + (b[across] - a[across]) * share.clamp(0.0, 1.0)
}

/// The lines traced in `part`, in the order of its features. A suppressed one
/// is none, and a part that does not resolve has none. Nor has one that is the
/// mirror image of another: the lines there are its original's.
pub fn lines(model: &ProjectState, part: &str) -> Vec<Line> {
    if mirrored::original(model, part).is_some() {
        return Vec::new();
    }
    let features = crate::recovery::features_of(model, part);
    let mut traced = (features.iter())
        .filter(|f| f["type"] == "sketch" && f["suppressed"] != true)
        .filter_map(|f| Some((f, Traced::deserialize(f.get("traced")?).ok()?)))
        .peekable();
    if traced.peek().is_none() {
        return Vec::new();
    }
    let values = model.params().evaluate();
    let Ok(Some(build)) = rebuild::part_build(model, part, &values) else {
        return Vec::new();
    };
    let guides = features.iter().filter_map(|f| f["guides"].as_array());
    let guides: Vec<&str> = guides
        .flatten()
        .filter_map(|g| g["line"].as_str())
        .collect();
    let line = |(feature, edge): (&Value, Traced)| {
        let id = feature["id"].as_str()?;
        let made = feature_in(&build.request, id)?;
        let (points, curve) = drawn(made["entities"].as_array()?.first()?)?;
        Some(Line {
            feature: id.to_owned(),
            edge,
            file: feature["drawn_over"].as_str().map(str::to_owned),
            plane: BasePlane::deserialize(&made["on"]["plane"]).ok()?,
            offset_mm: made["on"]["offset_mm"].as_f64().unwrap_or_default(),
            points,
            curve,
            followed: guides.contains(&id),
        })
    };
    let mut lines: Vec<Line> = traced.filter_map(line).collect();
    let made = Made {
        features,
        request: &build.request,
    };
    for i in 0..lines.len() {
        // No guide says so for the front view, but the shape of the sections.
        if lines[i].edge == Traced::Front {
            lines[i].followed = shapes(&lines[i], &lines, made);
        }
    }
    lines
}

/// Refuses a model that would move the points of `feature`, a line the user
/// traced.
pub(crate) fn the_users_own(feature: &Value, ctx: &Context) -> Result<(), ToolError> {
    if feature.get("traced").is_none() || !ctx.actor.is_model() {
        return Ok(());
    }
    let id = feature["id"].as_str().unwrap_or_default();
    Err(ToolError::invalid(
        "id",
        format!("the user traced the line {id:?} on a blueprint; ask the user to move its points"),
    ))
}

/// The traced lines of `part` for the model's summary: which edge each is and
/// from where to where it runs, so that the assistant can say where a section
/// stands (F-307).
pub(crate) fn summary(model: &ProjectState, part: &str) -> Vec<(String, String)> {
    let lines = lines(model, part).into_iter().map(|line| {
        let spans = plane(line.plane)
            .1
            .into_iter()
            .enumerate()
            .map(|(i, axis)| {
                let (low, high) = span(&line.curve, i);
                let [low, high] = [low, high].map(crate::body::hundredth);
                format!("{} {low} to {high}", ["X", "Y", "Z"][axis])
            });
        let spans: Vec<String> = spans.collect();
        let edge = serde_json::to_value(line.edge).unwrap_or_default();
        let edge = edge.as_str().unwrap_or_default().replace('_', " ");
        (
            line.feature,
            format!("{edge} edge, {} mm", spans.join(", ")),
        )
    });
    lines.collect()
}

/// The places a curve of a rebuild request runs through, and places all along
/// it.
pub(crate) fn drawn(entity: &Value) -> Option<(Vec<P>, Vec<P>)> {
    if let Some(line) = entity.get("line") {
        let ends = ["from_mm", "to_mm"].map(|key| P::deserialize(&line[key]).ok());
        let ends = vec![ends[0]?, ends[1]?];
        return Some((ends.clone(), ends));
    }
    let spline = Spline::from_request(entity.get("spline")?)?;
    let pieces = spline.pieces();
    let last = pieces.last()?[3];
    let points = pieces.iter().map(|piece| piece[0]).chain([last]);
    Some((points.collect(), along(&pieces)))
}

/// Places all along the pieces of a curve.
fn along(pieces: &[[P; 4]]) -> Vec<P> {
    let at = |[a, b, c, d]: &[P; 4], step: usize| {
        let t = step as f64 / STEPS as f64;
        let s = 1.0 - t;
        let share = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
        [0, 1].map(|i| share[0] * a[i] + share[1] * b[i] + share[2] * c[i] + share[3] * d[i])
    };
    let steps = pieces
        .iter()
        .flat_map(|piece| (0..STEPS).map(move |step| at(piece, step)));
    steps.chain(pieces.last().map(|piece| piece[3])).collect()
}

/// How a line of `edge` is looked at.
fn view(edge: Traced) -> View {
    match edge {
        Traced::Top | Traced::Bottom => View::Side,
        Traced::Side | Traced::OtherSide => View::Top,
        Traced::Front => View::Front,
    }
}

/// What a view is called in a message.
fn named(view: View) -> &'static str {
    match view {
        View::Side => "a side view, on the plane XZ or YZ",
        View::Top => "a top view, on the plane XY",
        View::Front => "a front view, on the plane YZ or XZ",
    }
}

/// `trace_line@1`: a new line, or one drawn anew.
pub(crate) fn trace(
    input: &TraceLineInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let name = input.blueprint.as_str();
    let blueprint = model.blueprint(name).ok_or_else(|| {
        ToolError::invalid(
            "blueprint",
            format!("the project has no blueprint {name:?}"),
        )
    })?;
    let edge = Traced::from(input.edge);
    let run = points(input, edge, blueprint, model)?;
    let curve = through(run)?;

    let sizes = sizes_of(blueprint, model);
    let (plane, ways) = plane(blueprint.plane);
    let written = |at: &P| json!([sizes.at(ways[0], at[0]), sizes.at(ways[1], at[1])]);
    let mut entity = match &curve.points[..] {
        [from, to] => json!({ "line": { "from_mm": written(from), "to_mm": written(to) } }),
        points => {
            let points: Vec<Value> = points.iter().map(written).collect();
            let mut spline = json!({ "points_mm": points });
            for (key, deg) in ["start_angle_deg", "end_angle_deg"].iter().zip(curve.ways) {
                if let Some(deg) = deg {
                    spline[key] = json!(deg);
                }
            }
            json!({ "spline": spline })
        }
    };
    entity["id"] = json!(CURVE);
    let mut on = json!({ "plane": plane });
    if blueprint.offset_mm != 0.0 {
        on["offset_mm"] = json!(blueprint.offset_mm);
    }
    let fields = json!({
        "on": on, "entities": [entity], "drawn_over": blueprint.file, "traced": edge,
    });
    let change = put(input, ctx, model, fields)?;
    // A body along the line goes with it. What stands in the way of that lies
    // in the points.
    let change =
        redraw(change, model, input.part.as_str(), input.id.as_str()).map_err(|mut err| {
            err.field = Some("points_px".into());
            err
        })?;

    let mut outcome = Outcome::measured(&LineMeasure {
        edge: input.edge,
        point_count: curve.points.len(),
        span_mm: [0, 1].map(|i| {
            let (low, high) = span(&curve.all, i);
            [low, high].map(crate::body::hundredth)
        }),
    });
    outcome.change = serde_json::to_value(without_unused(change, model)).ok();
    outcome.affected = vec![input.part.as_str().to_owned()];
    Ok(outcome)
}

/// The least and the greatest coordinate `i` of `points`.
pub(crate) fn span(points: &[P], i: usize) -> (f64, f64) {
    points
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), at| {
            (low.min(at[i]), high.max(at[i]))
        })
}

/// Its name, and the axes of the part that the two of its frame are.
fn plane(plane: BasePlane) -> (&'static str, [usize; 2]) {
    match plane {
        BasePlane::Xy => ("XY", [0, 1]),
        BasePlane::Xz => ("XZ", [0, 2]),
        BasePlane::Yz => ("YZ", [1, 2]),
    }
}

/// How the points on `blueprint` are written: those on one as large as the
/// real thing follow the scale, round the point it is placed by.
fn sizes_of(blueprint: &Blueprint, model: &ProjectState) -> Sizes {
    let mut around = [None; 3];
    // A parameter of the user's own that has the name is another number.
    if blueprint.full_size && model.params().source(SCALE).is_none() {
        for (axis, at) in plane(blueprint.plane).1.into_iter().zip(blueprint.at_mm) {
            around[axis] = Some(at);
        }
    }
    Sizes {
        one_to: model.one_to(),
        around,
    }
}

/// The points of a line in the frame of its plane, in the order they follow
/// each other.
struct Run {
    points: Vec<P>,
    /// The axis of the frame the line runs along; none for half an outline.
    along: Option<usize>,
}

/// The clicked points as a line of `edge` takes them.
fn points(
    input: &TraceLineInput,
    edge: Traced,
    blueprint: &Blueprint,
    model: &ProjectState,
) -> Result<Run, ToolError> {
    let pixels = model
        .reference(&blueprint.file)
        .and_then(|file| file.pixels);
    let [wide, high] = pixels.unwrap_or_default().map(f64::from);
    let sheet = blueprint.sheet(model.scale());
    let [x, y, _] = skeleton::axes(blueprint.plane);
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let mut points = Vec::new();
    for (i, &[px, py]) in input.points_px.iter().enumerate() {
        if !(0.0..=wide).contains(&px) || !(0.0..=high).contains(&py) {
            return Err(ToolError::invalid(
                format!("points_px[{i}]"),
                "the point does not lie on the image",
            ));
        }
        let at = sheet.place([px, py]);
        points.push([dot(at, x), dot(at, y)].map(|mm| (mm * 1000.0).round() / 1000.0 + 0.0));
    }

    let needs = view(edge);
    let flat = blueprint.plane == BasePlane::Xy;
    // The way the body runs, as the lines say that are there already.
    let others = lines(model, input.part.as_str());
    let others = others
        .iter()
        .filter(|line| line.feature != input.id.as_str());
    let body = others
        .filter(|line| view(line.edge) == View::Side)
        .map(|line| line.plane)
        .next();
    let turned = body.is_some_and(|side| match needs {
        View::Side => side != blueprint.plane,
        View::Front => side == blueprint.plane,
        View::Top => false,
    });
    if flat != (needs == View::Top) || turned {
        let which = if turned && !flat {
            " square to the other lines of this part"
        } else {
            ""
        };
        return Err(because(
            "edge",
            Why::OtherView { needs },
            format!("this edge is traced on {}{which}", named(needs)),
        ));
    }
    let along = match (needs, body) {
        (View::Front, _) => None,
        (View::Side, _) => Some(0),
        (View::Top, Some(side)) => Some(usize::from(side == BasePlane::Yz)),
        // On a top view alone the longer way is along the body.
        (View::Top, None) => {
            let [across, up] = [0, 1].map(|i| {
                let (low, high) = span(&points, i);
                high - low
            });
            Some(usize::from(up > across))
        }
    };
    if let Some(along) = along {
        points.sort_by(|a, b| a[along].total_cmp(&b[along]));
    } else if points[0][1] < points[points.len() - 1][1] {
        // Clicked from the bottom up.
        points.reverse();
    }
    Ok(Run { points, along })
}

/// A line through its points.
struct Curve {
    points: Vec<P>,
    /// The way it runs at its first and its last point, in degrees, where the
    /// points alone would send it another.
    ways: [Option<f64>; 2],
    /// Places all along it.
    all: Vec<P>,
}

/// The smooth line through the points. At a blunt end it stands upright where
/// it would swing out past the end otherwise.
fn through(run: Run) -> Result<Curve, ToolError> {
    let Run { points, along: way } = run;
    let last = points.len() - 1;
    let Some(way) = way else {
        return half(points);
    };
    let turns = |first: usize| {
        let (first, second) = (first + 1, first + 2);
        because(
            "points_px",
            Why::TurnsRound { first, second },
            format!(
                "the line turns round between its points {first} and {second}, counted along the \
                 body; it runs along the body without turning round, so move one of them, \
                 leave one out, or set another between them"
            ),
        )
    };
    if let Some(i) = (0..last).find(|&i| points[i + 1][way] - points[i][way] < SLACK_MM) {
        return Err(turns(i));
    }
    if last == 1 {
        return Ok(Curve {
            all: points.clone(),
            ways: [None; 2],
            points,
        });
    }
    // Upright: towards the next point at the start, and as from the one before
    // at the end.
    let upright = |from: P, to: P| {
        let up = to[1 - way] > from[1 - way];
        match (way, up) {
            (0, true) => 90.0,
            (0, false) => 270.0,
            (_, true) => 0.0,
            (_, false) => 180.0,
        }
    };
    let mut ways = [None; 2];
    loop {
        let pieces = Spline::open(&points, ways.map(|deg| deg.map(direction))).pieces();
        let back = pieces.iter().position(|piece| {
            let all = along(std::slice::from_ref(piece));
            let mut furthest = f64::NEG_INFINITY;
            all.iter().any(|at| {
                furthest = furthest.max(at[way]);
                at[way] < furthest - SLACK_MM
            })
        });
        match back {
            None => {
                let all = along(&pieces);
                return Ok(Curve { points, ways, all });
            }
            Some(0) if ways[0].is_none() => ways[0] = Some(upright(points[0], points[1])),
            Some(i) if i + 1 == last && ways[1].is_none() => {
                ways[1] = Some(upright(points[last - 1], points[last]));
            }
            Some(i) => return Err(turns(i)),
        }
    }
}

/// The unit way at `deg` degrees, for whole quarter turns.
fn direction(deg: f64) -> P {
    match deg as i32 {
        0 => [1.0, 0.0],
        90 => [0.0, 1.0],
        180 => [-1.0, 0.0],
        _ => [0.0, -1.0],
    }
}

/// Half an outline in the front view: from the middle of the top round one
/// side to the bottom, level where it meets the middle.
fn half(points: Vec<P>) -> Result<Curve, ToolError> {
    let (low, high) = span(&points, 0);
    let side = if high >= -low { 1.0 } else { -1.0 };
    let wide = high.max(-low);
    let last = points.len() - 1;
    let beside = |at: P| at[0].abs() <= BESIDE * wide;
    if wide <= 0.0 || !beside(points[0]) || points.iter().any(|at| at[0] * side < -BESIDE * wide) {
        return Err(because(
            "points_px",
            Why::NotFromTheMiddle,
            "half an outline starts in the middle of the top (Y 0, or X 0 for a body along Y), \
             runs down one side and ends in the middle of the bottom",
        ));
    }
    let (out, back) = if side > 0.0 {
        (0.0, 180.0)
    } else {
        (180.0, 0.0)
    };
    let ways = [Some(out), beside(points[last]).then_some(back)];
    let all = along(&Spline::open(&points, ways.map(|deg| deg.map(direction))).pieces());
    Ok(Curve { points, ways, all })
}

/// The change that writes the sketch of the line: a new one, or the one of
/// that name with other points.
fn put(
    input: &TraceLineInput,
    ctx: &Context,
    model: &ProjectState,
    fields: Value,
) -> Result<ChangeSet, ToolError> {
    let (part, id) = (input.part.as_str(), input.id.as_str());
    let features = crate::recovery::features_of(model, part);
    let mut fields = fields;
    let Some(at) = position(features, id) else {
        fields["part"] = json!(part);
        fields["id"] = json!(id);
        fields["intent"] = json!(input.intent);
        return Ok(added("sketch", &fields, ctx, model)?.change);
    };
    if features[at].get("traced").is_none() {
        return Err(ToolError::invalid(
            "id",
            format!("part {part:?} has a feature {id:?} already, and it is no traced line"),
        ));
    }
    let mut graph = model.part(part).cloned().unwrap_or_default();
    let feature = &mut graph["features"][at];
    for (key, value) in fields.as_object().into_iter().flatten() {
        feature[plain_name(key)] = to_graph(key, value);
    }
    Ok(ChangeSet::default().set_part(part, graph).add_intent(
        &edit_record(model, part, id),
        record(part, id, input.intent.as_str(), ctx),
    ))
}

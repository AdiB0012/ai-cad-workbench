//! `add_body_over@1`: a smooth body over a model the user brought in (F-704,
//! F-101; Appendix A, 2.48).
//!
//! The model is a reference and stays one. The geometry worker looks at it once
//! and gives smooth outlines at even steps along it (`query`, `sections`); a
//! model made for pictures, with loose skins, gaps and wings, still gives some.
//! From them the core writes ordinary features: a sketch for each, a smooth
//! loft through them and a shell. So every rule for features holds for the
//! body, and it stays when the import goes.
//!
//! - **The numbers are the tool's.** The caller names the model and maybe a
//!   wall. How far apart the sections stand and what is too fine to follow come
//!   from the model's size (AD-04).
//! - **The license goes with the body.** Each section's sketch keeps the file
//!   it was drawn over (Appendix B, 4.3, `drawn_over`), so the warning on an
//!   export and the entry in `references.lock` stay after the import is
//!   deleted, whatever is made of the sketches later (F-709).
//! - **It follows the scale with the model** (F-103). Over a model as large as
//!   the real thing the sketches hold the sizes of the real thing, each
//!   divided by `scale`. The wall is a size of its own and stays.

use acw_core::params::SCALE;
use acw_core::{ChangeSet, Dimension, ProjectState, Why};
use serde_json::{Map, Value, json};

use crate::add::{MAIN, added};
use crate::edit::to_graph;
use crate::envelope::{FeatureAt, Outcome};
use crate::error::{ErrorCode, ToolError};
use crate::geometry::Gate;
use crate::policy::Context;
use crate::tools::add_body_over::{AddBodyOverInput, Opening};
use crate::types::BaseAxis;

/// How many steps a body without `every_mm` has from end to end, and how far
/// apart its sections stand at least.
const STEPS: f64 = 20.0;
const LEAST_STEP_MM: f64 = 2.0;
/// The most sections of a body. The kernel takes longer for each, and one that
/// needs more is two bodies.
const MOST_SECTIONS: usize = 40;
/// The fewest: a smooth loft takes three.
const FEWEST_SECTIONS: usize = 3;
/// The shortest body.
const LEAST_LENGTH_MM: f64 = 1.0;
/// The smallest detail a body follows without `detail_mm`, and the smallest one
/// it can, as shares of the model's larger side square to the axis.
const DETAIL: f64 = 1.0 / 30.0;
const FINEST_DETAIL: f64 = 1.0 / 45.0;
/// A place the body is thinner than two walls has no room for a hollow, so what
/// is left has this many walls at least.
const WALLS: f64 = 3.0;

/// What the worker is asked for: the call with every number filled in.
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    axis: BaseAxis,
    from_mm: f64,
    to_mm: f64,
    /// Whether an end lies where the model has something to follow.
    loose: [bool; 2],
    every_mm: f64,
    detail_mm: f64,
    wall_mm: Option<f64>,
}

/// The sections as the worker found them.
struct Sections {
    at_mm: Vec<f64>,
    points_mm: Vec<Value>,
    off_mm: f64,
    most_off_mm: f64,
    most_off_at_mm: f64,
}

fn invalid(field: &str, message: impl Into<String>) -> ToolError {
    ToolError::invalid(field, message)
}

/// [`invalid`], with the reason as the window words it (NF-19).
fn because(field: &str, why: Why, message: impl Into<String>) -> ToolError {
    let mut err = invalid(field, message);
    err.why = Some(why);
    err
}

fn between(least: f64, most: f64) -> Why {
    Why::OutOfRange {
        least: hundredth(least).to_string(),
        most: hundredth(most).to_string(),
    }
}

fn index(axis: BaseAxis) -> usize {
    match axis {
        BaseAxis::X => 0,
        BaseAxis::Y => 1,
        BaseAxis::Z => 2,
    }
}

fn letter(axis: BaseAxis) -> &'static str {
    ["X", "Y", "Z"][index(axis)]
}

/// `mm` to the hundredth, without a minus zero.
fn hundredth(mm: f64) -> f64 {
    (mm * 100.0).round() / 100.0 + 0.0
}

/// `add_body_over@1`.
pub(crate) fn add(
    gate: &mut Gate,
    model: &ProjectState,
    ctx: &Context,
    input: &AddBodyOverInput,
) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    let file = reference(model, input)?;
    let wall_mm = wall(model, input)?;
    let bbox = bbox_of(gate, model, part, input.over.as_str())?;
    let asked = asked(input, bbox, wall_mm)?;
    let found = sections(gate, model, input, &asked)?;
    write(model, ctx, input, &file, &asked, &found)
}

/// The file of the import the call names, which has to be in the part and in
/// use.
fn reference(model: &ProjectState, input: &AddBodyOverInput) -> Result<String, ToolError> {
    let (part, over) = (input.part.as_str(), input.over.as_str());
    let graph = model
        .part(part)
        .ok_or_else(|| invalid("part", format!("there is no part {part:?}")))?;
    let features = graph["features"].as_array();
    let named = features.into_iter().flatten().find(|f| f["id"] == over);
    let import = named.filter(|f| f["type"] == "import").ok_or_else(|| {
        invalid(
            "over",
            format!("part {part:?} has no imported model {over:?}; the user brings one in"),
        )
    })?;
    if import["suppressed"] == true {
        return Err(invalid(
            "over",
            format!("{over:?} is suppressed, so there is nothing to lay a body over"),
        ));
    }
    Ok(import["file"].as_str().unwrap_or_default().to_owned())
}

/// The wall's number, where there is a wall. An expression that does not
/// resolve is refused here, before the worker looks at the model.
fn wall(model: &ProjectState, input: &AddBodyOverInput) -> Result<Option<f64>, ToolError> {
    let Some(wall) = &input.wall_mm else {
        return Ok(None);
    };
    let source = to_graph("wall_mm", &json!(wall));
    let values = model.params().evaluate();
    let wall_mm = values
        .resolve(source.as_str().unwrap_or_default(), Dimension::LENGTH)
        .map_err(|err| ToolError::invalid_value("wall_mm", &err))?;
    if wall_mm <= 0.0 {
        let value = wall_mm.to_string();
        return Err(because(
            "wall_mm",
            Why::NotAboveZero { value },
            format!("a wall is thicker than 0 mm, not {wall_mm} mm"),
        ));
    }
    Ok(Some(wall_mm))
}

/// The box round the imported model where it stands in the part: its lowest
/// and its highest corner.
fn bbox_of(
    gate: &mut Gate,
    model: &ProjectState,
    part: &str,
    over: &str,
) -> Result<[[f64; 3]; 2], ToolError> {
    let result = gate.rebuilt(model, part)?.unwrap_or_default();
    let bbox = &result["standard_parts"][over]["bbox_mm"];
    let corner = |key: &str| crate::geometry::point(&bbox[key]);
    match (corner("min"), corner("max")) {
        (Some(low), Some(high)) => Ok([low, high]),
        _ => Err(unreadable("bbox_mm")),
    }
}

/// An answer the core cannot read breaks the protocol, which the tool layer
/// reports as a crashed worker.
fn unreadable(what: &str) -> ToolError {
    ToolError::new(
        ErrorCode::WorkerCrashed,
        format!("the geometry worker's answer to {what:?} is unreadable"),
    )
}

/// Every number of the call, from the model's size where the call gives none.
fn asked(
    input: &AddBodyOverInput,
    [low, high]: [[f64; 3]; 2],
    wall_mm: Option<f64>,
) -> Result<Asked, ToolError> {
    let size = [0, 1, 2].map(|i| high[i] - low[i]);
    // With a flat underside the longest side that lies flat.
    let ways = [BaseAxis::X, BaseAxis::Y, BaseAxis::Z];
    let ways = &ways[..if input.flat_at_mm.is_some() { 2 } else { 3 }];
    let axis = input.along.unwrap_or_else(|| {
        let longest = |a: &BaseAxis, b: &BaseAxis| size[index(*b)] > size[index(*a)] + 1e-6;
        let mut best = ways[0];
        for way in &ways[1..] {
            if longest(&best, way) {
                best = *way;
            }
        }
        best
    });
    let (i, name) = (index(axis), letter(axis));
    let (first, last) = (low[i], high[i]);
    let (from_mm, to_mm) = (input.from_mm.unwrap_or(first), input.to_mm.unwrap_or(last));
    let reaches = || {
        format!(
            "the model reaches from {} to {} mm along {name}",
            hundredth(first),
            hundredth(last)
        )
    };
    // A hundredth more, since the box is given in rounded numbers.
    for (field, at) in [("from_mm", from_mm), ("to_mm", to_mm)] {
        if at < first - 0.01 || at > last + 0.01 {
            return Err(because(field, between(first, last), reaches()));
        }
    }
    let length = to_mm - from_mm;
    let every_mm = input
        .every_mm
        .unwrap_or_else(|| (length / STEPS).max(LEAST_STEP_MM));
    if length < LEAST_LENGTH_MM {
        // The end that can still move, and how far.
        let (field, why) = if input.to_mm.is_some() && from_mm + LEAST_LENGTH_MM <= last {
            ("to_mm", between(from_mm + LEAST_LENGTH_MM, last))
        } else if input.from_mm.is_some() && to_mm - LEAST_LENGTH_MM >= first {
            ("from_mm", between(first, to_mm - LEAST_LENGTH_MM))
        } else {
            let at = hundredth(first).to_string();
            let detail = LEAST_LENGTH_MM.to_string();
            let along = name.into();
            ("over", Why::NothingThere { along, at, detail })
        };
        return Err(because(
            field,
            why,
            format!(
                "a body is {LEAST_LENGTH_MM} mm long at least, and this one has no length; {}",
                reaches()
            ),
        ));
    }
    // Lower, the sides would go on straight down where the model has none, and
    // the body would stand taller than it.
    if let Some(level) = input.flat_at_mm
        && (level < low[2] - 0.01 || level > high[2] + 0.01)
    {
        let [least, most] = [low[2], high[2]].map(hundredth);
        return Err(because(
            "flat_at_mm",
            between(least, most),
            format!("the model reaches from {least} to {most} mm along Z"),
        ));
    }
    let count = (length / every_mm).round() as usize + 1;
    if count > MOST_SECTIONS {
        let least = (length / (MOST_SECTIONS - 1) as f64 * 10.0).ceil() / 10.0;
        return Err(because(
            "every_mm",
            between(least, length),
            format!(
                "a body has at most {MOST_SECTIONS} sections, and this one would have {count}: \
                 give {least} mm or more, or make it two bodies"
            ),
        ));
    }
    let widest = (0..3)
        .filter(|j| *j != i)
        .map(|j| size[j])
        .fold(0.0, f64::max);
    let detail_mm = input.detail_mm.unwrap_or_else(|| {
        let least = WALLS * wall_mm.unwrap_or_default();
        hundredth((widest * DETAIL).max(least).max(0.1))
    });
    let finest = widest * FINEST_DETAIL;
    if detail_mm < finest {
        let least = (finest * 10.0).ceil() / 10.0;
        return Err(because(
            "detail_mm",
            between(least, widest),
            format!("for a model this wide the smallest detail is {least} mm"),
        ));
    }
    Ok(Asked {
        axis,
        from_mm,
        to_mm,
        loose: [input.from_mm.is_none(), input.to_mm.is_none()],
        every_mm,
        detail_mm,
        wall_mm,
    })
}

/// Asks the worker for the sections of the model.
fn sections(
    gate: &mut Gate,
    model: &ProjectState,
    input: &AddBodyOverInput,
    asked: &Asked,
) -> Result<Sections, ToolError> {
    let mut what = json!({
        "what": "sections",
        "feature": input.over,
        "axis": letter(asked.axis).to_lowercase(),
        "from_mm": asked.from_mm,
        "to_mm": asked.to_mm,
        "loose": asked.loose,
        "every_mm": asked.every_mm,
        "detail_mm": asked.detail_mm,
        "undercuts": input.undercuts.unwrap_or(false),
        "mirrored": input.mirrored.unwrap_or(true),
    });
    if let Some(at) = input.flat_at_mm {
        what["above_mm"] = json!(at);
    }
    if let Some(wall) = asked.wall_mm {
        what["wall_mm"] = json!(wall);
    }
    let answer = gate.query(model, input.part.as_str(), what)?;
    let found = &answer["sections"];
    if let Some(why) = found["none"].as_str() {
        return Err(none(why, found["at_mm"].as_f64(), input, asked));
    }
    let read = || {
        let numbers = found["at_mm"].as_array()?.iter().map(Value::as_f64);
        let at_mm = numbers.collect::<Option<Vec<f64>>>()?;
        let points_mm = found["points_mm"].as_array()?.clone();
        let off = |key: &str| found["off"][key].as_f64();
        let fits = at_mm.len() == points_mm.len() && at_mm.len() >= FEWEST_SECTIONS;
        fits.then_some(Sections {
            at_mm,
            points_mm,
            off_mm: off("usual_mm")?,
            most_off_mm: off("most_mm")?,
            most_off_at_mm: off("at_mm")?,
        })
    };
    read().ok_or_else(|| unreadable("sections"))
}

/// Why there is no body, and what helps.
fn none(why: &str, at_mm: Option<f64>, input: &AddBodyOverInput, asked: &Asked) -> ToolError {
    let (along, at) = (letter(asked.axis), at_mm.unwrap_or_default());
    let detail = asked.detail_mm;
    let flat = input.flat_at_mm;
    if why == "hangs" {
        let level = flat.unwrap_or_default();
        return because(
            "flat_at_mm",
            Why::NoUnderside {
                along: along.into(),
                at: at.to_string(),
                level: level.to_string(),
            },
            format!(
                "at {along} {at} mm the model stays above Z {level} mm, so there is no flat \
                 underside there; give a higher flat_at_mm, or leave undercuts out to go \
                 straight down"
            ),
        );
    }
    if let ("tight", Some(wall)) = (why, asked.wall_mm) {
        return because(
            "detail_mm",
            Why::TooTight {
                along: along.into(),
                at: at.to_string(),
                wall: wall.to_string(),
                detail: detail.to_string(),
            },
            format!(
                "at {along} {at} mm the body bends too tightly for a wall of {wall} mm; give a \
                 detail_mm above {detail} mm, a thinner wall or, for a body that is open below, \
                 flat_at_mm"
            ),
        );
    }
    let above = flat.map_or_else(String::new, |level| format!(" above Z {level} mm"));
    because(
        "over",
        Why::NothingThere {
            along: along.into(),
            at: at.to_string(),
            detail: detail.to_string(),
        },
        format!(
            "at {along} {at} mm the model has nothing{above} on its middle that is {detail} mm \
             thick; start or end the body where it does (from_mm, to_mm), or give a smaller \
             detail_mm"
        ),
    )
}

/// The change that writes the body's features, and what the call reports.
fn write(
    model: &ProjectState,
    ctx: &Context,
    input: &AddBodyOverInput,
    file: &str,
    asked: &Asked,
    found: &Sections,
) -> Result<Outcome, ToolError> {
    let (part, id) = (input.part.as_str(), input.id.as_str());
    let body = body_for(model, part, id);
    let sizes = Sizes::of(model, input);
    let mut building = Building {
        input,
        ctx,
        body: &body,
        after: model.clone(),
        change: ChangeSet::default(),
    };
    let mut profiles = Vec::new();
    for (n, (at_mm, points)) in found.at_mm.iter().zip(&found.points_mm).enumerate() {
        let sketch = format!("{id}_{}", n + 1);
        let mut section = section(input, asked.axis, *at_mm, points, &sizes);
        section["drawn_over"] = json!(file);
        building.put("sketch", &sketch, section)?;
        profiles.push(sketch);
    }
    building.put(
        "loft",
        id,
        json!({ "profiles": profiles, "operation": "new" }),
    )?;
    if let Some(wall_mm) = &input.wall_mm {
        let default = match input.flat_at_mm {
            Some(_) => Opening::Under,
            None => Opening::End,
        };
        let open = input
            .open
            .as_ref()
            .map_or(vec![default], |open| open.0.clone());
        let faces: Vec<Value> = open
            .iter()
            .map(|opening| match opening {
                Opening::Start => format!("{id}.start"),
                Opening::End => format!("{id}.end"),
                Opening::Under => format!("{id}.side[under]"),
            })
            .map(|face| json!({ "face": face }))
            .collect();
        building.put(
            "shell",
            &format!("{id}_hollow"),
            json!({ "open": faces, "thickness_mm": wall_mm, "direction": "inward" }),
        )?;
    }
    let change = building.change;
    let count = found.at_mm.len();
    let (first, last) = (found.at_mm[0], found.at_mm[count - 1]);
    let measured = json!({
        "body": body,
        "section_count": count,
        "along": asked.axis,
        "from_mm": first,
        "to_mm": last,
        "every_mm": hundredth((last - first) / (count - 1) as f64),
        "left_out_mm": hundredth((asked.to_mm - asked.from_mm - (last - first)).max(0.0)),
        "detail_mm": asked.detail_mm,
        "off_mm": found.off_mm,
        "most_off_mm": found.most_off_mm,
        "most_off_at_mm": found.most_off_at_mm,
    });
    let mut outcome = Outcome::measured(&measured);
    outcome.change = serde_json::to_value(&change).ok();
    outcome.affected = vec![part.to_owned()];
    outcome.measure_from = Some(FeatureAt {
        part: part.to_owned(),
        feature: id.to_owned(),
        whole_part: true,
        faces_only: false,
    });
    Ok(outcome)
}

/// The name of the new body: `main`, or the feature's own where the part has
/// made that already, also by a feature that is suppressed now.
fn body_for(model: &ProjectState, part: &str, id: &str) -> String {
    let features = model
        .part(part)
        .and_then(|graph| graph["features"].as_array());
    let taken = features.into_iter().flatten().any(|feature| {
        feature["operation"] == "new" && feature["body"].as_str().unwrap_or(MAIN) == MAIN
    });
    if taken { id } else { MAIN }.to_owned()
}

/// How the coordinates of a body over a model are written.
struct Sizes {
    /// How many times larger the real thing is, for a model that the scale
    /// makes smaller; none for one that has its size already.
    one_to: Option<f64>,
    /// The point of the part the model shrinks toward.
    around: [f64; 3],
}

impl Sizes {
    fn of(model: &ProjectState, input: &AddBodyOverInput) -> Self {
        // A parameter of the user's own that has the name is another number.
        let built_in = model.params().source(SCALE).is_none();
        let around = built_in
            .then(|| shrinks_toward(model, input.part.as_str(), input.over.as_str()))
            .flatten();
        Self {
            // Without the point, the body could not stay on the model.
            one_to: around.map(|_| model.one_to()),
            around: around.unwrap_or_default(),
        }
    }

    /// The same for coordinates along the axes turned round.
    fn against(&self) -> Self {
        Self {
            one_to: self.one_to,
            around: self.around.map(|mm| -mm + 0.0),
        }
    }

    /// The coordinate `mm` along the part's axis `axis`: the number itself,
    /// or what it is on the real thing divided by the project's scale.
    fn at(&self, axis: usize, mm: f64) -> Value {
        let Some(one_to) = self.one_to else {
            return json!(mm);
        };
        let around = self.around[axis];
        let real = ((mm - around) * one_to * 1000.0).round() / 1000.0 + 0.0;
        match (real == 0.0, around) {
            (true, _) => json!(around),
            (false, 0.0) => json!({ "expr": format!("{real} mm / scale") }),
            (false, _) => {
                let sign = if around < 0.0 { '-' } else { '+' };
                json!({ "expr": format!("{real} mm / scale {sign} {} mm", around.abs()) })
            }
        }
    }
}

/// Where in `part` the import `over` keeps its place as the project's scale
/// changes its size: the point it is placed at. None for a file that the
/// scale leaves alone, and for one that stands on a face of the part, whose
/// place only the kernel knows.
fn shrinks_toward(model: &ProjectState, part: &str, over: &str) -> Option<[f64; 3]> {
    let named = |features: &Value| {
        let features = features.as_array()?;
        features.iter().find(|f| f["id"] == over).cloned()
    };
    if named(&model.part(part)?["features"])?["full_size"] != true {
        return None;
    }
    let values = model.params().evaluate();
    let build = acw_core::rebuild::part_build(model, part, &values).ok()??;
    let import = named(&build.request["features"])?;
    let plane = serde_json::from_value(import["on"]["plane"].clone()).ok()?;
    let [x, y, out] = acw_core::skeleton::axes(plane);
    let off = import["on"]["offset_mm"].as_f64()? + import["offset_mm"].as_f64()?;
    let [u, v] = [0, 1].map(|i| import["at_mm"][i].as_f64().unwrap_or_default());
    Some(std::array::from_fn(|i| {
        u * x[i] + v * y[i] + off * out[i] + 0.0
    }))
}

/// A section's sketch. The worker gives its points in the frame of the base
/// plane square to the axis, and Y runs against the normal of its plane.
fn section(
    input: &AddBodyOverInput,
    axis: BaseAxis,
    at_mm: f64,
    points: &Value,
    sizes: &Sizes,
) -> Value {
    let (plane, across, against) = match axis {
        BaseAxis::X => ("YZ", [1, 2], false),
        BaseAxis::Y => ("XZ", [0, 2], true),
        BaseAxis::Z => ("XY", [0, 1], false),
    };
    let offset = if against {
        sizes.against().at(index(axis), -at_mm + 0.0)
    } else {
        sizes.at(index(axis), at_mm)
    };
    let on = json!({ "plane": plane, "offset_mm": offset });
    let points: Vec<Value> = points
        .as_array()
        .into_iter()
        .flatten()
        .map(|point| {
            let along = across.iter().enumerate();
            let sized = along.map(|(i, axis)| {
                let mm = point[i].as_f64();
                mm.map_or(Value::Null, |mm| sizes.at(*axis, mm))
            });
            sized.collect()
        })
        .collect();
    let entities = match (input.flat_at_mm, points.first(), points.last()) {
        (Some(_), Some(first), Some(last)) => json!([
            { "id": "skin", "spline": { "points_mm": points } },
            { "id": "under", "line": { "from_mm": last, "to_mm": first } },
        ]),
        _ => json!([{ "id": "skin", "spline": { "points_mm": points, "closed": true } }]),
    };
    json!({ "on": on, "entities": entities })
}

/// The change a call builds, feature by feature.
struct Building<'a> {
    input: &'a AddBodyOverInput,
    ctx: &'a Context,
    body: &'a str,
    /// The model with every feature so far.
    after: ProjectState,
    change: ChangeSet,
}

impl Building<'_> {
    /// Adds a feature with an add tool's fields.
    fn put(&mut self, kind: &str, id: &str, fields: Value) -> Result<(), ToolError> {
        let mut all: Map<String, Value> = fields.as_object().cloned().unwrap_or_default();
        all.insert("part".into(), json!(self.input.part));
        all.insert("id".into(), json!(id));
        all.insert("intent".into(), json!(self.input.intent));
        if self.body != MAIN {
            all.insert("body".into(), json!(self.body));
        }
        let change = added(kind, &all, self.ctx, &self.after)?.change;
        self.after
            .apply(&change)
            .map_err(crate::core_executor::from_core)?;
        self.change = std::mem::take(&mut self.change).then(&change);
        Ok(())
    }
}

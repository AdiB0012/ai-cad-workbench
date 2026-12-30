//! What the tools share that build a body out of sections of their own
//! (`add_body_over@1`, `add_traced_body@1`; F-101): a sketch for each
//! section, a loft through them and a shell, all of them ordinary features.

use acw_core::{ChangeSet, Dimension, ProjectState, Why};
use serde_json::{Map, Value, json};

use crate::add::{MAIN, added};
use crate::edit::to_graph;
use crate::error::ToolError;
use crate::policy::Context;
use crate::tools::add_body_over::Opening;
use crate::types::{BaseAxis, PositiveLength};

/// [`ToolError::invalid`], with the reason as the window words it (NF-19).
pub(crate) fn because(field: &str, why: Why, message: impl Into<String>) -> ToolError {
    let mut err = ToolError::invalid(field, message);
    err.why = Some(why);
    err
}

pub(crate) fn between(least: f64, most: f64) -> Why {
    Why::OutOfRange {
        least: hundredth(least).to_string(),
        most: hundredth(most).to_string(),
    }
}

pub(crate) fn index(axis: BaseAxis) -> usize {
    match axis {
        BaseAxis::X => 0,
        BaseAxis::Y => 1,
        BaseAxis::Z => 2,
    }
}

pub(crate) fn letter(axis: BaseAxis) -> &'static str {
    ["X", "Y", "Z"][index(axis)]
}

/// `mm` to the hundredth, without a minus zero.
pub(crate) fn hundredth(mm: f64) -> f64 {
    (mm * 100.0).round() / 100.0 + 0.0
}

/// The wall's number, where there is a wall. An expression that does not
/// resolve is refused here, before the worker looks at anything.
pub(crate) fn wall(
    model: &ProjectState,
    wall_mm: Option<&PositiveLength>,
) -> Result<Option<f64>, ToolError> {
    let Some(wall) = wall_mm else {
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

/// The name of the new body: `main`, or the feature's own where the part has
/// made that already, also by a feature that is suppressed now.
pub(crate) fn body_for(model: &ProjectState, part: &str, id: &str) -> String {
    let features = model
        .part(part)
        .and_then(|graph| graph["features"].as_array());
    let taken = features.into_iter().flatten().any(|feature| {
        feature["operation"] == "new" && feature["body"].as_str().unwrap_or(MAIN) == MAIN
    });
    if taken { id } else { MAIN }.to_owned()
}

/// How coordinates are written that follow the project's scale (F-103): as the
/// size of the real thing, divided by `scale`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Sizes {
    /// How many times larger the real thing is.
    pub(crate) one_to: f64,
    /// For each axis the place that stays where it is as the scale changes.
    /// None for an axis along which nothing follows the scale.
    pub(crate) around: [Option<f64>; 3],
}

impl Sizes {
    /// The coordinate `mm` along `axis`: the number itself, or what it is on
    /// the real thing divided by the project's scale.
    pub(crate) fn at(&self, axis: usize, mm: f64) -> Value {
        let Some(around) = self.around[axis] else {
            return json!(mm);
        };
        let real = ((mm - around) * self.one_to * 1000.0).round() / 1000.0 + 0.0;
        match (real == 0.0, around) {
            (true, _) => json!(around),
            (false, 0.0) => json!({ "expr": format!("{real} mm / scale") }),
            (false, _) => {
                let sign = if around < 0.0 { '-' } else { '+' };
                json!({ "expr": format!("{real} mm / scale {sign} {} mm", around.abs()) })
            }
        }
    }

    /// The offset of a section that stands at `at_mm` along `axis`, from the
    /// base plane square to it. The plane XZ faces against Y.
    pub(crate) fn offset(&self, axis: BaseAxis, at_mm: f64) -> Value {
        if axis != BaseAxis::Y {
            return self.at(index(axis), at_mm);
        }
        let turned = Self {
            one_to: self.one_to,
            around: self.around.map(|mm| mm.map(|mm| -mm + 0.0)),
        };
        turned.at(index(axis), -at_mm + 0.0)
    }
}

/// The base plane a section of a body along `axis` stands on, and the two axes
/// of its frame.
pub(crate) fn across(axis: BaseAxis) -> (&'static str, [usize; 2]) {
    match axis {
        BaseAxis::X => ("YZ", [1, 2]),
        BaseAxis::Y => ("XZ", [0, 2]),
        BaseAxis::Z => ("XY", [0, 1]),
    }
}

/// The change a call builds, feature by feature.
pub(crate) struct Building<'a> {
    part: &'a str,
    intent: &'a str,
    ctx: &'a Context,
    /// The body its features make.
    pub(crate) body: String,
    /// The model with every feature so far.
    after: ProjectState,
    pub(crate) change: ChangeSet,
}

impl<'a> Building<'a> {
    pub(crate) fn new(
        model: &ProjectState,
        ctx: &'a Context,
        (part, id, intent): (&'a str, &str, &'a str),
    ) -> Self {
        Self {
            part,
            intent,
            ctx,
            body: body_for(model, part, id),
            after: model.clone(),
            change: ChangeSet::default(),
        }
    }

    /// Adds a feature with an add tool's fields.
    pub(crate) fn put(&mut self, kind: &str, id: &str, fields: Value) -> Result<(), ToolError> {
        let mut all: Map<String, Value> = fields.as_object().cloned().unwrap_or_default();
        all.insert("part".into(), json!(self.part));
        all.insert("id".into(), json!(id));
        all.insert("intent".into(), json!(self.intent));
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

    /// The feature `hollow`: the loft `id` with an even wall, open at `open`.
    pub(crate) fn hollow(
        &mut self,
        id: &str,
        hollow: &str,
        wall_mm: &PositiveLength,
        open: &[Opening],
    ) -> Result<(), ToolError> {
        let face = |opening: &Opening| {
            json!({ "face": match opening {
                Opening::Start => format!("{id}.start"),
                Opening::End => format!("{id}.end"),
                Opening::Under => format!("{id}.side[under]"),
            } })
        };
        let faces: Vec<Value> = open.iter().map(face).collect();
        self.put(
            "shell",
            hollow,
            json!({ "open": faces, "thickness_mm": wall_mm, "direction": "inward" }),
        )
    }
}

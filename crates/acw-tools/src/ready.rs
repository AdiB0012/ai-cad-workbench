//! Ready-made parts to start from (ACW-150): a motor mount, a servo mount,
//! a bearing block, a wheel, a tyre, a battery tray, an electronics box and
//! a body post, and for a suspension (ACW-243) a wishbone, two uprights, a
//! rocker and a housing for a differential.
//!
//! Each is a file in `data/ready/` with a short form and the calls that make
//! the part ([`recipe`]). `add_ready_part@1` fills the form in ([`fill`])
//! and runs those calls on a copy of the model, through the same executor
//! that runs them for the user or the assistant. Their changes come back as
//! one, so the whole part is one preview, one rebuild and one undo step
//! (F-105), and nothing makes geometry beside the tools (rule 1).
//!
//! - **What it makes is an ordinary part.** Each size of the form is a
//!   parameter named after the part, such as `servo_mount_wall`, each
//!   feature has a reason, and nothing in the project says that the part
//!   came from here.
//! - **The numbers come from the data.** A component's sizes are those the
//!   project holds of it, else the library's, a bearing's and a screw's are
//!   the standard's, and a clearance is the fit table's (AD-04).
//! - **The form keeps the part printable.** Its bounds are part of the file,
//!   and a test builds and checks every part over all of them, for PLA and
//!   PETG on the P1S.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use acw_core::{ChangeSet, Dimension, ProjectState, Why, display};
use acw_rules::component::Component;
use serde_json::{Value, json};

use crate::core_executor::{from_core, invalid};
use crate::envelope::{Outcome, Warning};
use crate::error::ToolError;
use crate::policy::Context;
use crate::registry::{Entry, Executor};
use crate::spec::Risk;
use crate::tools;
use crate::tools::add_ready_part::{AddReadyPartInput, MadePart, ReadyPartMeasure, ReadyValue};
use crate::tools::find_ready_parts::{FindReadyPartsInput, ReadyField, ReadyPart, ReadyPartList};

pub(crate) mod again;
pub mod fill;
pub mod recipe;

use fill::{Form, Making, Misfits, Origin, Parameter};
use recipe::Recipe;

/// The files, in the order the gallery shows them.
const FILES: [(&str, &str); 13] = [
    (
        "motor_mount",
        include_str!("../data/ready/motor_mount.toml"),
    ),
    (
        "servo_mount",
        include_str!("../data/ready/servo_mount.toml"),
    ),
    (
        "bearing_block",
        include_str!("../data/ready/bearing_block.toml"),
    ),
    ("wheel", include_str!("../data/ready/wheel.toml")),
    ("tyre", include_str!("../data/ready/tyre.toml")),
    ("wishbone", include_str!("../data/ready/wishbone.toml")),
    (
        "front_upright",
        include_str!("../data/ready/front_upright.toml"),
    ),
    (
        "rear_upright",
        include_str!("../data/ready/rear_upright.toml"),
    ),
    ("rocker", include_str!("../data/ready/rocker.toml")),
    (
        "differential_housing",
        include_str!("../data/ready/differential_housing.toml"),
    ),
    (
        "battery_tray",
        include_str!("../data/ready/battery_tray.toml"),
    ),
    (
        "electronics_box",
        include_str!("../data/ready/electronics_box.toml"),
    ),
    ("body_post", include_str!("../data/ready/body_post.toml")),
];

/// Every ready-made part. A file that does not read is left out, and a test
/// says so before a release does.
pub fn recipes() -> &'static [Recipe] {
    static ALL: OnceLock<Vec<Recipe>> = OnceLock::new();
    ALL.get_or_init(|| {
        FILES
            .iter()
            .filter_map(|(label, text)| Recipe::parse(label, text).ok())
            .collect()
    })
}

/// The ready-made part `id`.
pub fn recipe(id: &str) -> Option<&'static Recipe> {
    recipes().iter().find(|recipe| recipe.id == id)
}

fn named(id: &str) -> Result<&'static Recipe, ToolError> {
    recipe(id).ok_or_else(|| {
        let known: Vec<&str> = recipes().iter().map(|r| r.id.as_str()).collect();
        invalid(
            "ready_part",
            format!(
                "there is no ready-made {id:?}; there are {}",
                known.join(", ")
            ),
        )
    })
}

/// `add_ready_part@1`, with its calls run by `executor`.
pub fn add(
    input: &AddReadyPartInput,
    ctx: &Context,
    model: &ProjectState,
    executor: &dyn Executor,
) -> Result<Outcome, ToolError> {
    make(
        named(input.ready_part.as_str())?,
        input,
        ctx,
        model,
        executor,
    )
}

/// [`add`] from `recipe`.
pub fn make(
    recipe: &Recipe,
    input: &AddReadyPartInput,
    ctx: &Context,
    model: &ProjectState,
    executor: &dyn Executor,
) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    let name = input
        .name
        .as_ref()
        .map_or_else(|| display::from_id(part), |name| name.as_str().to_string());
    let making = Making {
        part,
        name: &name,
        language: input.language.unwrap_or_default(),
    };
    let library = executor.components();
    let refused = Misfits::Refused;
    let form = fill::fill(recipe, making, &input.values, refused, model, &library)?;
    free(&form, model)?;

    let mut made = Made::new(model, ctx, executor);
    for (tool, input) in calls(recipe, &form, input.name.as_ref().map(|name| name.as_str()))? {
        made.call(&tool, &input)?;
    }
    Ok(made.outcome(&form))
}

/// The calls that make the part `form` is for, in their order. `name` is
/// what the user calls it, where its id does not say so.
pub fn calls(
    recipe: &Recipe,
    form: &Form<'_, '_>,
    name: Option<&str>,
) -> Result<Vec<(String, Value)>, ToolError> {
    let mut create = json!({ "part": form.part_id() });
    if let Some(name) = name {
        create["name"] = json!(name);
    }
    let parameters = form.parameters.iter().map(|parameter| {
        json!({ "name": parameter.name, "value": parameter.value, "intent": parameter.why })
    });
    let mut calls = vec![("create_part".to_string(), create)];
    calls.extend(parameters.map(|set| ("set_parameter".to_string(), set)));
    for step in &recipe.steps {
        if form.holds(step.when.as_deref())? {
            let mut input = form.input(&step.input)?;
            if step.tool == "create_part"
                && let Some(part) = input["part"].as_str()
                && let Ok(words) = serde_json::from_value(step.input["name"].clone())
            {
                input["name"] = json!(form.name_of(part, &words)?);
            }
            calls.push((step.tool.clone(), input));
        }
    }
    Ok(calls)
}

/// Refuses a part whose parameters would take the names of others. Those
/// that a deleted part of the same kind left behind are taken over: nothing
/// uses them, and their reasons are the ones this part writes. Any other is
/// somebody's own.
fn free(form: &Form<'_, '_>, model: &ProjectState) -> Result<(), ToolError> {
    let left_behind = |parameter: &Parameter| {
        let names = model.params().dependents(&parameter.name);
        let own = |other: &String| form.parameters.iter().any(|p| p.name == *other);
        let reason = model.intent(&crate::parameter::intent_record(&parameter.name));
        reason.is_some_and(|reason| parameter.reasons.contains(&reason.text))
            && names.iter().all(own)
            && crate::core_executor::features_using(model, &names).is_empty()
            && crate::core_executor::layout_using(model, &names).is_empty()
    };
    let taken = form.parameters.iter().find(|parameter| {
        model.params().source(&parameter.name).is_some() && !left_behind(parameter)
    });
    match taken {
        Some(Parameter { name, .. }) => {
            let mut err = invalid(
                "part",
                format!("the project has a parameter {name:?} already; pick another id"),
            );
            err.why = Some(Why::Taken { name: name.clone() });
            Err(err)
        }
        None => Ok(()),
    }
}

/// The part as its calls make it, one after the other.
struct Made<'a> {
    before: &'a ProjectState,
    after: ProjectState,
    change: ChangeSet,
    ctx: &'a Context,
    executor: &'a dyn Executor,
    tools: Vec<Entry>,
    warnings: Vec<Warning>,
    affected: Vec<String>,
    lays: Option<String>,
    quotes_outside_text: bool,
}

impl<'a> Made<'a> {
    fn new(before: &'a ProjectState, ctx: &'a Context, executor: &'a dyn Executor) -> Self {
        Self {
            before,
            after: before.clone(),
            change: ChangeSet::default(),
            ctx,
            executor,
            tools: tools::entries(),
            warnings: Vec::new(),
            affected: Vec::new(),
            lays: None,
            quotes_outside_text: false,
        }
    }

    /// Runs one call on the part as it is so far.
    fn call(&mut self, tool: &str, input: &Value) -> Result<(), ToolError> {
        let entry = self
            .tools
            .iter()
            .find(|entry| entry.spec.name == tool)
            .ok_or_else(|| ToolError::denied(format!("there is no tool {tool:?}")))?;
        // F-209: a call that waits for the user's click may touch nothing
        // but what this one makes, such as the new part's target. The user's
        // word on the whole part is their word on it.
        let new = |part: &str| self.before.part(part).is_none() && self.after.part(part).is_some();
        if entry.spec.risk != Risk::Safe && !input["part"].as_str().is_some_and(new) {
            return Err(ToolError::denied(format!(
                "{tool} waits for the user's click on its own"
            )));
        }
        let call = entry.call(input)?;
        let outcome = self.executor.run(&call, self.ctx, &self.after)?;
        let change: ChangeSet = match outcome.change {
            Some(change) => serde_json::from_value(change)
                .map_err(|e| ToolError::denied(format!("{tool} gave no change: {e}")))?,
            None => ChangeSet::default(),
        };
        self.after.apply(&change).map_err(from_core)?;
        self.change = std::mem::take(&mut self.change).then(&change);
        // One word on the default fits for each part is enough (F-501).
        for warning in outcome.warnings {
            let said = |other: &Warning| other.code == warning.code && other.part == warning.part;
            if !self.warnings.iter().any(said) {
                self.warnings.push(warning);
            }
        }
        self.affected.extend(outcome.affected);
        self.lays = outcome.lays.or(self.lays.take());
        self.quotes_outside_text |= outcome.quotes_outside_text;
        Ok(())
    }

    fn outcome(self, form: &Form<'_, '_>) -> Outcome {
        let parts = self
            .after
            .part_ids()
            .filter(|part| self.before.part(part).is_none())
            .map(|part| MadePart {
                part: part.to_string(),
                features: features(&self.after, part),
            })
            .collect();
        let mut outcome = Outcome::measured(&ReadyPartMeasure {
            parts,
            values: form
                .fields
                .iter()
                .map(|field| (field.field.id.clone(), field.text.clone()))
                .collect(),
            parameters: form
                .parameters
                .iter()
                .map(|p| (p.name.clone(), p.value.clone()))
                .collect(),
            measure_first: form
                .fields
                .iter()
                .filter(|field| field.not_known && field.origin == Origin::Default)
                .map(|field| field.field.id.clone())
                .collect(),
        });
        outcome.change = serde_json::to_value(&self.change).ok();
        outcome.warnings = self.warnings;
        outcome.affected = self.affected;
        outcome.lays = self.lays;
        outcome.quotes_outside_text = self.quotes_outside_text;
        outcome
    }
}

/// The ids of the features of `part`, in their order.
fn features(model: &ProjectState, part: &str) -> Vec<String> {
    let features = model
        .part(part)
        .and_then(|graph| graph["features"].as_array());
    features
        .into_iter()
        .flatten()
        .filter_map(|feature| feature["id"].as_str().map(str::to_string))
        .collect()
}

/// `find_ready_parts@1`.
pub fn find(
    input: &FindReadyPartsInput,
    model: &ProjectState,
    library: &[Component],
) -> Result<Outcome, ToolError> {
    let Some(id) = &input.ready_part else {
        return Ok(Outcome::measured(&ReadyPartList {
            ready_parts: recipes()
                .iter()
                .map(|recipe| listed(recipe, Vec::new(), Vec::new()))
                .collect(),
        }));
    };
    let recipe = named(id.as_str())?;
    let form = form(recipe, &input.values, model, library)?;
    let fields = form
        .fields
        .iter()
        .map(|field| {
            let of = |dimension: Dimension| {
                let quantity = field.field.quantity();
                quantity.filter(|(is, _)| *is == dimension)
            };
            let (mm, deg) = (of(Dimension::LENGTH), of(Dimension::ANGLE));
            ReadyField {
                id: field.field.id.clone(),
                about: field.field.why.en.clone(),
                value: field.text.clone(),
                value_mm: mm.and(field.number),
                value_deg: deg.and(field.number),
                options: field.options.clone(),
                range_mm: mm.and(field.range),
                range_deg: deg.and(field.range),
                step_mm: mm.map(|(_, step)| step),
                step_deg: deg.map(|(_, step)| step),
                known: field.origin == Origin::Given,
                measure_first: field.not_known && field.origin == Origin::Default,
            }
        })
        .collect();
    Ok(Outcome::measured(&ReadyPartList {
        ready_parts: vec![listed(recipe, fields, makes(recipe, &form)?)],
    }))
}

fn listed(recipe: &Recipe, fields: Vec<ReadyField>, makes: Vec<MadePart>) -> ReadyPart {
    ReadyPart {
        id: recipe.id.clone(),
        about: recipe.about.clone(),
        fields,
        makes,
    }
}

/// The parts and the features the calls of `form` make.
fn makes(recipe: &Recipe, form: &Form<'_, '_>) -> Result<Vec<MadePart>, ToolError> {
    let mut parts: Vec<MadePart> = Vec::new();
    for (tool, input) in calls(recipe, form, None)? {
        let part = input["part"].as_str().unwrap_or_default();
        if tool == "create_part" {
            parts.push(MadePart {
                part: part.to_string(),
                features: Vec::new(),
            });
        }
        let made = parts.iter_mut().find(|made| made.part == part);
        if let (Some(made), Some(id)) = (made, input["id"].as_str()) {
            made.features.push(id.to_string());
        }
    }
    Ok(parts)
}

/// `recipe`'s form with `values` in it, before the part has an id of its
/// own: it goes by the recipe's. What the project gives and the part is not
/// made for stays in it, beside what the field takes.
pub fn form<'r>(
    recipe: &'r Recipe,
    values: &BTreeMap<String, ReadyValue>,
    model: &ProjectState,
    library: &[Component],
) -> Result<Form<'r, 'r>, ToolError> {
    let making = Making {
        part: &recipe.id,
        name: "",
        language: Default::default(),
    };
    fill::fill(recipe, making, values, Misfits::Shown, model, library)
}

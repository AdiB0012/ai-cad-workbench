//! A ready-made part made again for another component (F-405): a motor mount
//! whose motor gives way to a larger one gets a larger wall and a wider
//! opening, as if it had been made for that motor in the first place.
//!
//! A part keeps no word of where it came from, so its parameters say it
//! ([`super::fill::made_like`]), and the form's answers are read back from
//! them: what the form would not have given by itself, the user typed. Then
//! the part is made twice beside the project, once for the old component and
//! once for the new one, by the same calls that made it. **What differs
//! between the two is what follows; what the user changed since stays.**

use std::collections::{BTreeMap, BTreeSet};

use acw_core::{ChangeSet, ProjectState, display, mirrored};
use acw_rules::component::Component;
use serde_json::{Map, Value, json};

use super::fill::{self, Form, Making, Misfits, Origin, made_like};
use super::recipe::{Ask, Recipe};
use super::{Made, calls, recipes};
use crate::edit::position;
use crate::envelope::Warning;
use crate::error::ToolError;
use crate::policy::Context;
use crate::registry::Executor;
use crate::swap;
use crate::tools::add_ready_part::{Language, ReadyValue};
use crate::types;

type Values = BTreeMap<String, ReadyValue>;

/// How the project changes when its ready-made part is made for another
/// component.
pub(crate) struct Again {
    pub change: ChangeSet,
    /// The features the ready-made part made, as their part's id and their
    /// own: the form sized them.
    pub owns: BTreeSet<(String, String)>,
    pub warnings: Vec<Warning>,
}

/// Which part is made again: `feature` of `part` is the component that gave
/// way to another between `before` and `after`.
pub(crate) struct Swapped<'a> {
    pub before: &'a ProjectState,
    pub after: &'a ProjectState,
    pub part: &'a str,
    pub feature: &'a str,
    /// What the new one is called in the library.
    pub component: &'a str,
}

/// The part made again. None when it was not made from a ready-made one with
/// this component in it, and the reason as an error when the ready-made part
/// is not made for the new one.
pub(crate) fn again(
    of: &Swapped<'_>,
    ctx: &Context,
    executor: &dyn Executor,
) -> Option<Result<Again, String>> {
    let (recipe, field) = recipes()
        .iter()
        .filter(|recipe| made_like(of.before, of.part, recipe))
        .find_map(|recipe| Some((recipe, holds(recipe, of.feature)?)))?;
    let maker = Maker {
        of,
        recipe,
        field,
        name: named(of.before, of.part),
        library: library(of, executor),
        ctx,
        executor,
    };
    Some(maker.again().map_err(|err| err.message.clone()))
}

/// The field of `recipe` that says which component its feature `feature` is.
fn holds<'r>(recipe: &'r Recipe, feature: &str) -> Option<&'r str> {
    let step = recipe
        .steps
        .iter()
        .find(|step| step.tool == "add_component" && step.input["id"] == feature)?;
    let field = step.input["component"]
        .as_str()?
        .strip_prefix('{')?
        .strip_suffix('}')?;
    let asked = |of: &&super::recipe::Field| of.id == field;
    recipe.fields.iter().find(asked).map(|of| of.id.as_str())
}

/// The user's library, with the components of the project it lacks: those of
/// a project from another computer.
fn library(of: &Swapped<'_>, executor: &dyn Executor) -> Vec<Component> {
    let mut library = executor.components();
    for state in [of.before, of.after] {
        for (id, _) in state.components() {
            if library.iter().all(|spec| spec.id != id)
                && let Ok(Some(spec)) = crate::component::pinned(state, id)
            {
                library.push(spec);
            }
        }
    }
    library
}

/// What `part` is called.
fn named(state: &ProjectState, part: &str) -> String {
    let given = state.part(part).and_then(|graph| graph["name"].as_str());
    given.map_or_else(|| display::from_id(part), str::to_string)
}

struct Maker<'a> {
    of: &'a Swapped<'a>,
    recipe: &'static Recipe,
    /// The field that names the component.
    field: &'static str,
    name: String,
    library: Vec<Component>,
    ctx: &'a Context,
    executor: &'a dyn Executor,
}

/// The part as its form makes it, in a project of its own.
struct Copy {
    state: ProjectState,
    change: ChangeSet,
    /// The parameters it got, by their names.
    parameters: BTreeMap<String, String>,
}

impl Maker<'_> {
    fn again(&self) -> Result<Again, ToolError> {
        let of = self.of;
        let without = self.without(of.before)?;
        let was = self.answers(&without)?;
        let base = self.made(&without, &was)?;
        let mut warnings = Vec::new();
        let without = self.without(of.after)?;
        let is = self.for_the_new_one(&was, &without, &mut warnings)?;
        let theirs = self.made(&without, &is)?;
        let mut change = ChangeSet::default();
        self.parameters(&base, &theirs, &mut change, &mut warnings);
        let mut owns = BTreeSet::new();
        for part in self.parts() {
            let ids = |copy: &Copy| -> Vec<String> {
                let made = copy.state.part(&part);
                made.map(features)
                    .into_iter()
                    .flatten()
                    .filter_map(|feature| feature["id"].as_str().map(str::to_string))
                    .collect()
            };
            owns.extend(
                ids(&base)
                    .into_iter()
                    .chain(ids(&theirs))
                    .map(|id| (part.clone(), id)),
            );
            change = self.part(&part, &base, &theirs, change, &mut warnings);
        }
        Ok(Again {
            change,
            owns,
            warnings,
        })
    }

    /// The ids of the parts it makes, such as a box and its lid.
    fn parts(&self) -> Vec<String> {
        let own = [self.of.part.to_string()];
        let others = self.recipe.steps.iter().filter_map(|step| {
            let part = step.input["part"].as_str()?;
            (step.tool == "create_part").then(|| part.replace("{part}", self.of.part))
        });
        own.into_iter().chain(others).collect()
    }

    /// `state` as it would be had the part never been made.
    fn without(&self, state: &ProjectState) -> Result<ProjectState, ToolError> {
        let mut change = ChangeSet::default();
        for part in self.parts() {
            for image in mirrored::following(state, &part) {
                change = change.remove_part(image);
            }
            for piece in crate::split::of_the_split(state, &part) {
                change = change.remove_part(&piece);
            }
            if state.part(&part).is_some() {
                change = change.remove_part(&part);
            }
        }
        let fields = self.recipe.fields.iter().filter(|f| f.is_parameter());
        let sizes = self.recipe.sizes.iter().map(|size| &size.id);
        for id in fields.map(|field| &field.id).chain(sizes) {
            let name = format!("{}_{id}", self.of.part);
            if state.params().source(&name).is_some() {
                change = change.remove_parameter(&name);
            }
        }
        let mut without = state.clone();
        without
            .apply(&change)
            .map_err(crate::core_executor::from_core)?;
        Ok(without)
    }

    fn form(&self, model: &ProjectState, values: &Values) -> Result<Form<'static, '_>, ToolError> {
        let making = Making {
            part: self.of.part,
            name: &self.name,
            language: self.language(),
        };
        let misfits = Misfits::Refused;
        fill::fill(self.recipe, making, values, misfits, model, &self.library)
    }

    /// The language its reasons are written in.
    fn language(&self) -> Language {
        let german = self.recipe.fields.iter().any(|field| {
            let name = format!("{}_{}", self.of.part, field.id);
            let reason = self
                .of
                .before
                .intent(&crate::parameter::intent_record(&name));
            reason.is_some_and(|reason| reason.text == field.why.de && field.why.en != field.why.de)
        });
        if german { Language::De } else { Language::En }
    }

    /// The part made from `values` in `model`, which does not have it.
    fn made(&self, model: &ProjectState, values: &Values) -> Result<Copy, ToolError> {
        let form = self.form(model, values)?;
        let mut made = Made::new(model, self.ctx, self.executor);
        for (tool, input) in calls(self.recipe, &form, None)? {
            made.call(&tool, &input)?;
        }
        Ok(Copy {
            state: made.after,
            change: made.change,
            parameters: form
                .parameters
                .iter()
                .map(|parameter| (parameter.name.clone(), parameter.value.clone()))
                .collect(),
        })
    }

    /// What the user told the form when the part was made, as far as the
    /// part shows it: its lengths from its parameters, and of the words those
    /// that make the part look most like it is.
    fn answers(&self, without: &ProjectState) -> Result<Values, ToolError> {
        let was = self.component_was();
        let start = Values::from([(self.field.to_string(), ReadyValue::Word(was))]);
        let mut best = self.typed(without, start);
        let mut least = self.differs(without, &best)?;
        let words = self
            .recipe
            .fields
            .iter()
            .filter(|field| field.id != self.field && !field.is_parameter());
        for field in words {
            if least == 0 {
                break;
            }
            let Ok(form) = self.form(without, &best) else {
                break;
            };
            let filled = form
                .fields
                .iter()
                .find(|filled| filled.field.id == field.id);
            let options = filled.map(|filled| filled.options.clone());
            for option in options.into_iter().flatten() {
                let mut tried = best.clone();
                tried.insert(field.id.clone(), ReadyValue::Word(option));
                // The lengths may be the form's own with another word.
                tried.retain(|id, value| *id == self.field || matches!(value, ReadyValue::Word(_)));
                let tried = self.typed(without, tried);
                if let Ok(differs) = self.differs(without, &tried)
                    && differs < least
                {
                    (best, least) = (tried, differs);
                }
            }
        }
        Ok(best)
    }

    /// The component's id before.
    fn component_was(&self) -> String {
        let of = self.of;
        let features = of.before.part(of.part).map(features).unwrap_or_default();
        let index = position(features, of.feature);
        let id = index.and_then(|at| features[at]["component"].as_str());
        id.unwrap_or_default().to_string()
    }

    /// `values` with each length, angle and count the form would not give by
    /// itself, as the part's parameters have them. One the form does not take
    /// is an edit of the user's and no answer.
    fn typed(&self, without: &ProjectState, mut values: Values) -> Values {
        let mut refused: BTreeSet<&str> = BTreeSet::new();
        for _ in &self.recipe.fields {
            let Ok(form) = self.form(without, &values) else {
                return values;
            };
            let next = form.fields.iter().find_map(|filled| {
                let id = filled.field.id.as_str();
                if !filled.field.is_parameter() || refused.contains(id) || values.contains_key(id) {
                    return None;
                }
                let name = format!("{}_{id}", self.of.part);
                let source = self.of.before.params().source(&name)?;
                (source != filled.text).then(|| (id, source.to_string()))
            });
            let Some((id, source)) = next else {
                return values;
            };
            let value = match self.recipe.fields.iter().find(|field| field.id == id) {
                Some(field) if matches!(field.ask, Ask::Count { .. }) => ReadyValue::Word(source),
                _ => ReadyValue::Quantity(types::Value::Expr(source)),
            };
            values.insert(id.to_string(), value);
            if self.form(without, &values).is_err() {
                values.remove(id);
                let field = self.recipe.fields.iter().find(|field| field.id == id);
                refused.extend(field.map(|field| field.id.as_str()));
            }
        }
        values
    }

    /// In how many parameters and features the part differs from the one that
    /// `values` make.
    fn differs(&self, without: &ProjectState, values: &Values) -> Result<usize, ToolError> {
        let made = self.made(without, values)?;
        let params = self.of.before.params();
        let of_parameters = made
            .parameters
            .iter()
            .filter(|(name, value)| params.source(name) != Some(value.as_str()));
        let mut count = of_parameters.count();
        for part in self.parts() {
            let there = |state: &ProjectState| -> BTreeMap<String, Value> {
                let features = state.part(&part).map(features).unwrap_or_default();
                let by_id = features.iter().filter_map(|feature| {
                    Some((feature["id"].as_str()?.to_string(), plain(feature)))
                });
                by_id.collect()
            };
            let (made, real) = (there(&made.state), there(self.of.before));
            count += made
                .iter()
                .filter(|(id, one)| real.get(*id) != Some(one))
                .count();
            count += real.keys().filter(|id| !made.contains_key(*id)).count();
        }
        Ok(count)
    }

    /// The answers `was` for the new component. A length that the old one gave
    /// comes from the new one, also where the user had typed another: it was
    /// for the old one. Where nobody knows it of the new one it stays as it
    /// was, with a word to measure it. One of the user's that the form does
    /// not take any more goes back to what the form gives.
    fn for_the_new_one(
        &self,
        was: &Values,
        without: &ProjectState,
        warnings: &mut Vec<Warning>,
    ) -> Result<Values, ToolError> {
        let of = self.of;
        let old = self.without(of.before)?;
        let old = self.form(&old, was)?;
        let from_it = format!("{{{}.", self.field);
        let from_it = |given: &Option<String>| given.as_ref().is_some_and(|g| g.contains(&from_it));
        let mut values = was.clone();
        values.retain(|id, _| {
            let field = self.recipe.fields.iter().find(|field| field.id == *id);
            !field.is_some_and(|field| from_it(&field.given))
        });
        let component = ReadyValue::Word(of.component.to_string());
        values.insert(self.field.to_string(), component);
        self.fitting(without, &mut values, warnings)?;
        for filled in &old.fields {
            let field = filled.field;
            if !from_it(&field.given) {
                continue;
            }
            let form = self.form(without, &values)?;
            let now = form.fields.iter().find(|now| now.field.id == field.id);
            let Some(now) = now else { continue };
            let name = format!("{}_{}", of.part, field.id);
            let at = |code: &str| Warning::new(code).in_part(of.part).at_reference(&name);
            if now.not_known {
                let kept = match filled.field.is_parameter() {
                    true => ReadyValue::Quantity(types::Value::Expr(filled.text.clone())),
                    false => ReadyValue::Word(filled.text.clone()),
                };
                let mut tried = values.clone();
                tried.insert(field.id.clone(), kept);
                let keeps = self.form(without, &tried).is_ok();
                if keeps {
                    values = tried;
                }
                let has = if keeps { &filled.text } else { &now.text };
                warnings.push(at(swap::MEASURE).saying(format!(
                    "nobody knows what {name} is for {}: it is {has} until somebody measures it",
                    of.component
                )));
            } else if filled.origin == Origin::Typed && !filled.not_known && now.text != filled.text
            {
                warnings.push(at(swap::RESET).saying(format!(
                    "{name} was set to {} for the old one and is {} for {}",
                    filled.text, now.text, of.component
                )));
            }
        }
        Ok(values)
    }

    /// Takes out of `values` what the form does not take with the new
    /// component, the component aside.
    fn fitting(
        &self,
        without: &ProjectState,
        values: &mut Values,
        warnings: &mut Vec<Warning>,
    ) -> Result<(), ToolError> {
        loop {
            let err = match self.form(without, values) {
                Ok(_) => return Ok(()),
                Err(err) => err,
            };
            let field = err.field.as_deref().and_then(|f| f.strip_prefix("values."));
            let Some(field) = field.filter(|id| *id != self.field).map(str::to_string) else {
                return Err(err);
            };
            if values.remove(&field).is_none() {
                return Err(err);
            }
            let name = format!("{}_{field}", self.of.part);
            let had = self.of.before.params().source(&name).unwrap_or_default();
            warnings.push(
                Warning::new(swap::RESET)
                    .in_part(self.of.part)
                    .at_reference(&name)
                    .saying(format!(
                        "{name} was {had}, which {} has no room for: {}",
                        self.of.component, err.message
                    )),
            );
        }
    }

    /// The parameters as the new copy has them, but for those the user gave
    /// another value since.
    fn parameters(
        &self,
        base: &Copy,
        theirs: &Copy,
        change: &mut ChangeSet,
        warnings: &mut Vec<Warning>,
    ) {
        let ours = self.of.after.params();
        let names: BTreeSet<&String> = base
            .parameters
            .keys()
            .chain(theirs.parameters.keys())
            .collect();
        let mut next = std::mem::take(change);
        for name in names {
            let (was, is) = (base.parameters.get(name), theirs.parameters.get(name));
            let has = ours.source(name);
            if was == is || has == is.map(String::as_str) {
                continue;
            }
            match is {
                Some(_) if has.is_some() && has != was.map(String::as_str) => {
                    warnings.push(self.kept(name, None));
                }
                Some(value) => {
                    next = next.set_parameter(name, value);
                    let why = crate::parameter::intent_record(name);
                    if self.of.after.intent(&why).is_none()
                        && let Some(reason) = theirs.state.intent(&why)
                    {
                        next = next.add_intent(&why, reason.clone());
                    }
                }
                // The form has no use for it with the new one; the user's
                // features may.
                None => {
                    let used = crate::parameter::users(self.of.after, name);
                    let own = |feature: &String| {
                        let own = feature.split_once('/');
                        own.is_some_and(|(part, _)| self.parts().iter().any(|own| own == part))
                    };
                    if used.features.iter().all(own) && used.parameters.is_empty() {
                        next = next.remove_parameter(name);
                    }
                }
            }
        }
        *change = next;
    }

    /// The warning that something the user changed stays as it is.
    fn kept(&self, name: &str, feature: Option<&str>) -> Warning {
        let mut warning = Warning::new(swap::KEPT)
            .in_part(self.of.part)
            .at_reference(name)
            .saying(format!(
                "{name} was changed by hand since the part was made, so it stays as it is; look \
                 whether it suits {}",
                self.of.component
            ));
        warning.feature = feature.map(str::to_string);
        warning
    }

    /// `change` with the graph of `part` in it: what differs between the two
    /// copies, on the part as the user has it.
    fn part(
        &self,
        part: &str,
        base: &Copy,
        theirs: &Copy,
        change: ChangeSet,
        warnings: &mut Vec<Warning>,
    ) -> ChangeSet {
        let ours = self.of.after.part(part);
        let (graph, new) = match (base.state.part(part), ours, theirs.state.part(part)) {
            (None, None, Some(theirs)) => (theirs.clone(), true),
            (Some(base), Some(ours), Some(theirs)) => {
                let mut touched = Vec::new();
                let merged = merged(base, ours, theirs, &mut touched);
                warnings.extend(touched.iter().map(|id| self.kept(id, Some(id))));
                (merged, false)
            }
            // The user deleted it, or the new one needs none.
            _ => return change,
        };
        if !new && ours == Some(&graph) {
            return change;
        }
        let mut change = change;
        for feature in features(&graph) {
            let Some(why) = feature["intent"].as_str() else {
                continue;
            };
            if self.of.after.intent(why).is_none()
                && let Some(Some(reason)) = theirs.change.intents.get(why)
            {
                change = change.add_intent(why, reason.clone());
            }
        }
        change.set_part(part, graph)
    }
}

/// The features of a graph.
fn features(graph: &Value) -> &[Value] {
    graph["features"].as_array().map_or(&[], Vec::as_slice)
}

/// A feature without the record of its reason: two of the same kind have the
/// same reason in records of their own.
fn plain(feature: &Value) -> Value {
    let mut feature = feature.clone();
    if let Some(fields) = feature.as_object_mut() {
        fields.remove("intent");
    }
    feature
}

/// `ours` with what differs between `base` and `theirs`. What the user has
/// otherwise than `base` stays; `touched` gets the features where the new
/// copy wanted something else there.
fn merged(base: &Value, ours: &Value, theirs: &Value, touched: &mut Vec<String>) -> Value {
    let mut out = ours.as_object().cloned().unwrap_or_default();
    // The rest of the graph, such as the bodies.
    take(&mut out, base, theirs, &["features"]);
    let by_id = |graph: &Value, id: &Value| {
        let mut features = features(graph).iter();
        features.find(|feature| feature["id"] == *id).cloned()
    };
    let mut list: Vec<Value> = Vec::new();
    for own in features(ours) {
        let id = &own["id"];
        let named = id.as_str().unwrap_or_default().to_string();
        match (by_id(base, id), by_id(theirs, id)) {
            // The user's own.
            (None, None) => list.push(own.clone()),
            (None, Some(theirs)) => {
                if plain(&theirs) != plain(own) {
                    touched.push(named);
                }
                list.push(own.clone());
            }
            // The new one needs none.
            (Some(base), None) => {
                if plain(&base) != plain(own) {
                    touched.push(named);
                    list.push(own.clone());
                }
            }
            (Some(base), Some(theirs)) => {
                let mut fields = own.as_object().cloned().unwrap_or_default();
                if take(&mut fields, &base, &theirs, &["intent"]) {
                    touched.push(named);
                }
                list.push(Value::Object(fields));
            }
        }
    }
    let mut last: Option<Value> = None;
    for new in features(theirs) {
        let id = &new["id"];
        if by_id(base, id).is_none() && by_id(ours, id).is_none() {
            let after = last
                .as_ref()
                .and_then(|id| list.iter().position(|f| f["id"] == *id));
            list.insert(after.map_or(0, |at| at + 1), new.clone());
        }
        if list.iter().any(|feature| feature["id"] == *id) {
            last = Some(id.clone());
        }
    }
    out.insert("features".into(), json!(list));
    Value::Object(out)
}

/// Puts into `own` each field that differs between `base` and `theirs`, but
/// for `without`. A field the user changed stays, and the answer is whether
/// there was one.
fn take(own: &mut Map<String, Value>, base: &Value, theirs: &Value, without: &[&str]) -> bool {
    let empty = Map::new();
    let [base, theirs] = [base, theirs].map(|of| of.as_object().unwrap_or(&empty));
    let names: BTreeSet<&String> = base.keys().chain(theirs.keys()).collect();
    let mut stays = false;
    for name in names
        .into_iter()
        .filter(|name| !without.contains(&name.as_str()))
    {
        let (was, is) = (base.get(name), theirs.get(name));
        if was == is || own.get(name) == is {
            continue;
        }
        if own.get(name) != was {
            stays = true;
        } else if let Some(is) = is {
            own.insert(name.clone(), is.clone());
        } else {
            own.remove(name);
        }
    }
    stays
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(features: Value) -> Value {
        json!({ "part": "mount", "bodies": ["main"], "features": features })
    }

    /// F-405: what the new component changes goes in beside what the user
    /// changed, in the user's order, and what clashes stays the user's.
    #[test]
    fn both_changes_stand_beside_each_other() {
        let base = part(json!([
            { "id": "a", "intent": "1", "d": "1 mm", "h": "1 mm" },
            { "id": "b", "intent": "2", "d": "1 mm" },
            { "id": "gone", "intent": "3" },
            { "id": "taken_out", "intent": "4" },
        ]));
        let ours = part(json!([
            { "id": "b", "intent": "2", "d": "3 mm" },
            { "id": "a", "intent": "1", "d": "1 mm", "h": "2 mm" },
            { "id": "own", "intent": "5" },
            { "id": "gone", "intent": "3" },
        ]));
        let theirs = part(json!([
            { "id": "a", "intent": "9", "d": "4 mm", "h": "1 mm" },
            { "id": "new", "intent": "8" },
            { "id": "b", "intent": "7", "d": "2 mm" },
            { "id": "taken_out", "intent": "6" },
        ]));
        let mut touched = Vec::new();
        let merged = merged(&base, &ours, &theirs, &mut touched);
        assert_eq!(touched, ["b"]);
        assert_eq!(
            merged["features"],
            json!([
                { "id": "b", "intent": "2", "d": "3 mm" },
                { "id": "a", "intent": "1", "d": "4 mm", "h": "2 mm" },
                { "id": "new", "intent": "8" },
                { "id": "own", "intent": "5" },
            ])
        );
        assert_eq!(merged["bodies"], json!(["main"]));
    }
}

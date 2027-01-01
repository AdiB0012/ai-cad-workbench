//! Fills in a ready-made part's form: the values the user or the assistant
//! gave, what the library, the fit table or another part gives already, and
//! what the form starts with for the rest.
//!
//! Every length is held against its bounds here, before a single
//! feature is made. The tests build each part over the whole of these
//! bounds, so a form that is filled in makes a part that prints.

use std::collections::BTreeMap;

use acw_core::{ChangeSet, Dimension, Evaluation, ProjectState, Why, display, expr};
use acw_rules::component::{Category, Component, MountingHole};
use acw_rules::fit::{FitClass, FitTable};
use acw_rules::hole::{HoleKind, PinFit, hole, pin_hole_mm};
use acw_rules::standard::{self, Head};
use serde_json::{Value, json};

use super::recipe::{Ask, Bound, Field, Recipe, Words};
use crate::error::ToolError;
use crate::steering::{self, ForUpright};
use crate::tools::add_ready_part::{Language, ReadyValue};
use crate::types;

/// What a field holds that no parameter can: a word.
const NONE: &str = "none";

/// What the new part is called, and the words its reasons are written in.
#[derive(Debug, Clone, Copy)]
pub struct Making<'a> {
    pub part: &'a str,
    pub name: &'a str,
    pub language: Language,
}

/// Where a field's value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// The caller gave it.
    Typed,
    /// The library, the fit table or another part gives it.
    Given,
    /// The form starts with it.
    Default,
}

/// One field as it is filled in.
#[derive(Debug, Clone, PartialEq)]
pub struct Filled<'r> {
    pub field: &'r Field,
    /// The word, or the expression the parameter gets.
    pub text: String,
    pub origin: Origin,
    /// Something else could give this value, and does not know it: the
    /// user has to measure.
    pub not_known: bool,
    /// What a length comes to in mm or an angle in degrees, and its bounds.
    pub number: Option<f64>,
    pub range: Option<[f64; 2]>,
    /// The words any other field takes.
    pub options: Vec<String>,
}

/// A parameter the part is built with.
#[derive(Debug, Clone, PartialEq)]
pub struct Parameter {
    pub name: String,
    pub value: String,
    /// Its reason in the caller's language.
    pub why: String,
    /// The reason in each language: what another part of the same kind
    /// wrote.
    pub reasons: [String; 2],
}

/// What a name in braces stands for.
#[derive(Debug, Clone)]
enum Answer {
    /// A component of the library, or none.
    Component(Option<Box<Component>>),
    /// A part of the project, or none.
    Part(Option<String>),
    /// A steering of the project, or none.
    Steering(Option<Box<ForUpright>>),
    Word(String),
    Parameter(String),
}

/// What a form does with a value that something else gives and that the part
/// is not made for, such as the arm of a steering that ends inside the block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Misfits {
    /// The part cannot be made.
    Refused,
    /// The field shows it beside what it may be, so that the user sees which
    /// other answer makes room for it.
    Shown,
}

/// A form that is being filled in, field by field.
pub struct Form<'r, 'm> {
    recipe: &'r Recipe,
    making: Making<'m>,
    misfits: Misfits,
    /// The steering the part can be made for, where the caller names none and
    /// there are several.
    fits: Option<String>,
    answers: BTreeMap<String, Answer>,
    pub fields: Vec<Filled<'r>>,
    pub parameters: Vec<Parameter>,
    /// The model with the parameters so far, to work out expressions.
    model: ProjectState,
}

/// Fills in `recipe`'s form with `values`. A component the project places
/// already has the sizes the project holds of it, as the part will be drawn
/// with those (F-402). Every problem names its field.
pub fn fill<'r, 'm>(
    recipe: &'r Recipe,
    making: Making<'m>,
    values: &BTreeMap<String, ReadyValue>,
    misfits: Misfits,
    model: &ProjectState,
    library: &[Component],
) -> Result<Form<'r, 'm>, ToolError> {
    if let Some(unknown) = values
        .keys()
        .find(|id| recipe.fields.iter().all(|field| field.id != **id))
    {
        let fields: Vec<&str> = recipe.fields.iter().map(|f| f.id.as_str()).collect();
        return Err(refused(
            unknown,
            format!("{} asks for {}", recipe.id, fields.join(", ")),
        ));
    }
    let library = crate::component::in_project(library, model);
    let form = |misfits, fits| Form {
        recipe,
        making,
        misfits,
        fits,
        answers: BTreeMap::new(),
        fields: Vec::new(),
        parameters: Vec::new(),
        model: model.clone(),
    };
    let steered = |field: &&Field| matches!(field.ask, Ask::Steering { .. });
    let asked = recipe.fields.iter().find(steered);
    let steerings = match asked.filter(|field| !values.contains_key(&field.id)) {
        Some(_) => steering::for_uprights(model),
        None => Vec::new(),
    };
    let mut fits = None;
    if steerings.len() > 1 {
        // Whether one fits shows only with all the other answers.
        fits = steerings.into_iter().map(|one| one.name).find(|name| {
            let tried = form(Misfits::Refused, Some(name.clone()));
            tried.filled_in(values, &library).is_ok()
        });
    }
    form(misfits, fits).filled_in(values, &library)
}

/// The refusal of the value of `field`.
fn refused(field: &str, message: impl Into<String>) -> ToolError {
    ToolError::invalid(format!("values.{field}"), message)
}

/// The ready-made part's own file is wrong. A test reads and builds every
/// one, so a user never sees it.
fn broken(recipe: &Recipe, message: impl std::fmt::Display) -> ToolError {
    ToolError::denied(format!("the ready-made part {}: {message}", recipe.id))
}

impl Form<'_, '_> {
    /// The id of the part it is for.
    pub fn part_id(&self) -> &str {
        self.making.part
    }

    fn broken(&self, message: impl std::fmt::Display) -> ToolError {
        broken(self.recipe, message)
    }
}

impl<'r> Form<'r, '_> {
    /// The form with every field and every size.
    fn filled_in(
        mut self,
        values: &BTreeMap<String, ReadyValue>,
        library: &[Component],
    ) -> Result<Self, ToolError> {
        let recipe = self.recipe;
        for field in &recipe.fields {
            if field.spare.is_some() && self.holds(field.spare.as_deref())? {
                let asked = self.fields.len();
                self.ask(field, None, library)?;
                self.fields.truncate(asked);
            } else if self.holds(field.when.as_deref())? {
                self.ask(field, values.get(&field.id), library)?;
            }
        }
        for size in &recipe.sizes {
            if self.holds(size.when.as_deref())? {
                let value = settled(self.text(&size.value)?);
                self.keep(&size.id, value, &size.why)?;
            }
        }
        Ok(self)
    }

    /// Fills in one field.
    fn ask(
        &mut self,
        field: &'r Field,
        typed: Option<&ReadyValue>,
        library: &[Component],
    ) -> Result<(), ToolError> {
        match &field.ask {
            Ask::Component { of, sizes, default } => {
                self.component(field, typed, library, (of, sizes, default.as_deref()))
            }
            Ask::Part { made_from, sizes } => self.part(field, typed, (made_from, sizes)),
            Ask::Steering { angles } => self.steering(field, typed, angles),
            Ask::Choice { any, default } => self.choice(field, typed, any, default),
            Ask::Count { min, max, default } => {
                let any: Vec<String> = (*min..=*max).map(|count| count.to_string()).collect();
                let count = word(field, typed)?.unwrap_or_else(|| default.to_string());
                if !any.contains(&count) {
                    return Err(no_choice(&field.id, &count, &any));
                }
                self.keep(&field.id, count.clone(), &field.why)?;
                self.filled(field, typed_or_default(typed), count, any);
                Ok(())
            }
            Ask::Length { .. } => self.quantity(field, typed, Dimension::LENGTH),
            Ask::Angle { .. } => self.quantity(field, typed, Dimension::ANGLE),
        }
    }

    /// One of a few words: the caller's, the one something else gives, such
    /// as the bearings of a differential, or the one the form starts with.
    fn choice(
        &mut self,
        field: &'r Field,
        typed: Option<&ReadyValue>,
        any: &[String],
        default: &str,
    ) -> Result<(), ToolError> {
        let given = match &field.given {
            Some(text) => self.known(text)?,
            None => None,
        };
        let not_known = given.is_none() && self.unmeasured(field);
        let (word, origin) = match (word(field, typed)?, given) {
            (Some(word), _) => (word, Origin::Typed),
            (None, Some(given)) => (given, Origin::Given),
            (None, None) => (default.to_string(), Origin::Default),
        };
        if !any.contains(&word) {
            return Err(no_choice(&field.id, &word, any));
        }
        self.answers
            .insert(field.id.clone(), Answer::Word(word.clone()));
        self.filled(field, origin, word, any.to_vec());
        if let Some(filled) = self.fields.last_mut() {
            filled.not_known = not_known;
        }
        Ok(())
    }

    fn component(
        &mut self,
        field: &'r Field,
        typed: Option<&ReadyValue>,
        library: &[Component],
        (of, sizes, default): (&[String], &BTreeMap<String, [f64; 2]>, Option<&str>),
    ) -> Result<(), ToolError> {
        let kind = |category: Category| {
            let name = json!(category);
            of.iter().any(|wanted| name == *wanted)
        };
        let fits =
            |component: &Component| kind(component.category) && unfit(component, sizes).is_none();
        let mut options: Vec<String> = library
            .iter()
            .filter(|component| fits(component))
            .map(|component| component.id.clone())
            .collect();
        // The one it starts with may be gone from the user's library.
        let start = match default {
            Some(default) => options.iter().find(|id| *id == default).or(options.first()),
            None => None,
        };
        let id = match (word(field, typed)?, start) {
            (Some(id), _) => id,
            (None, Some(id)) => id.clone(),
            (None, None) if default.is_none() => NONE.to_string(),
            (None, None) => {
                return Err(refused(
                    &field.id,
                    "the component library has none that this part can hold; the user adds one there",
                ));
            }
        };
        let component = if default.is_none() && id == NONE {
            None
        } else {
            let Some(component) = library.iter().find(|c| c.id == id) else {
                return Err(refused(
                    &field.id,
                    format!(
                        "the library has no component {id:?}; it has {}",
                        options.join(", ")
                    ),
                ));
            };
            if !kind(component.category) {
                return Err(refused(
                    &field.id,
                    format!("{id:?} is of another kind; it takes {}", options.join(", ")),
                ));
            }
            if let Some(why) = unfit(component, sizes) {
                return Err(refused(&field.id, format!("{id:?} does not fit: {why}")));
            }
            Some(Box::new(component.clone()))
        };
        if default.is_none() {
            options.push(NONE.to_string());
        }
        self.answers
            .insert(field.id.clone(), Answer::Component(component));
        self.filled(field, typed_or_default(typed), id, options);
        Ok(())
    }

    /// A part of the project whose parameters say that it was made from the
    /// ready-made part `made_from`: the caller's, or the newest one. One
    /// whose `sizes` the new part is not made for is no choice.
    fn part(
        &mut self,
        field: &'r Field,
        typed: Option<&ReadyValue>,
        (made_from, sizes): (&str, &BTreeMap<String, [f64; 2]>),
    ) -> Result<(), ToolError> {
        let of = super::recipe(made_from).ok_or_else(|| self.broken(made_from))?;
        let made: Vec<String> = self
            .model
            .part_ids()
            .filter(|part| *part != self.making.part && made_like(&self.model, part, of))
            .map(str::to_string)
            .collect();
        let misfit = |part: &String| misfit(&self.model, part, sizes);
        let mut options: Vec<String> = made
            .iter()
            .filter(|part| misfit(part).is_none())
            .cloned()
            .collect();
        let part = match word(field, typed)? {
            Some(word) if word == NONE => None,
            Some(part) if options.contains(&part) => Some(part),
            Some(part) => {
                let why = made
                    .contains(&part)
                    .then(|| misfit(&part))
                    .flatten()
                    .unwrap_or_else(|| {
                        format!("it is no part made from the ready-made {made_from}")
                    });
                return Err(refused(
                    &field.id,
                    format!("{part:?} does not fit: {why}; use {NONE:?} without one"),
                ));
            }
            None => options
                .iter()
                .max_by_key(|part| made_at(&self.model, part))
                .cloned(),
        };
        options.push(NONE.to_string());
        let text = part.clone().unwrap_or_else(|| NONE.to_string());
        self.answers.insert(field.id.clone(), Answer::Part(part));
        self.filled(field, typed_or_default(typed), text, options);
        Ok(())
    }

    /// A steering of the project (F-412): the caller's, or the first by name
    /// that the part can be made for. Without one of those it is the first
    /// whose `angles` it can be drawn with, or the first there is, so that the
    /// user reads why it does not fit.
    fn steering(
        &mut self,
        field: &'r Field,
        typed: Option<&ReadyValue>,
        angles: &BTreeMap<String, [f64; 2]>,
    ) -> Result<(), ToolError> {
        let made = steering::for_uprights(&self.model);
        let values = self.model.params().evaluate();
        let mut options: Vec<String> = made.iter().map(|one| one.name.clone()).collect();
        options.push(NONE.to_string());
        let misfit = |one: &ForUpright| misfit_angle(one, &values, angles);
        let picked = match word(field, typed)? {
            Some(word) if word == NONE => None,
            Some(name) => match made.iter().find(|one| one.name == name) {
                Some(one) => Some(one),
                None => return Err(no_choice(&field.id, &name, &options)),
            },
            None => {
                let fits = self.fits.as_ref();
                let fits = made.iter().find(|one| Some(&one.name) == fits);
                fits.or_else(|| made.iter().find(|one| misfit(one).is_none()))
                    .or(made.first())
            }
        };
        if let Some(why) = picked.and_then(misfit)
            && (typed.is_some() || self.misfits == Misfits::Refused)
        {
            let mut err = refused(&field.id, why.0);
            err.why = Some(why.1);
            return Err(err);
        }
        let text = picked.map_or_else(|| NONE.to_string(), |one| one.name.clone());
        let picked = picked.cloned().map(Box::new);
        self.answers
            .insert(field.id.clone(), Answer::Steering(picked));
        self.filled(field, typed_or_default(typed), text, options);
        Ok(())
    }

    /// A length or an angle: the caller's, the one something else gives, or
    /// the one the form starts with. It becomes a parameter.
    fn quantity(
        &mut self,
        field: &'r Field,
        typed: Option<&ReadyValue>,
        dimension: Dimension,
    ) -> Result<(), ToolError> {
        let given = match &field.given {
            Some(text) => self.known(text)?.map(settled),
            None => None,
        };
        let unit = dimension.unit_symbol();
        let (text, origin) = match (typed, &given) {
            (Some(ReadyValue::Quantity(value)), _) => (written(value, dimension), Origin::Typed),
            // The schema of the values allows a word here too, and models
            // write "18 mm". It can only mean the expression.
            (Some(ReadyValue::Word(text)), _) => {
                let number: Option<f64> = text.trim().parse().ok().filter(|n: &f64| n.is_finite());
                let value = number.map_or_else(
                    || types::Value::Expr(text.trim().to_string()),
                    types::Value::Number,
                );
                (written(&value, dimension), Origin::Typed)
            }
            (None, Some(given)) => (given.clone(), Origin::Given),
            (None, None) => (self.start(field)?, Origin::Default),
        };
        let number = self
            .model
            .params()
            .evaluate()
            .resolve(&text, dimension)
            .map_err(|e| ToolError::invalid_value(format!("values.{}", field.id), &e))?;
        let [least, most] = self.range(field)?;
        // One that is worked out may miss its bound by rounding alone.
        let fits = (least - SLACK..=most + SLACK).contains(&number);
        if !fits && !(origin == Origin::Given && self.misfits == Misfits::Shown) {
            let [least, most, number] = [least, most, number].map(plain);
            let message = format!("it takes {least} {unit} to {most} {unit}, not {number} {unit}");
            let mut err = refused(&field.id, message);
            err.why = Some(if dimension == Dimension::ANGLE {
                Why::AngleOutOfRange { least, most }
            } else {
                Why::OutOfRange { least, most }
            });
            return Err(err);
        }
        self.keep(&field.id, text.clone(), &field.why)?;
        self.fields.push(Filled {
            field,
            text,
            origin,
            not_known: given.is_none() && self.unmeasured(field),
            number: Some(number),
            range: Some([least, most]),
            options: Vec::new(),
        });
        Ok(())
    }

    /// Whether the user has to measure `field`: nothing in the app knows it,
    /// or a component was picked that could give its value and does not know
    /// it. No component and no part give nothing to measure.
    fn unmeasured(&self, field: &Field) -> bool {
        field.measure
            || field.given.as_deref().is_some_and(|given| {
                self.answers.iter().any(|(id, answer)| {
                    matches!(answer, Answer::Component(Some(_)))
                        && given.contains(&format!("{{{id}."))
                })
            })
    }

    /// Keeps a field that holds a word.
    fn filled(&mut self, field: &'r Field, origin: Origin, text: String, options: Vec<String>) {
        self.fields.push(Filled {
            field,
            text,
            origin,
            not_known: false,
            number: None,
            range: None,
            options,
        });
    }

    /// Makes `value` the parameter `id` of the new part.
    fn keep(&mut self, id: &str, value: String, why: &Words) -> Result<(), ToolError> {
        let name = format!("{}_{id}", self.making.part);
        let change = ChangeSet::default().set_parameter(&name, &value);
        self.model
            .apply(&change)
            .map_err(|e| ToolError::invalid("part", e.to_string()))?;
        self.answers
            .insert(id.to_string(), Answer::Parameter(name.clone()));
        self.parameters.push(Parameter {
            name,
            value,
            why: self.says(why)?,
            reasons: [self.text(&why.en)?, self.text(&why.de)?],
        });
        Ok(())
    }

    /// What the form starts with for a length or an angle.
    fn start(&self, field: &Field) -> Result<String, ToolError> {
        let (_, _, default, dimension) = self.bounds(field)?;
        let start = self.bound(default, dimension)?;
        let [least, most] = self.range(field)?;
        let unit = dimension.unit_symbol();
        Ok(format!("{} {unit}", plain(start.clamp(least, most))))
    }

    /// The least and the most a length or an angle may be.
    fn range(&self, field: &Field) -> Result<[f64; 2], ToolError> {
        let (min, max, _, dimension) = self.bounds(field)?;
        let [mut least, most] = [self.bound(min, dimension)?, self.bound(max, dimension)?];
        if let Some(text) = &field.at_least
            && let Some(known) = self.known(text)?
        {
            least = least.max(self.number(&known, dimension)?);
        }
        if least <= most {
            return Ok([least, most]);
        }
        // What does not fit is said at the field that it came from.
        if self.misfits == Misfits::Shown {
            return Ok([least, least]);
        }
        let unit = dimension.unit_symbol();
        Err(refused(
            &field.id,
            format!(
                "nothing fits: it would take at least {} and at most {} {unit}",
                plain(least),
                plain(most)
            ),
        ))
    }

    /// The least and the most of `field` and what it starts with, as its file
    /// gives them, and what they are.
    fn bounds<'f>(
        &self,
        field: &'f Field,
    ) -> Result<(&'f Bound, &'f Bound, &'f Bound, Dimension), ToolError> {
        let (min, max, default, dimension) = match &field.ask {
            Ask::Length {
                min, max, default, ..
            } => (min, max, default, Dimension::LENGTH),
            Ask::Angle {
                min, max, default, ..
            } => (min, max, default, Dimension::ANGLE),
            _ => return Err(self.broken(format_args!("{} is no length and no angle", field.id))),
        };
        Ok((min, max, default, dimension))
    }

    /// A bound in mm or degrees. One that is worked out goes to the tenth.
    fn bound(&self, bound: &Bound, dimension: Dimension) -> Result<f64, ToolError> {
        match bound {
            Bound::Number(number) => Ok(*number),
            Bound::Expr(text) => {
                let number = self.number(text, dimension)?;
                Ok((number * 10.0).round() / 10.0)
            }
        }
    }

    fn number(&self, text: &str, dimension: Dimension) -> Result<f64, ToolError> {
        let text = self.text(text)?;
        self.model
            .params()
            .evaluate()
            .resolve(&text, dimension)
            .map_err(|e| self.broken(format_args!("{text}: {e}")))
    }

    /// Whether the condition `when` holds: `known {servo.pitch}`,
    /// `unknown {servo.pitch}`, `{tread} = grooved`, `{tread} != slick`,
    /// `{rows} > 0 mm` or `target`, when the project is made for a printer.
    /// Several are joined by `and`. No condition always holds.
    pub fn holds(&self, when: Option<&str>) -> Result<bool, ToolError> {
        for condition in when.into_iter().flat_map(|when| when.split(" and ")) {
            if !self.one_holds(condition)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn one_holds(&self, when: &str) -> Result<bool, ToolError> {
        if when == "target" {
            return Ok(self.model.default_target().is_some());
        }
        if let Some(text) = when.strip_prefix("known ") {
            return Ok(self.known(text)?.is_some());
        }
        if let Some(text) = when.strip_prefix("unknown ") {
            return Ok(self.known(text)?.is_none());
        }
        if let Some((left, right)) = when.split_once(" = ") {
            return Ok(self.text(left)? == right);
        }
        if let Some((left, right)) = when.split_once(" != ") {
            return Ok(self.text(left)? != right);
        }
        if let Some((left, right)) = when.split_once(" > ") {
            let [left, right] = [left, right].map(|side| self.number(side, Dimension::LENGTH));
            return Ok(left? > right?);
        }
        Err(self.broken(format_args!("{when:?} is no condition")))
    }

    /// `text` with everything in braces filled in, or `None` when a size it
    /// names is not known.
    fn known(&self, text: &str) -> Result<Option<String>, ToolError> {
        let mut out = String::new();
        let mut rest = text;
        while let Some((before, after)) = rest.split_once('{') {
            let (name, after) = after
                .split_once('}')
                .ok_or_else(|| self.broken(format_args!("{text:?} has an open brace")))?;
            out.push_str(before);
            match self.stands_for(name)? {
                Some(value) => out.push_str(&value),
                None => return Ok(None),
            }
            rest = after;
        }
        out.push_str(rest);
        Ok(Some(out))
    }

    /// `text` with everything in braces filled in.
    fn text(&self, text: &str) -> Result<String, ToolError> {
        self.known(text)?
            .ok_or_else(|| self.broken(format_args!("{text:?} names a size nobody knows")))
    }

    /// What `name` in braces stands for.
    fn stands_for(&self, name: &str) -> Result<Option<String>, ToolError> {
        let Some((of, size)) = name.split_once('.') else {
            return match (name, self.answers.get(name)) {
                ("part", _) => Ok(Some(self.making.part.to_string())),
                ("name", _) => Ok(Some(self.making.name.to_string())),
                (_, Some(Answer::Component(component))) => Ok(Some(
                    component
                        .as_ref()
                        .map_or_else(|| NONE.to_string(), |component| component.id.clone()),
                )),
                (_, Some(Answer::Part(part))) => {
                    Ok(Some(part.clone().unwrap_or_else(|| NONE.to_string())))
                }
                (_, Some(Answer::Steering(steering))) => Ok(Some(
                    steering
                        .as_ref()
                        .map_or_else(|| NONE.to_string(), |steering| steering.name.clone()),
                )),
                (_, Some(Answer::Word(text) | Answer::Parameter(text))) => Ok(Some(text.clone())),
                (_, None) => Err(self.broken(format_args!("{name:?} is no field and no size"))),
            };
        };
        let number = match (of, self.answers.get(of)) {
            ("fit", _) => return self.clearance(size).map(Some),
            (_, Some(Answer::Component(component))) => component
                .as_ref()
                .and_then(|component| component_size(component, size)),
            (_, Some(Answer::Word(word))) => Some(self.standard(word, size)?),
            (_, Some(Answer::Part(part))) => {
                return Ok(part.as_ref().map(|part| format!("{part}_{size}")));
            }
            // Without a steering nothing leans.
            (_, Some(Answer::Steering(steering))) => {
                let given = steering.as_ref().and_then(|steering| steering.size(size));
                let leans = steering::leans(size);
                return Ok(given.or(leans.then(|| "0 deg".to_string())));
            }
            // No field, so it is a standard part the recipe always uses, such
            // as `M3`.
            (_, None) => Some(self.standard(of, size)?),
            _ => return Err(self.broken(format_args!("{of:?} has no sizes"))),
        };
        Ok(number.map(|size| match size {
            Known::Mm(mm) => format!("{} mm", plain(mm)),
            Known::Word(word) => word,
        }))
    }

    /// The clearance on each side of the fit `class`, from the fit table of
    /// what the project is made for.
    fn clearance(&self, class: &str) -> Result<String, ToolError> {
        let class: FitClass = serde_json::from_value(json!(class)).map_err(|e| self.broken(e))?;
        Ok(format!(
            "{} mm",
            plain(self.fit_table()?.clearance_mm(class))
        ))
    }

    /// The size `name` of the standard part or the steel pin `of`: its own,
    /// or that of the hole that holds it, as the rules engine draws it for
    /// what the project is made for.
    fn standard(&self, of: &str, name: &str) -> Result<Known, ToolError> {
        let missing = || self.broken(format_args!("{of} has no {name}"));
        let mm = match name {
            "seat" | "opening" => {
                let parts = standard::builtin().map_err(|e| self.broken(e))?;
                let seat = hole(parts, HoleKind::BearingSeat, of, &self.fit_table()?)
                    .map_err(|e| self.broken(e))?;
                match name {
                    "seat" => seat.diameter_mm,
                    _ => seat.opening_d_mm.ok_or_else(missing)?,
                }
            }
            "pressed" | "turning" => {
                let pin: f64 = of.parse().map_err(|_| missing())?;
                let fit = match name {
                    "pressed" => PinFit::Pressed,
                    _ => PinFit::Turning,
                };
                pin_hole_mm(pin, fit, &self.fit_table()?)
            }
            _ => return standard_size(of, name).ok_or_else(missing),
        };
        Ok(Known::Mm(mm))
    }

    /// The fit table of what the project is made for.
    fn fit_table(&self) -> Result<FitTable, ToolError> {
        let name = self.model.default_target().ok_or_else(|| {
            ToolError::invalid(
                "part",
                "the project has no manufacturing target, and this part needs one for its fits: \
                 set the printer and the material first",
            )
        })?;
        let target = crate::target::pinned(&self.model, name)
            .map_err(|e| ToolError::invalid("part", e.to_string()))?;
        Ok(target.fit_table)
    }

    /// `words` in the caller's language, filled in.
    fn says(&self, words: &Words) -> Result<String, ToolError> {
        self.text(self.language(words))
    }

    fn language<'w>(&self, words: &'w Words) -> &'w str {
        match self.making.language {
            Language::En => &words.en,
            Language::De => &words.de,
        }
    }

    /// What another part that comes along is called, such as the lid of a
    /// box: `words`, whose `{name}` is cut where the whole would be too
    /// long, and with a number behind it once a part of the project is
    /// called so.
    pub fn name_of(&self, part: &str, words: &Words) -> Result<String, ToolError> {
        let words = self.language(words);
        let (before, after) = words.split_once("{name}").unwrap_or((words, ""));
        let mut name = String::new();
        for count in 1..=self.model.part_ids().count() + 1 {
            let number = match count {
                1 => String::new(),
                count => format!(" {count}"),
            };
            let around = [before, after, &number].map(|text| text.chars().count());
            let room = display::MAX_NAME_CHARS.saturating_sub(around.iter().sum());
            let cut: String = self.making.name.chars().take(room).collect();
            name = format!("{before}{}{after}{number}", cut.trim_end());
            if display::taken(&self.model, part, &name).is_none() {
                break;
            }
        }
        Ok(name)
    }

    /// The input of a step, filled in.
    pub fn input(&self, value: &Value) -> Result<Value, ToolError> {
        Ok(match value {
            Value::String(text) => match text.strip_prefix('=') {
                Some(expr) => json!({ "expr": self.text(expr.trim())? }),
                None => json!(self.text(text)?),
            },
            Value::Array(items) => items
                .iter()
                .map(|item| self.input(item))
                .collect::<Result<_, _>>()?,
            Value::Object(map) => match serde_json::from_value::<Words>(value.clone()) {
                Ok(words) => json!(self.says(&words)?),
                Err(_) => Value::Object(
                    map.iter()
                        .map(|(key, item)| Ok((key.clone(), self.input(item)?)))
                        .collect::<Result<_, ToolError>>()?,
                ),
            },
            other => other.clone(),
        })
    }
}

/// How far past a bound a length may be in mm, or an angle in degrees:
/// rounding, and nothing a printer shows.
const SLACK: f64 = 1e-6;

/// The word a caller gave for a field that takes one. A bearing may come as
/// the number 625.
fn word(field: &Field, typed: Option<&ReadyValue>) -> Result<Option<String>, ToolError> {
    match typed {
        None => Ok(None),
        Some(ReadyValue::Word(word)) => Ok(Some(word.clone())),
        Some(ReadyValue::Quantity(types::Value::Number(number))) => Ok(Some(plain(*number))),
        Some(ReadyValue::Quantity(_)) => Err(refused(
            &field.id,
            "it takes one of its words, not an expression",
        )),
    }
}

/// Where the value of a field that nothing else gives comes from.
fn typed_or_default(typed: Option<&ReadyValue>) -> Origin {
    match typed {
        Some(_) => Origin::Typed,
        None => Origin::Default,
    }
}

/// The refusal of `word` where only `choices` count.
fn no_choice(field: &str, word: &str, choices: &[String]) -> ToolError {
    let mut err = refused(field, format!("{word:?} is none of {}", choices.join(", ")));
    err.why = Some(Why::NotAChoice {
        choices: choices.to_vec(),
    });
    err
}

/// A caller's length or angle as the parameter keeps it, with its unit.
fn written(value: &types::Value, dimension: Dimension) -> String {
    match value {
        types::Value::Number(number) => format!("{} {}", plain(*number), dimension.unit_symbol()),
        types::Value::Expr(text) => {
            expr::with_unit(text, dimension).unwrap_or_else(|| text.clone())
        }
    }
}

/// A length that names no parameter, worked out: nothing it follows from
/// can change, so `21 mm` says as much as `16 mm + 5 mm`.
fn settled(text: String) -> String {
    let worked_out = expr::parse(&text)
        .ok()
        .filter(|expr| expr.names().is_empty());
    match worked_out.and_then(|expr| expr.eval(&|_| None).ok()) {
        Some(quantity) if quantity.dimension == Dimension::LENGTH => {
            format!("{} mm", plain(quantity.value))
        }
        _ => text,
    }
}

/// A number without needless digits: `4`, `36.5`.
pub(crate) fn plain(number: f64) -> String {
    let rounded = (number * 1e4).round() / 1e4;
    format!("{}", rounded + 0.0)
}

/// Whether `part` has the parameters a part made from `recipe` gets. A part
/// keeps no word of where it came from: its parameters say it, and one that
/// lost them is a part like any other.
pub(crate) fn made_like(model: &ProjectState, part: &str, recipe: &Recipe) -> bool {
    recipe
        .parameters()
        .all(|id| model.params().source(&format!("{part}_{id}")).is_some())
}

/// When `part` was made, by the first reason it has. The log's clock wrote
/// it into the project, so the same project gives the same answer.
fn made_at<'m>(model: &'m ProjectState, part: &str) -> Option<&'m str> {
    let of = |intent: &&acw_core::Intent| intent.part.as_deref() == Some(part);
    let reasons = model.intents().map(|(_, intent)| intent).filter(of);
    reasons.map(|intent| intent.at.as_str()).min()
}

/// Why a new part is not made for `part`: one of its parameters is out of
/// what `sizes` gives, as after an edit of the part.
fn misfit(model: &ProjectState, part: &str, sizes: &BTreeMap<String, [f64; 2]>) -> Option<String> {
    let values = model.params().evaluate();
    sizes.iter().find_map(|(size, [least, most])| {
        let name = format!("{part}_{size}");
        match values.resolve(&name, Dimension::LENGTH) {
            Ok(mm) if (least - SLACK..=most + SLACK).contains(&mm) => None,
            Ok(mm) => Some(format!(
                "{name} is {} mm, and this part is made for {least} to {most} mm",
                plain(mm)
            )),
            Err(_) => Some(format!("{name} has no value")),
        }
    })
}

/// Why a new part cannot be drawn for `steering`: one of its wheels' or king
/// pins' angles is out of what `angles` gives.
fn misfit_angle(
    steering: &ForUpright,
    values: &Evaluation,
    angles: &BTreeMap<String, [f64; 2]>,
) -> Option<(String, Why)> {
    angles.iter().find_map(|(angle, [least, most])| {
        let source = steering.size(angle)?;
        let deg = values.resolve(&source, Dimension::ANGLE).ok()?;
        if (least - SLACK..=most + SLACK).contains(&deg) {
            return None;
        }
        let message = format!(
            "{source} is {} degrees, and this part is made for {least} to {most} degrees",
            plain(deg)
        );
        let [least, most] = [*least, *most].map(plain);
        let angle = angle.clone();
        Some((message, Why::LeansTooFar { angle, least, most }))
    })
}

/// Why a ready-made part cannot hold `component`: a size it needs that the
/// library does not know, or one it is not made for.
fn unfit(component: &Component, sizes: &BTreeMap<String, [f64; 2]>) -> Option<String> {
    sizes.iter().find_map(
        |(size, [least, most])| match component_size(component, size) {
            Some(Known::Mm(mm)) if (*least..=*most).contains(&mm) => None,
            Some(Known::Mm(mm)) => Some(format!(
                "its {size} is {} mm, and this part is made for {least} to {most} mm",
                plain(mm)
            )),
            _ => Some(format!(
                "the library does not know its {size}; the user measures it"
            )),
        },
    )
}

/// A size of something that is no parameter.
enum Known {
    Mm(f64),
    Word(String),
}

/// The length `name` of a component in mm, when its spec gives it.
pub(crate) fn component_mm(component: &Component, name: &str) -> Option<f64> {
    match component_size(component, name)? {
        Known::Mm(mm) => Some(mm),
        Known::Word(_) => None,
    }
}

/// The size `name` of a component, when its spec gives it.
fn component_size(component: &Component, name: &str) -> Option<Known> {
    let envelope = &component.envelope;
    let holes = component.mounting_holes();
    // From the middle of the body to the holes, along one side.
    let reach =
        |of: fn(&MountingHole) -> f64| holes.iter().map(|hole| of(hole).abs()).reduce(f64::max);
    let mm = match name {
        "diameter" => envelope.diameter_mm?,
        "length" => envelope.length_mm,
        "width" => envelope.width_mm?,
        "height" => envelope.height_mm?,
        "sinks" => envelope.sinks_mm?,
        // How far the body reaches below the face that holds it, as a wheel's
        // rim does over its hub. Nothing while nobody has measured it.
        "below" => envelope.sinks_mm.unwrap_or(0.0),
        "ears" => component.flange.as_ref()?.length_mm,
        "boss" => component.boss.as_ref()?.diameter_mm,
        "shaft" => component.shaft.as_ref()?.diameter_mm,
        // Between two holes that lie opposite each other: those nearest to
        // the axis, and those farthest from it.
        "pitch" => across(holes.as_slice()).reduce(f64::min)?,
        "spread" => across(holes.as_slice()).reduce(f64::max)?,
        "holes_x" => 2.0 * reach(|hole| hole.x_mm)?,
        "holes_y" => 2.0 * reach(|hole| hole.y_mm)?,
        // From end to end, pulled out and pushed together, and how thick its
        // eyes are.
        "longest" => component.lengths_mm()?[1],
        "shortest" => component.lengths_mm()?[0],
        "eye" => component.eyes.as_ref()?.width_mm,
        // The case of a differential. Where nobody knows the outputs, the
        // library's length goes over them too.
        "case" => {
            component.shaft.as_ref()?;
            envelope.length_mm
        }
        // The same over both outputs, whether they are known or not.
        "overall" => {
            let [low, high] = component.over_outputs_mm();
            high - low
        }
        // By the name the tables have for it, so a `6800ZZ` is a `6800`.
        "bearing" => {
            let size = &component.bearings.as_ref()?.size;
            let (name, _) = standard::builtin().ok()?.bearing(size).ok()?;
            return Some(Known::Word(name.to_string()));
        }
        // The thread in the end of a ball joint's shank.
        "shank_thread" => {
            return Some(Known::Word(component.rod.as_ref()?.thread.clone()?));
        }
        "thread" => return Some(Known::Word(holes.first()?.thread.clone())),
        // A size of the screw, or of the insert that takes it.
        _ if name.starts_with("thread_") => {
            return standard_size(&holes.first()?.thread, name.strip_prefix("thread_")?);
        }
        _ => return None,
    };
    Some(Known::Mm(mm))
}

/// Twice the way from the axis to each hole.
fn across(holes: &[MountingHole]) -> impl Iterator<Item = f64> {
    holes.iter().map(|hole| 2.0 * hole.x_mm.hypot(hole.y_mm))
}

/// The size `name` of a thread or a bearing.
fn standard_size(size: &str, name: &str) -> Option<Known> {
    let parts = standard::builtin().ok()?;
    let mm = match name {
        "d" => parts.thread(size).ok()?.1.d_mm,
        "head" => parts.screw(Head::SocketHead, size).ok()?.1.head_d_mm,
        "flat_head" => parts.screw(Head::Countersunk, size).ok()?.1.head_d_mm,
        "insert" => parts.insert(size).ok()?.1.outer_d_mm,
        "insert_depth" => parts.insert(size).ok()?.1.hole_depth_mm,
        "insert_wall" => parts.insert(size).ok()?.1.wall_mm,
        "bore" => parts.bearing(size).ok()?.1.bore_d_mm,
        "outer" => parts.bearing(size).ok()?.1.outer_d_mm,
        "width" => parts.bearing(size).ok()?.1.width_mm,
        _ => return None,
    };
    Some(Known::Mm(mm))
}

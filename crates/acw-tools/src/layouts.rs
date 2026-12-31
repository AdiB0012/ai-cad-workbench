//! Layouts a project can start from (F-413; architecture, "Layouts to start
//! from"): the skeleton, the sizes and the plan of a car that is known to
//! work, with a slot for each bought component and the rules that hold it
//! together.
//!
//! Each is a file ([`file`]): the app's own are in `data/layouts/`, and the
//! user can add theirs ([`read_own`]). `start_layout@1` brings one into an
//! empty project as one change, so one undo takes it out again. What
//! comes in is ordinary: parameters with the reason and the source of each,
//! elements of the skeleton, interfaces and the project plan. Only the slots
//! and the rules have a file of their own ([`acw_core::layout`]).
//!
//! **The rules are checked after every change** ([`follows`]). What the user
//! changes by hand goes through with a warning that names the rule. A model's
//! change that breaks a rule is refused: it finds another way, or it asks the
//! user to let go of the rule with `set_layout_rule@1`, which waits for their
//! click.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock, RwLock};

use acw_core::layout::{Check, Layout, Miss, Published, Rule, Slot, SlotSize};
use acw_core::project_plan::{Item, ProjectPlan, Question};
use acw_core::{ChangeSet, Dimension, Intent, ProjectState};
use acw_print::Target;
use acw_rules::component::{Category, Component};
use acw_rules::fit::FitClass;
use acw_rules::gear::{self, GearSpec};
use serde::Serialize;
use serde_json::{Value, json};

use crate::core_executor::{author, from_core, invalid};
use crate::envelope::{Outcome, Warning};
use crate::error::{ErrorCode, ToolError};
use crate::parameter::intent_record;
use crate::policy::{Actor, Context};
use crate::ready::fill::{component_mm, plain};
use crate::ready::recipe::Words;
use crate::tools::add_ready_part::Language;
use crate::tools::set_layout_rule::{LayoutRuleMeasure, SetLayoutRuleInput};
use crate::tools::start_layout::{LayoutMeasure, StartLayoutInput};

pub mod file;

use file::{Entry, File, ShapeKind};

/// The files, in the order the window offers them.
const FILES: [(&str, &str); 2] = [
    ("rc_car", include_str!("../data/layouts/rc_car.toml")),
    (
        "suspension_car",
        include_str!("../data/layouts/suspension_car.toml"),
    ),
];

/// The user's own layouts, which the app shares with the tools: it reads them
/// from their files.
pub type SharedLayouts = Arc<RwLock<Vec<File>>>;

/// Every layout of the app's own. A file that does not read is left out, and a
/// test says so before a release does.
pub fn layouts() -> &'static [File] {
    static ALL: OnceLock<Vec<File>> = OnceLock::new();
    ALL.get_or_init(|| {
        FILES
            .iter()
            .filter_map(|(label, text)| File::parse(label, text).ok())
            .collect()
    })
}

/// The layout's own file is wrong. A test starts a project from every one of
/// the app's, so it is one of the user's.
fn broken(file: &File, message: impl std::fmt::Display) -> ToolError {
    ToolError::denied(format!("the layout {}: {message}", file.id))
}

/// `start_layout@1`: an empty project gets a layout, one of the app's or of
/// the user's `own`.
pub fn start(
    input: &StartLayoutInput,
    ctx: &Context,
    model: &ProjectState,
    library: &[Component],
    own: &[File],
) -> Result<Outcome, ToolError> {
    let id = input.layout.as_str();
    let all = || layouts().iter().chain(own);
    let Some(file) = all().find(|file| file.id == id) else {
        let known: Vec<&str> = all().map(|file| file.id.as_str()).collect();
        return Err(invalid(
            "layout",
            format!("there is no layout {id:?}; there are {}", known.join(", ")),
        ));
    };
    if !is_empty(model) {
        return Err(invalid(
            "layout",
            "a layout starts a project, and this one holds something already; make a new project \
             for it",
        ));
    }
    let made = made(
        file,
        input.language.unwrap_or_default(),
        ctx,
        model,
        library,
    )?;
    let plan = made.after.plan();
    let mut outcome = Outcome::measured(&LayoutMeasure {
        layout: file.id.clone(),
        parameter_count: made.after.params().names().count(),
        element_count: made.after.skeleton().count(),
        slot_count: made.after.layout().slots.len(),
        interface_count: made.after.interfaces().count(),
        rule_count: made.after.layout().rules.len(),
        part_count: plan.items.iter().filter(|item| !item.task).count(),
        open_question_count: plan.questions.len(),
    });
    // The files keep their own rules: a test holds the app's to it, and
    // [`read_own`] the user's. A user who measured a proposed component anew
    // can come out at another size.
    let misses = made.after.layout().misses(&made.after).into_iter();
    outcome
        .warnings
        .extend(misses.map(|(rule, miss)| warning(&rule.id, &miss)));
    outcome.change = serde_json::to_value(&made.change).ok();
    Ok(outcome)
}

/// Reads a layout the user adds. A project like `model` can start from it, in
/// every language, and then all its rules hold. The error says what is wrong.
pub fn read_own(text: &str, model: &ProjectState, library: &[Component]) -> Result<File, String> {
    let file = File::read(text)?;
    if is_builtin(&file.id) {
        return Err(taken(&file.id));
    }
    for language in [Language::En, Language::De] {
        offer(&file, language, model, library).map_err(|err| err.message.clone())?;
    }
    let Made { after, .. } = made(&file, Language::En, &Context::user(), model, library)
        .map_err(|err| err.message.clone())?;
    match after.layout().misses(&after).into_iter().next() {
        Some((rule, miss)) => Err(format!("its rule {:?} does not hold: {miss}", rule.id)),
        None => Ok(file),
    }
}

/// Whether the app has a layout of its own with this id.
pub fn is_builtin(id: &str) -> bool {
    layouts().iter().any(|file| file.id == id)
}

/// Why a layout with the id of another one cannot be used.
pub fn taken(id: &str) -> String {
    format!("another layout has the id {id:?} already; give this one an id of its own")
}

/// Whether nothing was made in the project yet. What it is made for and what
/// the user decided for it stay.
pub fn is_empty(model: &ProjectState) -> bool {
    model.part_ids().next().is_none()
        && model.params().names().next().is_none()
        && model.skeleton().next().is_none()
        && model.interfaces().next().is_none()
        && model.placements().next().is_none()
        && model.plan().is_empty()
        && model.layout().is_empty()
}

/// A project as it is once it started from a layout.
struct Made {
    change: ChangeSet,
    after: ProjectState,
}

fn made(
    file: &File,
    language: Language,
    ctx: &Context,
    model: &ProjectState,
    library: &[Component],
) -> Result<Made, ToolError> {
    let mut filling = Filling::new(file, language, model, library)?;
    let mut change = ChangeSet::default().set_scale(1.0 / file.one_to);
    let mut sizes = BTreeMap::new();
    for size in &file.parameters {
        let value = filling.text(&size.value)?;
        if let Some((slot, component, name)) = filling.one_size(&size.value) {
            let size_of = SlotSize {
                slot: slot.to_string(),
                size: name.to_string(),
                value: value.clone(),
                of: component.title(),
            };
            sizes.insert(size.id.clone(), size_of);
        }
        let mut why = filling.says(&size.why)?;
        let published: Vec<&str> = size
            .cite
            .iter()
            .filter_map(|key| Some(file.sources.get(key)?.title.as_str()))
            .collect();
        if !published.is_empty() {
            let source = match language {
                Language::En => "Source",
                Language::De => "Quelle",
            };
            why = format!("{why}. {source}: {}", published.join("; "));
        }
        let set = ChangeSet::default()
            .set_parameter(&size.id, &value)
            .add_intent(
                &intent_record(&size.id),
                Intent {
                    part: None,
                    feature: None,
                    text: why,
                    author: author(ctx.actor),
                    // The command path stamps the time (NF-09).
                    at: String::new(),
                },
            );
        filling.sizes.apply(&set).map_err(from_core)?;
        change = change.then(&set);
    }
    for (name, element) in &file.skeleton {
        change = change.set_element(name, element.clone());
    }
    for (name, interface) in &file.interfaces {
        change = change.set_interface(name, interface.clone());
    }
    let mut slots = Vec::new();
    for slot in &file.slots {
        slots.push(Slot {
            id: slot.id.clone(),
            name: filling.says(&slot.name)?,
            kinds: slot.kinds.clone(),
            proposed: slot.proposed.clone(),
            place: slot.place(),
            length: slot.length.clone(),
            held_by: slot.held_by.clone(),
        });
    }
    let mut rules = Vec::new();
    for rule in &file.rules {
        rules.push(Rule {
            id: rule.id.clone(),
            text: filling.says(&rule.text)?,
            checks: rule.checks.clone(),
            left: None,
        });
    }
    change = change.set_layout(Layout {
        id: file.id.clone(),
        name: filling.says(&file.name)?,
        slots,
        sizes,
        rules,
        sources: published(file),
    });
    change = change.set_plan(plan(file, &filling)?);
    let mut after = model.clone();
    after.apply(&change).map_err(|err| broken(file, err))?;
    if let Some((name, err)) = after.params().evaluate().errors.iter().next() {
        return Err(broken(file, format_args!("{name}: {err}")));
    }
    stands(&after).map_err(|err| broken(file, err))?;
    Ok(Made { change, after })
}

/// Whether every element, interface and slot of a project that started from a
/// layout has numbers to stand at. The first that has none says why.
fn stands(state: &ProjectState) -> Result<(), acw_core::Error> {
    let values = state.params().evaluate();
    for (name, element) in state.skeleton() {
        element.resolve(name, &values)?;
    }
    for (name, interface) in state.interfaces() {
        interface.resolve(name, state, &values)?;
    }
    // Only a part has a place, so each slot gets an empty one to look at.
    let mut filled = state.clone();
    let slots = &state.layout().slots;
    let parts = slots.iter().fold(ChangeSet::default(), |parts, slot| {
        parts.set_part(&slot.place.part, crate::add::empty_graph(&slot.place.part))
    });
    filled.apply(&parts)?;
    for slot in slots {
        slot.place.mount(&slot.id, &filled, &values)?;
        if let Some(length) = &slot.length {
            values.resolve(length, Dimension::LENGTH)?;
        }
    }
    Ok(())
}

fn published(file: &File) -> Vec<Published> {
    let sources = file.sources.values();
    sources
        .map(|source| Published {
            title: source.title.clone(),
            url: source.url.clone(),
        })
        .collect()
}

/// The project plan of a layout: its parts, with each task behind the last
/// entry it needs.
fn plan(file: &File, filling: &Filling<'_>) -> Result<ProjectPlan, ToolError> {
    let item = |entry: &Entry, task: bool| {
        Ok::<_, ToolError>(Item {
            id: entry.id.clone(),
            name: Some(filling.says(&entry.name)?),
            task,
            needs: entry.needs.clone(),
            note: match &entry.note {
                Some(note) => Some(filling.says(note)?),
                None => None,
            },
            done: false,
        })
    };
    let mut items = Vec::new();
    for part in &file.parts {
        items.push(item(part, false)?);
    }
    for task in &file.tasks {
        let last = items.iter().rposition(|item| task.needs.contains(&item.id));
        items.insert(last.map_or(0, |last| last + 1), item(task, true)?);
    }
    let mut questions = Vec::new();
    for open in &file.questions {
        questions.push(Question {
            id: open.id.clone(),
            question: filling.says(&open.question)?,
            proposal: filling.says(&open.proposal)?,
            blocks: open.blocks.clone(),
            answer: None,
        });
    }
    Ok(ProjectPlan { items, questions })
}

/// What the texts in braces of a file stand for.
struct Filling<'f> {
    file: &'f File,
    language: Language,
    /// What the project is made for: the fit table.
    target: Target,
    /// The component proposed for each slot.
    proposed: BTreeMap<&'f str, &'f Component>,
    /// The sizes so far.
    sizes: ProjectState,
}

impl<'f> Filling<'f> {
    fn new(
        file: &'f File,
        language: Language,
        model: &ProjectState,
        library: &'f [Component],
    ) -> Result<Self, ToolError> {
        let name = model.default_target().ok_or_else(|| {
            invalid(
                "layout",
                "the project has no manufacturing target, and a layout needs one for its fits: \
                 set the printer and the material first",
            )
        })?;
        let target =
            crate::target::pinned(model, name).map_err(|err| invalid("layout", err.to_string()))?;
        let mut proposed = BTreeMap::new();
        for slot in &file.slots {
            let Some(id) = &slot.proposed else { continue };
            let component = library.iter().find(|one| one.id == *id);
            let component =
                component.ok_or_else(|| broken(file, format_args!("no component {id:?}")))?;
            proposed.insert(slot.id.as_str(), component);
        }
        Ok(Self {
            file,
            language,
            target,
            proposed,
            sizes: ProjectState::new(),
        })
    }

    fn says(&self, words: &Words) -> Result<String, ToolError> {
        self.text(match self.language {
            Language::En => &words.en,
            Language::De => &words.de,
        })
    }

    /// `text` with everything in braces filled in.
    fn text(&self, text: &str) -> Result<String, ToolError> {
        let mut out = String::new();
        let mut rest = text;
        while let Some((before, after)) = rest.split_once('{') {
            let (name, after) = after
                .split_once('}')
                .ok_or_else(|| broken(self.file, format_args!("{text:?} has an open brace")))?;
            out.push_str(before);
            out.push_str(&self.stands_for(name)?);
            rest = after;
        }
        out.push_str(rest);
        Ok(out)
    }

    fn stands_for(&self, name: &str) -> Result<String, ToolError> {
        let unknown = || broken(self.file, format_args!("{name:?} stands for nothing"));
        if name == "play" {
            return Ok(format!("{} mm", plain(self.play()?)));
        }
        let (of, size) = name.split_once('.').ok_or_else(unknown)?;
        if of == "fit" {
            let class: FitClass =
                serde_json::from_value(json!(size)).map_err(|err| broken(self.file, err))?;
            let mm = self.target.fit_table.clearance_mm(class);
            return Ok(format!("{} mm", plain(mm)));
        }
        let component = self.proposed.get(of).ok_or_else(unknown)?;
        if size == "name" {
            return Ok(component.title());
        }
        let mm = component_mm(component, size).ok_or_else(unknown)?;
        Ok(format!("{} mm", plain(mm)))
    }

    /// The slot, its component and the size that `value` is, when it is one
    /// such size and nothing else, as `{motor.length}` is.
    fn one_size<'t>(&self, value: &'t str) -> Option<(&'t str, &'f Component, &'t str)> {
        let name = value.trim().strip_prefix('{')?.strip_suffix('}')?;
        let (slot, size) = name.split_once('.')?;
        let component = self.proposed.get(slot)?;
        component_mm(component, size).map(|_| (slot, *component, size))
    }

    /// How much further apart than their pitch circles the two gears of the
    /// first mesh rule stand, as `gear_mesh@1` works it out for two gears
    /// that are printed (F-410).
    fn play(&self) -> Result<f64, ToolError> {
        let mut checks = self.file.rules.iter().flat_map(|rule| &rule.checks);
        let mesh = checks.find_map(|check| match check {
            Check::Mesh {
                module,
                pinion_teeth,
                gear_teeth,
                ..
            } => Some((module, pinion_teeth, gear_teeth)),
            _ => None,
        });
        let (module, pinion, gear) =
            mesh.ok_or_else(|| broken(self.file, "it has no gears, so no play"))?;
        let values = self.sizes.params().evaluate();
        let value = |source: &str, dimension| {
            values
                .resolve(source, dimension)
                .map_err(|err| broken(self.file, err))
        };
        let module = value(module, Dimension::LENGTH)?;
        let teeth = |source: &str| {
            let teeth = value(source, Dimension::NONE)?;
            // Counts, and the rules engine refuses one no gear has.
            #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            Ok::<_, ToolError>(teeth.round() as u32)
        };
        let printed = [self.target.fit_table.clearance_mm(FitClass::Sliding); 2];
        let pair = gear::pair(
            &GearSpec::new(teeth(pinion)?, module),
            &GearSpec::new(teeth(gear)?, module),
            gear::backlash(module, &printed),
        )
        .map_err(|err| broken(self.file, err))?;
        Ok(((pair.centre_mm - pair.nominal_mm) * 1e3).round() / 1e3)
    }
}

/// `set_layout_rule@1`: the user lets go of a rule, or takes it up again.
pub fn set_rule(input: &SetLayoutRuleInput, model: &ProjectState) -> Result<Outcome, ToolError> {
    let id = input.rule.as_str();
    let mut layout = model.layout().clone();
    if layout.is_empty() {
        return Err(invalid(
            "rule",
            "this project did not start from a layout, so it has no such rules",
        ));
    }
    let known: Vec<String> = layout.rules.iter().map(|rule| rule.id.clone()).collect();
    let Some(rule) = layout.rules.iter_mut().find(|rule| rule.id == id) else {
        return Err(invalid(
            "rule",
            format!("the layout has no rule {id:?}; it has {}", known.join(", ")),
        ));
    };
    rule.left = match (input.keep, &input.why) {
        (true, _) => None,
        (false, why) => why.as_ref().map(|why| why.as_str().to_string()),
    };
    let text = rule.text.clone();
    if layout == *model.layout() {
        let is = if input.keep { "kept" } else { "let go of" };
        return Err(invalid("keep", format!("the rule {id:?} is {is} already")));
    }
    let rule = layout.rule(id).filter(|rule| rule.left.is_none());
    let miss = rule.and_then(|rule| layout.miss(rule, model, &model.params().evaluate()));
    let mut outcome = Outcome::measured(&LayoutRuleMeasure {
        rule: id.to_string(),
        text,
        kept: input.keep,
    });
    if let Some(miss) = miss {
        outcome.warnings.push(warning(id, &miss));
    }
    outcome.change = serde_json::to_value(ChangeSet::default().set_layout(layout)).ok();
    Ok(outcome)
}

/// Whether the step of `actor` from `before` to `after` keeps the layout's
/// rules (F-411, F-413). One that was broken before does not count.
///
/// A model's step that breaks one is refused, and the error says how to go
/// on. A step of the user's own comes with a warning for each: the project is
/// theirs.
pub(crate) fn follows(
    before: &ProjectState,
    after: &ProjectState,
    actor: Actor,
) -> Result<Vec<Warning>, ToolError> {
    if after.layout().is_empty() {
        return Ok(Vec::new());
    }
    let was: Vec<String> = before
        .layout()
        .misses(before)
        .into_iter()
        .map(|(rule, _)| rule.id.clone())
        .collect();
    // A rule taken up again says so itself.
    let held = |rule: &Rule| {
        let earlier = before.layout().rule(&rule.id);
        earlier.is_some_and(|earlier| earlier.left.is_none()) && !was.contains(&rule.id)
    };
    let misses = after.layout().misses(after);
    let mut broken = misses.iter().filter(|(rule, _)| held(rule));
    if actor.is_model() {
        let Some((rule, miss)) = broken.next() else {
            return Ok(Vec::new());
        };
        let mut err = ToolError::new(
            ErrorCode::CheckFailed,
            format!(
                "this breaks the layout's rule {:?}: {} Now {miss}. Find a way that keeps it, or \
                 ask the user to let go of it with set_layout_rule (F-413)",
                rule.id, rule.text
            ),
        )
        .at_reference(&rule.id);
        // Another value mends it, and no change of a feature would.
        err.slip = true;
        return Err(err);
    }
    Ok(broken.map(|(rule, miss)| warning(&rule.id, miss)).collect())
}

/// The warning that a rule of the layout is broken.
fn warning(rule: &str, miss: &Miss) -> Warning {
    Warning::new("LAYOUT_RULE")
        .at_reference(rule)
        .saying(format!(
            "the layout's rule {rule:?} no longer holds: {miss}"
        ))
}

/// What `get_model_summary@1` says of the layout: its slots, each with the
/// component in it, and whether that one was moved out of its place, or a part
/// that holds one beside it, or the one that is proposed, and its rules, each with what is wrong with it. In `short`, the
/// names of the slots alone.
pub(crate) fn summary(model: &ProjectState, short: bool) -> Value {
    let layout = model.layout();
    if short {
        let slots: Vec<&str> = layout.slots.iter().map(|slot| slot.id.as_str()).collect();
        return json!({ "id": layout.id, "slots": slots });
    }
    let misses: BTreeMap<&str, String> = layout
        .misses(model)
        .into_iter()
        .map(|(rule, miss)| (rule.id.as_str(), miss.to_string()))
        .collect();
    let values = model.params().evaluate();
    let beside = layout.beside(model, &values);
    let moved = layout.moved(model, &values);
    let slots: BTreeMap<&str, Value> = layout
        .slots
        .iter()
        .map(|slot| {
            let mut place = crate::assembly::place_line(&slot.place);
            if let Some(length) = &slot.length {
                place.push_str(&format!(", length {length}"));
            }
            let mut line = json!({ "kinds": slot.kinds, "place": place });
            if let Some(held_by) = &slot.held_by {
                line["held_by"] = json!(held_by);
            }
            if let Some(component) = slot.holds(model) {
                line["component"] = json!(component);
                if let Some(why) = moved.get(slot.id.as_str()) {
                    line["moved"] = json!(why.to_string());
                }
            } else if let Some((it, _)) = layout.brings(&slot.id, model, &values) {
                line["component"] = json!(it.component);
                line["in"] = json!(it.part);
            } else if let Some((it, why)) = beside.get(slot.id.as_str()) {
                line["beside"] = json!(format!("{} in {}: {why}", it.component, it.part));
            } else if let Some(proposed) = &slot.proposed {
                line["proposed"] = json!(proposed);
            }
            (slot.id.as_str(), line)
        })
        .collect();
    let rules: BTreeMap<&str, String> = layout
        .rules
        .iter()
        .map(|rule| {
            let id = rule.id.as_str();
            let line = match (&rule.left, misses.get(id)) {
                (Some(why), _) => format!("{} The user let go of it: {why}", rule.text),
                (None, Some(miss)) => format!("{} BROKEN: {miss}", rule.text),
                (None, None) => rule.text.clone(),
            };
            (id, line)
        })
        .collect();
    json!({ "id": layout.id, "slots": slots, "rules": rules })
}

/// A layout as the window offers it for a new project.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Offer {
    pub id: String,
    pub name: String,
    pub about: String,
    /// The components it has slots for.
    pub components: Vec<Wanted>,
    /// What it needs beside them.
    pub needs: Vec<String>,
    pub picture: Vec<Drawn>,
    pub sources: Vec<Published>,
}

/// A bought component a layout has a slot for.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Wanted {
    pub slot: String,
    pub name: String,
    pub kinds: Vec<Category>,
    /// What is proposed for it, by its maker's name.
    pub proposed: Option<String>,
}

/// One shape of the picture, seen from above, in mm. X runs forward and Y to
/// the left.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Drawn {
    pub kind: ShapeKind,
    pub slot: Option<String>,
    /// Its middle.
    pub at_mm: [f64; 2],
    pub size_mm: [f64; 2],
}

/// The app's own layouts for a new project that is made for what `model` is,
/// in the user's language.
pub fn offers(
    language: Language,
    model: &ProjectState,
    library: &[Component],
) -> Result<Vec<Offer>, ToolError> {
    let all = layouts().iter();
    all.map(|file| offer(file, language, model, library))
        .collect()
}

/// `file` as the window offers it. The error says why no project can start
/// from it.
pub fn offer(
    file: &File,
    language: Language,
    model: &ProjectState,
    library: &[Component],
) -> Result<Offer, ToolError> {
    let filling = Filling::new(file, language, model, library)?;
    let Made { after, .. } = made(file, language, &Context::user(), model, library)?;
    let values = after.params().evaluate();
    let length = |source: &str| {
        values
            .resolve(source, Dimension::LENGTH)
            .map_err(|err| broken(file, err))
    };
    let mut picture = Vec::new();
    for shape in &file.picture {
        let [x, y] = [length(&shape.at[0])?, length(&shape.at[1])?];
        let size_mm = [length(&shape.size[0])?, length(&shape.size[1])?];
        for side in if shape.twin { &[1.0, -1.0][..] } else { &[1.0] } {
            picture.push(Drawn {
                kind: shape.kind,
                slot: shape.slot.clone(),
                at_mm: [x, side * y],
                size_mm,
            });
        }
    }
    let mut components = Vec::new();
    for slot in &file.slots {
        let proposed = filling.proposed.get(slot.id.as_str());
        components.push(Wanted {
            slot: slot.id.clone(),
            name: filling.says(&slot.name)?,
            kinds: slot.kinds.clone(),
            proposed: proposed.map(|component| component.title()),
        });
    }
    Ok(Offer {
        id: file.id.clone(),
        name: filling.says(&file.name)?,
        about: filling.says(&file.about)?,
        components,
        needs: file
            .needs
            .iter()
            .map(|words| filling.says(words))
            .collect::<Result<_, _>>()?,
        picture,
        sources: published(file),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F-413, "a test checks each layout file against its schema".
    #[test]
    fn every_file_reads_and_has_its_own_id() {
        for (label, text) in FILES {
            let file = File::parse(label, text).unwrap_or_else(|problem| panic!("{problem}"));
            assert_eq!(file.id, label);
        }
        assert_eq!(layouts().len(), FILES.len());
    }

    /// A file that breaks a rule of its own is named, with what breaks it.
    #[test]
    fn what_a_file_may_not_hold_is_found() {
        let with = |(label, good): (&str, &str), from: &str, to: &str| {
            assert!(good.contains(from), "{from}");
            File::parse(label, &good.replacen(from, to, 1)).unwrap_err()
        };
        for (from, to, problem) in [
            (
                "length = \"shock_l\"",
                "length = \"92 mm\"",
                "length of the slot \"shock_front_left\" holds a size",
            ),
            (
                "\"180 deg\"]",
                "\"175 deg\"]",
                "turn[2] of the slot \"shock_rear_left\" holds a size",
            ),
        ] {
            let found = with(FILES[1], from, to);
            assert!(found.contains(problem), "{found}");
        }
        for (from, to, problem) in [
            ("schema_version = 1", "schema_version = 2", "its version 2"),
            ("one_to = 10", "one_to = 10\nspeed = 3", "unknown field"),
            (
                "value = \"tyre_d / 2\"",
                "value = \"50 mm\"",
                "parameter \"axle_h\" holds a size that cites no source",
            ),
            (
                "offset = \"ride_height\"",
                "offset = \"5 mm\"",
                "offset of \"floor\" holds a size",
            ),
            (
                "\"motor_l / 2 - motor_d / 2\"",
                "\"7 mm\"",
                "of the interface \"motor_foot\" holds a size",
            ),
            (
                "offset = [\"0 mm\", \"motor_l / 2\", \"0 mm\"]",
                "offset = [\"0 mm\", \"25 mm\", \"0 mm\"]",
                "of the slot \"motor\" holds a size",
            ),
            (
                "to = \"front_axle\", along = \"X\", least = \"0 mm\"",
                "to = \"front_axle\", along = \"X\", least = \"3 mm\"",
                "rule \"servo\" holds a size",
            ),
            (
                "cite = [\"battery-position\"]",
                "cite = [\"a_forum\"]",
                "a_forum",
            ),
            ("slot = \"servo\"\nat", "slot = \"esc\"\nat", "picture"),
        ] {
            let found = with(FILES[0], from, to);
            assert!(found.contains(problem), "{found}");
        }
    }
}

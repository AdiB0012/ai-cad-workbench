//! `set_target@1`: what the project or one part is made for (F-800; spec
//! section 4.8; Appendix A, 2.9).
//!
//! The call names what changes, and the other choices stay. The new target
//! is pinned into `targets.lock` with the values the app's library holds
//! (AD-13): the printer profile, the material and the fit table. The model
//! never gives one of those numbers (AD-04).
//!
//! - A target the project has already keeps its values, so setting it for
//!   one more part changes no other. `refresh` takes them from the library
//!   again, for every part made for the target.
//! - A printer or a material the library lacks, as after a project moved to
//!   another machine, comes from the project's own targets. Only `refresh`
//!   needs the library to have it.
//! - A target that breaks a rule is never used, but its ids still say what
//!   it was made of, so setting it again keeps the user's choices.
//! - A target nothing is made for any more leaves `targets.lock` in the
//!   same change.
//! - A part that is bought is made for nothing: `bought` says so in its file
//!   and leaves its target, so its sizes stay, and the part prints again as
//!   before once the user takes the word back.
//! - The rebuild gate rebuilds a part whose request the new target changes,
//!   as for any edit.
//!
//! The library is not part of the model, so the same call gives the same
//! change only with the same library. The change holds every value it
//! pinned: undo, the journal and other machines never ask the library.

use std::collections::{BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use acw_core::fits::{self, FitUse};
use acw_core::gist::Named;
use acw_core::{ChangeSet, ProjectState, pieces};
use acw_print::{Catalog, Error, NozzleMaterial, Selection, SelectionChange, Target};
use acw_rules::Material;
use acw_rules::component::Component;
use acw_rules::fit::FitTable;
use acw_rules::hole::FitValue;
use serde_json::{Value, json};

use crate::add::uncalibrated;
use crate::core_executor::CoreExecutor;
use crate::envelope::{Outcome, Warning};
use crate::error::ToolError;
use crate::layouts::SharedLayouts;
use crate::policy::Context;
use crate::registry::Executor;
use crate::tools::Call;
use crate::tools::apply_calibration::SizeMeasure;
use crate::tools::set_target::{SetTargetInput, TargetMeasure};
use crate::tools::submit_plan::SubmitPlanInput;

/// The catalog the app shares with the tools: it writes a new one whenever
/// the library's printers, materials or calibrations change.
pub type SharedCatalog = Arc<RwLock<Catalog>>;

/// The [`CoreExecutor`] with the app's library behind it: `set_target` pins
/// the user's own materials and calibrations too, not only built-in data,
/// `suggest_material` ranks them, `apply_calibration` moves a project to the
/// user's calibrations, and `add_component`, `place_part` and `start_layout` take
/// a component as the user measured it. `start_layout` knows the user's own
/// layouts too.
pub struct LibraryExecutor {
    catalog: SharedCatalog,
    layouts: SharedLayouts,
}

impl LibraryExecutor {
    pub fn new(catalog: SharedCatalog) -> Self {
        Self {
            catalog,
            layouts: SharedLayouts::default(),
        }
    }

    /// With the user's own `layouts` beside the app's.
    #[must_use]
    pub fn with_layouts(mut self, layouts: SharedLayouts) -> Self {
        self.layouts = layouts;
        self
    }
}

impl Executor for LibraryExecutor {
    fn run(&self, call: &Call, ctx: &Context, model: &ProjectState) -> Result<Outcome, ToolError> {
        match call {
            Call::SetTarget(input) => {
                // A catalog is replaced whole, so one whose writer panicked
                // is still whole.
                let catalog = self.catalog.read().unwrap_or_else(PoisonError::into_inner);
                set_target(input, model, &catalog)
            }
            Call::SetFeature(input) => {
                let set = crate::edit::set_feature(input, ctx, model, &self.components())?;
                crate::swap::follow(set, input.part.as_str(), ctx, model, self)
            }
            Call::FindComponents(input) => {
                let catalog = self.catalog.read().unwrap_or_else(PoisonError::into_inner);
                Ok(crate::component::find(input, catalog.components()))
            }
            Call::AddComponent(input) => {
                let catalog = self.catalog.read().unwrap_or_else(PoisonError::into_inner);
                crate::component::add(input, ctx, model, catalog.components())
            }
            Call::PlacePart(input) => {
                let placed = crate::assembly::place_part(input, ctx, model, &self.components())?;
                crate::swap::follow(placed, input.part.as_str(), ctx, model, self)
            }
            Call::StartLayout(input) => {
                let catalog = self.catalog.read().unwrap_or_else(PoisonError::into_inner);
                let own = self.layouts.read().unwrap_or_else(PoisonError::into_inner);
                crate::layouts::start(input, ctx, model, catalog.components(), &own)
            }
            Call::ApplyCalibration(input) => {
                let catalog = self.catalog.read().unwrap_or_else(PoisonError::into_inner);
                crate::calibration::apply_calibration(input, model, &catalog)
            }
            Call::ProposeFitCorrection(input) => {
                let catalog = self.catalog.read().unwrap_or_else(PoisonError::into_inner);
                crate::fit_feedback::propose_fit_correction(input, ctx, model, &catalog)
            }
            Call::SuggestMaterial(input) => {
                let catalog = self.catalog.read().unwrap_or_else(PoisonError::into_inner);
                crate::filament::suggest(input, model, &catalog)
            }
            Call::FindReadyParts(input) => crate::ready::find(input, ctx, model, self),
            // Its calls run here too, so a part made for the user's servo
            // takes the sizes the user measured.
            Call::AddReadyPart(input) => crate::ready::add(input, ctx, model, self),
            other => CoreExecutor.run(other, ctx, model),
        }
    }

    fn components(&self) -> Vec<Component> {
        let catalog = self.catalog.read().unwrap_or_else(PoisonError::into_inner);
        catalog.components().to_vec()
    }

    fn materials(&self) -> Vec<Material> {
        let catalog = self.catalog.read().unwrap_or_else(PoisonError::into_inner);
        catalog.materials().to_vec()
    }

    fn knows_component(&self, named: &Named) -> bool {
        let catalog = self.catalog.read().unwrap_or_else(PoisonError::into_inner);
        crate::component::knows(catalog.components(), named)
    }
}

/// The target `part` is made for, read from the values `targets.lock`
/// pins: its name, and the target or why it cannot be used. `None` when
/// neither the part nor the project names one.
pub fn made_for(model: &ProjectState, part: &str) -> Option<(String, Result<Target, Error>)> {
    let name = model.target_of(part)?;
    Some((name.to_string(), pinned(model, name)))
}

/// The target `targets.lock` holds under `name`.
pub fn pinned(model: &ProjectState, name: &str) -> Result<Target, Error> {
    match model.target_held(name) {
        Some(value) => read(name, value),
        None => Err(Error::Target {
            target: name.to_string(),
            message: "is not in targets.lock".into(),
        }),
    }
}

/// So many targets are kept as they were read: a project has one or two.
const KEPT: usize = 8;
/// The targets read last, each beside the values it was read from.
static READ: Mutex<VecDeque<(Arc<Value>, Target)>> = Mutex::new(VecDeque::new());

/// Reads a target, once for as long as the model holds its values: every
/// command asks several times for that of each part (NF-03).
fn read(name: &str, value: &Arc<Value>) -> Result<Target, Error> {
    let kept = || READ.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, target)) = kept().iter().find(|(from, _)| Arc::ptr_eq(from, value)) {
        return Ok(target.clone());
    }
    let target = Target::read(name, value)?;
    let mut kept = kept();
    kept.truncate(KEPT - 1);
    kept.push_front((Arc::clone(value), target.clone()));
    Ok(target)
}

/// Whether the target `targets.lock` holds under `name` pins a printer
/// imported from a slicer. Its name came from the slicer's file, so a
/// result that quotes it quotes outside text (NF-12). An entry that does
/// not read counts by what it says, since its error quotes it too.
pub fn imported_printer(model: &ProjectState, name: &str) -> bool {
    model
        .target(name)
        .and_then(|target| target.get("printer"))
        .and_then(|printer| printer.get("imported"))
        .is_some_and(|imported| !imported.is_null())
}

/// Whether `input` sets `part` to the material `planned` and nothing else: a
/// choice it names beside that is the one the part has already.
pub(crate) fn sets_only(
    input: &SetTargetInput,
    model: &ProjectState,
    part: &str,
    planned: Option<&str>,
) -> bool {
    if planned.is_none()
        || input.material.as_deref() != planned
        || input.refresh == Some(true)
        || input.follow_default == Some(true)
        || input.bought.is_some()
    {
        return false;
    }
    let has = made_for(model, part).and_then(|(_, target)| target.ok());
    has.is_some_and(|has| {
        let printer = input
            .printer
            .as_deref()
            .is_none_or(|id| id == has.printer.id);
        let plate = input.plate.as_deref().is_none_or(|id| id == has.plate);
        let nozzle = input
            .nozzle_mm
            .is_none_or(|mm| mm == has.nozzle.diameter_mm);
        let tip = input.nozzle_material.map(Into::into);
        printer
            && plate
            && nozzle
            && tip.is_none_or(|tip: NozzleMaterial| tip == has.nozzle.material)
    })
}

/// Refuses a `plan` with a material that is not in the user's library, as
/// `set_target` would: no build could meet it. One that the part is made of
/// already may have gone from there.
pub(crate) fn known_materials(
    plan: &SubmitPlanInput,
    model: &ProjectState,
    materials: &[Material],
) -> Result<(), ToolError> {
    for (i, a) in plan.assertions.iter().enumerate() {
        let (Some(part), Some(id)) = (&a.part, &a.material) else {
            continue;
        };
        let of_part = || made_for(model, part.as_str()).and_then(|(_, target)| target.ok());
        if materials.iter().all(|m| m.id != *id)
            && of_part().is_none_or(|target| target.material.id != *id)
        {
            let ids: Vec<&str> = materials.iter().map(|m| m.id.as_str()).collect();
            return Err(ToolError::invalid(
                format!("assertions[{i}].material"),
                format!(
                    "there is no material {id:?}; the materials are {}",
                    ids.join(", ")
                ),
            ));
        }
    }
    Ok(())
}

/// `set_target@1`, pinning from `catalog`. Its result and its errors quote
/// the printer's name, so a call that reads an imported printer quotes
/// outside text (NF-12): the one the part or project is made for now, the
/// one the call names, or the one it pins.
pub fn set_target(
    input: &SetTargetInput,
    model: &ProjectState,
    catalog: &Catalog,
) -> Result<Outcome, ToolError> {
    let part = input.part.as_ref().map(|p| p.as_str());
    let current = match part {
        Some(part) => model.target_of(part),
        None => model.default_target(),
    };
    let named = input.printer.as_deref().is_some_and(|id| {
        catalog.printer(id).is_some_and(|p| p.imported.is_some())
            || model
                .targets()
                .any(|(name, value)| imported_printer(model, name) && value["printer"]["id"] == id)
    });
    let follows = input.follow_default == Some(true);
    let quotes = named
        || current.is_some_and(|name| imported_printer(model, name))
        || (follows
            && model
                .default_target()
                .is_some_and(|n| imported_printer(model, n)));
    match pin(input, model, catalog) {
        Ok((mut outcome, imported)) => {
            outcome.quotes_outside_text = quotes || imported;
            Ok(outcome)
        }
        Err(err) if quotes => Err(err.quoting_outside_text()),
        Err(err) => Err(err),
    }
}

/// [`set_target`]'s work: the outcome, and whether the target it pins is
/// an imported printer's.
fn pin(
    input: &SetTargetInput,
    model: &ProjectState,
    catalog: &Catalog,
) -> Result<(Outcome, bool), ToolError> {
    let part = input.part.as_ref().map(|p| p.as_str());
    if let Some(part) = part
        && model.part(part).is_none()
    {
        return Err(ToolError::invalid(
            "part",
            format!("there is no part {part:?}"),
        ));
    }
    if let Some(part) = part {
        if input.bought == Some(false) && !model.is_bought(part) {
            let why = format!("{part} is a part to print already");
            return Err(ToolError::invalid("bought", why).in_part(part));
        }
        let names_a_target = input.names_a_choice() || input.follow_default == Some(true);
        if input.bought.is_none() && names_a_target {
            crate::references::to_print(model, part)?;
        }
        // The word alone: what the part was made for stays as it is.
        if let Some(bought) = input.bought
            && !names_a_target
            && input.refresh != Some(true)
        {
            return Ok((marked(model, part, bought)?, false));
        }
    }
    let current_name = match part {
        Some(part) => model.target_of(part),
        None => model.default_target(),
    };
    let current = current_name.map(|name| (name, pinned(model, name)));
    let refresh = input.refresh == Some(true);
    // `refresh` alone is about values: the target keeps its name, and a
    // part that follows the default still does.
    let only_values = refresh && !input.names_a_choice();

    let mut change = ChangeSet::default();
    let (name, target) = if input.follow_default == Some(true) {
        default_for(part.unwrap_or_default(), model)?
    } else {
        let selection = match &current {
            Some((_, Ok(target))) => Some(target.selection()),
            Some((name, Err(_))) => model.target(name).and_then(Selection::read),
            None => None,
        };
        let wanted_change = SelectionChange {
            printer: input.printer.clone(),
            nozzle_mm: input.nozzle_mm,
            nozzle_material: input.nozzle_material.map(Into::into),
            plate: input.plate.clone(),
            material: input.material.clone(),
        };
        // A damaged target whose choices do not read either is no start.
        if let (None, Some((_, Err(why)))) = (&selection, &current)
            && (input.printer.is_none() || input.material.is_none())
        {
            return Err(ToolError::invalid(
                "printer",
                format!("{why}; name the printer and the material to set it again"),
            ));
        }
        let known = if refresh {
            catalog.clone()
        } else {
            let pinned = model
                .targets()
                .filter_map(|(name, value)| Target::read(name, value).ok());
            catalog.with_pinned(pinned)
        };
        let wanted = known
            .select(selection.as_ref(), &wanted_change)
            .map_err(refused)?;
        let held = held(model, &wanted, current_name);
        match held {
            Some(held) if !refresh => held,
            held => {
                let target = known.resolve(&wanted).map_err(refused)?;
                let name = match (current_name, held) {
                    // Set again where it stands, a damaged entry too.
                    (Some(name), _) if only_values => name.to_string(),
                    (_, Some((name, _))) => name,
                    (_, None) => free_name(model, &target),
                };
                let value = serde_json::to_value(&target)
                    .map_err(|e| ToolError::denied(format!("the target cannot be written: {e}")))?;
                change = change.set_target(&name, value);
                (name, target)
            }
        }
    };
    change = match part {
        Some(part) if only_values && model.own_target(part).is_none() => match input.bought {
            Some(bought) => change.set_part(part, said(model, part, bought)?),
            None => change,
        },
        Some(part) => {
            let own = (input.follow_default != Some(true)).then_some(name.as_str());
            let mut graph = retargeted(model, part, own)?;
            if let Some(bought) = input.bought {
                say(&mut graph, model, part, bought);
            }
            change.set_part(part, graph)
        }
        None => change.set_default_target(Some(&name)),
    };

    let mut after = model.clone();
    after
        .apply(&change)
        .map_err(|e| ToolError::invalid("printer", e.to_string()))?;
    change = without_unused(change, model, &after);
    let parts: Vec<String> = after
        .part_ids()
        .filter(|id| {
            let said = model.is_bought(id) != after.is_bought(id);
            said || values_for(model, id) != values_for(&after, id)
        })
        .map(str::to_string)
        .collect();

    let mut outcome = Outcome::measured(&TargetMeasure {
        bought: input.bought,
        target: Some(name.clone()),
        made_for: Some(target.made_for()),
        was: current.and_then(|(_, target)| Some(target.ok()?.made_for())),
        fit_source: Some(source_of(&after, &name, &target.fit_table)),
        parts: parts.clone(),
        sizes: SizeMeasure::of(&fits::moved_sizes(model, &after)),
    });
    if !target.fit_table.is_calibrated() {
        let mut warning = Warning::new("FIT_UNCALIBRATED")
            .saying("the fit table is a default, not measured on the user's printer (F-501)");
        warning.part = part.map(str::to_string);
        outcome.warnings.push(warning);
    }
    outcome.affected = parts;
    outcome.affected.extend(part.map(str::to_string));
    // A calibration without the steel pin's row, say, leaves the size of an
    // insert's hole open (F-501).
    for (part, uses) in fits::uses(&after) {
        let open = |f: &&FitUse| f.target == name && f.on_calibration && !f.is_calibrated();
        if let Some(fit) = uses.iter().find(open)
            && outcome.affected.contains(&part)
        {
            let warning = uncalibrated(&part, &fit.feature, fit);
            outcome.warnings.push(warning);
        }
    }
    outcome.change = serde_json::to_value(&change).ok();
    Ok((outcome, target.printer.imported.is_some()))
}

/// What [`pin`] answers when the call says alone whether `part` is bought.
fn marked(model: &ProjectState, part: &str, bought: bool) -> Result<Outcome, ToolError> {
    // A joint's loose pin may be bought, and a piece is its whole's to say.
    if let Some(whole) = pieces::whole(model, part) {
        return Err(ToolError::invalid(
            "part",
            format!("{part} is a piece of {whole}, which is cut to be printed"),
        )
        .in_part(part));
    }
    if bought && pieces::is_split(model, part) {
        return Err(ToolError::invalid(
            "bought",
            format!("{part} is cut into pieces to print: take its cuts out first"),
        )
        .in_part(part));
    }
    if bought && !crate::references::is_made(model, part) && !model.is_bought(part) {
        return Err(ToolError::invalid(
            "bought",
            format!(
                "{part} is a component or a model to design around, and nobody prints it already"
            ),
        )
        .in_part(part));
    }
    let change = ChangeSet::default().set_part(part, said(model, part, bought)?);
    let mut after = model.clone();
    after
        .apply(&change)
        .map_err(|err| ToolError::invalid("bought", err.to_string()))?;
    // A mirror image is bought with its original.
    let parts: Vec<String> = after
        .part_ids()
        .filter(|id| model.is_bought(id) != after.is_bought(id))
        .map(str::to_string)
        .collect();
    let mut outcome = Outcome::measured(&TargetMeasure {
        bought: Some(bought),
        target: None,
        made_for: None,
        was: None,
        fit_source: None,
        parts: parts.clone(),
        sizes: Vec::new(),
    });
    outcome.affected = parts;
    outcome.change = serde_json::to_value(&change).ok();
    Ok(outcome)
}

/// The graph of `part`, which now says whether it is bought.
fn said(model: &ProjectState, part: &str, bought: bool) -> Result<Value, ToolError> {
    let mut graph = retargeted(model, part, model.own_target(part))?;
    say(&mut graph, model, part, bought);
    Ok(graph)
}

/// Writes into `graph` whether `part` is bought. Only the yes needs a word,
/// and the no of an image whose original is bought.
fn say(graph: &mut Value, model: &ProjectState, part: &str, bought: bool) {
    let follows = pieces::follows(model, part).is_some_and(|other| model.is_bought(other));
    let Some(fields) = graph.as_object_mut() else {
        return;
    };
    if bought == follows {
        fields.remove("bought");
    } else {
        fields.insert("bought".into(), json!(bought));
    }
}

/// Where the numbers of the parts made for target `name` come from, which
/// pins `table`: `estimated:<printer>/<material>` when one of them uses a
/// value the calibration has not measured yet (F-501).
pub(crate) fn source_of(model: &ProjectState, name: &str, table: &FitTable) -> String {
    let open: Vec<FitValue> = fits::uses(model)
        .into_iter()
        .flat_map(|(_, uses)| uses)
        .filter(|f| f.target == name)
        .flat_map(|f| f.open)
        .collect();
    table.fit_source_of(&open)
}

/// The project's default target, for a part that drops its own.
fn default_for(part: &str, model: &ProjectState) -> Result<(String, Target), ToolError> {
    let refuse = |message: String| ToolError::invalid("follow_default", message);
    if model.own_target(part).is_none() {
        return Err(refuse(format!(
            "part {part:?} has no target of its own, so it follows the project's default already"
        )));
    }
    let name = model
        .default_target()
        .ok_or_else(|| refuse("the project has no default target to follow".into()))?;
    let target = pinned(model, name).map_err(|e| refuse(e.to_string()))?;
    Ok((name.to_string(), target))
}

/// A target the project has already for these choices: the `current` one
/// where it has them, so a call never moves to another entry with the same
/// choices and other values.
fn held(
    model: &ProjectState,
    wanted: &Selection,
    current: Option<&str>,
) -> Option<(String, Target)> {
    let current = current.and_then(|name| Some((name, model.target(name)?)));
    current
        .into_iter()
        .chain(model.targets())
        .find_map(|(name, value)| {
            let target = Target::read(name, value).ok()?;
            (target.selection() == *wanted).then(|| (name.to_string(), target))
        })
}

/// The name `targets.lock` gets a new target under: the one its choices
/// make. When the file holds other choices under it, as after a hand edit,
/// a number follows. A target that cannot be read gives up its name.
fn free_name(model: &ProjectState, target: &Target) -> String {
    let base = target.name();
    let mut name = base.clone();
    let mut n = 2u32;
    while model
        .target(&name)
        .is_some_and(|value| Target::read(&name, value).is_ok())
    {
        name = format!("{base}_{n}");
        n += 1;
    }
    name
}

/// The part's graph with `target` as its own, or with none.
fn retargeted(
    model: &ProjectState,
    part: &str,
    target: Option<&str>,
) -> Result<Value, ToolError> {
    let mut graph = model.part(part).cloned().unwrap_or_default();
    let fields = graph
        .as_object_mut()
        .ok_or_else(|| ToolError::invalid("part", format!("part {part:?} is not a graph")))?;
    match target {
        Some(name) => fields.insert("target".into(), json!(name)),
        None => fields.remove("target"),
    };
    Ok(graph)
}

/// `change`, which turns `before` into `after`, also taking out each
/// target it leaves nothing made for.
pub(crate) fn without_unused(
    mut change: ChangeSet,
    before: &ProjectState,
    after: &ProjectState,
) -> ChangeSet {
    for unused in in_use(before).difference(&in_use(after)) {
        if before.target(unused).is_some() {
            change = change.remove_target(unused);
        }
    }
    change
}

/// The names of the targets something is made for: the project's default,
/// and each part's own.
pub(crate) fn in_use(model: &ProjectState) -> BTreeSet<String> {
    model
        .part_ids()
        .filter_map(|id| model.own_target(id))
        .chain(model.default_target())
        .map(str::to_string)
        .collect()
}

/// The target a part is made for with its values, to tell whether a change
/// touches the part.
fn values_for<'m>(model: &'m ProjectState, part: &str) -> Option<(&'m str, Option<&'m Value>)> {
    let name = model.target_of(part)?;
    Some((name, model.target(name)))
}

/// A choice that does not fit names the call's own field.
pub(crate) fn refused(err: Error) -> ToolError {
    match err {
        Error::Choice { field, message } => ToolError::invalid(field, message),
        other => ToolError::invalid("printer", other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use acw_print::Catalog;

    use super::*;

    /// NF-03: what was read of a target stands while the model holds its
    /// values, and no longer.
    #[test]
    fn a_target_is_read_again_when_its_values_change() {
        let catalog = Catalog::builtin().unwrap();
        let selection = catalog.default_selection("bambu-lab-p1s").unwrap();
        let target = catalog.resolve(&selection).unwrap();
        let mut value = serde_json::to_value(&target).unwrap();
        let mut model = ProjectState::new();
        let set = |value: &Value| ChangeSet::default().set_target("printer", value.clone());
        model.apply(&set(&value)).unwrap();
        for _ in 0..2 {
            assert_eq!(pinned(&model, "printer").unwrap(), target);
        }
        let before = model.clone();
        value["fit_table"]["hole_shrink_mm"] = json!(0.31);
        model.apply(&set(&value)).unwrap();
        let now = pinned(&model, "printer").unwrap();
        assert_eq!(now.fit_table.hole_shrink_mm, 0.31);
        assert_eq!(pinned(&before, "printer").unwrap(), target);
        // One that cannot be read says so each time.
        value["fit_table"] = json!("gone");
        model.apply(&set(&value)).unwrap();
        for _ in 0..2 {
            assert!(pinned(&model, "printer").is_err());
        }
    }
}

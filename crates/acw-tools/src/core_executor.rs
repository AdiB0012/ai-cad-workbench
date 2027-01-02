//! The tools the core runs itself, without a worker (Appendix A: executor
//! `core`). Each one reads the model and proposes a change set; none
//! changes the model (architecture, rule 3).
//!
//! The modeling tools run here too: those that add a feature, change a
//! sketch or create a part ([`crate::add`]), delete a feature or a part
//! ([`crate::delete`]), or set a name ([`crate::naming`]) or an alias
//! ([`crate::alias`]). The core
//! proposes the change, and the rebuild gate builds it on the geometry
//! worker and measures it. The tools that read the kernel's shapes,
//! `measure`, `find_faces` and `export`, go to the worker from the command
//! path.
//! A tool without an executor is refused with `DENIED`, naming the tool.

use std::collections::{BTreeMap, BTreeSet};

use acw_core::error::Fault;
use acw_core::interface::taken_by;
use acw_core::mirrored::Mirrored;
use acw_core::pieces::{self, PieceOf};
use acw_core::{Author, ChangeSet, Intent, ProjectState, Why, display, expr};
use serde_json::{Map, Value, json};

use crate::add;
use crate::alias;
use crate::assembly;
use crate::component;
use crate::decisions;
use crate::delete;
use crate::envelope::Outcome;
use crate::error::{ErrorCode, ToolError};
use crate::gears;
use crate::interfaces;
use crate::motion;
use crate::naming;
use crate::orientation;
use crate::parameter;
use crate::policy::{Actor, Context};
use crate::project_plan;
use crate::references;
use crate::registry::Executor;
use crate::resolution;
use crate::scale;
use crate::steering;
use crate::target;
use crate::tools::submit_plan::SubmitPlanInput;
use crate::tools::{Call, Detail, GetModelSummaryInput, SetParameterInput};
use crate::versions;

/// Runs `get_model_summary`, `set_parameter`, `set_feature`, `record_print`,
/// `ask_questions`, `submit_plan`, the two tools of the project plan and
/// the two of the project's memory, the modeling tools of Appendix A, 3.3
/// that have full definitions, `set_skeleton`, `place_part`,
/// `set_moving_joint`, the two of the interfaces, and the manufacturing tools that add a feature. The measurements of `set_feature` and
/// of every tool that adds a feature, but a sketch, come from the rebuild
/// that checks its change (`Outcome::measure_from`).
///
/// It has no library, so `set_target` pins built-in data alone. The app
/// runs the same tools through a [`target::LibraryExecutor`].
pub struct CoreExecutor;

impl Executor for CoreExecutor {
    fn run(&self, call: &Call, ctx: &Context, model: &ProjectState) -> Result<Outcome, ToolError> {
        match call {
            Call::GetModelSummary(input) => Ok(summary(input, model)?),
            Call::SetParameter(input) => set_parameter(input, ctx, model),
            // The user's own names for sizes (F-102).
            Call::RenameParameter(input) => parameter::rename_parameter(input, model),
            Call::DeleteParameter(input) => parameter::delete_parameter(input, model),
            Call::MakeParameter(input) => parameter::make_parameter(input, ctx, model),
            Call::SetFeature(input) => {
                let set = crate::edit::set_feature(input, ctx, model, &builtin_components()?)?;
                crate::swap::follow(set, input.part.as_str(), ctx, model, self)
            }
            // The turn ends and waits for the answers; nothing changes.
            Call::AskQuestions(_) => Ok(Outcome::measured(&json!({}))),
            Call::SubmitPlan(input) => Ok(submit_plan(input)),
            // The turn loop held it against the plan and the build before it
            // ran; the card waits for the user (F-204).
            Call::CorrectChecks(input) => {
                let ids: Vec<&str> = input.checks.iter().map(|check| check.id.as_str()).collect();
                Ok(Outcome::measured(&json!({ "proposed": ids })))
            }
            // The project plan (F-901): what is proposed waits on a card, and
            // what the user says is kept.
            Call::ProposeProjectPlan(input) => project_plan::propose(input, model),
            Call::SetProjectPlan(input) => project_plan::set(input),
            // The project's memory (F-212), the same way.
            Call::ProposeDecision(input) => decisions::propose(input, model),
            Call::SetDecisions(input) => decisions::set(input, model),
            // What things on the shopping list cost (F-409).
            Call::SetPrices(input) => crate::shopping::set_prices(input, model),
            // What a project starts from, and the rules that come with it
            // (F-413).
            Call::StartLayout(input) => {
                crate::layouts::start(input, ctx, model, &builtin_components()?, &[])
            }
            Call::SetLayoutRule(input) => crate::layouts::set_rule(input, model),
            // Modeling (F-101, F-107).
            Call::AddSketch(input) => add::add_sketch(input, ctx, model),
            Call::EditSketch(input) => add::edit_sketch(input, ctx, model),
            Call::AddExtrude(input) => add::feature("extrude", input, ctx, model),
            Call::AddRevolve(input) => add::feature("revolve", input, ctx, model),
            Call::AddFillet(input) => add::feature("fillet", input, ctx, model),
            Call::AddChamfer(input) => add::feature("chamfer", input, ctx, model),
            Call::AddShell(input) => add::feature("shell", input, ctx, model),
            Call::AddPattern(input) => add::pattern(input, ctx, model),
            Call::AddHole(input) => add::hole(input, ctx, model),
            Call::AddPin(input) => add::pin("pin", input, ctx, model),
            Call::AddAlignmentPin(input) => add::pin("alignment_pin", input, ctx, model),
            Call::AddDovetail(input) => add::dovetail(input, ctx, model),
            Call::AddSnapFit(input) => add::snap_fit(input, ctx, model),
            Call::AddMirror(input) => add::feature("mirror", input, ctx, model),
            Call::AddLoft(input) => add::feature("loft", input, ctx, model),
            Call::AddSweep(input) => add::feature("sweep", input, ctx, model),
            Call::AddBoolean(input) => add::feature("boolean", input, ctx, model),
            Call::AddText(input) => add::text(input, ctx, model),
            // Gears and gear pairs (F-410).
            Call::AddGear(input) => gears::add_gear(input, ctx, model),
            Call::GearMesh(input) => gears::gear_mesh(input, ctx, model),
            // Standard parts (F-401).
            Call::AddStandardPart(input) => add::standard_part(input, ctx, model),
            // Bought components (F-404), from the built-in ones alone.
            Call::FindComponents(input) => Ok(component::find(input, &builtin_components()?)),
            Call::AddComponent(input) => component::add(input, ctx, model, &builtin_components()?),
            // Files the user brings in (F-700, F-704, F-709, F-103).
            Call::KeepReference(input) => references::keep(input, model),
            Call::AddImport(input) => references::add(input, ctx, model),
            Call::SetBlueprint(input) => references::set_blueprint(input, model),
            // Lines traced on them, and a body along the lines (F-101).
            Call::TraceLine(input) => crate::traced::trace(input, ctx, model),
            Call::AddTracedBody(input) => crate::traced_body::add(input, ctx, model),
            Call::SetScale(input) => scale::set_scale(input, model),
            // How fine the exports are (F-702).
            Call::SetExportResolution(input) => Ok(resolution::set(*input)),
            // Its name, or that it is gone; the other tools of a variant read
            // a kept version (F-114).
            Call::ChangeVariant(input) => versions::change(input, model),
            Call::DeleteFeature(input) => delete::delete_feature(input, ctx, model),
            Call::SetName(input) => naming::set_name(input, model),
            Call::PrintWithSupports(input) => crate::acceptance::print_with_supports(model, input),
            Call::SetAlias(input) => alias::set_alias(input, model),
            // The skeleton and the placed parts (F-111, F-117).
            Call::SetSkeleton(input) => assembly::set_skeleton(input, ctx, model),
            Call::SetSteering(input) => steering::set_steering(input, ctx, model),
            // What two parts share where they meet (F-118).
            Call::SetInterface(input) => interfaces::set_interface(input, ctx, model),
            Call::ApplyInterface(input) => interfaces::apply_interface(input, ctx, model),
            Call::PlacePart(input) => {
                let placed = assembly::place_part(input, ctx, model, &builtin_components()?)?;
                crate::swap::follow(placed, input.part.as_str(), ctx, model, self)
            }
            // What moves between them (F-111).
            Call::SetMovingJoint(input) => motion::set_moving_joint(input, ctx, model),
            Call::SetClearance(input) => Ok(crate::collisions::set_clearance(input)),
            // What the user pushes and connects for the balance (F-406).
            Call::NudgePart(input) => crate::balance::nudge_part(input, model),
            Call::SetCable(input) => crate::balance::set_cable(input, model),
            Call::CreatePart(input) => add::create_part(input, model),
            // Whole parts to start from (F-100, ACW-150).
            Call::FindReadyParts(input) => crate::ready::find(input, ctx, model, self),
            Call::AddReadyPart(input) => crate::ready::add(input, ctx, model, self),
            // How a part lies on the plate (F-506).
            Call::SetOrientation(input) => orientation::set_orientation(input, model),
            // Manufacturing targets (F-800), from the built-in data alone.
            Call::SetTarget(input) => {
                let catalog =
                    acw_print::Catalog::builtin().map_err(|e| ToolError::denied(e.to_string()))?;
                target::set_target(input, model, &catalog)
            }
            // Built-in data holds no calibration, so nothing moves: the
            // app's library executor has the user's (F-501).
            Call::ApplyCalibration(input) => {
                let catalog =
                    acw_print::Catalog::builtin().map_err(|e| ToolError::denied(e.to_string()))?;
                crate::calibration::apply_calibration(input, model, &catalog)
            }
            Call::DeletePart(input) => delete::delete_part(input, ctx, model),
            // The user's word that a part was printed (F-903).
            Call::RecordPrint(input) => crate::print_record::record_print(input, model),
            Call::RecordPlate(input) => crate::print_record::record_plate(input, model),
            Call::RecordTestPiece(input) => crate::test_piece::record_test_piece(input, model),
            // What went wrong with one (F-907).
            Call::ReportFailure(input) => crate::print_record::report_failure(input, model),
            // How the print fits, and what follows from it (F-904).
            Call::ReportFit(input) => crate::fit_feedback::report_fit(input, model),
            // What a fit comes to, before a feature uses it (F-501, F-503).
            Call::GetFit(input) => crate::explain::get_fit(input, model),
            // Which filament suits a part (F-502), of the built-in ones.
            Call::SuggestMaterial(input) => {
                let catalog =
                    acw_print::Catalog::builtin().map_err(|e| ToolError::denied(e.to_string()))?;
                crate::filament::suggest(input, model, &catalog)
            }
            Call::ProposeFitCorrection(input) => {
                let catalog =
                    acw_print::Catalog::builtin().map_err(|e| ToolError::denied(e.to_string()))?;
                crate::fit_feedback::propose_fit_correction(input, ctx, model, &catalog)
            }
            other => Err(no_executor(other)),
        }
    }
}

/// The components that ship with the app.
fn builtin_components() -> Result<Vec<acw_rules::component::Component>, ToolError> {
    acw_rules::component::builtin().map_err(|e| ToolError::denied(e.to_string()))
}

/// The refusal of a tool this build cannot run yet (architecture,
/// "Executors").
pub(crate) fn no_executor(call: &Call) -> ToolError {
    ToolError::denied(format!(
        "{} has no executor in this build",
        call.spec().id()
    ))
}

/// Who wrote an intent: the user's own hand edit, or a model.
pub(crate) fn author(actor: Actor) -> Author {
    if actor.is_model() {
        Author::Ai
    } else {
        Author::User
    }
}

pub(crate) fn invalid(field: &str, message: impl Into<String>) -> ToolError {
    ToolError::invalid(field, message)
}

fn set_parameter(
    input: &SetParameterInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let name = input.name.as_str();
    if model.params().source(name).is_none() {
        parameter::check_new_name(name).map_err(|why| invalid("name", why))?;
    }
    let before = model.params().evaluate();
    // A plain number for a length is in mm, one for an angle in degrees, as
    // in a feature's field. It is stored with its unit (NF-21).
    let value = before
        .value(name)
        .and_then(|was| expr::with_unit(input.value.as_str(), was.dimension))
        .unwrap_or_else(|| input.value.as_str().to_string());
    let mut change = ChangeSet::default().set_parameter(name, &value);
    if let Some(intent) = &input.intent {
        change = change.add_intent(
            &parameter::intent_record(name),
            Intent {
                part: None,
                feature: None,
                text: intent.as_str().to_string(),
                author: author(ctx.actor),
                // The command path stamps the time; a tool has no clock
                // (NF-09).
                at: String::new(),
            },
        );
    }
    let mut after = model.clone();
    after.apply(&change).map_err(|e| {
        let field = if matches!(e, acw_core::Error::BadName { .. }) {
            "name"
        } else {
            "value"
        };
        ToolError::invalid_value(field, &e)
    })?;
    let evaluation = after.params().evaluate();
    if let Some(err) = evaluation.errors.get(name) {
        return Err(ToolError::invalid_value("value", err));
    }
    // A change that breaks a parameter that worked is refused, naming it.
    for (other, err) in &evaluation.errors {
        if !before.errors.contains_key(other) {
            let mut refused = invalid("value", format!("{other} would fail: {err}"));
            // A lock that is too large is this value's own fault (F-412).
            if matches!(err, acw_core::Error::Steering(_)) {
                refused.why = Why::of(err);
            }
            return Err(refused);
        }
    }
    let Some(value) = evaluation.value(name) else {
        return Err(invalid("value", "the value did not resolve"));
    };
    let Some(unit) = parameter::unit_of(value) else {
        return Err(invalid(
            "value",
            format!(
                "a parameter is a length, an angle or a plain number, not {}",
                value.dimension
            ),
        ));
    };
    let changed = after.params().dependents(name);
    let used_by = features_using(&after, &changed);
    let mut measure = json!({
        "value_resolved": value.value,
        "unit": unit,
        "used_by": used_by,
    });
    // F-119: what hangs on it beside the features.
    let layout = layout_using(&after, &changed);
    for (field, names) in [
        ("elements", layout.elements),
        ("interfaces", layout.interfaces),
        ("places", layout.places),
        ("joints", layout.joints),
    ] {
        if !names.is_empty() {
            measure[field] = json!(names);
        }
    }
    let mut outcome = Outcome::measured(&measure);
    outcome.affected = used_by
        .iter()
        .filter_map(|f| f.split_once('/').map(|(part, _)| part.to_string()))
        .collect();
    outcome.change = serde_json::to_value(&change).ok();
    Ok(outcome)
}

/// The feature fields that hold quantities: expressions with units
/// (Appendix B, `quantity`, `count` and `point`). Only these are read for
/// parameter names, so an operation such as `cut` or an entity id is never
/// taken for a parameter of the same name. A test holds the list against
/// the add tools' schemas, so a new field cannot be missed.
pub const QUANTITY_FIELDS: [&str; 44] = [
    "across_corners",
    "across_flat",
    "across_flats",
    "angle",
    "at",
    "at_size",
    "backlash",
    "between_centres",
    "centre",
    "chord",
    "corner_radius",
    "count",
    "d",
    "depth",
    "diameter",
    "diametral_pitch",
    "distance",
    "distance2",
    "end_angle",
    "from",
    "height",
    "hinge",
    "leading_edge",
    "length",
    "offset",
    "module",
    "per_side",
    "points",
    "pressure_angle",
    "radius",
    "sides",
    "spacing",
    "start_angle",
    "teeth",
    "thickness",
    "through",
    "tip",
    "to",
    "toward",
    "trailing_edge",
    "turn",
    "undercut",
    "wall",
    "width",
];

/// The word a hole's depth and a cut's distance take in place of a quantity.
pub(crate) const THROUGH: &str = "through";

/// The features, as `part/feature`, whose quantity fields use any of
/// `names`, at any depth of the feature.
pub fn features_using(model: &ProjectState, names: &BTreeSet<String>) -> Vec<String> {
    let mut found = BTreeSet::new();
    let uses_any = |text: &str| {
        acw_core::expr::parse(text).is_ok_and(|e| e.names().iter().any(|n| names.contains(n)))
    };
    for part in model.part_ids() {
        // F-803: where a part is cut may follow a parameter too.
        let split = model.part(part).and_then(pieces::Split::read);
        for cut in split.into_iter().flat_map(|split| split.cuts) {
            if uses_any(&cut.at) {
                found.insert(format!("{part}/{}", cut.id));
            }
        }
        // A part that follows another one has the other's features.
        for feature in pieces::own(model, part) {
            let Some(id) = feature.get("id").and_then(Value::as_str) else {
                continue;
            };
            let mut uses = false;
            rewrite_quantities(&mut feature.clone(), &mut |text| {
                uses |= uses_any(text);
                None
            });
            if uses {
                found.insert(format!("{part}/{id}"));
            }
        }
    }
    found.into_iter().collect()
}

/// What of the project's layout uses any of a set of parameters in its
/// expressions (F-117, F-118).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LayoutUses {
    /// The elements of the skeleton.
    pub elements: Vec<String>,
    /// The interfaces.
    pub interfaces: Vec<String>,
    /// The places, by their offset or turn.
    pub places: Vec<String>,
    /// The moving joints, by how far they go.
    pub joints: Vec<String>,
}

impl LayoutUses {
    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
            && self.interfaces.is_empty()
            && self.places.is_empty()
            && self.joints.is_empty()
    }
}

/// What of the layout uses any of `names`.
pub fn layout_using(model: &ProjectState, names: &BTreeSet<String>) -> LayoutUses {
    let uses = |quantities: Vec<(String, &str)>| {
        quantities.iter().any(|(_, text)| {
            acw_core::expr::parse(text).is_ok_and(|e| e.names().iter().any(|n| names.contains(n)))
        })
    };
    let elements = model
        .skeleton()
        .filter(|(_, element)| uses(element.quantities()))
        .map(|(name, _)| name.to_string())
        .collect();
    let places = model
        .placements()
        .filter(|(_, placement)| uses(placement.quantities()))
        .map(|(id, _)| id.to_string())
        .collect();
    let interfaces = model
        .interfaces()
        .filter(|(_, interface)| uses(interface.quantities()))
        .map(|(name, _)| name.to_string())
        .collect();
    let joints = motion::joints_that(model, |joint| uses(joint.quantities()));
    LayoutUses {
        elements,
        interfaces,
        places,
        joints,
    }
}

/// Calls `f` with the text of every quantity in `value`, a feature or a
/// piece of one, at any depth, and puts the text `f` gives in its place,
/// if it gives one.
pub(crate) fn rewrite_quantities(value: &mut Value, f: &mut impl FnMut(&str) -> Option<String>) {
    fn write(item: &mut Value, f: &mut impl FnMut(&str) -> Option<String>) {
        if let Some(new) = item.as_str().and_then(f) {
            *item = Value::String(new);
        }
    }
    match value {
        Value::Object(map) => {
            for (key, item) in map {
                let quantity = QUANTITY_FIELDS.contains(&key.as_str());
                match item {
                    // A hole or a cut that goes through has a word for it.
                    Value::String(text)
                        if matches!(key.as_str(), "depth" | "distance") && text == THROUGH => {}
                    Value::String(_) if quantity => write(item, f),
                    Value::Array(items) if quantity && items.iter().all(Value::is_string) => {
                        items.iter_mut().for_each(|v| write(v, f));
                    }
                    // The points of a spline.
                    Value::Array(points) if quantity && points.iter().all(Value::is_array) => {
                        let points = points.iter_mut().filter_map(Value::as_array_mut);
                        points.flatten().for_each(|v| write(v, f));
                    }
                    other => rewrite_quantities(other, f),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| rewrite_quantities(v, f)),
        _ => {}
    }
}

/// What the features of `part` were made with, by their ids, or `only` that
/// one: the feature's type, its inputs as `set_feature` takes them, and
/// whether it is suppressed. A call's result says what the call made and not
/// what the part holds, so this is where a model reads it (F-307).
fn feature_inputs(
    part: &str,
    only: Option<&str>,
    model: &ProjectState,
) -> Result<Value, ToolError> {
    let features = model
        .part(part)
        .and_then(|graph| graph.get("features"))
        .and_then(Value::as_array);
    let inputs: Map<String, Value> = features
        .into_iter()
        .flatten()
        .filter_map(|feature| {
            let id = feature.get("id")?.as_str()?;
            if only.is_some_and(|only| only != id) {
                return None;
            }
            let mut inputs = crate::edit::to_input(feature);
            let fields = inputs.as_object_mut()?;
            fields.remove("id");
            for kept in ["type", "suppressed"] {
                if let Some(value) = feature.get(kept) {
                    fields.insert(kept.into(), value.clone());
                }
            }
            Some((id.to_string(), inputs))
        })
        .collect();
    match only {
        Some(only) if inputs.is_empty() => Err(invalid(
            "feature",
            format!("{part} has no feature {only:?}"),
        )),
        _ => Ok(Value::Object(inputs)),
    }
}

fn summary(input: &GetModelSummaryInput, model: &ProjectState) -> Result<Outcome, ToolError> {
    let detail = input.level();
    let parts: Vec<&str> = match &input.part {
        Some(part) if model.part(part.as_str()).is_none() => {
            return Err(invalid(
                "part",
                format!("there is no part {:?}", part.as_str()),
            ));
        }
        Some(part) => vec![part.as_str()],
        None => model.part_ids().collect(),
    };
    let mut out_parts = Vec::new();
    let mut warnings: Vec<Value> = Vec::new();
    // What the parts are made for (F-800): the project's default, and the
    // target of each part that has its own.
    // NF-12: an imported printer's name came from a slicer's file, so a
    // summary that quotes it, in a line or a warning, quotes outside text.
    let mut quotes_outside_text = false;
    let mut line = |name: &str| {
        quotes_outside_text |= target::imported_printer(model, name);
        match target::pinned(model, name) {
            Ok(target) => Some(target.made_for()),
            Err(err) => {
                let warning = json!({
                    "code": "TARGET_UNREADABLE", "target": name, "message": err.to_string()
                });
                if !warnings.contains(&warning) {
                    warnings.push(warning);
                }
                None
            }
        }
    };
    let made_for = model.default_target().and_then(&mut line);
    for part in parts {
        let mut entry = Map::new();
        entry.insert("part".into(), json!(part));
        // What the user calls it, where the id does not say so (D-03).
        if let Some(name) = model.part(part).and_then(display::given) {
            entry.insert("name".into(), json!(name));
        }
        if let Some(made_for) = model.own_target(part).and_then(&mut line) {
            entry.insert("made_for".into(), json!(made_for));
        }
        // Nobody prints it (F-404).
        if model.is_bought(part) {
            entry.insert("bought".into(), json!(true));
        }
        // The user's word, as an accepted warning is (F-900).
        if model.prints_with_supports(part) {
            entry.insert("printed_with_supports".into(), json!(true));
        }
        // How the part lies on the plate, once someone said (F-506).
        if let Some(orientation) = model.part(part).and_then(|g| g.get("orientation")) {
            entry.insert("orientation".into(), orientation.clone());
        }
        // F-101: its features are those of the part it follows.
        let link = model.part(part).and_then(Mirrored::read);
        if let Some(link) = &link {
            entry.insert("mirror_image_of".into(), json!(link.of));
            if !link.texts.is_empty() {
                entry.insert("texts".into(), json!(link.texts));
            }
        }
        // F-803: a piece's own features come after those of the whole part.
        let piece = model.part(part).and_then(PieceOf::read);
        if let Some(piece) = &piece {
            entry.insert("piece_of".into(), json!(piece.of));
        }
        if let Some(split) = model.part(part).and_then(pieces::Split::read) {
            let cuts = split.cuts.iter();
            let cuts = cuts.map(|c| json!({ "id": c.id, "across": c.across, "at": c.at }));
            entry.insert("cuts".into(), cuts.collect());
        }
        if detail != Detail::Outline && link.is_none() {
            let features = pieces::own(model, part).iter();
            let ids: Vec<Value> = features
                .clone()
                .filter_map(|f| f.get("id").cloned())
                .collect();
            entry.insert("features".into(), Value::Array(ids));
            let names: BTreeMap<&str, String> = features
                .filter_map(|f| Some((f.get("id")?.as_str()?, display::given(f)?)))
                .collect();
            if !names.is_empty() {
                entry.insert("feature_names".into(), json!(names));
            }
            // What the user traced on a blueprint, to build along (F-101).
            let traced = BTreeMap::from_iter(crate::traced::summary(model, part));
            if !traced.is_empty() {
                entry.insert("traced".into(), json!(traced));
            }
        }
        if detail == Detail::Inputs && link.is_none() {
            entry.insert(
                "inputs".into(),
                feature_inputs(part, input.feature.as_ref().map(|id| id.as_str()), model)?,
            );
        }
        out_parts.push(Value::Object(entry));
    }
    let params = model.params();
    let parameters: BTreeMap<&str, &str> = if detail == Detail::Outline {
        BTreeMap::new()
    } else {
        params
            .names()
            .filter_map(|n| params.source(n).map(|s| (n, s)))
            .collect()
    };
    let evaluation = params.evaluate();
    warnings.extend(evaluation.errors.iter().map(|(name, err)| {
        json!({ "code": "PARAMETER_ERROR", "parameter": name, "message": err.to_string() })
    }));
    // F-117: an element or a place that does not resolve says so here. Only
    // the rebuild gate knows whether a face that holds a part is there.
    for (name, element) in model.skeleton() {
        if let Err(err) = element.resolve(name, &evaluation) {
            warnings.push(json!({
                "code": "SKELETON_ERROR", "element": name, "message": err.to_string()
            }));
        }
    }
    for (name, interface) in model.interfaces() {
        if let Err(err) = interface.resolve(name, model, &evaluation) {
            warnings.push(json!({
                "code": "INTERFACE_ERROR", "interface": name, "message": err.to_string()
            }));
        }
    }
    for (place, placement) in model.placements() {
        if let Err(err) = placement.mount(place, model, &evaluation) {
            warnings.push(json!({
                "code": "PLACE_ERROR", "place": place, "part": placement.part,
                "message": err.to_string()
            }));
        }
    }
    // Whether the face is there that a joint is at, only the gate knows.
    for (name, joint) in model.joints() {
        if let Err(err) = joint.resolve(name, model, &evaluation) {
            warnings.push(json!({
                "code": "JOINT_ERROR", "joint": name, "message": err.to_string()
            }));
        }
    }
    if model.default_target().is_none() {
        warnings.push(json!({
            "code": "NO_TARGET",
            "message": "the project has no default manufacturing target; set_target gives it one"
        }));
    }
    // Face names and a part's lifecycle status come from the rebuild and
    // the lifecycle (F-106, F-900), which this build does not run yet. The
    // summary says so instead of leaving them out silently.
    if detail == Detail::Names {
        warnings.push(json!({
            "code": "FACE_NAMES_UNAVAILABLE",
            "message": "face names come from the rebuild, which this build does not run yet"
        }));
    }
    let mut measure = json!({
        "parts": out_parts,
        "parameters": parameters,
        "warnings": warnings,
    });
    if let Some(made_for) = made_for {
        measure["made_for"] = json!(made_for);
    }
    // F-103: what `scale` is worth in an expression.
    if model.one_to() != 1.0 {
        measure["scale"] = json!(acw_core::reference::ratio(model.one_to()));
    }
    if detail != Detail::Outline {
        let skeleton: BTreeMap<&str, String> = model
            .skeleton()
            .map(|(name, element)| (name, assembly::element_line(element)))
            .collect();
        let only = input.part.as_ref().map(|part| part.as_str());
        let places: BTreeMap<&str, String> = model
            .placements()
            .filter(|(_, placement)| only.is_none_or(|part| placement.part == part))
            .map(|(id, placement)| (id, assembly::place_line(placement)))
            .collect();
        if !skeleton.is_empty() {
            measure["skeleton"] = json!(skeleton);
        }
        if !places.is_empty() {
            measure["places"] = json!(places);
        }
        let interfaces: BTreeMap<&str, String> = model
            .interfaces()
            .map(|(name, interface)| (name, taken_by(model, name), interface))
            .filter(|(_, taken, _)| only.is_none_or(|part| taken.iter().any(|t| t.part == part)))
            .map(|(name, taken, interface)| (name, interfaces::interface_line(interface, &taken)))
            .collect();
        if !interfaces.is_empty() {
            measure["interfaces"] = json!(interfaces);
        }
        let moves = |place: &str| {
            let placement = model.placement(place);
            placement.is_some_and(|at| only.is_none_or(|part| at.part == part))
        };
        let joints: BTreeMap<&str, String> = model
            .joints()
            .filter(|(_, joint)| {
                only.is_none() || moves(&joint.moves) || joint.on.as_deref().is_some_and(moves)
            })
            .map(|(name, joint)| (name, motion::joint_line(joint)))
            .collect();
        if !joints.is_empty() {
            measure["joints"] = json!(joints);
        }
    }
    // F-901: what is to be built, also what does not exist yet. An entry
    // whose part is not among `parts` is planned.
    let plan = model.plan();
    if input.part.is_none() && !plan.is_empty() {
        measure["plan"] = if detail == Detail::Outline {
            let ids: Vec<&str> = plan.items.iter().map(|item| item.id.as_str()).collect();
            json!({ "items": ids })
        } else {
            json!(plan)
        };
    }
    // F-413: the slots that wait for a component and the rules to keep.
    if input.part.is_none() && !model.layout().is_empty() {
        measure["layout"] = crate::layouts::summary(model, detail == Detail::Outline);
    }
    Ok(Outcome {
        quotes_outside_text,
        ..Outcome::measured(&measure)
    })
}

/// The plan card's id: from the plan itself, so the same plan always gets
/// the same id (NF-09).
fn submit_plan(input: &SubmitPlanInput) -> Outcome {
    let text = serde_json::to_string(input).unwrap_or_default();
    // FNV-1a, 32 bits: a short, stable name, not a security hash.
    let mut hash: u32 = 0x811c_9dc5;
    for byte in text.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    Outcome::measured(&json!({ "plan": format!("plan-{hash:08x}") }))
}

/// A core error as the tool layer reports it.
pub fn from_core(err: acw_core::Error) -> ToolError {
    use acw_core::Error as E;
    if let E::Follows { part, original } = &err {
        return crate::mirrored::change_the_other("part", part, original);
    }
    if let E::Piece { part, whole } = &err {
        return crate::split::change_the_whole("part", part, whole);
    }
    let code = match err {
        E::Busy { .. } | E::Stale { .. } | E::NoWorkspace | E::UnknownSavepoint => {
            ErrorCode::Denied
        }
        E::NothingToUndo | E::NothingToRedo | E::Journal { .. } => ErrorCode::Denied,
        E::Reference { .. } => ErrorCode::RefNotFound,
        E::PlacementReference {
            fault:
                Fault::NoElement | Fault::NoInterface | Fault::NoFace | Fault::Mirrored | Fault::Across,
            ..
        }
        | E::JointReference {
            fault: Fault::NoElement | Fault::NoInterface | Fault::NoFace | Fault::NoPlace,
            ..
        }
        | E::Interface { gone: Some(_), .. } => ErrorCode::RefNotFound,
        E::PlacementReference {
            fault: Fault::SeveralFaces,
            ..
        }
        | E::JointReference {
            fault: Fault::SeveralFaces,
            ..
        } => ErrorCode::RefAmbiguous,
        _ => ErrorCode::InvalidInput,
    };
    let message = err.to_string();
    // A place or a joint takes nothing but typed values, so one that does not
    // resolve is mended by another value (F-111).
    let slip = matches!(
        err,
        E::Feature { slip: true, .. } | E::Placement { .. } | E::Joint { .. }
    );
    let why = Why::of(&err);
    // F-214: a feature's error names the part, the feature, the field and
    // the reference, so recovery can point at them.
    let (part, feature, field, reference, bare) = match err {
        E::Feature {
            part,
            feature,
            field,
            message,
            ..
        } => (part, feature, field, String::new(), message),
        E::Reference {
            part,
            feature,
            field,
            reference,
            message,
        } => (part, feature, field, reference, message),
        E::Placement {
            part,
            field,
            message,
            ..
        } => (part, String::new(), field, String::new(), message),
        E::PlacementReference {
            part,
            reference,
            fault,
            message,
            ..
        } => {
            let field = fault.field().to_string();
            (part, String::new(), field, reference, message)
        }
        E::Joint {
            part,
            field,
            message,
            ..
        } => (
            part.unwrap_or_default(),
            String::new(),
            field,
            String::new(),
            message,
        ),
        E::JointReference {
            part,
            field,
            reference,
            message,
            ..
        } => (
            part.map(String::from).unwrap_or_default(),
            String::new(),
            field.to_string(),
            reference,
            message,
        ),
        _ => {
            let mut out = ToolError::new(code, message);
            out.why = why;
            return out;
        }
    };
    let mut out = ToolError::new(code, message);
    if !part.is_empty() {
        out = out.in_part(part);
    }
    out.slip = slip;
    out.bare = Some(bare);
    out.why = why;
    if !feature.is_empty() {
        out = out.at_feature(feature);
    }
    if !reference.is_empty() {
        out = out.at_reference(reference);
    }
    if !field.is_empty() {
        out.field = Some(field);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tool the core cannot run, such as one of the worker's, is refused
    /// by name (architecture, "Executors"). Every tool of the registry has
    /// an executor on the command path; the core's refusal is what a new
    /// tool gets until its ticket adds one.
    #[test]
    fn a_tool_without_an_executor_is_refused_by_name() {
        let input = serde_json::from_value(json!({ "part": "plate" })).unwrap();
        let call = Call::MassProperties(input);
        let err = CoreExecutor
            .run(&call, &Context::user(), &ProjectState::new())
            .err()
            .unwrap();
        assert_eq!(err.code, ErrorCode::Denied);
        assert_eq!(
            err.message,
            "mass_properties@1 has no executor in this build"
        );
    }

    #[test]
    fn a_feature_error_names_its_place() {
        let err = from_core(acw_core::Error::Feature {
            part: "plate".into(),
            feature: "pocket".into(),
            field: "distance".into(),
            message: "it must be above zero".into(),
            slip: true,
            why: None,
        });
        assert!(err.slip);
        assert_eq!(err.bare.as_deref(), Some("it must be above zero"));
        assert_eq!(err.code, ErrorCode::InvalidInput);
        assert_eq!(err.part.as_deref(), Some("plate"));
        assert_eq!(err.feature.as_deref(), Some("pocket"));
        assert_eq!(err.field.as_deref(), Some("distance"));
        assert_eq!(err.reference, None);

        let err = from_core(acw_core::Error::Feature {
            part: "plate".into(),
            feature: String::new(),
            field: "aliases.top".into(),
            message: "m".into(),
            slip: false,
            why: None,
        });
        assert!(!err.slip);
        assert_eq!(err.feature, None);
        assert_eq!(err.field.as_deref(), Some("aliases.top"));
    }

    #[test]
    fn a_reference_to_a_suppressed_feature_is_not_found() {
        let err = from_core(acw_core::Error::Reference {
            part: "plate".into(),
            feature: "s2".into(),
            field: "on.face".into(),
            reference: "top".into(),
            message: "feature \"plate\" is suppressed".into(),
        });
        assert_eq!(err.code, ErrorCode::RefNotFound);
        assert_eq!(err.reference.as_deref(), Some("top"));
        assert_eq!(err.feature.as_deref(), Some("s2"));
        assert!(err.message.contains("suppressed"), "{}", err.message);
    }
}

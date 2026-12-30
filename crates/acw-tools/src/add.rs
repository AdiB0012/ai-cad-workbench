//! The modeling tools that add a feature or change a sketch (F-101,
//! F-107; Appendix A, 3.3). Hand edits, the agent and MCP clients run the
//! same code (F-902).
//!
//! An add tool's input names its fields with their units, and gives a
//! number or an expression as each value: `"distance_mm": 6` (Appendix A,
//! 2.1). The feature graph stores the same fields without the units, and
//! quantities as strings: `"distance": "6 mm"` (Appendix B, section 3).
//! The core writes the feature at the end of the part, with the type its
//! tool makes and the id of its intent record, and stores the record
//! (F-207).
//!
//! The rebuild gate then checks the part like any other change, so a
//! feature that names a face no earlier feature made, or that the kernel
//! cannot build, is refused at that feature (F-104, F-214). Its
//! measurements come from that rebuild (Appendix A, 2.2), except a
//! sketch's, which the core takes from the sketch itself ([`sketch`]).

use acw_core::fits::{FitUse, Fits, TailUse};
use acw_core::graph::{SnapEnd, SnapUse};
use acw_core::{ChangeSet, Intent, ProjectState, standard};
use acw_rules::snap;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::component;
use crate::core_executor::author;
use crate::drawing;
use crate::edit::{edit_record, plain_name, to_graph};
use crate::envelope::{FeatureAt, Outcome, Warning};
use crate::error::ToolError;
use crate::policy::Context;
use crate::sketch;
use crate::tools::AddHoleInput;
use crate::tools::add_dovetail::AddDovetailInput;
use crate::tools::add_pattern::AddPatternInput;
use crate::tools::add_pin::AddPinInput;
use crate::tools::add_sketch::AddSketchInput;
use crate::tools::add_snap_fit::AddSnapFitInput;
use crate::tools::add_standard_part::AddStandardPartInput;
use crate::tools::add_text::AddTextInput;
use crate::tools::create_part::{CreatePartInput, PartMeasure};
use crate::tools::edit_sketch::EditSketchInput;
use crate::types::{Entity, Shape};

/// The body a feature works on when it names none (Appendix B, 4.1).
pub(crate) const MAIN: &str = "main";

fn invalid(field: impl Into<String>, message: impl Into<String>) -> ToolError {
    ToolError::invalid(field, message)
}

/// A feature the core is about to add: the change set and the part it
/// changes.
pub(crate) struct Added {
    part: String,
    id: String,
    pub(crate) change: ChangeSet,
}

/// Add the feature `input` describes, of type `kind`, at the end of its
/// part. Its measurements come from the rebuild that checks the change.
pub fn feature<I: Serialize>(
    kind: &str,
    input: &I,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let added = added(kind, input, ctx, model)?;
    let warning = copies_on_default_fits(model, &added, input);
    let mut outcome = rebuilt(added, false);
    outcome.warnings.extend(warning);
    Ok(outcome)
}

/// `FIT_UNCALIBRATED` for a pattern or a mirror whose copies include a
/// hole by kind, or a joint's hole, slot or socket sized from a default fit
/// table (F-501): the copies are cut with the same numbers.
fn copies_on_default_fits<I: Serialize>(
    model: &ProjectState,
    added: &Added,
    input: &I,
) -> Option<Warning> {
    let fields = serde_json::to_value(input).ok()?;
    let copied: Vec<&str> = fields
        .get("features")?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    fit_warning(model, &added.part, &added.id, &added.change, &copied)
}

/// `FIT_UNCALIBRATED` at feature `at` of `part` when, after `change`, one
/// of the features `holes` takes its numbers from a default fit table
/// (F-501): a hole by kind, or a joint's hole, slot or socket. None when
/// every one is calibrated, or the part's request cannot be made: the gate
/// then says why.
pub(crate) fn fit_warning(
    model: &ProjectState,
    part: &str,
    at: &str,
    change: &ChangeSet,
    holes: &[&str],
) -> Option<Warning> {
    let mut after = model.clone();
    after.apply(change).ok()?;
    let values = after.params().evaluate();
    let build = acw_core::rebuild::part_build(&after, part, &values).ok()??;
    let fit = build
        .fits
        .iter()
        .find(|f| !f.is_calibrated() && holes.contains(&f.feature.as_str()))?;
    Some(uncalibrated(part, at, fit))
}

/// The warning that the numbers of `feature`, which `fit` gives, do not all
/// rest on the user's own printer: its target's fit table is a default, or
/// a calibration that has not measured one of them yet (F-501).
pub(crate) fn uncalibrated(part: &str, feature: &str, fit: &FitUse) -> Warning {
    Warning::new("FIT_UNCALIBRATED")
        .in_part(part)
        .at_feature(feature)
        .saying(format!(
            "the numbers of {feature:?} come from target {:?}, {} (F-501)",
            fit.target,
            fit.why_open()
        ))
}

/// `TRAILING_EDGE_THIN` for each wing in the sketch `id` whose tail is thinner
/// than the thinnest wall the part's target prints (F-101), as it is after
/// `change`: a given one, or that of a wing too small for a thicker one.
pub(crate) fn tail_warnings(
    model: &ProjectState,
    part: &str,
    id: &str,
    change: &ChangeSet,
) -> Vec<Warning> {
    let mut after = model.clone();
    if after.apply(change).is_err() {
        return Vec::new();
    }
    let values = after.params().evaluate();
    let Ok(Some(build)) = acw_core::rebuild::part_build(&after, part, &values) else {
        return Vec::new();
    };
    let thin = build.tails.iter().filter(|tail| tail.feature == id);
    let warning = |tail: &TailUse| {
        let wall = tail.too_thin_for()?;
        let mend = if tail.given {
            "leave trailing_edge_mm out to get that"
        } else {
            "the profile has no room for more; take a longer chord or a thicker profile"
        };
        let shown = |mm: f64| (mm * 1e3).round() / 1e3;
        Some(
            Warning::new("TRAILING_EDGE_THIN")
                .in_part(part)
                .at_feature(id)
                .saying(format!(
                    "the tail of wing {:?} is {} mm thick, and the thinnest wall that prints is \
                     {} mm: {mend}",
                    tail.wing,
                    shown(tail.thickness_mm),
                    shown(wall),
                )),
        )
    };
    thin.filter_map(warning).collect()
}

/// `add_pattern@1`: as [`feature`], and the number of copies, from the
/// pattern's count as the core resolves it.
pub fn pattern(
    input: &AddPatternInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let added = added("pattern", input, ctx, model)?;
    let copies = resolved_feature(model, &added).and_then(|f| {
        let layout = f.get("linear").or_else(|| f.get("polar"))?;
        let count = layout.get("count")?.as_u64()?;
        count.checked_sub(1)
    });
    let warning = copies_on_default_fits(model, &added, input);
    let mut outcome = rebuilt(added, false);
    outcome.warnings.extend(warning);
    if let Some(copies) = copies {
        outcome.measure.insert("copies".into(), json!(copies));
    }
    Ok(outcome)
}

/// `add_hole@1`: holes by kind (F-503). The rules engine turns the kind
/// and size into numbers from the part's fit table, as the rebuild request
/// does (AD-04, AD-13). The measurements give those numbers beside the
/// rebuild's: the diameter, the depth of a blind hole, a captive nut's
/// pocket, a bearing seat's opening, where the numbers came from, and the
/// ids of the holes' points. A hole sized from a default table carries
/// `FIT_UNCALIBRATED` (F-501).
pub fn hole(
    input: &AddHoleInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let added = added("hole", input, ctx, model)?;
    let built = built(model, &added);
    let mut outcome = rebuilt(added, false);
    let Some((request, fits)) = built else {
        // The request cannot be made: the gate refuses the change and says
        // why.
        return Ok(outcome);
    };
    let Some(Value::Object(hole)) = feature_in(&request, input.id.as_str()) else {
        return Ok(outcome);
    };
    let measure = &mut outcome.measure;
    if let Some(d) = hole.get("diameter_mm") {
        measure.insert("hole_d_mm".into(), d.clone());
    }
    if let Some(depth) = hole.get("depth_mm").filter(|_| hole["through"] != true) {
        measure.insert("hole_depth_mm".into(), depth.clone());
    }
    for key in ["nut_flats_mm", "nut_depth_mm", "opening_d_mm", "bridge_mm"] {
        if let Some(value) = hole.get(key) {
            measure.insert(key.into(), value.clone());
        }
    }
    measure.insert("holes".into(), json!(point_ids(&request, &hole)));
    // A plain hole's diameter is the call's own.
    fit_measure(&mut outcome, &fits, input.id.as_str());
    Ok(outcome)
}

/// `fit_source` for feature `id`: the fit table's, with `FIT_UNCALIBRATED`
/// when the table is a default (F-501), or `input` when its numbers are
/// the call's own, as a plain hole's, a pin's or a tail's are.
pub(crate) fn fit_measure(outcome: &mut Outcome, fits: &[FitUse], id: &str) {
    match fits.iter().find(|f| f.feature == id) {
        Some(fit) => {
            outcome
                .measure
                .insert("fit_source".into(), json!(fit.fit_source));
            if !fit.is_calibrated() {
                let part = outcome.affected.first().cloned().unwrap_or_default();
                outcome.warnings.push(uncalibrated(&part, id, fit));
            }
        }
        None => {
            outcome
                .measure
                .insert("fit_source".into(), json!(PLAIN_FIT_SOURCE));
        }
    }
}

/// `add_pin@1` and `add_alignment_pin@1`, which add a feature of type
/// `kind` (F-503). The rules engine sizes a hole from the part's fit table,
/// and an alignment pin's chamfer, as the rebuild request does (AD-04,
/// AD-13). The measurements give those numbers beside the rebuild's: the
/// diameter and length built, the chamfer, where the numbers came from,
/// and the ids of the points. A hole sized from a default table carries
/// `FIT_UNCALIBRATED` (F-501).
pub fn pin(
    kind: &str,
    input: &AddPinInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let added = added(kind, input, ctx, model)?;
    let built = built(model, &added);
    let mut outcome = rebuilt(added, false);
    // Without a request, the gate refuses the change and says why.
    let Some((request, fits)) = built else {
        return Ok(outcome);
    };
    let Some(Value::Object(pin)) = feature_in(&request, input.id.as_str()) else {
        return Ok(outcome);
    };
    let measure = &mut outcome.measure;
    for (key, name) in [
        ("diameter_mm", "d_mm"),
        ("length_mm", "length_mm"),
        ("chamfer_mm", "chamfer_mm"),
    ] {
        if let Some(value) = pin.get(key) {
            measure.insert(name.into(), value.clone());
        }
    }
    measure.insert("pins".into(), json!(point_ids(&request, &pin)));
    fit_measure(&mut outcome, &fits, input.id.as_str());
    Ok(outcome)
}

/// `add_dovetail@1` (F-503): as [`pin`], with a dovetail's numbers: the
/// widths at the face and at the far side, the depth, and how far a slot
/// runs past the tail's ends.
pub fn dovetail(
    input: &AddDovetailInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let added = added("dovetail", input, ctx, model)?;
    let built = built(model, &added);
    let mut outcome = rebuilt(added, false);
    let Some((request, fits)) = built else {
        return Ok(outcome);
    };
    let Some(Value::Object(dovetail)) = feature_in(&request, input.id.as_str()) else {
        return Ok(outcome);
    };
    for key in ["neck_mm", "wide_mm", "depth_mm", "extend_mm"] {
        if let Some(value) = dovetail.get(key) {
            outcome.measure.insert(key.into(), value.clone());
        }
    }
    fit_measure(&mut outcome, &fits, input.id.as_str());
    Ok(outcome)
}

/// `add_text@1` (ACW-99): as [`feature`], with how wide the text is and its
/// thinnest detail, which the rules engine gives with its letters (AD-04).
pub fn text(
    input: &AddTextInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let added = added("text", input, ctx, model)?;
    let built = built(model, &added);
    let mut outcome = rebuilt(added, false);
    // Without a request, the gate refuses the change and says why.
    let Some((request, _)) = built else {
        return Ok(outcome);
    };
    if let Some(Value::Object(text)) = feature_in(&request, input.id.as_str()) {
        for key in ["width_mm", "detail_mm"] {
            if let Some(value) = text.get(key) {
                outcome.measure.insert(key.into(), value.clone());
            }
        }
    }
    Ok(outcome)
}

/// `add_snap_fit@1` (F-503): as [`pin`], with a snap fit's numbers. A
/// hook gives the arm's thickness, its root fillet, its lead and the
/// strain it bends to, which the rules engine takes from the part's
/// material; a catch gives its pocket's width, length and depth, which it
/// takes from the part's fit table, with `FIT_UNCALIBRATED` on a default
/// table (F-501).
pub fn snap_fit(
    input: &AddSnapFitInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let added = added("snap_fit", input, ctx, model)?;
    let built = built(model, &added);
    let mut outcome = rebuilt(added, false);
    let Some((request, fits)) = built else {
        return Ok(outcome);
    };
    let Some(Value::Object(snap)) = feature_in(&request, input.id.as_str()) else {
        return Ok(outcome);
    };
    let hook = input.end == SnapEnd::Hook;
    let keys: &[&str] = if hook {
        &["thickness_mm", "root_fillet_mm", "lead_mm"]
    } else {
        &["width_mm", "length_mm", "depth_mm"]
    };
    for key in keys {
        if let Some(value) = snap.get(*key) {
            outcome.measure.insert((*key).into(), value.clone());
        }
    }
    outcome
        .measure
        .insert("snaps".into(), json!(point_ids(&request, &snap)));
    if !hook {
        fit_measure(&mut outcome, &fits, input.id.as_str());
        return Ok(outcome);
    }
    // A hook's numbers come from the material, not a fit table. They are
    // no geometry, so the rebuild request leaves them out (AD-14): the
    // rules engine gives them again, from the numbers it resolved.
    if let Some(sized) = hook_size(model, input.part.as_str(), &snap, input.use_) {
        outcome
            .measure
            .insert("strain_pct".into(), json!(sized.strain_pct));
        outcome.measure.insert(
            "fit_source".into(),
            json!(format!("material:{}", sized.material)),
        );
    }
    Ok(outcome)
}

/// A hook as the rules engine sizes it for `part`'s material, from the
/// numbers its rebuild request resolved. None when the part has no
/// material with a strain limit, which the rebuild has refused already.
fn hook_size(
    model: &ProjectState,
    part: &str,
    snap: &Map<String, Value>,
    use_: SnapUse,
) -> Option<snap::HookSize> {
    let Fits::Table { material, .. } = Fits::of_part(model, part) else {
        return None;
    };
    let limit = snap::builtin().ok()?.strain_limit(&material).ok()?;
    let number = |key: &str| snap.get(key).and_then(Value::as_f64);
    snap::hook(
        number("length_mm")?,
        number("width_mm")?,
        number("undercut_mm")?,
        use_,
        limit,
        &material.id,
    )
    .ok()
}

/// `add_standard_part@1` (F-401): as [`feature`], with the size's name, its
/// standard and its dimensions from the rules engine's tables (AD-04). The
/// size and the length are looked up before anything else, so one the
/// tables lack is refused at the call's own field, with what there is.
pub fn standard_part(
    input: &AddStandardPartInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let kind = input.kind.in_graph();
    let style = input.style.map(|style| style.in_graph());
    let size = standard::size(kind, style, input.size.as_str())
        .map_err(|err| invalid(err.field, err.message))?;
    if let Some(length) = &input.length_mm {
        let length = match &length.0 {
            crate::types::Value::Number(n) => Some(*n),
            // An expression that does not resolve is refused with the
            // feature, which names what is wrong with it.
            crate::types::Value::Expr(text) => model
                .params()
                .evaluate()
                .resolve(text, acw_core::Dimension::LENGTH)
                .ok(),
        };
        if let Some(length) = length {
            size.nominal(Some(length))
                .map_err(|err| invalid(format!("{}_mm", err.field), err.message))?;
        }
    }
    let added = added("standard_part", input, ctx, model)?;
    let nominal = resolved_feature(model, &added).and_then(|f| f.get("nominal").cloned());
    let mut outcome = rebuilt(added, false);
    if let Some(at) = &mut outcome.measure_from {
        at.faces_only = true;
    }
    outcome.measure.insert("size".into(), json!(size.name));
    if let Some(standard) = size.standard {
        outcome.measure.insert("standard".into(), json!(standard));
    }
    // Without a request to resolve, the gate says why there is none.
    if let Some(nominal) = nominal {
        outcome.measure.insert("nominal".into(), nominal);
    }
    Ok(outcome)
}

/// The `fit_source` of numbers the call gives: a plain hole's diameter, a
/// pin's or a tail's.
const PLAIN_FIT_SOURCE: &str = "input";

/// The ids of the points a resolved hole is drilled at: its own, or its
/// sketch's point entities, in order.
fn point_ids(request: &Value, hole: &Map<String, Value>) -> Vec<String> {
    let ids = |list: Option<&Value>, only_points: bool| -> Vec<String> {
        list.and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|e| !only_points || e.get("point").is_some())
            .filter_map(|e| e.get("id").and_then(Value::as_str).map(str::to_string))
            .collect()
    };
    if let Some(points) = hole.get("points") {
        return ids(Some(points), false);
    }
    let sketch = hole
        .get("sketch")
        .and_then(Value::as_str)
        .and_then(|sketch| feature_in(request, sketch));
    ids(sketch.as_ref().and_then(|s| s.get("entities")), true)
}

/// The name a new part `part` is stored with: the one `given`, or what the
/// project plan calls it (F-901). None when its id says it. The error says why
/// there can be no part of that id or name.
pub(crate) fn new_part_name(
    model: &ProjectState,
    part: &str,
    given: Option<&str>,
) -> Result<Option<String>, ToolError> {
    if let Some(reason) = acw_core::names::part_id_problem(part) {
        return Err(invalid("part", format!("{part:?}: {reason}")));
    }
    let name = given
        .map(str::to_string)
        .or_else(|| crate::project_plan::name_for(model, part));
    let shown = name.clone();
    crate::naming::free(
        model,
        part,
        &shown.unwrap_or_else(|| acw_core::display::from_id(part)),
    )?;
    Ok(name)
}

/// The graph of `part` with no body and no feature.
pub(crate) fn empty_graph(part: &str) -> Value {
    json!({
        "schema_version": acw_core::graph::SCHEMA_VERSION,
        "part": part,
        "bodies": [],
        "features": [],
    })
}

/// `create_part@1`: an empty part, with no body and no feature (F-100;
/// Appendix B, section 2). Its first feature declares its body.
pub fn create_part(input: &CreatePartInput, model: &ProjectState) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    if model.part(part).is_some() {
        return Err(invalid("part", format!("there is a part {part:?} already")));
    }
    let name = new_part_name(model, part, input.name.as_ref().map(|name| name.as_str()))?;
    let mut graph = empty_graph(part);
    if let Some(name) = name {
        graph["name"] = json!(name);
    }
    let mut outcome = Outcome::measured(&PartMeasure {
        part: part.to_string(),
    });
    outcome.change = serde_json::to_value(ChangeSet::default().set_part(part, graph)).ok();
    outcome.affected = vec![part.to_string()];
    Ok(outcome)
}

/// `add_sketch@1`. The core measures the sketch itself: its closed loops,
/// its open chains and the area its loops bound, from the sketch as the
/// rebuild request resolves it. The rebuild gate still checks the part,
/// so a sketch on a face that does not resolve is refused.
pub fn add_sketch(
    input: &AddSketchInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let drawn = |e: &Entity| matches!(e.shape, Shape::Drawing(_));
    if let Some(at) = input.entities.iter().position(drawn) {
        return Err(drawing::not_yours(format!("entities[{at}].drawing")));
    }
    let added = added("sketch", input, ctx, model)?;
    let mut outcome = match resolved_feature(model, &added) {
        Some(feature) => Outcome::measured(&sketch::measure(&feature)),
        // The part's request cannot be made; the gate says why, or lets a
        // part that was already broken be mended.
        None => Outcome {
            warnings: vec![
                Warning::new("MEASURE_MISSING")
                    .in_part(&added.part)
                    .at_feature(&added.id)
                    .saying(
                        "the part's rebuild request cannot be made, so the sketch is not measured",
                    ),
            ],
            ..Outcome::default()
        },
    };
    let tails = tail_warnings(model, &added.part, &added.id, &added.change);
    outcome.warnings.extend(tails);
    outcome.change = serde_json::to_value(&added.change).ok();
    outcome.affected = vec![added.part];
    Ok(outcome)
}

/// `edit_sketch@1`: add, change or delete a sketch's entities by id. A
/// changed entity keeps its place and its id; a new one goes at the end
/// (Appendix B, 5.1 rule 1). Its measurements are the part's after the
/// rebuild, and `faces_made` lists every name new to the part: an edit of a
/// sketch makes its names in the features that use the sketch.
pub fn edit_sketch(
    input: &EditSketchInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    let id = input.id.as_str();
    let mut graph = model
        .part(part)
        .cloned()
        .ok_or_else(|| invalid("part", format!("there is no part {part:?}")))?;
    let features = graph
        .get_mut("features")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| invalid("part", format!("part {part:?} has no feature list")))?;
    let feature = features
        .iter_mut()
        .find(|f| f.get("id").and_then(Value::as_str) == Some(id))
        .ok_or_else(|| invalid("id", format!("part {part:?} has no feature {id:?}")))?;
    let kind = feature.get("type").and_then(Value::as_str).unwrap_or("");
    if kind != "sketch" {
        return Err(invalid(
            "id",
            format!("{id:?} is a {kind}, not a sketch; set_feature changes it"),
        ));
    }
    crate::traced::the_users_own(feature, ctx)?;
    let entities = feature
        .get_mut("entities")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| invalid("id", format!("sketch {id:?} has no entity list")))?;
    let id_of = |e: &Value| e.get("id").and_then(Value::as_str).map(str::to_string);
    for (i, gone) in input.delete.iter().flatten().enumerate() {
        let at = entities
            .iter()
            .position(|e| id_of(e).as_deref() == Some(gone.as_str()))
            .ok_or_else(|| {
                invalid(
                    format!("delete[{i}]"),
                    format!("sketch {id:?} has no entity {:?}", gone.as_str()),
                )
            })?;
        entities.remove(at);
    }
    for (i, entity) in input.upsert.iter().flatten().enumerate() {
        let mut written = serde_json::to_value(entity)
            .map(|v| to_graph("", &v))
            .map_err(|e| ToolError::denied(format!("the entity could not be written: {e}")))?;
        drawing::keep(std::slice::from_mut(&mut written), entities, |_| {
            format!("upsert[{i}]")
        })?;
        match entities
            .iter_mut()
            .find(|e| id_of(e).as_deref() == Some(entity.id.as_str()))
        {
            Some(old) => *old = written,
            None => entities.push(written),
        }
    }
    if entities.is_empty() {
        return Err(invalid(
            "delete",
            format!("sketch {id:?} would have no entity left; a sketch keeps one at least"),
        ));
    }
    let mut change = ChangeSet::default().set_part(part, graph);
    if let Some(intent) = &input.intent {
        change = change.add_intent(
            &edit_record(model, part, id),
            record(part, id, intent.as_str(), ctx),
        );
    }
    let tails = tail_warnings(model, part, id, &change);
    let mut outcome = rebuilt(
        Added {
            part: part.to_string(),
            id: id.to_string(),
            change,
        },
        true,
    );
    outcome.warnings.extend(tails);
    Ok(outcome)
}

/// The outcome of a change whose measurements the rebuild gives. With
/// `whole_part`, `faces_made` counts every name new to the part.
pub(crate) fn rebuilt(added: Added, whole_part: bool) -> Outcome {
    Outcome {
        change: serde_json::to_value(&added.change).ok(),
        affected: vec![added.part.clone()],
        measure_from: Some(FeatureAt {
            part: added.part,
            feature: added.id,
            whole_part,
            faces_only: false,
        }),
        ..Outcome::default()
    }
}

/// An intent record of `ctx`'s actor, stamped by the command path.
pub(crate) fn record(part: &str, feature: &str, text: &str, ctx: &Context) -> Intent {
    Intent {
        part: Some(part.to_string()),
        feature: Some(feature.to_string()),
        text: text.to_string(),
        author: author(ctx.actor),
        // The command path stamps the time; a tool has no clock (NF-09).
        at: String::new(),
    }
}

/// The id of the record of why a new feature exists:
/// `feature.<part>.<feature>`, or with `.<n>` after it when a feature of
/// that id existed before and left its record. The same call on the same
/// model gets the same id (NF-09).
pub(crate) fn feature_record(model: &ProjectState, part: &str, id: &str) -> String {
    let base = format!("feature.{part}.{id}");
    if model.intent(&base).is_none() {
        return base;
    }
    (2u32..)
        .map(|n| format!("{base}.{n}"))
        .find(|candidate| model.intent(candidate).is_none())
        .unwrap_or(base)
}

/// The change that adds the feature `input` describes at the end of its
/// part, with its intent record. A sketch, and a feature that makes a new
/// body, declare their body in the part's `bodies`.
pub(crate) fn added<I: Serialize>(
    kind: &str,
    input: &I,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Added, ToolError> {
    let fields = match serde_json::to_value(input) {
        Ok(Value::Object(fields)) => fields,
        _ => return Err(ToolError::denied("the input could not be written")),
    };
    let text = |key: &str| fields.get(key).and_then(Value::as_str).unwrap_or_default();
    let (part, id, intent) = (text("part"), text("id"), text("intent"));
    let mut graph = model
        .part(part)
        .cloned()
        .ok_or_else(|| invalid("part", format!("there is no part {part:?}")))?;
    let features = graph
        .get("features")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("part", format!("part {part:?} has no feature list")))?;
    if features
        .iter()
        .any(|f| f.get("id").and_then(Value::as_str) == Some(id))
    {
        return Err(invalid(
            "id",
            format!("part {part:?} has a feature {id:?} already; a new feature needs a new id"),
        ));
    }
    let record_id = feature_record(model, part, id);
    let mut feature = Map::new();
    feature.insert("type".into(), json!(kind));
    feature.insert("id".into(), json!(id));
    feature.insert("intent".into(), json!(record_id));
    for (key, value) in &fields {
        if matches!(key.as_str(), "part" | "id" | "intent") {
            continue;
        }
        feature.insert(plain_name(key).to_string(), to_graph(key, value));
    }
    let mut feature = Value::Object(feature);
    component::seated(&mut feature, features, model);
    // A sketch on a base plane, and a feature that makes a body, need the
    // body listed in the part's `bodies` (Appendix B, section 6, rule 4).
    if kind == "sketch" || fields.get("operation").and_then(Value::as_str) == Some("new") {
        let body = fields.get("body").and_then(Value::as_str).unwrap_or(MAIN);
        declare_body(&mut graph, body);
    }
    if let Some(features) = graph.get_mut("features").and_then(Value::as_array_mut) {
        features.push(feature);
    }
    let change = ChangeSet::default()
        .set_part(part, graph)
        .add_intent(&record_id, record(part, id, intent, ctx));
    Ok(Added {
        part: part.to_string(),
        id: id.to_string(),
        change,
    })
}

/// Lists `body` in the part's `bodies`, unless it is there.
fn declare_body(graph: &mut Value, body: &str) {
    let Some(map) = graph.as_object_mut() else {
        return;
    };
    let bodies = map.entry("bodies").or_insert_with(|| json!([]));
    if let Some(list) = bodies.as_array_mut()
        && !list.iter().any(|b| b.as_str() == Some(body))
    {
        list.push(json!(body));
    }
}

/// The added feature as the part's rebuild request resolves it after the
/// change, with every quantity a number. None when the request cannot be
/// made.
fn resolved_feature(model: &ProjectState, added: &Added) -> Option<Value> {
    let (request, _) = built(model, added)?;
    feature_in(&request, &added.id)
}

/// The part's rebuild request after the change, and the fit table values
/// its holes by kind used (F-503). None when the request cannot be made.
pub(crate) fn built(model: &ProjectState, added: &Added) -> Option<(Value, Vec<FitUse>)> {
    let mut after = model.clone();
    after.apply(&added.change).ok()?;
    let values = after.params().evaluate();
    let build = acw_core::rebuild::part_build(&after, &added.part, &values).ok()??;
    Some((build.request.clone(), build.fits.clone()))
}

/// The feature `id` of a rebuild request.
pub(crate) fn feature_in(request: &Value, id: &str) -> Option<Value> {
    request
        .get("features")?
        .as_array()?
        .iter()
        .find(|f| f.get("id").and_then(Value::as_str) == Some(id))
        .cloned()
}

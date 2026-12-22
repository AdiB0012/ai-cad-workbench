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

use acw_core::{ChangeSet, Intent, ProjectState, standard};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::core_executor::author;
use crate::edit::{edit_record, plain_name, to_graph};
use crate::envelope::{FeatureAt, Outcome, Warning};
use crate::error::ToolError;
use crate::policy::Context;
use crate::sketch;
use crate::tools::add_pattern::AddPatternInput;
use crate::tools::add_sketch::AddSketchInput;
use crate::tools::add_standard_part::AddStandardPartInput;
use crate::tools::create_part::{CreatePartInput, PartMeasure};
use crate::tools::edit_sketch::EditSketchInput;

/// The body a feature works on when it names none (Appendix B, 4.1).
const MAIN: &str = "main";

fn invalid(field: impl Into<String>, message: impl Into<String>) -> ToolError {
    ToolError::invalid(field, message)
}

/// A feature the core is about to add: the change set and the part it
/// changes.
struct Added {
    part: String,
    id: String,
    change: ChangeSet,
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
    Ok(rebuilt(added, false))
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
    let mut outcome = rebuilt(added, false);
    if let Some(copies) = copies {
        outcome.measure.insert("copies".into(), json!(copies));
    }
    Ok(outcome)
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

/// `create_part@1`: an empty part, with no body and no feature (F-100;
/// Appendix B, section 2). Its first feature declares its body.
pub fn create_part(input: &CreatePartInput, model: &ProjectState) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    if model.part(part).is_some() {
        return Err(invalid("part", format!("there is a part {part:?} already")));
    }
    let graph = json!({
        "schema_version": acw_core::graph::SCHEMA_VERSION,
        "part": part,
        "bodies": [],
        "features": [],
    });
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
    for entity in input.upsert.iter().flatten() {
        let written = serde_json::to_value(entity)
            .map(|v| to_graph("", &v))
            .map_err(|e| ToolError::denied(format!("the entity could not be written: {e}")))?;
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
    Ok(rebuilt(
        Added {
            part: part.to_string(),
            id: id.to_string(),
            change,
        },
        true,
    ))
}

/// The outcome of a change whose measurements the rebuild gives. With
/// `whole_part`, `faces_made` counts every name new to the part.
fn rebuilt(added: Added, whole_part: bool) -> Outcome {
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
fn record(part: &str, feature: &str, text: &str, ctx: &Context) -> Intent {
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
fn feature_record(model: &ProjectState, part: &str, id: &str) -> String {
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
fn added<I: Serialize>(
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
    // A sketch on a base plane, and a feature that makes a body, need the
    // body listed in the part's `bodies` (Appendix B, section 6, rule 4).
    if kind == "sketch" || fields.get("operation").and_then(Value::as_str) == Some("new") {
        let body = fields.get("body").and_then(Value::as_str).unwrap_or(MAIN);
        declare_body(&mut graph, body);
    }
    if let Some(features) = graph.get_mut("features").and_then(Value::as_array_mut) {
        features.push(Value::Object(feature));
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
    let mut after = model.clone();
    after.apply(&added.change).ok()?;
    let values = after.params().evaluate();
    let request = acw_core::rebuild::part_request(&after, &added.part, &values).ok()??;
    request
        .get("features")?
        .as_array()?
        .iter()
        .find(|f| f.get("id").and_then(Value::as_str) == Some(added.id.as_str()))
        .cloned()
}

//! `delete_feature@1`: remove a feature from its part (F-107). Hand edits,
//! the agent and MCP clients run the same code (F-902).
//!
//! The core takes the feature out of the graph and nothing else that
//! depends on it: a later feature that uses its names, its sketch or its
//! body then stops the rebuild at that feature, and the rebuild gate
//! refuses the deletion with that feature's error (`REF_NOT_FOUND` or
//! `INVALID_INPUT`), which starts guided recovery (F-214). Nothing is
//! deleted behind the caller's back, except what only names the feature:
//!
//! - an alias that points at one of its names goes with it, with an
//!   `ALIAS_REMOVED` warning, since an alias must point at a name some
//!   feature makes (Appendix B, 5.1 rule 5). While a later feature still
//!   refers to such an alias, the deletion is refused at that feature,
//!   naming the alias, before the gate would only find the alias gone;
//! - a body that no feature left works on, makes or uses as a tool leaves
//!   the part's `bodies`.
//!
//! The feature's intent record stays: it says why the feature existed
//! (F-207). The reason for the deletion, when the call gives one, is an
//! edit record beside it.
//!
//! `delete_part@1` removes a whole part, with its file (F-209). It waits
//! for the user's click, whoever calls it (`risk: confirm`). No other part
//! refers to a part's faces (architecture rule 9), so nothing else stops
//! it. The records of its features stay, as a deleted feature's do; the
//! reason for the deletion, when given, is a record of its own,
//! `delete.<part>.<n>`. The places the part stood at go with it (F-111),
//! and so do its pieces on build plates (F-511). A part that is printed in
//! pieces takes them along, with the pins and keys of their joints (F-803);
//! one of its pieces goes only with the split.
//! The part's own manufacturing target leaves `targets.lock` when nothing
//! else is made for it (F-800). Its entry in the project plan stays, under
//! the name the part had: it is planned again (F-901).

use acw_core::rebuild::standard_features;
use acw_core::{ChangeSet, Intent, ProjectState};
use serde_json::Value;

use crate::component;
use crate::core_executor::author;
use crate::edit::{edit_record, position};
use crate::envelope::{FeatureAt, Outcome, Warning};
use crate::error::{ErrorCode, ToolError};
use crate::geometry::feature_of;
use crate::mirrored::{no_place_mirrors, nothing_mirrors};
use crate::policy::Context;
use crate::references;
use crate::target::without_unused;
use crate::tools::delete_feature::DeleteFeatureInput;
use crate::tools::delete_part::{DeletePartInput, DeletedPartMeasure};

/// The body a feature works on when it names none (Appendix B, 4.1).
const MAIN: &str = "main";

pub fn delete_feature(
    input: &DeleteFeatureInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    let id = input.id.as_str();
    let mut graph = model
        .part(part)
        .cloned()
        .ok_or_else(|| ToolError::invalid("part", format!("there is no part {part:?}")))?;
    let features = graph
        .get_mut("features")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| ToolError::invalid("part", format!("part {part:?} has no feature list")))?;
    let index = position(features, id)
        .ok_or_else(|| ToolError::invalid("id", format!("part {part:?} has no feature {id:?}")))?;
    features.remove(index);
    let used = used_bodies(features);
    // The features that stay, to look for references to an alias that
    // would go.
    let remaining = features.clone();

    let mut warnings = Vec::new();
    if let Some(aliases) = graph.get_mut("aliases").and_then(Value::as_object_mut) {
        let gone: Vec<(String, String)> = aliases
            .iter()
            .filter_map(|(alias, name)| {
                let name = name.as_str()?;
                (feature_of(name) == id).then(|| (alias.clone(), name.to_string()))
            })
            .collect();
        for (alias, name) in &gone {
            if let Some(user) = remaining.iter().find(|f| refers_to(f, alias)) {
                let user = user.get("id").and_then(Value::as_str).unwrap_or_default();
                return Err(ToolError::invalid(
                    "id",
                    format!(
                        "{user} refers to the alias {alias:?}, which points at {name}, a face \
                         {id} makes; change {user} first, or delete it too"
                    ),
                )
                .in_part(part)
                .at_feature(user));
            }
        }
        for (alias, name) in gone {
            aliases.remove(&alias);
            warnings.push(
                Warning::new("ALIAS_REMOVED")
                    .in_part(part)
                    .at_feature(id)
                    .at_reference(name.clone())
                    .saying(format!(
                        "the alias {alias:?} pointed at {name}, which {id} made"
                    )),
            );
        }
        if aliases.is_empty()
            && let Some(fields) = graph.as_object_mut()
        {
            fields.remove("aliases");
        }
    }
    if let Some(bodies) = graph.get_mut("bodies").and_then(Value::as_array_mut) {
        bodies.retain(|b| b.as_str().is_some_and(|b| used.contains(&b.to_string())));
    }

    let change = ChangeSet::default().set_part(part, graph);
    let mut change = references::without_unused(component::without_unused(change, model), model);
    if let Some(intent) = &input.intent {
        change = change.add_intent(
            &edit_record(model, part, id),
            Intent {
                part: Some(part.to_string()),
                feature: Some(id.to_string()),
                text: intent.as_str().to_string(),
                author: author(ctx.actor),
                // The command path stamps the time (NF-09).
                at: String::new(),
            },
        );
    }
    Ok(Outcome {
        change: serde_json::to_value(&change).ok(),
        warnings,
        affected: vec![part.to_string()],
        // The part's size after the deletion, and the names it has again,
        // such as faces a deleted cut had taken away.
        measure_from: Some(FeatureAt {
            part: part.to_string(),
            feature: id.to_string(),
            whole_part: true,
            faces_only: false,
        }),
        ..Outcome::default()
    })
}

/// `delete_part@1`: the part goes, with its file. The command path asks
/// for the user's click before it runs (F-209).
pub fn delete_part(
    input: &DeletePartInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    let graph = model
        .part(part)
        .ok_or_else(|| ToolError::invalid("part", format!("there is no part {part:?}")))?;
    nothing_mirrors(model, part)?;
    if let Some(whole) = acw_core::pieces::whole(model, part) {
        return Err(crate::split::goes_with_the_split(part, whole));
    }
    // A part that follows another one has no features of its own.
    let own = acw_core::pieces::as_written(graph);
    let features_removed: Vec<String> = own
        .get("features")
        .and_then(Value::as_array)
        .map(|features| {
            features
                .iter()
                .filter_map(|f| f.get("id").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let pieces_removed = crate::split::of_the_split(model, part);
    let mut change = ChangeSet::default();
    for id in std::iter::once(part).chain(pieces_removed.iter().map(String::as_str)) {
        change = change.remove_part(id);
    }
    // F-111: nothing of them is left to stand anywhere.
    let goes = |id: &str| id == part || pieces_removed.iter().any(|gone| gone == id);
    let places_removed: Vec<String> = model
        .placements()
        .filter(|(_, placement)| goes(&placement.part))
        .map(|(id, _)| id.to_string())
        .collect();
    // The part is there, and the call is wrong to take it away.
    let in_use = |mut err: ToolError| {
        err.code = ErrorCode::InvalidInput;
        err
    };
    for place in &places_removed {
        crate::assembly::nothing_follows(model, place, "part").map_err(in_use)?;
        // One that went its own way may still stand where this part's image is.
        no_place_mirrors(model, place, "part").map_err(in_use)?;
        change = change.remove_placement(place);
    }
    // What moves it, or hangs on it, would do so nowhere.
    let joints_removed = crate::motion::joints_that(model, |joint| {
        places_removed.iter().any(|place| joint.names(place))
    });
    change = crate::motion::without(change, model, &joints_removed);
    // F-511: nor on a build plate, where a new part with its id would find
    // itself.
    let plates = model.plates();
    let left = plates.without(|piece| goes(&piece.part));
    if left != *plates {
        change = change.set_plates(left);
    }
    // F-800: a target of its own goes with it, unless another part is made
    // for it too.
    let mut after = model.clone();
    after
        .apply(&change)
        .map_err(|e| ToolError::invalid("part", e.to_string()))?;
    change = component::without_unused(without_unused(change, model, &after), model);
    change = references::without_unused(change, model);
    // F-901: its entry in the project plan stays, Planned again.
    if let Some(plan) = crate::project_plan::without_part(model, part) {
        change = change.set_plan(plan);
    }
    if let Some(intent) = &input.intent {
        change = change.add_intent(
            &delete_record(model, part),
            Intent {
                part: Some(part.to_string()),
                feature: None,
                text: intent.as_str().to_string(),
                author: author(ctx.actor),
                // The command path stamps the time (NF-09).
                at: String::new(),
            },
        );
    }
    let mut outcome = Outcome::measured(&DeletedPartMeasure {
        part: part.to_string(),
        features_removed,
        places_removed,
        joints_removed,
        pieces_removed,
    });
    outcome.change = serde_json::to_value(&change).ok();
    outcome.affected = vec![part.to_string()];
    Ok(outcome)
}

/// Whether nothing that `kept` holds goes with `part` of `state`: the build
/// under way made it, its places and all that moves it, and the user has not
/// accepted any of that yet.
pub(crate) fn only_in(state: &ProjectState, part: &str, kept: &ProjectState) -> bool {
    let places = state.placements().filter(|(_, held)| held.part == part);
    let places: Vec<&str> = places.map(|(id, _)| id).collect();
    let joints =
        crate::motion::joints_that(state, |joint| places.iter().any(|place| joint.names(place)));
    state.part(part).is_some()
        && kept.part(part).is_none()
        && places.iter().all(|place| kept.placement(place).is_none())
        && joints.iter().all(|joint| kept.joint(joint).is_none())
}

/// The id of the record of why a part went: `delete.<part>.<n>`, numbered
/// after the records the model holds, since a part of the same id may be
/// made and deleted again.
fn delete_record(model: &ProjectState, part: &str) -> String {
    let prefix = format!("delete.{part}.");
    let n = model
        .intents()
        .filter(|(key, _)| key.starts_with(&prefix))
        .count();
    format!("{prefix}{}", n + 1)
}

/// Whether `value` holds a face or edge reference that names `alias`, in
/// any field (Appendix B, 5.2).
fn refers_to(value: &Value, alias: &str) -> bool {
    match value {
        Value::Object(fields) => fields.iter().any(|(key, v)| match (key.as_str(), v) {
            ("face", Value::String(name)) => name == alias,
            ("edge", Value::Array(pair)) => pair.iter().any(|n| n.as_str() == Some(alias)),
            _ => refers_to(v, alias),
        }),
        Value::Array(items) => items.iter().any(|v| refers_to(v, alias)),
        _ => false,
    }
}

/// Every body a feature works on, makes or uses up as a tool. A standard
/// part works on none (F-401), nor does a pattern or a mirror of nothing
/// else that names none.
fn used_bodies(features: &[Value]) -> Vec<String> {
    let standard = standard_features(features);
    let mut used: Vec<String> = Vec::new();
    for feature in features {
        let id = feature.get("id").and_then(Value::as_str);
        if id.is_some_and(|id| standard.contains(id)) && feature.get("body").is_none() {
            continue;
        }
        let body = feature.get("body").and_then(Value::as_str).unwrap_or(MAIN);
        let tool = feature.get("tool").and_then(Value::as_str);
        for b in std::iter::once(body).chain(tool) {
            if !used.iter().any(|u| u == b) {
                used.push(b.to_string());
            }
        }
    }
    used
}

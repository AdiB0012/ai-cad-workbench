//! `set_name@1`: say what a part or a feature is called (D-03, F-107;
//! Appendix B, 4.1 and section 6, rule 14).
//!
//! A name lies beside the id, which everything else refers to, so a rename
//! is one small edit: no reference, no geometry and no version changes with
//! it, and undo brings the old name back.

use acw_core::{ChangeSet, ProjectState, display};
use serde_json::{Value, json};

use crate::edit::position;
use crate::envelope::Outcome;
use crate::error::ToolError;
use crate::tools::set_name::{NameMeasure, SetNameInput};

pub fn set_name(input: &SetNameInput, model: &ProjectState) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    let mut graph = model
        .part(part)
        .cloned()
        .ok_or_else(|| ToolError::invalid("part", format!("there is no part {part:?}")))?;
    let given = input.name.as_ref().map(|name| name.as_str());
    let measure = match &input.id {
        Some(id) => {
            let id = id.as_str();
            let feature = graph
                .get_mut("features")
                .and_then(Value::as_array_mut)
                .and_then(|features| position(features, id).map(|at| &mut features[at]))
                .ok_or_else(|| {
                    ToolError::invalid("id", format!("part {part:?} has no feature {id:?}"))
                })?;
            let was = display::of_feature(feature);
            put(feature, given);
            NameMeasure {
                name: display::of_feature(feature),
                was,
            }
        }
        None => {
            let name = given.map_or_else(|| display::from_id(part), str::to_string);
            free(model, part, &name)?;
            put(&mut graph, given);
            NameMeasure {
                name,
                was: display::of_part(model, part),
            }
        }
    };
    let mut outcome = Outcome::measured(&measure);
    outcome.change = serde_json::to_value(ChangeSet::default().set_part(part, graph)).ok();
    outcome.affected = vec![part.to_string()];
    Ok(outcome)
}

/// Writes a name into a part or a feature. Appendix B leaves `name` out when
/// there is none.
fn put(node: &mut Value, name: Option<&str>) {
    if let Some(fields) = node.as_object_mut() {
        match name {
            Some(name) => fields.insert("name".into(), json!(name)),
            None => fields.remove("name"),
        };
    }
}

/// Refuses a `name` for `part` that another part of `model` has: the user
/// could not tell the two apart.
pub fn free(model: &ProjectState, part: &str, name: &str) -> Result<(), ToolError> {
    match display::taken(model, part, name) {
        None => Ok(()),
        Some(other) => Err(ToolError::invalid(
            "name",
            format!("part {other:?} is called {name:?} already; pick another name"),
        )),
    }
}

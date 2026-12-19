//! `set_alias@1`: give a face name a short alias, change where one points,
//! or remove it (F-106, F-110; Appendix B, 5.1 rule 5).
//!
//! An alias lives in the part's `aliases` and changes no geometry. The
//! rebuild gate still checks the part, so an alias that points at a name
//! no feature makes, or the removal of an alias a reference still uses,
//! is refused with `INVALID_INPUT`. A reference that uses the alias
//! follows it to its new face, and the gate rebuilds the part for it.

use acw_core::{ChangeSet, ProjectState};
use serde_json::{Map, Value};

use crate::envelope::Outcome;
use crate::error::ToolError;
use crate::tools::set_alias::{AliasMeasure, SetAliasInput};

pub fn set_alias(input: &SetAliasInput, model: &ProjectState) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    let alias = input.alias.as_str();
    let mut graph = model
        .part(part)
        .cloned()
        .ok_or_else(|| ToolError::invalid("part", format!("there is no part {part:?}")))?;
    let fields = graph
        .as_object_mut()
        .ok_or_else(|| ToolError::invalid("part", format!("part {part:?} is not a graph")))?;
    let mut aliases = match fields.remove("aliases") {
        Some(Value::Object(aliases)) => aliases,
        _ => Map::new(),
    };
    let was = aliases
        .get(alias)
        .and_then(Value::as_str)
        .map(str::to_string);
    match &input.face {
        Some(face) => {
            aliases.insert(alias.to_string(), Value::String(face.as_str().to_string()));
        }
        None if was.is_none() => {
            return Err(ToolError::invalid(
                "alias",
                format!("part {part:?} has no alias {alias:?} to remove"),
            ));
        }
        None => {
            aliases.remove(alias);
        }
    }
    // Appendix B leaves `aliases` out when there are none.
    if !aliases.is_empty() {
        fields.insert("aliases".into(), Value::Object(aliases));
    }
    let mut outcome = Outcome::measured(&AliasMeasure {
        alias: alias.to_string(),
        face: input.face.as_ref().map(|f| f.as_str().to_string()),
        was,
    });
    outcome.change = serde_json::to_value(ChangeSet::default().set_part(part, graph)).ok();
    outcome.affected = vec![part.to_string()];
    Ok(outcome)
}

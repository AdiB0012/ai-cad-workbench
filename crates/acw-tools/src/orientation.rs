//! `set_orientation@1`: how a part lies on the plate when it prints
//! (F-506; Appendix B, section 2).
//!
//! The choice is a field of the part's graph and changes no geometry, so
//! the part's version stays (AD-14). The rebuild gate rebuilds the part to
//! see that it can lie that way: a face that is not flat, or that the part
//! reaches past, is refused ([`crate::geometry`]).

use acw_core::graph::Orientation;
use acw_core::{ChangeSet, ProjectState};
use acw_rules::orientation::Up;
use serde::Deserialize;
use serde_json::Value;

use crate::envelope::Outcome;
use crate::error::{ErrorCode, ToolError};
use crate::tools::set_orientation::{OrientationMeasure, SetOrientationInput};

/// The graph's field.
const FIELD: &str = "orientation";

/// How `part` of `model` was laid down, or `None` while nobody has: it then
/// prints as modeled. A graph that does not read has none.
pub fn of(model: &ProjectState, part: &str) -> Option<Orientation> {
    in_graph(model.part(part)?)
}

/// The same, from the part's graph.
pub fn in_graph(graph: &Value) -> Option<Orientation> {
    Orientation::deserialize(graph.get(FIELD)?).ok()
}

/// Whether a way to lay `part` down was chosen, as modeled or otherwise.
pub fn is_chosen(model: &ProjectState, part: &str) -> bool {
    of(model, part).is_some_and(|o| o.face.is_some() || o.up.is_some())
}

/// The face a part lies on, or the direction that points up.
pub fn lies(orientation: &Orientation) -> String {
    match &orientation.face {
        Some(face) => face.clone(),
        None => orientation.up.unwrap_or(Up::PlusZ).name().to_string(),
    }
}

pub fn set_orientation(
    input: &SetOrientationInput,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    let mut graph = model
        .part(part)
        .cloned()
        .ok_or_else(|| ToolError::invalid("part", format!("there is no part {part:?}")))?;
    let was = of(model, part).unwrap_or_default();
    let mut now = was.clone();
    if let Some(face) = &input.face {
        // The graph keeps the face's own name, so moving an alias later
        // does not turn the part over.
        now.face = Some(face_name(&graph, part, face.as_str())?);
        now.up = None;
    }
    if let Some(up) = input.up {
        now.face = None;
        now.up = Some(up.into());
    }
    if let Some(load) = input.load {
        now.load = load.into();
    }
    let fields = graph
        .as_object_mut()
        .ok_or_else(|| ToolError::invalid("part", format!("part {part:?} is not a graph")))?;
    if now == Orientation::default() {
        // Appendix B leaves the field out when it says nothing.
        fields.remove(FIELD);
    } else {
        let value = serde_json::to_value(&now)
            .map_err(|e| ToolError::denied(format!("the orientation cannot be written: {e}")))?;
        fields.insert(FIELD.into(), value);
    }
    let mut outcome = Outcome::measured(&OrientationMeasure {
        lies: lies(&now),
        was: lies(&was),
        load: now.load.map(|axis| axis.name().to_string()),
    });
    outcome.change = serde_json::to_value(ChangeSet::default().set_part(part, graph)).ok();
    outcome.affected = vec![part.to_string()];
    outcome.lays = input.face.is_some().then(|| part.to_string());
    Ok(outcome)
}

/// The face name behind `given`, a name or an alias of `graph`.
fn face_name(graph: &Value, part: &str, given: &str) -> Result<String, ToolError> {
    let alias = graph
        .get("aliases")
        .and_then(|aliases| aliases.get(given))
        .and_then(Value::as_str);
    match alias {
        Some(face) => Ok(face.to_string()),
        // A bare identifier can only be an alias (Appendix B, 5.1 rule 5).
        None if crate::types::is_id(given) => {
            let mut err = ToolError::new(
                ErrorCode::RefNotFound,
                format!("{given:?} is neither an alias nor a face name"),
            )
            .in_part(part)
            .at_reference(given);
            err.field = Some("face".into());
            Err(err)
        }
        None => {
            acw_core::names::FaceName::parse(given)
                .map_err(|why| ToolError::invalid("face", why).in_part(part))?;
            Ok(given.to_string())
        }
    }
}

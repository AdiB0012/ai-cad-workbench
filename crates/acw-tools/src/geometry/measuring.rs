//! `measure@1` and `measure_cut@1` on the gate's worker (F-109).
//!
//! The numbers come from the kernel, never from the mesh. The core says what
//! is measured and where it stands: a part that the call names a place of is
//! measured there, along the project's axes, and any other part as it was
//! modeled. The worker is asked once, also about two parts: the request of
//! the second one goes along (architecture, "Worker API").

use acw_core::ProjectState;
use serde_json::{Map, Value, json};

use super::places::Layout;
use super::{Gate, Request, kernel_as_input};
use crate::envelope::{Outcome as Envelope, Warning};
use crate::error::ToolError;
use crate::tools::measure::MeasureInput;
use crate::tools::measure_cut::MeasureCutInput;
use crate::types::Id;

/// The places a message names before it only counts them.
const NAMED: usize = 8;

impl Gate {
    /// `measure@1` on the worker, on the parts of `state` that `input`
    /// names. Its error list has no kernel failure, so one is reported as
    /// invalid input (see [`kernel_as_input`]).
    pub fn measure_part(
        &mut self,
        state: &ProjectState,
        input: &MeasureInput,
    ) -> Result<Envelope, ToolError> {
        self.measured(state, input, input.refs.as_ref().map(|refs| json!(refs)))
    }

    /// `measure_cut@1`, which measures lines that a plane leaves on faces:
    /// each goes along with its face (architecture, "Worker API").
    pub fn measure_cut(
        &mut self,
        state: &ProjectState,
        input: &MeasureCutInput,
    ) -> Result<Envelope, ToolError> {
        self.measured(state, &input.whole(), Some(json!(input.refs)))
    }

    /// What `input` asks for, on `refs` as the worker takes them.
    fn measured(
        &mut self,
        state: &ProjectState,
        input: &MeasureInput,
        refs: Option<Value>,
    ) -> Result<Envelope, ToolError> {
        let (part, second) = (input.part.as_str(), input.second_part().as_str());
        let layout = Layout::of(state);
        let mut request = Self::asked_for(&layout, part, "part")?;
        let mut what = Map::from_iter([("what".to_string(), json!(input.what))]);
        if let Some(refs) = refs {
            what.insert("refs".into(), refs);
        }
        if let Some(pose) = self.standing(&layout, part, input.place.as_ref(), "place")? {
            what.insert("at".into(), pose);
        }
        if input.is_of_two() {
            let mut to = Map::new();
            if second != part {
                let other = Self::asked_for(&layout, second, "to_part")?;
                to.insert("part".into(), other);
            }
            let place = input.to_place.as_ref();
            if let Some(pose) = self.standing(&layout, second, place, "to_place")? {
                to.insert("at".into(), pose);
            }
            what.insert("to".into(), Value::Object(to));
        }
        if let Some(fields) = request.as_object_mut() {
            fields.insert("measure".into(), Value::Object(what));
        }
        let measured = self.geometry.query(&request).map_err(|err| {
            // The worker names the part only when it is the other of two.
            let at = err.part.clone().unwrap_or_else(|| part.to_string());
            kernel_as_input(&at, err)
        })?;
        let mut outcome = Envelope::measured(&measured);
        outcome.affected = vec![part.to_string()];
        if input.is_of_two() {
            if second != part {
                outcome.affected.push(second.to_string());
            }
            outcome.warnings = [
                (part, &input.place, "place"),
                (second, &input.to_place, "to_place"),
            ]
            .into_iter()
            .filter(|(_, place, _)| place.is_none())
            .filter_map(|(id, _, field)| as_modeled(state, id, field))
            .collect();
        }
        Ok(outcome)
    }

    /// The rebuild request of the part that `field` of the call names.
    fn asked_for(layout: &Layout<'_>, part: &str, field: &str) -> Result<Value, ToolError> {
        match Self::request(layout.state, part, &layout.values) {
            Request::Made(build) => Ok(build.request.clone()),
            Request::Absent => Err(ToolError::invalid(
                field,
                format!("there is no part {part:?}"),
            )),
            Request::Refused(err) => Err(err),
        }
    }

    /// Where `part` stands at `place`, as the worker takes it; None for a
    /// part that is measured as it was modeled.
    fn standing(
        &mut self,
        layout: &Layout<'_>,
        part: &str,
        place: Option<&Id>,
        field: &str,
    ) -> Result<Option<Value>, ToolError> {
        let Some(place) = place.map(Id::as_str) else {
            return Ok(None);
        };
        let Some(placement) = layout.state.placement(place).filter(|p| p.part == part) else {
            let why = match places_of(layout.state, part) {
                None => format!(
                    "{part} has no place yet: leave {field} out to measure it as modeled, or \
                     place it with place_part"
                ),
                Some(places) => {
                    format!("{part} has no place {place:?}. It stands at {places}")
                }
            };
            return Err(ToolError::invalid(field, why).in_part(part));
        };
        let pose = self
            .pose_of(layout, place, placement)
            .map_err(|err| kernel_as_input(part, err))?;
        Ok(Some(
            json!({ "rotation": pose.rotation, "move_mm": pose.move_mm }),
        ))
    }
}

/// The names of the places `part` stands at, or None without one.
fn places_of(state: &ProjectState, part: &str) -> Option<String> {
    let places: Vec<&str> = state
        .placements()
        .filter(|(_, placement)| placement.part == part)
        .map(|(id, _)| id)
        .collect();
    let named = places.iter().take(NAMED).copied().collect::<Vec<_>>();
    match places.len().saturating_sub(NAMED) {
        _ if places.is_empty() => None,
        0 => Some(named.join(", ")),
        more => Some(format!("{} and {more} more", named.join(", "))),
    }
}

/// `AS_MODELED`: a call about two parts named no place for `part`, which
/// stands somewhere. What was measured is then not what is built.
fn as_modeled(state: &ProjectState, part: &str, field: &str) -> Option<Warning> {
    let places = places_of(state, part)?;
    Some(Warning::new("AS_MODELED").in_part(part).saying(format!(
        "{part} was measured as modeled, not where it stands. Name one of its places in \
         {field}: {places}"
    )))
}

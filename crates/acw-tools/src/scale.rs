//! One scale for the whole project (F-103): `set_scale@1`, what follows the
//! scale, and what never does.
//!
//! `scale` is a number every expression knows ([`acw_core::params::SCALE`]):
//! the 7 of 1:7. A size of the real thing is written as `3400 mm / scale`, and
//! then a new scale moves it with everything that hangs on it. Nobody works
//! out a scaled number, neither the assistant nor the window (AD-04).
//!
//! - **What follows is the user's choice.** A length somebody typed stays as it
//!   is. `follow` ties it to the scale at the size it has, so nothing moves by
//!   that alone.
//! - **What a printer or a shop decides never follows** ([`KEPT`]): a wall, a
//!   hole, a pin, a gear's teeth. Screws, bearings and components have no size
//!   an expression could change, but for the length of a shaft, which is cut
//!   to fit. A step of a model that ties one to the scale
//!   is refused. The user's own comes with a warning (AD-17), as for a rule of
//!   the layout ([`crate::layouts::follows`]).

use std::collections::{BTreeMap, BTreeSet};

use acw_checks::vehicle::Measure;
use acw_core::params::SCALE;
use acw_core::{ChangeSet, Dimension, ProjectState, expr};
use serde::Serialize;
use serde_json::Value;

use crate::core_executor::{THROUGH, features_using, invalid, layout_using};
use crate::envelope::{Outcome, Warning};
use crate::error::{ErrorCode, ToolError};
use crate::parameter::unit_of;
use crate::policy::Actor;
use crate::references;
use crate::tools::set_scale::{ScaleMeasure, ScaledParameter, SetScaleInput};

/// The sizes that stay what they are at every scale, by the type and the
/// field of their feature, with what they are in words.
pub const KEPT: [(&str, &str, &str); 22] = [
    ("shell", "thickness", "the wall"),
    ("hole", "diameter", "the hole's diameter"),
    ("hole", "depth", "the hole's depth"),
    ("pin", "diameter", "the pin's diameter"),
    ("pin", "length", "the pin's length"),
    ("alignment_pin", "diameter", "the pin's diameter"),
    ("alignment_pin", "length", "the pin's length"),
    ("dovetail", "depth", "the dovetail's depth"),
    ("dovetail", "width", "the dovetail's width"),
    ("snap_fit", "length", "the arm's length"),
    ("snap_fit", "width", "the arm's width"),
    ("snap_fit", "undercut", "the hook"),
    ("split_joint", "width", "the joint's width"),
    ("split_joint", "depth", "the joint's depth"),
    ("split_joint", "wall", "the joint's wall"),
    ("split_joint", "tip", "the joint's tip"),
    ("gear", "module", "the gear's pitch"),
    ("gear", "diametral_pitch", "the gear's pitch"),
    ("gear", "width", "the gear's width"),
    ("gear", "backlash", "the gear's play"),
    ("gear", "bore.diameter", "the gear's bore"),
    ("gear", "bore.across_flat", "the gear's bore"),
];

/// The widths of what an extrusion cuts out of a body, by the shape in its
/// sketch. Such a cut may be the hole of an axle, which keeps its size, or a
/// wheel arch, which goes with the body. Nobody can tell the two apart, so
/// one that follows the scale is said and not refused.
const DRAWN: [(&str, &str); 4] = [
    ("circle", "d"),
    ("slot", "width"),
    ("polygon", "across_flats"),
    ("polygon", "across_corners"),
];

/// Whether the parameter `name` is one of the vehicle's own measures (F-411).
/// With them the skeleton keeps its proportions, so they are proposed to
/// follow the scale.
fn is_vehicles(name: &str) -> bool {
    name == "car_width" || Measure::ALL.iter().any(|m| m.limits().contains(&name))
}

/// A size that stays the same at every scale, with the names its expression
/// uses.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Kept {
    part: String,
    feature: String,
    what: &'static str,
    uses: BTreeSet<String>,
    /// It is one of [`DRAWN`], which may follow.
    drawn: bool,
}

/// The names that the expression `size` uses; none for a plain number.
fn names_in(size: Option<&Value>) -> BTreeSet<String> {
    size.and_then(Value::as_str)
        .filter(|source| *source != THROUGH)
        .and_then(|source| expr::parse(source).ok())
        .map(|source| source.names())
        .unwrap_or_default()
}

/// The kept sizes of `model` that an expression works out from others, and
/// those drawn for a cut.
fn kept(model: &ProjectState) -> Vec<Kept> {
    let mut found = Vec::new();
    // A part that follows another one has the other's sizes.
    let own = |part: &&str| acw_core::mirrored::original(model, part).is_none();
    for part in model.part_ids().filter(own) {
        let features = model.part(part).and_then(|graph| graph.get("features"));
        let features: &[Value] = features
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice);
        let cut: BTreeSet<&str> = features
            .iter()
            .filter(|one| one["type"] == "extrude" && one["operation"] == "cut")
            .filter_map(|one| one["profile"].as_str())
            .collect();
        for feature in features {
            let text = |key: &str| feature.get(key).and_then(Value::as_str);
            let mut keep = |what: &'static str, size: Option<&Value>, drawn: bool| {
                let uses = names_in(size);
                if !uses.is_empty() {
                    found.push(Kept {
                        part: part.to_string(),
                        feature: text("id").unwrap_or_default().to_string(),
                        what,
                        uses,
                        drawn,
                    });
                }
            };
            for (kind, field, what) in KEPT {
                if text("type") == Some(kind) {
                    let size = field.split('.').try_fold(feature, |at, key| at.get(key));
                    keep(what, size, false);
                }
            }
            if text("id").is_some_and(|id| cut.contains(id)) {
                let entities = feature.get("entities").and_then(Value::as_array);
                for entity in entities.into_iter().flatten() {
                    for (shape, field) in DRAWN {
                        let size = entity.get(shape).and_then(|shape| shape.get(field));
                        keep("the width of what is cut out", size, true);
                    }
                }
            }
        }
    }
    found
}

/// The kept sizes of `model` that follow the scale. Each uses only the names
/// it follows it through.
fn tied(model: &ProjectState) -> Vec<Kept> {
    let followers = model.params().followers();
    if followers.is_empty() {
        return Vec::new();
    }
    let mut found = kept(model);
    for one in &mut found {
        one.uses.retain(|name| followers.contains(name));
    }
    found.retain(|one| !one.uses.is_empty());
    found
}

/// What a parameter has to do with the scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToScale {
    /// It changes with the scale.
    Follows,
    /// It could: a length somebody typed, that no wall and no hole hangs on.
    Can,
    /// It could, and is one of the vehicle's own measures ([`is_vehicles`]).
    Proposed,
}

/// What each parameter of `model` has to do with the scale. One that is not
/// listed never follows it by itself.
pub fn to_scale(model: &ProjectState) -> BTreeMap<String, ToScale> {
    let params = model.params();
    if params.source(SCALE).is_some() {
        return BTreeMap::new();
    }
    let (followers, kept) = (params.followers(), kept(model));
    let known = params.names().filter_map(|name| {
        let is = if followers.contains(name) {
            ToScale::Follows
        } else {
            ties(model, name, &kept).ok()?;
            if is_vehicles(name) {
                ToScale::Proposed
            } else {
                ToScale::Can
            }
        };
        Some((name.to_string(), is))
    });
    known.collect()
}

/// The expression by which `name`, which does not follow the scale, does so
/// from the size it has now. The error says why it cannot.
fn ties(model: &ProjectState, name: &str, kept: &[Kept]) -> Result<String, String> {
    let params = model.params();
    if params.source(name).is_none() {
        return Err(format!("there is no parameter {name:?}"));
    }
    let from = params.uses(name);
    if !from.is_empty() {
        let from: Vec<String> = from.into_iter().collect();
        return Err(format!(
            "{name} is worked out from {}: let these follow the scale, and {name} goes with them",
            from.join(" and ")
        ));
    }
    let values = params.evaluate();
    let length = values
        .value(name)
        .filter(|value| value.dimension == Dimension::LENGTH)
        .ok_or_else(|| format!("{name} is no length, so it has no scale"))?;
    let hangs_on = params.dependents(name);
    let mut kept = kept.iter().filter(|one| !one.drawn);
    if let Some(kept) = kept.find(|one| !one.uses.is_disjoint(&hangs_on)) {
        return Err(format!(
            "{} of {}/{} hangs on {name} and has its real size at every scale; give it a size of \
             its own first",
            kept.what, kept.part, kept.feature
        ));
    }
    let real = (length.value * model.one_to() * 1e6).round() / 1e6;
    Ok(format!("{real} mm / {SCALE}"))
}

/// `set_scale@1`: the project's scale, and everything it moves.
pub(crate) fn set_scale(input: &SetScaleInput, model: &ProjectState) -> Result<Outcome, ToolError> {
    let mut change = ChangeSet::default();
    if !input.follow.is_empty() && model.params().source(SCALE).is_some() {
        return Err(invalid(
            "follow",
            "this project has a parameter of its own called scale; rename it first with \
             rename_parameter",
        ));
    }
    let (already, kept) = (model.params().followers(), kept(model));
    for (i, name) in input.follow.iter().enumerate() {
        let name = name.as_str();
        if !already.contains(name) {
            let source = ties(model, name, &kept);
            let source = source.map_err(|why| invalid(&format!("follow.{i}"), why))?;
            change = change.set_parameter(name, &source);
        }
    }
    change = change.set_scale(1.0 / input.one_to);
    let mut after = model.clone();
    after
        .apply(&change)
        .map_err(|err| ToolError::invalid_value("one_to", &err))?;
    let (was, now) = (model.params().evaluate(), after.params().evaluate());
    for (name, err) in &now.errors {
        if !was.errors.contains_key(name) {
            return Err(invalid("one_to", format!("{name} would fail: {err}")));
        }
    }
    let followers = after.params().followers();
    let moves = model.one_to() != after.one_to();
    let parameters = followers.iter().filter_map(|name| {
        let (from, to) = (was.value(name)?, now.value(name)?);
        let unit = unit_of(to)?;
        (name != SCALE && from != to).then(|| ScaledParameter {
            name: name.clone(),
            was: from.value,
            now: to.value,
            unit,
        })
    });
    let parameters: Vec<ScaledParameter> = parameters.collect();
    let using = if moves { followers } else { BTreeSet::new() };
    let used_by = features_using(&after, &using);
    let layout = layout_using(&after, &using);
    let imports = references::full_size_imports(&after);
    let mut affected: BTreeSet<String> = used_by
        .iter()
        .filter_map(|feature| feature.split_once('/'))
        .map(|(part, _)| part.to_string())
        .collect();
    if moves {
        affected.extend(imports.iter().cloned());
    }
    let stays = to_scale(&after)
        .into_iter()
        .filter(|(_, is)| *is == ToScale::Proposed);
    let mut outcome = Outcome::measured(&ScaleMeasure {
        one_to: after.one_to(),
        was_one_to: model.one_to(),
        parameters,
        used_by,
        elements: layout.elements,
        interfaces: layout.interfaces,
        places: layout.places,
        joints: layout.joints,
        import_count: imports.len(),
        blueprint_count: after.blueprints().filter(|(_, b)| b.full_size).count(),
        stays: stays.map(|(name, _)| name).collect(),
    });
    outcome.change = serde_json::to_value(&change).ok();
    outcome.affected = affected.into_iter().collect();
    Ok(outcome)
}

/// Whether the step of `actor` from `before` to `after` leaves every wall and
/// every hole at its real size (F-103). One that was tied to the scale before
/// does not count. One that was drawn for a cut is only warned about
/// ([`DRAWN`]).
pub(crate) fn keeps(
    before: &ProjectState,
    after: &ProjectState,
    actor: Actor,
) -> Result<Vec<Warning>, ToolError> {
    let now = tied(after);
    if now.is_empty() {
        return Ok(Vec::new());
    }
    let was = tied(before);
    let new = now.iter().filter(|one| {
        !was.iter()
            .any(|w| (&w.part, &w.feature, w.what) == (&one.part, &one.feature, one.what))
    });
    let said = |one: &Kept| {
        let through: Vec<&str> = one.uses.iter().map(String::as_str).collect();
        format!(
            "{} of {}/{} follows the project's scale through {}",
            one.what,
            one.part,
            one.feature,
            through.join(" and ")
        )
    };
    let refused = |one: &&Kept| actor.is_model() && !one.drawn;
    let Some(one) = new.clone().find(refused) else {
        let warnings = new.map(|one| {
            Warning::new("SCALED_SIZE")
                .in_part(&one.part)
                .at_feature(&one.feature)
                .saying(format!("{}, so another scale changes it", said(one)))
        });
        return Ok(warnings.collect());
    };
    let mut err = ToolError::new(
        ErrorCode::InvalidInput,
        format!(
            "{}, and walls, holes, joints and bought parts keep their real size at every scale \
             (F-103); give it a size that does not use the scale",
            said(one)
        ),
    )
    .in_part(&one.part)
    .at_feature(&one.feature);
    err.slip = true;
    Err(err)
}

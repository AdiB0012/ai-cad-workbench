//! The numbers that decide where a face lies: a feature's own, such as an
//! extrusion's distance, or those of the shape its sketch draws, such as a
//! rectangle's width. The searches for fixes change them: a wall that is too
//! thin ([`crate::print_fixes`], F-505), and two sides of a part that meet
//! only along an edge or a corner radius that does not fit
//! ([`crate::recovery`], F-214).

use std::collections::BTreeSet;

use acw_core::names::{FaceName, Tail};
use acw_core::params::SCALE;
use acw_core::{Dimension, Evaluation, ProjectState};
use serde_json::Value;

use crate::core_executor::{features_using, layout_using};
use crate::edit::to_input;
use crate::recovery::{Size, expression, features_of, position, text};

/// A number that decides where a face lies.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Number {
    /// The feature, or the sketch, that holds it.
    pub(crate) owner: String,
    /// The entity of the sketch and its shape.
    pub(crate) entity: Option<(String, String)>,
    pub(crate) field: &'static str,
    /// The expression it is.
    pub(crate) source: String,
}

impl Number {
    /// `field` of `feature`, or of a shape in it: an entity's id, its shape
    /// and the entity.
    pub(crate) fn of(
        feature: &Value,
        at: Option<(&str, &str, &Value)>,
        field: &'static str,
    ) -> Option<Self> {
        let holder = match at {
            Some((_, shape, entity)) => entity.get(shape)?,
            None => feature,
        };
        Some(Self {
            owner: text(feature, "id")?.to_string(),
            entity: at.map(|(id, shape, _)| (id.to_string(), shape.to_string())),
            field,
            source: text(holder, field)?.to_string(),
        })
    }
}

/// Where the numbers of a part are looked up: in its features, as `state`
/// holds them.
#[derive(Clone, Copy)]
pub(crate) struct Numbers<'s> {
    pub(crate) state: &'s ProjectState,
    pub(crate) part: &'s str,
}

impl<'s> Numbers<'s> {
    pub(crate) fn features(&self) -> &'s [Value] {
        features_of(self.state, self.part)
    }

    /// `wanted`, or `wanted_2` and so on when the part has that name.
    pub(crate) fn free_id(&self, wanted: &str) -> Option<String> {
        let graph = self.state.part(self.part)?;
        let bodies = graph.get("bodies").and_then(Value::as_array);
        let taken = |id: &str| {
            position(self.features(), id).is_some()
                || graph.get("aliases").is_some_and(|a| a.get(id).is_some())
                || bodies.is_some_and(|b| b.iter().any(|body| body.as_str() == Some(id)))
        };
        std::iter::once(wanted.to_string())
            .chain((2..100).map(|n| format!("{wanted}_{n}")))
            .find(|id| !taken(id))
    }

    /// The feature `id`, when it is of type `kind`.
    pub(crate) fn feature(&self, id: &str, kind: &str) -> Option<&'s Value> {
        let features = self.features();
        let feature = &features[position(features, id)?];
        (text(feature, "type") == Some(kind)).then_some(feature)
    }

    /// The sketch `feature` alone draws its profile from: a change of a
    /// sketch that others use too would change them.
    pub(crate) fn own_sketch(&self, feature: &Value) -> Option<&'s Value> {
        let sketch = self.feature(text(feature, "profile")?, "sketch")?;
        let (id, user) = (text(sketch, "id")?, text(feature, "id")?);
        let shared = self
            .features()
            .iter()
            .any(|f| text(f, "id") != Some(user) && draws_from(f, id));
        (!shared).then_some(sketch)
    }

    /// The numbers of `sketch` that may be the width of what `side`, an
    /// entity or a side of a shape, bounds.
    pub(crate) fn drawn(&self, sketch: &Value, side: &str) -> Vec<Number> {
        let (id, side) = side.split_once('.').unwrap_or((side, ""));
        let entities = sketch.get("entities").and_then(Value::as_array);
        let Some(entity) = entities.and_then(|list| Some(&list[position(list, id)?])) else {
            return Vec::new();
        };
        let across: &[&'static str] = match side {
            "south" | "north" => &["width"],
            "east" | "west" => &["length"],
            _ => &["width", "length"],
        };
        let of = |shape: &str, fields: &[&'static str]| -> Vec<Number> {
            fields
                .iter()
                .filter_map(|&field| Number::of(sketch, Some((id, shape, entity)), field))
                .collect()
        };
        for (shape, fields) in [
            ("rect", across),
            ("slot", &["width"][..]),
            ("circle", &["d"][..]),
            ("polygon", &["across_flats"][..]),
        ] {
            if entity.get(shape).is_some() {
                return of(shape, fields);
            }
        }
        // Lines have no width of their own. A parameter in their points may
        // be it.
        let mut names = BTreeSet::new();
        crate::core_executor::rewrite_quantities(&mut entity.clone(), &mut |source| {
            if let Ok(parsed) = acw_core::expr::parse(source) {
                names.extend(parsed.names());
            }
            None
        });
        let owner = text(sketch, "id").unwrap_or_default();
        names
            .into_iter()
            .map(|name| Number {
                owner: owner.to_string(),
                entity: None,
                field: "value",
                source: name,
            })
            .collect()
    }

    /// The length an expression of the part gives, in mm.
    pub(crate) fn length(&self, source: &str) -> Option<f64> {
        let values = self.state.params().evaluate();
        values.resolve(source, Dimension::LENGTH).ok()
    }

    /// `number` as a size to set: the parameter it is, when nothing but
    /// `owners`, the features to change, uses it, so they stay tied to it
    /// (F-102); else the number itself.
    pub(crate) fn sized(
        &self,
        number: &Number,
        owners: &BTreeSet<String>,
        was_mm: f64,
        value_mm: f64,
    ) -> Option<Size> {
        match self.parameter(number, owners) {
            Some(name) => Some(Size {
                part: None,
                feature: None,
                parameter: Some(name.to_string()),
                field: "value",
                was_mm,
                value_mm,
                expression: expression(self.state.params().source(name)?),
            }),
            None => self.own_size(number, was_mm, value_mm),
        }
    }

    /// The parameter `number` is, when nothing but `owners` uses it.
    pub(crate) fn parameter<'n>(
        &self,
        number: &'n Number,
        owners: &BTreeSet<String>,
    ) -> Option<&'n str> {
        let params = self.state.params();
        let name = number.source.trim();
        params.source(name)?;
        let used = params.dependents(name);
        let users = features_using(self.state, &used);
        let free = used == BTreeSet::from([name.to_string()])
            && layout_using(self.state, &used).is_empty()
            && users.iter().all(|user| owners.contains(user));
        free.then_some(name)
    }

    /// Who else goes by the parameters that `number` is worked out from: the
    /// other parts by id, and whether the project's layout does.
    pub(crate) fn others(&self, number: &Number) -> (Vec<String>, bool) {
        let named =
            acw_core::expr::parse(&number.source).map_or_else(|_| BTreeSet::new(), |e| e.names());
        let params = self.state.params();
        // Two sizes that follow the scale do not go by each other (F-103).
        let scale = |name: &&String| *name == SCALE && params.source(SCALE).is_none();
        let used: BTreeSet<String> = named
            .iter()
            .filter(|name| !scale(name))
            .flat_map(|name| params.dependents(name))
            .collect();
        let parts: BTreeSet<String> = features_using(self.state, &used)
            .iter()
            .filter_map(|user| user.split_once('/'))
            .map(|(part, _)| part.to_string())
            .filter(|part| part != self.part)
            .collect();
        let layout = !layout_using(self.state, &used).is_empty();
        (parts.into_iter().collect(), layout)
    }

    /// `number` itself as a size to set. Lines have none to set in a
    /// parameter's place.
    pub(crate) fn own_size(&self, number: &Number, was_mm: f64, value_mm: f64) -> Option<Size> {
        (number.field != "value").then(|| Size {
            part: Some(self.part.to_string()),
            feature: Some(number.owner.clone()),
            parameter: None,
            field: number.field,
            was_mm,
            value_mm,
            expression: expression(&number.source),
        })
    }

    /// `entity` of `sketch` as `edit_sketch` takes it.
    pub(crate) fn entity_input(&self, sketch: &str, entity: &str) -> Option<Value> {
        let input = to_input(self.feature(sketch, "sketch")?);
        let entities = input.get("entities")?.as_array()?;
        Some(entities[position(entities, entity)?].clone())
    }
}

/// The face a copy was made of: `row[1]/bore[a].wall` is `bore[a].wall`.
pub(crate) fn copied(name: FaceName) -> FaceName {
    match name.tail {
        Tail::Copy(inner) => copied(*inner),
        _ => name,
    }
}

/// The parameter `name` as the size at which `lack` comes up to zero: how
/// much of something there is with given values of the parameters, below what
/// it takes. It goes in a straight line with the parameter. None when it does
/// not follow the parameter.
pub(crate) fn solved(
    state: &ProjectState,
    name: &str,
    lack: impl Fn(&Evaluation) -> Option<f64>,
) -> Option<Size> {
    let source = state.params().source(name)?;
    let values = state.params().evaluate();
    let was_mm = values.resolve(name, Dimension::LENGTH).ok()?;
    let mut larger = state.params().clone();
    larger.set(name, &format!("{} mm", was_mm + 1.0)).ok()?;
    let now = lack(&values)?;
    let rate = lack(&larger.evaluate())? - now;
    let value_mm = past(was_mm, was_mm - now / rate)?;
    Some(Size {
        part: None,
        feature: None,
        parameter: Some(name.to_string()),
        field: "value",
        was_mm,
        value_mm,
        expression: expression(source),
    })
}

/// Up to the next whole hundredth, as values show (NF-21).
pub(crate) fn hundredths_up(mm: f64) -> f64 {
    (mm * 100.0 - 1e-6).ceil() / 100.0
}

/// `value_mm` in whole hundredths, a little further from `was_mm` rather than
/// nearer. None for a size that vanishes or cannot be worked out.
pub(crate) fn past(was_mm: f64, value_mm: f64) -> Option<f64> {
    let value_mm = if value_mm > was_mm {
        hundredths_up(value_mm)
    } else {
        (value_mm * 100.0 + 1e-6).floor() / 100.0
    };
    (value_mm.is_finite() && value_mm > 0.0).then_some(value_mm)
}

/// Whether `value`, a feature or a piece of one, uses the sketch `id`.
fn draws_from(value: &Value, id: &str) -> bool {
    match value {
        Value::Object(fields) => fields.iter().any(|(key, value)| match key.as_str() {
            "profile" | "path" | "sketch" | "line" => value.as_str() == Some(id),
            "profiles" => value.as_array().is_some_and(|all| {
                all.iter()
                    .any(|one| one.as_str() == Some(id) || draws_from(one, id))
            }),
            "sketch_line" => value
                .as_str()
                .and_then(|line| line.split_once('.'))
                .is_some_and(|(sketch, _)| sketch == id),
            _ => draws_from(value, id),
        }),
        Value::Array(items) => items.iter().any(|item| draws_from(item, id)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use acw_core::ChangeSet;
    use serde_json::json;

    use super::*;

    /// F-103: a wheelbase that follows the scale says nothing about a rib
    /// that does too.
    #[test]
    fn a_size_that_follows_the_scale_goes_by_no_other_one_that_does() {
        let part = |name: &str, distance: &str| {
            json!({ "schema_version": 1, "part": name, "bodies": ["main"], "aliases": {},
                    "features": [
                { "type": "sketch", "id": "outline", "intent": "i", "on": { "plane": "XY" },
                  "entities": [{ "id": "r", "rect": { "centre": ["0 mm", "0 mm"],
                      "length": "wheelbase", "width": "10 mm" } }] },
                { "type": "extrude", "id": "body", "intent": "i", "profile": "outline",
                  "distance": distance, "operation": "new" }] })
        };
        let mut state = ProjectState::new();
        let change = ChangeSet::default()
            .set_scale(1.0 / 7.0)
            .set_parameter("wheelbase", "3402 mm / scale")
            .set_part("rib", part("rib", "5 mm / scale"))
            .set_part("tray", part("tray", "wheelbase / 10"));
        state.apply(&change).unwrap();
        let others = |source: &str| {
            let numbers = Numbers {
                state: &state,
                part: "rib",
            };
            numbers.others(&Number {
                owner: "body".into(),
                entity: None,
                field: "distance",
                source: source.into(),
            })
        };
        assert_eq!(others("5 mm / scale"), (Vec::new(), false));
        assert_eq!(others("wheelbase / 100"), (vec!["tray".into()], false));
    }
}

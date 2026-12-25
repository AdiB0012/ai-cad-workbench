//! Fixes for a corner radius that does not fit its rectangle (F-101, F-214):
//! half the shorter side is the largest that does (Appendix B, 4.2). The
//! radius goes down to that, or the parameter that the change set goes back
//! as far as it has to. One fix mends every radius the change made too large.

use std::collections::BTreeSet;

use acw_core::{Dimension, Evaluation, ProjectState};
use serde_json::{Value, json};

use super::{Drawn, FixAction, Place, Search, Size, Way, features_of, suppressed, text};
use crate::numbers::{Number, Numbers, past, solved};

/// How much of the largest radius a fix takes. The largest comes first. It
/// takes up the shorter sides, and a feature may refer to the face of one, so
/// the second leaves a straight piece of every side: a twentieth of it.
const SHARES: [f64; 2] = [1.0, 0.95];

/// The sizes of a rectangle with round corners, as its sketch holds them.
struct Rounded<'g> {
    radius: &'g str,
    sides: [&'g str; 2],
}

impl<'g> Rounded<'g> {
    fn of(entity: &'g Value) -> Option<Self> {
        let rect = entity.get("rect")?;
        Some(Self {
            radius: text(rect, "corner_radius")?,
            sides: [text(rect, "length")?, text(rect, "width")?],
        })
    }

    fn radius_mm(&self, values: &Evaluation) -> Option<f64> {
        values.resolve(self.radius, Dimension::LENGTH).ok()
    }

    /// The largest radius that fits.
    fn largest_mm(&self, values: &Evaluation) -> Option<f64> {
        let [length, width] = self
            .sides
            .map(|side| values.resolve(side, Dimension::LENGTH));
        Some(length.ok()?.min(width.ok()?) / 2.0)
    }

    /// How far the radius stays below `share` of the largest.
    fn room_mm(&self, values: &Evaluation, share: f64) -> Option<f64> {
        Some(share * self.largest_mm(values)? - self.radius_mm(values)?)
    }
}

/// A rectangle whose corner radius does not fit, and where it is drawn.
struct Tight<'g> {
    part: &'g str,
    sketch: &'g str,
    entity: &'g str,
    rounded: Rounded<'g>,
    radius: Number,
}

impl<'g> Tight<'g> {
    /// All of them in the project, in the order of its parts. A suppressed
    /// sketch draws none.
    fn all(state: &'g ProjectState) -> Vec<Self> {
        let values = state.params().evaluate();
        let mut all = Vec::new();
        for part in state.part_ids() {
            for sketch in features_of(state, part) {
                if text(sketch, "type") != Some("sketch") || suppressed(sketch) {
                    continue;
                }
                let entities = sketch.get("entities").and_then(Value::as_array);
                all.extend(entities.into_iter().flatten().filter_map(|entity| {
                    let rounded = Rounded::of(entity)?;
                    let id = text(entity, "id")?;
                    (rounded.room_mm(&values, 1.0)? < 0.0).then_some(Self {
                        part,
                        sketch: text(sketch, "id")?,
                        entity: id,
                        rounded,
                        radius: Number::of(sketch, Some((id, "rect", entity)), "corner_radius")?,
                    })
                }));
            }
        }
        all
    }

    fn is(&self, other: &Tight<'_>) -> bool {
        (self.part, self.sketch, self.entity) == (other.part, other.sketch, other.entity)
    }
}

impl Search {
    /// The changes that make the corner radius that failed at `at` fit, and
    /// every other that the change made too large. The parameter the refused
    /// change sets comes first when the radius follows it. When the rectangle
    /// got smaller instead, the radius does, and the change is made. Empty for
    /// any other failure.
    pub(super) fn radii(&self, at: &Place) -> Vec<Way> {
        let mut tight = Tight::all(&self.after);
        let Some(failed) = tight.iter().find(|one| self.names(at, one)) else {
            return Vec::new();
        };
        let changed = self.parameter_set();
        let follows = changed.is_some_and(|name| self.follows(failed.rounded.radius, name));
        // Another part that was broken before may stay so.
        let before = Tight::all(&self.base);
        tight.retain(|one| one.part == at.part || !before.iter().any(|old| old.is(one)));
        let own = SHARES.map(|share| self.fitted(&tight, share));
        let set = SHARES.map(|share| {
            let size = self.fitted_by(changed?, &tight, share)?;
            Some(Way::Set { size, joins: false })
        });
        let ways = if follows { [set, own] } else { [own, set] };
        ways.into_iter().flatten().flatten().collect()
    }

    /// Whether the error names the radius of `one`.
    fn names(&self, at: &Place, one: &Tight<'_>) -> bool {
        let index = || {
            let field = self.error.field.as_deref()?;
            let index = field
                .strip_prefix("entities[")?
                .strip_suffix("].rect.corner_radius")?;
            index.parse::<usize>().ok()
        };
        let entity = || {
            let features = features_of(&self.after, &at.part);
            let sketch = features
                .iter()
                .find(|f| text(f, "id") == Some(&at.feature))?;
            text(sketch.get("entities")?.get(index()?)?, "id")
        };
        one.part == at.part && one.sketch == at.feature && entity() == Some(one.entity)
    }

    /// Whether the size `source` follows the parameter `name`.
    fn follows(&self, source: &str, name: &str) -> bool {
        let follows = self.after.params().dependents(name);
        acw_core::expr::parse(source).is_ok_and(|parsed| !parsed.names().is_disjoint(&follows))
    }

    /// Every radius of `tight` at `share` of the largest that fits: by the
    /// parameter it is, when nothing but these sketches uses that, or as a
    /// number.
    fn fitted(&self, tight: &[Tight<'_>], share: f64) -> Option<Way> {
        let values = self.after.params().evaluate();
        let sketch_of = |one: &Tight<'_>| format!("{}/{}", one.part, one.sketch);
        let owners: BTreeSet<String> = tight.iter().map(sketch_of).collect();
        let (mut parameters, mut shapes) = (Vec::<Size>::new(), Vec::new());
        let mut numbers = Vec::new();
        for one in tight {
            let was_mm = one.rounded.radius_mm(&values)?;
            let value_mm = past(was_mm, share * one.rounded.largest_mm(&values)?)?;
            let of_part = Numbers {
                state: &self.after,
                part: one.part,
            };
            let size = of_part.sized(&one.radius, &owners, was_mm, value_mm)?;
            if size.parameter.is_some() {
                // A radius that rectangles share fits the smallest of them.
                match parameters
                    .iter_mut()
                    .find(|p| p.parameter == size.parameter)
                {
                    Some(shared) => shared.value_mm = shared.value_mm.min(value_mm),
                    None => parameters.push(size),
                }
                continue;
            }
            shapes.push(Drawn {
                part: one.part.to_string(),
                sketch: one.sketch.to_string(),
                entity: one.entity.to_string(),
                shape: "rect".into(),
                set: vec![("corner_radius_mm", json!(value_mm))],
            });
            if !numbers.contains(&size) {
                numbers.push(size);
            }
        }
        let sizes = [parameters.clone(), numbers].concat();
        Some(Way::Redraw {
            shapes,
            parameters,
            action: FixAction::Smaller { sizes },
        })
    }

    /// The parameter `name` at the value where every radius of `tight` comes
    /// down to `share` of the largest that fits, as far as the parameter moves
    /// them.
    fn fitted_by(&self, name: &str, tight: &[Tight<'_>], share: f64) -> Option<Size> {
        let solve = |one: &Tight<'_>| {
            solved(&self.after, name, |values| {
                one.rounded.room_mm(values, share)
            })
        };
        let moved = |size: &Size| (size.value_mm - size.was_mm).abs();
        tight
            .iter()
            .filter_map(solve)
            .max_by(|a, b| moved(a).total_cmp(&moved(b)))
    }
}

//! Fixes for a corner radius that does not fit its rectangle (F-101, F-214):
//! half the shorter side is the largest that does (Appendix B, 4.2). The
//! radius goes down to that, or the parameter that the change set goes back
//! as far as it has to.

use acw_core::{Dimension, Evaluation};
use serde_json::{Value, json};

use super::{FixAction, Place, Search, Size, Way, features_of, suppressed, text};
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

impl Search {
    /// The changes that make the corner radius that failed at `at` fit. The
    /// parameter the refused change sets comes first when the radius follows
    /// it. When the rectangle got smaller instead, the radius does, and the
    /// change is made. Empty for any other failure.
    pub(super) fn radii(&self, at: &Place) -> Vec<Way> {
        let numbers = Numbers {
            state: &self.after,
            part: &at.part,
        };
        let values = self.after.params().evaluate();
        let refused = || {
            let field = self.error.field.as_deref()?;
            let index = field
                .strip_prefix("entities[")?
                .strip_suffix("].rect.corner_radius")?;
            let sketch = numbers.feature(&at.feature, "sketch")?;
            let entity = sketch.get("entities")?.get(index.parse::<usize>().ok()?)?;
            let rounded = Rounded::of(entity)?;
            let number = Number::of(
                sketch,
                Some((text(entity, "id")?, "rect", entity)),
                "corner_radius",
            )?;
            (rounded.room_mm(&values, 1.0)? < 0.0).then_some((rounded, number))
        };
        let Some((rounded, number)) = refused() else {
            return Vec::new();
        };
        let own = || {
            let fitted = |share| self.fitted(&numbers, &rounded, &number, share);
            SHARES.into_iter().filter_map(fitted)
        };
        let set = |name: &str| {
            let sizes = SHARES.map(|share| self.all_fitted_by(name, share));
            let way = |size| Way::Set { size, joins: false };
            sizes.into_iter().flatten().map(way).collect::<Vec<_>>()
        };
        let mut ways: Vec<Way> = Vec::new();
        match self.parameter_set() {
            Some(name) if self.follows(rounded.radius, name) => {
                ways.extend(set(name));
                ways.extend(own());
            }
            changed => {
                ways.extend(own());
                ways.extend(changed.map(set).unwrap_or_default());
            }
        }
        ways
    }

    /// Whether the size `source` follows the parameter `name`.
    fn follows(&self, source: &str, name: &str) -> bool {
        let follows = self.after.params().dependents(name);
        acw_core::expr::parse(source).is_ok_and(|parsed| !parsed.names().is_disjoint(&follows))
    }

    /// The radius of `rounded` at `share` of the largest that fits: by the
    /// parameter it is, when nothing else uses that, or as a number.
    fn fitted(
        &self,
        numbers: &Numbers<'_>,
        rounded: &Rounded<'_>,
        number: &Number,
        share: f64,
    ) -> Option<Way> {
        let values = self.after.params().evaluate();
        let was_mm = rounded.radius_mm(&values)?;
        let value_mm = past(was_mm, share * rounded.largest_mm(&values)?)?;
        let owners = [format!("{}/{}", numbers.part, number.owner)].into();
        let size = numbers.sized(number, &owners, was_mm, value_mm)?;
        if size.parameter.is_some() {
            return Some(Way::Set { size, joins: false });
        }
        let (entity, shape) = number.entity.clone()?;
        Some(Way::Redraw {
            sketch: number.owner.clone(),
            entity,
            shape,
            set: vec![("corner_radius_mm", json!(value_mm))],
            action: FixAction::Smaller { sizes: vec![size] },
        })
    }

    /// The parameter `name` at the value where every corner radius of the
    /// project that does not fit comes down to `share` of the largest that
    /// does, as far as the parameter moves them.
    fn all_fitted_by(&self, name: &str, share: f64) -> Option<Size> {
        let values = self.after.params().evaluate();
        let sketches = self.after.part_ids().flat_map(|part| {
            let features = features_of(&self.after, part).iter();
            features.filter(|f| text(f, "type") == Some("sketch") && !suppressed(f))
        });
        sketches
            .filter_map(|sketch| sketch.get("entities")?.as_array())
            .flatten()
            .filter_map(Rounded::of)
            .filter(|rounded| rounded.room_mm(&values, 1.0).is_some_and(|room| room < 0.0))
            .filter_map(|rounded| {
                solved(&self.after, name, |values| rounded.room_mm(values, share))
            })
            .max_by(|a, b| {
                let moved = |size: &Size| (size.value_mm - size.was_mm).abs();
                moved(a).total_cmp(&moved(b))
            })
    }
}

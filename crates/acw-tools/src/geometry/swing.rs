//! How far a smooth loft swings out between its profiles (F-101, F-201).
//!
//! The worker measures it with each rebuild: how far the surface leaves a
//! calm one through the same profiles, where it does so most for the loft's
//! thickness (architecture, "Worker API"). Past [`LIMIT`] a change says so
//! with a `LOFT_SWINGS` warning, which holds nothing up (AD-17). The number
//! that the warning, `add_loft` and `set_feature` give is what one sees
//! there: how far the surface strays from straight sides.

use serde_json::{Map, Value, json};

use crate::envelope::Warning;

/// How far a loft may swing out, as a share of its thickness: four times a
/// profile's area over its outline, the diameter of a round one. Bends that
/// profiles draw evenly stay below 0.045, and so do the lofts of a watering
/// can the owner took as good, at 0.012. A profile out of line, a sudden
/// step, or profiles spaced unevenly give 0.05 and more (ACW-188).
pub const LIMIT: f64 = 0.05;

/// By how much of itself a loft's share may change and still count as the
/// same: a part scaled as a whole keeps its shape.
const SAME: f64 = 0.01;

/// Where a smooth loft swings out most for its thickness.
#[derive(Debug, Clone, PartialEq)]
pub struct Swing {
    pub feature: String,
    /// How far the surface leaves a calm one, which the limit goes by.
    pub mm: f64,
    /// How far it strays from the straight sides between the two profiles.
    pub stray_mm: f64,
    pub thickness_mm: f64,
    /// The ids of the two profiles it happens between.
    pub between: [String; 2],
}

impl Swing {
    fn read(made: &Value) -> Option<Self> {
        let swing = made.get("swing")?;
        let number = |key: &str| swing.get(key).and_then(Value::as_f64);
        let between: Vec<&str> = swing
            .get("between")?
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let [a, b] = between[..] else { return None };
        Some(Self {
            feature: made.get("id")?.as_str()?.to_string(),
            mm: number("mm")?,
            stray_mm: number("stray_mm")?,
            thickness_mm: number("thickness_mm")?,
            between: [a.to_string(), b.to_string()],
        })
    }

    fn share(&self) -> f64 {
        self.mm / self.thickness_mm
    }

    /// Whether the loft swings out further than [`LIMIT`] allows.
    pub fn too_far(&self) -> bool {
        self.share() > LIMIT
    }

    fn warning(&self, part: &str) -> Warning {
        let [a, b] = &self.between;
        Warning::new("LOFT_SWINGS")
            .in_part(part)
            .at_feature(&self.feature)
            .saying(format!(
                "between {a} and {b} the surface strays {:.2} mm from straight sides, more than \
                 a calm bend through the profiles needs. Add a profile between them, space the \
                 profiles evenly, or make two lofts that meet at the turn",
                self.stray_mm
            ))
    }
}

/// The smooth lofts of a rebuild result, in the order of the features.
pub fn swings(result: &Value) -> Vec<Swing> {
    result
        .get("features")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Swing::read)
        .collect()
}

/// How far `feature` strays, for its tool's result: nothing when it is no
/// smooth loft.
pub(super) fn measured(result: &Value, feature: &str) -> Map<String, Value> {
    match swings(result).into_iter().find(|s| s.feature == feature) {
        Some(Swing {
            stray_mm, between, ..
        }) => Map::from_iter([
            ("stray_mm".to_string(), json!(stray_mm)),
            ("stray_between".to_string(), json!(between)),
        ]),
        None => Map::new(),
    }
}

/// The lofts of a part that swing out too far in `now`, after a change. One
/// that did so in `before`, by the same share of its thickness, is no news.
pub fn news<'a>(before: &'a [Swing], now: &'a [Swing]) -> impl Iterator<Item = &'a Swing> {
    now.iter().filter(|swing| {
        swing.too_far()
            && !before.iter().any(|was| {
                was.feature == swing.feature
                    && was.too_far()
                    && (was.share() - swing.share()).abs() <= SAME * was.share()
            })
    })
}

/// A warning for each loft of `part` that swings out too far since the
/// change from `before` to `now`.
pub(super) fn too_far_now(part: &str, before: Option<&Value>, now: &Value) -> Vec<Warning> {
    let (before, now) = (before.map(swings).unwrap_or_default(), swings(now));
    news(&before, &now)
        .map(|swing| swing.warning(part))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built(lofts: &[(&str, f64, f64)]) -> Value {
        let features: Vec<Value> = lofts
            .iter()
            .map(|(id, mm, thickness_mm)| {
                json!({ "id": id, "faces_made": [], "swing": {
                    "mm": mm, "stray_mm": 1.1 * mm, "thickness_mm": thickness_mm,
                    "between": ["s2", "s3"] } })
            })
            .chain([json!({ "id": "base", "faces_made": ["base.end"] })])
            .collect();
        json!({ "features": features })
    }

    #[test]
    fn a_loft_past_the_limit_is_named_with_its_place_and_what_helps() {
        let warnings = too_far_now("can", None, &built(&[("body", 1.5, 20.0)]));
        assert_eq!(warnings.len(), 1);
        let w = &warnings[0];
        assert_eq!(w.code, "LOFT_SWINGS");
        assert_eq!(w.part.as_deref(), Some("can"));
        assert_eq!(w.feature.as_deref(), Some("body"));
        let message = w.message.as_deref().unwrap();
        for said in [
            "between s2 and s3",
            "1.65 mm",
            "profile between",
            "evenly",
            "two lofts",
        ] {
            assert!(message.contains(said), "{message}");
        }
    }

    #[test]
    fn a_calm_loft_and_other_features_are_not_named() {
        assert_eq!(too_far_now("can", None, &built(&[])), []);
        assert_eq!(too_far_now("can", None, &built(&[("body", 1.0, 20.0)])), []);
        assert_eq!(
            too_far_now("can", None, &built(&[("body", 1.01, 20.0)])).len(),
            1
        );
    }

    #[test]
    fn a_loft_is_named_again_only_when_its_shape_changes() {
        let was = built(&[("body", 1.75, 20.0)]);
        // The part twice as large, or changed elsewhere.
        for same in [
            built(&[("body", 1.75, 20.0)]),
            built(&[("body", 3.5, 40.0)]),
        ] {
            assert_eq!(too_far_now("can", Some(&was), &same), []);
        }
        // Better, but not good yet; worse; and another loft.
        for other in [
            built(&[("body", 1.4, 20.0)]),
            built(&[("body", 1.9, 20.0)]),
            built(&[("body", 1.75, 20.0), ("spout", 2.0, 10.0)]),
        ] {
            assert_eq!(too_far_now("can", Some(&was), &other).len(), 1);
        }
        // One that was calm before.
        let calm = built(&[("body", 0.5, 20.0)]);
        assert_eq!(too_far_now("can", Some(&calm), &was).len(), 1);
    }

    #[test]
    fn a_smooth_loft_reports_how_far_it_strays() {
        let result = built(&[("body", 0.5, 20.0)]);
        assert_eq!(
            Value::Object(measured(&result, "body")),
            json!({ "stray_mm": 0.55, "stray_between": ["s2", "s3"] })
        );
        assert!(measured(&result, "base").is_empty());
    }
}

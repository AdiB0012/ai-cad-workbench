//! Cuts that take nothing away (F-101).
//!
//! An extrusion that cuts out of the part instead of into it, or a profile
//! that lies beside it, leaves the part as it was. The part still rebuilds,
//! and a later change may bring the two together, so it is no error: the
//! change that makes a cut miss goes through with a `CUTS_NOTHING` warning.
//! The worker says which cuts do (architecture, "Worker API").

use serde_json::Value;

use crate::envelope::Warning;

/// The cuts of a rebuild result that take nothing away, in the order of the
/// features.
fn idle(result: &Value) -> Vec<&str> {
    result
        .get("features")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|made| made.get("cuts_nothing") == Some(&Value::Bool(true)))
        .filter_map(|made| made.get("id")?.as_str())
        .collect()
}

/// A warning for each cut of `part` that takes nothing away since the change
/// from `before` to `now`. One that took nothing away before is no news.
pub(super) fn misses_now(part: &str, before: Option<&Value>, now: &Value) -> Vec<Warning> {
    let was = before.map(idle).unwrap_or_default();
    idle(now)
        .into_iter()
        .filter(|id| !was.contains(id))
        .map(|id| {
            Warning::new("CUTS_NOTHING")
                .in_part(part)
                .at_feature(id)
                .saying(
                    "the cut takes nothing away: it does not reach into the part. A sketch on a \
                     face looks out of the part, so a cut from it goes in with the direction \
                     \"reverse\"; else move the sketch or make the cut longer",
                )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn built(cuts: &[(&str, bool)]) -> Value {
        let entry = |(id, nothing): &(&str, bool)| {
            let mut made = json!({ "id": id, "faces_made": [] });
            if *nothing {
                made["cuts_nothing"] = json!(true);
            }
            made
        };
        json!({ "features": cuts.iter().map(entry).collect::<Vec<_>>() })
    }

    #[test]
    fn a_cut_that_takes_nothing_away_is_named_once() {
        let now = built(&[("base", false), ("slot", true)]);
        let warnings = misses_now("plate", None, &now);
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].code, "CUTS_NOTHING");
        assert_eq!(warnings[0].part.as_deref(), Some("plate"));
        assert_eq!(warnings[0].feature.as_deref(), Some("slot"));
        assert!(warnings[0].message.as_deref().unwrap().contains("reverse"));
        // It is said again only after the cut has met the part.
        assert_eq!(misses_now("plate", Some(&now), &now), []);
        let met = built(&[("base", false), ("slot", false)]);
        assert_eq!(misses_now("plate", Some(&now), &met), []);
        assert_eq!(misses_now("plate", Some(&met), &now).len(), 1);
    }
}

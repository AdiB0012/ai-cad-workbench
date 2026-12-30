//! How near a loft stays to the lines it follows (F-101).
//!
//! The worker measures it with each rebuild, from many places on the finished
//! surface: the largest distance to each line, and where along the loft it is
//! (architecture, "Worker API"). `add_traced_body` and `set_feature` report
//! the numbers, and the window shows them.

use serde_json::{Map, Value, json};

/// The lines that `feature` of a rebuild result follows, each with how far
/// the loft lies from it, for its tool's result: nothing when it follows none.
pub(super) fn measured(result: &Value, feature: &str) -> Map<String, Value> {
    let kept = lines(result, feature);
    if kept.is_empty() {
        return Map::new();
    }
    let lines: Vec<Value> = (kept.iter())
        .map(|kept| json!({ "line": kept.line, "off_mm": kept.off_mm, "at_mm": kept.at_mm }))
        .collect();
    Map::from_iter([("lines".to_string(), json!(lines))])
}

/// A line a loft follows.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    pub line: String,
    /// The largest distance between the two, in mm.
    pub off_mm: f64,
    /// Where that is, along the loft.
    pub at_mm: f64,
}

/// The lines that `feature` of a rebuild result follows.
pub fn lines(result: &Value, feature: &str) -> Vec<Kept> {
    let features = result["features"].as_array().into_iter().flatten();
    let made = features
        .into_iter()
        .find(|made| made["id"].as_str() == Some(feature));
    let guides = made.and_then(|made| made["guides"].as_array());
    let kept = |guide: &Value| {
        Some(Kept {
            line: guide["line"].as_str()?.to_owned(),
            off_mm: guide["mm"].as_f64()?,
            at_mm: guide["at_mm"].as_f64()?,
        })
    };
    guides.into_iter().flatten().filter_map(kept).collect()
}

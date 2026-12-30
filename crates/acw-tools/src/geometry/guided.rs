//! How near a loft stays to the lines it follows (F-101).
//!
//! The worker measures it with each rebuild, from many places on the finished
//! surface: the largest distance to each line, and where along the loft it is
//! (architecture, "Worker API"). `add_traced_body` and `set_feature` report
//! the numbers, and the window shows them.

use acw_core::graph::Way;
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// The lines that `feature` of a rebuild result follows, each with how far
/// the loft lies from it, for its tool's result: nothing when it follows none.
pub(super) fn measured(result: &Value, feature: &str) -> Map<String, Value> {
    let kept = lines(result);
    let lines: Vec<Value> = (kept.iter())
        .filter(|kept| kept.feature == feature)
        .map(|kept| json!({ "line": kept.line, "off_mm": kept.off_mm, "at_mm": kept.at_mm }))
        .collect();
    if lines.is_empty() {
        return Map::new();
    }
    Map::from_iter([("lines".to_string(), json!(lines))])
}

/// A line a loft follows.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    /// The loft.
    pub feature: String,
    pub line: String,
    /// The side of the loft that keeps to it.
    pub side: Way,
    /// The largest distance between the two, in mm.
    pub off_mm: f64,
    /// Where that is, along the loft.
    pub at_mm: f64,
}

/// The lines that the lofts of a rebuild result follow, in the order of the
/// features.
pub fn lines(result: &Value) -> Vec<Kept> {
    let features = result["features"].as_array().into_iter().flatten();
    let kept = |made: &Value, guide: &Value| {
        Some(Kept {
            feature: made["id"].as_str()?.to_owned(),
            line: guide["line"].as_str()?.to_owned(),
            side: Way::deserialize(&guide["side"]).ok()?,
            off_mm: guide["mm"].as_f64()?,
            at_mm: guide["at_mm"].as_f64()?,
        })
    };
    let of = |made: &Value| {
        let guides = made["guides"].as_array().into_iter().flatten();
        guides
            .filter_map(|guide| kept(made, guide))
            .collect::<Vec<Kept>>()
    };
    features.flat_map(of).collect()
}

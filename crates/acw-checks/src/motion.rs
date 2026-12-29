//! What the geometry worker says of two placed parts while a joint moves the
//! one past the other (F-113; architecture, "Parts that meet on the way").
//!
//! The worker names the first place on each side of the way where two items of
//! the parts run into each other, and otherwise the two that come nearest.
//! What the parts do where the way begins is not told here: that is a
//! collision of the assembly as it stands ([`crate::collisions`]).

use serde::Deserialize;
use serde_json::Value;

use crate::Error;
use crate::collisions::NotCompared;

/// A gap has to get smaller by more than this for the motion to be the reason
/// (mm): the worker's triangles stray from the surfaces, and it looks for the
/// smallest gap no closer.
const NEARER_MM: f64 = 0.1;

/// The two items: a bought part by its name, or a body by its id.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Items {
    pub a: Option<String>,
    pub b: Option<String>,
    #[serde(default)]
    pub a_body: Option<String>,
    #[serde(default)]
    pub b_body: Option<String>,
}

/// Where two items first run into each other. Every point is in the first
/// part's space.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Hit {
    #[serde(flatten)]
    pub items: Items,
    /// The step of the way, which may lie between two.
    pub step: f64,
    pub at_mm: [f64; 3],
    pub a_faces: Vec<String>,
    pub b_faces: Vec<String>,
}

/// Where two items come nearest that never touch.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Gap {
    #[serde(flatten)]
    pub items: Items,
    pub step: f64,
    pub gap_mm: f64,
    /// How near they are where the way begins, if that is near at all.
    pub here_mm: Option<f64>,
    pub from_mm: [f64; 3],
    pub to_mm: [f64; 3],
    pub a_faces: Vec<String>,
    pub b_faces: Vec<String>,
}

impl Gap {
    /// Whether the motion brings the two nearer than they stand.
    pub fn gets_smaller(&self) -> bool {
        self.here_mm
            .is_none_or(|here| self.gap_mm < here - NEARER_MM)
    }
}

/// What came of one pair of parts on one way.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Swept {
    /// At most one for each side of the way.
    pub met: Vec<Hit>,
    /// Items that share space where the way begins, more than a fit explains.
    /// The worker did not look at these.
    #[serde(default)]
    pub standing: Vec<Items>,
    #[serde(default)]
    pub gap: Option<Gap>,
    #[serde(default)]
    pub failed: Vec<NotCompared>,
}

impl Swept {
    fn sound(&self, steps: usize) -> bool {
        let step = |at: f64| at >= 0.0 && at <= steps as f64 - 1.0;
        let place = |at: &[f64; 3]| at.iter().all(|c| c.is_finite());
        self.met
            .iter()
            .all(|hit| step(hit.step) && place(&hit.at_mm))
            && self.gap.iter().all(|gap| {
                step(gap.step)
                    && gap.gap_mm.is_finite()
                    && gap.gap_mm >= 0.0
                    && place(&gap.from_mm)
                    && place(&gap.to_mm)
            })
    }
}

/// The worker's answer about ways with this many `steps` each, in their
/// order.
pub fn read(answer: &Value, steps: &[usize]) -> Result<Vec<Swept>, Error> {
    let swept = Vec::<Swept>::deserialize(&answer["ways"]).map_err(|err| {
        Error::Answer(format!(
            "does not say what the parts come to on the way: {err}"
        ))
    })?;
    if swept.len() != steps.len() || !swept.iter().zip(steps).all(|(s, n)| s.sound(*n)) {
        return Err(Error::Answer(
            "leaves out a way of two parts or what was measured on it".into(),
        ));
    }
    Ok(swept)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn hit(step: f64) -> Value {
        json!({ "a": null, "b": "s[a]", "a_body": "main", "b_body": null, "step": step,
                "at_mm": [1, 2, 3], "a_faces": ["wall.front"], "b_faces": [] })
    }

    #[test]
    fn an_answer_is_read_and_one_that_lacks_something_refused() {
        let gap = json!({ "a": null, "b": null, "a_body": "main", "b_body": "main", "step": 0.0,
                          "gap_mm": 0.4, "here_mm": 0.45, "from_mm": [0, 0, 0], "to_mm": [0, 0, 0.4],
                          "a_faces": [], "b_faces": [] });
        let answer = json!({ "ways": [
            { "met": [hit(0.5), hit(3.0)], "standing": [] },
            { "met": [], "standing": [{ "a": null, "b": null }], "gap": gap,
              "failed": [{ "a": null, "b": null, "message": "no mesh" }] },
        ] });
        let read_ = read(&answer, &[4, 2]).unwrap();
        assert_eq!(read_[0].met[1].step, 3.0);
        assert_eq!(read_[0].met[0].items.b.as_deref(), Some("s[a]"));
        assert_eq!(read_[1].failed[0].message, "no mesh");
        // 0.05 mm is no more than the triangles stray.
        let gap = read_[1].gap.clone().unwrap();
        assert!(!gap.gets_smaller());
        assert!(
            Gap {
                here_mm: None,
                ..gap.clone()
            }
            .gets_smaller()
        );
        assert!(
            Gap {
                here_mm: Some(0.6),
                ..gap
            }
            .gets_smaller()
        );
        // A step past the last, a way too few, and no list at all.
        assert!(read(&answer, &[3, 2]).is_err());
        assert!(read(&answer, &[4]).is_err());
        assert!(read(&json!({ "pairs": [] }), &[]).is_err());
    }
}

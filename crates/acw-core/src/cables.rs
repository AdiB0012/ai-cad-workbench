//! The cables between bought components (F-406): which two the user says are
//! connected. A cable is named and holds no length: how long it has to be
//! follows from where its two ends stand (AD-04; architecture, "The vehicle's
//! balance").
//!
//! An end is a component by the place it stands at and, for one that sits in a
//! part, by the feature that holds it. A cable whose end is taken out of the
//! project stays: another component may come to the same place, and until then
//! the balance says that it ends nowhere.

use serde::{Deserialize, Serialize};

/// How much longer than its way a cable is, in %, unless the user says
/// otherwise. Harness programs work with such a slack on top of the measured
/// way (Autodesk Inventor, "global slack percentage"). It leaves enough to
/// take a plug off and put a new one on, as NASA asks of a harness (NASA
/// Lessons Learned 1238).
pub const MARGIN_PCT: f64 = 10.0;

/// The largest margin, in %: twice the way.
pub const MOST_MARGIN_PCT: f64 = 100.0;

/// One end of a cable.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct End {
    pub place: String,
    /// The feature that holds the component, for one that sits in the part at
    /// that place. None for a component that stands there by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
}

/// A cable as `assembly.json` holds it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cable {
    pub from: End,
    pub to: End,
    /// [`MARGIN_PCT`] when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margin_pct: Option<f64>,
}

impl Cable {
    pub fn margin_pct(&self) -> f64 {
        self.margin_pct.unwrap_or(MARGIN_PCT)
    }

    /// What is wrong with it, whatever else the project holds.
    pub fn problem(&self) -> Option<&'static str> {
        if self.from == self.to {
            return Some("it goes from a component to another one, not back to the same");
        }
        let margin = self.margin_pct();
        (!(0.0..=MOST_MARGIN_PCT).contains(&margin)).then_some("its margin is 0 to 100 %")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::state::{ChangeSet, ProjectState};

    use super::*;

    fn cable(from: &str, to: &str, margin_pct: Option<f64>) -> Cable {
        let end = |place: &str| End {
            place: place.into(),
            item: None,
        };
        Cable {
            from: end(from),
            to: end(to),
            margin_pct,
        }
    }

    #[test]
    fn a_cable_goes_from_one_component_to_another_with_a_margin() {
        assert_eq!(cable("battery", "esc", None).problem(), None);
        assert_eq!(cable("battery", "esc", None).margin_pct(), 10.0);
        assert_eq!(cable("battery", "esc", Some(0.0)).problem(), None);
        assert!(cable("esc", "esc", None).problem().is_some());
        for wrong in [-1.0, 101.0, f64::NAN] {
            assert!(cable("battery", "esc", Some(wrong)).problem().is_some());
        }
        // Two components in one part.
        let end = |item: &str| End {
            place: "chassis".into(),
            item: Some(item.into()),
        };
        let inside = Cable {
            from: end("esc"),
            to: end("receiver"),
            margin_pct: None,
        };
        assert_eq!(inside.problem(), None);
    }

    #[test]
    fn a_cable_is_set_and_removed_and_undone() {
        let mut state = ProjectState::new();
        let set = ChangeSet::default().set_cable("power", cable("battery", "esc", None));
        let back = state.apply(&set).unwrap();
        assert_eq!(state.cables().count(), 1);
        assert_eq!(
            serde_json::to_value(state.cable("power")).unwrap(),
            json!({ "from": { "place": "battery" }, "to": { "place": "esc" } })
        );
        let mut without = state.clone();
        without
            .apply(&ChangeSet::default().remove_cable("power"))
            .unwrap();
        assert!(without.cable("power").is_none());
        state.apply(&back).unwrap();
        assert_eq!(state, ProjectState::new());
        for (name, wrong) in [
            ("Power!", cable("battery", "esc", None)),
            ("power", cable("esc", "esc", None)),
        ] {
            let set = ChangeSet::default().set_cable(name, wrong);
            assert!(state.apply(&set).is_err());
        }
    }
}

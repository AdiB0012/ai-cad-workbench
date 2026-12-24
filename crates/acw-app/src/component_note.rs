//! The note on a part that holds a bought component whose sizes nobody has
//! measured, or whose sizes the library holds otherwise by now (F-402,
//! F-414; architecture, "Checks and targets").
//!
//! It says what `add_component` and Verify say of the same component, so
//! the user reads it too. Like the note on default fits it is derived from
//! the model and the library on each publish and holds no status: a mount
//! that fits the spec prints well, and only the real component can say
//! whether the spec is right.

use std::collections::BTreeMap;

use acw_core::ProjectState;
use acw_rules::component::{Component, Unmeasured};
use acw_tools::component::{newer, pinned};
use serde::Serialize;

/// What to know about one component of a part.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ComponentNote {
    /// The component's id in the library.
    pub component: String,
    /// Its maker and name.
    pub name: String,
    /// The features that place it, in the part's order. Setting the
    /// component of one again takes the library's sizes for all of them.
    pub features: Vec<String>,
    /// The sizes nobody has measured on the real component, as the project
    /// keeps them.
    pub unmeasured: Vec<Unmeasured>,
    /// The library holds other sizes for it.
    pub newer: bool,
}

/// The notes of each part that has one, by part, in the order its features
/// place the components. A component whose pinned spec does not read stops
/// the rebuild, which says why.
pub fn notes(model: &ProjectState, library: &[Component]) -> BTreeMap<String, Vec<ComponentNote>> {
    let mut notes = BTreeMap::new();
    if model.components().next().is_none() {
        return notes;
    }
    for part in model.part_ids() {
        let mut own: Vec<ComponentNote> = Vec::new();
        for (feature, component) in placed(model, part) {
            if let Some(note) = own.iter_mut().find(|n| n.component == component) {
                note.features.push(feature.to_string());
                continue;
            }
            let Ok(Some(spec)) = pinned(model, component) else {
                continue;
            };
            let (unmeasured, newer) = (spec.unmeasured(), newer(&spec, library).is_some());
            if newer || !unmeasured.is_empty() {
                own.push(ComponentNote {
                    component: component.to_string(),
                    name: spec.title(),
                    features: vec![feature.to_string()],
                    unmeasured,
                    newer,
                });
            }
        }
        if !own.is_empty() {
            notes.insert(part.to_string(), own);
        }
    }
    notes
}

/// The features of `part` that place a component, with its id. A suppressed
/// one places nothing.
fn placed<'m>(model: &'m ProjectState, part: &str) -> impl Iterator<Item = (&'m str, &'m str)> {
    model
        .part(part)
        .and_then(|graph| graph["features"].as_array())
        .into_iter()
        .flatten()
        .filter(|f| f["type"] == "component" && f["suppressed"] != true)
        .filter_map(|f| Some((f["id"].as_str()?, f["component"].as_str()?)))
}

#[cfg(test)]
mod tests {
    use acw_core::ChangeSet;
    use acw_rules::component::builtin_component;
    use serde_json::json;

    use super::*;

    const SERVO: &str = "hitec-hs-422";

    fn servo() -> Component {
        builtin_component(SERVO).unwrap().unwrap()
    }

    /// Two parts that hold the servo `spec`, one of them twice, and one
    /// that holds it suppressed.
    fn model(spec: &Component) -> ProjectState {
        let place = |id: &str, more: serde_json::Value| {
            let mut feature = json!({ "type": "component", "id": id, "component": SERVO });
            for (key, value) in more.as_object().unwrap() {
                feature[key] = value.clone();
            }
            feature
        };
        let part = |features: Vec<serde_json::Value>| json!({ "features": features });
        let change = ChangeSet::default()
            .set_component(SERVO, serde_json::to_value(spec).unwrap())
            .set_part(
                "tray",
                part(vec![place("left", json!({})), place("right", json!({}))]),
            )
            .set_part(
                "lid",
                part(vec![place("servo", json!({ "suppressed": true }))]),
            )
            .set_part("plate", part(vec![json!({ "type": "sketch", "id": "s" })]));
        let mut model = ProjectState::new();
        model.apply(&change).unwrap();
        model
    }

    /// F-414: a part that uses a component nobody measured says so, once
    /// for each component, and stops once every size is measured.
    #[test]
    fn a_part_names_the_components_nobody_measured() {
        let library = [servo()];
        let shown = notes(&model(&servo()), &library);
        assert_eq!(shown.keys().collect::<Vec<_>>(), ["tray"]);
        let [note] = &shown["tray"][..] else {
            panic!("one component, one note");
        };
        assert_eq!(note.features, ["left", "right"]);
        assert_eq!(note.name, servo().title());
        assert_eq!(note.unmeasured, servo().unmeasured());
        assert!(!note.newer);
        assert!(notes(&ProjectState::new(), &library).is_empty());
    }

    /// F-402: the project keeps its sizes, and the note says that the
    /// library's are others now, such as after the user measured them.
    #[test]
    fn a_part_says_when_the_library_has_other_sizes() {
        let mut measured = servo();
        measured.envelope.measured = true;
        let shown = notes(&model(&servo()), std::slice::from_ref(&measured));
        assert!(shown["tray"][0].newer);
        // The project that took them has nothing newer to take.
        let shown = notes(&model(&measured), std::slice::from_ref(&measured));
        assert!(!shown["tray"][0].newer);
        assert!(shown["tray"][0].unmeasured.len() < servo().unmeasured().len());
        // A component the library lacks came with the project.
        assert!(!notes(&model(&servo()), &[])["tray"][0].newer);
    }
}

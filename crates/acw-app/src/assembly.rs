//! The project's skeleton and where its parts stand, as the window's
//! Assemble mode shows them (F-111, F-117, F-119; architecture, "Skeleton
//! and placed parts").
//!
//! The core works every number out. The window gets each element as a point
//! and a direction, and each place as a pose to draw the part's own mesh
//! with. A place that cannot be worked out has no pose and says why: the
//! part is never shown at the nearest place (F-106).

use std::collections::{BTreeMap, BTreeSet};

use acw_core::assembly::Pose;
use acw_core::skeleton::{Frame, FrameKind};
use acw_core::{Evaluation, ProjectState};
use acw_tools::Placed;
use acw_tools::assembly::{element_input, place_input};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::preview::{Change, FieldChange, compare};
use crate::workbench::{Failure, IntentView, intent_of};

/// One element of the skeleton (F-117).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ElementView {
    pub name: String,
    pub kind: FrameKind,
    /// Its values as `set_skeleton@1` takes them, without the name: the
    /// form starts from them.
    pub input: Map<String, Value>,
    /// Where it is in the project, once its values evaluate.
    pub frame: Option<Frame>,
    /// Why it is nowhere.
    pub error: Option<String>,
    /// Why it is there (F-207).
    pub intent: Option<IntentView>,
}

/// One place a part stands at (F-111).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlaceView {
    pub place: String,
    pub part: String,
    /// The placement as `place_part@1` takes it, without the place's name.
    pub input: Map<String, Value>,
    /// Where the part stands. While the place waits for the part's rebuild
    /// it is where the part stood before, if it stood anywhere.
    pub pose: Option<Pose>,
    /// A face holds the part, and the part's rebuild is still to come.
    pub waits: bool,
    /// Why the part stands nowhere: `code` is a tool's error code, or
    /// `rebuild_stopped`.
    pub error: Option<Failure>,
    /// Why the part stands there (F-207).
    pub intent: Option<IntentView>,
}

/// A place as the core worked it out last.
#[derive(Debug, Clone, PartialEq)]
pub struct Stood {
    pub place: String,
    pub part: String,
    pub pose: Option<Pose>,
    pub waits: bool,
    pub error: Option<Failure>,
}

/// The places of `state` now, from what the gate says of them and where
/// they were shown before. `stopped` holds why the rebuild of a part ended
/// without a result: a place that hangs on it waits for nothing then.
pub fn stood(
    state: &ProjectState,
    placed: Vec<(String, Placed)>,
    was: &[Stood],
    stopped: &BTreeMap<String, String>,
) -> Vec<Stood> {
    placed
        .into_iter()
        .filter_map(|(place, placed)| {
            let part = state.placement(&place)?.part.clone();
            let (pose, waits, error) = match placed {
                Placed::At(pose) => (Some(pose), false, None),
                Placed::Nowhere(err) => {
                    let why = Failure::new(err.code.as_str(), err.message.clone());
                    (None, false, Some(why))
                }
                Placed::Waits => match stopped.get(&part) {
                    Some(why) => {
                        let why = Failure::new("rebuild_stopped", why.clone());
                        (None, false, Some(why))
                    }
                    None => {
                        let before = was.iter().find(|w| w.place == place && w.part == part);
                        (before.and_then(|w| w.pose), true, None)
                    }
                },
            };
            Some(Stood {
                place,
                part,
                pose,
                waits,
                error,
            })
        })
        .collect()
}

/// The skeleton slice: each element of `state`, by name.
pub fn skeleton(state: &ProjectState, values: &Evaluation) -> Vec<ElementView> {
    state
        .skeleton()
        .map(|(name, element)| {
            let frame = element.resolve(name, values);
            ElementView {
                name: name.to_string(),
                kind: element.kind(),
                input: element_input(element),
                error: frame.as_ref().err().map(ToString::to_string),
                frame: frame.ok(),
                intent: intent_of(state, &format!("skeleton.{name}")),
            }
        })
        .collect()
}

/// The places slice: each place of `state`, by name.
pub fn places(state: &ProjectState, stood: &[Stood]) -> Vec<PlaceView> {
    stood
        .iter()
        .filter_map(|s| {
            Some(PlaceView {
                place: s.place.clone(),
                part: s.part.clone(),
                input: place_input(state.placement(&s.place)?),
                pose: s.pose,
                waits: s.waits,
                error: s.error.clone(),
                intent: intent_of(state, &format!("place.{}", s.place)),
            })
        })
        .collect()
}

/// An element a waiting change adds, removes, alters or moves (F-205).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ElementChange {
    pub name: String,
    pub change: Change,
    /// Each value written otherwise than before, as `set_skeleton@1` takes
    /// it. Empty when only a parameter moves the element.
    pub fields: Vec<FieldChange>,
    /// Where it was and where it is then.
    pub before: Option<Frame>,
    pub after: Option<Frame>,
}

/// A place a waiting change adds, removes, alters or moves (F-119, F-205).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlaceChange {
    pub place: String,
    pub part: String,
    pub change: Change,
    /// Each value written otherwise than before, as `place_part@1` takes
    /// it. Empty when the skeleton or the part moves the place.
    pub fields: Vec<FieldChange>,
    /// The part stands elsewhere than before.
    pub moves: bool,
    pub before: Option<Pose>,
    pub after: Option<Pose>,
}

/// The elements that differ between the two models, by name.
pub fn element_changes(committed: &ProjectState, staged: &ProjectState) -> Vec<ElementChange> {
    let of = |state: &ProjectState| -> BTreeMap<String, ElementView> {
        skeleton(state, &state.params().evaluate())
            .into_iter()
            .map(|element| (element.name.clone(), element))
            .collect()
    };
    let (was, now) = (of(committed), of(staged));
    let names: BTreeSet<&String> = was.keys().chain(now.keys()).collect();
    names
        .into_iter()
        .filter_map(|name| {
            let (before, after) = (was.get(name), now.get(name));
            let same = |a: &ElementView, b: &ElementView| a.input == b.input && a.frame == b.frame;
            let (change, fields) = match (before, after) {
                (Some(a), Some(b)) if same(a, b) => return None,
                (Some(a), Some(b)) => (Change::Changed, differing(&a.input, &b.input)),
                (None, _) => (Change::Added, Vec::new()),
                (_, None) => (Change::Removed, Vec::new()),
            };
            Some(ElementChange {
                name: name.clone(),
                change,
                fields,
                before: before.and_then(|e| e.frame),
                after: after.and_then(|e| e.frame),
            })
        })
        .collect()
}

/// The places that differ between the two models, by name. `was` and `now`
/// say where the parts stand in each.
pub fn place_changes(
    committed: &ProjectState,
    staged: &ProjectState,
    was: &[Stood],
    now: &[Stood],
) -> Vec<PlaceChange> {
    let names: BTreeSet<&str> = committed
        .placements()
        .chain(staged.placements())
        .map(|(place, _)| place)
        .collect();
    let at = |stood: &[Stood], place: &str| stood.iter().find(|s| s.place == place).cloned();
    names
        .into_iter()
        .filter_map(|place| {
            let (a, b) = (committed.placement(place), staged.placement(place));
            let (stood, stands) = (at(was, place), at(now, place));
            let before = stood.as_ref().and_then(|s| s.pose);
            let after = stands.and_then(|s| s.pose);
            let moves = match (before, after) {
                (Some(before), Some(after)) => before.differs(&after),
                _ => false,
            };
            // It stood nowhere, and the change mends that. One that waits for
            // its rebuild may stand somewhere still.
            let mended = before.is_none() && after.is_some() && stood.is_some_and(|s| !s.waits);
            let (change, fields) = match (a, b) {
                (Some(a), Some(b)) if a == b && !moves && !mended => return None,
                (Some(a), Some(b)) => {
                    (Change::Changed, differing(&place_input(a), &place_input(b)))
                }
                (None, _) => (Change::Added, Vec::new()),
                (_, None) => (Change::Removed, Vec::new()),
            };
            Some(PlaceChange {
                place: place.to_string(),
                part: b.or(a)?.part.clone(),
                change,
                fields,
                moves,
                before,
                after,
            })
        })
        .collect()
}

fn differing(before: &Map<String, Value>, after: &Map<String, Value>) -> Vec<FieldChange> {
    let mut fields = Vec::new();
    compare(before, after, &mut fields);
    fields
}

#[cfg(test)]
mod tests {
    use acw_core::ChangeSet;
    use serde_json::json;

    use super::*;

    fn car() -> ProjectState {
        let axle =
            json!({ "kind": "axis", "axis": "Y", "through": ["wheelbase / 2", "0 mm", "30 mm"] });
        let ground = json!({ "kind": "plane", "plane": "XY" });
        let wheel = json!({ "part": "wheel", "on": { "skeleton": "axle" } });
        let mut state = ProjectState::new();
        state
            .apply(
                &ChangeSet::default()
                    .set_parameter("wheelbase", "430 mm")
                    .set_part("wheel", json!({ "part": "wheel", "features": [] }))
                    .set_element("axle", serde_json::from_value(axle).unwrap())
                    .set_element("ground", serde_json::from_value(ground).unwrap())
                    .set_placement("wheel_f", serde_json::from_value(wheel).unwrap()),
            )
            .unwrap();
        state
    }

    fn at(x: f64) -> Vec<Stood> {
        vec![Stood {
            place: "wheel_f".into(),
            part: "wheel".into(),
            pose: Some(Pose {
                move_mm: [x, 0.0, 30.0],
                ..Pose::AS_MODELED
            }),
            waits: false,
            error: None,
        }]
    }

    /// A longer wheelbase alters neither the axle's own values nor the
    /// wheel's place, and moves both: each is listed with where it was and
    /// where it is then. The ground stays and is not listed.
    #[test]
    fn a_parameter_moves_an_element_and_its_place() {
        let committed = car();
        let mut staged = committed.clone();
        staged
            .apply(&ChangeSet::default().set_parameter("wheelbase", "460 mm"))
            .unwrap();
        let elements = element_changes(&committed, &staged);
        assert_eq!(elements.len(), 1);
        assert_eq!(
            (elements[0].name.as_str(), elements[0].change),
            ("axle", Change::Changed)
        );
        assert!(elements[0].fields.is_empty());
        let x = |frame: Option<Frame>| frame.unwrap().point[0];
        assert_eq!(
            (x(elements[0].before), x(elements[0].after)),
            (215.0, 230.0)
        );

        let places = place_changes(&committed, &staged, &at(215.0), &at(230.0));
        assert_eq!(places.len(), 1);
        assert!(places[0].moves && places[0].fields.is_empty());
        assert!(place_changes(&committed, &staged, &at(215.0), &at(215.0)).is_empty());
    }

    /// A place that was broken stands again once a change mends its part or
    /// its element. It is listed, though no part moved. A place that only
    /// waits is not: where it stood is not known yet.
    #[test]
    fn a_mended_place_is_listed() {
        let model = car();
        let nowhere = |waits| {
            let mut stood = at(0.0);
            stood[0].pose = None;
            stood[0].waits = waits;
            stood
        };
        let places = place_changes(&model, &model, &nowhere(false), &at(215.0));
        assert_eq!(places.len(), 1);
        assert_eq!(
            (places[0].change, places[0].moves),
            (Change::Changed, false)
        );
        assert_eq!(
            (places[0].before, places[0].after),
            (None, at(215.0)[0].pose)
        );
        assert!(place_changes(&model, &model, &nowhere(true), &at(215.0)).is_empty());
        assert!(place_changes(&model, &model, &nowhere(false), &nowhere(false)).is_empty());
    }

    /// What was written otherwise is listed field by field, as the tools
    /// name the fields.
    #[test]
    fn a_changed_element_and_place_list_their_fields() {
        let committed = car();
        let axle = json!({ "kind": "axis", "axis": "Y", "through": ["200 mm", "0 mm", "30 mm"] });
        let wheel = json!({ "part": "wheel", "on": { "skeleton": "axle" },
                            "offset": ["0 mm", "track / 2", "0 mm"] });
        let mut staged = committed.clone();
        staged
            .apply(
                &ChangeSet::default()
                    .set_element("axle", serde_json::from_value(axle).unwrap())
                    .remove_element("ground")
                    .set_placement("wheel_f", serde_json::from_value(wheel).unwrap()),
            )
            .unwrap();
        let elements = element_changes(&committed, &staged);
        let kinds: Vec<(&str, Change)> = elements
            .iter()
            .map(|e| (e.name.as_str(), e.change))
            .collect();
        assert_eq!(
            kinds,
            [("axle", Change::Changed), ("ground", Change::Removed)]
        );
        assert_eq!(elements[0].fields[0].field, "axis.through_mm");
        let places = place_changes(&committed, &staged, &at(215.0), &at(200.0));
        let fields: Vec<&str> = places[0].fields.iter().map(|f| f.field.as_str()).collect();
        assert_eq!(fields, ["offset_mm"]);
        assert_eq!(places[0].fields[0].before, None);
    }

    /// While a part waits for its rebuild, its place stays where it was. A
    /// rebuild that stopped leaves it nowhere.
    #[test]
    fn a_waiting_place_keeps_its_last_pose() {
        let state = car();
        let waits = || vec![("wheel_f".to_string(), Placed::Waits)];
        let none = BTreeMap::new();
        let held = stood(&state, waits(), &at(215.0), &none);
        assert_eq!((held[0].pose, held[0].waits), (at(215.0)[0].pose, true));
        assert_eq!(stood(&state, waits(), &[], &none)[0].pose, None);
        let stopped = BTreeMap::from([("wheel".to_string(), "it ran out of time".to_string())]);
        let gone = stood(&state, waits(), &at(215.0), &stopped);
        assert_eq!((gone[0].pose, gone[0].waits), (None, false));
        assert_eq!(gone[0].error.as_ref().unwrap().detail, "it ran out of time");
    }
}

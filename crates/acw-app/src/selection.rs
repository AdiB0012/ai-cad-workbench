//! The selection (F-110): the faces, edges, parts and features the user
//! picked, as the named references a tool takes (F-106, Appendix B, 5). The core owns
//! it (AD-01): the window sends what was clicked, the core turns it into
//! names and sends the selection back in a patch. Names are stable, so the
//! selection outlives the edits that keep them.

use std::collections::BTreeMap;

use acw_core::names::{FaceName, Tail};
use acw_tools::timeline::Touched;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::workbench::{BodyMesh, Failure, MeshState, PartMesh};

/// What was picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Face,
    Edge,
    Part,
    /// All a feature made, such as the screws it places.
    Feature,
}

/// One selected thing, as the AI gets it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Selected {
    pub part: String,
    pub kind: Kind,
    /// The reference as tools take it: `{"face": name}`, with `"expect":
    /// "all"` when the face carries no name of its own, `{"edge": [face,
    /// face]}`, or `{"feature": id}`. `None` for a whole part.
    pub reference: Option<Value>,
}

/// What the window clicked: a face or an edge of a body's mesh, by the
/// mesh's handle and its face numbers (architecture, "Caches and meshes"),
/// or a part by its id. A handle names a mesh by its content, so parts of
/// one shape, such as two wheels, share it: `part` says which of them the
/// window shows there (F-109).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Face {
        handle: String,
        face: usize,
        #[serde(default)]
        part: Option<String>,
    },
    /// An edge lies between two faces, so it is named by them.
    Edge {
        handle: String,
        faces: [usize; 2],
        #[serde(default)]
        part: Option<String>,
    },
    Part {
        part: String,
    },
    /// Features by their ids, together: those that place one kind of bought
    /// part, which may stand in several parts (F-401).
    Features(Vec<FeatureId>),
    /// What an entry of the history changed, in each of its parts.
    Changed(Vec<Touched>),
}

/// A feature of a part.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FeatureId {
    pub part: String,
    pub feature: String,
}

/// How many faces of `bodies` carry each name. A name lives in one body
/// at a time, so a part's count is its bodies' sum.
fn counts<'a>(bodies: impl IntoIterator<Item = &'a BodyMesh>) -> BTreeMap<&'a str, usize> {
    let mut counts = BTreeMap::new();
    for body in bodies {
        for list in &body.faces {
            let mut seen: Vec<&str> = list.iter().map(String::as_str).collect();
            seen.sort_unstable();
            seen.dedup();
            for name in seen {
                *counts.entry(name).or_insert(0) += 1;
            }
        }
    }
    counts
}

/// The name for face `face` of `body`, among the faces of `part`: one only
/// that face carries, with `true`. Else the one fewest other faces share,
/// the first in name order among equals, with `false`, so `"expect":
/// "all"` takes in as little as it can besides the click. `None` when the
/// face has no name.
fn name_of(part: &PartMesh, body: &BodyMesh, face: usize) -> Option<(String, bool)> {
    let own = body.faces.get(face)?;
    let counts = counts(&part.bodies);
    let count = |name: &String| counts.get(name.as_str()).copied().unwrap_or(0);
    let best = own
        .iter()
        .min_by(|a, b| count(a).cmp(&count(b)).then(a.cmp(b)))?;
    Some((best.clone(), count(best) == 1))
}

/// The reference for a face named `name`: alone when only it carries the
/// name, else with `"expect": "all"`, which takes every face of the name
/// (Appendix B, 5).
fn face_ref(name: &str, own: bool) -> Value {
    if own {
        json!({ "face": name })
    } else {
        json!({ "face": name, "expect": "all" })
    }
}

/// The part and body whose mesh is `handle`, among the parts of the model:
/// of `named` alone, or without one the first that has it.
fn body<'a>(
    meshes: &'a [PartMesh],
    handle: &str,
    named: Option<&str>,
) -> Option<(&'a PartMesh, &'a BodyMesh)> {
    meshes
        .iter()
        .filter(|part| named.is_none_or(|id| part.part == id))
        .find_map(|part| {
            part.bodies
                .iter()
                .find(|b| b.handle == handle)
                .map(|b| (part, b))
        })
}

/// Whether faces `a` and `b` of `body` meet in an edge.
fn meet(body: &BodyMesh, a: usize, b: usize) -> bool {
    body.edges
        .iter()
        .any(|&[f, g]| (f, g) == (a, b) || (f, g) == (b, a))
}

/// Whether the face `name` is one that `feature` made: its own, or a copy
/// of one that a pattern or a mirror stands elsewhere.
fn made_by(feature: &str, name: &str) -> bool {
    let mut name = FaceName::parse(name).ok();
    while let Some(at) = name {
        if at.feature == feature {
            return true;
        }
        name = match at.tail {
            Tail::Copy(copied) => Some(*copied),
            Tail::Role(_) => None,
        };
    }
    false
}

/// Whether `part` shows a face that `feature` made.
fn shows(part: &PartMesh, feature: &str) -> bool {
    let faces = part.bodies.iter().flat_map(|body| &body.faces);
    faces.flatten().any(|name| made_by(feature, name))
}

/// What selecting `features` selects: those the viewport shows a face of.
fn named(features: &[FeatureId], meshes: &[PartMesh]) -> Result<Vec<Selected>, Failure> {
    let shown = features.iter().filter(|at| {
        let part = meshes.iter().find(|m| m.part == at.part);
        part.is_some_and(|part| shows(part, &at.feature))
    });
    let selected: Vec<Selected> = shown
        .map(|at| Selected {
            part: at.part.clone(),
            kind: Kind::Feature,
            reference: Some(json!({ "feature": at.feature })),
        })
        .collect();
    if selected.is_empty() {
        return Err(Failure::new(
            "nothing_shown",
            "the view does not show it: its part is not built yet, or does not rebuild",
        ));
    }
    Ok(selected)
}

/// What selecting `changed` selects: in each part the features the viewport
/// shows a face of, or the whole part when it shows none, as after a change
/// of its target or once the features are gone.
fn changed(changed: &[Touched], meshes: &[PartMesh]) -> Result<Vec<Selected>, Failure> {
    let mut selected = Vec::new();
    for touched in changed {
        let Some(part) = meshes.iter().find(|m| m.part == touched.part) else {
            continue;
        };
        let shown = touched.features.iter().filter(|f| shows(part, f));
        let before = selected.len();
        selected.extend(shown.map(|feature| Selected {
            part: part.part.clone(),
            kind: Kind::Feature,
            reference: Some(json!({ "feature": feature })),
        }));
        if selected.len() == before {
            selected.push(Selected {
                part: part.part.clone(),
                kind: Kind::Part,
                reference: None,
            });
        }
    }
    if selected.is_empty() {
        return Err(Failure::new(
            "part_gone",
            "none of the parts it changed is in the project any more",
        ));
    }
    Ok(selected)
}

/// What `target` selects, in the parts the viewport shows. A click selects
/// one thing; only features and what a step changed come several at once.
pub fn resolve(target: &Target, meshes: &[PartMesh]) -> Result<Vec<Selected>, Failure> {
    let gone = || {
        Failure::new(
            "not_shown",
            "the view changed before the click arrived; click again",
        )
    };
    let unnamed = || Failure::new("no_name", "that face has no name, so it cannot be selected");
    let selected = match target {
        Target::Features(features) => return named(features, meshes),
        Target::Changed(parts) => return changed(parts, meshes),
        Target::Part { part } => meshes
            .iter()
            .find(|m| &m.part == part)
            .map(|m| Selected {
                part: m.part.clone(),
                kind: Kind::Part,
                reference: None,
            })
            .ok_or_else(gone),
        Target::Face { handle, face, part } => {
            let (part, body) = body(meshes, handle, part.as_deref()).ok_or_else(gone)?;
            let (name, own) = name_of(part, body, *face).ok_or_else(unnamed)?;
            Ok(Selected {
                part: part.part.clone(),
                kind: Kind::Face,
                reference: Some(face_ref(&name, own)),
            })
        }
        Target::Edge {
            handle,
            faces: [a, b],
            part,
        } => {
            let (part, body) = body(meshes, handle, part.as_deref()).ok_or_else(gone)?;
            if a == b || !meet(body, *a, *b) {
                return Err(gone());
            }
            // A tool's edge reference takes no `expect`: both faces need a
            // name of their own, or the edge could be another one.
            match (name_of(part, body, *a), name_of(part, body, *b)) {
                (Some((a, true)), Some((b, true))) => Ok(Selected {
                    part: part.part.clone(),
                    kind: Kind::Edge,
                    reference: Some(json!({ "edge": [a, b] })),
                }),
                _ => Err(Failure::new(
                    "edge_unnamed",
                    "the faces of that edge share their names with other faces; select a face instead",
                )),
            }
        }
    }?;
    Ok(vec![selected])
}

/// The faces of `part` that carry `name`, as (body, face number).
fn carrying<'a>(part: &'a PartMesh, name: &str) -> Vec<(&'a BodyMesh, usize)> {
    part.bodies
        .iter()
        .flat_map(|body| {
            body.faces
                .iter()
                .enumerate()
                .filter(|(_, names)| names.iter().any(|n| n == name))
                .map(move |(face, _)| (body, face))
        })
        .collect()
}

/// `selected` as the model `meshes` show now, or `None` when it names
/// nothing there any more. A part that waits for its rebuild, or failed,
/// keeps its selection: its names may come back.
///
/// - A face that only it named before, and that an edit split, is now
///   pieces of one name: the reference takes all of them, as Appendix B,
///   5.2 allows for a split face.
/// - An edge stays while both its faces still carry their own names and
///   still meet.
/// - A feature stays while the part shows a face it made.
pub fn refreshed(selected: Selected, meshes: &[PartMesh]) -> Option<Selected> {
    let part = meshes.iter().find(|m| m.part == selected.part)?;
    if selected.kind == Kind::Part || part.state != MeshState::Ready {
        return Some(selected);
    }
    let fields = selected.reference.as_ref()?.as_object()?;
    if let Some(Value::String(feature)) = fields.get("feature") {
        return shows(part, feature).then_some(selected);
    }
    if let Some(Value::String(name)) = fields.get("face") {
        return match carrying(part, name).len() {
            0 => None,
            count => Some(Selected {
                reference: Some(face_ref(name, count == 1)),
                ..selected
            }),
        };
    }
    let pair = fields.get("edge")?.as_array()?;
    let [Some(a), Some(b)] = [pair.first(), pair.get(1)].map(|n| n.and_then(Value::as_str)) else {
        return None;
    };
    match (carrying(part, a).as_slice(), carrying(part, b).as_slice()) {
        ([(body_a, fa)], [(body_b, fb)])
            if std::ptr::eq(*body_a, *body_b) && meet(body_a, *fa, *fb) =>
        {
            Some(selected)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a click selects.
    fn resolve(target: &Target, meshes: &[PartMesh]) -> Result<Selected, Failure> {
        super::resolve(target, meshes).map(|mut one| one.remove(0))
    }

    fn names(list: &[&[&str]]) -> Vec<Vec<String>> {
        list.iter()
            .map(|names| names.iter().map(|n| n.to_string()).collect())
            .collect()
    }

    fn plate(state: MeshState, faces: &[&[&str]], edges: &[[usize; 2]]) -> Vec<PartMesh> {
        vec![PartMesh {
            part: "plate".into(),
            state,
            bodies: vec![BodyMesh {
                standard_part: false,
                body: "main".into(),
                handle: "h1".into(),
                triangles: 12,
                faces: names(faces),
                edges: edges.to_vec(),
                open: false,
            }]
            .into(),
            error: None,
        }]
    }

    const FACES: &[&[&str]] = &[&["base.end", "top"], &["base.side[c]"], &["base.start"]];
    const EDGES: &[[usize; 2]] = &[[0, 1], [1, 2], [1, 1]];

    fn face(meshes: &[PartMesh], face: usize) -> Result<Selected, Failure> {
        resolve(
            &Target::Face {
                handle: "h1".into(),
                face,
                part: None,
            },
            meshes,
        )
    }

    #[test]
    fn a_face_is_named_by_a_name_only_it_carries_or_the_least_shared() {
        let meshes = plate(MeshState::Ready, FACES, EDGES);
        assert_eq!(
            face(&meshes, 0).unwrap().reference,
            Some(json!({ "face": "base.end" }))
        );
        // Two pieces of a split top, and a face whose two names are shared:
        // the name fewest faces share is taken, whatever the worker's order.
        let shared = plate(
            MeshState::Ready,
            &[
                &["base.end", "plate"],
                &["base.end", "plate"],
                &["plate", "slot.end"],
                &["slot.end"],
            ],
            &[],
        );
        assert_eq!(
            face(&shared, 1).unwrap().reference,
            Some(json!({ "face": "base.end", "expect": "all" }))
        );
        assert_eq!(
            face(&shared, 2).unwrap().reference,
            Some(json!({ "face": "slot.end", "expect": "all" }))
        );
        assert_eq!(
            face(&plate(MeshState::Ready, &[&[]], &[]), 0)
                .unwrap_err()
                .code,
            "no_name"
        );
        assert_eq!(face(&meshes, 9).unwrap_err().code, "no_name");
    }

    #[test]
    fn a_click_becomes_named_references() {
        let meshes = plate(MeshState::Ready, FACES, EDGES);
        assert_eq!(
            face(&meshes, 1).unwrap(),
            Selected {
                part: "plate".into(),
                kind: Kind::Face,
                reference: Some(json!({ "face": "base.side[c]" })),
            }
        );
        let edge = |faces| {
            resolve(
                &Target::Edge {
                    handle: "h1".into(),
                    faces,
                    part: None,
                },
                &meshes,
            )
        };
        assert_eq!(
            edge([0, 1]).unwrap().reference,
            Some(json!({ "edge": ["base.end", "base.side[c]"] }))
        );
        // Faces that do not meet, or the seam of one face, are no edge.
        assert_eq!(edge([0, 2]).unwrap_err().code, "not_shown");
        assert_eq!(edge([1, 1]).unwrap_err().code, "not_shown");
        let part = resolve(
            &Target::Part {
                part: "plate".into(),
            },
            &meshes,
        )
        .unwrap();
        assert_eq!((part.kind, part.reference), (Kind::Part, None));
        let stale = resolve(
            &Target::Face {
                handle: "old".into(),
                face: 0,
                part: None,
            },
            &meshes,
        );
        assert_eq!(stale.unwrap_err().code, "not_shown");
    }

    #[test]
    fn a_click_on_a_mesh_two_parts_share_selects_the_part_it_names() {
        // Two parts of one shape have one mesh, named by its content.
        let mut meshes = plate(MeshState::Ready, FACES, EDGES);
        meshes.push(PartMesh {
            part: "lid".into(),
            ..meshes[0].clone()
        });
        let face = |part: Option<&str>| {
            let target = Target::Face {
                handle: "h1".into(),
                face: 0,
                part: part.map(Into::into),
            };
            resolve(&target, &meshes).map(|s| s.part)
        };
        assert_eq!(face(Some("plate")).unwrap(), "plate");
        assert_eq!(face(Some("lid")).unwrap(), "lid");
        // Without a part, the first that has the mesh.
        assert_eq!(face(None).unwrap(), "plate");
        assert_eq!(face(Some("gone")).unwrap_err().code, "not_shown");
        let edge = Target::Edge {
            handle: "h1".into(),
            faces: [0, 1],
            part: Some("lid".into()),
        };
        assert_eq!(resolve(&edge, &meshes).unwrap().part, "lid");
        // The window may leave the part out.
        let sent = json!({ "face": { "handle": "h1", "face": 0 } });
        assert_eq!(
            serde_json::from_value::<Target>(sent).unwrap(),
            Target::Face {
                handle: "h1".into(),
                face: 0,
                part: None,
            }
        );
    }

    #[test]
    fn an_edge_needs_faces_with_names_of_their_own() {
        // The top was split in two pieces that share its name.
        let split = plate(
            MeshState::Ready,
            &[&["base.end"], &["base.end"], &["base.side[c]"]],
            &[[0, 2], [1, 2]],
        );
        let edge = resolve(
            &Target::Edge {
                handle: "h1".into(),
                faces: [0, 2],
                part: None,
            },
            &split,
        );
        assert_eq!(edge.unwrap_err().code, "edge_unnamed");
    }

    #[test]
    fn a_selection_follows_its_names_through_an_edit() {
        let meshes = plate(MeshState::Ready, FACES, EDGES);
        let side = face(&meshes, 1).unwrap();
        let edge = resolve(
            &Target::Edge {
                handle: "h1".into(),
                faces: [0, 1],
                part: None,
            },
            &meshes,
        )
        .unwrap();
        // A new mesh with the same names keeps both.
        let edited = plate(
            MeshState::Ready,
            &[&["base.start"], &["base.side[c]"], &["base.end"]],
            &[[2, 1], [1, 0]],
        );
        assert_eq!(refreshed(side.clone(), &edited), Some(side.clone()));
        assert_eq!(refreshed(edge.clone(), &edited), Some(edge.clone()));
        // An edit split the side: its pieces are taken together, and the
        // edge, now between shared names, goes.
        let split = plate(
            MeshState::Ready,
            &[
                &["base.end"],
                &["base.side[c]"],
                &["base.side[c]"],
                &["base.start"],
            ],
            &[[0, 1], [0, 2]],
        );
        assert_eq!(
            refreshed(side.clone(), &split).unwrap().reference,
            Some(json!({ "face": "base.side[c]", "expect": "all" }))
        );
        assert_eq!(refreshed(edge.clone(), &split), None);
        // The pieces join again: the face is one face once more.
        let whole = refreshed(refreshed(side.clone(), &split).unwrap(), &meshes).unwrap();
        assert_eq!(whole, side);
        // The faces of the edge no longer meet: it goes.
        let apart = plate(MeshState::Ready, FACES, &[[1, 2]]);
        assert_eq!(refreshed(edge.clone(), &apart), None);
        // A model without the name drops it, but not while the part waits.
        let without = plate(MeshState::Ready, &[&["base.end"], &["base.start"]], &[]);
        assert_eq!(refreshed(side.clone(), &without), None);
        assert_eq!(
            refreshed(side.clone(), &plate(MeshState::Building, &[], &[])),
            Some(side.clone())
        );
        // A part no longer in the model is gone.
        assert_eq!(refreshed(side, &[]), None);
    }

    #[test]
    fn a_feature_is_all_it_made_in_every_part_with_its_copies() {
        let part = |id: &str, state: MeshState, body: &str, faces: &[&[&str]]| PartMesh {
            part: id.into(),
            state,
            bodies: vec![BodyMesh {
                standard_part: true,
                body: body.into(),
                handle: id.into(),
                triangles: 12,
                faces: names(faces),
                edges: Vec::new(),
                open: false,
            }]
            .into(),
            error: None,
        };
        let meshes = [
            part("floor", MeshState::Ready, "bolts", &[&["bolts[a].head"]]),
            part(
                "nose",
                MeshState::Ready,
                "row",
                &[&["row[2]/bolts[a].head"]],
            ),
            part("wing", MeshState::Failed, "bolts", &[]),
        ];
        let at = |parts: &[&str]| {
            let feature = |part: &&str| FeatureId {
                part: part.to_string(),
                feature: "bolts".into(),
            };
            Target::Features(parts.iter().map(feature).collect())
        };
        let selected = super::resolve(&at(&["floor", "nose", "wing"]), &meshes).unwrap();
        let bolts = |part: &str| Selected {
            part: part.into(),
            kind: Kind::Feature,
            reference: Some(json!({ "feature": "bolts" })),
        };
        assert_eq!(selected, [bolts("floor"), bolts("nose")]);
        let failure = super::resolve(&at(&["wing", "gone"]), &meshes).unwrap_err();
        assert_eq!(failure.code, "nothing_shown");
        // It goes with the last face it made, and waits out a rebuild.
        assert_eq!(refreshed(bolts("nose"), &meshes), Some(bolts("nose")));
        let without = |state| [part("nose", state, "main", &[&["row[2]/pins[a].outer"]])];
        assert_eq!(refreshed(bolts("nose"), &without(MeshState::Ready)), None);
        assert_eq!(
            refreshed(bolts("nose"), &without(MeshState::Building)),
            Some(bolts("nose"))
        );
    }

    /// A click on an entry of the history selects what it changed, in each
    /// part that is still there.
    #[test]
    fn what_a_step_changed_is_selected_by_its_features_or_as_a_whole_part() {
        let part = |part: &str, names: &[&[&str]]| {
            let mut mesh = plate(MeshState::Ready, names, &[]).remove(0);
            mesh.part = part.into();
            mesh
        };
        let meshes = [
            part("floor", &[&["main.end"], &["rib.end"]]),
            part("nose", &[&["shell.end"]]),
        ];
        let at = |parts: &[(&str, &[&str])]| {
            let touched = |(part, features): &(&str, &[&str])| Touched {
                part: part.to_string(),
                features: features.iter().map(|f| f.to_string()).collect(),
            };
            Target::Changed(parts.iter().map(touched).collect())
        };
        let one = |part: &str, feature: Option<&str>| Selected {
            part: part.into(),
            kind: feature.map_or(Kind::Part, |_| Kind::Feature),
            reference: feature.map(|feature| json!({ "feature": feature })),
        };
        // A feature that shows nothing, such as a sketch or one that is gone,
        // leaves the others; a part whose features show nothing is selected.
        let step = at(&[
            ("floor", &["outline", "rib"]),
            ("nose", &["gone"]),
            ("deleted", &["body"]),
        ]);
        assert_eq!(
            super::resolve(&step, &meshes).unwrap(),
            [one("floor", Some("rib")), one("nose", None)]
        );
        assert_eq!(
            super::resolve(&at(&[("floor", &[])]), &meshes).unwrap(),
            [one("floor", None)]
        );
        let failure = super::resolve(&at(&[("deleted", &["body"])]), &meshes).unwrap_err();
        assert_eq!(failure.code, "part_gone");
        // As the window sends it.
        let sent = json!({ "changed": [{ "part": "floor", "features": ["rib"] }] });
        assert_eq!(
            serde_json::from_value::<Target>(sent).unwrap(),
            at(&[("floor", &["rib"])])
        );
    }
}

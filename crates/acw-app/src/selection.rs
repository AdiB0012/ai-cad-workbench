//! The selection (F-110): the faces, edges and parts the user picked, as
//! the named references a tool takes (F-106, Appendix B, 5). The core owns
//! it (AD-01): the window sends what was clicked, the core turns it into
//! names and sends the selection back in a patch. Names are stable, so the
//! selection outlives the edits that keep them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::workbench::{Failure, MeshState, PartMesh};

/// What was picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Face,
    Edge,
    Part,
}

/// One selected thing, as the AI gets it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Selected {
    pub part: String,
    pub kind: Kind,
    /// The reference as tools take it: `{"face": name}`, with `"expect":
    /// "all"` when the face carries no name of its own, or `{"edge":
    /// [face, face]}`. `None` for a whole part.
    pub reference: Option<Value>,
}

/// What the window clicked: a face or an edge of a body's mesh, by the
/// mesh's handle and its face numbers (architecture, "Caches and meshes"),
/// or a part by its id.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Face {
        handle: String,
        face: usize,
    },
    /// An edge lies between two faces, so it is named by them.
    Edge {
        handle: String,
        faces: [usize; 2],
    },
    Part {
        part: String,
    },
}

/// How often each name appears among a body's faces.
fn counts(names: &[Vec<String>]) -> BTreeMap<&str, usize> {
    let mut counts = BTreeMap::new();
    for list in names {
        let mut seen: Vec<&str> = list.iter().map(String::as_str).collect();
        seen.sort_unstable();
        seen.dedup();
        for name in seen {
            *counts.entry(name).or_insert(0) += 1;
        }
    }
    counts
}

/// The name for face `face` of a body whose faces carry `names`: one only
/// that face carries, with `true`, else its first name, with `false`.
/// `None` when the face has no name.
fn name_of(names: &[Vec<String>], face: usize) -> Option<(String, bool)> {
    let own = names.get(face)?;
    let counts = counts(names);
    if let Some(unique) = own.iter().find(|n| counts.get(n.as_str()) == Some(&1)) {
        return Some((unique.clone(), true));
    }
    own.first().map(|first| (first.clone(), false))
}

/// The reference for face `face`: its own name, or its first name with
/// `"expect": "all"`, which takes every face of that name (Appendix B, 5).
pub fn face_ref(names: &[Vec<String>], face: usize) -> Option<Value> {
    let (name, own) = name_of(names, face)?;
    Some(if own {
        json!({ "face": name })
    } else {
        json!({ "face": name, "expect": "all" })
    })
}

/// The mesh `handle` among the parts the viewport shows: its part and the
/// names of its faces.
fn body<'a>(meshes: &'a [PartMesh], handle: &str) -> Option<(&'a str, &'a [Vec<String>])> {
    meshes.iter().find_map(|part| {
        part.bodies
            .iter()
            .find(|b| b.handle == handle)
            .map(|b| (part.part.as_str(), b.faces.as_slice()))
    })
}

/// What `target` selects, in the parts the viewport shows.
pub fn resolve(target: &Target, meshes: &[PartMesh]) -> Result<Selected, Failure> {
    let gone = || {
        Failure::new(
            "not_shown",
            "the view changed before the click arrived; click again",
        )
    };
    let unnamed = || Failure::new("no_name", "that face has no name, so it cannot be selected");
    match target {
        Target::Part { part } => meshes
            .iter()
            .find(|m| &m.part == part)
            .map(|m| Selected {
                part: m.part.clone(),
                kind: Kind::Part,
                reference: None,
            })
            .ok_or_else(gone),
        Target::Face { handle, face } => {
            let (part, names) = body(meshes, handle).ok_or_else(gone)?;
            let reference = face_ref(names, *face).ok_or_else(unnamed)?;
            Ok(Selected {
                part: part.to_string(),
                kind: Kind::Face,
                reference: Some(reference),
            })
        }
        Target::Edge { handle, faces } => {
            let (part, names) = body(meshes, handle).ok_or_else(gone)?;
            let [a, b] = faces.map(|f| name_of(names, f).map(|(name, _)| name));
            let (Some(a), Some(b)) = (a, b) else {
                return Err(unnamed());
            };
            Ok(Selected {
                part: part.to_string(),
                kind: Kind::Edge,
                reference: Some(json!({ "edge": [a, b] })),
            })
        }
    }
}

/// The face names `selected` uses.
fn names_in(selected: &Selected) -> Vec<&str> {
    match &selected.reference {
        Some(Value::Object(fields)) => match (fields.get("face"), fields.get("edge")) {
            (Some(Value::String(name)), _) => vec![name.as_str()],
            (_, Some(Value::Array(pair))) => pair.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// Whether `selected` still names something in the model `meshes` show.
/// A part that waits for its rebuild, or failed, keeps its selection: its
/// names may come back.
pub fn still_there(selected: &Selected, meshes: &[PartMesh]) -> bool {
    let Some(part) = meshes.iter().find(|m| m.part == selected.part) else {
        return false;
    };
    if selected.kind == Kind::Part || part.state != MeshState::Ready {
        return true;
    }
    names_in(selected).iter().all(|name| {
        part.bodies
            .iter()
            .any(|b| b.faces.iter().any(|names| names.iter().any(|n| n == name)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::BodyMesh;

    fn names(list: &[&[&str]]) -> Vec<Vec<String>> {
        list.iter()
            .map(|names| names.iter().map(|n| n.to_string()).collect())
            .collect()
    }

    fn plate(state: MeshState, faces: &[&[&str]]) -> Vec<PartMesh> {
        vec![PartMesh {
            part: "plate".into(),
            state,
            bodies: vec![BodyMesh {
                body: "main".into(),
                handle: "h1".into(),
                triangles: 12,
                faces: names(faces),
            }],
            error: None,
        }]
    }

    const FACES: &[&[&str]] = &[&["base.end", "top"], &["base.side[c]"], &["base.start"]];

    #[test]
    fn a_face_is_named_by_a_name_only_it_carries() {
        let split = names(&[&["base.end"], &["base.end"], &["slot.end"]]);
        assert_eq!(
            face_ref(&names(FACES), 0),
            Some(json!({ "face": "base.end" }))
        );
        assert_eq!(
            face_ref(&split, 1),
            Some(json!({ "face": "base.end", "expect": "all" }))
        );
        assert_eq!(face_ref(&names(&[&[]]), 0), None);
        assert_eq!(face_ref(&names(FACES), 9), None);
    }

    #[test]
    fn a_click_becomes_named_references() {
        let meshes = plate(MeshState::Ready, FACES);
        let face = resolve(
            &Target::Face {
                handle: "h1".into(),
                face: 1,
            },
            &meshes,
        )
        .unwrap();
        assert_eq!(
            face,
            Selected {
                part: "plate".into(),
                kind: Kind::Face,
                reference: Some(json!({ "face": "base.side[c]" })),
            }
        );
        let edge = resolve(
            &Target::Edge {
                handle: "h1".into(),
                faces: [0, 1],
            },
            &meshes,
        )
        .unwrap();
        assert_eq!(
            edge.reference,
            Some(json!({ "edge": ["base.end", "base.side[c]"] }))
        );
        let part = resolve(
            &Target::Part {
                part: "plate".into(),
            },
            &meshes,
        )
        .unwrap();
        assert_eq!((part.kind, part.reference), (Kind::Part, None));
        // A mesh the view no longer shows, or a face without a name.
        let stale = resolve(
            &Target::Face {
                handle: "old".into(),
                face: 0,
            },
            &meshes,
        );
        assert_eq!(stale.unwrap_err().code, "not_shown");
        let bare = plate(MeshState::Ready, &[&[]]);
        let unnamed = resolve(
            &Target::Face {
                handle: "h1".into(),
                face: 0,
            },
            &bare,
        );
        assert_eq!(unnamed.unwrap_err().code, "no_name");
    }

    #[test]
    fn a_selection_lasts_while_the_model_has_its_names() {
        let meshes = plate(MeshState::Ready, FACES);
        let side = resolve(
            &Target::Face {
                handle: "h1".into(),
                face: 1,
            },
            &meshes,
        )
        .unwrap();
        let edge = resolve(
            &Target::Edge {
                handle: "h1".into(),
                faces: [0, 1],
            },
            &meshes,
        )
        .unwrap();
        // The side's name is still there after an edit gave a new mesh.
        let edited = plate(
            MeshState::Ready,
            &[&["base.end"], &["base.side[c]"], &["base.start"]],
        );
        assert!(still_there(&side, &edited) && still_there(&edge, &edited));
        // A model without the name drops it, but not while the part waits.
        let without = plate(MeshState::Ready, &[&["base.end"], &["base.start"]]);
        assert!(!still_there(&side, &without) && !still_there(&edge, &without));
        let waiting = plate(MeshState::Building, &[]);
        assert!(still_there(&side, &waiting));
        // A part no longer in the model is gone.
        assert!(!still_there(&side, &[]));
    }
}

//! What is left of the pieces when their part is cut anew (F-804).
//!
//! A piece between the same cuts as one before is that piece: it keeps its
//! id and its number, and with them its prints. Every other one is new and
//! takes the next free number along the part. The user may have named one of
//! the old pieces, given it a printer of its own or laid it down some way.
//! That goes to the new piece which shares the most room with it.
//!
//! What somebody added to one piece alone, such as a hole for a cable, stays
//! where it is in the part, so it goes to the piece that lies there now.

use std::collections::{BTreeMap, BTreeSet};

use acw_core::pieces::{self, PieceOf, Side, Split};
use acw_core::{ChangeSet, Dimension, ProjectState};
use serde_json::{Value, json};

use super::bare;
use super::plan::{Corners, Region, number as axis_number};
use crate::core_executor::from_core;
use crate::envelope::Warning;
use crate::error::{ErrorCode, ToolError};
use crate::geometry::{Gate, lasting, point};

/// The cuts that bound a piece, along x, y and z.
type Ends = [[Option<f64>; 2]; 3];

/// Two cuts lie in one place within this, in mm.
const SAME_MM: f64 = 1e-6;
/// How many faces of a feature are looked for, until one is still there.
const FACES: usize = 8;

/// A piece as it was before the part is cut anew.
pub struct Old {
    pub id: String,
    number: u32,
    ends: Ends,
    /// Its graph, with nothing in it that the split gave it.
    pub graph: Value,
}

/// A piece of the new cuts.
pub struct New {
    pub number: u32,
    /// The old piece whose name, target and way to lie it has, by its place.
    pub was: Option<usize>,
    /// Whether it is that piece.
    pub same: bool,
}

/// The pieces that `part` has now.
pub fn before(model: &ProjectState, part: &str) -> Vec<Old> {
    let split = model.part(part).and_then(Split::read).unwrap_or_default();
    let values = model.params().evaluate();
    let ends = |link: &PieceOf| {
        let mut ends: Ends = Default::default();
        for cut in &split.cuts {
            let at = values.resolve(&cut.at, Dimension::LENGTH).ok();
            let (Some(side), Some(at)) = (link.sides.get(&cut.id), at) else {
                continue;
            };
            let [low, high] = &mut ends[axis_number(cut.across)];
            match side {
                Side::Before => *high = Some(high.map_or(at, |end| end.min(at))),
                Side::After => *low = Some(low.map_or(at, |end| end.max(at))),
            }
        }
        ends
    };
    (pieces::of(model, part).into_iter())
        .filter_map(|id| {
            let graph = model.part(id)?;
            let link = PieceOf::read(graph)?;
            Some(Old {
                id: id.to_string(),
                number: link.number,
                ends: ends(&link),
                graph: bare(graph, &split.joints),
            })
        })
        .collect()
}

/// Which piece each of `regions` of a part in the box `whole` is.
pub fn matched(old: &[Old], regions: &[Region], whole: &Corners) -> Vec<New> {
    let near = |a: &Ends, b: &Ends| {
        a.iter()
            .flatten()
            .zip(b.iter().flatten())
            .all(|pair| match pair {
                (Some(a), Some(b)) => (a - b).abs() <= SAME_MM,
                (a, b) => a == b,
            })
    };
    let mut new: Vec<New> = regions
        .iter()
        .map(|region| {
            let was = old.iter().position(|old| near(&old.ends, &region.ends));
            New {
                number: was.map_or(0, |was| old[was].number),
                was,
                same: was.is_some(),
            }
        })
        .collect();
    let kept: BTreeSet<u32> = (new.iter().filter(|n| n.same)).map(|n| n.number).collect();
    let mut free = (1..).filter(|number| !kept.contains(number));
    for piece in new.iter_mut().filter(|n| !n.same) {
        piece.number = free.next().unwrap_or_default();
    }
    let mut pairs: Vec<(f64, usize, usize)> = (regions.iter().enumerate())
        .flat_map(|(i, region)| {
            (old.iter().enumerate()).map(move |(j, old)| (shared(&old.ends, region, whole), i, j))
        })
        .filter(|(share, _, _)| *share > 0.0)
        .collect();
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.1, a.2).cmp(&(b.1, b.2))));
    for (_, i, j) in pairs {
        if new[i].was.is_none() && new.iter().all(|piece| piece.was != Some(j)) {
            new[i].was = Some(j);
        }
    }
    new
}

/// How much of the room of an old piece and of `region` both have, from 0 to
/// 1.
fn shared(old: &Ends, region: &Region, whole: &Corners) -> f64 {
    let within = |ends: &Ends, i: usize| {
        let [low, high] = ends[i];
        [
            low.map_or(whole[0][i], |end| end.max(whole[0][i])),
            high.map_or(whole[1][i], |end| end.min(whole[1][i])),
        ]
    };
    let (mut both, mut ours, mut theirs) = (1.0, 1.0, 1.0);
    for i in 0..3 {
        let ([a, b], [c, d]) = (within(old, i), within(&region.ends, i));
        both *= (b.min(d) - a.max(c)).max(0.0);
        ours *= (b - a).max(0.0);
        theirs *= (d - c).max(0.0);
    }
    if both > 0.0 {
        both / (ours + theirs - both)
    } else {
        0.0
    }
}

/// Gives each feature that somebody added to an old piece to the piece it
/// lies in now. `ids` are the new pieces in `after`. A feature that cannot be
/// built there is left out, with a warning.
pub fn features(
    gate: &mut Gate,
    (model, after): (&ProjectState, &mut ProjectState),
    whole: &str,
    old: &[Old],
    (new, regions, ids): (&[New], &[Region], &[String]),
) -> Result<Vec<Warning>, ToolError> {
    let mut warnings = Vec::new();
    for (j, piece) in old.iter().enumerate() {
        for group in groups(&piece.graph) {
            let same = new.iter().position(|new| new.same && new.was == Some(j));
            let lies = match same {
                Some(i) => Some(i),
                None => match middle(gate, model, &piece.id, &group)? {
                    Some(at) => regions.iter().position(|region| holds(&region.ends, at)),
                    None => new.iter().position(|new| new.was == Some(j)),
                },
            };
            let built = match lies {
                Some(i) => added(gate, after, &ids[i], &piece.graph, &group)?,
                None => false,
            };
            if !built {
                warnings.extend(group.iter().filter_map(|feature| {
                    let id = feature["id"].as_str()?;
                    let text = format!(
                        "{id}, which only {} had, cannot be built on the new pieces of {whole}, \
                         so it is left out",
                        piece.id
                    );
                    let warning = Warning::new("FEATURE_LEFT_OUT").in_part(whole);
                    Some(warning.at_feature(id).saying(text))
                }));
            }
        }
    }
    Ok(warnings)
}

fn holds(ends: &Ends, at: [f64; 3]) -> bool {
    (0..3).all(|i| {
        let [low, high] = ends[i];
        low.is_none_or(|end| at[i] >= end) && high.is_none_or(|end| at[i] <= end)
    })
}

/// The features of `graph` in groups that only make sense together, such as a
/// sketch and what is drawn from it, each in the order of the graph.
fn groups(graph: &Value) -> Vec<Vec<Value>> {
    let features = graph["features"].as_array().map_or(&[][..], Vec::as_slice);
    let id = |n: usize| features[n]["id"].as_str().unwrap_or_default();
    let mut of: Vec<usize> = (0..features.len()).collect();
    for later in 0..features.len() {
        for earlier in 0..later {
            if of[later] != of[earlier] && names(&features[later], id(earlier), graph) {
                let (from, to) = (of[later], of[earlier]);
                of.iter_mut().filter(|n| **n == from).for_each(|n| *n = to);
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<Value>> = BTreeMap::new();
    for (n, feature) in features.iter().enumerate() {
        groups.entry(of[n]).or_default().push(feature.clone());
    }
    groups.into_values().collect()
}

/// Whether `value` names the feature `id`, one of its faces, or an alias of
/// one.
fn names(value: &Value, id: &str, graph: &Value) -> bool {
    let of_it = |text: &str| {
        text.strip_prefix(id)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '[', '/']))
    };
    match value {
        Value::String(text) => {
            of_it(text) || graph["aliases"][text.as_str()].as_str().is_some_and(of_it)
        }
        Value::Array(items) => items.iter().any(|item| names(item, id, graph)),
        Value::Object(fields) => fields.values().any(|item| names(item, id, graph)),
        _ => false,
    }
}

/// The middle of the first face there still is of what `group` made on the
/// piece `id`. None when nothing of it shows.
fn middle(
    gate: &mut Gate,
    model: &ProjectState,
    id: &str,
    group: &[Value],
) -> Result<Option<[f64; 3]>, ToolError> {
    let rebuilt = gate.rebuilt(model, id)?.unwrap_or_default();
    let made = rebuilt["features"].as_array().into_iter().flatten();
    let faces: Vec<&str> = made
        .filter(|made| group.iter().any(|feature| feature["id"] == made["id"]))
        .flat_map(|made| made["faces_made"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .take(FACES)
        .collect();
    for face in faces {
        let what = json!({ "what": "bbox", "refs": [{ "face": face, "expect": "all" }] });
        match gate.query(model, id, what) {
            Ok(answer) => {
                let corner = |key: &str| point(&answer["bbox_mm"][key]);
                if let (Some(low), Some(high)) = (corner("min"), corner("max")) {
                    let middle = std::array::from_fn(|i| f64::midpoint(low[i], high[i]));
                    return Ok(Some(middle));
                }
            }
            Err(err) if matches!(err.code, ErrorCode::RefNotFound | ErrorCode::InvalidInput) => {}
            Err(err) => return Err(err),
        }
    }
    Ok(None)
}

/// Adds `group` of the old piece's `graph` to the piece `id` of `after`, when
/// it can be built there.
fn added(
    gate: &mut Gate,
    after: &mut ProjectState,
    id: &str,
    graph: &Value,
    group: &[Value],
) -> Result<bool, ToolError> {
    let mut piece = after.part(id).cloned().unwrap_or_default();
    let own = pieces::own(after, id);
    if own
        .iter()
        .any(|f| group.iter().any(|new| new["id"] == f["id"]))
    {
        return Ok(false);
    }
    // The core drops the bodies and aliases of features that went elsewhere.
    for body in graph["bodies"].as_array().into_iter().flatten() {
        let bodies = piece["bodies"].as_array_mut();
        if let Some(bodies) = bodies.filter(|bodies| !bodies.contains(body)) {
            bodies.push(body.clone());
        }
    }
    let aliases = graph.get("aliases").and_then(Value::as_object);
    for (alias, face) in aliases.into_iter().flatten() {
        if piece["aliases"].get(alias).is_none() {
            piece["aliases"][alias] = face.clone();
        }
    }
    if let Some(features) = piece["features"].as_array_mut() {
        features.extend_from_slice(group);
    }
    let mut trial = after.clone();
    (trial.apply(&ChangeSet::default().set_part(id, piece))).map_err(from_core)?;
    match gate.rebuilt(&trial, id) {
        Ok(_) => {
            *after = trial;
            Ok(true)
        }
        Err(err) if lasting(&err) => Ok(false),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn old(number: u32, along: [Option<f64>; 2]) -> Old {
        Old {
            id: format!("deck_{number}"),
            number,
            ends: [along, [None; 2], [None; 2]],
            graph: json!({}),
        }
    }

    fn regions(ends: &[[Option<f64>; 2]]) -> Vec<Region> {
        let whole = Region::whole([[0.0; 3], [600.0, 100.0, 6.0]]);
        let along = |x: &[Option<f64>; 2]| Region {
            ends: [*x, [None; 2], [None; 2]],
            ..whole.clone()
        };
        ends.iter().map(along).collect()
    }

    /// The number of each new piece, and that of the old one it goes on from.
    fn numbers(old: &[Old], new: &[[Option<f64>; 2]]) -> Vec<(u32, Option<u32>)> {
        let whole = [[0.0; 3], [600.0, 100.0, 6.0]];
        matched(old, &regions(new), &whole)
            .iter()
            .map(|new| (new.number, new.was.map(|was| old[was].number)))
            .collect()
    }

    #[test]
    fn a_piece_between_the_same_cuts_keeps_its_number() {
        let was = [
            old(1, [None, Some(200.0)]),
            old(2, [Some(200.0), Some(400.0)]),
            old(3, [Some(400.0), None]),
        ];
        let [a, b, c] = [
            [None, Some(200.0)],
            [Some(200.0), Some(400.0)],
            [Some(400.0), None],
        ];
        let all = [(1, Some(1)), (2, Some(2)), (3, Some(3))];
        assert_eq!(numbers(&was, &[a, b, c]), all);
        // The first one in two: the others are what they were, and the new
        // one takes the next free number.
        let halves = [[None, Some(90.0)], [Some(90.0), Some(200.0)], b, c];
        assert_eq!(
            numbers(&was, &halves),
            [(1, None), (4, Some(1)), (2, Some(2)), (3, Some(3))]
        );
        // The first two in one.
        assert_eq!(
            numbers(&was, &[[None, Some(400.0)], c]),
            [(1, Some(1)), (3, Some(3))]
        );
    }

    #[test]
    fn new_pieces_count_along_the_part_and_go_on_from_the_nearest_old_one() {
        let was = [old(1, [None, Some(243.0)]), old(2, [Some(243.0), None])];
        let moved = [[None, Some(200.0)], [Some(200.0), None]];
        assert_eq!(numbers(&was, &moved), [(1, Some(1)), (2, Some(2))]);
        let more = [
            [None, Some(100.0)],
            [Some(100.0), Some(250.0)],
            [Some(250.0), None],
        ];
        assert_eq!(
            numbers(&was, &more),
            [(1, None), (2, Some(1)), (3, Some(2))]
        );
        assert_eq!(numbers(&[], &moved), [(1, None), (2, None)]);
    }

    #[test]
    fn features_that_need_each_other_stay_together() {
        let graph = json!({
            "aliases": { "rim": "ring.end" },
            "features": [
                { "id": "outline", "type": "sketch" },
                { "id": "peg", "type": "hole", "on": { "face": "body.end" } },
                { "id": "ring", "type": "extrude", "profile": "outline" },
                { "id": "peg_2", "type": "hole", "on": { "face": "body.end" } },
                { "id": "round", "type": "fillet", "edges": [{ "edge": ["rim", "body.end"] }] },
            ],
        });
        let ids: Vec<Vec<&str>> = groups(&graph)
            .leak()
            .iter()
            .map(|group| group.iter().map(|f| f["id"].as_str().unwrap()).collect())
            .collect();
        assert_eq!(
            ids,
            [vec!["outline", "ring", "round"], vec!["peg"], vec!["peg_2"]]
        );
    }
}

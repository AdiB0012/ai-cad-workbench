//! A part that is printed in pieces (F-803): the cuts of the whole part, and
//! the parts that are its pieces (Appendix B, section 2; architecture, "Split
//! parts").
//!
//! The whole part stays what the user models. Beside its features it keeps
//! where it is cut ([`Split`]). Each piece is a part of its own, since it is
//! laid down, checked, exported and printed on its own, and its file holds
//! which piece it is ([`PieceOf`]) and the features only it has: its ends of
//! the joints and its number. What comes before those is worked out from the
//! whole after every change ([`ProjectState::apply`]): the whole's features,
//! and one that keeps what lies between the cuts
//! ([`crate::graph::CutPiece`]). So an edit of the whole changes every piece
//! in the same step (F-804), as it does a mirror image ([`crate::mirrored`]).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use acw_rules::orientation::Axis;
use acw_rules::split::kind::Kind;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::error::Error;
use crate::graph::Quantity;
use crate::mirrored;
use crate::state::{ChangeSet, ProjectState};

/// The key of a feature graph that says where the part is cut.
pub const SPLIT: &str = "split";

/// The key of a feature graph that says which piece of another part it is.
pub const PIECE: &str = "piece";

/// The `type` of the feature that keeps what lies between the cuts, and its
/// id. What stands after it is the piece's own.
pub const CUT: &str = "cut_piece";

/// The id of the text that numbers a piece.
pub const NUMBER: &str = "piece_number";

/// The most cuts one part takes. A part ten times as long as the plate has
/// nine of them.
pub const MOST_CUTS: usize = 12;

/// Where a part is cut into the pieces it is printed in.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Split {
    pub cuts: Vec<Cut>,
    /// What holds the pieces together, by the two it joins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joints: Vec<Joined>,
}

/// One plane the part is cut on, square to an axis of the part's own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cut {
    pub id: String,
    /// The axis the plane is square to.
    pub across: Axis,
    /// Where on that axis it lies.
    pub at: Quantity,
    /// On which sides of which earlier cuts it goes through the part. Left
    /// out, it goes through wherever it meets the part.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub within: BTreeMap<String, Side>,
    /// Whether the user or the assistant said where it goes. Else the app
    /// found the place, and may find another one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub named: bool,
}

/// The joint between two pieces, as it was asked for. Its features are the
/// pieces' own, and their ids start with the joint's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Joined {
    pub id: String,
    pub cut: String,
    /// The piece before the cut, then the one after it.
    pub between: [String; 2],
    pub kind: Kind,
    /// Whether the user or the assistant named the kind. Else the app picked
    /// it, and may pick another one for another cut.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub named: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screw: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
    /// The part of its own the joint takes, a pin or a key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loose: Option<String>,
}

/// On which side of a cut something lies, along the cut's axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Before,
    After,
}

impl Side {
    pub fn name(self) -> &'static str {
        match self {
            Self::Before => "before",
            Self::After => "after",
        }
    }

    #[must_use]
    pub fn other(self) -> Self {
        match self {
            Self::Before => Self::After,
            Self::After => Self::Before,
        }
    }
}

/// Which piece of which part a part is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PieceOf {
    /// The whole part.
    pub of: String,
    /// The number of the piece, from 1 on.
    pub number: u32,
    /// On which side of which cuts it lies. A cut that is not named does not
    /// reach it.
    pub sides: BTreeMap<String, Side>,
    /// The record of why it exists, in `intent.jsonl` (F-207).
    pub intent: String,
}

impl Split {
    /// The cuts and joints of a feature graph, when it has some that read.
    pub fn read(graph: &Value) -> Option<Self> {
        Self::deserialize(graph.get(SPLIT)?).ok()
    }

    pub fn cut(&self, id: &str) -> Option<&Cut> {
        self.cuts.iter().find(|cut| cut.id == id)
    }
}

impl PieceOf {
    /// The link of a feature graph, when it has one that reads.
    pub fn read(graph: &Value) -> Option<Self> {
        Self::deserialize(graph.get(PIECE)?).ok()
    }
}

/// The name of the face that `cut` leaves on `piece`.
pub fn face(state: &ProjectState, piece: &str, cut: &str) -> Option<String> {
    let features = state.part(piece)?.get("features")?.as_array()?;
    let cuts = &features[features.iter().rposition(|f| f["type"] == CUT)?];
    Some(format!("{}[{cut}].face", cuts["id"].as_str()?))
}

/// The part that `part` is a piece of.
pub fn whole<'s>(state: &'s ProjectState, part: &str) -> Option<&'s str> {
    whole_in(state.part(part)?)
}

/// The same of a feature graph.
pub fn whole_in(graph: &Value) -> Option<&str> {
    graph.get(PIECE)?.get("of")?.as_str()
}

/// Whether `id` is one the app gives a piece of `whole` by its number, such as
/// `floor_2`, or `floor_piece_2` where another part has that id.
pub fn is_numbered(whole: &str, id: &str) -> bool {
    let rest = id.strip_prefix(whole).and_then(|id| id.strip_prefix('_'));
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    rest.is_some_and(|rest| {
        let rest = rest.strip_prefix("piece_").unwrap_or(rest);
        rest.split('_').all(digits)
    })
}

/// The pieces of `part`, in the order of their numbers.
pub fn of<'s>(state: &'s ProjectState, part: &str) -> Vec<&'s str> {
    let mut pieces: Vec<(u64, &str)> = state
        .part_ids()
        .filter_map(|id| {
            let link = state.part(id)?.get(PIECE)?;
            (link.get("of")?.as_str()? == part)
                .then(|| (link["number"].as_u64().unwrap_or(u64::MAX), id))
        })
        .collect();
    pieces.sort_unstable();
    pieces.into_iter().map(|(_, id)| id).collect()
}

/// The joint that `part` is a loose pin or key of, with the whole part whose
/// pieces it joins.
pub fn joint_of<'s>(state: &'s ProjectState, part: &str) -> Option<(&'s str, Joined)> {
    state.part_ids().find_map(|whole| {
        let split = Split::read(state.part(whole)?)?;
        let mut joints = split.joints.into_iter();
        let joint = joints.find(|joint| joint.loose.as_deref() == Some(part))?;
        Some((whole, joint))
    })
}

/// The part that stands in the project for `part`, which only exists because
/// of how that one is printed: the whole of a piece, and of the loose pin or
/// key of a joint between two.
pub fn stands_for<'s>(state: &'s ProjectState, part: &str) -> Option<&'s str> {
    whole(state, part).or_else(|| Some(joint_of(state, part)?.0))
}

/// Whether `part` is printed as its pieces and not as itself.
pub fn is_split(state: &ProjectState, part: &str) -> bool {
    state
        .part(part)
        .is_some_and(|graph| graph.get(SPLIT).is_some())
        && !of(state, part).is_empty()
}

/// The part that `part` takes features from: the whole of a piece, or the
/// original of a mirror image.
pub fn follows<'s>(state: &'s ProjectState, part: &str) -> Option<&'s str> {
    whole(state, part).or_else(|| mirrored::original(state, part))
}

/// The part that the features `part` takes from another one were written in:
/// the whole of a piece, and the original of a whole that is a mirror image.
/// `part` itself when it takes none.
pub fn source<'s>(state: &'s ProjectState, part: &'s str) -> &'s str {
    let whole = whole(state, part).unwrap_or(part);
    mirrored::source(state, whole)
}

/// The part that `feature` of `part` is written in: `part` itself when it is
/// the part's own.
pub fn owner<'s>(state: &'s ProjectState, part: &'s str, feature: &str) -> &'s str {
    let own = own(state, part);
    match own.iter().any(|f| f["id"] == feature) {
        true => part,
        false => source(state, part),
    }
}

/// The features written in `part` itself: those after the cuts of a piece,
/// none of a mirror image, and all of any other part. What lists the features
/// of a project lists these, or it says everything as often as a part has
/// pieces.
pub fn own<'s>(state: &'s ProjectState, part: &str) -> &'s [Value] {
    let Some(graph) = state.part(part) else {
        return &[];
    };
    if mirrored::original_in(graph).is_some() {
        return &[];
    }
    own_in(graph)
}

/// The same of the feature graph of a part that is no mirror image.
pub fn own_in(graph: &Value) -> &[Value] {
    let features = graph.get("features").and_then(Value::as_array);
    let features = features.map_or(&[][..], Vec::as_slice);
    match graph.get(PIECE) {
        Some(_) => &features[own_from(features)..],
        None => features,
    }
}

/// Where the features of a piece's own begin.
fn own_from(features: &[Value]) -> usize {
    features
        .iter()
        .rposition(|feature| feature["type"] == CUT)
        .map_or(0, |at| at + 1)
}

/// `graph` as its file holds it: a piece without what it takes from the whole
/// part, and a mirror image without what comes from its original.
pub fn as_written(graph: &Value) -> Cow<'_, Value> {
    if PieceOf::read(graph).is_none() {
        return mirrored::as_written(graph);
    }
    let own = own_in(graph).to_vec();
    let mut written = graph.clone();
    let Some(fields) = written.as_object_mut() else {
        return Cow::Borrowed(graph);
    };
    fields.insert("bodies".into(), json!(own_bodies(graph, &own)));
    let aliases = own_aliases(graph, &own);
    if aliases.is_empty() {
        fields.remove("aliases");
    } else {
        fields.insert("aliases".into(), Value::Object(aliases));
    }
    fields.insert("features".into(), Value::Array(own));
    Cow::Owned(written)
}

/// The bodies that a piece's own features began, such as a cutter's.
fn own_bodies(graph: &Value, own: &[Value]) -> Vec<Value> {
    let begun: BTreeSet<&str> = own
        .iter()
        .filter(|f| f["operation"] == "new")
        .filter_map(|f| f["body"].as_str())
        .collect();
    let listed = graph.get("bodies").and_then(Value::as_array);
    listed
        .into_iter()
        .flatten()
        .filter(|body| body.as_str().is_some_and(|body| begun.contains(body)))
        .cloned()
        .collect()
}

/// The short names a piece has for faces of its own features.
fn own_aliases(graph: &Value, own: &[Value]) -> Map<String, Value> {
    let made: BTreeSet<&str> = own.iter().filter_map(|f| f["id"].as_str()).collect();
    let named = graph.get("aliases").and_then(Value::as_object);
    named
        .into_iter()
        .flatten()
        .filter(|(_, face)| {
            let feature = face.as_str().and_then(|f| f.split(['.', '[', '/']).next());
            feature.is_some_and(|feature| made.contains(feature))
        })
        .map(|(alias, face)| (alias.clone(), face.clone()))
        .collect()
}

/// `graph`, which `link` makes a piece of `whole`, with what it takes from
/// there. Without the whole, or with one that is not cut as the link says, it
/// has its own features alone, and its rebuild says why ([`missing`]).
fn made(graph: &Value, link: &PieceOf, whole: Option<&Value>) -> Value {
    let mut piece = as_written(graph).into_owned();
    let Some((whole, sides)) = whole.and_then(|whole| Some((whole, sides(whole, link)?))) else {
        return piece;
    };
    let Some(fields) = piece.as_object_mut() else {
        return piece;
    };
    let list = |of: &Value, key: &str| -> Vec<Value> {
        let listed = of.get(key).and_then(Value::as_array);
        listed.cloned().unwrap_or_default()
    };
    let own = Value::Object(std::mem::take(fields));
    let mut features = list(whole, "features");
    let id = free_id(&features);
    features.push(json!({
        "id": id, "type": CUT, "intent": link.intent, "sides": sides,
    }));
    features.extend(list(&own, "features"));
    let mut bodies = list(whole, "bodies");
    for body in list(&own, "bodies") {
        if !bodies.contains(&body) {
            bodies.push(body);
        }
    }
    let aliases = |of: &Value| of.get("aliases").and_then(Value::as_object).cloned();
    let mut named = aliases(&own).unwrap_or_default();
    named.extend(aliases(whole).unwrap_or_default());

    let mut graph = own;
    graph["features"] = Value::Array(features);
    graph["bodies"] = Value::Array(bodies);
    if !named.is_empty() {
        graph["aliases"] = Value::Object(named);
    }
    graph
}

/// The id of the feature that cuts the piece out: [`CUT`], since the names of
/// the faces at the cuts start with it, unless the whole part has one of its
/// own.
fn free_id(features: &[Value]) -> String {
    let taken = |id: &str| features.iter().any(|f| f["id"] == id);
    (1..)
        .map(|n| match n {
            1 => CUT.to_string(),
            n => format!("{CUT}_{n}"),
        })
        .find(|id| !taken(id))
        .unwrap_or_default()
}

/// The cuts of `whole` that bound the piece, each with its place and the side
/// the piece lies on, in the order of the whole's cuts. None when the link
/// names a cut the whole does not have.
fn sides(whole: &Value, link: &PieceOf) -> Option<Vec<Value>> {
    // A piece is no whole for another one.
    if whole.get(PIECE).is_some() {
        return None;
    }
    let split = Split::read(whole)?;
    let sides: Vec<Value> = split
        .cuts
        .iter()
        .filter_map(|cut| {
            let side = link.sides.get(&cut.id)?;
            Some(json!({
                "cut": cut.id, "across": cut.across, "at": cut.at, "side": side,
            }))
        })
        .collect();
    (sides.len() == link.sides.len() && !sides.is_empty()).then_some(sides)
}

/// Why a piece that `link` describes has nothing to be cut from.
pub(crate) fn missing(state: &ProjectState, link: &PieceOf) -> String {
    match state.part(&link.of) {
        None => format!(
            "it is a piece of {:?}, which the project does not have",
            link.of
        ),
        Some(_) => format!(
            "it is a piece of {:?}, which is not cut there any more; split that part again",
            link.of
        ),
    }
}

/// `change` with what it makes of the pieces of the parts it alters (the
/// module's text). It is refused when it alters what a piece takes from the
/// whole part: that would be gone with the next edit there.
pub(crate) fn followed<'c>(
    state: &ProjectState,
    change: Cow<'c, ChangeSet>,
) -> Result<Cow<'c, ChangeSet>, Error> {
    if change.parts.is_empty() {
        return Ok(change);
    }
    let after = |id: &str| match change.parts.get(id) {
        Some(graph) => graph.as_ref(),
        None => state.part(id),
    };
    let ids: BTreeSet<&str> = state
        .part_ids()
        .chain(change.parts.keys().map(String::as_str))
        .collect();
    let mut derived: BTreeMap<String, Option<Value>> = BTreeMap::new();
    for id in ids {
        let Some(graph) = after(id) else { continue };
        let Some(link) = PieceOf::read(graph) else {
            continue;
        };
        // A part is no piece of itself.
        let whole = after(&link.of).filter(|_| link.of != id);
        let made = made(graph, &link, whole);
        let own = own_in(graph);
        if let Some(whole) = whole
            && let Some(twice) = own.iter().find_map(|f| {
                let id = f["id"].as_str()?;
                let theirs = whole.get("features").and_then(Value::as_array)?;
                theirs.iter().any(|f| f["id"] == id).then_some(id)
            })
        {
            return Err(Error::PieceHas {
                piece: id.to_string(),
                whole: link.of,
                feature: twice.to_string(),
            });
        }
        if *graph == made {
            continue;
        }
        let taken = |graph: &Value| -> Vec<Value> {
            let features = graph.get("features").and_then(Value::as_array);
            features.map_or_else(Vec::new, |f| f[..own_from(f)].to_vec())
        };
        if change.parts.contains_key(id) {
            let given = taken(graph);
            // As it was before the change, or as the file holds it: nothing.
            let as_before = given.is_empty()
                || state.part(id).is_some_and(|before| taken(before) == given)
                || taken(&made) == given;
            if !as_before {
                return Err(Error::Piece {
                    part: id.to_string(),
                    whole: link.of,
                });
            }
        }
        derived.insert(id.to_string(), Some(made));
    }
    if derived.is_empty() {
        return Ok(change);
    }
    let mut change = change.into_owned();
    change.parts.extend(derived);
    Ok(Cow::Owned(change))
}

/// The feature graph of a new part `id`: the piece that `link` says, with
/// nothing of its own yet.
pub fn graph(id: &str, name: &str, link: &PieceOf) -> Value {
    json!({
        "schema_version": crate::graph::SCHEMA_VERSION,
        "part": id,
        "name": name,
        PIECE: link,
        "bodies": [],
        "features": [],
    })
}

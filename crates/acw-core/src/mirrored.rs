//! A part that is the mirror image of another one and follows it (Appendix
//! B, section 2; architecture, "Mirrored parts").
//!
//! Its file holds the link alone: whose image it is, in which plane, and the
//! texts of its own. What it is made of is worked out from the original after
//! every change ([`ProjectState::apply`]), so one edit of the left part and
//! what it makes of the right one are one change set: one undo step, one
//! journal entry and one preview. In the state the part then holds features
//! like any other, those of the original and a last one that mirrors them
//! ([`crate::graph::MirrorImage`]), and whatever reads a part's features
//! reads its too.
//!
//! What a part has for itself stays its own: its name, how it lies on the
//! plate, the print warnings the user accepted, its target when it names one,
//! and its print records. It is made for the original's target until then, so
//! that a seat in both has one size (F-503).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::error::Error;
use crate::graph::BasePlane;
use crate::state::{ChangeSet, ProjectState};

/// The key of a feature graph that holds the link.
pub const KEY: &str = "mirrored";

/// The `type` of the feature that mirrors the part.
pub const IMAGE: &str = "mirror_image";

/// What a mirrored part takes from its original, as a feature graph has it.
const TAKEN: [&str; 3] = ["bodies", "aliases", "features"];

/// Whose mirror image a part is (Appendix B, section 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mirrored {
    /// The part it follows, its original.
    pub of: String,
    /// The plane through the part's origin that it is mirrored in.
    pub plane: BasePlane,
    /// The record of why it exists, in `intent.jsonl` (F-207).
    pub intent: String,
    /// What a text of the original says here instead, by the text's id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub texts: BTreeMap<String, String>,
}

impl Mirrored {
    /// The link of a feature graph, when it has one that reads.
    pub fn read(graph: &Value) -> Option<Self> {
        Self::deserialize(graph.get(KEY)?).ok()
    }
}

/// The part that `part` is the mirror image of and follows. One that went
/// its own way follows none.
pub fn original<'s>(state: &'s ProjectState, part: &str) -> Option<&'s str> {
    original_in(state.part(part)?)
}

/// The same of a feature graph.
pub fn original_in(graph: &Value) -> Option<&str> {
    graph.get(KEY)?.get("of")?.as_str()
}

/// The part whose features `part` has: its original, or itself.
pub fn source<'s>(state: &'s ProjectState, part: &'s str) -> &'s str {
    original(state, part).unwrap_or(part)
}

/// The parts that follow `part`, by id.
pub fn following<'s>(state: &'s ProjectState, part: &'s str) -> impl Iterator<Item = &'s str> {
    state
        .part_ids()
        .filter(move |other| original(state, other) == Some(part))
}

/// Every part of `state`, those that follow another one last, and the pieces
/// of a split part after that: what goes wrong with an original goes wrong
/// with its image and its pieces too, and is mended in the original.
pub fn originals_first(state: &ProjectState) -> Vec<&str> {
    let mut parts: Vec<&str> = state.part_ids().collect();
    parts.sort_by_key(|part| {
        (
            crate::pieces::whole(state, part).is_some(),
            original(state, part).is_some(),
        )
    });
    parts
}

/// `graph` as its file holds it: a part that follows another one without what
/// it takes from there.
pub fn as_written(graph: &Value) -> Cow<'_, Value> {
    if Mirrored::read(graph).is_none() {
        return Cow::Borrowed(graph);
    }
    let mut own = graph.clone();
    clear(&mut own);
    Cow::Owned(own)
}

/// `graph` as an ordinary part: the features it has now, and no link.
pub fn set_free(graph: &Value) -> Value {
    let mut own = graph.clone();
    if let Some(fields) = own.as_object_mut() {
        fields.remove(KEY);
    }
    own
}

/// Takes what comes from the original out of `graph`. `bodies` and `features`
/// stay as empty lists: every feature graph has the two.
fn clear(graph: &mut Value) {
    if let Some(fields) = graph.as_object_mut() {
        fields.remove("aliases");
        fields.insert("bodies".into(), json!([]));
        fields.insert("features".into(), json!([]));
    }
}

/// `graph`, which `link` makes an image of `original`, with what it takes
/// from there. Without an original, or with one that is an image itself, it
/// has nothing, and its rebuild says why ([`missing`]).
fn made(graph: &Value, link: &Mirrored, original: Option<&Value>) -> Value {
    let mut own = graph.clone();
    clear(&mut own);
    let original = original.filter(|graph| graph.get(KEY).is_none());
    let (Some(fields), Some(original)) = (own.as_object_mut(), original) else {
        return own;
    };
    for key in TAKEN {
        if let Some(value) = original.get(key) {
            fields.insert(key.into(), value.clone());
        }
    }
    let Some(features) = fields.get_mut("features").and_then(Value::as_array_mut) else {
        return own;
    };
    let mut reworded = false;
    for feature in features.iter_mut() {
        if reworded {
            take_every_piece(feature);
        }
        let said = feature["id"].as_str().and_then(|id| link.texts.get(id));
        if let Some(said) = said
            && feature["type"] == "text"
        {
            reworded |= feature["text"] != said.as_str();
            feature["text"] = json!(said);
        }
    }
    let ids: BTreeSet<&str> = features.iter().filter_map(|f| f["id"].as_str()).collect();
    let id = (1..)
        .map(|n| match n {
            1 => IMAGE.to_string(),
            n => format!("{IMAGE}_{n}"),
        })
        .find(|id| !ids.contains(id.as_str()))
        .unwrap_or_default();
    features.push(json!({
        "id": id, "type": IMAGE, "intent": link.intent, "plane": link.plane,
    }));
    own
}

/// Lets each reference of a feature stand for every piece of its face or edge.
/// The loop of an R cuts a piece out of the face it is on, where the L of the
/// original leaves one, so what comes after it finds two. That a name means
/// one face there is checked in the original, whose shape is the same but for
/// the letters.
fn take_every_piece(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            let names = |key: &str| match fields.get(key) {
                Some(Value::String(_)) => key == "face",
                Some(Value::Array(_)) => key == "edge",
                _ => false,
            };
            if names("face") || names("edge") {
                fields.insert("expect".into(), json!("all"));
            }
            fields.values_mut().for_each(take_every_piece);
        }
        Value::Array(items) => items.iter_mut().for_each(take_every_piece),
        _ => {}
    }
}

/// Why a part that follows `original` has nothing to be built from.
pub(crate) fn missing(state: &ProjectState, original: &str) -> String {
    if state.part(original).is_none() {
        format!("it is the mirror image of {original:?}, which the project does not have")
    } else {
        format!(
            "it is the mirror image of {original:?}, which is one itself; mirror the part that one \
             follows"
        )
    }
}

/// `change` with what it makes of the parts that follow others (the module's
/// text). It is refused when it gives one of them features of its own: those
/// would be gone with the next edit of the original.
pub(crate) fn followed<'c>(
    state: &ProjectState,
    change: &'c ChangeSet,
) -> Result<Cow<'c, ChangeSet>, Error> {
    if change.parts.is_empty() {
        return Ok(Cow::Borrowed(change));
    }
    let after = |id: &str| match change.parts.get(id) {
        Some(graph) => graph.as_ref(),
        None => state.part(id),
    };
    let mut derived: BTreeMap<String, Option<Value>> = BTreeMap::new();
    let ids: BTreeSet<&str> = state
        .part_ids()
        .chain(change.parts.keys().map(String::as_str))
        .collect();
    for id in ids {
        let Some(graph) = after(id) else { continue };
        let Some(link) = Mirrored::read(graph) else {
            continue;
        };
        // A part is no image of itself.
        let original = after(&link.of).filter(|_| link.of != id);
        let made = made(graph, &link, original);
        if *graph == made {
            continue;
        }
        let given = change.parts.contains_key(id) && has_own(graph);
        let as_before = || {
            let before = state.part(id).filter(|before| before.get(KEY).is_some());
            before.is_some_and(|before| TAKEN.iter().all(|key| before.get(key) == graph.get(key)))
        };
        if given && !as_before() {
            return Err(Error::Follows {
                part: id.to_string(),
                original: link.of,
            });
        }
        derived.insert(id.to_string(), Some(made));
    }
    if derived.is_empty() {
        return Ok(Cow::Borrowed(change));
    }
    let mut change = change.clone();
    change.parts.extend(derived);
    Ok(Cow::Owned(change))
}

/// Whether a feature graph lists features.
fn has_own(graph: &Value) -> bool {
    graph["features"].as_array().is_some_and(|f| !f.is_empty())
}

/// The feature graph of a new part `id`: the image that `link` says, with
/// nothing of its own yet.
pub fn graph(id: &str, name: Option<&str>, link: &Mirrored) -> Value {
    let mut fields = Map::new();
    fields.insert("schema_version".into(), json!(crate::graph::SCHEMA_VERSION));
    fields.insert("part".into(), json!(id));
    if let Some(name) = name {
        fields.insert("name".into(), json!(name));
    }
    fields.insert(KEY.into(), json!(link));
    let mut graph = Value::Object(fields);
    clear(&mut graph);
    graph
}

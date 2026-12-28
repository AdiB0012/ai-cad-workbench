//! The collisions slice: which placed parts run into each other or come too
//! near, as the issues panel shows them (F-112; architecture, "Collisions
//! between placed parts").
//!
//! Like the print checks ([`crate::checks`]), it shows after each committed
//! change what the rebuild gate kept, and the rest waits: the second worker
//! is asked for it a few pairs at a time. A finding never blocks a commit
//! (AD-17) and holds no part's lifecycle status: it is about where the parts
//! stand, not about the one part.

use std::collections::BTreeMap;

use acw_tools::CommandPath;
use acw_tools::geometry::{Collisions, NotCompared};
use acw_tools::spaces::NoRoom;
use serde::Serialize;

use crate::workbench::Failure;

/// How far the comparison has come.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CollisionsState {
    /// No part has a place, so there is nothing to compare.
    #[default]
    Nothing,
    /// A pair waits for the worker, or a part for its rebuild.
    Checking,
    Checked,
}

/// How the assembly goes together.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct CollisionsView {
    pub state: CollisionsState,
    #[serde(flatten)]
    pub found: Collisions,
    /// What does not fit the space it stands in (F-407).
    pub no_room: Vec<NoRoom>,
}

/// The collisions of the committed model, as far as the gate knows. A part
/// whose rebuild `failed` names, with why, waits for nothing: like the
/// viewport, this does not rebuild a part that crashed the worker until it
/// changes.
pub fn view(path: &mut CommandPath, failed: &BTreeMap<String, Failure>) -> CollisionsView {
    let stands = stands(path);
    let mut found = path.collisions();
    for (part, why) in failed {
        if found.waiting_parts.remove(part) {
            let places = places_of(&stands, part, &why.detail);
            found.not_compared.extend(places);
        }
    }
    let state = match (stands.is_empty(), found.done()) {
        (true, _) => CollisionsState::Nothing,
        (false, false) => CollisionsState::Checking,
        (false, true) => CollisionsState::Checked,
    };
    CollisionsView {
        state,
        found,
        no_room: path.no_room(),
    }
}

/// Each place of the committed model, with the part that stands there.
pub(crate) fn stands(path: &CommandPath) -> Vec<(String, String)> {
    let state = path.transactions().state();
    let placements = state.placements();
    placements
        .map(|(place, placement)| (place.to_string(), placement.part.clone()))
        .collect()
}

/// The places of `part`, none of which could be looked at, and `why`.
pub(crate) fn places_of(
    stands: &[(String, String)],
    part: &str,
    why: &str,
) -> impl Iterator<Item = NotCompared> {
    let places = stands.iter().filter(move |(_, stands)| stands == part);
    places.map(move |(place, _)| NotCompared {
        places: vec![place.clone()],
        message: why.to_string(),
    })
}

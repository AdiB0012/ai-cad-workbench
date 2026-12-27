//! The assembly order slice: whether a key reaches every screw and every
//! part can be put in where it stands, and in which order (F-112, F-708;
//! architecture, "Putting the parts together").
//!
//! It comes after the collisions ([`crate::collisions`]) and the print
//! checks, and as they do it shows what the rebuild gate kept while the
//! second worker is asked for the rest. A finding is a warning: it never
//! blocks a commit (AD-17) and holds no part's lifecycle status.

use std::collections::{BTreeMap, BTreeSet};

use acw_tools::CommandPath;
use acw_tools::geometry::AssemblyOrder;
use serde::Serialize;

use crate::collisions::{places_of, stands};
use crate::workbench::Failure;

/// How far the look at the assembly has come.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderState {
    /// No part has a place, so there is nothing to put together.
    #[default]
    Nothing,
    /// The worker, a rebuild or the collisions are waited for.
    Checking,
    Checked,
}

/// Whether the assembly goes together, and how.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct AssemblyOrderView {
    pub state: OrderState,
    #[serde(flatten)]
    pub order: AssemblyOrder,
}

/// How the parts of the committed model go together, as far as the gate
/// knows. A part whose rebuild `failed` names is left out, and said to be.
pub fn view(path: &mut CommandPath, failed: &BTreeMap<String, Failure>) -> AssemblyOrderView {
    let stands = stands(path);
    if stands.is_empty() {
        return AssemblyOrderView::default();
    }
    let mut order = path.assembly_order(&left_out(failed));
    for part in std::mem::take(&mut order.left_out) {
        let why = failed.get(&part).map(|why| why.detail.as_str());
        let places = places_of(&stands, &part, why.unwrap_or_default());
        order.not_looked_at.extend(places);
    }
    let state = if order.waits {
        OrderState::Checking
    } else {
        OrderState::Checked
    };
    AssemblyOrderView { state, order }
}

/// The parts that no rebuild is waited for.
pub fn left_out(failed: &BTreeMap<String, Failure>) -> BTreeSet<String> {
    failed.keys().cloned().collect()
}

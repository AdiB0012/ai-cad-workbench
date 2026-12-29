//! The slice of what the parts meet on the way: where two of them run into
//! each other or come too near while a joint moves (F-113; architecture,
//! "Parts that meet on the way").
//!
//! It comes after the assembly order ([`crate::assembly_order`]), and as that
//! it shows what the rebuild gate kept while the second worker is asked for
//! the rest. A finding never blocks a commit (AD-17) and holds no part's
//! lifecycle status.

use std::collections::BTreeMap;

use acw_tools::CommandPath;
use acw_tools::geometry::OnTheWays;
use serde::Serialize;

use crate::assembly_order::left_out;
use crate::workbench::Failure;

/// How far the look at the joints has come.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WaysState {
    /// No joint moves a part.
    #[default]
    Nothing,
    /// The worker or a rebuild is waited for.
    Checking,
    Checked,
}

/// What the parts meet while the joints move.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct OnTheWayView {
    pub state: WaysState,
    #[serde(flatten)]
    pub found: OnTheWays,
}

/// What the parts of the committed model meet on the way, as far as the gate
/// knows. The collisions where they stand name a part whose rebuild `failed`.
pub fn view(path: &mut CommandPath, failed: &BTreeMap<String, Failure>) -> OnTheWayView {
    let found = path.on_the_way(&left_out(failed));
    let nothing = found.moving_count == 0 && found.not_compared.is_empty();
    let state = match (found.done(), nothing) {
        (false, _) => WaysState::Checking,
        (true, true) => WaysState::Nothing,
        (true, false) => WaysState::Checked,
    };
    OnTheWayView { state, found }
}

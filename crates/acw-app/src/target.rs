//! What a part or the project is made for, as the window shows it (F-800):
//! the "made for" line's pieces, which the window words in the user's
//! language (NF-19).
//!
//! Every value is the one `targets.lock` pins (AD-13), not the library's.

use acw_core::ProjectState;
use acw_print::{NozzleMaterial, Target};
use serde::Serialize;

/// The target a part or the project is made for.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MadeFor {
    /// The target's name in `targets.lock`.
    pub name: String,
    /// The part names this target itself. False for a part that follows
    /// the project's default, and for the default.
    pub own: bool,
    /// The target, or `None` when it cannot be used; `error` then says
    /// why.
    pub target: Option<TargetView>,
    pub error: Option<String>,
}

/// A target's choices, by id and by the name a person reads.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TargetView {
    pub printer: Choice,
    pub nozzle_mm: f64,
    pub nozzle_material: NozzleMaterial,
    pub plate: Choice,
    pub material: Choice,
    /// Whether the fit table was measured on the user's printer (F-501).
    pub calibrated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Choice {
    pub id: String,
    pub name: String,
}

impl TargetView {
    fn of(target: &Target) -> Self {
        let plate = target.printer.plate(&target.plate);
        Self {
            printer: Choice {
                id: target.printer.id.clone(),
                name: target.printer.name.clone(),
            },
            nozzle_mm: target.nozzle.diameter_mm,
            nozzle_material: target.nozzle.material,
            plate: Choice {
                id: target.plate.clone(),
                name: plate.map_or_else(|| target.plate.clone(), |p| p.name.clone()),
            },
            material: Choice {
                id: target.material.id.clone(),
                name: target.material.name.clone(),
            },
            calibrated: target.fit_table.is_calibrated(),
        }
    }
}

fn view(model: &ProjectState, name: &str, own: bool) -> MadeFor {
    let (target, error) = match acw_tools::target::pinned(model, name) {
        Ok(target) => (Some(TargetView::of(&target)), None),
        Err(err) => (None, Some(err.to_string())),
    };
    MadeFor {
        name: name.to_string(),
        own,
        target,
        error,
    }
}

/// The project's default target.
pub fn of_project(model: &ProjectState) -> Option<MadeFor> {
    Some(view(model, model.default_target()?, false))
}

/// The target `part` is made for: its own, or the project's default.
pub fn of_part(model: &ProjectState, part: &str) -> Option<MadeFor> {
    let own = model.own_target(part).is_some();
    Some(view(model, model.target_of(part)?, own))
}

/// A target that a waiting change alters (F-205).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TargetChange {
    /// The part, or `None` for the project's default.
    pub part: Option<String>,
    /// What it was made for; `None` when nothing.
    pub before: Option<MadeFor>,
    /// What it is made for after the change. The same choices as before
    /// mean that the target takes newer values.
    pub after: Option<MadeFor>,
}

/// What the change from `committed` to `staged` does to targets: the
/// project's default first, then each part that has its own target before
/// or after the change. A part that only follows the default is not
/// listed again.
pub fn changes(committed: &ProjectState, staged: &ProjectState) -> Vec<TargetChange> {
    // A target's name and the values it pins.
    let default = |m: &ProjectState| {
        let name = m.default_target()?;
        Some((name.to_string(), m.target(name).cloned()))
    };
    let own = |m: &ProjectState, part: &str| {
        let name = m.own_target(part)?;
        Some((name.to_string(), m.target(name).cloned()))
    };
    let mut changes = Vec::new();
    if default(committed) != default(staged) {
        changes.push(TargetChange {
            part: None,
            before: of_project(committed),
            after: of_project(staged),
        });
    }
    for part in staged.part_ids() {
        if own(committed, part) != own(staged, part) {
            changes.push(TargetChange {
                part: Some(part.to_string()),
                before: committed.part(part).and_then(|_| of_part(committed, part)),
                after: of_part(staged, part),
            });
        }
    }
    changes
}

//! What a part or the project is made for, as the window shows it (F-800):
//! the "made for" line's pieces, which the window words in the user's
//! language (NF-19), and the choices its target picker offers.
//!
//! Every value of a target is the one `targets.lock` pins (AD-13), not the
//! library's.

use std::collections::BTreeMap;

use acw_core::{ChangeSet, ProjectState};
use acw_print::{Catalog, NozzleMaterial, PrinterProfile, Selection, Target};
use acw_tools::tools::Call;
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
    /// The ids a target that cannot be used still names. The picker starts
    /// from them, as `set_target` does.
    pub kept: Option<Selection>,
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

impl Choice {
    fn new(id: &str, name: &str) -> Self {
        Self {
            id: id.to_string(),
            name: name.to_string(),
        }
    }
}

impl TargetView {
    pub(crate) fn of(target: &Target) -> Self {
        let plate = target.printer.plate(&target.plate);
        Self {
            printer: Choice::new(&target.printer.id, &target.printer.name),
            nozzle_mm: target.nozzle.diameter_mm,
            nozzle_material: target.nozzle.material,
            plate: Choice::new(&target.plate, plate.map_or(&target.plate, |p| &p.name)),
            material: Choice::new(&target.material.id, &target.material.name),
            calibrated: target.fit_table.is_calibrated(),
        }
    }
}

fn view(model: &ProjectState, name: &str, own: bool) -> MadeFor {
    let made = |target, error, kept| MadeFor {
        name: name.to_string(),
        own,
        target,
        error,
        kept,
    };
    match acw_tools::target::pinned(model, name) {
        Ok(target) => made(Some(TargetView::of(&target)), None, None),
        Err(err) => made(
            None,
            Some(err.to_string()),
            model.target(name).and_then(Selection::read),
        ),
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

/// What the project is made for as the first message of a turn says it: the
/// printer, the nozzle and the material, in the app's own words
/// ([`Target::in_app_words`]). `None` without a target that can be used.
pub fn of_project_in_app_words(model: &ProjectState) -> Option<String> {
    in_app_words(model, model.default_target()?)
}

/// What `part` is made for in the app's own words, when it has a target of
/// its own.
pub fn of_part_in_app_words(model: &ProjectState, part: &str) -> Option<String> {
    in_app_words(model, model.own_target(part)?)
}

fn in_app_words(model: &ProjectState, name: &str) -> Option<String> {
    let target = acw_tools::target::pinned(model, name).ok()?;
    Some(target.in_app_words())
}

/// What each part is made for, in the model's order; `None` for a part
/// without a target. Parts share targets, so each target is read once.
pub fn of_parts(model: &ProjectState) -> Vec<Option<MadeFor>> {
    let mut read: BTreeMap<&str, MadeFor> = BTreeMap::new();
    model
        .part_ids()
        .map(|part| {
            let name = model.target_of(part)?;
            let shared = read
                .entry(name)
                .or_insert_with(|| view(model, name, false))
                .clone();
            Some(MadeFor {
                own: model.own_target(part).is_some(),
                ..shared
            })
        })
        .collect()
}

/// What the target picker offers (F-800): the printers with the nozzles
/// and plates they take, and the materials. `set_target` takes the same.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct TargetChoices {
    pub printers: Vec<PrinterChoice>,
    pub materials: Vec<Choice>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PrinterChoice {
    pub id: String,
    pub name: String,
    pub nozzles: Vec<NozzleChoice>,
    pub plates: Vec<PlateChoice>,
}

/// A nozzle the printer takes.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NozzleChoice {
    pub diameter_mm: f64,
    pub material: NozzleMaterial,
    /// Ships with the printer.
    pub included: bool,
}

/// A plate the printer takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlateChoice {
    pub id: String,
    pub name: String,
    /// Ships with the printer.
    pub included: bool,
}

impl PrinterChoice {
    fn of(printer: &PrinterProfile) -> Self {
        Self {
            id: printer.id.clone(),
            name: printer.name.clone(),
            nozzles: printer
                .nozzles
                .iter()
                .map(|n| NozzleChoice {
                    diameter_mm: n.diameter_mm,
                    material: n.material,
                    included: n.included,
                })
                .collect(),
            plates: printer
                .plates
                .iter()
                .map(|p| PlateChoice {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    included: p.included,
                })
                .collect(),
        }
    }
}

impl TargetChoices {
    /// What `catalog` holds, and the printers and materials that only the
    /// project's own targets have: `set_target` takes those too.
    pub fn of(catalog: &Catalog, model: &ProjectState) -> Self {
        let mut choices = Self {
            printers: catalog.printers().iter().map(PrinterChoice::of).collect(),
            materials: catalog
                .materials()
                .iter()
                .map(|m| Choice::new(&m.id, &m.name))
                .collect(),
        };
        let pinned = model
            .targets()
            .filter_map(|(name, value)| Target::read(name, value).ok());
        for target in pinned {
            if !choices.printers.iter().any(|p| p.id == target.printer.id) {
                choices.printers.push(PrinterChoice::of(&target.printer));
            }
            if !choices.materials.iter().any(|m| m.id == target.material.id) {
                let material = &target.material;
                choices
                    .materials
                    .push(Choice::new(&material.id, &material.name));
            }
        }
        choices
    }
}

/// A target that a waiting change alters (F-205), or a call that waits for
/// the user's click would (F-209).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TargetChange {
    /// The part, or `None` for the project's default.
    pub part: Option<String>,
    /// What it was made for; `None` when nothing.
    pub before: Option<MadeFor>,
    /// What it is made for after the change. The same choices as before
    /// mean that the target takes newer values.
    pub after: Option<MadeFor>,
    /// Whether nobody prints the part any more, since it is bought (F-404),
    /// or somebody does again. `None` when the change does not say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bought: Option<bool>,
}

/// What the change from `committed` to `staged` does to targets: the
/// project's default first, then each part that has its own target before
/// or after the change, or that is bought from now on or printed again. A
/// part that only follows the default is not listed again.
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
            bought: None,
        });
    }
    for part in staged.part_ids() {
        let bought = staged.is_bought(part);
        let said = (committed.is_bought(part) != bought).then_some(bought);
        if said.is_some() || own(committed, part) != own(staged, part) {
            changes.push(TargetChange {
                part: Some(part.to_string()),
                before: committed.part(part).and_then(|_| of_part(committed, part)),
                after: of_part(staged, part),
                bought: said,
            });
        }
    }
    changes
}

/// What `call` would do to targets on `model`, the one it runs on once the
/// user allows it (F-209). Nothing is changed or rebuilt here. Empty for a
/// call of another tool than `set_target` and `apply_calibration`, and for
/// one the tool refuses.
pub fn changes_by(call: &Call, model: &ProjectState, catalog: &Catalog) -> Vec<TargetChange> {
    let answer = match call {
        Call::SetTarget(input) => acw_tools::target::set_target(input, model, catalog),
        Call::ApplyCalibration(input) => {
            acw_tools::calibration::apply_calibration(input, model, catalog)
        }
        _ => return Vec::new(),
    };
    let after = || {
        let change: ChangeSet = serde_json::from_value(answer.ok()?.change?).ok()?;
        let mut after = model.clone();
        after.apply(&change).ok()?;
        Some(after)
    };
    after().map_or_else(Vec::new, |after| changes(model, &after))
}

#[cfg(test)]
mod tests {
    use acw_core::ChangeSet;
    use serde_json::{Value, json};

    use super::*;

    fn pinned(catalog: &Catalog) -> Value {
        let selection = catalog.default_selection("bambu-lab-p1s").unwrap();
        serde_json::to_value(catalog.resolve(&selection).unwrap()).unwrap()
    }

    /// F-800: a target that breaks a rule shows why on every part made for
    /// it, and the picker still has the library's choices.
    #[test]
    fn a_damaged_target_says_why_on_each_part_and_adds_no_choice() {
        let catalog = Catalog::builtin().unwrap();
        let mut broken = pinned(&catalog);
        broken["plate"] = json!("glass");
        let mut model = ProjectState::default();
        model
            .apply(
                &ChangeSet::default()
                    .set_target("good", pinned(&catalog))
                    .set_target("mine", broken)
                    .set_default_target(Some("good"))
                    .set_part("lid", json!({ "part": "lid", "features": [] }))
                    .set_part(
                        "base",
                        json!({ "part": "base", "target": "mine", "features": [] }),
                    ),
            )
            .unwrap();
        let shown: BTreeMap<_, _> = model.part_ids().zip(of_parts(&model)).collect();
        let base = shown["base"].as_ref().unwrap();
        assert!(base.own && base.target.is_none());
        assert!(base.error.as_ref().unwrap().contains("glass"), "{base:?}");
        let kept = base.kept.as_ref().unwrap();
        assert_eq!(
            (kept.printer.as_str(), kept.material.as_str()),
            ("bambu-lab-p1s", "pla")
        );
        assert_eq!(shown["lid"], of_project(&model));
        assert_eq!(shown["lid"].as_ref().unwrap().kept, None);
        assert_eq!(shown["base"], of_part(&model, "base"));
        assert_eq!(
            TargetChoices::of(&catalog, &model),
            TargetChoices::of(&catalog, &ProjectState::default())
        );
    }

    /// Without a target anywhere, a part shows none (`NO_TARGET`).
    #[test]
    fn a_project_without_a_target_shows_none() {
        let mut model = ProjectState::default();
        model
            .apply(&ChangeSet::default().set_part("lid", json!({ "part": "lid", "features": [] })))
            .unwrap();
        assert_eq!(of_project(&model), None);
        assert_eq!(of_parts(&model), [None]);
    }
}

//! `suggest_material@1`: the library's filaments, ranked for what a part has
//! to stand (F-502; Appendix A, 2.41). The rules engine ranks them
//! ([`acw_rules::filament`]); this module says which materials and which
//! machine it looks at.
//!
//! Only the library's materials count. One that only the project's own
//! targets hold, as after a move to another machine, has its name from a
//! file anyone can edit (NF-12), and `set_target` keeps it all the same.

use acw_core::ProjectState;
use acw_print::{Catalog, NozzleMaterial, Selection, SelectionChange, Target};
use acw_rules::filament::{FilamentRules, Machine};

use crate::envelope::Outcome;
use crate::error::ToolError;
use crate::target::{imported_printer, refused};
use crate::tools::suggest_material::{
    SuggestMaterialInput, SuggestedMaterials, SuitedMaterial, UnprintableMaterial,
};

/// `suggest_material@1`, from the materials `catalog` holds now.
pub fn suggest(
    input: &SuggestMaterialInput,
    model: &ProjectState,
    catalog: &Catalog,
) -> Result<Outcome, ToolError> {
    let wanted = input
        .wanted()
        .map_err(|problem| ToolError::invalid(problem.field, problem.message))?;
    let rules = FilamentRules::builtin().map_err(|e| ToolError::denied(e.to_string()))?;
    let ranking = rules.rank(
        catalog.materials(),
        &wanted,
        &machine(input, model, catalog)?,
    );
    let materials = ranking
        .suited
        .iter()
        .enumerate()
        .map(|(i, suited)| SuitedMaterial {
            material: suited.material.id.clone(),
            name: suited.material.name.clone(),
            recommended: i == 0 && suited.suits(),
            reasons: suited.reasons.iter().map(Into::into).collect(),
            flexes: suited.flexes,
            care: suited.care.iter().map(|c| (*c).into()).collect(),
        })
        .collect();
    let left_out = ranking
        .left_out
        .iter()
        .map(|out| UnprintableMaterial {
            material: out.material.id.clone(),
            name: out.material.name.clone(),
            why: out.why.iter().map(|w| (*w).into()).collect(),
            least_nozzle_mm: out.least_nozzle_mm,
        })
        .collect();
    Ok(Outcome::measured(&SuggestedMaterials {
        materials,
        left_out,
    }))
}

/// What decides which filaments print: the printer and the nozzle the part
/// is made for, or those the call names. Nothing is known without either,
/// and then nothing is left out.
fn machine(
    input: &SuggestMaterialInput,
    model: &ProjectState,
    catalog: &Catalog,
) -> Result<Machine, ToolError> {
    let name = match input.part.as_ref().map(|p| p.as_str()) {
        Some(part) if model.part(part).is_none() => {
            return Err(ToolError::invalid(
                "part",
                format!("there is no part {part:?}"),
            ));
        }
        Some(part) => model.target_of(part),
        None => model.default_target(),
    };
    let current = name.and_then(|name| Selection::read(model.target(name)?));
    // The project may be made for a printer this library lacks.
    let pinned = model
        .targets()
        .filter_map(|(name, value)| Target::read(name, value).ok());
    let known = catalog.with_pinned(pinned);
    let Some(id) = input
        .printer
        .as_deref()
        .or(current.as_ref().map(|c| c.printer.as_str()))
    else {
        return Ok(Machine::default());
    };
    let printer = known.printer(id);
    let change = SelectionChange {
        printer: Some(id.to_string()),
        nozzle_mm: input.nozzle_mm,
        nozzle_material: input.nozzle_material.map(Into::into),
        // Neither decides what prints, so the call has no field for them.
        plate: printer.and_then(|p| Some(p.included_plate()?.id.clone())),
        material: catalog.materials().first().map(|m| m.id.clone()),
    };
    // A refusal quotes the printer's name (NF-12).
    let quotes = printer.is_some_and(|p| p.imported.is_some())
        || name.is_some_and(|name| imported_printer(model, name));
    let chosen = known.select(current.as_ref(), &change).map_err(|err| {
        let err = refused(err);
        if quotes {
            err.quoting_outside_text()
        } else {
            err
        }
    })?;
    Ok(Machine {
        nozzle_mm: Some(chosen.nozzle.diameter_mm),
        hard_nozzle: is_hard(chosen.nozzle.material),
        closed_chamber: printer.and_then(|p| Some(p.enclosure.as_ref()?.enclosed)),
    })
}

/// What decides which filaments print on what `target` is made for.
pub(crate) fn machine_of(target: &Target) -> Machine {
    Machine {
        nozzle_mm: Some(target.nozzle.diameter_mm),
        hard_nozzle: is_hard(target.nozzle.material),
        closed_chamber: target.printer.enclosure.as_ref().map(|e| e.enclosed),
    }
}

/// Whether abrasive filaments leave a nozzle of this material as it is.
fn is_hard(material: NozzleMaterial) -> Option<bool> {
    match material {
        NozzleMaterial::HardenedSteel | NozzleMaterial::TungstenCarbide => Some(true),
        NozzleMaterial::StainlessSteel | NozzleMaterial::Brass => Some(false),
        NozzleMaterial::Unknown => None,
    }
}

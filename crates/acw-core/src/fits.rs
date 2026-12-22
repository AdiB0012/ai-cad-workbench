//! The fit table a part's holes by kind, pin holes, dovetail slots and
//! snap-fit catches take their numbers from (F-503, AD-13), and what each
//! one took. A snap fit's arm takes the strength of the target's material,
//! which the table comes with.
//!
//! A part builds with its manufacturing target: its own, or the project's
//! default (F-800). `targets.lock` pins the target's fit table, values
//! included, so the same files build the same holes on any machine. The
//! core reads it from there each time it makes a part's rebuild request,
//! and the rules engine turns a kind and a size into numbers
//! ([`acw_rules::hole`]). The worker receives only those numbers (AD-04).
//!
//! `targets.lock` is part of the project, and anyone may have edited it.
//! A table is used only when it keeps its rules and belongs to the
//! target's printer and material: the printer's id, or the built-in printer
//! an imported one names in `fit_printer`, and the material's fit key
//! (F-501), as `acw-print` checks a target. Otherwise a hole by kind is
//! refused, naming the reason. The printer profile's other rules are
//! checked where targets are set and summarised (`acw-print`): they decide
//! no hole size.

use acw_rules::Material;
use acw_rules::fit::FitTable;
use acw_rules::hole::{FitValue, HoleSize};
use acw_rules::joint::{DovetailSize, PinSize};
use acw_rules::snap::CatchSize;
use serde::Deserialize as _;
use serde_json::Value;

use crate::state::ProjectState;

/// Where a part's holes by kind take their numbers from.
#[derive(Debug, Clone, PartialEq)]
pub enum Fits {
    /// The fit table of the part's target, by the target's name in
    /// `targets.lock`, with the target's material, whose strength a snap
    /// fit's arm takes.
    Table {
        target: String,
        table: FitTable,
        material: Box<Material>,
    },
    /// Why the part has no fit table to use, as the end of a sentence:
    /// such as "part \"plate\" has no manufacturing target".
    Missing(String),
}

impl Fits {
    /// The fit table of the target part `id` of `state` is made for.
    pub fn of_part(state: &ProjectState, id: &str) -> Self {
        let Some(name) = state.target_of(id) else {
            return Self::Missing(format!(
                "part {id:?} has no manufacturing target, and the project has no default; \
                 set_target gives it one"
            ));
        };
        let Some(value) = state.target(name) else {
            return Self::Missing(format!(
                "part {id:?} is made for target {name:?}, which targets.lock does not hold; \
                 set_target sets it again"
            ));
        };
        match read_table(value) {
            Ok((table, material)) => Self::Table {
                target: name.to_string(),
                table,
                material: Box::new(material),
            },
            Err(reason) => Self::Missing(format!(
                "target {name:?} in targets.lock breaks a rule ({reason}); set_target sets it again"
            )),
        }
    }
}

/// The fit table a target pins, when it keeps its rules and is the table
/// of the target's printer and material, with that material.
fn read_table(target: &Value) -> Result<(FitTable, Material), String> {
    let table = target
        .get("fit_table")
        .ok_or_else(|| "it has no fit_table".to_string())
        .and_then(|t| FitTable::deserialize(t).map_err(|e| format!("its fit table: {e}")))?;
    table.validate().map_err(|e| e.to_string())?;
    let printer = target.get("printer");
    let text = |key: &str| printer.and_then(|p| p.get(key)).and_then(Value::as_str);
    let id = text("id").ok_or_else(|| "its printer has no id".to_string())?;
    // An imported printer builds with the tables of the built-in one it
    // names; a calibration belongs to its own id.
    if table.printer != id && Some(table.printer.as_str()) != text("fit_printer") {
        return Err(format!(
            "its fit table is for printer {}, and its printer is {id}",
            table.printer
        ));
    }
    let material = target
        .get("material")
        .ok_or_else(|| "it has no material".to_string())
        .and_then(|m| Material::deserialize(m).map_err(|e| format!("its material: {e}")))?;
    material.validate_edited().map_err(|e| e.to_string())?;
    if table.material != material.fit_key() {
        return Err(format!(
            "its fit table is for {}, and its material builds with the tables of {}",
            table.material,
            material.fit_key()
        ));
    }
    Ok((table, material))
}

/// A hole by kind, a pin's hole or a dovetail's slot whose numbers came
/// from a fit table: what a flag on default fits (F-501), a re-check after a target change (F-805) and a fit
/// correction (F-904) read.
#[derive(Debug, Clone, PartialEq)]
pub struct FitUse {
    /// The feature's id: a hole by kind, or a joint's hole or slot.
    pub feature: String,
    /// The target whose table it used, by its name in `targets.lock`.
    pub target: String,
    /// Where the numbers came from, such as `default:bambu-lab-p1s/pla`.
    pub fit_source: String,
    /// Whether the table was measured on the user's printer. A hole on a
    /// default table is flagged (F-501).
    pub calibrated: bool,
    /// The numbers, and the values of the table they used.
    pub size: FitSize,
}

/// The numbers a feature took from a fit table (F-503).
#[derive(Debug, Clone, PartialEq)]
pub enum FitSize {
    /// A hole by kind: its kind, its standard part and its numbers.
    Hole(HoleSize),
    /// A pin's or an alignment pin's hole.
    Pin(PinSize),
    /// A dovetail's slot.
    Dovetail(DovetailSize),
    /// A snap fit's catch.
    SnapCatch(CatchSize),
}

impl FitSize {
    /// The values of the fit table the numbers used.
    pub fn uses(&self) -> &[FitValue] {
        match self {
            Self::Hole(size) => &size.uses,
            Self::Pin(size) => &size.uses,
            Self::Dovetail(size) => &size.uses,
            Self::SnapCatch(size) => &size.uses,
        }
    }
}

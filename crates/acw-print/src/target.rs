//! Manufacturing targets (F-800, D-12): the printer, nozzle, plate,
//! material and fit table a part is made for.
//!
//! A project's targets live in `targets.lock`. Each holds the values it
//! builds with: the whole printer profile, the whole material and the fit
//! table, so the same folder builds the same parts on any machine and print
//! records stay traceable (AD-13). A project names one target as its
//! default in `project.toml`, and a part may name its own in its feature
//! graph (Appendix B, section 2).
//!
//! - A [`Selection`] is what the user picks: a printer, one of its nozzles,
//!   one of its plates and a material, each by id.
//! - The [`Catalog`] is what the app can pin from: the printer profiles,
//!   the materials and the calibrated fit tables of the library, with the
//!   built-in data. [`Catalog::select`] turns a change of some choices into
//!   a whole selection, and [`Catalog::resolve`] pins its values as a
//!   [`Target`].
//! - [`Target::read`] reads a pinned target back from `targets.lock` and
//!   checks it.
//!
//! A target is named after its selection ([`target_name`]), so two parts
//! with the same choices share one entry in `targets.lock`.

use serde::{Deserialize, Serialize};

use acw_rules::Material;
use acw_rules::component::Component;
use acw_rules::fit::{self, FitTable};
use acw_rules::hole::FitValue;

use crate::error::Error;
use crate::profile::{self, NozzleMaterial, PrinterProfile};

/// A nozzle of a printer, by its diameter and what it is made of.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NozzleChoice {
    pub diameter_mm: f64,
    pub material: NozzleMaterial,
}

/// How a print reaches the printer (spec section 4.8). R1 has the file
/// handoff alone; Bambu Connect (R2) and the direct LAN connection (R3)
/// add their own values.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Connection {
    /// The project's 3MF opens in the slicer, and the user prints from
    /// there.
    #[default]
    FileHandoff,
}

/// What a target is made of, each by id: a printer, one of its nozzles,
/// one of its plates and a material.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub printer: String,
    pub nozzle: NozzleChoice,
    pub plate: String,
    pub material: String,
}

impl Selection {
    /// The choices in an entry of `targets.lock`, by their ids alone. An
    /// entry with a damaged value elsewhere still says what it was made
    /// of, so setting it again keeps the choices the user made.
    pub fn read(value: &serde_json::Value) -> Option<Self> {
        let text = |v: &serde_json::Value| v.as_str().map(str::to_string);
        Some(Self {
            printer: text(value.get("printer")?.get("id")?)?,
            nozzle: NozzleChoice::deserialize(value.get("nozzle")?).ok()?,
            plate: text(value.get("plate")?)?,
            material: text(value.get("material")?.get("id")?)?,
        })
    }
}

/// Some choices of a selection to change; the others keep their value.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SelectionChange {
    pub printer: Option<String>,
    pub nozzle_mm: Option<f64>,
    pub nozzle_material: Option<NozzleMaterial>,
    pub plate: Option<String>,
    pub material: Option<String>,
}

/// A manufacturing target with every value it builds with (D-12, AD-13).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    /// The whole printer profile, as it was when the target was set.
    pub printer: PrinterProfile,
    /// One of the printer's nozzles.
    pub nozzle: NozzleChoice,
    /// The id of one of the printer's plates.
    pub plate: String,
    /// The whole material, as it was when the target was set.
    pub material: Material,
    /// The fit table for the printer and the material, default or
    /// calibrated (F-501).
    pub fit_table: FitTable,
    #[serde(default)]
    pub connection: Connection,
}

impl Target {
    /// The target `targets.lock` holds under `name`, read and checked. The
    /// file is part of the project, so anyone may have edited it by hand: a
    /// target that breaks a rule is refused, never used.
    pub fn read(name: &str, value: &serde_json::Value) -> Result<Self, Error> {
        let mut value = value.clone();
        if let Some(printer) = value.get_mut("printer") {
            profile::migrate(printer);
        }
        let mut target = Self::deserialize(value).map_err(|e| Error::Target {
            target: name.to_string(),
            message: format!("does not read: {e}"),
        })?;
        target.printer.clean_imported_labels();
        target.validate(name)?;
        Ok(target)
    }

    /// What the target is made of.
    pub fn selection(&self) -> Selection {
        Selection {
            printer: self.printer.id.clone(),
            nozzle: self.nozzle,
            plate: self.plate.clone(),
            material: self.material.id.clone(),
        }
    }

    /// The slicer's default print settings for the target's nozzle, as the
    /// pinned printer profile holds them. `None` for a printer without
    /// them, such as an imported one, and for a target pinned before
    /// profiles had them, until `set_target` takes the library's values
    /// again.
    pub fn print_defaults(&self) -> Option<&crate::profile::PrintDefaults> {
        self.printer.print_defaults(self.nozzle.diameter_mm)
    }

    /// The name the project's files know the target by.
    pub fn name(&self) -> String {
        target_name(&self.selection())
    }

    /// The "made for" line, in English, as a tool reports it: for example
    /// `Bambu Lab P1S · 0.4 mm nozzle · PETG · Bambu Textured PEI Plate`.
    /// The window writes its own line in the user's language (NF-19).
    pub fn made_for(&self) -> String {
        let nozzle = self.nozzle_line();
        let plate = self
            .printer
            .plate(&self.plate)
            .map_or(self.plate.as_str(), |p| p.name.as_str());
        format!(
            "{} · {nozzle} · {} · {plate}",
            self.printer.name, self.material.name
        )
    }

    /// The printer, the nozzle and the material in the app's own words, such
    /// as `Bambu Lab P1S, 0.4 mm nozzle, PLA`. The names are the ones the app
    /// ships for the two ids. A printer or material of the user's own goes
    /// without its name: `targets.lock` is a file anyone can edit, and an
    /// imported printer has its name from a slicer's file (NF-12).
    pub fn in_app_words(&self) -> String {
        let shipped = |id: &str| Some(crate::builtin_profile(id).ok()??.name);
        let printer = match &self.printer.imported {
            Some(_) => "a printer imported from the user's slicer".to_string(),
            None => {
                shipped(&self.printer.id).unwrap_or_else(|| "a printer of the user's own".into())
            }
        };
        let shipped = |id: &str| Some(acw_rules::builtin_material(id).ok()??.name);
        let material = shipped(&self.material.id).unwrap_or_else(|| {
            let based_on = self.material.fit_material.as_deref().and_then(shipped);
            based_on.map_or_else(
                || "a material of the user's own".into(),
                |name| format!("a material of the user's own, based on {name}"),
            )
        });
        format!("{printer}, {}, {material}", self.nozzle_line())
    }

    /// The nozzle by its diameter, and by its material where that is known
    /// and not the usual stainless steel. An unknown one is not guessed.
    fn nozzle_line(&self) -> String {
        match self.nozzle.material {
            NozzleMaterial::StainlessSteel => format!("{} mm nozzle", self.nozzle.diameter_mm),
            _ => nozzle_label(self.nozzle),
        }
    }

    /// Check a target read back from `targets.lock`:
    ///
    /// - the printer profile keeps its rules, and the nozzle and the plate
    ///   are the printer's;
    /// - the material keeps its rules; values the user entered may cite
    ///   nothing, as in the library;
    /// - the fit table keeps its rules, and is the printer's table for the
    ///   material, found by the material's fit key (F-501).
    ///
    /// `name` names the target in errors.
    pub fn validate(&self, name: &str) -> Result<(), Error> {
        let invalid = |message: String| Error::Target {
            target: name.to_string(),
            message,
        };
        self.printer
            .validate()
            .map_err(|e| invalid(e.to_string()))?;
        if self
            .printer
            .nozzle(self.nozzle.diameter_mm, self.nozzle.material)
            .is_none()
        {
            return Err(invalid(format!(
                "{} takes no {}",
                self.printer.name,
                nozzle_label(self.nozzle)
            )));
        }
        if self.printer.plate(&self.plate).is_none() {
            return Err(invalid(format!(
                "{} takes no plate {:?}",
                self.printer.name, self.plate
            )));
        }
        self.material
            .validate_edited()
            .map_err(|e| invalid(e.to_string()))?;
        self.fit_table
            .validate()
            .map_err(|e| invalid(e.to_string()))?;
        let table = &self.fit_table;
        let printers = [self.printer.id.as_str(), self.printer.fit_key()];
        if !printers.contains(&table.printer.as_str()) || table.material != self.material.fit_key()
        {
            return Err(invalid(format!(
                "the fit table is that of {} {}, not of {} {}",
                table.printer,
                table.material,
                self.printer.id,
                self.material.fit_key()
            )));
        }
        Ok(())
    }
}

/// The name of the target a selection makes: its ids joined by `_`, in
/// the form of an id (Appendix B, section 3), such as
/// `bambu_lab_p1s_0_4_stainless_steel_textured_pei_petg`. The same
/// choices always give the same name.
pub fn target_name(selection: &Selection) -> String {
    let diameter = selection.nozzle.diameter_mm.to_string().replace('.', "_");
    let name = format!(
        "{}_{diameter}_{}_{}_{}",
        selection.printer,
        nozzle_material_id(selection.nozzle.material),
        selection.plate,
        selection.material
    )
    .replace('-', "_");
    if name.starts_with(|c: char| c.is_ascii_lowercase()) {
        name
    } else {
        format!("target_{name}")
    }
}

fn nozzle_material_id(material: NozzleMaterial) -> &'static str {
    match material {
        NozzleMaterial::StainlessSteel => "stainless_steel",
        NozzleMaterial::HardenedSteel => "hardened_steel",
        NozzleMaterial::Brass => "brass",
        NozzleMaterial::TungstenCarbide => "tungsten_carbide",
        NozzleMaterial::Unknown => "unknown",
    }
}

fn nozzle_label(nozzle: NozzleChoice) -> String {
    let material = match nozzle.material {
        NozzleMaterial::StainlessSteel => "stainless steel ",
        NozzleMaterial::HardenedSteel => "hardened steel ",
        NozzleMaterial::Brass => "brass ",
        NozzleMaterial::TungstenCarbide => "tungsten carbide ",
        NozzleMaterial::Unknown => "",
    };
    format!("{} mm {material}nozzle", nozzle.diameter_mm)
}

/// What the app can pin into a target: printer profiles, materials and
/// the fit tables the user calibrated, as the library holds them, with the
/// built-in data.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Catalog {
    printers: Vec<PrinterProfile>,
    materials: Vec<Material>,
    calibrated: Vec<FitTable>,
    components: Vec<Component>,
}

impl Catalog {
    /// A catalog of these printers, materials and calibrated fit tables.
    pub fn new(
        printers: Vec<PrinterProfile>,
        materials: Vec<Material>,
        calibrated: Vec<FitTable>,
    ) -> Self {
        Self {
            printers,
            materials,
            calibrated,
            components: Vec::new(),
        }
    }

    /// This catalog with the bought components a project can be built around
    /// (F-400), in the order of the library.
    pub fn with_components(self, components: Vec<Component>) -> Self {
        Self { components, ..self }
    }

    /// The built-in printers, materials and components, with no calibration:
    /// what the app pins from before the library opens. An error means
    /// broken built-in data, which the tests rule out.
    pub fn builtin() -> Result<Self, Error> {
        Ok(Self::new(
            crate::builtin()?,
            acw_rules::builtin().map_err(Error::Rules)?,
            Vec::new(),
        )
        .with_components(acw_rules::component::builtin().map_err(Error::Rules)?))
    }

    /// This catalog with the printers and materials that `targets` pin and
    /// it lacks, such as a material another machine's library added. The
    /// catalog's own values come first.
    pub fn with_pinned(&self, targets: impl IntoIterator<Item = Target>) -> Self {
        let mut all = self.clone();
        for target in targets {
            if all.printer(&target.printer.id).is_none() {
                all.printers.push(target.printer);
            }
            if all.material(&target.material.id).is_none() {
                all.materials.push(target.material);
            }
        }
        all
    }

    pub fn printers(&self) -> &[PrinterProfile] {
        &self.printers
    }

    pub fn materials(&self) -> &[Material] {
        &self.materials
    }

    pub fn components(&self) -> &[Component] {
        &self.components
    }

    pub fn printer(&self, id: &str) -> Option<&PrinterProfile> {
        self.printers.iter().find(|p| p.id == id)
    }

    pub fn material(&self, id: &str) -> Option<&Material> {
        self.materials.iter().find(|m| m.id == id)
    }

    /// The fit table a part on this printer and material builds with: the
    /// user's calibration where there is one, otherwise the default table.
    /// Both are found by the material's fit key, so a material the user
    /// added takes the tables of the built-in material it was copied from
    /// (owner decision on ACW-54). The default table is found by the
    /// printer's fit key: an imported printer has none of its own (F-500).
    /// `None` when there is neither.
    pub fn fit_table(
        &self,
        printer: &PrinterProfile,
        material: &Material,
    ) -> Result<Option<FitTable>, Error> {
        let key = material.fit_key();
        if let Some(table) = self
            .calibrated
            .iter()
            .find(|t| t.printer == printer.id && t.material == key)
        {
            return Ok(Some(table.clone()));
        }
        fit::default_table(printer.fit_key(), key).map_err(Error::Rules)
    }

    /// The calibration `target` can move to (F-501, AD-13): the user's
    /// calibrated table for its printer and material, found as
    /// [`Catalog::fit_table`] finds it, where it differs from the table the
    /// target pins. `None` while there is no calibration for them, or the
    /// target pins it already. A default table is never one to move to. Nor
    /// is one that lacks a value the pinned table knows from the user's
    /// printer ([`FitTable::knows`]), such as a calibration without the steel
    /// pin or a default corrected from a print for a target on a full
    /// calibration: a project never gives up a value that was measured.
    ///
    /// A table holds no date, so nothing here says which of two
    /// calibrations was measured later: a project from another computer
    /// may pin the later one.
    pub fn other_calibration(&self, target: &Target) -> Option<&FitTable> {
        self.calibration_for(target)
            .filter(|t| **t != target.fit_table)
            .filter(|t| {
                let pinned = &target.fit_table;
                FitValue::ALL
                    .into_iter()
                    .all(|value| t.knows(value) || !pinned.knows(value))
            })
    }

    /// The fit table the user keeps for `target`'s printer and material: a
    /// calibration, or a default table corrected from their prints (F-501,
    /// F-904).
    pub fn calibration_for(&self, target: &Target) -> Option<&FitTable> {
        let key = target.material.fit_key();
        self.calibrated
            .iter()
            .find(|t| t.printer == target.printer.id && t.material == key)
    }

    /// The selection `change` makes of `current`: each choice it names
    /// replaces the current one, and the others stay where the printer
    /// still takes them (F-800).
    ///
    /// - The printer and the material come from the change or the current
    ///   selection; without either, the change must name them.
    /// - The nozzle keeps its diameter unless the change names one. Of
    ///   the printer's nozzles of that diameter, it keeps the material the
    ///   change names, or the current one; otherwise the only one, or the
    ///   one that ships with the printer. Two others and no choice are
    ///   refused, naming both.
    /// - The plate is the change's, or the current one.
    /// - Without a current selection, a nozzle and a plate the change does
    ///   not name are the ones that ship with the printer.
    ///
    /// An error names the field of the choice that does not fit.
    pub fn select(
        &self,
        current: Option<&Selection>,
        change: &SelectionChange,
    ) -> Result<Selection, Error> {
        let choice = |field: &str, message: String| Error::Choice {
            field: field.to_string(),
            message,
        };
        let printer_id = change
            .printer
            .as_deref()
            .or(current.map(|c| c.printer.as_str()))
            .ok_or_else(|| {
                choice(
                    "printer",
                    "name a printer: there is no target to start from".into(),
                )
            })?;
        let printer = self.printer(printer_id).ok_or_else(|| {
            choice(
                "printer",
                format!(
                    "there is no printer {printer_id:?}; the printers are {}",
                    self.printer_list()
                ),
            )
        })?;
        // Where a choice that the printer does not take came from: the
        // change's own field, or the printer it moved to.
        let blame = |field: &'static str, named: bool| if named { field } else { "printer" };

        let nozzle = match (change.nozzle_mm, current) {
            (None, None) => {
                let included = printer
                    .included_nozzle()
                    .ok_or_else(|| choice("printer", format!("{} has no nozzle", printer.name)))?;
                let material = change.nozzle_material.unwrap_or(included.material);
                let nozzle = NozzleChoice {
                    diameter_mm: included.diameter_mm,
                    material,
                };
                self.nozzle_of(printer, nozzle.diameter_mm, Some(material), None)
                    .map_err(|m| choice("nozzle_material", m))?;
                nozzle
            }
            (diameter, current) => {
                let named = diameter.is_some();
                let diameter_mm = diameter
                    .or(current.map(|c| c.nozzle.diameter_mm))
                    .unwrap_or_default();
                let kept = current.map(|c| c.nozzle.material);
                let material = self
                    .nozzle_of(printer, diameter_mm, change.nozzle_material, kept)
                    .map_err(|m| {
                        let field = if change.nozzle_material.is_some() {
                            "nozzle_material"
                        } else {
                            blame("nozzle_mm", named)
                        };
                        choice(field, m)
                    })?;
                NozzleChoice {
                    diameter_mm,
                    material,
                }
            }
        };

        let plate = match (change.plate.as_deref(), current) {
            (Some(plate), _) => plate.to_string(),
            (None, Some(current)) => current.plate.clone(),
            (None, None) => printer
                .included_plate()
                .map(|p| p.id.clone())
                .ok_or_else(|| choice("printer", format!("{} has no plate", printer.name)))?,
        };
        if printer.plate(&plate).is_none() {
            return Err(choice(
                blame("plate", change.plate.is_some()),
                format!(
                    "{} takes no plate {plate:?}; its plates are {}",
                    printer.name,
                    list(printer.plates.iter().map(|p| p.id.as_str()))
                ),
            ));
        }

        let material_id = change
            .material
            .as_deref()
            .or(current.map(|c| c.material.as_str()))
            .ok_or_else(|| {
                choice(
                    "material",
                    "name a material: there is no target to start from".into(),
                )
            })?;
        if self.material(material_id).is_none() {
            return Err(choice(
                "material",
                format!(
                    "there is no material {material_id:?}; the materials are {}",
                    list(self.materials.iter().map(|m| m.id.as_str()))
                ),
            ));
        }

        Ok(Selection {
            printer: printer.id.clone(),
            nozzle,
            plate,
            material: material_id.to_string(),
        })
    }

    /// The nozzle material of the printer's nozzle of this diameter: the
    /// one `named`, else `kept` where the printer has it, else the only
    /// one, else the one that ships with the printer.
    fn nozzle_of(
        &self,
        printer: &PrinterProfile,
        diameter_mm: f64,
        named: Option<NozzleMaterial>,
        kept: Option<NozzleMaterial>,
    ) -> Result<NozzleMaterial, String> {
        let fits: Vec<_> = printer
            .nozzles
            .iter()
            .filter(|n| n.diameter_mm == diameter_mm)
            .collect();
        let takes = || {
            list(
                printer
                    .nozzles
                    .iter()
                    .map(|n| {
                        nozzle_label(NozzleChoice {
                            diameter_mm: n.diameter_mm,
                            material: n.material,
                        })
                    })
                    .collect::<Vec<_>>()
                    .iter()
                    .map(String::as_str),
            )
        };
        if fits.is_empty() {
            return Err(format!(
                "{} takes no {diameter_mm} mm nozzle; it takes {}",
                printer.name,
                takes()
            ));
        }
        if let Some(named) = named {
            return fits
                .iter()
                .find(|n| n.material == named)
                .map(|n| n.material)
                .ok_or_else(|| {
                    format!(
                        "{} takes no {}; it takes {}",
                        printer.name,
                        nozzle_label(NozzleChoice {
                            diameter_mm,
                            material: named,
                        }),
                        takes()
                    )
                });
        }
        if let Some(kept) = kept
            && fits.iter().any(|n| n.material == kept)
        {
            return Ok(kept);
        }
        if let [only] = fits.as_slice() {
            return Ok(only.material);
        }
        if let Some(included) = fits.iter().find(|n| n.included) {
            return Ok(included.material);
        }
        Err(format!(
            "{} takes {} nozzles of {diameter_mm} mm: name the nozzle_material, {}",
            printer.name,
            fits.len(),
            list(fits.iter().map(|n| nozzle_material_id(n.material)))
        ))
    }

    /// Pin a selection's values as a target: the printer profile, the
    /// material and the fit table, as the catalog holds them now (AD-13).
    /// An error names the field of the choice that does not fit.
    pub fn resolve(&self, selection: &Selection) -> Result<Target, Error> {
        let choice = |field: &str, message: String| Error::Choice {
            field: field.to_string(),
            message,
        };
        let printer = self.printer(&selection.printer).ok_or_else(|| {
            choice(
                "printer",
                format!("there is no printer {:?}", selection.printer),
            )
        })?;
        let material = self.material(&selection.material).ok_or_else(|| {
            choice(
                "material",
                format!("there is no material {:?}", selection.material),
            )
        })?;
        let fit_table = self.fit_table(printer, material)?.ok_or_else(|| {
            choice(
                "material",
                format!(
                    "{} has no fit table for {} (F-501)",
                    printer.name, material.name
                ),
            )
        })?;
        let target = Target {
            printer: printer.clone(),
            nozzle: selection.nozzle,
            plate: selection.plate.clone(),
            material: material.clone(),
            fit_table,
            connection: Connection::FileHandoff,
        };
        let name = target_name(selection);
        target.validate(&name).map_err(|e| match e {
            Error::Target { message, .. } => choice("printer", message),
            other => other,
        })?;
        Ok(target)
    }

    /// What a new project is made for: the printer's own nozzle and plate,
    /// and PLA, the material the owner prints most (owner decision on
    /// ACW-54).
    pub fn default_selection(&self, printer: &str) -> Result<Selection, Error> {
        self.select(
            None,
            &SelectionChange {
                printer: Some(printer.to_string()),
                material: Some(DEFAULT_MATERIAL.to_string()),
                ..SelectionChange::default()
            },
        )
    }

    fn printer_list(&self) -> String {
        list(self.printers.iter().map(|p| p.id.as_str()))
    }
}

/// The material a new project is made for.
pub const DEFAULT_MATERIAL: &str = "pla";

fn list<'a>(items: impl Iterator<Item = &'a str>) -> String {
    let items: Vec<&str> = items.collect();
    if items.is_empty() {
        "none".into()
    } else {
        items.join(", ")
    }
}

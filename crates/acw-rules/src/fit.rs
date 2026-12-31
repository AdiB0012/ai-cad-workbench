//! Fit tables (F-501): the clearances that make a printed part fit, per
//! printer and material.
//!
//! A table holds four values, each in mm per side, as the fit-test coupon
//! steps them (docs/architecture.md, "Rules engine"):
//!
//! - press, sliding and loose: the clearance between a printed peg and a
//!   printed hole that gives a peg held by force, a peg that moves by hand
//!   with no play, and a peg that drops in and rattles;
//! - hole shrink: how much smaller a printed hole comes out than
//!   designed. A fit against a metal part, such as a heat insert, adds it
//!   to the part's own size (spec section 4.5).
//!
//! Every built-in printer ships a default table for every built-in
//! material, marked uncalibrated. The tables are TOML files in
//! `data/fits/`, one per printer, compiled into the app; every value cites
//! its sources. [`calibrate`] turns a coupon report into a calibrated
//! table, which notes the values the coupon has not measured
//! ([`FitTable::not_measured`]). A project pins the table it builds with in
//! `targets.lock`, values included (AD-13).

mod calibrate;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::hole::FitValue;
use crate::source::{self, Source};

pub use calibrate::{COUPON, Coupon, CouponReport, Refusal, StepFit, calibrate};

/// The version of the default-table layout this crate reads.
pub const SCHEMA_VERSION: u32 = 1;

/// The largest clearance a table may hold, in mm per side. The coupon's
/// loosest step is 0.4 mm; a value far past it is a typing error, such as
/// 2.0 for 0.20.
pub const MAX_CLEARANCE_MM: f64 = 1.0;

/// The largest hole shrink a table may hold, in mm per side. Bambu Studio
/// never compensates a hole by more than 0.22 mm per side.
pub const MAX_HOLE_SHRINK_MM: f64 = 0.5;

/// The default tables, by printer id, with the text of their files.
const BUILTIN: [(&str, &str); 2] = [
    (
        "bambu-lab-p1p",
        include_str!("../data/fits/bambu-lab-p1p.toml"),
    ),
    (
        "bambu-lab-p1s",
        include_str!("../data/fits/bambu-lab-p1s.toml"),
    ),
];

/// The fits a table names, tightest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitClass {
    /// Goes in with force and holds.
    Press,
    /// Moves by hand with no play.
    Sliding,
    /// Drops in and rattles.
    Loose,
}

/// Where a table's values come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Calibration {
    /// A built-in default, not measured on the user's printer. Parts built
    /// on it are flagged (F-501).
    Uncalibrated,
    /// A default with one or more values corrected from the user's reports
    /// on their prints (F-904). The other values are not measured, so parts
    /// built on it stay flagged until the coupon is printed.
    Corrected,
    /// Measured with the fit-test coupon on the user's printer. A value
    /// corrected from a print since then leaves it calibrated. The table
    /// names the values the coupon has not measured
    /// ([`FitTable::not_measured`]).
    Calibrated,
}

/// What a calibrated table holds for a value the coupon has not measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StandIn {
    /// No hole of the coupon showed the fit, so it lies between two holes
    /// that did show how tight they are. The user's own print decides it,
    /// as closely as a measured value: within one step of the coupon.
    BetweenHoles,
    /// The steel pin was not tried. A printed peg moves in a hole with this
    /// much room, so the hole cannot shrink by more: less than the default.
    PegRoom,
    /// The default table's value: that piece of the coupon was not tried.
    Default,
}

impl StandIn {
    /// Whether the user's print decides the value although no hole showed
    /// it. Parts built on it are not flagged (F-501).
    fn is_settled(self) -> bool {
        self == Self::BetweenHoles
    }
}

/// How [`FitTable::fit_source_of`] begins for a value a calibrated table
/// does not know from the user's printer yet.
pub const ESTIMATED: &str = "estimated";

/// The hole compensation Bambu Studio gives a circular hole of `d_mm`, in
/// mm per side, for every filament with no values of its own, as on a P1:
/// 0.23415 - 0.008 x d, held between 0.088 and 0.22 mm. It is the curve
/// the default tables' hole shrink comes from, at 6 mm (data/fits/; the
/// values in `fdm_filament_common.json`, the formula in `LayerRegion.cpp`,
/// <https://github.com/bambulab/BambuStudio/blob/e80c5de18619d4a242c687fe2684c53fe4501ed9/src/libslic3r/LayerRegion.cpp>,
/// read 2026-12-21).
pub fn hole_compensation_mm(d_mm: f64) -> f64 {
    (HOLE_COEF_3 + HOLE_COEF_2 * d_mm).clamp(HOLE_LIMIT_MIN, HOLE_LIMIT_MAX)
}

/// Bambu Studio's `hole_coef_2`, `hole_coef_3`, `hole_limit_min` and
/// `hole_limit_max` (`resources/profiles/BBL/filament/fdm_filament_common.json`
/// at the commit above).
const HOLE_COEF_2: f64 = -0.008;
const HOLE_COEF_3: f64 = 0.23415;
const HOLE_LIMIT_MIN: f64 = 0.088;
const HOLE_LIMIT_MAX: f64 = 0.22;

/// A fit table for one printer and one material (F-501, D-07). Every
/// value is in mm per side.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FitTable {
    /// The printer profile's id, such as `bambu-lab-p1s`.
    pub printer: String,
    /// The material's id, such as `petg`.
    pub material: String,
    pub calibration: Calibration,
    pub press_mm: f64,
    pub sliding_mm: f64,
    pub loose_mm: f64,
    pub hole_shrink_mm: f64,
    /// How much of the hole shrink every hole has alike, whatever its size:
    /// what the user's prints added to the curve, or took from it (F-904).
    /// The rest follows the curve ([`FitTable::hole_shrink_at_mm`]).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hole_shrink_even_mm: f64,
    /// The values of a calibrated table the coupon has not measured, and
    /// what stands in for each. Empty for a full calibration, and for a
    /// default table, none of whose values is measured.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub not_measured: BTreeMap<FitValue, StandIn>,
}

impl FitTable {
    /// How much smaller than designed a round hole of `d_mm` prints, in mm
    /// per side. The table's hole shrink is measured with the coupon's
    /// 6 mm steel pin ([`COUPON`]); a hole of another size follows the
    /// curve Bambu Studio compensates holes by, scaled to that measure
    /// ([`hole_compensation_mm`]). Small holes shrink more than large
    /// ones: on the P1S default, a 4 mm insert hole by 0.202 mm and a
    /// 22 mm bearing seat by 0.088 mm. What a report on a print added comes
    /// on top, the same at every size, as a slicer's own hole compensation
    /// does ([`FitTable::hole_shrink_even_mm`]).
    pub fn hole_shrink_at_mm(&self, d_mm: f64) -> f64 {
        let even = self.hole_shrink_even_mm;
        let curve = hole_compensation_mm(d_mm) / hole_compensation_mm(COUPON.peg_mm);
        ((self.hole_shrink_mm - even) * curve + even).max(0.0)
    }

    /// The clearance per side for a fit class.
    pub fn clearance_mm(&self, class: FitClass) -> f64 {
        match class {
            FitClass::Press => self.press_mm,
            FitClass::Sliding => self.sliding_mm,
            FitClass::Loose => self.loose_mm,
        }
    }

    /// Whether the table was measured on the user's printer. Parts built
    /// on a table that was not are flagged (F-501), and so are those that
    /// use a value it does not know yet ([`FitTable::knows`]).
    pub fn is_calibrated(&self) -> bool {
        self.calibration == Calibration::Calibrated
    }

    /// Whether the user's own print decides `value`: a hole of the coupon
    /// showed it, or it lies between two that did.
    pub fn knows(&self, value: FitValue) -> bool {
        self.is_calibrated()
            && self
                .not_measured
                .get(&value)
                .is_none_or(|stand_in| stand_in.is_settled())
    }

    /// Where a tool's numbers came from, for its result, such as
    /// `default:bambu-lab-p1s/petg` (.claude/rules/tools.md).
    pub fn fit_source(&self) -> String {
        let kind = match self.calibration {
            Calibration::Uncalibrated => "default",
            Calibration::Corrected => "corrected",
            Calibration::Calibrated => "calibrated",
        };
        format!("{kind}:{}/{}", self.printer, self.material)
    }

    /// [`FitTable::fit_source`] for a number that uses `values`:
    /// `estimated:<printer>/<material>` when the table is a calibration that
    /// does not know one of them yet.
    pub fn fit_source_of(&self, values: &[FitValue]) -> String {
        if self.is_calibrated() && !values.iter().all(|value| self.knows(*value)) {
            return format!("{ESTIMATED}:{}/{}", self.printer, self.material);
        }
        self.fit_source()
    }

    /// Check the rules every table keeps, default or calibrated:
    ///
    /// - every value is a finite number;
    /// - the clearances are zero or more, no larger than
    ///   [`MAX_CLEARANCE_MM`], and grow from press to sliding to loose;
    /// - the hole shrink is zero or more and no larger than
    ///   [`MAX_HOLE_SHRINK_MM`], and what every hole has alike is no
    ///   further from zero than that;
    /// - only a calibrated table names values that are not measured, it
    ///   knows at least one ([`FitTable::knows`]), and only the hole shrink
    ///   rests on the peg's room.
    ///
    /// Printer and material ids are not looked up here: the rules engine
    /// does not know the printer profiles, and a calibrated table may be
    /// for a material the user added.
    pub fn validate(&self) -> Result<(), Error> {
        self.check().map_err(|message| Error::FitTable {
            table: self.label(),
            message,
        })
    }

    /// The table as TOML text: how the library keeps a calibration
    /// (F-501).
    pub fn to_toml(&self) -> Result<String, Error> {
        toml::to_string(self).map_err(|e| Error::FitTable {
            table: self.label(),
            message: format!("does not write as TOML: {e}"),
        })
    }

    /// The table the library keeps for `printer` and `material`, read from
    /// its TOML text. The text must name that pair, be a calibrated table or
    /// a corrected default, and keep the rules of [`FitTable::validate`]: a
    /// row edited outside the app, or written by an app with other rules,
    /// is refused, never used.
    pub fn kept_from_toml(printer: &str, material: &str, text: &str) -> Result<Self, Error> {
        let refuse = |message: String| Error::FitTable {
            table: format!("{printer} {material}"),
            message,
        };
        let table: Self =
            toml::from_str(text).map_err(|e| refuse(format!("is not a fit table: {e}")))?;
        if table.printer != printer || table.material != material {
            return Err(refuse(format!(
                "holds the table of {} {}",
                table.printer, table.material
            )));
        }
        if table.calibration == Calibration::Uncalibrated {
            return Err(refuse("is a default table, which the app ships".into()));
        }
        table.validate()?;
        Ok(table)
    }

    fn label(&self) -> String {
        format!("{} {}", self.printer, self.material)
    }

    fn check(&self) -> Result<(), String> {
        for (field, id) in [("printer", &self.printer), ("material", &self.material)] {
            if !source::is_word_list(id, '-') {
                return Err(format!(
                    "{field} {id:?} must be lowercase words joined by hyphens"
                ));
            }
        }
        check_values(
            self.press_mm,
            self.sliding_mm,
            self.loose_mm,
            self.hole_shrink_mm,
        )?;
        let even = self.hole_shrink_even_mm;
        if !even.is_finite() || even.abs() > MAX_HOLE_SHRINK_MM {
            return Err(format!(
                "hole_shrink_even must be between -{MAX_HOLE_SHRINK_MM} and \
                 {MAX_HOLE_SHRINK_MM} mm per side, not {even}"
            ));
        }
        if self.not_measured.is_empty() {
            return Ok(());
        }
        if !self.is_calibrated() {
            return Err("only a calibrated table names values that are not measured".into());
        }
        if !FitValue::ALL.into_iter().any(|value| self.knows(value)) {
            return Err("a calibrated table knows at least one value from the coupon".into());
        }
        match self
            .not_measured
            .iter()
            .find(|(value, by)| **by == StandIn::PegRoom && **value != FitValue::HoleShrink)
        {
            Some((value, _)) => Err(format!(
                "the {} does not rest on the room the peg needs",
                value.words()
            )),
            None => Ok(()),
        }
    }
}

/// So that a table no print corrected is written as before.
fn is_zero(mm: &f64) -> bool {
    *mm == 0.0
}

/// The value rules of [`FitTable::validate`], shared with the default
/// files.
fn check_values(press: f64, sliding: f64, loose: f64, hole_shrink: f64) -> Result<(), String> {
    for (field, value, max) in [
        ("press", press, MAX_CLEARANCE_MM),
        ("sliding", sliding, MAX_CLEARANCE_MM),
        ("loose", loose, MAX_CLEARANCE_MM),
        ("hole_shrink", hole_shrink, MAX_HOLE_SHRINK_MM),
    ] {
        if !value.is_finite() || !(0.0..=max).contains(&value) {
            return Err(format!(
                "{field} must be between 0 and {max} mm per side, not {value}"
            ));
        }
    }
    if !(press < sliding && sliding < loose) {
        return Err(format!(
            "the clearances must grow from press to sliding to loose, \
             and they are {press}, {sliding} and {loose} mm"
        ));
    }
    Ok(())
}

/// The default tables of one printer: its file in `data/fits/`, read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DefaultFits {
    pub schema_version: u32,
    /// The printer profile's id.
    pub printer: String,
    /// One table for each built-in material, by the material's id.
    pub materials: BTreeMap<String, DefaultTable>,
    /// Where the values come from, by the key the values cite.
    pub sources: BTreeMap<String, Source>,
}

/// One material's default table, every value with its sources.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DefaultTable {
    pub press: CitedValue,
    pub sliding: CitedValue,
    pub loose: CitedValue,
    pub hole_shrink: CitedValue,
}

/// A value in mm per side, and the sources it comes from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CitedValue {
    pub mm: f64,
    pub cite: Vec<String>,
}

impl DefaultFits {
    /// Read a printer's default tables from their TOML text and check
    /// them. `label` names the file in errors.
    pub fn parse(label: &str, text: &str) -> Result<Self, Error> {
        let fits: Self = toml::from_str(text).map_err(|e| Error::FitTable {
            table: label.to_string(),
            message: e.message().to_string(),
        })?;
        fits.validate()?;
        Ok(fits)
    }

    /// Check the rules a printer's default tables keep:
    ///
    /// - the layout version is the one this crate reads, and the printer
    ///   id is lowercase words joined by hyphens;
    /// - there is a table for every built-in material, and for no other;
    /// - every table keeps the rules of [`FitTable::validate`];
    /// - every value cites at least one source, every cited source is
    ///   listed, and every listed source is cited.
    pub fn validate(&self) -> Result<(), Error> {
        self.check().map_err(|message| Error::FitTable {
            table: self.printer.clone(),
            message,
        })
    }

    fn check(&self) -> Result<(), String> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(format!(
                "schema_version is {}, and this app reads version {SCHEMA_VERSION}",
                self.schema_version
            ));
        }
        if !source::is_word_list(&self.printer, '-') {
            return Err(format!(
                "printer {:?} must be lowercase words joined by hyphens",
                self.printer
            ));
        }
        for id in crate::builtin_ids() {
            if !self.materials.contains_key(id) {
                return Err(format!(
                    "there is no table for the built-in material {id:?}"
                ));
            }
        }
        if let Some(extra) = self
            .materials
            .keys()
            .find(|k| !crate::builtin_ids().any(|id| id == k.as_str()))
        {
            return Err(format!(
                "there is a table for {extra:?}, which is not a built-in material"
            ));
        }
        for (id, t) in &self.materials {
            check_values(t.press.mm, t.sliding.mm, t.loose.mm, t.hole_shrink.mm)
                .map_err(|message| format!("material {id:?}: {message}"))?;
        }
        let mut citations: Vec<(String, &[String])> = Vec::new();
        for (id, t) in &self.materials {
            for (field, value) in [
                ("press", &t.press),
                ("sliding", &t.sliding),
                ("loose", &t.loose),
                ("hole_shrink", &t.hole_shrink),
            ] {
                citations.push((format!("material {id:?} {field}"), &value.cite));
            }
        }
        source::check_citations(&self.sources, &citations)
    }

    /// The uncalibrated table for one material, if the file has one.
    pub fn table(&self, material: &str) -> Option<FitTable> {
        self.materials.get(material).map(|t| FitTable {
            printer: self.printer.clone(),
            material: material.to_string(),
            calibration: Calibration::Uncalibrated,
            press_mm: t.press.mm,
            sliding_mm: t.sliding.mm,
            loose_mm: t.loose.mm,
            hole_shrink_mm: t.hole_shrink.mm,
            hole_shrink_even_mm: 0.0,
            not_measured: BTreeMap::new(),
        })
    }
}

/// The ids of the printers that ship default tables, in the order
/// [`builtin`] returns them.
pub fn builtin_printers() -> impl Iterator<Item = &'static str> {
    BUILTIN.iter().map(|(id, _)| *id)
}

/// Every printer's default tables, read and checked (F-501). The files
/// are part of the app, and the tests read each one, so an error here
/// means a broken build.
pub fn builtin() -> Result<Vec<DefaultFits>, Error> {
    BUILTIN
        .iter()
        .map(|(id, text)| read_builtin(id, text))
        .collect()
}

/// The default tables of the printer with this id, or None if it ships
/// none.
pub fn builtin_fits(printer: &str) -> Result<Option<DefaultFits>, Error> {
    BUILTIN
        .iter()
        .find(|(id, _)| *id == printer)
        .map(|(id, text)| read_builtin(id, text))
        .transpose()
}

/// The uncalibrated default table for a printer and a material, or None
/// if the printer ships none or the material is not built in.
pub fn default_table(printer: &str, material: &str) -> Result<Option<FitTable>, Error> {
    Ok(builtin_fits(printer)?.and_then(|fits| fits.table(material)))
}

fn read_builtin(id: &str, text: &str) -> Result<DefaultFits, Error> {
    let label = format!("{id}.toml");
    let fits = DefaultFits::parse(&label, text)?;
    if fits.printer != id {
        return Err(Error::FitTable {
            table: label,
            message: format!("the file names printer {:?}", fits.printer),
        });
    }
    Ok(fits)
}

#[cfg(test)]
mod tests;

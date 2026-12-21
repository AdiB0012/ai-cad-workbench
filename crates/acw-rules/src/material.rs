//! A material (F-502, D-08): density, strength, heat limit, shrinkage and
//! minimum wall.
//!
//! The built-in materials ship as TOML files in `data/materials/`, compiled
//! into the app. Each carries the values its maker publishes for one
//! filament, named in `based_on`, and every group of values cites its
//! sources ([`crate::source`]). [`Material::parse`] refuses a material
//! whose values cite nothing, cite a source it does not list, or break the
//! rules in [`Material::validate`].
//!
//! Two values are not published for every material (owner decisions on
//! ACW-55):
//!
//! - **Shrinkage** ships only where a maker publishes a number. The others
//!   carry none until the user edits or measures one.
//! - **Heat limit** is the heat deflection temperature, where the
//!   datasheet gives one.
//!
//! The minimum wall is two perimeters for every material (owner decision
//! on ACW-55). Prusa's design guide, which it cites, marks one perimeter
//! as the thinnest wall that prints and a wall between one and two
//! perimeters as one that does not. A check turns it into millimetres for
//! the target's line width.
//!
//! Strength and heat limit hold for the maker's test bars, which
//! `condition` describes, such as dried and annealed. A part that took up
//! water, nylon above all, is weaker. A check that needs a value the
//! material lacks says the value is not known; it never takes zero or a
//! default in its place.
//!
//! The user can edit a material and add their own (F-502); the library
//! database keeps them ([`crate::edit`]). A group of values the user
//! entered cites no source: [`Material::parse_edited`] and
//! [`Material::validate_edited`] allow that, and keep every other rule.
//!
//! Fit tables ship and are calibrated for the built-in materials only
//! (F-501). A material the user adds builds with the fit tables of the
//! material it was copied from, and names it in `fit_material` (owner
//! decisions on ACW-54). [`Material::fit_key`] is the material id its fit
//! tables are found by.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::source::{Source, check_citations, is_word_list};

/// The version of the material layout this crate reads.
pub const SCHEMA_VERSION: u32 = 1;

/// The loads of ISO 75 a heat deflection temperature is measured under, in
/// MPa: method A (1.8) and method B (0.45).
pub const HDT_LOADS_MPA: [f64; 2] = [1.8, 0.45];

/// The most perimeters a minimum wall may have. No printing guide asks for
/// more; the bound catches a typing error in a hand-edited material.
pub const MAX_MIN_WALL_PERIMETERS: u32 = 20;

/// A material (D-08).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub schema_version: u32,
    /// Lowercase words joined by hyphens, such as `pa-cf`. Fit tables are
    /// keyed by it, with the printer profile's id (F-501).
    pub id: String,
    /// The name the UI shows, such as `PA-CF`.
    pub name: String,
    /// The filament whose published values the material carries, such as
    /// `Bambu PLA Basic`.
    pub based_on: String,
    /// For a material the user added: the built-in material whose fit
    /// tables it builds with, the one it was copied from (owner decision
    /// on ACW-54). None for a built-in material and the user's edit of
    /// one, which build with their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit_material: Option<String>,
    pub density: Density,
    pub strength: Strength,
    /// None where the datasheet gives no heat deflection temperature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heat_limit: Option<HeatLimit>,
    /// None where no maker publishes a number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shrinkage: Option<Shrinkage>,
    pub min_wall: MinWall,
    /// Where the values come from, by the key the values cite.
    pub sources: BTreeMap<String, Source>,
}

/// Mass per volume of a solid printed part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Density {
    pub g_per_cm3: f64,
    pub cite: Vec<String>,
}

/// Tensile strength of printed test bars: along the layers (X-Y) and
/// across them (Z), where printed parts are weakest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Strength {
    pub tensile_xy_mpa: f64,
    pub tensile_z_mpa: f64,
    /// How the test bars were treated before the test, as the datasheet
    /// says, such as `Test bars annealed and dried at 80 °C for 12 h`.
    pub condition: String,
    pub cite: Vec<String>,
}

/// The heat deflection temperature (ISO 75): where a test bar under the
/// given load bends by a set amount.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeatLimit {
    pub hdt_c: f64,
    /// One of [`HDT_LOADS_MPA`].
    pub load_mpa: f64,
    /// How the test bars were treated before the test, as for
    /// [`Strength::condition`].
    pub condition: String,
    pub cite: Vec<String>,
}

/// How much a printed part shrinks as it cools, as a range in percent of
/// its length.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shrinkage {
    pub min_pct: f64,
    pub max_pct: f64,
    pub cite: Vec<String>,
}

/// The thinnest wall a part should have, in perimeters: lines of the
/// nozzle's width laid side by side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MinWall {
    pub perimeters: u32,
    pub cite: Vec<String>,
}

impl Material {
    /// Read a material from its TOML text and check it. `label` names the
    /// material in errors, such as its file name.
    pub fn parse(label: &str, text: &str) -> Result<Self, Error> {
        let material: Self = toml::from_str(text).map_err(|e| Error::MaterialParse {
            material: label.to_string(),
            message: e.message().to_string(),
        })?;
        material.validate()?;
        Ok(material)
    }

    /// Read a material the user edited or added, as the library database
    /// keeps it, and check it with [`Material::validate_edited`].
    pub fn parse_edited(label: &str, text: &str) -> Result<Self, Error> {
        let material: Self = toml::from_str(text).map_err(|e| Error::MaterialParse {
            material: label.to_string(),
            message: e.message().to_string(),
        })?;
        material.validate_edited()?;
        Ok(material)
    }

    /// The material as TOML, in the layout of a built-in material's file.
    pub fn to_toml(&self) -> Result<String, Error> {
        toml::to_string_pretty(self).map_err(|e| Error::Material {
            material: self.id.clone(),
            message: format!("does not write as TOML: {e}"),
        })
    }

    /// Check the rules a material's values must keep:
    ///
    /// - the id is lowercase words joined by hyphens, and the name and the
    ///   filament it is based on are not empty;
    /// - a material the user added, whose id starts with
    ///   [`crate::edit::USER_ID_PREFIX`], names a built-in material in
    ///   `fit_material`, and no other material names one;
    /// - density, both tensile strengths and the heat deflection
    ///   temperature are finite numbers above zero, the heat deflection
    ///   temperature names a load of ISO 75, and both say how their test
    ///   bars were treated;
    /// - shrinkage is a range from zero up, below 100 %, with its minimum
    ///   no larger than its maximum;
    /// - the minimum wall is from one perimeter up to
    ///   [`MAX_MIN_WALL_PERIMETERS`];
    /// - every group of values cites at least one source, every cited
    ///   source is listed, and every listed source is cited.
    pub fn validate(&self) -> Result<(), Error> {
        self.check(Cites::Every)
    }

    /// Check a material the user edited or added: the rules of
    /// [`Material::validate`], except that a group of values may cite no
    /// source, since the user entered it. A group that cites sources
    /// still cites listed ones, and every listed source is still cited.
    pub fn validate_edited(&self) -> Result<(), Error> {
        self.check(Cites::WhereGiven)
    }

    fn check(&self, cites: Cites) -> Result<(), Error> {
        let invalid = |message: String| Error::Material {
            material: self.id.clone(),
            message,
        };
        if self.schema_version != SCHEMA_VERSION {
            return Err(invalid(format!(
                "schema_version is {}, and this app reads version {SCHEMA_VERSION}",
                self.schema_version
            )));
        }
        if !is_word_list(&self.id, '-') {
            return Err(invalid(format!(
                "id {:?} must be lowercase words joined by hyphens",
                self.id
            )));
        }
        if self.name.trim().is_empty() || self.based_on.trim().is_empty() {
            return Err(invalid("name and based_on must not be empty".into()));
        }
        let added = self.id.starts_with(crate::edit::USER_ID_PREFIX);
        match (&self.fit_material, added) {
            (None, true) => {
                return Err(invalid(
                    "fit_material must name the built-in material whose fit tables a material \
                     the user added builds with"
                        .into(),
                ));
            }
            (Some(fit), true) if !crate::builtin_ids().any(|id| id == fit) => {
                return Err(invalid(format!(
                    "fit_material {fit:?} is not a built-in material"
                )));
            }
            (Some(_), false) => {
                return Err(invalid(
                    "only a material the user added has a fit_material; a built-in material \
                     builds with its own fit tables"
                        .into(),
                ));
            }
            _ => {}
        }

        positive("density.g_per_cm3", self.density.g_per_cm3).map_err(invalid)?;
        positive("strength.tensile_xy_mpa", self.strength.tensile_xy_mpa).map_err(invalid)?;
        positive("strength.tensile_z_mpa", self.strength.tensile_z_mpa).map_err(invalid)?;
        if self.strength.condition.trim().is_empty() {
            return Err(invalid("strength.condition must not be empty".into()));
        }

        if let Some(heat) = &self.heat_limit {
            positive("heat_limit.hdt_c", heat.hdt_c).map_err(invalid)?;
            if !HDT_LOADS_MPA.contains(&heat.load_mpa) {
                return Err(invalid(format!(
                    "heat_limit.load_mpa {} must be a load of ISO 75: 1.8 or 0.45",
                    heat.load_mpa
                )));
            }
            if heat.condition.trim().is_empty() {
                return Err(invalid("heat_limit.condition must not be empty".into()));
            }
        }

        if let Some(s) = &self.shrinkage {
            for (field, value) in [
                ("shrinkage.min_pct", s.min_pct),
                ("shrinkage.max_pct", s.max_pct),
            ] {
                if !value.is_finite() || !(0.0..100.0).contains(&value) {
                    return Err(invalid(format!(
                        "{field} {value} must be from 0 up to below 100"
                    )));
                }
            }
            if s.min_pct > s.max_pct {
                return Err(invalid(format!(
                    "shrinkage.min_pct {} is larger than shrinkage.max_pct {}",
                    s.min_pct, s.max_pct
                )));
            }
        }

        if !(1..=MAX_MIN_WALL_PERIMETERS).contains(&self.min_wall.perimeters) {
            return Err(invalid(format!(
                "min_wall.perimeters {} must be from 1 to {MAX_MIN_WALL_PERIMETERS}",
                self.min_wall.perimeters
            )));
        }

        let mut citations = self.citations();
        if cites == Cites::WhereGiven {
            citations.retain(|(_, cite)| !cite.is_empty());
        }
        check_citations(&self.sources, &citations).map_err(invalid)
    }

    /// The id the fit tables know this material by (F-501): its own, or
    /// for a material the user added, its `fit_material`. It holds for a
    /// material that passed [`Material::validate`] or
    /// [`Material::validate_edited`], as every material [`Material::parse`],
    /// [`Material::parse_edited`] and [`crate::edit`] give does. An
    /// unchecked material the user added without a `fit_material` would
    /// answer its own id, which no fit table has.
    pub fn fit_key(&self) -> &str {
        self.fit_material.as_deref().unwrap_or(&self.id)
    }

    /// The minimum wall in millimetres for a line width, such as 0.45 mm
    /// for a 0.4 mm nozzle in PrusaSlicer. The slicer's line width, not
    /// the nozzle's diameter, decides how wide a perimeter is. None for a
    /// line width that is not a finite number above zero.
    pub fn min_wall_mm(&self, line_width_mm: f64) -> Option<f64> {
        (line_width_mm.is_finite() && line_width_mm > 0.0)
            .then(|| f64::from(self.min_wall.perimeters) * line_width_mm)
    }

    /// Every group's citations, named as the TOML names the group.
    fn citations(&self) -> Vec<(String, &[String])> {
        let mut all: Vec<(String, &[String])> = vec![
            ("density".into(), &self.density.cite),
            ("strength".into(), &self.strength.cite),
        ];
        if let Some(heat) = &self.heat_limit {
            all.push(("heat_limit".into(), &heat.cite));
        }
        if let Some(s) = &self.shrinkage {
            all.push(("shrinkage".into(), &s.cite));
        }
        all.push(("min_wall".into(), &self.min_wall.cite));
        all
    }
}

/// Which groups of values must cite a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cites {
    /// Every group: a built-in material.
    Every,
    /// Only the groups that name one: a material the user edited, whose
    /// other groups hold values the user entered.
    WhereGiven,
}

/// A value that must be a finite number above zero.
fn positive(field: &str, value: f64) -> Result<(), String> {
    if value.is_finite() && value > 0.0 {
        Ok(())
    } else {
        Err(format!("{field} must be a number above zero, not {value}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABS: &str = include_str!("../data/materials/abs.toml");

    /// ABS carries every group: it is the one material with a published
    /// shrinkage.
    fn abs() -> Material {
        Material::parse("abs.toml", ABS).unwrap()
    }

    fn message(material: &Material) -> String {
        match material.validate() {
            Err(Error::Material { message, .. }) => message,
            other => panic!("expected an invalid material, got {other:?}"),
        }
    }

    #[test]
    fn the_shipped_material_is_valid() {
        let m = abs();
        assert_eq!(m.validate(), Ok(()));
        assert!(m.heat_limit.is_some());
        assert!(m.shrinkage.is_some());
    }

    #[test]
    fn a_material_that_does_not_parse_names_itself() {
        let err = Material::parse("broken.toml", "id = ").unwrap_err();
        assert!(
            matches!(err, Error::MaterialParse { ref material, .. } if material == "broken.toml")
        );
    }

    #[test]
    fn only_a_material_the_user_added_names_a_built_in_fit_material() {
        // A built-in material builds with its own fit tables.
        let mut m = abs();
        assert_eq!(m.fit_key(), "abs");
        m.fit_material = Some("pla".into());
        assert!(message(&m).contains("only a material the user added"));

        // A material the user added names the one whose tables it uses.
        m.id = "user-my-abs".into();
        assert_eq!(m.validate(), Ok(()));
        assert_eq!(m.fit_key(), "pla");
        m.fit_material = Some("user-other".into());
        assert!(message(&m).contains("fit_material \"user-other\" is not a built-in"));
        m.fit_material = None;
        assert!(message(&m).contains("fit_material must name the built-in material"));
        assert!(m.validate_edited().is_err());
    }

    #[test]
    fn unknown_fields_are_refused() {
        let text = ABS.replace("name = \"ABS\"", "name = \"ABS\"\ncolour = \"black\"");
        let err = Material::parse("abs", &text).unwrap_err();
        assert!(matches!(err, Error::MaterialParse { .. }), "{err}");
    }

    #[test]
    fn heat_limit_and_shrinkage_may_be_left_out() {
        let mut m = abs();
        m.heat_limit = None;
        m.shrinkage = None;
        m.sources.remove("prusa-abs");
        assert_eq!(m.validate(), Ok(()));
    }

    #[test]
    fn another_schema_version_is_refused() {
        let mut m = abs();
        m.schema_version = 2;
        assert!(message(&m).contains("schema_version is 2"));
    }

    #[test]
    fn the_id_is_lowercase_words_with_hyphens() {
        for bad in ["", "ABS", "pa_cf", "pa--cf", "-abs", "abs-", "pa cf"] {
            let mut m = abs();
            m.id = bad.into();
            assert!(message(&m).contains("lowercase words"), "{bad:?}");
        }
    }

    #[test]
    fn a_name_and_a_filament_are_needed() {
        let mut m = abs();
        m.name = " ".into();
        assert!(message(&m).contains("name and based_on"));
        let mut m = abs();
        m.based_on = String::new();
        assert!(message(&m).contains("name and based_on"));
    }

    #[test]
    fn values_are_positive_and_finite() {
        for value in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let mut m = abs();
            m.density.g_per_cm3 = value;
            assert!(message(&m).contains("density.g_per_cm3"), "{value}");
            let mut m = abs();
            m.strength.tensile_xy_mpa = value;
            assert!(message(&m).contains("strength.tensile_xy_mpa"), "{value}");
            let mut m = abs();
            m.strength.tensile_z_mpa = value;
            assert!(message(&m).contains("strength.tensile_z_mpa"), "{value}");
            let mut m = abs();
            m.heat_limit.as_mut().unwrap().hdt_c = value;
            assert!(message(&m).contains("heat_limit.hdt_c"), "{value}");
        }
    }

    #[test]
    fn the_heat_limit_names_a_load_of_iso_75() {
        let mut m = abs();
        m.heat_limit.as_mut().unwrap().load_mpa = 1.8;
        assert_eq!(m.validate(), Ok(()));
        for bad in [0.0, 0.5, 1.0, f64::NAN] {
            m.heat_limit.as_mut().unwrap().load_mpa = bad;
            assert!(message(&m).contains("load of ISO 75"), "{bad}");
        }
    }

    #[test]
    fn shrinkage_is_a_range_from_zero_below_100() {
        let mut m = abs();
        let s = m.shrinkage.as_mut().unwrap();
        s.min_pct = 0.0;
        s.max_pct = 0.0;
        assert_eq!(m.validate(), Ok(()), "no shrinkage at all is allowed");

        for bad in [-0.1, 100.0, f64::NAN, f64::INFINITY] {
            let mut m = abs();
            m.shrinkage.as_mut().unwrap().max_pct = bad;
            assert!(message(&m).contains("shrinkage.max_pct"), "{bad}");
            let mut m = abs();
            m.shrinkage.as_mut().unwrap().min_pct = bad;
            assert!(message(&m).contains("shrinkage.min_pct"), "{bad}");
        }

        let mut m = abs();
        let s = m.shrinkage.as_mut().unwrap();
        s.min_pct = 2.5;
        s.max_pct = 2.0;
        assert!(message(&m).contains("min_pct 2.5 is larger than shrinkage.max_pct 2"));
    }

    #[test]
    fn the_minimum_wall_is_from_one_to_twenty_perimeters() {
        let mut m = abs();
        for bad in [0, 21, u32::MAX] {
            m.min_wall.perimeters = bad;
            assert!(message(&m).contains("must be from 1 to 20"), "{bad}");
        }
        for good in [1, 20] {
            m.min_wall.perimeters = good;
            assert_eq!(m.validate(), Ok(()), "{good}");
        }
    }

    #[test]
    fn strength_and_heat_limit_say_how_their_bars_were_treated() {
        let mut m = abs();
        m.strength.condition = " ".into();
        assert_eq!(message(&m), "strength.condition must not be empty");
        let mut m = abs();
        m.heat_limit.as_mut().unwrap().condition = String::new();
        assert_eq!(message(&m), "heat_limit.condition must not be empty");
    }

    #[test]
    fn every_group_cites_a_listed_source() {
        let mut m = abs();
        m.density.cite.clear();
        assert_eq!(message(&m), "density cites no source");

        let mut m = abs();
        m.shrinkage.as_mut().unwrap().cite = vec!["forum".into()];
        assert!(message(&m).contains("shrinkage cites \"forum\", which sources does not list"));

        let mut m = abs();
        m.heat_limit.as_mut().unwrap().cite.clear();
        assert_eq!(message(&m), "heat_limit cites no source");

        let mut m = abs();
        m.min_wall.cite.clear();
        assert_eq!(message(&m), "min_wall cites no source");
    }

    #[test]
    fn a_source_left_by_a_removed_group_is_refused() {
        let mut m = abs();
        m.shrinkage = None;
        assert!(message(&m).contains("\"prusa-abs\" is listed but nothing cites it"));
    }

    #[test]
    fn an_edited_material_may_leave_groups_uncited() {
        let mut m = abs();
        m.density.cite.clear();
        m.strength.cite.clear();
        m.heat_limit.as_mut().unwrap().cite.clear();
        m.min_wall.cite.clear();
        m.sources.retain(|key, _| key == "prusa-abs");
        assert_eq!(m.validate_edited(), Ok(()));
        assert_eq!(message(&m), "density cites no source");

        // Every other rule holds.
        let mut bad = m.clone();
        bad.density.g_per_cm3 = 0.0;
        assert!(bad.validate_edited().is_err());
        let mut bad = m.clone();
        bad.shrinkage.as_mut().unwrap().cite = vec!["forum".into()];
        assert!(bad.validate_edited().is_err());
        let mut bad = m;
        bad.shrinkage = None;
        let err = bad.validate_edited().unwrap_err().to_string();
        assert!(
            err.contains("\"prusa-abs\" is listed but nothing cites it"),
            "{err}"
        );
    }

    #[test]
    fn a_material_writes_as_toml_and_reads_back() {
        let mut m = abs();
        m.density.cite.clear();
        m.density.g_per_cm3 = 1.07;
        let text = m.to_toml().unwrap();
        assert_eq!(Material::parse_edited("abs", &text), Ok(m.clone()));
        assert!(Material::parse("abs", &text).is_err());
        let err = Material::parse_edited("row abs", "id = ").unwrap_err();
        assert!(matches!(err, Error::MaterialParse { ref material, .. } if material == "row abs"));
        // A built-in material writes back to the same values.
        assert_eq!(Material::parse("abs", &abs().to_toml().unwrap()), Ok(abs()));
    }

    #[test]
    fn the_minimum_wall_in_millimetres() {
        let m = abs();
        assert_eq!(m.min_wall.perimeters, 2);
        assert!((m.min_wall_mm(0.45).unwrap() - 0.9).abs() < 1e-12);
        assert!((m.min_wall_mm(0.42).unwrap() - 0.84).abs() < 1e-12);
        for bad in [0.0, -0.4, f64::NAN, f64::INFINITY] {
            assert_eq!(m.min_wall_mm(bad), None, "{bad}");
        }
    }
}

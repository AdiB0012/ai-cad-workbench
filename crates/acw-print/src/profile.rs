//! A printer profile (D-07): build volume, usable area, nozzles and plates.
//!
//! Every group of values cites its sources, keys into the profile's
//! `sources`, so each number can be traced to where it was published
//! (owner decision on ACW-60). [`PrinterProfile::parse`] refuses a profile
//! whose values cite nothing, cite a source it does not list, or break the
//! rules in [`PrinterProfile::validate`].
//!
//! Plate coordinates start at the plate's front-left corner, with X to the
//! right and Y to the back, as in Bambu Studio.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::error::Error;

/// The version of the profile layout this crate reads.
pub const SCHEMA_VERSION: u32 = 1;

/// A printer profile (D-07).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrinterProfile {
    pub schema_version: u32,
    /// Lowercase words joined by hyphens, such as `bambu-lab-p1s`.
    pub id: String,
    /// The name the UI shows, such as `Bambu Lab P1S`.
    pub name: String,
    pub vendor: String,
    pub build_volume: BuildVolume,
    pub usable: Usable,
    pub enclosure: Enclosure,
    pub nozzles: Vec<Nozzle>,
    pub plates: Vec<Plate>,
    /// Where the values come from, by the key the values cite.
    pub sources: BTreeMap<String, Source>,
}

/// How far the tool head can travel on each axis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildVolume {
    pub x_mm: f64,
    pub y_mm: f64,
    pub z_mm: f64,
    pub cite: Vec<String>,
}

/// The volume a stock printer prints in: the printable area from the
/// plate's front-left corner, less the edge margin and the exclusion
/// zones, up to the printable height.
///
/// Exclusion zones are in plate coordinates, like the printable area, and
/// may reach into the edge margin: both are kept free, so an overlap only
/// means the same strip is named twice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Usable {
    pub x_mm: f64,
    pub y_mm: f64,
    pub height_mm: f64,
    /// Kept free on every side of the printable area.
    pub edge_margin_mm: f64,
    pub cite: Vec<String>,
    /// Corners and strips of the plate the tool head must not print on.
    #[serde(default)]
    pub exclusion_zones: Vec<ExclusionZone>,
}

/// A rectangle of the plate the tool head must not print on, in plate
/// coordinates from the printable area's front-left corner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExclusionZone {
    /// Why the zone is kept free, such as `Filament cutter stopper`.
    pub name: String,
    pub x_min_mm: f64,
    pub y_min_mm: f64,
    pub x_max_mm: f64,
    pub y_max_mm: f64,
    pub cite: Vec<String>,
}

/// Whether the printer has a closed chamber, which ABS, ASA and PA need
/// (Bambu Lab's filament guide).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Enclosure {
    pub enclosed: bool,
    pub cite: Vec<String>,
}

/// What a nozzle is made of. Abrasive filaments, such as carbon-fibre
/// ones, need hardened steel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NozzleMaterial {
    StainlessSteel,
    HardenedSteel,
}

/// A nozzle the printer takes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Nozzle {
    pub diameter_mm: f64,
    pub material: NozzleMaterial,
    /// Ships with the printer. Exactly one nozzle does.
    pub included: bool,
    pub cite: Vec<String>,
}

/// A build plate the printer takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plate {
    /// Lowercase words joined by underscores, such as `textured_pei`.
    pub id: String,
    pub name: String,
    /// Ships with the printer. Exactly one plate does.
    pub included: bool,
    pub cite: Vec<String>,
}

/// Where values were published.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub title: String,
    pub url: String,
    /// The day the values were last compared with the source, as
    /// `YYYY-MM-DD`.
    pub checked: String,
}

impl PrinterProfile {
    /// Read a profile from its TOML text and check it. `label` names the
    /// profile in errors, such as its file name.
    pub fn parse(label: &str, text: &str) -> Result<Self, Error> {
        let profile: Self = toml::from_str(text).map_err(|e| Error::Parse {
            profile: label.to_string(),
            message: e.message().to_string(),
        })?;
        profile.validate()?;
        Ok(profile)
    }

    /// Check the rules a profile's values must keep:
    ///
    /// - every length is a finite number above zero, and the edge margin
    ///   is zero or more;
    /// - the usable area fits in the build volume, and leaves room inside
    ///   its edge margin;
    /// - every exclusion zone is a rectangle inside the usable area;
    /// - nozzles and plates are listed once each, and exactly one of each
    ///   ships with the printer;
    /// - every group of values cites at least one source, every cited
    ///   source is listed, and every listed source is cited.
    pub fn validate(&self) -> Result<(), Error> {
        let invalid = |message: String| Error::Invalid {
            profile: self.id.clone(),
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
        if self.name.trim().is_empty() || self.vendor.trim().is_empty() {
            return Err(invalid("name and vendor must not be empty".into()));
        }

        let b = &self.build_volume;
        positive("build_volume.x_mm", b.x_mm).map_err(invalid)?;
        positive("build_volume.y_mm", b.y_mm).map_err(invalid)?;
        positive("build_volume.z_mm", b.z_mm).map_err(invalid)?;

        let u = &self.usable;
        positive("usable.x_mm", u.x_mm).map_err(invalid)?;
        positive("usable.y_mm", u.y_mm).map_err(invalid)?;
        positive("usable.height_mm", u.height_mm).map_err(invalid)?;
        for (field, usable, build, axis) in [
            ("usable.x_mm", u.x_mm, b.x_mm, "build_volume.x_mm"),
            ("usable.y_mm", u.y_mm, b.y_mm, "build_volume.y_mm"),
            ("usable.height_mm", u.height_mm, b.z_mm, "build_volume.z_mm"),
        ] {
            if usable > build {
                return Err(invalid(format!(
                    "{field} {usable} is larger than {axis} {build}"
                )));
            }
        }
        if !u.edge_margin_mm.is_finite() || u.edge_margin_mm < 0.0 {
            return Err(invalid(format!(
                "usable.edge_margin_mm {} must be zero or more",
                u.edge_margin_mm
            )));
        }
        if 2.0 * u.edge_margin_mm >= u.x_mm.min(u.y_mm) {
            return Err(invalid(format!(
                "usable.edge_margin_mm {} leaves no area to print on",
                u.edge_margin_mm
            )));
        }
        for zone in &u.exclusion_zones {
            if zone.name.trim().is_empty() {
                return Err(invalid("an exclusion zone has no name".into()));
            }
            let numbers = [zone.x_min_mm, zone.y_min_mm, zone.x_max_mm, zone.y_max_mm];
            if numbers.iter().any(|v| !v.is_finite()) {
                return Err(invalid(format!(
                    "exclusion zone {:?} has a corner that is not a number",
                    zone.name
                )));
            }
            if zone.x_min_mm >= zone.x_max_mm || zone.y_min_mm >= zone.y_max_mm {
                return Err(invalid(format!(
                    "exclusion zone {:?} needs its minimum below its maximum on X and Y",
                    zone.name
                )));
            }
            if zone.x_min_mm < 0.0
                || zone.y_min_mm < 0.0
                || zone.x_max_mm > u.x_mm
                || zone.y_max_mm > u.y_mm
            {
                return Err(invalid(format!(
                    "exclusion zone {:?} reaches outside the usable area of {} x {} mm",
                    zone.name, u.x_mm, u.y_mm
                )));
            }
        }

        if self.nozzles.is_empty() {
            return Err(invalid("the profile lists no nozzle".into()));
        }
        for (i, n) in self.nozzles.iter().enumerate() {
            positive("nozzles.diameter_mm", n.diameter_mm).map_err(invalid)?;
            if self.nozzles[..i]
                .iter()
                .any(|m| m.material == n.material && m.diameter_mm == n.diameter_mm)
            {
                return Err(invalid(format!(
                    "the {} mm {:?} nozzle is listed twice",
                    n.diameter_mm, n.material
                )));
            }
        }
        let included = self.nozzles.iter().filter(|n| n.included).count();
        if included != 1 {
            return Err(invalid(format!(
                "exactly one nozzle ships with the printer, and {included} are marked included"
            )));
        }

        if self.plates.is_empty() {
            return Err(invalid("the profile lists no plate".into()));
        }
        let mut plate_ids = BTreeSet::new();
        for p in &self.plates {
            if !is_word_list(&p.id, '_') {
                return Err(invalid(format!(
                    "plate id {:?} must be lowercase words joined by underscores",
                    p.id
                )));
            }
            if p.name.trim().is_empty() {
                return Err(invalid(format!("plate {:?} has no name", p.id)));
            }
            if !plate_ids.insert(p.id.as_str()) {
                return Err(invalid(format!("plate {:?} is listed twice", p.id)));
            }
        }
        let included = self.plates.iter().filter(|p| p.included).count();
        if included != 1 {
            return Err(invalid(format!(
                "exactly one plate ships with the printer, and {included} are marked included"
            )));
        }

        self.check_sources().map_err(invalid)
    }

    /// The nozzle that ships with the printer. A valid profile has one.
    pub fn included_nozzle(&self) -> Option<&Nozzle> {
        self.nozzles.iter().find(|n| n.included)
    }

    /// The plate that ships with the printer. A valid profile has one.
    pub fn included_plate(&self) -> Option<&Plate> {
        self.plates.iter().find(|p| p.included)
    }

    /// The nozzle of this diameter and material, if the printer takes it.
    pub fn nozzle(&self, diameter_mm: f64, material: NozzleMaterial) -> Option<&Nozzle> {
        self.nozzles
            .iter()
            .find(|n| n.material == material && n.diameter_mm == diameter_mm)
    }

    /// The plate with this id, if the printer takes it.
    pub fn plate(&self, id: &str) -> Option<&Plate> {
        self.plates.iter().find(|p| p.id == id)
    }

    /// Every group's citations, named as the TOML names the group.
    fn citations(&self) -> Vec<(String, &[String])> {
        let mut all: Vec<(String, &[String])> = vec![
            ("build_volume".into(), &self.build_volume.cite),
            ("usable".into(), &self.usable.cite),
            ("enclosure".into(), &self.enclosure.cite),
        ];
        for zone in &self.usable.exclusion_zones {
            all.push((format!("exclusion zone {:?}", zone.name), &zone.cite));
        }
        for n in &self.nozzles {
            all.push((
                format!("the {} mm {:?} nozzle", n.diameter_mm, n.material),
                &n.cite,
            ));
        }
        for p in &self.plates {
            all.push((format!("plate {:?}", p.id), &p.cite));
        }
        all
    }

    fn check_sources(&self) -> Result<(), String> {
        for (key, s) in &self.sources {
            if s.title.trim().is_empty() {
                return Err(format!("source {key:?} has no title"));
            }
            if !s.url.starts_with("https://") || s.url.len() <= "https://".len() {
                return Err(format!("source {key:?} needs an https:// address"));
            }
            if !is_date(&s.checked) {
                return Err(format!(
                    "source {key:?} needs the day it was checked as YYYY-MM-DD, not {:?}",
                    s.checked
                ));
            }
        }
        let mut cited = BTreeSet::new();
        for (group, cite) in self.citations() {
            if cite.is_empty() {
                return Err(format!("{group} cites no source"));
            }
            for key in cite {
                if !self.sources.contains_key(key) {
                    return Err(format!(
                        "{group} cites {key:?}, which sources does not list"
                    ));
                }
                cited.insert(key.as_str());
            }
        }
        if let Some(unused) = self.sources.keys().find(|k| !cited.contains(k.as_str())) {
            return Err(format!("source {unused:?} is listed but nothing cites it"));
        }
        Ok(())
    }
}

/// A length that must be a finite number above zero.
fn positive(field: &str, value: f64) -> Result<(), String> {
    if value.is_finite() && value > 0.0 {
        Ok(())
    } else {
        Err(format!("{field} must be a number above zero, not {value}"))
    }
}

/// Lowercase ASCII words of letters and digits, joined by `sep`.
fn is_word_list(s: &str, sep: char) -> bool {
    !s.is_empty()
        && s.split(sep).all(|word| {
            !word.is_empty()
                && word
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

/// A day of the Gregorian calendar written as `YYYY-MM-DD`. Whether the
/// day lies in the past is not checked: profile code reads no clock
/// (.claude/rules/rust.md).
fn is_date(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    let [year, month, day] = parts.as_slice() else {
        return false;
    };
    let digits = |p: &str, n: usize| p.len() == n && p.chars().all(|c| c.is_ascii_digit());
    if !(digits(year, 4) && digits(month, 2) && digits(day, 2)) {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        year.parse::<u32>(),
        month.parse::<u32>(),
        day.parse::<u32>(),
    ) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

#[cfg(test)]
mod tests {
    use super::*;

    const P1S: &str = include_str!("../data/printers/bambu-lab-p1s.toml");

    fn p1s() -> PrinterProfile {
        PrinterProfile::parse("bambu-lab-p1s.toml", P1S).unwrap()
    }

    fn message(profile: &PrinterProfile) -> String {
        match profile.validate() {
            Err(Error::Invalid { message, .. }) => message,
            other => panic!("expected an invalid profile, got {other:?}"),
        }
    }

    #[test]
    fn the_shipped_profile_is_valid() {
        let p = p1s();
        assert_eq!(p.validate(), Ok(()));
        let nozzle = p.included_nozzle().unwrap();
        assert_eq!(nozzle.diameter_mm, 0.4);
        assert_eq!(nozzle.material, NozzleMaterial::StainlessSteel);
        assert_eq!(p.included_plate().unwrap().id, "textured_pei");
    }

    #[test]
    fn looks_up_nozzles_and_plates() {
        let p = p1s();
        assert!(p.nozzle(0.6, NozzleMaterial::HardenedSteel).is_some());
        assert!(p.nozzle(0.2, NozzleMaterial::HardenedSteel).is_none());
        assert_eq!(
            p.plate("engineering").unwrap().name,
            "Bambu Engineering Plate"
        );
        assert!(p.plate("glass").is_none());
    }

    #[test]
    fn a_profile_that_does_not_parse_names_itself() {
        let err = PrinterProfile::parse("broken.toml", "id = ").unwrap_err();
        assert!(matches!(err, Error::Parse { ref profile, .. } if profile == "broken.toml"));
    }

    #[test]
    fn unknown_fields_are_refused() {
        let text = P1S.replace(
            "vendor = \"Bambu Lab\"",
            "vendor = \"Bambu Lab\"\ncolour = \"grey\"",
        );
        let err = PrinterProfile::parse("p1s", &text).unwrap_err();
        assert!(matches!(err, Error::Parse { .. }), "{err}");
    }

    #[test]
    fn another_schema_version_is_refused() {
        let mut p = p1s();
        p.schema_version = 2;
        assert!(message(&p).contains("schema_version is 2"));
    }

    #[test]
    fn the_id_is_lowercase_words_with_hyphens() {
        for bad in ["", "Bambu-P1S", "bambu_p1s", "bambu--p1s", "-p1s", "p1s-"] {
            let mut p = p1s();
            p.id = bad.into();
            assert!(message(&p).contains("lowercase words"), "{bad:?}");
        }
    }

    #[test]
    fn a_name_is_needed() {
        let mut p = p1s();
        p.name = " ".into();
        assert!(message(&p).contains("name and vendor"));
    }

    #[test]
    fn lengths_are_positive_and_finite() {
        for value in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let mut p = p1s();
            p.build_volume.z_mm = value;
            assert!(message(&p).contains("build_volume.z_mm"), "{value}");
            let mut p = p1s();
            p.usable.height_mm = value;
            assert!(message(&p).contains("usable.height_mm"), "{value}");
            let mut p = p1s();
            p.nozzles[1].diameter_mm = value;
            assert!(message(&p).contains("nozzles.diameter_mm"), "{value}");
        }
    }

    #[test]
    fn the_usable_area_fits_in_the_build_volume() {
        let mut p = p1s();
        p.usable.height_mm = 256.0;
        assert_eq!(
            p.validate(),
            Ok(()),
            "the usable height may equal the build height"
        );
        p.usable.height_mm = 256.5;
        assert!(message(&p).contains("larger than build_volume.z_mm"));

        let mut p = p1s();
        p.usable.x_mm = 257.0;
        assert!(message(&p).contains("usable.x_mm 257 is larger than build_volume.x_mm 256"));
    }

    #[test]
    fn the_edge_margin_leaves_room_to_print() {
        let mut p = p1s();
        p.usable.edge_margin_mm = -0.1;
        assert!(message(&p).contains("zero or more"));
        p.usable.edge_margin_mm = 128.0;
        assert!(message(&p).contains("leaves no area"));
        p.usable.edge_margin_mm = 5.0;
        assert_eq!(p.validate(), Ok(()));
    }

    #[test]
    fn exclusion_zones_are_rectangles_inside_the_usable_area() {
        let mut p = p1s();
        p.usable.exclusion_zones[0].x_max_mm = 0.0;
        assert!(message(&p).contains("minimum below its maximum"));

        let mut p = p1s();
        p.usable.exclusion_zones[0].y_min_mm = -1.0;
        assert!(message(&p).contains("outside the usable area"));

        let mut p = p1s();
        p.usable.exclusion_zones[0].x_max_mm = 256.5;
        assert!(message(&p).contains("outside the usable area"));

        let mut p = p1s();
        p.usable.exclusion_zones[0].x_max_mm = f64::NAN;
        assert!(message(&p).contains("not a number"));

        let mut p = p1s();
        p.usable.exclusion_zones[0].name = String::new();
        assert!(message(&p).contains("no name"));

        let mut p = p1s();
        p.usable.exclusion_zones.clear();
        assert_eq!(p.validate(), Ok(()), "a printer may have no exclusion zone");
    }

    #[test]
    fn nozzles_are_listed_once_and_one_ships() {
        let mut p = p1s();
        let twin = p.nozzles[2].clone();
        p.nozzles.push(twin);
        assert!(message(&p).contains("listed twice"));

        let mut p = p1s();
        p.nozzles[1].included = true;
        assert!(message(&p).contains("2 are marked included"));

        let mut p = p1s();
        p.nozzles[0].included = false;
        assert!(message(&p).contains("0 are marked included"));

        let mut p = p1s();
        p.nozzles.clear();
        assert!(message(&p).contains("no nozzle"));
    }

    #[test]
    fn plates_are_listed_once_and_one_ships() {
        let mut p = p1s();
        let twin = p.plates[1].clone();
        p.plates.push(twin);
        assert!(message(&p).contains("listed twice"));

        let mut p = p1s();
        p.plates[0].included = false;
        assert!(message(&p).contains("0 are marked included"));

        let mut p = p1s();
        p.plates[0].id = "Textured PEI".into();
        assert!(message(&p).contains("underscores"));

        let mut p = p1s();
        p.plates[0].name = String::new();
        assert!(message(&p).contains("has no name"));

        let mut p = p1s();
        p.plates.clear();
        assert!(message(&p).contains("no plate"));
    }

    #[test]
    fn every_group_cites_a_listed_source() {
        let mut p = p1s();
        p.usable.cite.clear();
        assert_eq!(message(&p), "usable cites no source");

        let mut p = p1s();
        p.plates[4].cite = vec!["forum".into()];
        assert!(message(&p).contains("cites \"forum\", which sources does not list"));

        let mut p = p1s();
        p.usable.exclusion_zones[0].cite.clear();
        assert!(message(&p).contains("exclusion zone \"Filament cutter stopper\" cites no source"));

        let mut p = p1s();
        p.nozzles[0].cite.clear();
        assert!(message(&p).contains("nozzle cites no source"));
    }

    #[test]
    fn every_listed_source_is_cited() {
        let mut p = p1s();
        p.sources.insert(
            "spare".into(),
            Source {
                title: "Unused".into(),
                url: "https://example.org".into(),
                checked: "2026-12-19".into(),
            },
        );
        assert!(message(&p).contains("\"spare\" is listed but nothing cites it"));
    }

    #[test]
    fn a_source_has_a_title_an_https_address_and_a_day() {
        let mut p = p1s();
        p.sources.get_mut("supertack").unwrap().url = "http://wiki.bambulab.com".into();
        assert!(message(&p).contains("https://"));

        let mut p = p1s();
        p.sources.get_mut("supertack").unwrap().url = "https://".into();
        assert!(message(&p).contains("https://"));

        let mut p = p1s();
        p.sources.get_mut("supertack").unwrap().title = String::new();
        assert!(message(&p).contains("no title"));

        for bad in [
            "19.12.2026",
            "2026-13-01",
            "2026-12-00",
            "2026-1-19",
            "2026-12-19x",
            "",
        ] {
            let mut p = p1s();
            p.sources.get_mut("supertack").unwrap().checked = bad.into();
            assert!(message(&p).contains("YYYY-MM-DD"), "{bad:?}");
        }
    }

    #[test]
    fn dates_and_word_lists() {
        assert!(is_date("2026-12-19"));
        assert!(is_date("2026-01-31"));
        assert!(is_date("2028-02-29"), "a leap year");
        assert!(is_date("2000-02-29"), "a leap year by the 400-year rule");
        assert!(!is_date("2026-02-29"));
        assert!(
            !is_date("2100-02-29"),
            "not a leap year by the 100-year rule"
        );
        assert!(!is_date("2026-02-31"));
        assert!(!is_date("2026-04-31"));
        assert!(!is_date("2026-12-32"));
        assert!(!is_date("2026-12"));
        assert!(!is_date("2026-12-19-1"));
        assert!(is_word_list("bambu-lab-p1s", '-'));
        assert!(is_word_list("cool_supertack", '_'));
        assert!(!is_word_list("cool-supertack", '_'));
    }
}

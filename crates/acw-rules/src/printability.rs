//! The limits of the printability checks (F-504): the rules a check turns
//! into finished numbers with the part's target, before the geometry
//! worker measures against them (AD-04).
//!
//! The rules ship as `data/printability.toml`, compiled into the app.
//! Every group of values cites its sources, as materials and printer
//! profiles do. The minimum wall is the material's own (F-502); these
//! rules say which faces are walls, how thin a detail may be against the
//! nozzle, and how the ways to lay a part down are scored
//! ([`crate::orientation`]).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::orientation::OrientationRules;
use crate::source::{Source, check_citations};

/// The version of the file layout this crate reads.
pub const SCHEMA_VERSION: u32 = 1;

/// The file, as it ships.
const TEXT: &str = include_str!("../data/printability.toml");
const LABEL: &str = "printability.toml";

/// The rules of the printability checks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Printability {
    pub schema_version: u32,
    pub overhang: Overhang,
    pub walls: Walls,
    pub smallest_feature: SmallestFeature,
    pub orientation: OrientationRules,
    #[serde(default)]
    pub sources: BTreeMap<String, Source>,
}

/// Which faces the minimum wall and the smallest feature measure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Walls {
    /// How far a wall may lean from the vertical, in degrees. A face that
    /// leans further is a floor or a roof.
    pub max_lean_deg: f64,
    pub cite: Vec<String>,
}

/// The thinnest detail that prints.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SmallestFeature {
    /// In diameters of the target's nozzle.
    pub nozzles: f64,
    pub cite: Vec<String>,
}

/// How steep a face may overhang before it needs support.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Overhang {
    /// Degrees from the vertical: a wall is 0, a ceiling 90.
    pub max_deg: f64,
    pub cite: Vec<String>,
}

impl Printability {
    /// Read and check the rules in `text`; `label` names the file in errors.
    pub fn parse(label: &str, text: &str) -> Result<Self, Error> {
        let rules: Self = toml::from_str(text).map_err(|e| Error::Printability {
            file: label.to_string(),
            message: format!("does not parse: {}", e.message()),
        })?;
        rules.validate(label)?;
        Ok(rules)
    }

    /// The rules keep their layout version, their ranges and their sources.
    pub fn validate(&self, label: &str) -> Result<(), Error> {
        let invalid = |message: String| Error::Printability {
            file: label.to_string(),
            message,
        };
        if self.schema_version != SCHEMA_VERSION {
            return Err(invalid(format!(
                "schema_version is {}; this version reads {SCHEMA_VERSION}",
                self.schema_version
            )));
        }
        let max = self.overhang.max_deg;
        // 0 would flag every face that looks down at all, 90 none.
        if !(max.is_finite() && max > 0.0 && max < 90.0) {
            return Err(invalid(format!(
                "overhang.max_deg must lie above 0 and below 90 degrees, not {max}"
            )));
        }
        let lean = self.walls.max_lean_deg;
        // 0 would measure only plumb faces, 90 floors and roofs too.
        if !(lean.is_finite() && lean > 0.0 && lean < 90.0) {
            return Err(invalid(format!(
                "walls.max_lean_deg must lie above 0 and below 90 degrees, not {lean}"
            )));
        }
        let nozzles = self.smallest_feature.nozzles;
        // No slicer draws a line much under half its nozzle, or needs more
        // than a few to draw a detail.
        if !(nozzles.is_finite() && (0.5..=4.0).contains(&nozzles)) {
            return Err(invalid(format!(
                "smallest_feature.nozzles must lie from 0.5 to 4, not {nozzles}"
            )));
        }
        self.orientation.validate().map_err(invalid)?;
        check_citations(
            &self.sources,
            &[
                ("overhang".to_string(), self.overhang.cite.as_slice()),
                ("walls".to_string(), self.walls.cite.as_slice()),
                (
                    "smallest_feature".to_string(),
                    self.smallest_feature.cite.as_slice(),
                ),
                ("orientation".to_string(), self.orientation.cite.as_slice()),
            ],
        )
        .map_err(invalid)
    }
}

/// The rules that ship with the app. The file is part of the app, and the
/// tests read it, so an error here means a broken build.
pub fn builtin() -> Result<Printability, Error> {
    Printability::parse(LABEL, TEXT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_rules_read_and_cite_their_sources() {
        let rules = builtin().unwrap();
        assert_eq!(rules.overhang.max_deg, 45.0);
        assert_eq!(rules.overhang.cite, ["prusa-modeling"]);
        assert_eq!(rules.walls.max_lean_deg, 45.0);
        assert_eq!(rules.smallest_feature.nozzles, 1.0);
        assert_eq!(rules.smallest_feature.cite, ["prusa-thin-walls"]);
        assert!(rules.sources["prusa-modeling"].url.starts_with("https://"));
        assert!(
            rules.sources["prusa-thin-walls"]
                .url
                .starts_with("https://")
        );
    }

    #[test]
    fn a_wall_lean_or_a_feature_size_outside_its_range_is_refused() {
        for bad in ["0.0", "90.0", "nan"] {
            let err = with("max_lean_deg = 45.0", &format!("max_lean_deg = {bad}")).unwrap_err();
            assert!(
                err.to_string()
                    .contains("walls.max_lean_deg must lie above 0"),
                "{bad}: {err}"
            );
        }
        for bad in ["0.4", "4.5", "inf"] {
            let err = with("nozzles = 1.0", &format!("nozzles = {bad}")).unwrap_err();
            assert!(
                err.to_string()
                    .contains("smallest_feature.nozzles must lie from 0.5 to 4"),
                "{bad}: {err}"
            );
        }
        assert!(with("nozzles = 1.0", "nozzles = 0.5").is_ok());
    }

    fn with(old: &str, new: &str) -> Result<Printability, Error> {
        assert!(TEXT.contains(old), "{old:?} is not in the file");
        Printability::parse("test.toml", &TEXT.replace(old, new))
    }

    #[test]
    fn an_overhang_limit_outside_its_range_is_refused() {
        for bad in ["0.0", "90.0", "-5.0", "nan", "inf"] {
            let err = with("max_deg = 45.0", &format!("max_deg = {bad}")).unwrap_err();
            assert!(
                err.to_string()
                    .contains("overhang.max_deg must lie above 0 and below 90"),
                "{bad}: {err}"
            );
        }
        // Either side of the edges is fine.
        assert!(with("max_deg = 45.0", "max_deg = 0.5").is_ok());
        assert!(with("max_deg = 45.0", "max_deg = 89.5").is_ok());
    }

    #[test]
    fn uncited_or_unknown_sources_and_other_layouts_are_refused() {
        let err = with("cite = [\"prusa-modeling\"]", "cite = []").unwrap_err();
        assert!(
            err.to_string().contains("overhang cites no source"),
            "{err}"
        );
        let err = with("cite = [\"prusa-modeling\"]", "cite = [\"guess\"]").unwrap_err();
        assert!(
            err.to_string().contains("which sources does not list"),
            "{err}"
        );
        let err = with("schema_version = 1", "schema_version = 2").unwrap_err();
        assert!(err.to_string().contains("this version reads 1"), "{err}");
        let err = with("max_deg = 45.0", "max_deg = 45.0\nmin_deg = 5.0").unwrap_err();
        assert!(
            err.to_string()
                .starts_with("printability rules test.toml: does not parse"),
            "{err}"
        );
    }
}

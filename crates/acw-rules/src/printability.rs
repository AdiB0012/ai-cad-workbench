//! The limits of the printability checks (F-504): the rules a check turns
//! into finished numbers with the part's target, before the geometry
//! worker measures against them (AD-04).
//!
//! The rules ship as `data/printability.toml`, compiled into the app.
//! Every group of values cites its sources, as materials and printer
//! profiles do. The minimum wall is the material's own (F-502); these
//! rules say what hangs over too far, which faces are walls, how thin a
//! detail, how small a text and how fine the teeth of a gear may be against
//! the nozzle, which corners are sharp, and how the ways to lay a part down are scored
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
    pub horizontal_hole: HorizontalHole,
    pub bridge: Bridge,
    pub ledge: Ledge,
    pub island: Island,
    pub walls: Walls,
    pub smallest_feature: SmallestFeature,
    pub sharp_corner: SharpCorner,
    pub corner_rounding: CornerRounding,
    pub foot_chamfer: FootChamfer,
    pub text: TextRules,
    pub tooth: ToothRules,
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

/// How wide a round hole may be that prints on its side.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HorizontalHole {
    /// The widest diameter that needs no support, in mm.
    pub max_d_mm: f64,
    pub cite: Vec<String>,
}

/// How far a level roof may reach from one side that holds it to the other.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bridge {
    /// The longest span that needs no support, in mm.
    pub max_span_mm: f64,
    pub cite: Vec<String>,
}

/// How far a ledge may jut out over what holds it, in diameters of the
/// target's nozzle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ledge {
    /// One whose edge ends on the part, as on one side of it.
    pub nozzles: f64,
    /// One whose edge hangs free all round.
    pub rim_nozzles: f64,
    pub cite: Vec<String>,
}

/// When a place of a part starts in mid-air.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Island {
    /// The widest gap under it that closes as it prints, in thinnest layers
    /// of the target's nozzle.
    pub gap_layers: f64,
    pub cite: Vec<String>,
}

/// Which inside corners are sharp.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharpCorner {
    /// How far the surface may turn at an edge, in degrees.
    pub max_turn_deg: f64,
    pub cite: Vec<String>,
}

/// How a sharp inside corner is rounded (F-505).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CornerRounding {
    /// The radius, as a share of the thinner wall that meets there.
    pub wall_share: f64,
    /// How wide a ring stays flat round a hole for a washer, in diameters of
    /// the hole.
    pub washer_share: f64,
    /// The least radius worth having, in diameters of the target's nozzle.
    pub least_nozzles: f64,
    pub cite: Vec<String>,
}

/// The bevel along the outer edges a part stands on (F-505).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FootChamfer {
    /// In diameters of the target's nozzle.
    pub nozzles: f64,
    /// How far the wall above the edge may lean from the vertical, in degrees.
    pub max_lean_deg: f64,
    /// How much of what lies on the plate the chamfer may take away.
    pub max_contact_share: f64,
    pub cite: Vec<String>,
}

/// The smallest text that prints so it can be read (ACW-99).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextRules {
    /// How wide the text's thinnest detail must be, a stroke or a hole, in
    /// diameters of the target's nozzle.
    pub detail_nozzles: f64,
    pub cite: Vec<String>,
}

/// The finest teeth of a gear that print well (F-410).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToothRules {
    /// The least module, in diameters of the target's nozzle.
    pub module_nozzles: f64,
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
        // Each limit within what a print could ever do: a slip by a factor
        // of ten is refused.
        for (name, value, most) in [
            (
                "horizontal_hole.max_d_mm",
                self.horizontal_hole.max_d_mm,
                50.0,
            ),
            ("bridge.max_span_mm", self.bridge.max_span_mm, 100.0),
            ("ledge.nozzles", self.ledge.nozzles, 5.0),
            // An edge that nothing holds is held no better than another.
            (
                "ledge.rim_nozzles",
                self.ledge.rim_nozzles,
                self.ledge.nozzles,
            ),
            ("island.gap_layers", self.island.gap_layers, 5.0),
        ] {
            if !(value.is_finite() && value > 0.0 && value <= most) {
                return Err(invalid(format!(
                    "{name} must lie above 0 and up to {most}, not {value}"
                )));
            }
        }
        let turn = self.sharp_corner.max_turn_deg;
        // 0 would find an edge between any two faces, 90 no square corner.
        if !(turn.is_finite() && turn > 0.0 && turn < 90.0) {
            return Err(invalid(format!(
                "sharp_corner.max_turn_deg must lie above 0 and below 90 degrees, not {turn}"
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
        // No detail under half a nozzle can print, and one of ten nozzles
        // is no detail. A tooth is a module and a half thick.
        for (name, value, least, most) in [
            ("text.detail_nozzles", self.text.detail_nozzles, 0.5, 10.0),
            ("tooth.module_nozzles", self.tooth.module_nozzles, 0.5, 10.0),
            // More than the whole wall would fill the space between two.
            (
                "corner_rounding.wall_share",
                self.corner_rounding.wall_share,
                0.1,
                1.0,
            ),
            // No washer is narrower than its hole.
            (
                "corner_rounding.washer_share",
                self.corner_rounding.washer_share,
                1.0,
                4.0,
            ),
            (
                "corner_rounding.least_nozzles",
                self.corner_rounding.least_nozzles,
                0.5,
                10.0,
            ),
            // Wider, it is a chamfer that shows.
            ("foot_chamfer.nozzles", self.foot_chamfer.nozzles, 0.25, 4.0),
            (
                "foot_chamfer.max_lean_deg",
                self.foot_chamfer.max_lean_deg,
                1.0,
                40.0,
            ),
            // More than half leaves the part on tiptoe.
            (
                "foot_chamfer.max_contact_share",
                self.foot_chamfer.max_contact_share,
                0.01,
                0.5,
            ),
        ] {
            if !(value.is_finite() && (least..=most).contains(&value)) {
                return Err(invalid(format!(
                    "{name} must lie from {least} to {most}, not {value}"
                )));
            }
        }
        self.orientation.validate().map_err(invalid)?;
        check_citations(
            &self.sources,
            &[
                ("overhang".to_string(), self.overhang.cite.as_slice()),
                (
                    "horizontal_hole".to_string(),
                    self.horizontal_hole.cite.as_slice(),
                ),
                ("bridge".to_string(), self.bridge.cite.as_slice()),
                ("ledge".to_string(), self.ledge.cite.as_slice()),
                ("island".to_string(), self.island.cite.as_slice()),
                (
                    "sharp_corner".to_string(),
                    self.sharp_corner.cite.as_slice(),
                ),
                (
                    "corner_rounding".to_string(),
                    self.corner_rounding.cite.as_slice(),
                ),
                (
                    "foot_chamfer".to_string(),
                    self.foot_chamfer.cite.as_slice(),
                ),
                ("walls".to_string(), self.walls.cite.as_slice()),
                (
                    "smallest_feature".to_string(),
                    self.smallest_feature.cite.as_slice(),
                ),
                ("text".to_string(), self.text.cite.as_slice()),
                ("tooth".to_string(), self.tooth.cite.as_slice()),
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

    /// Every limit of what hangs over comes from a published source.
    #[test]
    fn holes_bridges_ledges_islands_and_corners_go_by_published_limits() {
        let rules = builtin().unwrap();
        assert_eq!(rules.horizontal_hole.max_d_mm, 6.35);
        assert_eq!(rules.bridge.max_span_mm, 10.0);
        assert_eq!(rules.ledge.nozzles, 2.0);
        assert_eq!(rules.ledge.rim_nozzles, 1.0);
        assert_eq!(rules.island.gap_layers, 1.0);
        assert_eq!(rules.sharp_corner.max_turn_deg, 45.0);
        for cited in [
            &rules.horizontal_hole.cite,
            &rules.bridge.cite,
            &rules.ledge.cite,
            &rules.island.cite,
            &rules.sharp_corner.cite,
        ] {
            assert!(!cited.is_empty());
            assert!(
                cited
                    .iter()
                    .all(|key| rules.sources[key].url.starts_with("https://"))
            );
        }
    }

    #[test]
    fn a_limit_no_print_could_have_is_refused() {
        for (was, name, bad) in [
            ("max_d_mm = 6.35", "horizontal_hole.max_d_mm", "0.0"),
            ("max_d_mm = 6.35", "horizontal_hole.max_d_mm", "63.5"),
            ("max_span_mm = 10.0", "bridge.max_span_mm", "-10.0"),
            ("max_span_mm = 10.0", "bridge.max_span_mm", "nan"),
            ("nozzles = 2.0", "ledge.nozzles", "20.0"),
            ("rim_nozzles = 1.0", "ledge.rim_nozzles", "0.0"),
            // Wider than a ledge that something holds.
            ("rim_nozzles = 1.0", "ledge.rim_nozzles", "2.1"),
            ("gap_layers = 1.0", "island.gap_layers", "inf"),
            ("max_turn_deg = 45.0", "sharp_corner.max_turn_deg", "90.0"),
        ] {
            let key = was.split(' ').next().unwrap();
            let err = with(was, &format!("{key} = {bad}")).unwrap_err();
            assert!(
                err.to_string()
                    .contains(&format!("{name} must lie above 0")),
                "{name} {bad}: {err}"
            );
        }
    }

    #[test]
    fn a_text_goes_by_published_limits() {
        let rules = builtin().unwrap();
        // 0.6 mm wide with the usual nozzle of 0.4 mm.
        assert!((rules.text.detail_nozzles * 0.4 - 0.6).abs() < 1e-12);
        assert_eq!(rules.text.cite.len(), 3);
        for bad in ["0.0", "nan", "11.0"] {
            let bad = format!("detail_nozzles = {bad}");
            let err = with("detail_nozzles = 1.5", &bad).unwrap_err().to_string();
            assert!(
                err.contains("text.detail_nozzles must lie from 0.5 to 10"),
                "{bad}: {err}"
            );
        }
    }

    #[test]
    fn a_tooth_goes_by_published_limits() {
        let rules = builtin().unwrap();
        // Module 1 with the usual nozzle of 0.4 mm.
        assert!((rules.tooth.module_nozzles * 0.4 - 1.0).abs() < 1e-12);
        assert_eq!(rules.tooth.cite.len(), 2);
        let err = with("module_nozzles = 2.5", "module_nozzles = 0.0").unwrap_err();
        assert!(err.to_string().contains("tooth.module_nozzles"), "{err}");
    }

    /// The chamfer and the radius an optimized part gets.
    #[test]
    fn a_bevel_and_a_rounding_go_by_published_sizes() {
        let rules = builtin().unwrap();
        // 0.4 mm with the usual nozzle, which every source allows.
        assert!((rules.foot_chamfer.nozzles * 0.4 - 0.4).abs() < 1e-12);
        assert_eq!(rules.foot_chamfer.cite.len(), 3);
        assert_eq!(rules.corner_rounding.wall_share, 0.5);
        // The ring for an M3 washer, 7 mm wide, round its 3.4 mm hole.
        assert!(rules.corner_rounding.washer_share * 3.4 >= 7.0);
        for (was, bad, says) in [
            (
                "wall_share = 0.5",
                "wall_share = 5.0",
                "corner_rounding.wall_share",
            ),
            (
                "washer_share = 2.1",
                "washer_share = 0.5",
                "corner_rounding.washer_share",
            ),
            (
                "least_nozzles = 1.0",
                "least_nozzles = nan",
                "corner_rounding.least_nozzles",
            ),
            (
                "max_contact_share = 0.25",
                "max_contact_share = 0.9",
                "foot_chamfer.max_contact_share",
            ),
            (
                "max_lean_deg = 20.0",
                "max_lean_deg = 45.0",
                "foot_chamfer.max_lean_deg",
            ),
        ] {
            let err = with(was, bad).unwrap_err().to_string();
            assert!(
                err.contains(&format!("{says} must lie from")),
                "{bad}: {err}"
            );
        }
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
            let err = with("\nnozzles = 1.0", &format!("\nnozzles = {bad}")).unwrap_err();
            assert!(
                err.to_string()
                    .contains("smallest_feature.nozzles must lie from 0.5 to 4"),
                "{bad}: {err}"
            );
        }
        assert!(with("\nnozzles = 1.0", "\nnozzles = 0.5").is_ok());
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

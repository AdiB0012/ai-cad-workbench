//! Where the limit of a check comes from (F-208): the published rule, the
//! nozzle and the print settings of the part's target, and the material.
//!
//! [`Limits`] holds the finished numbers a part is checked against. This
//! module says what each of them is made of, for the user who asks why a
//! wall has to be 0.84 mm thick. A test holds it against [`Limits`].

use acw_print::Target;
use acw_rules::printability::Printability;
use acw_rules::source::titles;
use acw_rules::worked::{Term, What, Worked};

use crate::{Check, Limits};

/// The limits `check` holds a part of `target` against, and what each is
/// made of. Empty for a check whose limit the target does not give, as
/// [`Limits::unknown`] says.
pub fn limits(check: Check, target: &Target, rules: &Printability) -> Vec<Worked> {
    let limits = Limits::of(target, None, rules);
    let from = |cite: &[String]| titles(&rules.sources, cite);
    // A value taken as it was published.
    let published = |name, value, cite: &[String]| {
        let term = Term::new(What::Published, 1.0, value).from(from(cite));
        Worked::sum(name, value, vec![term])
    };
    // So many diameters of the target's nozzle.
    let nozzles = |name, value, times, cite: &[String]| {
        let term = Term::new(What::Nozzle, times, target.nozzle.diameter_mm).from(from(cite));
        Worked::sum(name, value, vec![term])
    };
    let steepest = || published("max_deg", limits.overhang_max_deg, &rules.overhang.cite);
    match check {
        Check::Overhang => vec![
            steepest(),
            nozzles(
                "max_ledge_mm",
                limits.max_ledge_mm,
                rules.ledge.nozzles,
                &rules.ledge.cite,
            ),
        ],
        // The roof of a closed hollow is an overhang like any other.
        Check::TrappedVolume => vec![steepest()],
        Check::HorizontalHole => vec![published(
            "max_d_mm",
            limits.hole_max_d_mm,
            &rules.horizontal_hole.cite,
        )],
        Check::Bridge => vec![published(
            "max_span_mm",
            limits.bridge_max_span_mm,
            &rules.bridge.cite,
        )],
        Check::Island => {
            let times = rules.island.gap_layers;
            let layer = Term::new(What::Layer, times, limits.min_gap_mm / times);
            let layer = layer.from(from(&rules.island.cite));
            vec![Worked::sum("min_gap_mm", limits.min_gap_mm, vec![layer])]
        }
        Check::MinWall => {
            let (Ok(min_wall_mm), Some(settings)) = (limits.min_wall_mm, target.print_defaults())
            else {
                return Vec::new();
            };
            let wall = &target.material.min_wall;
            let mut sources = titles(&target.material.sources, &wall.cite);
            sources.extend(titles(&target.printer.sources, &settings.cite));
            let lines = f64::from(wall.perimeters);
            let line = Term::new(What::LineWidth, lines, settings.line_width_mm).from(sources);
            vec![Worked::sum("min_wall_mm", min_wall_mm, vec![line])]
        }
        Check::SmallestFeature => vec![nozzles(
            "smallest_mm",
            limits.smallest_feature_mm,
            rules.smallest_feature.nozzles,
            &rules.smallest_feature.cite,
        )],
        Check::TextSize => vec![nozzles(
            "detail_mm",
            limits.text_detail_mm,
            rules.text.detail_nozzles,
            &rules.text.cite,
        )],
        Check::ToothSize => vec![nozzles(
            "module_mm",
            limits.tooth_module_mm,
            rules.tooth.module_nozzles,
            &rules.tooth.cite,
        )],
        Check::SharpCorner => vec![published(
            "max_turn_deg",
            limits.corner_max_turn_deg,
            &rules.sharp_corner.cite,
        )],
        Check::BuildVolume => {
            let usable = &target.printer.usable;
            // NF-12: an imported printer's sources are the words of a
            // slicer's file.
            let sources = match target.printer.imported {
                Some(_) => Vec::new(),
                None => titles(&target.printer.sources, &usable.cite),
            };
            let most = usable.fit([0.0; 3]).limit_mm;
            let axes = ["x_mm", "y_mm", "z_mm"].into_iter().zip(most);
            axes.map(|(name, value)| {
                let term = Term::new(What::Published, 1.0, value).from(sources.clone());
                Worked::sum(name, value, vec![term])
            })
            .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules;
    use acw_print::Catalog;

    fn target(nozzle_mm: f64) -> Target {
        let catalog = Catalog::builtin().unwrap();
        let selection = catalog.default_selection("bambu-lab-p1s").unwrap();
        let mut target = catalog.resolve(&selection).unwrap();
        target.nozzle.diameter_mm = nozzle_mm;
        target
    }

    #[test]
    fn every_limit_adds_up_and_names_its_source() {
        for nozzle_mm in [0.4, 0.6] {
            let target = target(nozzle_mm);
            for check in Check::ALL {
                let all = limits(check, &target, rules().unwrap());
                assert!(!all.is_empty(), "{check}");
                for limit in all {
                    let sum: f64 = limit.terms.iter().map(|t| t.times * t.value).sum();
                    assert!((sum - limit.value).abs() < 1e-3, "{limit:?}");
                    assert!(
                        limit.terms.iter().all(|t| !t.sources.is_empty()),
                        "{limit:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_minimum_wall_is_the_materials_perimeters_on_the_nozzle() {
        let all = limits(Check::MinWall, &target(0.4), rules().unwrap());
        assert_eq!(all[0].name, "min_wall_mm");
        assert_eq!(all[0].value, 0.84);
        let line = &all[0].terms[0];
        assert_eq!(
            (line.what, line.times, line.value),
            (What::LineWidth, 2.0, 0.42)
        );

        let mut imported = target(0.4);
        imported.printer.print_defaults.clear();
        assert!(limits(Check::MinWall, &imported, rules().unwrap()).is_empty());
    }
}

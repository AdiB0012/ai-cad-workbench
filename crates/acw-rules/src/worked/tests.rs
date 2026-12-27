use super::*;
use crate::fit::{Calibration, FitClass, builtin};
use crate::hole::hole as sized;
use crate::joint::{PinKind, pin as pin_size};
use crate::snap::catch as catch_size;
use crate::standard::{self, builtin as parts};

fn pla() -> FitTable {
    fit::default_table("bambu-lab-p1s", "pla").unwrap().unwrap()
}

/// What the terms add up to.
fn total(worked: &Worked) -> f64 {
    worked.terms.iter().map(|t| t.times * t.value).sum()
}

/// A sum of rounded terms against a number kept to the micrometre.
fn adds_up(worked: &Worked) {
    assert!(
        (total(worked) - worked.value).abs() < 0.000_75,
        "{worked:?} adds up to {}",
        total(worked)
    );
}

#[test]
fn every_hole_by_kind_adds_up() {
    let parts = parts().unwrap();
    let threads = parts.threads();
    let mut seen = 0;
    for fits in builtin().unwrap() {
        for material in fits.materials.keys() {
            let default = fits.table(material).unwrap();
            // A correction of the feature's own changes one value alone.
            let corrected = default.with_value(FitValue::HoleShrink, 4.0, 0.2513);
            for table in [default, corrected] {
                let names = |kind| -> Vec<&str> {
                    match kind {
                        HoleKind::HeatInsert => {
                            parts.inserts().into_iter().map(|(n, _)| n).collect()
                        }
                        HoleKind::BearingSeat => {
                            parts.bearings().into_iter().map(|(n, _)| n).collect()
                        }
                        _ => threads.iter().map(|(n, _)| *n).collect(),
                    }
                };
                for kind in [
                    HoleKind::Clearance,
                    HoleKind::HeatInsert,
                    HoleKind::Tapped,
                    HoleKind::CaptiveNut,
                    HoleKind::BearingSeat,
                ] {
                    for name in names(kind) {
                        // A bearing without a shoulder has no seat.
                        let Ok(size) = sized(parts, kind, name, &table) else {
                            continue;
                        };
                        let worked = hole(&size, parts, &table).unwrap();
                        // Every number the hole is drilled with is there.
                        let numbers = 1
                            + usize::from(size.depth_mm.is_some())
                            + 2 * usize::from(size.nut.is_some())
                            + usize::from(size.opening_d_mm.is_some());
                        assert_eq!(worked.len(), numbers, "{size:?}");
                        for number in &worked {
                            assert!(!number.terms.is_empty(), "{number:?}");
                            adds_up(number);
                        }
                        seen += 1;
                    }
                }
            }
        }
    }
    assert!(seen > 100, "{seen}");
}

#[test]
fn an_insert_names_its_maker_and_the_row() {
    let parts = parts().unwrap();
    let size = sized(parts, HoleKind::HeatInsert, "M3", &pla()).unwrap();
    let worked = hole(&size, parts, &pla()).unwrap();
    let diameter = &worked[0];
    assert_eq!((diameter.name, diameter.value), ("diameter_mm", 4.404));
    let terms: Vec<(What, f64, f64)> = diameter
        .terms
        .iter()
        .map(|t| (t.what, t.times, t.value))
        .collect();
    assert_eq!(
        terms,
        [(What::InsertHole, 1.0, 4.0), (What::HoleShrink, 2.0, 0.202)]
    );
    assert!(!diameter.terms[0].sources.is_empty());

    let row = row(FitValue::HoleShrink, size.held_mm, &pla()).unwrap();
    assert_eq!(
        (row.table_mm, row.per_side_mm, row.at_mm),
        (0.186, 0.202, Some(4.0))
    );
    assert!(!row.sources.is_empty());
}

#[test]
fn a_row_of_the_users_own_has_no_published_source() {
    let mut mine = pla();
    mine.calibration = Calibration::Calibrated;
    let loose = |table: &FitTable| row(FitValue::Loose, 3.0, table).unwrap();
    assert_eq!(loose(&mine).at_mm, None);
    assert_eq!(loose(&mine).stand_in, None);
    assert!(loose(&mine).sources.is_empty());

    // A calibration without the steel pin still cites the default hole
    // shrink, and not one the peg has narrowed down (ACW-230).
    for (stand_in, cited) in [(StandIn::Default, true), (StandIn::PegRoom, false)] {
        mine.not_measured.insert(FitValue::HoleShrink, stand_in);
        let shrink = row(FitValue::HoleShrink, 4.0, &mine).unwrap();
        assert_eq!(shrink.stand_in, Some(stand_in));
        assert_eq!(!shrink.sources.is_empty(), cited);
    }

    // A corrected table keeps the sources of the rows it did not correct,
    // and a project that pinned another default does not cite today's.
    let mut corrected = pla();
    corrected.calibration = Calibration::Corrected;
    corrected.loose_mm = 0.45;
    assert!(loose(&corrected).sources.is_empty());
    let sliding = row(FitValue::Sliding, 3.0, &corrected).unwrap();
    assert!(!sliding.sources.is_empty());
}

#[test]
fn a_joint_adds_its_fit_to_the_size_the_design_gives() {
    let table = pla();
    for (fit, what) in [
        (FitClass::Press, What::Press),
        (FitClass::Sliding, What::Sliding),
        (FitClass::Loose, What::Loose),
    ] {
        let size = pin_size(
            PinKind::Alignment,
            PinEnd::Hole,
            4.0,
            6.0,
            fit,
            Some(&table),
        )
        .unwrap();
        let worked = pin(&size, &table);
        let names: Vec<&str> = worked.iter().map(|w| w.name).collect();
        assert_eq!(names, ["diameter_mm", "length_mm", "chamfer_mm"]);
        assert_eq!(worked[0].terms[0].value, 4.0);
        assert_eq!(worked[0].terms[1].what, what);
        assert_eq!(worked[1].terms[0].value, 6.0);
        worked[..2].iter().for_each(adds_up);

        let size = catch_size(6.0, 1.2, fit, Some(&table)).unwrap();
        let worked = catch(&size, &table);
        assert_eq!(worked[0].terms[0].value, 6.0);
        assert_eq!(worked[2].terms[0].value, 1.2);
        adds_up(&worked[0]);
        adds_up(&worked[2]);
        assert!(worked[1].terms.is_empty());
    }
    let own = pin_size(PinKind::Joint, PinEnd::Pin, 4.0, 6.0, FitClass::Press, None).unwrap();
    assert!(pin(&own, &table).is_empty());
}

#[test]
fn every_standard_size_names_a_source() {
    let parts = standard::builtin().unwrap();
    for (_, thread) in parts.threads() {
        assert!(!parts.thread_sources(thread).is_empty());
    }
    for (_, nut) in parts.nuts(NutStyle::Hex) {
        assert!(!parts.nut_sources(nut).is_empty());
    }
    for (_, insert) in parts.inserts() {
        assert!(!parts.insert_sources(insert).is_empty());
    }
    for (_, bearing) in parts.bearings() {
        assert!(!parts.bearing_sources(bearing).is_empty());
    }
}

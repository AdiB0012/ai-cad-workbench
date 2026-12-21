//! The default fit tables hold the values their sources publish (F-501).
//! Each expected value below was read from the source the tables cite, on
//! the day the source records as checked. A change to a default value has
//! to change this test too, which keeps the data and its sources in step.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use acw_rules::fit::{Calibration, FitTable, builtin, builtin_printers, default_table};

const PRINTERS: [&str; 2] = ["bambu-lab-p1p", "bambu-lab-p1s"];

/// The built-in materials, in key order.
const MATERIALS: [&str; 7] = ["abs", "asa", "pa", "pa-cf", "petg", "pla", "tpu"];

fn table(printer: &str, material: &str) -> FitTable {
    default_table(printer, material).unwrap().unwrap()
}

#[test]
fn both_p1_printers_ship_tables_for_the_seven_materials() {
    assert_eq!(builtin_printers().collect::<Vec<_>>(), PRINTERS);
    for fits in builtin().unwrap() {
        let materials: Vec<&str> = fits.materials.keys().map(String::as_str).collect();
        assert_eq!(materials, MATERIALS, "{}", fits.printer);
    }
}

#[test]
fn every_default_is_uncalibrated() {
    for fits in builtin().unwrap() {
        for material in fits.materials.keys() {
            let t = fits.table(material).unwrap();
            assert_eq!(t.calibration, Calibration::Uncalibrated);
            assert_eq!(
                t.fit_source(),
                format!("default:{}/{material}", fits.printer)
            );
        }
    }
}

#[test]
fn press_is_the_middle_of_sovols_range() {
    // Sovol, "FDM 3D Printing Tolerances & Clearances": a press fit
    // starts at 0.05 to 0.15 mm per side.
    for printer in PRINTERS {
        for material in MATERIALS {
            assert_eq!(
                table(printer, material).press_mm,
                0.10,
                "{printer} {material}"
            );
        }
    }
}

#[test]
fn sliding_is_the_middle_of_sovols_range_for_the_material() {
    // Same page: a sliding fit starts at 0.2 to 0.3 mm per side; per
    // material, PLA 0.15 to 0.25, PETG 0.2 to 0.3 and ASA 0.25 to 0.35 mm.
    // It names no other material, which takes the general range.
    let expected = [
        ("pla", 0.20),
        ("petg", 0.25),
        ("asa", 0.30),
        ("abs", 0.25),
        ("pa", 0.25),
        ("pa-cf", 0.25),
        ("tpu", 0.25),
    ];
    for printer in PRINTERS {
        for (material, sliding) in expected {
            assert_eq!(
                table(printer, material).sliding_mm,
                sliding,
                "{printer} {material}"
            );
        }
    }
}

#[test]
fn loose_is_the_middle_of_snapmakers_clearance_fit() {
    // Snapmaker, "3D Printing Tolerances Explained": a clearance fit has a
    // recommended gap of 0.3 to 0.5 mm.
    for printer in PRINTERS {
        for material in MATERIALS {
            assert_eq!(
                table(printer, material).loose_mm,
                0.40,
                "{printer} {material}"
            );
        }
    }
}

/// Bambu Studio's general hole compensation per side for a circular hole
/// of diameter `d_mm`: `hole_coef_2 * d + hole_coef_3`, held between
/// `hole_limit_min` and `hole_limit_max` (fdm_filament_common.json and
/// LayerRegion.cpp at commit e80c5de; `hole_coef_1` is 0, so the speed
/// term drops out).
fn bambu_hole_compensation_mm(d_mm: f64) -> f64 {
    let (coef_2, coef_3, min, max) = (-0.008, 0.23415, 0.088, 0.22);
    (coef_2 * d_mm + coef_3).clamp(min, max)
}

#[test]
fn hole_shrink_is_bambu_studios_compensation_at_the_coupon_peg() {
    // Bambu Lab Wiki, "3D Prints Shrinkage": printers other than the H2D
    // use the general compensation settings. No filament profile a P1 uses
    // has values of its own, so every material takes them.
    // At 6 mm that is 0.18615 mm, which the tables keep to the micrometre.
    let at_6_mm = bambu_hole_compensation_mm(6.0);
    assert!((at_6_mm - 0.18615).abs() < 1e-9, "{at_6_mm}");
    assert_eq!((at_6_mm * 1000.0).round() / 1000.0, 0.186);
    for printer in PRINTERS {
        for material in MATERIALS {
            assert_eq!(
                table(printer, material).hole_shrink_mm,
                0.186,
                "{printer} {material}"
            );
        }
    }
}

#[test]
fn the_compensation_formula_holds_its_limits() {
    // Below about 1.8 mm the formula passes 0.22 mm, above about 18.3 mm it
    // drops under 0.088 mm; Bambu Studio holds it at those limits.
    assert_eq!(bambu_hole_compensation_mm(1.0), 0.22);
    assert_eq!(bambu_hole_compensation_mm(22.0), 0.088);
    assert!((bambu_hole_compensation_mm(4.0) - 0.20215).abs() < 1e-9);
}

#[test]
fn both_printers_share_the_same_values() {
    // The sources speak of FDM printing in general and of every printer
    // but the H2D, so nothing sets the P1P and the P1S apart.
    let [p1p, p1s] = PRINTERS.map(|id| {
        builtin()
            .unwrap()
            .into_iter()
            .find(|f| f.printer == id)
            .unwrap()
    });
    assert_eq!(p1p.materials, p1s.materials);
    assert_eq!(p1p.sources, p1s.sources);
}

use super::*;
use crate::fit::Calibration;
use crate::standard::builtin;

/// The default table of a P1S for PLA, as `data/fits/` ships it.
fn pla() -> FitTable {
    FitTable {
        printer: "bambu-lab-p1s".into(),
        material: "pla".into(),
        calibration: Calibration::Uncalibrated,
        press_mm: 0.10,
        sliding_mm: 0.20,
        loose_mm: 0.40,
        hole_shrink_mm: 0.186,
        hole_shrink_even_mm: 0.0,
        not_measured: Default::default(),
    }
}

/// A table measured on a printer, with values that tell each one apart.
fn calibrated() -> FitTable {
    FitTable {
        calibration: Calibration::Calibrated,
        press_mm: 0.05,
        sliding_mm: 0.15,
        loose_mm: 0.30,
        hole_shrink_mm: 0.10,
        ..pla()
    }
}

fn size(kind: HoleKind, name: &str, table: &FitTable) -> HoleSize {
    hole(builtin().unwrap(), kind, name, table).unwrap()
}

fn refused(kind: HoleKind, name: &str) -> String {
    hole(builtin().unwrap(), kind, name, &pla())
        .unwrap_err()
        .to_string()
}

// Every expected number below is worked by hand from the tables in
// data/standard/ and the table above.

#[test]
fn a_clearance_hole_is_the_thread_plus_the_loose_fit() {
    // Spec section 4.5: 3 mm plus the loose fit, 0.40 mm per side.
    let h = size(HoleKind::Clearance, "M3", &pla());
    assert_eq!(h.part, "M3");
    assert_eq!(h.diameter_mm, 3.8);
    assert_eq!(h.depth_mm, None);
    assert_eq!(h.nut, None);
    assert_eq!(h.opening_d_mm, None);
    assert_eq!(h.uses, [FitValue::Loose]);
    assert_eq!(size(HoleKind::Clearance, "M8", &pla()).diameter_mm, 8.8);
    assert_eq!(
        size(HoleKind::Clearance, "M3", &calibrated()).diameter_mm,
        3.6
    );
}

#[test]
fn a_heat_insert_hole_is_the_makers_hole_plus_the_hole_shrink() {
    // Spec section 4.5: the insert's spec plus the measured hole shrink.
    // M3 stands for the CNC Kitchen M3x5.7: a 4.0 mm hole, 6.7 mm deep. A
    // 4 mm hole shrinks 0.186 x 0.20215 / 0.18615 = 0.202 mm per side.
    let h = size(HoleKind::HeatInsert, "M3", &pla());
    assert_eq!(h.part, "M3x5.7");
    assert_eq!(h.diameter_mm, 4.404);
    assert_eq!(h.depth_mm, Some(6.7));
    assert_eq!(h.uses, [FitValue::HoleShrink]);
    // The short one by its full name: the same hole, 4.0 mm deep.
    let short = size(HoleKind::HeatInsert, "m3x3", &pla());
    assert_eq!(short.part, "M3x3");
    assert_eq!(short.diameter_mm, 4.404);
    assert_eq!(short.depth_mm, Some(4.0));
    let m5 = size(HoleKind::HeatInsert, "M5", &calibrated());
    assert_eq!((m5.diameter_mm, m5.depth_mm), (6.597, Some(10.5)));
}

#[test]
fn a_tapped_hole_is_the_tap_drill_plus_the_hole_shrink() {
    // M3 x 0.5: a 2.5 mm tap drill, 6 mm of thread.
    let h = size(HoleKind::Tapped, "M3", &pla());
    assert_eq!(h.part, "M3");
    assert_eq!(h.diameter_mm, 2.928);
    assert_eq!(h.depth_mm, Some(6.0));
    assert_eq!(h.uses, [FitValue::HoleShrink]);
    // M2.5 x 0.45: 2.05 mm, 5 mm deep.
    let small = size(HoleKind::Tapped, "M2.5", &pla());
    assert_eq!((small.diameter_mm, small.depth_mm), (2.485, Some(5.0)));
    // M8 x 1.25: 6.75 mm, 16 mm deep.
    let big = size(HoleKind::Tapped, "M8", &calibrated());
    assert_eq!((big.diameter_mm, big.depth_mm), (6.944, Some(16.0)));
}

#[test]
fn the_tap_drill_is_the_thread_less_its_pitch() {
    assert_eq!(tap_drill_mm(10.0, 1.5), 8.5);
    assert_eq!(tap_drill_mm(4.0, 0.7), 3.3);
}

#[test]
fn a_captive_nut_has_a_clearance_hole_and_a_pocket_the_nut_slides_into() {
    // ISO 4032 M3: 5.5 mm across flats, 2.4 mm high.
    let h = size(HoleKind::CaptiveNut, "M3", &pla());
    assert_eq!(h.part, "M3");
    assert_eq!(h.diameter_mm, 3.8);
    assert_eq!(h.depth_mm, None);
    assert_eq!(
        h.nut,
        Some(NutPocket {
            flats_mm: 5.88,
            depth_mm: 2.4
        })
    );
    assert_eq!(h.uses, [FitValue::Loose, FitValue::HoleShrink]);
    let m6 = size(HoleKind::CaptiveNut, "M6", &calibrated());
    assert_eq!(m6.diameter_mm, 6.6);
    assert_eq!(
        m6.nut,
        Some(NutPocket {
            flats_mm: 10.166,
            depth_mm: 5.2
        })
    );
}

#[test]
fn a_bearing_seat_is_pressed_by_the_interference_past_the_hole_shrink() {
    // 22 mm plus the hole shrink at 22 mm, 0.088 mm per side, less the
    // press interference, 0.05 mm per side. The seat is as deep as the
    // bearing is wide, and the opening comes out at the middle of the
    // shoulder range, 19.2 to 20.0 mm, plus its own hole shrink.
    let h = size(HoleKind::BearingSeat, "608", &pla());
    assert_eq!(h.part, "608");
    assert_eq!(h.diameter_mm, 22.076);
    assert_eq!(h.depth_mm, Some(7.0));
    assert_eq!(h.opening_d_mm, Some(19.776));
    assert_eq!(h.nut, None);
    assert_eq!(h.uses, [FitValue::HoleShrink]);
    // The press value plays no part: a table with another one gives the
    // same seat.
    let mut other = pla();
    other.press_mm = 0.02;
    assert_eq!(
        size(HoleKind::BearingSeat, "608", &other).diameter_mm,
        22.076
    );
    // A hole shrink of 0.1 mm at 6 mm is 0.047 mm at 22 mm.
    let c = size(HoleKind::BearingSeat, "608", &calibrated());
    assert_eq!((c.diameter_mm, c.opening_d_mm), (21.995, Some(19.695)));
}

#[test]
fn a_shielded_bearing_takes_the_seat_of_the_open_one() {
    for name in ["608ZZ", "608-2RS", "608zz"] {
        assert_eq!(size(HoleKind::BearingSeat, name, &pla()).part, "608");
    }
    // A thin-series bearing is listed under its full name.
    let thin = size(HoleKind::BearingSeat, "688ZZ", &pla());
    assert_eq!(thin.part, "688ZZ");
    assert_eq!(thin.diameter_mm, 16.112);
    assert_eq!(thin.depth_mm, Some(5.0));
    assert_eq!(thin.opening_d_mm, Some(14.638));
}

#[test]
fn a_bearing_without_a_shoulder_has_no_seat() {
    let err = refused(HoleKind::BearingSeat, "MR85ZZ");
    assert!(
        err.starts_with("the tables give no shoulder for bearing MR85ZZ, so it has no seat;"),
        "{err}"
    );
    let (_, seated) = err.split_once("the bearings with a seat are ").unwrap();
    assert!(seated.split(", ").any(|b| b == "608"), "{err}");
    assert!(!seated.contains("MR85ZZ"), "{err}");
}

#[test]
fn a_size_the_tables_lack_is_refused_never_rounded() {
    assert!(
        refused(HoleKind::Clearance, "M3.5")
            .starts_with("there is no thread \"M3.5\"; the sizes are M2,"),
    );
    assert!(refused(HoleKind::HeatInsert, "M8").starts_with("there is no heat insert \"M8\""));
    assert!(refused(HoleKind::Tapped, "608").starts_with("there is no thread \"608\""));
    assert!(refused(HoleKind::CaptiveNut, "M7").starts_with("there is no thread \"M7\""));
    assert!(refused(HoleKind::BearingSeat, "M3").starts_with("there is no bearing \"M3\""));
    // An open 688 is thinner than a 688ZZ, so its name alone is not known.
    assert!(refused(HoleKind::BearingSeat, "688").starts_with("there is no bearing \"688\""));
}

#[test]
fn every_size_of_every_kind_resolves() {
    let parts = builtin().unwrap();
    let table = pla();
    for (name, _) in parts.threads() {
        for kind in [HoleKind::Clearance, HoleKind::Tapped, HoleKind::CaptiveNut] {
            let h = hole(parts, kind, name, &table).unwrap();
            assert!(h.diameter_mm > 0.0, "{kind:?} {name}");
        }
    }
    for (name, _) in parts.inserts() {
        let h = hole(parts, HoleKind::HeatInsert, name, &table).unwrap();
        assert!(h.depth_mm.unwrap() > 0.0, "{name}");
    }
    for (name, bearing) in parts.bearings() {
        let seat = hole(parts, HoleKind::BearingSeat, name, &table);
        assert_eq!(seat.is_ok(), bearing.shoulder_mm.is_some(), "{name}");
        if let Ok(seat) = seat {
            // The opening is narrower than the seat, so the bearing sits
            // on the shoulder.
            assert!(seat.opening_d_mm.unwrap() < seat.diameter_mm, "{name}");
        }
    }
}

#[test]
fn without_a_hole_shrink_a_metal_part_gets_its_own_size() {
    let mut table = pla();
    table.hole_shrink_mm = 0.0;
    let insert = size(HoleKind::HeatInsert, "M3", &table);
    assert_eq!(insert.diameter_mm, 4.0);
    let nut = size(HoleKind::CaptiveNut, "M3", &table).nut.unwrap();
    assert_eq!(nut.flats_mm, 5.5);
    let seat = size(HoleKind::BearingSeat, "608", &table);
    assert_eq!(seat.opening_d_mm, Some(19.6));
}

#[test]
fn sizes_are_kept_to_the_micrometre() {
    // 0.1 + 0.2 is not 0.3 in floating point; the sizes still are.
    let mut table = pla();
    table.loose_mm = 0.1 + 0.2;
    assert_eq!(size(HoleKind::Clearance, "M3", &table).diameter_mm, 3.6);
    // A tap drill of 2.5 mm shrinks 0.1234567 x 0.21415 / 0.18615 mm per
    // side: 2.784052 mm, kept as 2.784.
    table.hole_shrink_mm = 0.1234567;
    assert_eq!(size(HoleKind::Tapped, "M3", &table).diameter_mm, 2.784);
}

#[test]
fn the_values_used_read_from_the_table() {
    let t = calibrated();
    assert_eq!(FitValue::Press.mm(&t), 0.05);
    assert_eq!(FitValue::Sliding.mm(&t), 0.15);
    assert_eq!(FitValue::Loose.mm(&t), 0.30);
    assert_eq!(FitValue::HoleShrink.mm(&t), 0.10);
}

#[test]
fn kinds_have_the_names_of_the_feature_graph() {
    let names: Vec<&str> = [
        HoleKind::Clearance,
        HoleKind::HeatInsert,
        HoleKind::Tapped,
        HoleKind::CaptiveNut,
        HoleKind::BearingSeat,
    ]
    .iter()
    .map(|k| k.name())
    .collect();
    assert_eq!(
        names,
        [
            "clearance",
            "heat_insert",
            "tapped",
            "captive_nut",
            "bearing_seat"
        ]
    );
}

/// F-505: the roof of a hole on its side leans as far as prints without
/// support, and no further.
#[test]
fn a_hole_s_roof_prints_without_support() {
    let rules = crate::printability::builtin().unwrap();
    assert!(ROOF_LEAN_DEG <= rules.overhang.max_deg);
}

#[test]
fn a_sacrificial_bridge_is_one_layer_thick() {
    assert_eq!(sacrificial_mm(Some(0.2), 0.4), 0.2);
    // A printer without print settings: half the nozzle, as the presets do.
    assert_eq!(sacrificial_mm(None, 0.4), 0.2);
    assert_eq!(sacrificial_mm(None, 0.6), 0.3);
}

/// What a hole for a steel pin measures once it is printed: a little less
/// than a pressed-in pin, and 0.15 mm more than one the part turns on, on
/// every table and at every size. The fit classes, which are measured with a
/// printed peg, play no part in it.
#[test]
fn a_hole_for_a_steel_pin_makes_up_for_what_a_print_shrinks() {
    assert_eq!(pin_hole_mm(3.0, PinFit::Pressed, &pla()), 3.32);
    assert_eq!(pin_hole_mm(3.0, PinFit::Turning, &pla()), 3.57);
    let other_pegs = FitTable {
        press_mm: 0.3,
        sliding_mm: 0.4,
        loose_mm: 0.5,
        ..pla()
    };
    for table in [pla(), calibrated(), other_pegs] {
        for pin in [2.5, 3.0, 4.0] {
            let printed = |fit| pin_hole_mm(pin, fit, &table) - 2.0 * table.hole_shrink_at_mm(pin);
            assert!((printed(PinFit::Pressed) - (pin - 0.1)).abs() < 0.001);
            assert!((printed(PinFit::Turning) - (pin + 0.15)).abs() < 0.001);
        }
    }
}

/// F-505: the first step of a seat's shoulder holds on to the seat's wall, at
/// every bearing and every nozzle of the P1S, and what the last one leaves
/// hanging over prints.
#[test]
fn a_seat_s_shoulder_closes_in_steps_that_print() {
    let parts = builtin().unwrap();
    let ledge = crate::printability::builtin().unwrap().ledge.nozzles;
    assert!(STEP_LEDGE_NOZZLES <= ledge);
    let mut seats = 0;
    for (name, bearing) in parts.bearings() {
        if bearing.shoulder_mm.is_none() {
            continue;
        }
        let size = hole(parts, HoleKind::BearingSeat, name, &pla()).unwrap();
        let opening = size.opening_d_mm.unwrap();
        for nozzle in [0.2, 0.4, 0.6, 0.8] {
            let steps = shoulder_steps(opening, nozzle);
            assert_eq!(steps.sides[0], 4, "{name}");
            assert!(steps.across_mm < opening, "{name}");
            assert!(
                steps.across_mm / 2f64.sqrt() > size.diameter_mm / 2.0,
                "{name}: the square's corners stay inside the seat"
            );
            let last = f64::from(*steps.sides.last().unwrap());
            let left = opening / 2.0 * (1.0 - (std::f64::consts::PI / last).cos());
            assert!(left <= ledge * nozzle, "{name} with {nozzle}: {left}");
        }
        seats += 1;
    }
    assert_eq!(seats, 22);
}

#[test]
fn a_wide_opening_and_a_fine_nozzle_take_more_steps() {
    let steps = |opening, nozzle| shoulder_steps(opening, nozzle).sides;
    assert_eq!(steps(13.697, 0.4), [4, 8]);
    assert_eq!(steps(13.697, 0.2), [4, 8, 16]);
    assert_eq!(steps(23.4, 0.4), [4, 8, 16]);
    assert_eq!(steps(3.0, 0.4), [4]);
    assert_eq!(shoulder_steps(13.697, 0.4).across_mm, 13.657);
}

#[test]
fn only_a_hole_a_screw_passes_has_a_roof() {
    let all = [
        HoleKind::Clearance,
        HoleKind::HeatInsert,
        HoleKind::Tapped,
        HoleKind::CaptiveNut,
        HoleKind::BearingSeat,
    ];
    let named = |takes: fn(HoleKind) -> bool| -> Vec<&str> {
        all.into_iter()
            .filter(|k| takes(*k))
            .map(HoleKind::name)
            .collect()
    };
    assert_eq!(named(HoleKind::takes_roof), ["clearance", "captive_nut"]);
    assert_eq!(
        named(HoleKind::takes_bridge),
        ["clearance", "captive_nut", "bearing_seat"]
    );
}

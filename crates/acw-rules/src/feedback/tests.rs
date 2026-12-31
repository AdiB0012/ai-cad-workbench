use super::*;
use crate::fit::StandIn;
use crate::hole::hole;
use crate::joint::{DovetailEnd, PinEnd, PinKind, dovetail, pin};
use crate::split::{End, Layout, Shape, split};
use crate::standard::builtin;

/// The default table of a P1S for PLA, as `data/fits/` ships it.
fn pla() -> FitTable {
    crate::fit::default_table("bambu-lab-p1s", "pla")
        .unwrap()
        .unwrap()
}

fn on_hole(kind: HoleKind, name: &str, table: &FitTable) -> FitBasis {
    FitBasis::hole(&hole(builtin().unwrap(), kind, name, table).unwrap(), table)
}

fn on_pin(fit: crate::fit::FitClass, table: &FitTable) -> FitBasis {
    let size = pin(PinKind::Joint, PinEnd::Hole, 3.0, 5.0, fit, Some(table)).unwrap();
    FitBasis::pin(&size, table)
}

fn report(feature: &str, basis: FitBasis, verdict: Verdict) -> Reported {
    Reported {
        feature: feature.into(),
        basis,
        verdict,
        measured_mm: None,
        own: false,
    }
}

fn message(err: Error) -> String {
    err.to_string()
}

use crate::fit::FitClass::{Loose, Press, Sliding};
use Verdict::{Fits, TooLoose, TooTight};

// Every expected number below is worked by hand from the P1S default for
// PLA: press 0.10, sliding 0.20, loose 0.40 and hole shrink 0.186 mm per
// side at 6 mm.

#[test]
fn the_step_is_the_coupon_s_smallest() {
    let smallest = COUPON
        .steps_mm
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .fold(f64::INFINITY, f64::min);
    assert!((smallest - FIT_STEP_MM).abs() < 1e-9);
}

#[test]
fn each_feature_rests_on_the_value_that_decides_its_fit() {
    let t = pla();
    // The screw's hole rests on the loose clearance.
    let clearance = on_hole(HoleKind::Clearance, "M3", &t);
    assert_eq!(clearance.value, FitValue::Loose);
    assert_eq!((clearance.per_side_mm, clearance.drawn_mm), (0.4, 3.8));
    // A metal part's hole rests on the hole shrink at the part's size:
    // 0.186 x (0.23415 - 0.008 x 4) / 0.18615 = 0.202.
    let insert = on_hole(HoleKind::HeatInsert, "M3", &t);
    assert_eq!(insert.value, FitValue::HoleShrink);
    assert_eq!((insert.at_mm, insert.per_side_mm), (4.0, 0.202));
    assert_eq!(insert.drawn_mm, 4.404);
    // A captive nut on its pocket, not on the screw's hole.
    let nut = on_hole(HoleKind::CaptiveNut, "M3", &t);
    assert_eq!(nut.value, FitValue::HoleShrink);
    assert_eq!((nut.at_mm, nut.drawn_mm), (5.5, 5.88));
    // 0.186 x 0.088 / 0.18615 = 0.088 at a bearing's 22 mm.
    let seat = on_hole(HoleKind::BearingSeat, "608", &t);
    assert_eq!((seat.at_mm, seat.per_side_mm), (22.0, 0.088));
    assert_eq!(seat.drawn_mm, 22.076);
    let tapped = on_hole(HoleKind::Tapped, "M3", &t);
    assert_eq!((tapped.at_mm, tapped.drawn_mm), (2.5, 2.928));
    // Joints rest on their fit class.
    let hinge = on_pin(Sliding, &t);
    assert_eq!(hinge.value, FitValue::Sliding);
    assert_eq!((hinge.per_side_mm, hinge.drawn_mm), (0.2, 3.4));
    let slot = dovetail(DovetailEnd::Slot, 2.0, None, Press, Some(&t)).unwrap();
    let slot = FitBasis::dovetail(&slot, &t);
    assert_eq!(slot.value, FitValue::Press);
    assert_eq!(slot.drawn_mm, 8.231);
}

#[test]
fn without_a_measure_a_report_moves_the_value_one_coupon_step() {
    let insert = on_hole(HoleKind::HeatInsert, "M3", &pla());
    assert_eq!(insert.corrected(TooTight, None).unwrap(), Some(0.252));
    assert_eq!(insert.corrected(TooLoose, None).unwrap(), Some(0.152));
    assert_eq!(insert.corrected(Fits, None).unwrap(), None);
    let hinge = on_pin(Sliding, &pla());
    assert_eq!(hinge.corrected(TooTight, None).unwrap(), Some(0.25));
    assert_eq!(hinge.corrected(TooLoose, None).unwrap(), Some(0.15));
}

#[test]
fn a_measured_metal_part_s_hole_gets_the_shrink_it_had() {
    let insert = on_hole(HoleKind::HeatInsert, "M3", &pla());
    // Drawn 4.404 mm, printed 3.7 mm: it lost 0.352 mm per side.
    assert_eq!(insert.corrected(TooTight, Some(3.7)).unwrap(), Some(0.352));
    // Drawn 4.404 mm, printed 4.3 mm: it lost 0.052 mm per side.
    assert_eq!(insert.corrected(TooLoose, Some(4.3)).unwrap(), Some(0.052));
    // A bearing seat keeps the interference of its press fit: printed at
    // 21.7 mm it lost 0.188 mm per side.
    let seat = on_hole(HoleKind::BearingSeat, "608", &pla());
    assert_eq!(seat.corrected(TooTight, Some(21.7)).unwrap(), Some(0.188));
    let next = pla().with_value(FitValue::HoleShrink, 22.0, 0.188);
    let drawn = hole(builtin().unwrap(), HoleKind::BearingSeat, "608", &next).unwrap();
    // 22 + 2 x 0.188 - 0.10: printed, 21.9 mm, as the seat is meant to be.
    assert_eq!(drawn.diameter_mm, 22.276);
}

/// A lap's or a scarf's socket is a step in the piece: it has no second wall
/// to measure to, so only the verdict counts.
#[test]
fn the_socket_of_a_lap_takes_no_measured_size() {
    let layout = Layout {
        width_mm: Some(6.0),
        depth_mm: Some(12.0),
        ..Layout::default()
    };
    let lap = split(Shape::Lap, End::Socket, layout, Sliding, Some(&pla())).unwrap();
    let lap = FitBasis::split(&lap, &pla());
    assert_eq!(lap.corrected(TooTight, None).unwrap(), Some(0.25));
    let err = lap.corrected(TooTight, Some(3.0)).unwrap_err();
    assert!(err.to_string().contains("one wall"), "{err}");
}

#[test]
fn a_measured_clearance_grows_by_what_the_coupon_s_hole_did_not_lose() {
    // Drawn 3.4 mm, printed 2.8 mm: 0.3 mm per side lost, 0.114 mm more
    // than the coupon's 0.186 mm.
    let hinge = on_pin(Sliding, &pla());
    assert_eq!(hinge.corrected(TooTight, Some(2.8)).unwrap(), Some(0.314));
}

#[test]
fn the_report_decides_when_the_measure_says_little_or_the_opposite() {
    let insert = on_hole(HoleKind::HeatInsert, "M3", &pla());
    // Printed at 3.98 mm, 0.01 mm per side more than assumed: a step.
    assert_eq!(insert.corrected(TooTight, Some(3.98)).unwrap(), Some(0.252));
    // Printed larger than assumed, and still too tight: a step.
    assert_eq!(insert.corrected(TooTight, Some(4.2)).unwrap(), Some(0.252));
    // A measure with a fit changes nothing.
    assert_eq!(insert.corrected(Fits, Some(3.7)).unwrap(), None);
}

#[test]
fn a_measure_far_off_is_refused() {
    let insert = on_hole(HoleKind::HeatInsert, "M3", &pla());
    for mm in [0.4, 5.5, f64::NAN] {
        let err = message(insert.corrected(TooTight, Some(mm)).unwrap_err());
        assert!(err.contains("the 4.404 mm it was drawn with"), "{err}");
    }
    assert!(insert.corrected(Fits, Some(0.4)).is_err());
    // 1 mm on the diameter is the most a print is off.
    assert_eq!(insert.corrected(TooTight, Some(3.404)).unwrap(), Some(0.5));
}

#[test]
fn a_value_stops_at_its_limit_and_then_says_so() {
    let tight = FitTable {
        press_mm: 0.03,
        ..pla()
    };
    let press = on_pin(Press, &tight);
    assert_eq!(press.corrected(TooLoose, None).unwrap(), Some(0.0));
    let none = FitTable {
        press_mm: 0.0,
        ..pla()
    };
    let err = message(on_pin(Press, &none).corrected(TooLoose, None).unwrap_err());
    assert_eq!(
        err,
        "it already has 0 mm per side, the least a fit may have"
    );
    let most = pla().with_value(FitValue::HoleShrink, 4.0, 0.5);
    let err = message(
        on_hole(HoleKind::HeatInsert, "M3", &most)
            .corrected(TooTight, None)
            .unwrap_err(),
    );
    assert_eq!(
        err,
        "it already has 0.5 mm per side, the most a fit may have"
    );
}

#[test]
fn a_plain_hole_should_print_at_the_diameter_the_design_gives() {
    let plain = FitBasis::plain(5.0, 0.0);
    assert!(!plain.from_table);
    assert_eq!(plain.corrected(TooTight, None).unwrap(), Some(0.05));
    // Printed at 4.7 mm: 0.15 mm per side lost.
    assert_eq!(plain.corrected(TooTight, Some(4.7)).unwrap(), Some(0.15));
    // Its correction may go below zero, since the table adds nothing.
    assert_eq!(plain.corrected(TooLoose, None).unwrap(), Some(-0.05));
    // Corrected once, drawn 5.3 mm and printed at 4.9 mm: 0.2 mm lost.
    let again = FitBasis::plain(5.0, 0.15);
    assert_eq!(again.drawn_mm, 5.3);
    assert_eq!(again.corrected(TooTight, Some(4.9)).unwrap(), Some(0.2));
}

#[test]
fn a_corrected_value_sizes_its_feature_exactly() {
    let t = pla().with_value(FitValue::HoleShrink, 4.0, 0.252);
    let insert = hole(builtin().unwrap(), HoleKind::HeatInsert, "M3", &t).unwrap();
    assert_eq!(insert.diameter_mm, 4.504);
    assert_eq!(FitBasis::hole(&insert, &t).per_side_mm, 0.252);
    // A clearance above the next class is fine in one feature.
    let t = pla().with_value(FitValue::Press, 6.0, 0.25);
    let hinge = pin(PinKind::Joint, PinEnd::Hole, 3.0, 5.0, Press, Some(&t)).unwrap();
    assert_eq!(hinge.diameter_mm, 3.5);
}

#[test]
fn a_table_takes_the_value_that_makes_the_feature_fit() {
    let t = pla();
    let insert = on_hole(HoleKind::HeatInsert, "M3", &t);
    let measured = Reported {
        measured_mm: Some(3.8),
        ..report("inserts", insert, TooTight)
    };
    let next = correct_table(&t, &[measured]).unwrap();
    // It lost 0.302 mm per side, 0.1 mm more than the table's 0.202 mm.
    assert_eq!(next.table.hole_shrink_mm, 0.286);
    assert_eq!(next.values, [FitValue::HoleShrink]);
    assert_eq!(next.corrects, ["inserts"]);
    assert!(next.leaves.is_empty());
    let drawn = hole(builtin().unwrap(), HoleKind::HeatInsert, "M3", &next.table).unwrap();
    assert_eq!(drawn.diameter_mm, 4.604);
    // The other values stay.
    assert_eq!(
        (
            next.table.press_mm,
            next.table.sliding_mm,
            next.table.loose_mm
        ),
        (0.1, 0.2, 0.4)
    );
}

#[test]
fn a_corrected_default_says_so_and_a_calibration_stays_one() {
    let t = pla();
    let hinge = report("hinge", on_pin(Sliding, &t), TooTight);
    let next = correct_table(&t, std::slice::from_ref(&hinge)).unwrap();
    assert_eq!(next.table.calibration, Calibration::Corrected);
    assert!(!next.table.is_calibrated());
    assert_eq!(next.table.fit_source(), "corrected:bambu-lab-p1s/pla");
    let measured = FitTable {
        calibration: Calibration::Calibrated,
        ..t
    };
    let next = correct_table(&measured, &[hinge]).unwrap();
    assert_eq!(next.table.fit_source(), "calibrated:bambu-lab-p1s/pla");
    assert_eq!(next.table.sliding_mm, 0.25);
}

#[test]
fn features_on_one_value_must_agree() {
    let t = pla();
    let insert = on_hole(HoleKind::HeatInsert, "M3", &t);
    let tapped = on_hole(HoleKind::Tapped, "M3", &t);
    let hinge = on_pin(Sliding, &t);
    // Two agree: what was measured counts, and the table is the better
    // place for it.
    let both = [
        report("inserts", insert, TooTight),
        Reported {
            measured_mm: Some(2.3),
            ..report("threads", tapped, TooTight)
        },
    ];
    let next = correct_table(&t, &both).unwrap();
    // It lost 0.314 mm per side, 0.1 mm more than the table's 0.214 mm.
    assert_eq!(next.table.hole_shrink_mm, 0.286);
    assert_eq!(next.corrects, ["inserts", "threads"]);
    assert!(next.is_recommended());

    // One of them fits: the table is right for it.
    let split = [
        report("inserts", insert, TooTight),
        report("threads", tapped, Fits),
    ];
    let err = message(correct_table(&t, &split).unwrap_err());
    assert_eq!(
        err,
        "the fit table stays as it is. inserts: threads takes the same value from the table \
         and fits"
    );
    // The other way round is no better.
    let split = [
        report("inserts", insert, TooTight),
        report("threads", tapped, TooLoose),
        report("hinge", hinge, TooLoose),
    ];
    let next = correct_table(&t, &split).unwrap();
    assert_eq!(next.values, [FitValue::Sliding]);
    assert_eq!(next.corrects, ["hinge"]);
    let left: Vec<&str> = next.leaves.iter().map(|(f, _)| f.as_str()).collect();
    assert_eq!(left, ["inserts", "threads"]);
    assert!(!next.is_recommended());
}

/// ACW-270: a 608 seat that is too tight gets the same from the table as
/// from a correction of its part, 0.05 mm per side, and so does an insert's
/// hole beside it. A share of the curve gave the seat 0.047 mm on the
/// diameter and the insert's hole 0.109 mm.
#[test]
fn the_table_corrects_a_hole_as_much_as_its_part_would() {
    let t = pla();
    let seat = |table: &FitTable| hole(builtin().unwrap(), HoleKind::BearingSeat, "608", table);
    let insert = |table: &FitTable| hole(builtin().unwrap(), HoleKind::HeatInsert, "M3", table);
    let basis = on_hole(HoleKind::BearingSeat, "608", &t);
    for (verdict, by) in [(TooTight, 0.1), (TooLoose, -0.1)] {
        let next = correct_table(&t, &[report("seat", basis, verdict)]).unwrap();
        let own = basis.corrected(verdict, None).unwrap().unwrap();
        let part = t.with_value(FitValue::HoleShrink, basis.at_mm, own);
        let moved = |now: f64, was: f64| ((now - was - by) * 1e3).round();
        let was = seat(&t).unwrap().diameter_mm;
        assert_eq!(moved(seat(&part).unwrap().diameter_mm, was), 0.0);
        assert_eq!(moved(seat(&next.table).unwrap().diameter_mm, was), 0.0);
        let was = insert(&t).unwrap().diameter_mm;
        assert_eq!(moved(insert(&next.table).unwrap().diameter_mm, was), 0.0);
        next.table.validate().unwrap();
        // A second report counts from there.
        let basis = on_hole(HoleKind::BearingSeat, "608", &next.table);
        assert_eq!(basis.per_side_mm, own);
        let back = if verdict == TooTight {
            TooLoose
        } else {
            TooTight
        };
        let again = correct_table(&next.table, &[report("seat", basis, back)]).unwrap();
        assert_eq!(again.table.hole_shrink_mm, t.hole_shrink_mm);
        assert_eq!(again.table.hole_shrink_even_mm, 0.0);
    }
}

/// Holes of any size move the table alike: by one step of the coupon, or
/// by the mean of what they lost.
#[test]
fn a_table_moves_by_a_coupon_step_or_by_the_mean_measure() {
    let t = pla();
    let insert = on_hole(HoleKind::HeatInsert, "M3", &t);
    let seat = on_hole(HoleKind::BearingSeat, "608", &t);
    let tight = [
        report("inserts", insert, TooTight),
        report("seat", seat, TooTight),
    ];
    assert_eq!(
        correct_table(&t, &tight).unwrap().table.hole_shrink_mm,
        0.236
    );
    let hinge = on_pin(Sliding, &t);
    let at = |name: &str, measured_mm: f64| Reported {
        measured_mm: Some(measured_mm),
        ..report(name, hinge, TooTight)
    };
    // Drawn 4.4 mm: they lost 0.08 and 0.14 mm more than the coupon's hole.
    let drawn = hinge.drawn_mm - 2.0 * t.hole_shrink_mm;
    let pins = [at("hinge", drawn - 0.16), at("latch", drawn - 0.28)];
    let next = correct_table(&t, &pins).unwrap();
    assert_eq!(next.table.sliding_mm, 0.31);
}

#[test]
fn a_table_at_its_limit_stays() {
    let t = FitTable {
        loose_mm: 1.0,
        ..pla()
    };
    let screw = report("screw", on_pin(Loose, &t), TooTight);
    let err = message(correct_table(&t, &[screw]).unwrap_err());
    assert!(
        err.ends_with("the table has 1 mm per side already, the most a fit may have"),
        "{err}"
    );
}

#[test]
fn a_table_leaves_what_it_does_not_decide() {
    let t = pla();
    let own = Reported {
        own: true,
        ..report("inserts", on_hole(HoleKind::HeatInsert, "M3", &t), TooTight)
    };
    let plain = report("vent", FitBasis::plain(5.0, 0.0), TooTight);
    let err = message(correct_table(&t, &[plain, own]).unwrap_err());
    assert_eq!(
        err,
        "the fit table stays as it is. vent: it is a plain hole, whose diameter comes from the \
         design; inserts: it has a correction of its own from an earlier print"
    );
}

#[test]
fn a_table_keeps_its_clearances_in_order() {
    let close = FitTable {
        press_mm: 0.15,
        ..pla()
    };
    let grip = report("grip", on_pin(Press, &close), TooTight);
    let err = message(correct_table(&close, &[grip]).unwrap_err());
    assert!(
        err.contains("must grow from press to sliding to loose")
            && err.contains("print the fit-test coupon instead"),
        "{err}"
    );
    let screw = report("screw", on_pin(Loose, &close), TooTight);
    let next = correct_table(&close, &[screw]).unwrap();
    assert_eq!(next.table.loose_mm, 0.45);
}

/// Press can reach the old sliding value only once sliding has moved on.
#[test]
fn clearances_that_move_together_make_room_for_each_other() {
    let by_a_tenth = |feature: &str, basis: FitBasis| Reported {
        // The hole lost 0.186 as the table says, and 0.10 more.
        measured_mm: Some(basis.drawn_mm - 2.0 * (0.186 + 0.1)),
        ..report(feature, basis, TooTight)
    };
    let grip = by_a_tenth("grip", on_pin(Press, &pla()));
    let slide = by_a_tenth("slide", on_pin(Sliding, &pla()));
    let next = correct_table(&pla(), &[grip, slide]).unwrap();
    assert_eq!((next.table.press_mm, next.table.sliding_mm), (0.2, 0.3));
    assert_eq!(next.values, [FitValue::Press, FitValue::Sliding]);
    assert_eq!(next.corrects, ["grip", "slide"]);
    assert!(next.leaves.is_empty() && next.is_recommended());
}

#[test]
fn a_slip_in_a_measure_names_its_feature() {
    let t = pla();
    let bad = Reported {
        measured_mm: Some(40.0),
        ..report("inserts", on_hole(HoleKind::HeatInsert, "M3", &t), TooTight)
    };
    let err = message(correct_table(&t, &[bad]).unwrap_err());
    assert!(
        err.starts_with("inserts: a measured size of 40 mm"),
        "{err}"
    );
}

/// ACW-230: without the steel pin the hole shrink is the room the peg moves
/// in, so it follows what a print says of that room.
#[test]
fn an_estimated_hole_shrink_follows_the_corrected_sliding_clearance() {
    let default = pla();
    let peg_only = FitTable {
        calibration: Calibration::Calibrated,
        press_mm: 0.025,
        sliding_mm: 0.1,
        loose_mm: 0.4,
        hole_shrink_mm: 0.1,
        not_measured: [(FitValue::HoleShrink, StandIn::PegRoom)].into(),
        ..pla()
    };
    let moved = |table: &FitTable, verdict| {
        let hinge = report("hinge", on_pin(Sliding, table), verdict);
        let mut next = correct_table(table, &[hinge]).unwrap();
        next.estimate_hole_shrink(&default);
        next
    };
    for (verdict, room) in [(TooLoose, 0.05), (TooTight, 0.15)] {
        let next = moved(&peg_only, verdict);
        assert_eq!(next.table.sliding_mm, room);
        assert_eq!(next.table.hole_shrink_mm, room);
        assert_eq!(next.values, [FitValue::Sliding, FitValue::HoleShrink]);
        assert_eq!(next.table.not_measured, peg_only.not_measured);
    }
    // More room than the default loses: the default stands in.
    let wide = FitTable {
        sliding_mm: 0.18,
        hole_shrink_mm: 0.18,
        ..peg_only.clone()
    };
    let next = moved(&wide, TooTight);
    assert_eq!(next.table.hole_shrink_mm, default.hole_shrink_mm);
    assert_eq!(
        next.table.not_measured.get(&FitValue::HoleShrink),
        Some(&StandIn::Default)
    );
    // A measured shrink stays, and so does a default table's.
    let measured = FitTable {
        not_measured: Default::default(),
        ..peg_only
    };
    for table in [measured, pla()] {
        let next = moved(&table, TooTight);
        assert_eq!(next.table.hole_shrink_mm, table.hole_shrink_mm);
        assert_eq!(next.values, [FitValue::Sliding]);
    }
}

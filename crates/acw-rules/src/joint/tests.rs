use super::*;
use crate::fit::Calibration;

/// The P1S default for PLA: press 0.10, sliding 0.20, loose 0.40 mm.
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

#[test]
fn a_pin_is_built_as_the_call_gives_it_and_needs_no_table() {
    let p = pin(
        PinKind::Joint,
        PinEnd::Pin,
        5.0,
        8.0,
        FitClass::Sliding,
        None,
    )
    .unwrap();
    assert_eq!((p.diameter_mm, p.length_mm), (5.0, 8.0));
    assert_eq!(p.chamfer_mm, None);
    assert!(p.uses.is_empty());
}

#[test]
fn a_pins_hole_grows_by_the_fit_on_each_side_and_at_its_floor() {
    // Spec section 4.5: a sliding pin joint takes the sliding fit, 0.20 mm
    // per side: 5 + 2 x 0.2 wide, 8 + 0.2 deep.
    let t = pla();
    let h = pin(
        PinKind::Joint,
        PinEnd::Hole,
        5.0,
        8.0,
        FitClass::Sliding,
        Some(&t),
    )
    .unwrap();
    assert_eq!((h.diameter_mm, h.length_mm), (5.4, 8.2));
    assert_eq!(h.uses, [FitValue::Sliding]);
    let press = pin(
        PinKind::Joint,
        PinEnd::Hole,
        5.0,
        8.0,
        FitClass::Press,
        Some(&t),
    )
    .unwrap();
    assert_eq!((press.diameter_mm, press.length_mm), (5.2, 8.1));
    assert_eq!(press.uses, [FitValue::Press]);
    let loose = pin(
        PinKind::Joint,
        PinEnd::Hole,
        3.0,
        4.0,
        FitClass::Loose,
        Some(&t),
    )
    .unwrap();
    assert_eq!((loose.diameter_mm, loose.length_mm), (3.8, 4.4));
}

#[test]
fn a_pins_hole_needs_a_fit_table() {
    let err = pin(
        PinKind::Joint,
        PinEnd::Hole,
        5.0,
        8.0,
        FitClass::Sliding,
        None,
    )
    .unwrap_err();
    assert_eq!(
        err.to_string(),
        "a pin's hole grows by a fit table's clearance, and there is no table"
    );
}

#[test]
fn an_alignment_pin_takes_a_dowel_size_and_its_chamfer() {
    // ISO 8734: a 4 mm pin has a 0.63 mm chamfer, at the pin's tip and at
    // its hole's mouth.
    let t = pla();
    let p = pin(
        PinKind::Alignment,
        PinEnd::Pin,
        4.0,
        6.0,
        FitClass::Sliding,
        None,
    )
    .unwrap();
    assert_eq!((p.diameter_mm, p.chamfer_mm), (4.0, Some(0.63)));
    let h = pin(
        PinKind::Alignment,
        PinEnd::Hole,
        4.0,
        6.0,
        FitClass::Sliding,
        Some(&t),
    )
    .unwrap();
    assert_eq!(
        (h.diameter_mm, h.length_mm, h.chamfer_mm),
        (4.4, 6.2, Some(0.63))
    );
    // Never the nearest size.
    let err = pin(
        PinKind::Alignment,
        PinEnd::Pin,
        4.2,
        6.0,
        FitClass::Sliding,
        None,
    )
    .unwrap_err();
    let message = err.to_string();
    assert!(
        message.starts_with("there is no alignment pin \"4.2 mm\"; the sizes are 2 mm, 2.5 mm"),
        "{message}"
    );
    assert!(message.ends_with("16 mm, 20 mm"), "{message}");
}

#[test]
fn an_alignment_pin_is_longer_than_its_chamfer() {
    let err = pin(
        PinKind::Alignment,
        PinEnd::Pin,
        6.0,
        1.2,
        FitClass::Sliding,
        None,
    )
    .unwrap_err();
    assert_eq!(
        err.to_string(),
        "an alignment pin 6 mm wide is chamfered 1.2 mm at its tip, so it must be longer than \
         that, not 1.2 mm"
    );
    assert!(
        pin(
            PinKind::Alignment,
            PinEnd::Pin,
            6.0,
            1.3,
            FitClass::Sliding,
            None
        )
        .is_ok()
    );
}

#[test]
fn every_alignment_pin_is_larger_than_the_last_with_a_chamfer_below_its_radius() {
    let mut last = 0.0;
    for (d, c) in ALIGNMENT_PINS {
        assert!(d > last, "{d}");
        assert!(c > 0.0 && c < d / 2.0, "{d}: {c}");
        last = d;
    }
}

#[test]
fn a_tail_widens_along_sixty_degree_flanks() {
    // 3 mm deep, so 12 mm wide at the face by default; each flank leans
    // out 3 / tan(60) = 1.732 mm.
    let tail = dovetail(DovetailEnd::Tail, 3.0, None, FitClass::Sliding, None).unwrap();
    assert_eq!(
        (tail.neck_mm, tail.wide_mm, tail.depth_mm),
        (12.0, 15.464, 3.0)
    );
    assert_eq!(tail.extend_mm, 0.0);
    assert!(tail.uses.is_empty());
    let narrow = dovetail(DovetailEnd::Tail, 3.0, Some(6.0), FitClass::Sliding, None).unwrap();
    assert_eq!((narrow.neck_mm, narrow.wide_mm), (6.0, 9.464));
}

#[test]
fn a_slot_keeps_the_fit_from_the_tail_on_every_side() {
    // Sliding, 0.2 mm: the flanks move out 0.2 mm square to themselves, so
    // they meet the face 0.2 / sin(60) = 0.231 mm further out; the floor
    // is 0.2 mm deeper; the slot runs 0.2 mm past each end.
    let t = pla();
    let slot = dovetail(DovetailEnd::Slot, 3.0, None, FitClass::Sliding, Some(&t)).unwrap();
    assert_eq!(
        (slot.neck_mm, slot.wide_mm, slot.depth_mm),
        (12.462, 16.157, 3.2)
    );
    assert_eq!(slot.extend_mm, 0.2);
    assert_eq!(slot.uses, [FitValue::Sliding]);
    // The gap square to a flank is the fit: at the tail's top, 3 mm down,
    // the slot is wider by 2 x 0.2 / sin(60).
    let tail = dovetail(DovetailEnd::Tail, 3.0, None, FitClass::Sliding, None).unwrap();
    let at_top = slot.neck_mm + 2.0 * 3.0 / DOVETAIL_FLANK_DEG.to_radians().tan();
    let gap = (at_top - tail.wide_mm) / 2.0 * DOVETAIL_FLANK_DEG.to_radians().sin();
    assert!((gap - 0.2).abs() < 1e-3, "{gap}");
}

#[test]
fn a_slot_needs_a_fit_table() {
    let err = dovetail(DovetailEnd::Slot, 3.0, None, FitClass::Loose, None).unwrap_err();
    assert!(
        err.to_string().starts_with("a dovetail's slot grows"),
        "{err}"
    );
}

use super::*;
use crate::fit::StepFit::{Loose, NoFit, Press, Sliding};

fn table() -> FitTable {
    FitTable {
        printer: "bambu-lab-p1s".into(),
        material: "petg".into(),
        calibration: Calibration::Uncalibrated,
        press_mm: 0.10,
        sliding_mm: 0.25,
        loose_mm: 0.40,
        hole_shrink_mm: 0.186,
        hole_shrink_even_mm: 0.0,
        not_measured: BTreeMap::new(),
    }
}

/// The error as the user reads it.
fn message(err: Error) -> String {
    err.to_string()
}

/// Sets one value of a table.
type Setter = fn(&mut FitTable, f64);

// --- Tables -------------------------------------------------------------

#[test]
fn a_table_gives_the_clearance_of_each_class() {
    let t = table();
    assert_eq!(t.clearance_mm(FitClass::Press), 0.10);
    assert_eq!(t.clearance_mm(FitClass::Sliding), 0.25);
    assert_eq!(t.clearance_mm(FitClass::Loose), 0.40);
}

#[test]
fn a_table_names_where_its_numbers_come_from() {
    let mut t = table();
    assert!(!t.is_calibrated());
    assert_eq!(t.fit_source(), "default:bambu-lab-p1s/petg");
    t.calibration = Calibration::Calibrated;
    assert!(t.is_calibrated());
    assert_eq!(t.fit_source(), "calibrated:bambu-lab-p1s/petg");
}

#[test]
fn a_valid_table_passes() {
    table().validate().unwrap();
}

#[test]
fn the_limits_themselves_are_allowed() {
    let mut t = table();
    t.press_mm = 0.0;
    t.loose_mm = MAX_CLEARANCE_MM;
    t.hole_shrink_mm = 0.0;
    t.validate().unwrap();
    t.hole_shrink_mm = MAX_HOLE_SHRINK_MM;
    t.validate().unwrap();
}

#[test]
fn clearances_must_grow_from_press_to_loose() {
    for (press, sliding, loose) in [
        (0.25, 0.25, 0.40),
        (0.10, 0.40, 0.40),
        (0.30, 0.20, 0.40),
        (0.10, 0.25, 0.20),
    ] {
        let mut t = table();
        (t.press_mm, t.sliding_mm, t.loose_mm) = (press, sliding, loose);
        let m = message(t.validate().unwrap_err());
        assert!(m.contains("grow from press to sliding to loose"), "{m}");
    }
}

#[test]
fn values_outside_their_range_are_refused() {
    let cases: [(&str, Setter, f64); 6] = [
        ("press", |t, v| t.press_mm = v, -0.01),
        ("loose", |t, v| t.loose_mm = v, MAX_CLEARANCE_MM + 0.01),
        ("sliding", |t, v| t.sliding_mm = v, f64::NAN),
        ("loose", |t, v| t.loose_mm = v, f64::INFINITY),
        ("hole_shrink", |t, v| t.hole_shrink_mm = v, -0.001),
        (
            "hole_shrink",
            |t, v| t.hole_shrink_mm = v,
            MAX_HOLE_SHRINK_MM + 0.01,
        ),
    ];
    for (field, set, value) in cases {
        let mut t = table();
        set(&mut t, value);
        let m = message(t.validate().unwrap_err());
        assert!(
            m.contains(&format!("{field} must be")),
            "{field} = {value}: {m}"
        );
    }
}

#[test]
fn ids_must_be_lowercase_words() {
    for (printer, material) in [
        ("Bambu P1S", "petg"),
        ("bambu-lab-p1s", "PETG"),
        ("", "pla"),
    ] {
        let mut t = table();
        t.printer = printer.into();
        t.material = material.into();
        let m = message(t.validate().unwrap_err());
        assert!(m.contains("lowercase words"), "{m}");
    }
}

#[test]
fn a_table_round_trips_through_json_for_targets_lock() {
    let t = table();
    let text = serde_json::to_string(&t).unwrap();
    assert!(text.contains("\"calibration\":\"uncalibrated\""), "{text}");
    let back: FitTable = serde_json::from_str(&text).unwrap();
    assert_eq!(back, t);
}

fn calibrated() -> FitTable {
    FitTable {
        calibration: Calibration::Calibrated,
        press_mm: 0.05,
        sliding_mm: 0.15,
        loose_mm: 0.3,
        hole_shrink_mm: 0.1,
        ..table()
    }
}

#[test]
fn a_calibration_round_trips_through_the_library_s_toml() {
    let t = calibrated();
    let text = t.to_toml().unwrap();
    assert!(text.contains("calibration = \"calibrated\""), "{text}");
    assert!(text.contains("press_mm = 0.05"), "{text}");
    assert_eq!(
        FitTable::kept_from_toml("bambu-lab-p1s", "petg", &text).unwrap(),
        t
    );
}

#[test]
fn a_library_row_that_is_not_its_pair_s_calibration_is_refused() {
    let text = calibrated().to_toml().unwrap();
    let err = FitTable::kept_from_toml("bambu-lab-p1p", "petg", &text).unwrap_err();
    assert_eq!(
        message(err),
        "fit table bambu-lab-p1p petg: holds the table of bambu-lab-p1s petg"
    );

    let text = table().to_toml().unwrap();
    let err = FitTable::kept_from_toml("bambu-lab-p1s", "petg", &text).unwrap_err();
    assert_eq!(
        message(err),
        "fit table bambu-lab-p1s petg: is a default table, which the app ships"
    );

    let text = FitTable {
        loose_mm: 0.1,
        ..calibrated()
    }
    .to_toml()
    .unwrap();
    let err = FitTable::kept_from_toml("bambu-lab-p1s", "petg", &text).unwrap_err();
    assert!(message(err).contains("must grow from press to sliding to loose"));

    let err = FitTable::kept_from_toml("bambu-lab-p1s", "petg", "press_mm = 0.1").unwrap_err();
    let text = message(err);
    assert!(
        text.starts_with("fit table bambu-lab-p1s petg: is not a fit table:"),
        "{text}"
    );
    let unknown = format!(
        "{}\nnote = \"hand edit\"\n",
        calibrated().to_toml().unwrap()
    );
    let err = FitTable::kept_from_toml("bambu-lab-p1s", "petg", &unknown).unwrap_err();
    let text = message(err);
    assert!(text.contains("unknown field"), "{text}");
}

// --- Default tables -----------------------------------------------------

#[test]
fn both_p1_printers_ship_default_tables() {
    let ids: Vec<&str> = builtin_printers().collect();
    assert_eq!(ids, ["bambu-lab-p1p", "bambu-lab-p1s"]);
    let printers: Vec<String> = builtin().unwrap().into_iter().map(|f| f.printer).collect();
    assert_eq!(printers, ids);
}

#[test]
fn every_printer_has_an_uncalibrated_table_for_every_built_in_material() {
    for printer in builtin_printers() {
        for material in crate::builtin_ids() {
            let t = default_table(printer, material).unwrap().unwrap();
            assert_eq!(
                (t.printer.as_str(), t.material.as_str()),
                (printer, material)
            );
            assert_eq!(t.calibration, Calibration::Uncalibrated);
            t.validate().unwrap();
        }
    }
}

#[test]
fn an_unknown_printer_or_material_has_no_default_table() {
    assert!(default_table("prusa-mk4", "pla").unwrap().is_none());
    assert!(default_table("bambu-lab-p1s", "pc").unwrap().is_none());
    assert!(builtin_fits("prusa-mk4").unwrap().is_none());
}

/// The text of a valid file, for the tests that break one thing in it.
fn file_text() -> String {
    BUILTIN[1].1.to_string()
}

fn parse_error(text: &str) -> String {
    message(DefaultFits::parse("test.toml", text).unwrap_err())
}

#[test]
fn the_file_text_used_below_is_valid() {
    DefaultFits::parse("test.toml", &file_text()).unwrap();
}

#[test]
fn a_file_without_a_built_in_material_is_refused() {
    let text = file_text().replace("[materials.tpu]", "[materials.pc]");
    let m = parse_error(&text);
    assert!(
        m.contains("no table for the built-in material \"tpu\""),
        "{m}"
    );
}

#[test]
fn a_table_for_a_material_that_is_not_built_in_is_refused() {
    let text = format!(
        "{}\n[materials.pc]\n\
         press = {{ mm = 0.1, cite = [\"sovol-fits\"] }}\n\
         sliding = {{ mm = 0.2, cite = [\"sovol-fits\"] }}\n\
         loose = {{ mm = 0.4, cite = [\"sovol-fits\"] }}\n\
         hole_shrink = {{ mm = 0.1, cite = [\"sovol-fits\"] }}\n",
        file_text()
    );
    let m = parse_error(&text);
    assert!(
        m.contains("\"pc\", which is not a built-in material"),
        "{m}"
    );
}

#[test]
fn a_file_value_that_breaks_the_order_is_refused() {
    let text = file_text().replacen("sliding = { mm = 0.20,", "sliding = { mm = 0.50,", 1);
    let m = parse_error(&text);
    assert!(m.contains("material \"pla\""), "{m}");
    assert!(m.contains("grow from press to sliding to loose"), "{m}");
}

#[test]
fn a_value_without_a_source_is_refused() {
    let text = file_text().replacen(
        "loose = { mm = 0.40, cite = [\"snapmaker-fits\"] }",
        "loose = { mm = 0.40, cite = [] }",
        1,
    );
    let m = parse_error(&text);
    assert!(m.contains("loose"), "{m}");
    assert!(m.contains("cites no source"), "{m}");
}

#[test]
fn a_value_citing_an_unlisted_source_is_refused() {
    let text = file_text().replacen("cite = [\"snapmaker-fits\"]", "cite = [\"forum-post\"]", 1);
    let m = parse_error(&text);
    assert!(m.contains("\"forum-post\""), "{m}");
}

#[test]
fn a_source_nothing_cites_is_refused() {
    let text = format!(
        "{}\n[sources.unused]\ntitle = \"Unused\"\nurl = \"https://example.com\"\nchecked = \"2026-12-21\"\n",
        file_text()
    );
    let m = parse_error(&text);
    assert!(m.contains("\"unused\""), "{m}");
}

#[test]
fn a_file_of_another_layout_version_is_refused() {
    let text = file_text().replace("schema_version = 1", "schema_version = 2");
    let m = parse_error(&text);
    assert!(m.contains("schema_version is 2"), "{m}");
}

#[test]
fn an_unknown_key_is_refused() {
    let text = file_text().replacen(
        "hole_shrink = { mm = 0.186,",
        "hole_shrink = { mm = 0.186, note = \"x\",",
        1,
    );
    let m = parse_error(&text);
    assert!(m.contains("note"), "{m}");
}

#[test]
fn a_file_must_name_the_printer_it_belongs_to() {
    let err = read_builtin("bambu-lab-p1p", &file_text()).unwrap_err();
    let m = message(err);
    assert!(m.contains("names printer \"bambu-lab-p1s\""), "{m}");
}

// --- Calibration ----------------------------------------------------------

/// The default table of the PLA the reports below were printed in.
fn pla() -> FitTable {
    default_table("bambu-lab-p1s", "pla").unwrap().unwrap()
}

/// The table `report` gives on a P1S with PLA, whose earlier results are
/// `kept`.
fn calibrate_pla(report: &CouponReport, kept: Option<&FitTable>) -> Result<FitTable, Error> {
    calibrate("bambu-lab-p1s", "pla", &COUPON, report, &pla(), kept)
}

/// Why `report` is refused: the reason the window words, and the message.
fn refused(report: &CouponReport) -> (Refusal, String) {
    let err = calibrate_pla(report, None).unwrap_err();
    let text = err.to_string();
    match err {
        Error::Calibration { refusal, .. } => (refusal, text),
        other => panic!("{other:?}"),
    }
}

/// A report like the ACW-16 template's, read from a printer that fits
/// press at 0.10, sliding at 0.20 and loose at 0.30 mm, with a steel pin
/// sliding at 0.15 mm.
fn report() -> CouponReport {
    CouponReport {
        peg: Some(vec![
            NoFit, NoFit, Press, Press, Sliding, Sliding, Loose, Loose,
        ]),
        steel: Some(vec![
            NoFit, NoFit, Press, Sliding, Sliding, Loose, Loose, Loose,
        ]),
    }
}

/// A report with the peg's row alone: `tighter` first, and `Loose` from
/// there on.
fn peg(tighter: &[StepFit]) -> CouponReport {
    CouponReport {
        peg: Some(row(tighter)),
        steel: None,
    }
}

fn steel(tighter: &[StepFit]) -> CouponReport {
    CouponReport {
        peg: None,
        steel: Some(row(tighter)),
    }
}

fn row(tighter: &[StepFit]) -> Vec<StepFit> {
    let mut row = tighter.to_vec();
    row.resize(COUPON.steps_mm.len(), Loose);
    row
}

/// The four values of a table, in its order.
fn values(t: &FitTable) -> [f64; 4] {
    FitValue::ALL.map(|value| value.mm(t))
}

fn noted<const N: usize>(notes: [(FitValue, StandIn); N]) -> BTreeMap<FitValue, StandIn> {
    BTreeMap::from(notes)
}

#[test]
fn the_coupon_has_the_r0_steps_around_a_6_mm_peg() {
    assert_eq!(
        COUPON.steps_mm,
        [0.0, 0.05, 0.10, 0.15, 0.20, 0.25, 0.30, 0.40]
    );
    assert_eq!(COUPON.peg_mm, 6.0);
    let d = COUPON.hole_diameters_mm();
    assert_eq!(d.len(), 8);
    assert_eq!(d[0], 6.0);
    assert!((d[4] - 6.4).abs() < 1e-12, "{d:?}");
    assert!((d[7] - 6.8).abs() < 1e-12, "{d:?}");
}

#[test]
fn a_report_gives_the_smallest_step_of_each_fit() {
    let t = calibrate_pla(&report(), None).unwrap();
    assert_eq!(t.calibration, Calibration::Calibrated);
    assert_eq!(
        (t.printer.as_str(), t.material.as_str()),
        ("bambu-lab-p1s", "pla")
    );
    assert_eq!(t.press_mm, 0.10);
    assert_eq!(t.sliding_mm, 0.20);
    assert_eq!(t.loose_mm, 0.30);
    assert_eq!(t.hole_shrink_mm, 0.15);
    assert_eq!(t.not_measured, noted([]));
    assert!(FitValue::ALL.into_iter().all(|value| t.knows(value)));
}

#[test]
fn the_first_and_last_steps_can_be_the_answer() {
    let r = CouponReport {
        peg: Some(row(&[
            Press, Press, Sliding, Sliding, Sliding, Sliding, Sliding,
        ])),
        steel: Some(vec![Sliding; 8]),
    };
    let t = calibrate_pla(&r, None).unwrap();
    assert_eq!(t.press_mm, 0.0);
    assert_eq!(t.sliding_mm, 0.10);
    assert_eq!(t.loose_mm, 0.40);
    assert_eq!(t.hole_shrink_mm, 0.0);
}

// The coupon of 2026-12-26 on a P1S in PLA: the peg does not go into hole
// 00, not even with force, fits hole 05 and wobbles from hole 10 on. There
// was no steel pin (ACW-230).

#[test]
fn a_peg_that_slides_right_after_a_hole_it_does_not_enter_gives_a_table() {
    let t = calibrate_pla(&peg(&[NoFit, Sliding]), None).unwrap();
    assert!(t.is_calibrated());
    assert_eq!(values(&t), [0.025, 0.05, 0.10, 0.05]);
    assert_eq!(
        t.not_measured,
        noted([
            (FitValue::Press, StandIn::BetweenHoles),
            (FitValue::HoleShrink, StandIn::PegRoom),
        ])
    );
}

#[test]
fn a_peg_that_wobbles_right_after_the_hole_that_holds_it_gives_a_table() {
    let t = calibrate_pla(&peg(&[NoFit, Press]), None).unwrap();
    assert_eq!(values(&t), [0.05, 0.075, 0.10, 0.075]);
    assert_eq!(
        t.not_measured,
        noted([
            (FitValue::Sliding, StandIn::BetweenHoles),
            (FitValue::HoleShrink, StandIn::PegRoom),
        ])
    );
}

#[test]
fn fits_no_hole_shows_share_the_way_between_its_neighbours() {
    // Both of them are missing between hole 00 and hole 05.
    let t = calibrate_pla(&peg(&[NoFit]), None).unwrap();
    assert_eq!(values(&t)[..3], [0.017, 0.033, 0.05]);
    // The last two holes are 0.10 mm apart.
    let wide = [NoFit, NoFit, NoFit, NoFit, NoFit, Press, Press];
    let t = calibrate_pla(&peg(&wide), None).unwrap();
    assert_eq!(values(&t)[..3], [0.25, 0.35, 0.40]);
    // The steel pin holds in hole 10 and rattles in hole 15.
    let t = calibrate_pla(&steel(&[NoFit, NoFit, Press]), None).unwrap();
    assert_eq!(t.hole_shrink_mm, 0.125);
    assert_eq!(
        t.not_measured.get(&FitValue::HoleShrink),
        Some(&StandIn::BetweenHoles)
    );
}

#[test]
fn the_steel_pin_can_follow_later() {
    let first = calibrate_pla(&peg(&[NoFit, Sliding]), None).unwrap();
    let pin = steel(&[NoFit, Sliding, Sliding]);
    let t = calibrate_pla(&pin, Some(&first)).unwrap();
    assert_eq!(values(&t), [0.025, 0.05, 0.10, 0.05]);
    assert_eq!(
        t.not_measured,
        noted([(FitValue::Press, StandIn::BetweenHoles)])
    );
    // The peg's row again keeps what the pin measured.
    let t = calibrate_pla(&peg(&[NoFit, Press, Press, Sliding]), Some(&t)).unwrap();
    assert_eq!(values(&t), [0.05, 0.15, 0.20, 0.05]);
    assert_eq!(t.not_measured, noted([]));
}

#[test]
fn the_steel_pin_can_come_first() {
    let t = calibrate_pla(&steel(&[NoFit, NoFit, Sliding]), None).unwrap();
    let d = pla();
    assert_eq!(values(&t), [d.press_mm, d.sliding_mm, d.loose_mm, 0.10]);
    assert_eq!(
        t.not_measured,
        noted([
            (FitValue::Press, StandIn::Default),
            (FitValue::Sliding, StandIn::Default),
            (FitValue::Loose, StandIn::Default),
        ])
    );
    let t = calibrate_pla(&peg(&[NoFit, Press, Sliding]), Some(&t)).unwrap();
    assert_eq!(values(&t), [0.05, 0.10, 0.15, 0.10]);
    assert_eq!(t.not_measured, noted([]));
}

#[test]
fn a_hole_shrinks_by_no_more_than_the_room_the_peg_moves_in() {
    let shrink = |report| {
        let t = calibrate_pla(&report, None).unwrap();
        (t.hole_shrink_mm, t.not_measured[&FitValue::HoleShrink])
    };
    // The default, 0.186 mm, would close the hole the peg moves in.
    let tight = [NoFit, NoFit, Press, Sliding];
    assert_eq!(shrink(peg(&tight)), (0.15, StandIn::PegRoom));
    let wide = [NoFit, NoFit, NoFit, Press, Sliding];
    assert_eq!(shrink(peg(&wide)), (pla().hole_shrink_mm, StandIn::Default));
    // A second report starts from the default again, not from the first.
    let first = calibrate_pla(&peg(&[NoFit, Sliding]), None).unwrap();
    let t = calibrate_pla(&peg(&wide), Some(&first)).unwrap();
    assert_eq!(t.hole_shrink_mm, pla().hole_shrink_mm);
}

#[test]
fn a_value_corrected_from_a_print_counts_as_known() {
    // The user's prints moved the hole shrink of the default (F-904).
    let corrected = FitTable {
        calibration: Calibration::Corrected,
        hole_shrink_mm: 0.236,
        ..pla()
    };
    let t = calibrate_pla(&peg(&[NoFit, Sliding]), Some(&corrected)).unwrap();
    assert_eq!(values(&t), [0.025, 0.05, 0.10, 0.236]);
    assert!(t.knows(FitValue::HoleShrink));
}

#[test]
fn a_table_knows_what_the_user_s_print_decides() {
    let t = calibrate_pla(&peg(&[NoFit, Sliding]), None).unwrap();
    assert!(t.knows(FitValue::Press) && t.knows(FitValue::Sliding));
    assert!(!t.knows(FitValue::HoleShrink));
    assert_eq!(t.fit_source(), "calibrated:bambu-lab-p1s/pla");
    assert_eq!(
        t.fit_source_of(&[FitValue::Press]),
        "calibrated:bambu-lab-p1s/pla"
    );
    assert_eq!(
        t.fit_source_of(&[FitValue::Press, FitValue::HoleShrink]),
        "estimated:bambu-lab-p1s/pla"
    );
    let d = pla();
    assert!(FitValue::ALL.into_iter().all(|value| !d.knows(value)));
    assert_eq!(
        d.fit_source_of(&[FitValue::HoleShrink]),
        "default:bambu-lab-p1s/pla"
    );
}

#[test]
fn what_was_not_measured_round_trips_through_both_files() {
    let t = calibrate_pla(&peg(&[NoFit, Sliding]), None).unwrap();
    let text = t.to_toml().unwrap();
    assert!(text.contains("[not_measured]"), "{text}");
    assert!(text.contains("press = \"between_holes\""), "{text}");
    assert!(text.contains("hole_shrink = \"peg_room\""), "{text}");
    assert_eq!(
        FitTable::kept_from_toml("bambu-lab-p1s", "pla", &text).unwrap(),
        t
    );
    let json = serde_json::to_string(&t).unwrap();
    assert_eq!(serde_json::from_str::<FitTable>(&json).unwrap(), t);
    // A full calibration reads and writes as before.
    let full = calibrate_pla(&report(), None).unwrap();
    assert!(!full.to_toml().unwrap().contains("not_measured"));
}

#[test]
fn a_table_that_notes_the_wrong_values_is_refused() {
    let with = |calibration, not_measured| {
        let table = FitTable {
            calibration,
            not_measured,
            ..table()
        };
        message(table.validate().unwrap_err())
    };
    let one = noted([(FitValue::Press, StandIn::Default)]);
    let m = with(Calibration::Uncalibrated, one);
    assert!(m.contains("only a calibrated table"), "{m}");
    let all = FitValue::ALL.map(|value| (value, StandIn::Default));
    let m = with(Calibration::Calibrated, noted(all));
    assert!(m.contains("at least one value"), "{m}");
    let peg = noted([(FitValue::Press, StandIn::PegRoom)]);
    let m = with(Calibration::Calibrated, peg);
    assert!(m.contains("the room the peg needs"), "{m}");
}

#[test]
fn a_report_without_a_full_row_is_refused() {
    let (why, m) = refused(&CouponReport::default());
    assert_eq!(why, Refusal::Incomplete);
    assert!(m.contains("neither the printed peg's row"), "{m}");
    let mut r = report();
    r.peg.as_mut().unwrap().pop();
    let (why, m) = refused(&r);
    assert_eq!(why, Refusal::Incomplete);
    assert!(
        m.contains("the peg row has 7 fits, and the coupon has 8 holes"),
        "{m}"
    );
    let mut r = report();
    r.steel.as_mut().unwrap().push(Loose);
    let (_, m) = refused(&r);
    assert!(m.contains("the steel row has 9 fits"), "{m}");
}

#[test]
fn a_fit_that_gets_tighter_at_a_larger_step_is_refused() {
    let mut r = report();
    r.peg.as_mut().unwrap()[5] = Press;
    let (why, m) = refused(&r);
    assert_eq!(why, Refusal::Order);
    assert!(
        m.contains("the peg row is tighter at 0.25 mm (press) than at 0.2 mm (sliding)"),
        "{m}"
    );
    let mut r = report();
    r.steel.as_mut().unwrap()[1] = Sliding;
    let (why, m) = refused(&r);
    assert_eq!(why, Refusal::Order);
    assert!(
        m.contains("the steel row is tighter at 0.1 mm (press)"),
        "{m}"
    );
}

#[test]
fn a_fit_beyond_the_coupon_is_refused() {
    let all = |fit| Some(vec![fit; COUPON.steps_mm.len()]);
    let only_peg = |peg| CouponReport { peg, steel: None };
    let only_steel = |steel| CouponReport { peg: None, steel };
    for (report, why, says) in [
        (peg(&[]), Refusal::PegTooLoose, "a press fit"),
        (peg(&[Sliding]), Refusal::PegTooLoose, "a press fit"),
        (only_peg(all(NoFit)), Refusal::PegTooTight, "a press fit"),
        (only_peg(all(Press)), Refusal::PegTooTight, "a sliding fit"),
        (
            only_peg(Some(vec![
                NoFit, Press, Press, Sliding, Sliding, Sliding, Sliding, Sliding,
            ])),
            Refusal::PegTooTight,
            "a loose fit",
        ),
        (steel(&[]), Refusal::PinTooLoose, "a sliding fit"),
        (
            only_steel(all(Press)),
            Refusal::PinTooTight,
            "a sliding fit",
        ),
    ] {
        let (refusal, m) = refused(&report);
        assert_eq!(refusal, why, "{m}");
        assert!(m.contains(says), "{m}");
        assert!(m.contains("outside the coupon's steps"), "{m}");
    }
}

#[test]
fn a_calibration_error_names_the_table() {
    let (_, m) = refused(&CouponReport::default());
    assert!(m.starts_with("calibration of bambu-lab-p1s pla:"), "{m}");
}

#[test]
fn a_calibrated_table_keeps_the_table_rules() {
    let err = calibrate("Bambu P1S", "pla", &COUPON, &report(), &pla(), None).unwrap_err();
    assert!(message(err).contains("lowercase words"));
}

#[test]
fn a_report_reads_from_json() {
    let r: CouponReport = serde_json::from_str(
        r#"{ "peg": ["no_fit", "no_fit", "press", "press", "sliding", "sliding", "loose", "loose"],
             "steel": ["no_fit", "no_fit", "press", "sliding", "sliding", "loose", "loose", "loose"] }"#,
    )
    .unwrap();
    assert_eq!(r, report());
    let r: CouponReport = serde_json::from_str(
        r#"{ "peg": ["no_fit", "sliding", "loose", "loose", "loose", "loose", "loose", "loose"] }"#,
    )
    .unwrap();
    assert_eq!(r, peg(&[NoFit, Sliding]));
}

#[test]
fn a_hole_shrinks_less_the_larger_it_is() {
    // Bambu Studio's curve: 0.23415 - 0.008 x d mm per side, held between
    // 0.088 and 0.22 mm.
    assert!((hole_compensation_mm(6.0) - 0.18615).abs() < 1e-12);
    assert_eq!(hole_compensation_mm(1.0), 0.22);
    assert_eq!(hole_compensation_mm(22.0), 0.088);
    // The table holds the shrink at the coupon's 6 mm; other sizes follow
    // the curve, scaled to it.
    let table = FitTable {
        printer: "bambu-lab-p1s".into(),
        material: "pla".into(),
        calibration: Calibration::Calibrated,
        press_mm: 0.05,
        sliding_mm: 0.15,
        loose_mm: 0.30,
        hole_shrink_mm: 0.10,
        hole_shrink_even_mm: 0.0,
        not_measured: BTreeMap::new(),
    };
    assert!((table.hole_shrink_at_mm(6.0) - 0.10).abs() < 1e-12);
    assert!((table.hole_shrink_at_mm(22.0) - 0.10 * 0.088 / 0.18615).abs() < 1e-12);
    assert!(table.hole_shrink_at_mm(4.0) > table.hole_shrink_at_mm(6.0));
    // What a print added is the same at every size, and never makes a hole
    // smaller than designed.
    let tight = FitTable {
        hole_shrink_mm: 0.15,
        hole_shrink_even_mm: 0.05,
        ..table.clone()
    };
    for d_mm in [4.0, 6.0, 22.0] {
        let more = tight.hole_shrink_at_mm(d_mm) - table.hole_shrink_at_mm(d_mm);
        assert!((more - 0.05).abs() < 1e-12);
    }
    let loose = FitTable {
        hole_shrink_mm: 0.02,
        hole_shrink_even_mm: -0.08,
        ..table.clone()
    };
    assert_eq!(loose.hole_shrink_at_mm(22.0), 0.0);
    let none = FitTable {
        hole_shrink_mm: 0.0,
        ..table
    };
    assert_eq!(none.hole_shrink_at_mm(22.0), 0.0);
}

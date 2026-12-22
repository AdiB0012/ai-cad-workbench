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
        FitTable::calibrated_from_toml("bambu-lab-p1s", "petg", &text).unwrap(),
        t
    );
}

#[test]
fn a_library_row_that_is_not_its_pair_s_calibration_is_refused() {
    let text = calibrated().to_toml().unwrap();
    let err = FitTable::calibrated_from_toml("bambu-lab-p1p", "petg", &text).unwrap_err();
    assert_eq!(
        message(err),
        "fit table bambu-lab-p1p petg: holds the table of bambu-lab-p1s petg"
    );

    let text = table().to_toml().unwrap();
    let err = FitTable::calibrated_from_toml("bambu-lab-p1s", "petg", &text).unwrap_err();
    assert_eq!(
        message(err),
        "fit table bambu-lab-p1s petg: is not a calibrated table"
    );

    let text = FitTable {
        loose_mm: 0.1,
        ..calibrated()
    }
    .to_toml()
    .unwrap();
    let err = FitTable::calibrated_from_toml("bambu-lab-p1s", "petg", &text).unwrap_err();
    assert!(message(err).contains("must grow from press to sliding to loose"));

    let err =
        FitTable::calibrated_from_toml("bambu-lab-p1s", "petg", "press_mm = 0.1").unwrap_err();
    let text = message(err);
    assert!(
        text.starts_with("fit table bambu-lab-p1s petg: is not a fit table:"),
        "{text}"
    );
    let unknown = format!(
        "{}\nnote = \"hand edit\"\n",
        calibrated().to_toml().unwrap()
    );
    let err = FitTable::calibrated_from_toml("bambu-lab-p1s", "petg", &unknown).unwrap_err();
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

/// A report like the ACW-16 template's, read from a printer that fits
/// press at 0.10, sliding at 0.20 and loose at 0.30 mm, with a steel pin
/// sliding at 0.15 mm.
fn report() -> CouponReport {
    CouponReport {
        peg: vec![NoFit, NoFit, Press, Press, Sliding, Sliding, Loose, Loose],
        steel: vec![NoFit, NoFit, Press, Sliding, Sliding, Loose, Loose, Loose],
    }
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
    let t = calibrate("bambu-lab-p1s", "pla", &COUPON, &report()).unwrap();
    assert_eq!(t.calibration, Calibration::Calibrated);
    assert_eq!(
        (t.printer.as_str(), t.material.as_str()),
        ("bambu-lab-p1s", "pla")
    );
    assert_eq!(t.press_mm, 0.10);
    assert_eq!(t.sliding_mm, 0.20);
    assert_eq!(t.loose_mm, 0.30);
    assert_eq!(t.hole_shrink_mm, 0.15);
}

#[test]
fn the_first_and_last_steps_can_be_the_answer() {
    let r = CouponReport {
        peg: vec![
            Press, Press, Sliding, Sliding, Sliding, Sliding, Sliding, Loose,
        ],
        steel: vec![Sliding; 8],
    };
    let t = calibrate("bambu-lab-p1s", "pla", &COUPON, &r).unwrap();
    assert_eq!(t.press_mm, 0.0);
    assert_eq!(t.sliding_mm, 0.10);
    assert_eq!(t.loose_mm, 0.40);
    assert_eq!(t.hole_shrink_mm, 0.0);
}

#[test]
fn a_row_with_the_wrong_number_of_fits_is_refused() {
    let mut r = report();
    r.peg.pop();
    let m = message(calibrate("bambu-lab-p1s", "pla", &COUPON, &r).unwrap_err());
    assert!(
        m.contains("the peg row has 7 fits, and the coupon has 8 holes"),
        "{m}"
    );
    let mut r = report();
    r.steel.push(Loose);
    let m = message(calibrate("bambu-lab-p1s", "pla", &COUPON, &r).unwrap_err());
    assert!(m.contains("the steel row has 9 fits"), "{m}");
}

#[test]
fn a_fit_that_gets_tighter_at_a_larger_step_is_refused() {
    let mut r = report();
    r.peg[5] = Press;
    let m = message(calibrate("bambu-lab-p1s", "pla", &COUPON, &r).unwrap_err());
    assert!(
        m.contains("the peg row is tighter at 0.25 mm (press) than at 0.2 mm (sliding)"),
        "{m}"
    );
    let mut r = report();
    r.steel[1] = Sliding;
    let m = message(calibrate("bambu-lab-p1s", "pla", &COUPON, &r).unwrap_err());
    assert!(
        m.contains("the steel row is tighter at 0.1 mm (press)"),
        "{m}"
    );
}

#[test]
fn a_report_that_leaves_out_a_peg_fit_is_refused() {
    for (missing, peg) in [
        (
            "press",
            vec![NoFit, NoFit, Sliding, Sliding, Sliding, Loose, Loose, Loose],
        ),
        (
            "sliding",
            vec![NoFit, Press, Press, Press, Loose, Loose, Loose, Loose],
        ),
        (
            "loose",
            vec![
                NoFit, Press, Press, Sliding, Sliding, Sliding, Sliding, Sliding,
            ],
        ),
    ] {
        let r = CouponReport {
            peg,
            steel: report().steel,
        };
        let m = message(calibrate("bambu-lab-p1s", "pla", &COUPON, &r).unwrap_err());
        assert!(
            m.contains(&format!("no hole gave the printed peg a {missing} fit")),
            "{m}"
        );
    }
}

#[test]
fn a_report_without_a_sliding_steel_pin_is_refused() {
    let r = CouponReport {
        peg: report().peg,
        steel: vec![NoFit, NoFit, Press, Press, Loose, Loose, Loose, Loose],
    };
    let m = message(calibrate("bambu-lab-p1s", "pla", &COUPON, &r).unwrap_err());
    assert!(
        m.contains("no hole gave the steel pin a sliding fit"),
        "{m}"
    );
}

#[test]
fn a_calibration_error_names_the_table() {
    let mut r = report();
    r.peg.clear();
    match calibrate("bambu-lab-p1s", "petg", &COUPON, &r).unwrap_err() {
        Error::Calibration { table, .. } => assert_eq!(table, "bambu-lab-p1s petg"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_calibrated_table_keeps_the_table_rules() {
    let err = calibrate("Bambu P1S", "pla", &COUPON, &report()).unwrap_err();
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
    };
    assert!((table.hole_shrink_at_mm(6.0) - 0.10).abs() < 1e-12);
    assert!((table.hole_shrink_at_mm(22.0) - 0.10 * 0.088 / 0.18615).abs() < 1e-12);
    assert!(table.hole_shrink_at_mm(4.0) > table.hole_shrink_at_mm(6.0));
    let none = FitTable {
        hole_shrink_mm: 0.0,
        ..table
    };
    assert_eq!(none.hole_shrink_at_mm(22.0), 0.0);
}

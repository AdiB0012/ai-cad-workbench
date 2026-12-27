use super::*;
use crate::fit::Calibration;

/// The P1S default for PLA: press 0.10, sliding 0.20, loose 0.40 mm.
fn table() -> FitTable {
    FitTable {
        printer: "bambu-lab-p1s".into(),
        material: "pla".into(),
        calibration: Calibration::Uncalibrated,
        press_mm: 0.10,
        sliding_mm: 0.20,
        loose_mm: 0.40,
        hole_shrink_mm: 0.186,
        not_measured: Default::default(),
    }
}

fn material(id: &str) -> Material {
    crate::builtin_material(id).unwrap().unwrap()
}

#[test]
fn the_shipped_data_reads_and_covers_every_rigid_built_in_material() {
    let rules = builtin().unwrap();
    let ids: Vec<&str> = rules.moduli.keys().map(String::as_str).collect();
    assert_eq!(ids, ["abs", "asa", "pa", "pa-cf", "petg", "pla"]);
    for id in crate::builtin_ids().filter(|id| *id != "tpu") {
        assert!(rules.strain_limit(&material(id)).is_ok(), "{id}");
    }
    assert_eq!(rules.moduli["pla"].youngs_xy_mpa, 2580.0);
    assert_eq!(rules.moduli["pla"].cite, ["bambu-pla-basic"]);
}

#[test]
fn the_strain_limit_is_strength_over_stiffness_the_smaller_way() {
    let rules = builtin().unwrap();
    // PLA: 35 / 2580 along the layers is below 31 / 2060 across them.
    let pla = rules.strain_limit(&material("pla")).unwrap();
    assert!((pla - 35.0 / 2580.0).abs() < 1e-12);
    // PETG: 35 / 2550 across the layers is below 51 / 2780 along them.
    let petg = rules.strain_limit(&material("petg")).unwrap();
    assert!((petg - 35.0 / 2550.0).abs() < 1e-12);
    // A little over 1 % for PLA, PETG, ABS and ASA, about 2 % for the
    // nylons.
    for id in ["pla", "petg", "abs", "asa", "pa", "pa-cf"] {
        let limit = rules.strain_limit(&material(id)).unwrap();
        assert!((0.012..0.03).contains(&limit), "{id}: {limit}");
    }
}

#[test]
fn a_material_the_user_added_takes_the_moduli_it_was_copied_from() {
    let rules = builtin().unwrap();
    let mut copy = material("pla");
    copy.id = "user-stiff-pla".into();
    copy.fit_material = Some("pla".into());
    copy.strength.tensile_xy_mpa = 25.8;
    // Its own strength, PLA's moduli: 25.8 / 2580.
    let limit = rules.strain_limit(&copy).unwrap();
    assert!((limit - 0.01).abs() < 1e-12);
}

#[test]
fn tpu_has_no_strain_limit() {
    let err = builtin()
        .unwrap()
        .strain_limit(&material("tpu"))
        .unwrap_err();
    let text = err.to_string();
    assert!(text.contains("material tpu has no strain limit"), "{text}");
    assert!(text.contains("abs, asa, pa, pa-cf, petg, pla"), "{text}");
}

#[test]
fn a_hook_is_as_thick_as_the_strain_limit_allows() {
    // Bayer's design 1: h = 0.67 x 1.3566 % x 15² / 1.2 = 1.7042 mm.
    let limit = 35.0 / 2580.0;
    let h = hook(15.0, 6.0, 1.2, SnapUse::Once, limit, "pla").unwrap();
    assert_eq!(h.thickness_mm, 1.704);
    assert_eq!(h.root_fillet_mm, 0.852);
    // 1.2 / tan 30 degrees.
    assert_eq!(h.lead_mm, 2.078);
    assert_eq!(h.strain_pct, 1.357);
    assert_eq!((h.length_mm, h.width_mm, h.undercut_mm), (15.0, 6.0, 1.2));
    assert_eq!(h.material, "pla");
    // The arm bends the undercut at no more than the limit.
    let strain = h.thickness_mm * h.undercut_mm / (CANTILEVER_FACTOR * 15.0 * 15.0);
    assert!(strain <= limit, "{strain}");
}

#[test]
fn parts_that_come_apart_often_bend_to_sixty_percent() {
    let limit = 35.0 / 2580.0;
    let h = hook(15.0, 6.0, 1.2, SnapUse::Repeated, limit, "pla").unwrap();
    assert_eq!(h.thickness_mm, 1.022);
    assert_eq!(h.root_fillet_mm, 0.511);
    assert_eq!(h.strain_pct, 0.814);
}

#[test]
fn an_arm_thicker_than_it_is_long_is_refused() {
    let err = hook(5.0, 6.0, 0.01, SnapUse::Once, 35.0 / 2580.0, "pla").unwrap_err();
    let text = err.to_string();
    assert!(text.contains("thicker than it is long"), "{text}");
    assert!(text.contains("1.357 %"), "{text}");
    // A longer arm is relatively thicker still; a shorter one helps.
    assert!(
        text.contains("a shorter arm or a larger undercut"),
        "{text}"
    );
}

#[test]
fn an_arm_thinner_than_a_micrometre_is_refused() {
    // 0.67 x 1.357 % x 1² / 100 is 0.09 µm, which rounds down to nothing.
    let err = hook(1.0, 6.0, 100.0, SnapUse::Once, 35.0 / 2580.0, "pla").unwrap_err();
    let text = err.to_string();
    assert!(text.contains("thinner than a micrometre"), "{text}");
    assert!(
        text.contains("a longer arm or a smaller undercut"),
        "{text}"
    );
    // One micrometre is the thinnest arm made; the print checks judge it.
    let thin = hook(1.0, 6.0, 9.0, SnapUse::Once, 35.0 / 2580.0, "pla").unwrap();
    assert_eq!(thin.thickness_mm, 0.001);
}

#[test]
fn a_catch_grows_by_the_fit_on_each_side_and_in_depth() {
    let t = table();
    let c = catch(6.0, 1.2, FitClass::Loose, Some(&t)).unwrap();
    assert_eq!(c.width_mm, 6.8);
    assert_eq!(c.length_mm, 2.878);
    assert_eq!(c.depth_mm, 1.6);
    assert_eq!(c.uses, [FitValue::Loose]);
    let err = catch(6.0, 1.2, FitClass::Loose, None).unwrap_err();
    assert!(
        err.to_string().contains("a snap fit's catch grows by"),
        "{err}"
    );
}

#[test]
fn data_that_breaks_a_rule_is_refused() {
    let bad = TEXT.replace("youngs_xy_mpa = 2580.0", "youngs_xy_mpa = 0.0");
    let err = SnapFitRules::parse("bad.toml", &bad).unwrap_err();
    assert!(
        err.to_string()
            .contains("moduli.pla.youngs_xy_mpa must be above zero"),
        "{err}"
    );
    let uncited = TEXT.replace("cite = [\"bambu-pla-basic\"]", "cite = []");
    assert!(SnapFitRules::parse("bad.toml", &uncited).is_err());
    let newer = TEXT.replace("schema_version = 1", "schema_version = 2");
    assert!(SnapFitRules::parse("bad.toml", &newer).is_err());
}

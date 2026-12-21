//! The built-in materials hold the values their makers publish (F-502).
//! Each expected value below was read from the source the material cites,
//! on the day the source records as checked. A change to a material's
//! numbers has to change this test too, which keeps the data and its
//! sources in step.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helper below, which is not itself a #[test] function.
#![allow(clippy::unwrap_used)]

use acw_rules::{Material, builtin, builtin_material};

fn material(id: &str) -> Material {
    builtin_material(id).unwrap().unwrap()
}

#[test]
fn every_material_of_f502_ships() {
    let names: Vec<String> = builtin().unwrap().into_iter().map(|m| m.name).collect();
    assert_eq!(names, ["PLA", "PETG", "ASA", "ABS", "PA", "PA-CF", "TPU"]);
}

#[test]
fn each_material_names_the_filament_its_values_come_from() {
    for (id, based_on) in [
        ("pla", "Bambu PLA Basic"),
        ("petg", "Bambu PETG Basic"),
        ("asa", "Bambu ASA"),
        ("abs", "Bambu ABS"),
        // Bambu Lab sells no unfilled PA.
        ("pa", "Polymaker PolyMide CoPA"),
        ("pa-cf", "Bambu PAHT-CF"),
        ("tpu", "Bambu TPU 95A HF"),
    ] {
        assert_eq!(material(id).based_on, based_on, "{id}");
    }
}

#[test]
fn density_strength_and_heat_limit_match_the_datasheets() {
    // Each datasheet's "Physical Properties" and "Mechanical Properties":
    // density (ISO 1183), tensile strength X-Y and Z (ISO 527) and heat
    // deflection temperature at 0.45 MPa (ISO 75), of printed test bars.
    // PolyMide CoPA: the dry bars, annealed at 80 °C.
    for (id, density, xy, z, hdt) in [
        ("pla", 1.24, 35.0, 31.0, Some(57.0)),
        ("petg", 1.25, 51.0, 35.0, Some(71.0)),
        ("asa", 1.05, 37.0, 31.0, Some(100.0)),
        ("abs", 1.05, 33.0, 28.0, Some(87.0)),
        ("pa", 1.12, 78.0, 45.8, Some(111.0)),
        ("pa-cf", 1.06, 92.0, 47.0, Some(194.0)),
        // TPU 95A HF: the datasheet gives N/A for heat deflection and
        // softening temperatures.
        ("tpu", 1.22, 27.3, 22.3, None),
    ] {
        let m = material(id);
        assert_eq!(m.density.g_per_cm3, density, "{id}");
        assert_eq!(m.strength.tensile_xy_mpa, xy, "{id}");
        assert_eq!(m.strength.tensile_z_mpa, z, "{id}");
        let heat = m.heat_limit.map(|h| (h.hdt_c, h.load_mpa));
        assert_eq!(heat, hdt.map(|t| (t, 0.45)), "{id}");
    }
}

#[test]
fn only_abs_has_a_published_shrinkage() {
    // Prusa Knowledge Base, "ABS": "The shrinkage factor of this material
    // is usually somewhere around 1-2%." No maker publishes a number for
    // the others (owner decision, ACW-55).
    for m in builtin().unwrap() {
        match m.id.as_str() {
            "abs" => {
                let s = m.shrinkage.unwrap();
                assert_eq!((s.min_pct, s.max_pct), (1.0, 2.0));
            }
            id => assert_eq!(m.shrinkage, None, "{id}"),
        }
    }
}

#[test]
fn the_test_bars_are_described_as_the_datasheets_describe_them() {
    // Each datasheet's note under "Specimen Test" (Bambu) or under its
    // mechanical properties (Polymaker). PETG Basic's names no annealing.
    for (id, condition) in [
        ("pla", "Test bars annealed and dried at 55 °C for 8 h"),
        (
            "petg",
            "Test bars as printed; the datasheet names no annealing",
        ),
        ("asa", "Test bars annealed and dried at 80 °C for 12 h"),
        ("abs", "Test bars annealed and dried at 80 °C for 12 h"),
        (
            "pa",
            "Dry test bars, annealed at 80 °C for 6 h and dried for 48 h",
        ),
        ("pa-cf", "Test bars annealed and dried at 80 °C for 12 h"),
        ("tpu", "Test bars annealed and dried at 70 °C for 12 h"),
    ] {
        let m = material(id);
        assert_eq!(m.strength.condition, condition, "{id}");
        if let Some(heat) = m.heat_limit {
            assert_eq!(heat.condition, condition, "{id}");
        }
    }
}

#[test]
fn the_minimum_wall_is_two_perimeters_everywhere() {
    // Two perimeters for every material (owner decision, ACW-55). The
    // cited Prusa Knowledge Base article, "Modeling with 3D printing in
    // mind", section "Thin walls and minimum feature size", marks one
    // perimeter as the thinnest wall that prints, and a wall between one
    // and two perimeters as one that does not.
    for m in builtin().unwrap() {
        assert_eq!(m.min_wall.perimeters, 2, "{}", m.id);
        assert_eq!(m.min_wall.cite, ["prusa-modeling"], "{}", m.id);
    }
}

#[test]
fn every_source_is_a_maker_or_prusa() {
    // Owner decision (ACW-55, ACW-60): the values come from vendor sites.
    let hosts = [
        "https://wiki.bambulab.com/",
        "https://store.bblcdn.com/",
        "https://wiki.polymaker.com/",
        "https://help.prusa3d.com/",
    ];
    for m in builtin().unwrap() {
        for (key, source) in &m.sources {
            assert!(
                hosts.iter().any(|h| source.url.starts_with(h)),
                "{} source {key}: {}",
                m.id,
                source.url
            );
        }
    }
}

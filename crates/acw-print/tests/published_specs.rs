//! The built-in profiles hold the values Bambu Lab publishes (F-801). Each
//! expected value below was read from the source the profile cites, on
//! the day the source records as checked. A change to a profile's numbers
//! has to change this test too, which keeps the data and its sources in
//! step.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helper below, which is not itself a #[test] function.
#![allow(clippy::unwrap_used)]

use acw_print::{NozzleMaterial, PrinterProfile, builtin, builtin_profile};

fn profile(id: &str) -> PrinterProfile {
    builtin_profile(id).unwrap().unwrap()
}

#[test]
fn both_p1_profiles_ship() {
    let names: Vec<String> = builtin().unwrap().into_iter().map(|p| p.name).collect();
    assert_eq!(names, ["Bambu Lab P1P", "Bambu Lab P1S"]);
}

#[test]
fn the_build_volume_is_256_mm_on_each_axis() {
    // Bambu Lab Wiki, "Print volume limitations": "the X1 series, P1
    // series, and A1 all have a build volume of 256x256x256mm".
    for id in ["bambu-lab-p1p", "bambu-lab-p1s"] {
        let b = profile(id).build_volume;
        assert_eq!((b.x_mm, b.y_mm, b.z_mm), (256.0, 256.0, 256.0), "{id}");
    }
}

#[test]
fn the_usable_volume_follows_bambu_studio_limits() {
    // Same page: Bambu Studio's default printable height is 250 mm, and
    // the filament cutter's stopper costs 18 x 28 mm in the front-left
    // corner. Nothing else is held back from the plate.
    for id in ["bambu-lab-p1p", "bambu-lab-p1s"] {
        let u = profile(id).usable;
        assert_eq!((u.x_mm, u.y_mm, u.height_mm), (256.0, 256.0, 250.0), "{id}");
        assert_eq!(u.edge_margin_mm, 0.0, "{id}");
        assert_eq!(u.exclusion_zones.len(), 1, "{id}");
        let zone = &u.exclusion_zones[0];
        assert_eq!(zone.name, "Filament cutter stopper");
        assert_eq!(
            (zone.x_min_mm, zone.y_min_mm, zone.x_max_mm, zone.y_max_mm),
            (0.0, 0.0, 18.0, 28.0),
            "{id}"
        );
    }
}

#[test]
fn only_the_p1s_is_enclosed() {
    // Bambu Lab Wiki, "Filament guide": the P1P is an open-frame printer,
    // the P1S an enclosed one.
    let enclosed = |id| profile(id).enclosure.unwrap().enclosed;
    assert!(!enclosed("bambu-lab-p1p"));
    assert!(enclosed("bambu-lab-p1s"));
}

#[test]
fn nozzles_are_the_p1_series_hotends() {
    // P1S Specifications: stainless steel, 0.4 mm included, 0.2 mm
    // optional. P1P box: a stainless steel 0.4 mm hotend. Store, "Bambu
    // Hotend - P1 Series": 0.2 mm stainless steel, and 0.4, 0.6 and 0.8 mm
    // hardened steel.
    use NozzleMaterial::{HardenedSteel, StainlessSteel};
    for id in ["bambu-lab-p1p", "bambu-lab-p1s"] {
        let p = profile(id);
        let nozzles: Vec<(f64, NozzleMaterial, bool)> = p
            .nozzles
            .iter()
            .map(|n| (n.diameter_mm, n.material, n.included))
            .collect();
        assert_eq!(
            nozzles,
            [
                (0.4, StainlessSteel, true),
                (0.2, StainlessSteel, false),
                (0.4, HardenedSteel, false),
                (0.6, HardenedSteel, false),
                (0.8, HardenedSteel, false),
            ],
            "{id}"
        );
    }
}

#[test]
fn layer_heights_are_bambu_studios() {
    // min_layer_height and max_layer_height in Bambu Studio's printer
    // presets: "Bambu Lab P1P 0.2 nozzle.json" and its 0.6 and 0.8 mm
    // siblings, the same for the P1S. The 0.4 mm presets take theirs from
    // fdm_machine_common.json.
    for id in ["bambu-lab-p1p", "bambu-lab-p1s"] {
        for n in profile(id).nozzles {
            let expected = match n.diameter_mm {
                0.2 => (0.04, 0.14),
                0.4 => (0.08, 0.28),
                0.6 => (0.12, 0.42),
                0.8 => (0.16, 0.56),
                other => panic!("{id}: a {other} mm nozzle"),
            };
            assert_eq!((n.min_layer_mm, n.max_layer_mm), expected, "{id}");
        }
    }
}

#[test]
fn plates_are_the_four_listed_and_supertack() {
    // P1S Specifications, "Compatible Build Plate", with the Textured PEI
    // Plate in the box of both printers; the SuperTack page lists the P1
    // series as compatible.
    for id in ["bambu-lab-p1p", "bambu-lab-p1s"] {
        let p = profile(id);
        let plates: Vec<(&str, bool)> = p
            .plates
            .iter()
            .map(|plate| (plate.id.as_str(), plate.included))
            .collect();
        assert_eq!(
            plates,
            [
                ("textured_pei", true),
                ("cool", false),
                ("engineering", false),
                ("high_temperature", false),
                ("cool_supertack", false),
            ],
            "{id}"
        );
    }
}

#[test]
fn print_defaults_are_bambu_studio_presets() {
    // Bambu Studio's machine preset for each P1 nozzle names its default
    // process preset, which inherits these values from
    // fdm_process_common.json and one nozzle's file (ACW-51). The P1P's
    // presets are its own and the P1S takes the X1C's; their values agree.
    for id in ["bambu-lab-p1p", "bambu-lab-p1s"] {
        let p = profile(id);
        let defaults: Vec<_> = p
            .print_defaults
            .iter()
            .map(|d| {
                (
                    d.nozzle_mm,
                    d.layer_height_mm,
                    d.line_width_mm,
                    d.wall_loops,
                    d.top_shell_layers,
                    d.bottom_shell_layers,
                    d.sparse_infill_pct,
                )
            })
            .collect();
        assert_eq!(
            defaults,
            [
                (0.4, 0.2, 0.42, 2, 5, 3, 15.0),
                (0.2, 0.1, 0.22, 4, 7, 5, 15.0),
                (0.6, 0.3, 0.62, 2, 3, 3, 15.0),
                (0.8, 0.4, 0.82, 2, 3, 3, 15.0),
            ],
            "{id}"
        );
    }
}

#[test]
fn every_source_is_bambu_labs_own() {
    // Owner decision on ACW-60: vendor data, each value with its source.
    // Bambu Studio's repository is Bambu Lab's too; its address holds a
    // commit, so the values stay checkable.
    for p in builtin().unwrap() {
        for (key, source) in &p.sources {
            let address = source.url.trim_start_matches("https://");
            let host = address.split('/').next().unwrap();
            // A folder (`tree`) or a file (`blob`) at a commit.
            let commit = ["tree", "blob"].into_iter().find_map(|kind| {
                address
                    .strip_prefix(&format!("github.com/bambulab/BambuStudio/{kind}/"))
                    .and_then(|rest| rest.split('/').next())
            });
            assert!(
                host == "bambulab.com"
                    || host.ends_with(".bambulab.com")
                    || commit.is_some_and(|c| c.len() == 40),
                "{}: source {key} is on {host}",
                p.id
            );
        }
    }
}

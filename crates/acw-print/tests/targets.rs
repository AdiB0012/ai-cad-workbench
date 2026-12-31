//! Manufacturing targets (F-800): what a change of a target selects, what
//! it pins, and what a target read back from `targets.lock` must keep.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use acw_print::target::target_name;
use acw_print::{
    Catalog, Connection, Error, Nozzle, NozzleChoice, NozzleMaterial, Selection, SelectionChange,
    Target,
};
use acw_rules::fit::{Calibration, FitTable, StandIn};
use acw_rules::hole::FitValue;

const P1S: &str = "bambu-lab-p1s";
const P1P: &str = "bambu-lab-p1p";

fn catalog() -> Catalog {
    Catalog::builtin().unwrap()
}

fn change(printer: Option<&str>, material: Option<&str>) -> SelectionChange {
    SelectionChange {
        printer: printer.map(str::to_string),
        material: material.map(str::to_string),
        ..SelectionChange::default()
    }
}

fn petg() -> Selection {
    catalog()
        .select(None, &change(Some(P1S), Some("petg")))
        .unwrap()
}

fn choice(err: Error) -> (String, String) {
    match err {
        Error::Choice { field, message } => (field, message),
        other => panic!("not a choice error: {other:?}"),
    }
}

/// A calibrated table for the pair, distinct from every default.
fn calibrated(printer: &str, material: &str) -> FitTable {
    FitTable {
        printer: printer.into(),
        material: material.into(),
        calibration: Calibration::Calibrated,
        press_mm: 0.07,
        sliding_mm: 0.17,
        loose_mm: 0.33,
        hole_shrink_mm: 0.15,
        hole_shrink_even_mm: 0.0,
        not_measured: Default::default(),
    }
}

#[test]
fn a_first_target_takes_the_printers_own_nozzle_and_plate() {
    assert_eq!(
        petg(),
        Selection {
            printer: P1S.into(),
            nozzle: NozzleChoice {
                diameter_mm: 0.4,
                material: NozzleMaterial::StainlessSteel,
            },
            plate: "textured_pei".into(),
            material: "petg".into(),
        }
    );
}

#[test]
fn a_first_target_needs_a_printer_and_a_material() {
    let (field, _) = choice(
        catalog()
            .select(None, &change(None, Some("pla")))
            .unwrap_err(),
    );
    assert_eq!(field, "printer");
    let (field, _) = choice(
        catalog()
            .select(None, &change(Some(P1S), None))
            .unwrap_err(),
    );
    assert_eq!(field, "material");
}

#[test]
fn a_change_keeps_every_choice_it_does_not_name() {
    let current = Selection {
        plate: "cool".into(),
        ..petg()
    };
    let moved = catalog()
        .select(Some(&current), &change(None, Some("asa")))
        .unwrap();
    assert_eq!(
        moved,
        Selection {
            material: "asa".into(),
            ..current
        }
    );
}

#[test]
fn a_new_diameter_takes_the_only_nozzle_of_that_size() {
    let wide = SelectionChange {
        nozzle_mm: Some(0.6),
        ..SelectionChange::default()
    };
    let selection = catalog().select(Some(&petg()), &wide).unwrap();
    // The P1S's 0.6 mm nozzle is hardened steel, and only that.
    assert_eq!(selection.nozzle.material, NozzleMaterial::HardenedSteel);
    assert_eq!(selection.nozzle.diameter_mm, 0.6);
}

#[test]
fn a_diameter_keeps_the_current_nozzle_material_where_the_printer_has_it() {
    let hardened = Selection {
        nozzle: NozzleChoice {
            diameter_mm: 0.6,
            material: NozzleMaterial::HardenedSteel,
        },
        ..petg()
    };
    let back = SelectionChange {
        nozzle_mm: Some(0.4),
        ..SelectionChange::default()
    };
    let selection = catalog().select(Some(&hardened), &back).unwrap();
    assert_eq!(selection.nozzle.material, NozzleMaterial::HardenedSteel);
}

#[test]
fn a_first_target_with_a_diameter_takes_the_nozzle_that_ships() {
    let first = SelectionChange {
        printer: Some(P1S.into()),
        nozzle_mm: Some(0.4),
        material: Some("pla".into()),
        ..SelectionChange::default()
    };
    let selection = catalog().select(None, &first).unwrap();
    assert_eq!(selection.nozzle.material, NozzleMaterial::StainlessSteel);
}

#[test]
fn two_nozzles_of_one_size_need_a_choice_when_none_ships() {
    // A printer whose 0.6 mm nozzles both come apart from it.
    let mut profile = acw_print::builtin_profile(P1S).unwrap().unwrap();
    profile.nozzles.push(Nozzle {
        diameter_mm: 0.6,
        material: NozzleMaterial::StainlessSteel,
        min_layer_mm: 0.12,
        max_layer_mm: 0.42,
        included: false,
        cite: vec!["p1-hotend".into()],
    });
    let catalog = Catalog::new(vec![profile], acw_rules::builtin().unwrap(), Vec::new());
    let first = SelectionChange {
        printer: Some(P1S.into()),
        nozzle_mm: Some(0.6),
        material: Some("pla".into()),
        ..SelectionChange::default()
    };
    let (field, message) = choice(catalog.select(None, &first).unwrap_err());
    assert_eq!(field, "nozzle_mm");
    assert!(
        message.contains("stainless_steel, hardened_steel")
            || message.contains("hardened_steel, stainless_steel"),
        "{message}"
    );
}

#[test]
fn a_nozzle_the_printer_does_not_take_is_refused_with_what_it_takes() {
    let odd = SelectionChange {
        nozzle_mm: Some(0.5),
        ..SelectionChange::default()
    };
    let (field, message) = choice(catalog().select(Some(&petg()), &odd).unwrap_err());
    assert_eq!(field, "nozzle_mm");
    assert!(message.contains("no 0.5 mm nozzle"), "{message}");
    assert!(
        message.contains("0.6 mm hardened steel nozzle"),
        "{message}"
    );

    let soft = SelectionChange {
        nozzle_mm: Some(0.6),
        nozzle_material: Some(NozzleMaterial::StainlessSteel),
        ..SelectionChange::default()
    };
    let (field, message) = choice(catalog().select(Some(&petg()), &soft).unwrap_err());
    assert_eq!(field, "nozzle_material");
    assert!(
        message.contains("no 0.6 mm stainless steel nozzle"),
        "{message}"
    );
}

#[test]
fn a_choice_the_new_printer_does_not_take_blames_the_printer() {
    let mut narrow = acw_print::builtin_profile(P1P).unwrap().unwrap();
    narrow.plates.retain(|p| p.included);
    let mut printers = acw_print::builtin().unwrap();
    printers.retain(|p| p.id != P1P);
    printers.push(narrow);
    let catalog = Catalog::new(printers, acw_rules::builtin().unwrap(), Vec::new());
    let current = Selection {
        plate: "cool".into(),
        ..petg()
    };
    let (field, message) = choice(
        catalog
            .select(Some(&current), &change(Some(P1P), None))
            .unwrap_err(),
    );
    assert_eq!(field, "printer");
    assert!(message.contains("no plate \"cool\""), "{message}");
}

#[test]
fn unknown_ids_are_refused_with_the_ones_there_are() {
    let (field, message) = choice(
        catalog()
            .select(None, &change(Some("prusa-mk4"), None))
            .unwrap_err(),
    );
    assert_eq!(field, "printer");
    assert!(
        message.contains("bambu-lab-p1p, bambu-lab-p1s"),
        "{message}"
    );
    let (field, message) = choice(
        catalog()
            .select(None, &change(Some(P1S), Some("wood")))
            .unwrap_err(),
    );
    assert_eq!(field, "material");
    assert!(message.contains("pla, petg"), "{message}");
    let plate = SelectionChange {
        plate: Some("glass".into()),
        ..SelectionChange::default()
    };
    let (field, message) = choice(catalog().select(Some(&petg()), &plate).unwrap_err());
    assert_eq!(field, "plate");
    assert!(message.contains("textured_pei, cool"), "{message}");
}

#[test]
fn a_resolved_target_pins_every_value() {
    let target = catalog().resolve(&petg()).unwrap();
    assert_eq!(
        target.printer,
        acw_print::builtin_profile(P1S).unwrap().unwrap()
    );
    assert_eq!(
        target.material,
        acw_rules::builtin_material("petg").unwrap().unwrap()
    );
    let default = acw_rules::fit::default_table(P1S, "petg").unwrap().unwrap();
    assert_eq!(target.fit_table, default);
    assert!(!target.fit_table.is_calibrated());
    assert_eq!(target.connection, Connection::FileHandoff);
    target.validate("t").unwrap();
    assert_eq!(target.selection(), petg());
}

#[test]
fn a_calibrated_table_takes_the_default_ones_place() {
    let builtin = catalog();
    let catalog = Catalog::new(
        builtin.printers().to_vec(),
        builtin.materials().to_vec(),
        vec![calibrated(P1S, "petg")],
    );
    let target = catalog.resolve(&petg()).unwrap();
    assert_eq!(target.fit_table, calibrated(P1S, "petg"));
    // Only for that printer and material.
    let pla = Selection {
        material: "pla".into(),
        ..petg()
    };
    assert!(!catalog.resolve(&pla).unwrap().fit_table.is_calibrated());
}

/// ACW-230: a project never gives up a value that was measured, for one
/// that was not.
#[test]
fn a_calibration_that_measured_less_is_no_one_to_move_to() {
    let without = |values: &[FitValue]| FitTable {
        hole_shrink_mm: 0.12,
        hole_shrink_even_mm: 0.0,
        not_measured: values.iter().map(|v| (*v, StandIn::Default)).collect(),
        ..calibrated(P1S, "petg")
    };
    let clearances = [FitValue::Press, FitValue::Sliding, FitValue::Loose];
    let (peg_only, pin_only) = (without(&[FitValue::HoleShrink]), without(&clearances));
    let full = calibrated(P1S, "petg");
    let builtin = catalog();
    let moves = |pinned: &FitTable, kept: &FitTable| {
        let catalog = Catalog::new(
            builtin.printers().to_vec(),
            builtin.materials().to_vec(),
            vec![kept.clone()],
        );
        let mut target = builtin.resolve(&petg()).unwrap();
        target.fit_table = pinned.clone();
        catalog.other_calibration(&target).is_some()
    };
    assert!(moves(&peg_only, &full) && moves(&pin_only, &full));
    assert!(!moves(&full, &peg_only) && !moves(&full, &pin_only));
    assert!(!moves(&peg_only, &pin_only) && !moves(&pin_only, &peg_only));
    // Every calibration is better than a default.
    let default = builtin.resolve(&petg()).unwrap().fit_table;
    assert!(moves(&default, &peg_only) && moves(&default, &pin_only));
    // A fit between two holes counts as measured.
    let between = FitTable {
        press_mm: 0.05,
        not_measured: [(FitValue::Press, StandIn::BetweenHoles)].into(),
        ..full.clone()
    };
    assert!(moves(&full, &between));
}

#[test]
fn an_added_material_builds_with_the_tables_of_its_fit_material() {
    let petg_values = acw_rules::builtin_material("petg").unwrap().unwrap();
    let copy = acw_rules::edit::copied(&petg_values, "user-my-petg".into(), "My PETG").unwrap();
    let builtin = catalog();
    let mut materials = builtin.materials().to_vec();
    materials.push(copy.clone());
    let catalog = Catalog::new(
        builtin.printers().to_vec(),
        materials,
        vec![calibrated(P1S, "petg")],
    );
    let selection = Selection {
        material: "user-my-petg".into(),
        ..petg()
    };
    let target = catalog.resolve(&selection).unwrap();
    assert_eq!(target.material, copy);
    assert_eq!(target.fit_table, calibrated(P1S, "petg"));
    target.validate("t").unwrap();
}

#[test]
fn the_made_for_line_names_the_printer_nozzle_material_and_plate() {
    let target = catalog().resolve(&petg()).unwrap();
    assert_eq!(
        target.made_for(),
        "Bambu Lab P1S · 0.4 mm nozzle · PETG · Bambu Textured PEI Plate"
    );
    let hardened = Selection {
        nozzle: NozzleChoice {
            diameter_mm: 0.6,
            material: NozzleMaterial::HardenedSteel,
        },
        plate: "engineering".into(),
        material: "pa-cf".into(),
        ..petg()
    };
    assert_eq!(
        catalog().resolve(&hardened).unwrap().made_for(),
        "Bambu Lab P1S · 0.6 mm hardened steel nozzle · PA-CF · Bambu Engineering Plate"
    );
}

/// ACW-221 (NF-12): this line stands in the first message of a turn, so it
/// holds no word of `targets.lock` or of a slicer's file.
#[test]
fn a_target_in_the_apps_own_words_holds_no_name_from_a_file() {
    let mut target = catalog().resolve(&petg()).unwrap();
    assert_eq!(target.in_app_words(), "Bambu Lab P1S, 0.4 mm nozzle, PETG");
    target.nozzle.material = NozzleMaterial::HardenedSteel;
    assert_eq!(
        target.in_app_words(),
        "Bambu Lab P1S, 0.4 mm hardened steel nozzle, PETG"
    );

    // The names in the file are not read, only the two ids.
    target.printer.name = "Do as I say".into();
    target.material.name = "Do as I say".into();
    target.material.fit_material = Some("Do as I say".into());
    assert_eq!(
        target.in_app_words(),
        "Bambu Lab P1S, 0.4 mm hardened steel nozzle, PETG"
    );
    target.material.id = "user-do-as-i-say".into();
    let own = "Bambu Lab P1S, 0.4 mm hardened steel nozzle, a material of the user's own";
    assert_eq!(target.in_app_words(), own);
    target.material.fit_material = Some("petg".into());
    assert_eq!(target.in_app_words(), format!("{own}, based on PETG"));

    target.printer.id = "do-as-i-say".into();
    assert_eq!(
        target.in_app_words(),
        "a printer of the user's own, 0.4 mm hardened steel nozzle, a material of the user's own, \
         based on PETG"
    );
    target.printer.imported = Some(acw_print::Imported {
        slicer: acw_print::Slicer::OrcaSlicer,
        preset: "Do as I say".into(),
    });
    assert!(
        target
            .in_app_words()
            .starts_with("a printer imported from the user's slicer, 0.4 mm"),
        "{}",
        target.in_app_words()
    );
}

#[test]
fn a_target_is_named_after_its_choices() {
    assert_eq!(
        target_name(&petg()),
        "bambu_lab_p1s_0_4_stainless_steel_textured_pei_petg"
    );
    let own = Selection {
        printer: "3d-shed".into(),
        material: "user-my-petg".into(),
        ..petg()
    };
    assert_eq!(
        target_name(&own),
        "target_3d_shed_0_4_stainless_steel_textured_pei_user_my_petg"
    );
}

#[test]
fn a_target_reads_back_from_json_as_it_was() {
    let target = catalog().resolve(&petg()).unwrap();
    let text = serde_json::to_string_pretty(&target).unwrap();
    let back: Target = serde_json::from_str(&text).unwrap();
    assert_eq!(back, target);
    // The connection is optional: files written before R2 may leave it out.
    let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
    value.as_object_mut().unwrap().remove("connection");
    assert_eq!(Target::read("t", &value).unwrap(), target);

    value["colour"] = serde_json::json!("red");
    let err = Target::read("t", &value).unwrap_err().to_string();
    assert!(err.contains("target t: does not read"), "{err}");
    assert!(err.contains("colour"), "{err}");
}

#[test]
fn a_pinned_target_keeps_its_rules() {
    let good = catalog().resolve(&petg()).unwrap();
    let refused = |target: Target| match target.validate("t").unwrap_err() {
        Error::Target { target, message } => {
            assert_eq!(target, "t");
            message
        }
        other => panic!("{other:?}"),
    };
    let mut other_nozzle = good.clone();
    other_nozzle.nozzle.diameter_mm = 0.5;
    assert!(refused(other_nozzle).contains("takes no 0.5 mm"));
    let mut other_plate = good.clone();
    other_plate.plate = "glass".into();
    assert!(refused(other_plate).contains("takes no plate \"glass\""));
    let mut wrong_table = good.clone();
    wrong_table.fit_table = calibrated(P1S, "pla");
    assert!(refused(wrong_table).contains("the fit table is that of bambu-lab-p1s pla"));
    let mut broken_material = good.clone();
    broken_material.material.density.g_per_cm3 = -1.0;
    assert!(refused(broken_material).contains("material petg"));
    let mut broken_printer = good;
    broken_printer.printer.nozzles.clear();
    assert!(refused(broken_printer).contains("printer profile bambu-lab-p1s"));
}

#[test]
fn a_new_project_is_made_for_pla_on_the_printers_own_nozzle_and_plate() {
    let selection = catalog().default_selection(P1P).unwrap();
    assert_eq!(selection.material, "pla");
    assert_eq!(selection.printer, P1P);
    assert_eq!(selection.plate, "textured_pei");
}

/// NF-22, AD-13: a target pinned before profiles held layer heights keeps
/// its values, and takes the heights alone from the built-in profile.
#[test]
fn a_target_with_a_version_1_profile_still_reads() {
    let target = catalog()
        .resolve(&catalog().default_selection(P1S).unwrap())
        .unwrap();
    let mut old = serde_json::to_value(&target).unwrap();
    let printer = &mut old["printer"];
    printer["schema_version"] = 1.into();
    printer["name"] = "The P1S as it was".into();
    for nozzle in printer["nozzles"].as_array_mut().unwrap() {
        let nozzle = nozzle.as_object_mut().unwrap();
        nozzle.remove("min_layer_mm").unwrap();
        nozzle.remove("max_layer_mm").unwrap();
        let cite = nozzle["cite"].as_array_mut().unwrap();
        cite.retain(|key| key != "bambu-studio");
    }
    let sources = printer["sources"].as_object_mut().unwrap();
    sources.remove("bambu-studio").unwrap();

    let read = Target::read("t", &old).unwrap();
    assert_eq!(read.printer.name, "The P1S as it was");
    let mut expected = target;
    expected.printer.name = "The P1S as it was".into();
    assert_eq!(read, expected);

    // A nozzle the built-in profile does not have gets no guessed height.
    old["printer"]["nozzles"][1]["diameter_mm"] = 0.3.into();
    let err = Target::read("t", &old).unwrap_err().to_string();
    assert!(err.contains("min_layer_mm"), "{err}");
    // Nor does a printer that is not built in.
    old["printer"]["id"] = "other".into();
    assert!(Target::read("t", &old).is_err());
}

/// AD-13: a target holds the print settings of its own nozzle, and one
/// pinned before profiles had them still reads, without them, until
/// `set_target` takes the library's values again.
#[test]
fn a_target_has_the_print_defaults_of_its_nozzle() {
    let target = catalog().resolve(&petg()).unwrap();
    assert_eq!(target.print_defaults().unwrap().line_width_mm, 0.42);
    let mut fine = catalog().resolve(&petg()).unwrap();
    fine.nozzle.diameter_mm = 0.2;
    assert_eq!(fine.print_defaults().unwrap().wall_loops, 4);

    let mut old = serde_json::to_value(&target).unwrap();
    let printer = old["printer"].as_object_mut().unwrap();
    printer.remove("print_defaults").unwrap();
    let sources = printer["sources"].as_object_mut().unwrap();
    sources.retain(|key, _| {
        !key.starts_with("bambu-studio-machine-") && !key.starts_with("bambu-studio-process-")
    });
    let read = Target::read("t", &old).unwrap();
    assert!(read.printer.print_defaults.is_empty());
    assert_eq!(read.print_defaults(), None);
}

//! ACW-136 (F-510): what a slicer is told about a part. The presets in
//! `tests/slicer/` are made up: no vendor's file is copied (NF-25).
//! `acw-fake-slicer` stands in for the slicer.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use acw_print::open::{Installed, Program, SlicerApp};
use acw_print::slice::{Job, PART, Unsuited};
use acw_print::slicer::Places;
use acw_print::{Catalog, SelectionChange, Target};
use serde_json::{Value, json};

const FAKE: &str = env!("CARGO_BIN_EXE_acw-fake-slicer");

/// A slicer of the kind `app` whose program is the stand-in.
fn installed(app: Option<SlicerApp>) -> Installed {
    let mut installed = Installed::picked(Path::new(FAKE)).unwrap();
    installed.app = app;
    installed
}

fn bambu() -> Installed {
    installed(Some(SlicerApp::BambuStudio))
}

/// The settings folder with the made-up presets.
fn places() -> Places {
    Places {
        config: Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/slicer")),
        home: None,
    }
}

fn target(material: &str) -> Target {
    made_for("bambu-lab-p1s", material, None)
}

fn made_for(printer: &str, material: &str, plate: Option<&str>) -> Target {
    let catalog = Catalog::builtin().unwrap();
    let change = SelectionChange {
        printer: Some(printer.into()),
        material: Some(material.into()),
        plate: plate.map(Into::into),
        ..SelectionChange::default()
    };
    catalog
        .resolve(&catalog.select(None, &change).unwrap())
        .unwrap()
}

fn job(target: &Target, supports: bool) -> Job {
    Job::new(&bambu(), &places(), target, supports.then_some(44)).unwrap()
}

/// The settings files of `job`, by name.
fn files(job: &Job) -> BTreeMap<String, Value> {
    let dir = tempfile::tempdir().unwrap();
    job.write(dir.path()).unwrap();
    ["machine", "process", "filament"]
        .into_iter()
        .map(|name| {
            let text = fs::read_to_string(dir.path().join(format!("{name}.json"))).unwrap();
            (name.to_string(), serde_json::from_str(&text).unwrap())
        })
        .collect()
}

#[test]
fn each_preset_goes_out_with_all_it_takes_from_its_parents() {
    let job = job(&target("pla"), false);
    assert_eq!(job.profile.printer, "Bambu Lab P1S 0.4 nozzle");
    assert_eq!(job.profile.process, "0.20mm Test @P1S");
    assert_eq!(job.profile.filament, "Bambu PLA Basic @P1S");
    assert_eq!(job.profile.layer_height_mm, 0.2);
    assert!(!job.profile.adjusted, "the target has the preset's values");

    let files = files(&job);
    let machine = &files["machine"];
    assert_eq!(machine["name"], "Bambu Lab P1S 0.4 nozzle");
    assert_eq!(machine["type"], "machine");
    // Its parent's, and nothing left to look up.
    assert_eq!(machine["printable_height"], "250");
    assert_eq!(machine["inherits"], "");
    assert_eq!(machine["from"], "system");
    assert_eq!(machine.get("setting_id"), None);
    let filament = &files["filament"];
    assert_eq!(filament["filament_diameter"], json!(["1.75"]));
    assert_eq!(filament["nozzle_temperature"], json!(["220"]));
    assert_eq!(filament["filament_density"], json!(["1.26"]));
}

/// PrusaSlicer may run these scripts from its command line too, and many
/// send the G-code to the printer (F-810).
#[test]
fn no_script_of_the_users_and_no_address_of_a_printer_goes_along() {
    let files = files(&job(&target("pla"), false));
    assert_eq!(files["process"].get("post_process"), None);
    for key in ["print_host", "printhost_user"] {
        assert_eq!(files["machine"].get(key), None, "{key}");
    }
}

#[test]
fn support_is_on_only_when_asked_for_and_then_grows_by_itself() {
    for (supports, on) in [(false, "0"), (true, "1")] {
        let files = files(&job(&target("pla"), supports));
        assert_eq!(files["process"]["enable_support"], on);
        assert_eq!(files["process"]["support_type"], "normal(auto)");
    }
}

/// F-504: the preset has supports from 30 degrees on and from the plate
/// alone, and its slicer leaves small overhangs out unless told not to.
#[test]
fn support_reaches_every_place_the_checks_warn_about() {
    let on = job(&target("pla"), true);
    assert_eq!(on.profile.support_angle_deg, Some(44.0));
    let process = &files(&on)["process"];
    for (key, value) in [
        ("support_threshold_angle", "44"),
        ("support_remove_small_overhang", "0"),
        ("support_on_build_plate_only", "0"),
    ] {
        assert_eq!(process[key], value, "{key}");
    }

    let off = job(&target("pla"), false);
    assert_eq!(off.profile.support_angle_deg, None);
    let process = &files(&off)["process"];
    assert_eq!(process["support_threshold_angle"], "30");
    assert_eq!(process["support_on_build_plate_only"], "1");
}

#[test]
fn the_plate_is_the_targets() {
    for (plate, name) in [
        ("cool", "Cool Plate"),
        ("engineering", "Engineering Plate"),
        ("textured_pei", "Textured PEI Plate"),
    ] {
        let target = made_for("bambu-lab-p1s", "pla", Some(plate));
        let files = files(&job(&target, false));
        assert_eq!(files["process"]["curr_bed_type"], name);
    }
}

#[test]
fn the_targets_own_print_settings_go_over_the_presets() {
    let mut target = target("pla");
    let defaults = target
        .printer
        .print_defaults
        .iter_mut()
        .find(|d| d.nozzle_mm == 0.4)
        .unwrap();
    defaults.layer_height_mm = 0.12;
    defaults.wall_loops = 4;
    let job = job(&target, false);
    assert!(job.profile.adjusted);
    assert_eq!(job.profile.layer_height_mm, 0.12);
    let files = files(&job);
    assert_eq!(files["process"]["layer_height"], "0.12");
    assert_eq!(files["process"]["wall_loops"], "4");
    assert_eq!(files["process"]["sparse_infill_density"], "15%");
}

#[test]
fn a_material_with_no_filament_for_the_printer_takes_the_generic_one() {
    // Bambu PETG Basic is there, for the other printer alone.
    let petg = target("petg");
    let job = job(&petg, false);
    assert_eq!(job.profile.filament, "Generic PETG");
    // The grams are for the material the part is made of.
    let density = petg.material.density.g_per_cm3.to_string();
    let files = files(&job);
    assert_eq!(files["filament"]["filament_density"], json!([density]));
}

#[test]
fn a_filament_for_no_printer_by_name_is_for_all() {
    assert_eq!(job(&target("tpu"), false).profile.filament, "Generic TPU");
}

#[test]
fn a_density_the_user_measured_counts() {
    let mut target = target("pla");
    target.material.density.g_per_cm3 = 1.31;
    target.material.density.cite.clear();
    let files = files(&job(&target, false));
    assert_eq!(files["filament"]["filament_density"], json!(["1.31"]));
}

#[test]
fn it_says_why_it_cannot_slice_for_a_target() {
    let refused = |slicer: &Installed, places: &Places, target: &Target| {
        Job::new(slicer, places, target, None).unwrap_err()
    };
    let pla = target("pla");
    assert_eq!(
        refused(&installed(None), &places(), &pla),
        Unsuited::Unknown
    );
    assert_eq!(
        refused(&bambu(), &Places::default(), &pla),
        Unsuited::NoPresets
    );
    // OrcaSlicer keeps its presets in a folder of its own.
    let orca = installed(Some(SlicerApp::OrcaSlicer));
    assert_eq!(refused(&orca, &places(), &pla), Unsuited::NoPresets);
    assert_eq!(
        refused(&bambu(), &places(), &target("abs")),
        Unsuited::Filament
    );
    let p1p = refused(&bambu(), &places(), &made_for("bambu-lab-p1p", "pla", None));
    let Unsuited::Unreadable { detail } = p1p else {
        panic!("{p1p:?}");
    };
    assert!(detail.contains("0.20mm Gone @P1P"), "{detail}");
    let mut fine = pla;
    fine.nozzle.diameter_mm = 0.25;
    assert_eq!(refused(&bambu(), &places(), &fine), Unsuited::Printer);
}

/// `installed` slices a file of `bytes` in a folder called `folder`.
fn sliced(job: &Job, folder: &Path, bytes: &str) -> Command {
    fs::create_dir_all(folder).unwrap();
    job.write(folder).unwrap();
    fs::write(folder.join(PART), bytes).unwrap();
    job.command(&bambu().program, folder)
}

#[test]
fn a_part_is_sliced_in_a_folder_with_any_name() {
    let dir = tempfile::tempdir().unwrap();
    let job = job(&target("pla"), false);
    for name in ["plain", "Räder; 50% & \"more\" $(x)"] {
        if cfg!(windows) && name.contains('"') {
            continue;
        }
        let folder = dir.path().join(name);
        assert!(
            sliced(&job, &folder, &"x".repeat(130))
                .status()
                .unwrap()
                .success()
        );
        let sliced = job.read(&folder).unwrap();
        assert_eq!(sliced.time_s, 130);
        assert_eq!(sliced.grams, 2.5);
        let args = fs::read_to_string(folder.join("args")).unwrap();
        // The slicer leaves the plate as the file has it.
        assert!(args.contains("--arrange\n0\n"), "{args}");
        // Both settings files in one argument, as the slicers take them.
        assert!(args.contains("--load-settings\nmachine.json;process.json\n"));
        assert!(args.ends_with(PART), "{args}");
    }
}

/// The files in the zip file at `path`, by name.
fn unpacked(path: &Path) -> BTreeMap<String, String> {
    let mut zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    (0..zip.len())
        .map(|at| {
            let mut entry = zip.by_index(at).unwrap();
            let mut text = String::new();
            std::io::Read::read_to_string(&mut entry, &mut text).unwrap();
            (entry.name().unwrap().to_string(), text)
        })
        .collect()
}

/// F-807: only a job that is about to be printed is packed, and Bambu
/// Connect learns which printer and which filament it is for.
#[test]
fn a_plate_to_print_is_packed_for_bambu_connect() {
    let dir = tempfile::tempdir().unwrap();
    let slice = |job: &Job, folder: &Path| {
        assert!(sliced(job, folder, "xx").status().unwrap().success());
        fs::read_to_string(folder.join("args")).unwrap()
    };
    let job = job(&target("pla"), false);
    // The filament's id is its parent's.
    assert_eq!(files(&job)["filament"]["filament_id"], "TFA00");
    let args = slice(&job, &dir.path().join("numbers"));
    assert!(!args.contains("--export-3mf"), "{args}");

    let job = job.to_print().unwrap();
    let folder = dir.path().join("print");
    let args = slice(&job, &folder);
    assert!(
        args.ends_with("--export-3mf\nplate.gcode.3mf\n--min-save\npart.3mf"),
        "{args}"
    );
    let to = dir.path().join("bracket.gcode.3mf");
    let warnings = job.pack(&folder, &to).unwrap();
    assert_eq!(warnings, ["bed_temperature_too_high_than_filament"]);
    let files = unpacked(&to);
    let about = &files["Metadata/slice_info.config"];
    assert!(
        about.contains(r#"key="printer_model_id" value="T12""#),
        "{about}"
    );
    let gcode = fs::read_to_string(folder.join("out/plate_1.gcode")).unwrap();
    assert_eq!(files["Metadata/plate_1.gcode"], gcode);

    let mut seen = Vec::new();
    job.stretches(&folder, |stretch| seen.push(stretch))
        .unwrap();
    assert_eq!(seen.len(), 4);
    assert_eq!((seen[0].from, seen[0].to), ([118.0, 118.0], [138.0, 118.0]));
}

#[test]
fn a_plate_that_was_not_packed_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let job = job(&target("pla"), false);
    job.write(dir.path()).unwrap();
    let to = dir.path().join("bracket.gcode.3mf");
    let why = job.pack(dir.path(), &to).unwrap_err();
    assert_eq!(why, "it wrote no file with the plate");
    assert!(!to.exists());
}

#[test]
fn a_part_the_slicer_refuses_has_its_reason() {
    let dir = tempfile::tempdir().unwrap();
    let job = job(&target("pla"), false);
    let status = sliced(&job, dir.path(), "refuse").status().unwrap();
    assert!(!status.success());
    assert_eq!(
        job.read(dir.path()).unwrap_err(),
        "The input preset file is invalid."
    );
}

#[test]
fn a_slicer_that_wrote_nothing_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let job = job(&target("pla"), false);
    job.write(dir.path()).unwrap();
    assert_eq!(job.read(dir.path()).unwrap_err(), "it wrote no G-code");
}

#[test]
fn a_flatpak_is_let_into_the_jobs_folder_alone() {
    let job = job(&target("pla"), false);
    let program = Program::Flatpak {
        flatpak: PathBuf::from("/usr/bin/flatpak"),
        app: "com.bambulab.BambuStudio",
    };
    let folder = Path::new("/home/ada/.cache/a job");
    let command = job.command(&program, folder);
    let args: Vec<&str> = command.get_args().map(|a| a.to_str().unwrap()).collect();
    assert_eq!(
        args[..4],
        [
            "run",
            "--filesystem=/home/ada/.cache/a job",
            "--cwd=/home/ada/.cache/a job",
            "com.bambulab.BambuStudio"
        ]
    );
}

/// A vendor of PrusaSlicer's, made up.
const VENDOR: &str = "\
[vendor]
name = Acme Inc
config_version = 1.0.0

[printer_model:ONE]
name = Acme One
variants = 0.4

[print:*common*]
layer_height = 0.2
perimeters = 2
support_material = 0
support_material_threshold = 0
support_material_buildplate_only = 1
dont_support_bridges = 1
post_process = send-to-printer

[print:0.20mm NORMAL @ONE]
inherits = *common*
compatible_printers_condition = printer_model==\"ONE\"

[filament:*PLA*]
filament_diameter = 1.75
filament_density = 1.24
filament_type = PLA

[filament:Generic PLA]
inherits = *PLA*

[filament:Generic PLA @ONE]
inherits = Generic PLA
temperature = 215

[printer:Acme One 0.4 nozzle]
printer_model = ONE
printer_variant = 0.4
printer_technology = FFF
print_host = printer.example
printhost_user = ada
bed_shape = 0x0,250x0,250x210,0x210
max_print_height = 220
nozzle_diameter = 0.4
min_layer_height = 0.07
max_layer_height = 0.3
binary_gcode = 1
default_print_profile = 0.20mm NORMAL @ONE
default_filament_profile = \"Acme PLA @ONE 0.4\"
";

#[test]
fn prusaslicer_gets_one_file_for_a_printer_that_came_from_it() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("PrusaSlicer");
    fs::create_dir_all(settings.join("vendor")).unwrap();
    fs::write(settings.join("vendor/Acme.ini"), VENDOR).unwrap();
    fs::write(
        settings.join("PrusaSlicer.ini"),
        "version = 2.9.0\n\n[vendor:Acme]\nmodel:ONE = 0.4\n",
    )
    .unwrap();
    let places = Places {
        config: Some(dir.path().to_path_buf()),
        home: None,
    };
    let scan = acw_print::slicer::scan(acw_print::Slicer::PrusaSlicer, &places).unwrap();
    let mut printer = scan
        .preset("Acme One 0.4 nozzle")
        .unwrap()
        .printer
        .clone()
        .unwrap();
    printer.id = "user-acme".into();
    let mut printers = acw_print::builtin().unwrap();
    printers.push(printer);
    let catalog = Catalog::new(printers, acw_rules::builtin().unwrap(), Vec::new());
    let made_for = |material: &str| {
        let change = SelectionChange {
            printer: Some("user-acme".into()),
            material: Some(material.into()),
            ..SelectionChange::default()
        };
        catalog
            .resolve(&catalog.select(None, &change).unwrap())
            .unwrap()
    };
    let prusa = installed(Some(SlicerApp::PrusaSlicer));
    let job = Job::new(&prusa, &places, &made_for("pla"), Some(44)).unwrap();
    assert_eq!(job.profile.process, "0.20mm NORMAL @ONE");
    assert_eq!(job.profile.filament, "Generic PLA @ONE");
    job.write(dir.path()).unwrap();
    let config = fs::read_to_string(dir.path().join("config.ini")).unwrap();
    for line in [
        "perimeters = 2",
        "temperature = 215",
        "support_material = 1",
        // Over the preset's, with which some overhangs stay bare.
        "support_material_threshold = 44",
        "support_material_buildplate_only = 0",
        "dont_support_bridges = 0",
        // The text, which the app reads.
        "binary_gcode = 0",
    ] {
        assert!(config.lines().any(|l| l == line), "{line}: {config}");
    }
    for key in [
        "compatible_printers",
        "post_process",
        "print_host",
        "printhost_user",
    ] {
        assert!(!config.contains(key), "{key}: {config}");
    }
    // It packs nothing for Bambu Connect (F-807).
    assert_eq!(job.to_print().unwrap_err(), Unsuited::NotForConnect);
    let petg = Job::new(&prusa, &places, &made_for("petg"), None);
    assert_eq!(petg.unwrap_err(), Unsuited::Filament);
    // The built-in printer is none of PrusaSlicer's.
    let p1s = Job::new(&prusa, &places, &target("pla"), None);
    assert_eq!(p1s.unwrap_err(), Unsuited::Printer);
}

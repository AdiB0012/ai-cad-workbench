//! F-510 with a real PrusaSlicer. The app's own tests run with OrcaSlicer
//! and take Bambu Studio too (`crates/acw-app/tests/print_time.rs`), but
//! those of PrusaSlicer's packages know no Bambu Lab printer. So this one
//! slices a plate for a printer of Prusa's.
//!
//! It runs by hand, with the program in `ACW_PRUSA_SLICER`, such as
//! `/usr/bin/prusa-slicer` of a Linux package, which has its presets in
//! `../share`:
//!
//! `cargo test --workspace --test real_prusaslicer -- --ignored --nocapture`

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use acw_print::open::Installed;
use acw_print::slice::{Job, PART};
use acw_print::slicer::Places;
use acw_print::{Catalog, SelectionChange, Target};

const PRINTER: &str = "Original Prusa i3 MK3S & MK3S+";

/// The settings folder of PrusaSlicer after its first start with one
/// printer, whose print settings run `script` on each G-code.
fn settings(program: &Path, dir: &Path, script: &Path) -> Places {
    let shipped = program
        .ancestors()
        .nth(2)
        .unwrap()
        .join("share/PrusaSlicer/profiles/PrusaResearch.ini");
    let none = "\npost_process = \n";
    let shipped = fs::read_to_string(shipped).unwrap().replace('\r', "");
    assert!(shipped.contains(none), "its presets name no scripts");
    let presets = shipped.replace(none, &format!("\npost_process = {}\n", script.display()));
    let folder = dir.join("PrusaSlicer");
    fs::create_dir_all(folder.join("vendor")).unwrap();
    fs::write(folder.join("vendor/PrusaResearch.ini"), presets).unwrap();
    fs::write(
        folder.join("PrusaSlicer.ini"),
        "version = 2.7.0\n\n[vendor:PrusaResearch]\nmodel:MK3S = 0.4\n",
    )
    .unwrap();
    Places {
        config: Some(dir.to_path_buf()),
        home: None,
    }
}

/// A part of PLA for [`PRINTER`], imported from PrusaSlicer.
fn target(places: &Places) -> Target {
    let scan = acw_print::slicer::scan(acw_print::Slicer::PrusaSlicer, places).unwrap();
    let mut printer = scan.preset(PRINTER).unwrap().printer.clone().unwrap();
    printer.id = "user-mk3s".into();
    let mut printers = acw_print::builtin().unwrap();
    printers.push(printer);
    let catalog = Catalog::new(printers, acw_rules::builtin().unwrap(), Vec::new());
    let change = SelectionChange {
        printer: Some("user-mk3s".into()),
        material: Some("pla".into()),
        ..SelectionChange::default()
    };
    catalog
        .resolve(&catalog.select(None, &change).unwrap())
        .unwrap()
}

/// A plate of 50 x 30 x 4 mm in the middle of a bed of 250 x 210 mm.
fn plate(file: &Path) {
    let corner = |i: usize| {
        let at = |bit: usize, low: f64, high: f64| if i & bit == 0 { low } else { high };
        format!(
            r#"<vertex x="{}" y="{}" z="{}"/>"#,
            at(1, 100.0, 150.0),
            at(2, 90.0, 120.0),
            at(4, 0.0, 4.0)
        )
    };
    let vertices: String = (0..8).map(corner).collect();
    let triangles: String = [
        [0, 2, 1],
        [1, 2, 3],
        [4, 5, 6],
        [5, 7, 6],
        [0, 1, 4],
        [1, 5, 4],
        [2, 6, 3],
        [3, 6, 7],
        [0, 4, 2],
        [2, 4, 6],
        [1, 3, 5],
        [3, 7, 5],
    ]
    .iter()
    .map(|[a, b, c]| format!(r#"<triangle v1="{a}" v2="{b}" v3="{c}"/>"#))
    .collect();
    let model = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"><resources><object id="1" type="model"><mesh><vertices>{vertices}</vertices><triangles>{triangles}</triangles></mesh></object></resources><build><item objectid="1"/></build></model>"#
    );
    let mut zip = zip::ZipWriter::new(fs::File::create(file).unwrap());
    for (name, text) in [
        (
            "[Content_Types].xml",
            r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>"#,
        ),
        (
            "_rels/.rels",
            r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#,
        ),
        ("3D/3dmodel.model", model.as_str()),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

#[test]
#[ignore = "by hand: needs PrusaSlicer in ACW_PRUSA_SLICER"]
fn prusaslicer_slices_a_plate_and_runs_no_script_of_the_users() {
    let program = std::env::var_os("ACW_PRUSA_SLICER").expect("set ACW_PRUSA_SLICER");
    let program = PathBuf::from(program);
    let dir = tempfile::tempdir().unwrap();
    // It would leave a file behind if the slicer ran it. Version 2.7 asks
    // first, and slices nothing without an answer.
    let ran = dir.path().join("ran");
    let script = dir.path().join("send.sh");
    fs::write(&script, format!("#!/bin/sh\ntouch '{}'\n", ran.display())).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let places = settings(&program, dir.path(), &script);
    let slicer = Installed::picked(&program).unwrap();
    let job = Job::new(&slicer, &places, &target(&places), false).unwrap();
    let folder = dir.path().join("job");
    job.write(&folder).unwrap();
    plate(&folder.join(PART));
    let output = job.command(&slicer.program, &folder).output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(!ran.exists(), "the slicer ran the user's script");
    let sliced = job
        .read(&folder)
        .unwrap_or_else(|err| panic!("{err}: {said}"));
    println!("{:?}: {sliced:?}", job.profile);
    // Some minutes for heating and levelling, and at least two walls and the
    // floor and roof of 7.4 g of solid PLA.
    assert!((300..5400).contains(&sliced.time_s), "{sliced:?}");
    assert!((4.0..9.0).contains(&sliced.grams), "{sliced:?}");
    assert!(sliced.support_grams.abs() < 1e-9, "{sliced:?}");
}

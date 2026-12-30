//! A stand-in for a slicer in the tests.
//!
//! Started with a file, as its window is, it writes the arguments it got,
//! one per line, to `<first argument>.args` beside the file.
//!
//! Started to slice (F-510), it writes the arguments to `args` in the folder
//! it runs in, and G-code to `out/plate_1.gcode` that takes one second for
//! each byte of `part.3mf`. A part that starts with `refuse` is refused as
//! Bambu Studio refuses one, and one that starts with `wait` is sliced for
//! an hour. The G-code prints a square of 20 mm in the middle of the plate.
//! With `--export-3mf` it also packs the plate as Bambu Studio does (F-807),
//! without the printer's model and with a warning.

#![allow(clippy::unwrap_used)]

use std::io::Write;
use std::time::Duration;

use zip::write::SimpleFileOptions;

const ABOUT: &str = r#"<config>
  <plate>
    <metadata key="printer_model_id" value=""/>
    <warning msg="bed_temperature_too_high_than_filament" level="3" error_code ="1000C001"  />
  </plate>
</config>"#;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let slices = args
        .iter()
        .any(|arg| arg == "--slice" || arg == "--export-gcode");
    if slices {
        std::fs::write("args", args.join("\n")).unwrap();
        slice();
        if let Some(at) = args.iter().position(|arg| arg == "--export-3mf") {
            pack(&args[at + 1]);
        }
    } else {
        std::fs::write(format!("{}.args", args[0]), args.join("\n")).unwrap();
    }
}

fn slice() {
    let part = std::fs::read("part.3mf").unwrap();
    if part.starts_with(b"wait") {
        std::thread::sleep(Duration::from_secs(3600));
    }
    if part.starts_with(b"refuse") {
        let result = r#"{"error_string": "The input preset file is invalid.", "return_code": -5}"#;
        std::fs::write("out/result.json", result).unwrap();
        std::process::exit(5);
    }
    let result = r#"{"error_string": "Success.", "return_code": 0}"#;
    std::fs::write("out/result.json", result).unwrap();
    let seconds = part.len();
    let gcode = format!(
        "; model printing time: 1s; total estimated time: {}m {}s\n\
         ; total filament weight [g] : 2.50\n\
         M83\n; Z_HEIGHT: 0.2\n; LAYER_HEIGHT: 0.2\nG1 X118 Y118 F9000\n\
         ; FEATURE: Outer wall\n; LINE_WIDTH: 0.42\n\
         G1 X138 Y118 E1\nG1 X138 Y138 E1\nG1 X118 Y138 E1\nG1 X118 Y118 E1\n",
        seconds / 60,
        seconds % 60
    );
    std::fs::write("out/plate_1.gcode", gcode).unwrap();
}

/// Writes the sliced plate to `name` in the output folder.
fn pack(name: &str) {
    let gcode = std::fs::read("out/plate_1.gcode").unwrap();
    let file = std::fs::File::create(format!("out/{name}")).unwrap();
    let mut zip = zip::ZipWriter::new(file);
    for (entry, bytes) in [
        ("Metadata/plate_1.gcode", gcode.as_slice()),
        ("Metadata/slice_info.config", ABOUT.as_bytes()),
    ] {
        zip.start_file(entry, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
}

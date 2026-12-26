//! A stand-in for a slicer in the tests.
//!
//! Started with a file, as its window is, it writes the arguments it got,
//! one per line, to `<first argument>.args` beside the file.
//!
//! Started to slice (F-510), it writes the arguments to `args` in the folder
//! it runs in, and G-code to `out/plate_1.gcode` that takes one second for
//! each byte of `part.3mf`. A part that starts with `refuse` is refused as
//! Bambu Studio refuses one, and one that starts with `wait` is sliced for
//! an hour.

#![allow(clippy::unwrap_used)]

use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let slices = args
        .iter()
        .any(|arg| arg == "--slice" || arg == "--export-gcode");
    if slices {
        std::fs::write("args", args.join("\n")).unwrap();
        slice();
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
         ; total filament weight [g] : 2.50\n",
        seconds / 60,
        seconds % 60
    );
    std::fs::write("out/plate_1.gcode", gcode).unwrap();
}

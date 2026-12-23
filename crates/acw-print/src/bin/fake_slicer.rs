//! A stand-in for a slicer in the tests: it writes the arguments it was
//! started with, one per line, to `<first argument>.args` beside the file
//! it was given.

#![allow(clippy::unwrap_used)]

use std::ffi::OsString;

fn main() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let mut log = args[0].clone();
    log.push(".args");
    let lines: Vec<String> = args
        .iter()
        .map(|arg| arg.to_str().unwrap().to_owned())
        .collect();
    std::fs::write(log, lines.join("\n")).unwrap();
}

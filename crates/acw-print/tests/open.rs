//! ACW-92 (F-509): a slicer gets the file's path as one argument, whatever
//! the project's folder is called. `acw-fake-slicer` stands in for the
//! slicer and writes down what it got.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;

use acw_print::open::Installed;

const FAKE: &str = env!("CARGO_BIN_EXE_acw-fake-slicer");

#[test]
fn a_path_with_spaces_umlauts_and_shell_signs_arrives_as_it_is() {
    let dir = tempfile::TempDir::new().unwrap();
    let slicer = Installed::picked(Path::new(FAKE)).unwrap();
    for folder in [
        "Größe für Räder",
        "50% & more",
        "$(touch nope)",
        "a^b 'c' %PATH%",
    ] {
        let project = dir.path().join(folder).join("exports");
        fs::create_dir_all(&project).unwrap();
        let file = project.join("wheel_hub-3f9a2c1e-print.3mf");
        fs::write(&file, "").unwrap();
        assert!(slicer.program.command(&file).status().unwrap().success());
        let args = fs::read_to_string(project.join("wheel_hub-3f9a2c1e-print.3mf.args")).unwrap();
        assert_eq!(args, file.to_str().unwrap());
    }
}

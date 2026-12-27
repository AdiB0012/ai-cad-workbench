//! ACW-98 (F-709): what git makes of `references/`. It takes no file nobody
//! said may be passed on, and gives back the others to the last byte, also
//! on Windows.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;
use std::process::Command;

use acw_core::ReferenceFile;
use acw_core::reference::Format;
use acw_store::references::{folder, keep, read, stage, write_ignore};
use acw_store::versions::Used;

/// Git's answer to `args` in `root`, whatever this computer's own settings.
fn git(root: &Path, args: &[&str]) -> String {
    let done = Command::new("git")
        // What Git for Windows is installed with.
        .args(["-c", "core.autocrlf=true", "-c", "core.safecrlf=false"])
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", root.join("none"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .current_dir(root)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{args:?}: {said}");
    String::from_utf8(done.stdout).unwrap()
}

fn record(may_share: bool) -> ReferenceFile {
    ReferenceFile {
        name: "motor.step".into(),
        bytes: 1,
        pixels: None,
        source: None,
        license: None,
        may_share,
    }
}

/// What `git add -A` would take of `references/`, but for the two files the
/// app writes for git itself.
fn taken(root: &Path) -> Vec<String> {
    let listed = git(
        root,
        &["ls-files", "--others", "--cached", "--exclude-standard"],
    );
    listed
        .lines()
        .filter_map(|line| line.strip_prefix("references/"))
        .filter(|name| !name.starts_with(".git"))
        .map(str::to_string)
        .collect()
}

#[test]
fn git_takes_no_file_nobody_said_may_be_passed_on() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    let theirs = stage(root, Format::Step, b"theirs").unwrap();
    let own = stage(root, Format::Stl, b"own").unwrap();
    fs::write(root.join(".gitignore"), "/.cache/\n").unwrap();
    // From the moment it is there, before anything is saved.
    keep(root, &theirs).unwrap();
    keep(root, &own).unwrap();
    assert!(taken(root).is_empty(), "{:?}", taken(root));
    let (no, yes) = (record(false), record(true));
    let both = [(theirs.as_str(), &no), (own.as_str(), &yes)];
    write_ignore(root, both.into_iter(), &Used::default()).unwrap();
    assert_eq!(taken(root), [own.as_str()]);
    // After an undo no record speaks of it, and the file is still there.
    write_ignore(root, std::iter::empty(), &Used::default()).unwrap();
    assert!(folder(root).join(&theirs).exists());
    assert!(taken(root).is_empty(), "{:?}", taken(root));
}

#[test]
fn git_changes_no_byte_of_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    fs::write(root.join(".gitignore"), "/.cache/\n").unwrap();
    let text = b"ISO-10303-21;\nHEADER;\nENDSEC;\r\nDATA;\n";
    let file = stage(root, Format::Step, text).unwrap();
    keep(root, &file).unwrap();
    write_ignore(
        root,
        [(file.as_str(), &record(true))].into_iter(),
        &Used::default(),
    )
    .unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", "a motor"]);
    // As a clone on another computer: only what git kept.
    fs::remove_dir_all(folder(root)).unwrap();
    fs::remove_dir_all(root.join(".cache")).unwrap();
    git(root, &["checkout", "-q", "--", "."]);
    assert_eq!(read(root, &file).unwrap().unwrap(), text);
}

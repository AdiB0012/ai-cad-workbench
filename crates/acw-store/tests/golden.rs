//! The `rebuild_part` requests of the golden projects (NF-09).
//!
//! Each project in `golden/<name>/project/` is opened as the app opens it,
//! and each part's request must equal `golden/<name>/requests/<part>.json`.
//! The worker's golden test (`workers/tests/test_golden.py`) rebuilds those
//! requests, so the two tests together cover the path from the project files
//! to the solid. Run with `ACW_UPDATE_GOLDEN=1` to write the files instead,
//! then check the diff.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};

use acw_core::graph::PartGraph;
use acw_core::rebuild::request;
use acw_store::Project;
use acw_store::session::load_state;

fn golden_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../golden")
}

fn sorted_dirs(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
        .collect();
    out.sort();
    out
}

/// Opening a project writes its folders, so the test opens a copy.
fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn golden_projects_give_the_checked_in_requests() {
    let update = std::env::var("ACW_UPDATE_GOLDEN").is_ok_and(|v| v == "1");
    let mut checked = 0;
    for golden in sorted_dirs(&golden_root()) {
        let source = golden.join("project");
        if !source.is_dir() {
            continue;
        }
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path().join("project");
        copy_dir(&source, &root);
        let project = Project::open(&root).unwrap();
        let state = load_state(&project).unwrap();
        let values = state.params().evaluate();
        let requests = golden.join("requests");
        let mut parts = Vec::new();
        for id in project.part_ids().unwrap() {
            let graph: PartGraph = serde_json::from_value(state.part(&id).unwrap().clone())
                .unwrap_or_else(|e| panic!("{}: part {id}: {e}", golden.display()));
            let made =
                request(&graph, &values).unwrap_or_else(|e| panic!("{}: {e}", golden.display()));
            let mut text = serde_json::to_string_pretty(&made).unwrap();
            text.push('\n');
            let path = requests.join(format!("{id}.json"));
            if update {
                fs::create_dir_all(&requests).unwrap();
                fs::write(&path, &text).unwrap();
            } else {
                let stored = fs::read_to_string(&path).unwrap_or_default();
                assert!(
                    stored == text,
                    "{} is out of date: run with ACW_UPDATE_GOLDEN=1 and check the diff",
                    path.display()
                );
            }
            parts.push(format!("{id}.json"));
            checked += 1;
        }
        // A request without its part would keep testing a part that is gone.
        let mut files: Vec<String> = fs::read_dir(&requests)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        files.sort();
        assert_eq!(
            files,
            parts,
            "{}: requests without a part",
            requests.display()
        );
    }
    assert!(checked > 0, "no golden project found");
}

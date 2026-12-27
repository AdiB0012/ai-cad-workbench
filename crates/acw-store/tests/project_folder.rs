//! ACW-23 (F-100, NF-22): a project is a folder of text files that works
//! with git.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};

use acw_store::layout;
use acw_store::migrate::SCHEMA_VERSION;
use acw_store::{Error, Project};
use serde_json::json;

fn new_project(dir: &tempfile::TempDir) -> (PathBuf, Project) {
    let root = dir.path().join("my-f1-car");
    let project = Project::create(&root, "1:7 F1 car").unwrap();
    (root, project)
}

/// Every file under `root`, relative and sorted, with `/` separators.
fn files(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut todo = vec![root.to_path_buf()];
    while let Some(dir) = todo.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let rel = path.strip_prefix(root).unwrap();
            let rel = rel.to_string_lossy().replace('\\', "/");
            if path.is_dir() {
                out.push(format!("{rel}/"));
                todo.push(path);
            } else {
                out.push(rel);
            }
        }
    }
    out.sort();
    out
}

#[test]
fn a_new_project_has_the_layout_from_spec_section_5() {
    let dir = tempfile::tempdir().unwrap();
    let (root, _) = new_project(&dir);
    assert_eq!(
        files(&root),
        [
            ".acw/",
            ".cache/",
            ".gitignore",
            "checks/",
            "exports/",
            "intent.jsonl",
            "logs/",
            "logs/agent/",
            "params.toml",
            "parts/",
            "prints.jsonl",
            "project.toml",
            "targets.lock",
        ]
    );
}

#[test]
fn meshes_go_to_the_cache_which_git_leaves_out() {
    let dir = tempfile::tempdir().unwrap();
    let (root, _) = new_project(&dir);
    let meshes = layout::mesh_dir(&root);
    assert_eq!(meshes, root.join(".cache").join("mesh"));
    // The worker makes the folder; the project's own folder holds it.
    assert!(meshes.parent().unwrap().is_dir());
    assert!(layout::GITIGNORE_TEXT.contains("/.cache/"));
}

#[test]
fn the_files_are_readable_text_with_a_schema_version() {
    let dir = tempfile::tempdir().unwrap();
    let (root, _) = new_project(&dir);
    assert_eq!(
        fs::read_to_string(root.join(layout::PROJECT)).unwrap(),
        "schema_version = 1\nname = \"1:7 F1 car\"\nunits = \"mm\"\nscale = 1.0\n"
    );
    assert_eq!(
        fs::read_to_string(root.join(layout::PARAMS)).unwrap(),
        "schema_version = 1\n\n[parameters]\n"
    );
    assert_eq!(
        fs::read_to_string(root.join(layout::TARGETS)).unwrap(),
        "{\n  \"schema_version\": 1,\n  \"targets\": {}\n}\n"
    );
    assert_eq!(fs::read_to_string(root.join(layout::INTENT)).unwrap(), "");
    assert_eq!(fs::read_to_string(root.join(layout::PRINTS)).unwrap(), "");
}

#[test]
fn caches_and_the_journal_stay_out_of_git() {
    let dir = tempfile::tempdir().unwrap();
    let (root, _) = new_project(&dir);
    let ignore = fs::read_to_string(root.join(".gitignore")).unwrap();
    let rules: Vec<&str> = ignore
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    assert_eq!(rules, ["/.cache/", "/.acw/", "*.acw-tmp"]);
}

#[test]
fn a_lost_gitignore_comes_back_and_a_changed_one_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let (root, _) = new_project(&dir);
    let ignore = root.join(".gitignore");
    fs::remove_file(&ignore).unwrap();
    Project::open(&root).unwrap();
    assert_eq!(fs::read_to_string(&ignore).unwrap(), layout::GITIGNORE_TEXT);

    let mine = "/.cache/\n/.acw/\n*.acw-tmp\n/notes/\n";
    fs::write(&ignore, mine).unwrap();
    Project::open(&root).unwrap();
    assert_eq!(fs::read_to_string(&ignore).unwrap(), mine);
}

#[test]
fn a_project_opens_as_it_was_saved() {
    let dir = tempfile::tempdir().unwrap();
    let (root, mut project) = new_project(&dir);
    project.manifest.target = Some("p1s_petg_pei".into());
    project
        .params
        .parameters
        .insert("wheelbase".into(), "3400 mm / scale".into());
    project.params.parameters.insert("scale".into(), "7".into());
    project.save().unwrap();

    let opened = Project::open(&root).unwrap();
    assert_eq!(opened, project);
    // Parameters are written in name order, whatever order they came in.
    let text = fs::read_to_string(root.join(layout::PARAMS)).unwrap();
    assert_eq!(
        text,
        "schema_version = 1\n\n[parameters]\nscale = \"7\"\nwheelbase = \"3400 mm / scale\"\n"
    );
}

#[test]
fn saving_twice_writes_the_same_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let (root, mut project) = new_project(&dir);
    for (name, expr) in [("c", "3 mm"), ("a", "1 mm"), ("b", "a + c")] {
        project.params.parameters.insert(name.into(), expr.into());
    }
    project.save().unwrap();
    let first = fs::read(root.join(layout::PARAMS)).unwrap();
    Project::open(&root).unwrap().save().unwrap();
    assert_eq!(fs::read(root.join(layout::PARAMS)).unwrap(), first);
}

#[test]
fn a_feature_graph_is_written_pretty_with_sorted_keys() {
    let dir = tempfile::tempdir().unwrap();
    let (root, project) = new_project(&dir);
    let graph = json!({ "schema_version": 1, "part": "chassis", "features": [] });
    project.write_part("chassis", &graph).unwrap();

    let text = fs::read_to_string(root.join("parts/chassis.feat.json")).unwrap();
    assert_eq!(
        text,
        "{\n  \"features\": [],\n  \"part\": \"chassis\",\n  \"schema_version\": 1\n}\n"
    );
    assert_eq!(project.read_part("chassis").unwrap(), graph);
    assert_eq!(project.part_ids().unwrap(), ["chassis"]);
}

#[test]
fn part_ids_skip_other_files_and_list_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let (root, project) = new_project(&dir);
    for id in ["rear_wing", "chassis", "front_wing"] {
        project.write_part(id, &json!({})).unwrap();
    }
    // The generated script and stray files are not parts.
    fs::write(root.join("parts/chassis.py"), "# generated\n").unwrap();
    fs::write(root.join("parts/notes.txt"), "").unwrap();
    fs::write(root.join("parts/Bad Name.feat.json"), "{}").unwrap();
    assert_eq!(
        project.part_ids().unwrap(),
        ["chassis", "front_wing", "rear_wing"]
    );
}

#[test]
fn a_part_id_cannot_leave_the_parts_folder() {
    let dir = tempfile::tempdir().unwrap();
    let (root, project) = new_project(&dir);
    let long = "a".repeat(layout::MAX_PART_ID_LEN + 1);
    for id in [
        "../project",
        "a/b",
        "",
        "Chassis",
        "1st",
        "con",
        "nul",
        "lpt1",
        &long,
    ] {
        assert!(
            matches!(
                project.write_part(id, &json!({})),
                Err(Error::Invalid { .. })
            ),
            "{id:?}"
        );
    }
    assert!(root.join("project.toml").is_file());
    assert!(!dir.path().join("project.feat.json").exists());
    // Close to a reserved name is fine.
    project.write_part("console", &json!({})).unwrap();
    project
        .write_part(&"a".repeat(layout::MAX_PART_ID_LEN), &json!({}))
        .unwrap();
}

#[test]
fn a_save_leaves_no_temporary_file() {
    let dir = tempfile::tempdir().unwrap();
    let (root, project) = new_project(&dir);
    project.save().unwrap();
    project.write_part("chassis", &json!({})).unwrap();
    let leftovers: Vec<String> = files(&root)
        .into_iter()
        .filter(|f| f.ends_with(".acw-tmp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn a_new_project_never_mixes_with_existing_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("busy");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("notes.txt"), "mine").unwrap();
    assert!(matches!(
        Project::create(&root, "car"),
        Err(Error::NotEmpty { .. })
    ));
    assert_eq!(files(&root), ["notes.txt"]);

    // An empty folder is fine.
    let empty = dir.path().join("empty");
    fs::create_dir(&empty).unwrap();
    assert!(Project::create(&empty, "car").is_ok());
}

#[test]
fn a_folder_without_project_toml_is_not_a_project() {
    let dir = tempfile::tempdir().unwrap();
    let err = Project::open(dir.path()).unwrap_err();
    assert!(matches!(err, Error::NotAProject { .. }));
    assert!(
        err.to_string()
            .ends_with("is not a project: it has no project.toml")
    );
}

#[test]
fn a_file_from_a_newer_app_is_refused_and_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let (root, _) = new_project(&dir);
    let newer = "schema_version = 99\nname = \"car\"\nunits = \"mm\"\n";
    fs::write(root.join(layout::PROJECT), newer).unwrap();

    let err = Project::open(&root).unwrap_err();
    assert!(
        matches!(
            err,
            Error::UnsupportedVersion {
                found: 99,
                supported: SCHEMA_VERSION,
                ..
            }
        ),
        "{err:?}"
    );
    assert!(err.to_string().contains("written by a newer app"));
    assert_eq!(
        fs::read_to_string(root.join(layout::PROJECT)).unwrap(),
        newer
    );
}

#[test]
fn broken_or_wrong_files_name_the_file_and_the_problem() {
    let dir = tempfile::tempdir().unwrap();
    let (root, _) = new_project(&dir);
    let cases = [
        (
            "name = \"car\"\nunits = \"mm\"\n",
            "schema_version is missing",
        ),
        (
            "schema_version = \"1\"\n",
            "schema_version must be a whole number",
        ),
        (
            "schema_version = 1\nname = \"car\"\nunits = \"inch\"\n",
            "R1 works in mm",
        ),
        (
            "schema_version = 1\nname = \"car\"\nunits = \"mm\"\nscale = 0.0\n",
            "must be 0.001 to 100",
        ),
        (
            "schema_version = 1\nname = \"car\"\nunits = \"mm\"\nexport_resolution = \"finest\"\n",
            "unknown variant `finest`",
        ),
        (
            "schema_version = 1\nname = \"  \"\nunits = \"mm\"\n",
            "one line of text",
        ),
        (
            "schema_version = 1\nname = \"car\"\nunits = \"mm\"\ncolour = \"red\"\n",
            "colour",
        ),
        ("schema_version = 1\nname = [\n", "project.toml"),
    ];
    for (text, expected) in cases {
        fs::write(root.join(layout::PROJECT), text).unwrap();
        let err = Project::open(&root).unwrap_err().to_string();
        assert!(err.contains("project.toml"), "{err}");
        assert!(err.contains(expected), "{text:?}: {err}");
    }
}

#[test]
fn a_project_made_for_a_target_starts_with_it_pinned() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("car");
    let values = serde_json::json!({ "plate": "textured_pei" });
    Project::create_for(&root, "car", Some(("p1s_petg", values.clone()))).unwrap();
    let project = Project::open(&root).unwrap();
    assert_eq!(project.manifest.target.as_deref(), Some("p1s_petg"));
    let targets = project.read_targets().unwrap();
    assert_eq!(
        targets.into_iter().collect::<Vec<_>>(),
        [("p1s_petg".to_string(), values)]
    );
    let text = fs::read_to_string(root.join(layout::PROJECT)).unwrap();
    assert!(text.contains("target = \"p1s_petg\""), "{text}");
}

#[test]
fn a_broken_targets_lock_names_the_file_and_the_problem() {
    let dir = tempfile::tempdir().unwrap();
    let (root, project) = new_project(&dir);
    let path = root.join(layout::TARGETS);
    for (text, expected) in [
        (r#"{"targets": {}}"#, "schema_version is missing"),
        (r#"{"schema_version": 1}"#, "targets"),
        (
            r#"{"schema_version": 1, "targets": {}, "colour": "red"}"#,
            "colour",
        ),
        (
            r#"{"schema_version": 1, "targets": {"P1S": {}}}"#,
            "not a target name",
        ),
        (
            r#"{"schema_version": 1, "targets": {"p1s": null}}"#,
            "not an object",
        ),
        (r#"{"schema_version": 1, "targets": "#, "EOF"),
        (
            r#"{"schema_version": 2, "targets": {}, "new": 1}"#,
            "written by a newer app",
        ),
    ] {
        fs::write(&path, text).unwrap();
        let err = project.read_targets().unwrap_err().to_string();
        assert!(err.contains("targets.lock"), "{err}");
        assert!(err.contains(expected), "{text}: {err}");
    }
    // A project from before the file, or one that lost it, has no targets.
    fs::remove_file(&path).unwrap();
    assert!(project.read_targets().unwrap().is_empty());

    let bad = "schema_version = 1\nname = \"car\"\nunits = \"mm\"\ntarget = \"P1S/PETG\"\n";
    fs::write(root.join(layout::PROJECT), bad).unwrap();
    let err = Project::open(&root).unwrap_err().to_string();
    assert!(err.contains("not a target name"), "{err}");
}

#[test]
fn a_bad_parameter_name_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (root, mut project) = new_project(&dir);
    project
        .params
        .parameters
        .insert("Wheel Base".into(), "1 mm".into());
    let err = project.save().unwrap_err();
    assert!(err.to_string().contains("params.toml"), "{err}");
    // Nothing was written.
    assert_eq!(
        fs::read_to_string(root.join(layout::PARAMS)).unwrap(),
        "schema_version = 1\n\n[parameters]\n"
    );
}

#[test]
fn deleted_caches_come_back_on_open() {
    let dir = tempfile::tempdir().unwrap();
    let (root, _) = new_project(&dir);
    fs::remove_dir_all(root.join(layout::CACHE)).unwrap();
    fs::remove_dir_all(root.join(layout::ACW)).unwrap();
    Project::open(&root).unwrap();
    assert!(root.join(layout::CACHE).is_dir());
    assert!(root.join(layout::ACW).is_dir());
}

#[test]
fn a_project_without_params_toml_opens_with_no_parameters() {
    let dir = tempfile::tempdir().unwrap();
    let (root, _) = new_project(&dir);
    fs::remove_file(root.join(layout::PARAMS)).unwrap();
    let project = Project::open(&root).unwrap();
    assert!(project.params.parameters.is_empty());
}

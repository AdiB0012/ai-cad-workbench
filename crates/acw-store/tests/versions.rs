//! ACW-134 (F-114, F-209, NF-08): the kept versions of a project in
//! `versions/`.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use acw_core::reference::Format;
use acw_core::{ChangeSet, ProjectState, ReferenceFile, Variants};
use acw_store::session::{load_state, save_state};
use acw_store::versions::{self, About, InVariant, Reason, Version};
use acw_store::{Error, Project, layout, references};
use serde_json::{Value, json};

const AT: &str = "2026-12-27T17:20:11Z";
const ID: &str = "2026-12-27T17-20-11Z";

fn new_project(dir: &tempfile::TempDir) -> PathBuf {
    let root = dir.path().join("car");
    Project::create(&root, "car").unwrap();
    root
}

fn about(name: &str) -> About {
    About {
        at: AT.into(),
        name: Some(name.into()),
        reason: Reason::Kept,
        variant: None,
        prints: BTreeMap::new(),
    }
}

/// A car of a body and a nose of `length_mm`.
fn car(length_mm: f64) -> ProjectState {
    let mut state = ProjectState::new();
    let change = ChangeSet::default()
        .set_parameter("nose_l", &format!("{length_mm} mm"))
        .set_part("body", json!({ "features": [{ "id": "base" }] }))
        .set_part("nose", json!({ "features": [{ "length": length_mm }] }));
    state.apply(&change).unwrap();
    state
}

/// The versions that can be read, and why the others cannot.
fn listed(root: &Path) -> (Vec<Version>, Vec<(String, String)>) {
    let (mut good, mut bad) = (Vec::new(), Vec::new());
    for one in versions::list(root) {
        match one.version {
            Ok(version) => good.push(version),
            Err(reason) => bad.push((one.id, reason.to_string())),
        }
    }
    (good, bad)
}

fn graphs(root: &Path) -> Vec<String> {
    let dir = root.join(layout::VERSIONS).join(layout::VERSION_PARTS);
    let mut names: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// Every file of the project outside `versions/`, with its bytes.
fn files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut all = BTreeMap::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(dir) = folders.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path == root.join(layout::VERSIONS) {
                continue;
            }
            if path.is_dir() {
                folders.push(path);
            } else {
                all.insert(path.clone(), fs::read(&path).unwrap());
            }
        }
    }
    all
}

#[test]
fn a_version_gives_back_its_design_whatever_came_after() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    assert!(versions::list(&root).is_empty());
    let short = car(80.0);
    let kept = versions::keep(&root, about("Short nose"), &short).unwrap();
    assert_eq!(kept.id, ID);
    assert_eq!(kept.digest, versions::digest(&short).unwrap());
    let mut project = Project::open(&root).unwrap();
    for length in 81..91 {
        save_state(&mut project, &car(f64::from(length))).unwrap();
    }
    drop(project);
    let now = load_state(&Project::open(&root).unwrap()).unwrap();
    assert_ne!(versions::digest(&now).unwrap(), kept.digest);
    assert_eq!(listed(&root), (vec![kept], vec![]));
    let design = versions::design(&root, ID).unwrap();
    assert_eq!(design, short.design());
    assert_eq!(now.with_design(&design).unwrap(), short);
}

#[test]
fn a_part_two_versions_have_is_stored_once() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let first = versions::keep(&root, about("80"), &car(80.0)).unwrap();
    assert_eq!(graphs(&root).len(), 2);
    let second = versions::keep(&root, about("90"), &car(90.0)).unwrap();
    assert_eq!(graphs(&root).len(), 3);
    assert_ne!(first.digest, second.digest);
    // What one has alone goes with it, and nothing the other one needs.
    versions::delete(&root, &first.id).unwrap();
    assert_eq!(graphs(&root).len(), 2);
    let design = versions::design(&root, &second.id).unwrap();
    assert_eq!(design, car(90.0).design());
    versions::delete(&root, &second.id).unwrap();
    assert!(graphs(&root).is_empty());
    let err = versions::delete(&root, &second.id).unwrap_err().to_string();
    assert!(err.contains("not there"), "{err}");
}

/// "A crash while a version is kept loses neither state": the project's own
/// files are not touched, and what is half there is no version.
#[test]
fn a_crash_while_a_version_is_kept_loses_neither_state() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let mut project = Project::open(&root).unwrap();
    save_state(&mut project, &car(90.0)).unwrap();
    versions::keep(&root, about("before"), &car(80.0)).unwrap();
    let (before, one) = (files(&root), listed(&root));
    let folder = root.join(layout::VERSIONS);

    // The disk gives up at the last step, the version's own file.
    let half = folder.join(format!("{ID}-2.json.acw-tmp"));
    fs::create_dir_all(half.join("in the way")).unwrap();
    let err = versions::keep(&root, about("lost"), &car(90.0)).unwrap_err();
    assert!(matches!(err, Error::Io { .. }), "{err:?}");
    assert_eq!(listed(&root), one);
    assert_eq!(files(&root), before);
    fs::remove_dir_all(&half).unwrap();

    // A crash there leaves a graph and half a file, which are no version.
    fs::write(&half, "{ \"schema_ver").unwrap();
    let torn = folder.join(layout::VERSION_PARTS).join("ab.json.acw-tmp");
    fs::write(&torn, "{").unwrap();
    assert_eq!(graphs(&root).len(), 4);
    assert_eq!(listed(&root), one);
    assert_eq!(
        load_state(&Project::open(&root).unwrap()).unwrap(),
        car(90.0)
    );
    let again = versions::keep(&root, about("again"), &car(90.0)).unwrap();
    assert_eq!(
        versions::design(&root, &again.id).unwrap(),
        car(90.0).design()
    );
    assert_eq!(files(&root), before);
    versions::delete(&root, &again.id).unwrap();
    assert_eq!(graphs(&root).len(), 2, "what the crash left is gone");
}

#[test]
fn a_broken_version_says_why_and_takes_none_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let good = versions::keep(&root, about("good"), &car(80.0)).unwrap();
    let bad = versions::keep(&root, about("bad"), &car(90.0)).unwrap();
    let path = root.join(layout::VERSIONS).join(format!("{}.json", bad.id));
    let text = fs::read_to_string(&path).unwrap();
    let of = |change: fn(&mut Value)| {
        let mut file: Value = serde_json::from_str(&text).unwrap();
        change(&mut file);
        file.to_string()
    };
    let cases = [
        (text[..40].to_string(), "EOF"),
        (of(|f| f["schema_version"] = json!(2)), "2"),
        (of(|f| f["by"] = json!("you")), "by"),
        (of(|f| f["about"]["by"] = json!("you")), "by"),
        (
            of(|f| f["about"]["name"] = json!("")),
            "a name needs at least one",
        ),
        (of(|f| f["design"]["engines"] = json!({"a": 1})), "engines"),
        (of(|f| f["design"]["scale"] = json!("one")), "invalid type"),
        (
            of(|f| f["design"]["parts"]["nose"] = json!("../../secret")),
            "a part of it",
        ),
        (
            of(|f| f["design"]["parts"]["nose"] = json!({ "features": [] })),
            "a part of it",
        ),
        (
            of(|f| f["design"]["parts"]["nose"] = json!("ab".repeat(32))),
            "a part of the version is not there",
        ),
    ];
    let before = graphs(&root);
    for (broken, expected) in cases {
        fs::write(&path, &broken).unwrap();
        let (there, reasons) = listed(&root);
        assert_eq!(there, std::slice::from_ref(&good), "{broken}");
        assert_eq!(reasons.len(), 1, "{broken}");
        assert!(
            reasons[0].1.contains(expected),
            "{broken}: {}",
            reasons[0].1
        );
        assert!(versions::design(&root, &bad.id).is_err(), "{broken}");
        assert!(versions::design(&root, &good.id).is_ok(), "{broken}");
    }
    // Nobody knows what it needs, so deleting another one sweeps nothing.
    fs::write(&path, "{").unwrap();
    versions::delete(&root, &good.id).unwrap();
    assert_eq!(graphs(&root), before);
    fs::write(&path, &text).unwrap();
    assert!(versions::design(&root, &bad.id).is_ok());
    // A broken one can be deleted, and then the rest is swept.
    fs::write(&path, "{").unwrap();
    versions::delete(&root, &bad.id).unwrap();
    assert!(graphs(&root).is_empty());
}

#[test]
fn a_part_that_was_changed_is_not_opened_and_is_put_right_by_the_next_keep() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let kept = versions::keep(&root, about("80"), &car(80.0)).unwrap();
    let folder = root.join(layout::VERSIONS).join(layout::VERSION_PARTS);
    for name in graphs(&root) {
        // What Git for Windows makes of a text file is still the same graph.
        let text = fs::read_to_string(folder.join(&name)).unwrap();
        fs::write(folder.join(&name), text.replace('\n', "\r\n")).unwrap();
    }
    assert_eq!(
        versions::design(&root, &kept.id).unwrap(),
        car(80.0).design()
    );
    for name in graphs(&root) {
        fs::write(folder.join(&name), "{}\n").unwrap();
    }
    let err = versions::design(&root, &kept.id).unwrap_err().to_string();
    assert!(err.contains("not the one that was kept"), "{err}");
    versions::keep(&root, about("again"), &car(80.0)).unwrap();
    assert!(versions::design(&root, &kept.id).is_ok());
}

#[test]
fn versions_of_one_second_stay_in_order_and_only_a_time_names_one() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    for n in 1..=11 {
        versions::keep(&root, about(&n.to_string()), &car(80.0)).unwrap();
    }
    let later = About {
        at: "2026-12-27T17:20:12Z".into(),
        ..about("12")
    };
    versions::keep(&root, later, &car(80.0)).unwrap();
    let names: Vec<String> = listed(&root)
        .0
        .into_iter()
        .map(|version| version.about.name.unwrap())
        .collect();
    let expected: Vec<String> = (1..=12).map(|n| n.to_string()).collect();
    assert_eq!(names, expected);
    let odd = About {
        at: "../../out".into(),
        ..about("x")
    };
    assert!(versions::keep(&root, odd, &car(80.0)).is_err());
    let unnamed = about(" ");
    assert!(versions::keep(&root, unnamed, &car(80.0)).is_err());
    fs::write(root.join("secret.json"), "{}").unwrap();
    for id in ["../secret", "", "parts", "secret"] {
        assert!(versions::design(&root, id).is_err(), "{id}");
        assert!(versions::rename(&root, id, "x").is_err(), "{id}");
        assert!(versions::delete(&root, id).is_err(), "{id}");
    }
    assert!(root.join("secret.json").exists());
}

#[test]
fn a_name_and_a_print_are_noted_without_touching_the_design() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let printed = About {
        name: None,
        reason: Reason::Printed,
        variant: Some(InVariant {
            id: "short".into(),
            name: "Short nose".into(),
        }),
        prints: BTreeMap::from([(3, AT.into())]),
        ..about("")
    };
    let kept = versions::keep(&root, printed.clone(), &car(80.0)).unwrap();
    versions::rename(&root, ID, "On the car").unwrap();
    let later = "2026-12-28T08:00:00Z";
    versions::add_print(&root, ID, 4, AT).unwrap();
    // An undo took that record, and the next one got its id.
    let version = versions::add_print(&root, ID, 4, later).unwrap();
    assert_eq!(
        version.about,
        About {
            name: Some("On the car".into()),
            prints: BTreeMap::from([(3, AT.into()), (4, later.into())]),
            ..printed
        }
    );
    assert_eq!(version.digest, kept.digest);
    assert_eq!(listed(&root).0, [version]);
    assert!(versions::rename(&root, ID, "  ").is_err());
    assert_eq!(listed(&root).0[0].about.name.as_deref(), Some("On the car"));
}

#[test]
fn only_the_design_tells_two_states_apart() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let mut state = car(80.0);
    let file = format!("{}.step", "ab".repeat(32));
    state
        .apply(&ChangeSet::default().set_reference(&file, reference(false)))
        .unwrap();
    let digest = versions::digest(&state).unwrap();
    let variants: Variants = serde_json::from_value(json!({
        "open": "short",
        "original": ID,
        "variants": { "short": { "name": "Short", "from": ID } },
    }))
    .unwrap();
    // Which variant is open and what is known of a file are no design.
    for change in [
        ChangeSet::default().set_variants(variants),
        ChangeSet::default().set_reference(&file, reference(true)),
    ] {
        state.apply(&change).unwrap();
        assert_eq!(versions::digest(&state).unwrap(), digest);
    }
    // The files give back the same design, to the last digit.
    state
        .apply(&ChangeSet::default().set_part("fin", json!({ "at": 0.1 + 0.2 })))
        .unwrap();
    let digest = versions::digest(&state).unwrap();
    let mut project = Project::open(&root).unwrap();
    save_state(&mut project, &state).unwrap();
    let loaded = load_state(&Project::open(&root).unwrap()).unwrap();
    assert_eq!(versions::digest(&loaded).unwrap(), digest);
}

fn reference(may_share: bool) -> ReferenceFile {
    ReferenceFile {
        name: "motor.step".into(),
        bytes: 5,
        pixels: None,
        source: None,
        license: None,
        may_share,
    }
}

/// F-709: git still takes a kept version's file that may be passed on when
/// the project itself no longer uses it, and never one the user took back.
#[test]
fn git_knows_the_files_of_the_kept_versions() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let mut project = Project::open(&root).unwrap();
    let mut state = car(80.0);
    let [own, taken_back] = [b"own", b"two"].map(|bytes| {
        let file = references::stage(&root, Format::Step, bytes).unwrap();
        references::keep(&root, &file).unwrap();
        file
    });
    for file in [&own, &taken_back] {
        state
            .apply(&ChangeSet::default().set_reference(file, reference(true)))
            .unwrap();
    }
    save_state(&mut project, &state).unwrap();
    let kept = versions::keep(&root, about("with files"), &state).unwrap();
    assert_eq!(kept.references.len(), 2);
    let ignored = || fs::read_to_string(root.join("references/.gitignore")).unwrap();
    let mut now = car(90.0);
    now.apply(&ChangeSet::default().set_reference(&taken_back, reference(false)))
        .unwrap();
    save_state(&mut project, &now).unwrap();
    assert!(ignored().contains(&format!("!/{own}")));
    assert!(!ignored().contains(&format!("!/{taken_back}")));
    // Also once the project no longer knows the file.
    now = car(90.0);
    save_state(&mut project, &now).unwrap();
    assert!(ignored().contains(&format!("!/{own}")));
    assert!(!ignored().contains(&format!("!/{taken_back}")));
    versions::delete(&root, &kept.id).unwrap();
    save_state(&mut project, &now).unwrap();
    assert!(!ignored().contains(&own));
}

/// A version that cannot be opened now may open in a newer app, so what it
/// uses stays: the files it names, or all of them when nobody can tell.
#[test]
fn the_files_of_a_version_that_cannot_be_read_stay() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let mut project = Project::open(&root).unwrap();
    let [its, stray] = [b"own", b"two"].map(|bytes| {
        let file = references::stage(&root, Format::Step, bytes).unwrap();
        references::keep(&root, &file).unwrap();
        file
    });
    let mut state = car(80.0);
    state
        .apply(&ChangeSet::default().set_reference(&its, reference(true)))
        .unwrap();
    save_state(&mut project, &state).unwrap();
    versions::keep(&root, about("with a file"), &state).unwrap();
    // The project uses no file any more, but it had one: the lock is there.
    let now = car(90.0);
    let path = root.join(layout::VERSIONS).join(format!("{ID}.json"));
    let good = fs::read_to_string(&path).unwrap();
    let part = root.join("versions/parts").join(&graphs(&root)[0]);
    let kept_part = fs::read(&part).unwrap();
    let there = |file: &String| references::folder(&root).join(file).is_file();
    let shared = || {
        let text = fs::read_to_string(root.join("references/.gitignore")).unwrap();
        text.contains(&format!("!/{its}\n"))
    };

    // It names its files, though a part of it is gone or unknown.
    fs::remove_file(&part).unwrap();
    assert_eq!(listed(&root).1.len(), 1);
    save_state(&mut project, &now).unwrap();
    assert!(shared());
    fs::write(&part, &kept_part).unwrap();
    let unknown = good.replacen("\"parts\"", "\"wheels\": {}, \"parts\"", 1);
    fs::write(&path, &unknown).unwrap();
    assert_eq!(listed(&root).1.len(), 1);
    save_state(&mut project, &now).unwrap();
    assert!(shared());
    let used = versions::references(&root);
    assert!(!used.any);
    assert_eq!(
        used.files,
        BTreeMap::from([(its.clone(), Some(reference(true)))])
    );
    references::tidy(&root, &BTreeSet::new()).unwrap();
    assert!(there(&its) && !there(&stray));

    // What a newer app or a damage left says nothing for sure.
    references::keep(&root, &stray).unwrap();
    let newer = good.replacen("\"schema_version\": 1", "\"schema_version\": 2", 1);
    assert_ne!(newer, good);
    for text in [newer.as_str(), "{ \"half\": "] {
        fs::write(&path, text).unwrap();
        assert!(versions::references(&root).any);
        save_state(&mut project, &now).unwrap();
        assert!(shared());
        assert!(
            references::tidy(&root, &BTreeSet::new())
                .unwrap()
                .is_empty()
        );
        assert!(there(&its) && there(&stray));
    }
    // What the project says of a file now still counts more.
    state
        .apply(&ChangeSet::default().set_reference(&its, reference(false)))
        .unwrap();
    save_state(&mut project, &state).unwrap();
    assert!(!shared());
}

/// Git reads the names in `references/.gitignore`, and a shared project may
/// hold any name.
#[test]
fn a_version_names_no_file_but_one_of_references() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    versions::keep(&root, about("x"), &car(80.0)).unwrap();
    let path = root.join(layout::VERSIONS).join(format!("{ID}.json"));
    let mut file: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let record = serde_json::to_value(reference(true)).unwrap();
    file["design"]["references"] = json!({ "a\n!/*.step": record, "../x.step": record });
    fs::write(&path, file.to_string()).unwrap();
    assert_eq!(listed(&root).0.len(), 1);
    assert_eq!(versions::references(&root), versions::Used::default());
}

/// A design counts as kept only while its version opens (F-209).
#[test]
fn a_version_with_a_changed_graph_holds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let state = car(80.0);
    let first = versions::keep(&root, about("first"), &state).unwrap();
    let holding = |state: &ProjectState| versions::holding(&root, state).unwrap().map(|v| v.id);
    assert_eq!(holding(&state), Some(first.id.clone()));
    assert_eq!(holding(&car(90.0)), None);
    // A formatter rewrote it: the same JSON, but not the same text.
    let part = root.join("versions/parts").join(&graphs(&root)[0]);
    let text = fs::read_to_string(&part).unwrap();
    fs::write(&part, format!("{text}\n")).unwrap();
    assert_eq!(listed(&root).0.len(), 1);
    assert_eq!(holding(&state), None);
    // The next version brings the graph back, for both.
    let second = versions::keep(&root, about("second"), &state).unwrap();
    assert_eq!(holding(&state), Some(second.id));
    assert!(versions::design(&root, &first.id).is_ok());
}

/// A shared project could otherwise have the app write outside it.
#[cfg(unix)]
#[test]
fn a_link_is_never_followed() {
    use std::os::unix::fs::symlink;

    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let outside = dir.path().join("outside");
    fs::create_dir(&outside).unwrap();
    symlink(&outside, root.join(layout::VERSIONS)).unwrap();
    assert!(versions::keep(&root, about("x"), &car(80.0)).is_err());
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    assert!(versions::list(&root).is_empty());
    fs::remove_file(root.join(layout::VERSIONS)).unwrap();
    let kept = versions::keep(&root, about("x"), &car(80.0)).unwrap();
    let path = root.join(layout::VERSIONS).join(format!("{ID}.json"));
    fs::rename(&path, outside.join("theirs.json")).unwrap();
    symlink(outside.join("theirs.json"), &path).unwrap();
    assert_eq!(listed(&root).1.len(), 1);
    assert!(versions::delete(&root, &kept.id).is_err());
    // Nor is one written over: the next version gets a name of its own.
    let next = versions::keep(&root, about("y"), &car(80.0)).unwrap();
    assert_eq!(next.id, format!("{ID}-2"));
}

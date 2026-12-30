//! ACW-32 (F-115, NF-08, NF-10): autosave and crash recovery through the
//! journal, and the project lock.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use acw_core::cables::Cable;
use acw_core::prints::{Cause, Failure, Verdict};
use acw_core::{
    Author, Blueprint, ChangeSet, Element, FeatureFit, FitReport, Intent, Interface, MovingJoint,
    Placement, Plates, Prices, PrintRecord, PrintResult, ReferenceFile, Resolution, Source,
    Transactions, Variants,
};
use acw_store::layout;
use acw_store::session::{AUTOSAVE_EVERY, load_state};
use acw_store::{AutosaveClock, Error, Opened, Opening, Project, Recovery, Session};
use serde_json::json;

fn new_project(dir: &tempfile::TempDir) -> PathBuf {
    let root = dir.path().join("car");
    Project::create(&root, "car").unwrap();
    root
}

fn journal_path(root: &Path) -> PathBuf {
    root.join(".acw/journal/journal.jsonl")
}

fn intent(text: &str) -> Intent {
    Intent {
        part: Some("motor_mount".into()),
        feature: Some("base".into()),
        text: text.into(),
        author: Author::Ai,
        at: "2026-12-17T10:00:00Z".into(),
    }
}

/// A hand edit and an AI turn, journalled but not saved.
fn edit_without_saving(session: &mut Session, tx: &mut Transactions) {
    let rev = tx.revision();
    tx.edit(
        Source::Hand,
        "Base thickness",
        ChangeSet::default().set_parameter("base_t", "4 mm"),
        rev,
        session.journal(),
    )
    .unwrap();
    tx.begin(Source::AiTurn, tx.revision()).unwrap();
    tx.stage(
        ChangeSet::default()
            .set_parameter("base_t", "7 mm")
            .set_part("motor_mount", json!({"features": [{"id": "base"}]}))
            .add_intent("i1", intent("Thicker base for the motor")),
    )
    .unwrap();
    tx.accept("Make the base 3 mm thicker", session.journal())
        .unwrap();
}

fn ready(root: &Path) -> Opened {
    match Session::open(root).unwrap() {
        Opening::Ready(opened) => *opened,
        Opening::Recover(r) => panic!("expected a clean open, got {} pending", r.pending.len()),
    }
}

fn recover(root: &Path) -> Recovery {
    match Session::open(root).unwrap() {
        Opening::Recover(recovery) => *recovery,
        Opening::Ready(_) => panic!("expected a recovery"),
    }
}

#[test]
fn autosave_writes_the_files_and_empties_the_journal() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let Opened {
        mut session,
        transactions: mut tx,
    } = ready(&root);
    edit_without_saving(&mut session, &mut tx);
    assert!(session.unsaved(&tx));
    assert_eq!(
        fs::read_to_string(journal_path(&root))
            .unwrap()
            .lines()
            .count(),
        2
    );

    session.autosave(&tx).unwrap();
    assert!(!session.unsaved(&tx));
    assert_eq!(session.saved_revision(), 2);
    assert_eq!(fs::read_to_string(journal_path(&root)).unwrap(), "");
    let params = fs::read_to_string(root.join("params.toml")).unwrap();
    assert!(params.contains("base_t = \"7 mm\""), "{params}");
    assert!(root.join("parts/motor_mount.feat.json").is_file());
    let intents = fs::read_to_string(root.join("intent.jsonl")).unwrap();
    assert!(intents.contains("\"id\":\"i1\""), "{intents}");
    let saved = fs::read_to_string(root.join(".acw/session.json")).unwrap();
    assert!(!saved.contains("saving_revision"), "{saved}");
    let state = tx.state().clone();
    drop(session);

    let opened = ready(&root);
    assert_eq!(opened.transactions.state(), &state);
    assert_eq!(opened.transactions.revision(), 2);
}

/// NF-08: after an app crash, the next start offers the edits the files do
/// not hold, and restoring them gives the state back.
#[test]
fn a_crash_loses_no_edit() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let Opened {
        mut session,
        transactions: mut tx,
    } = ready(&root);
    edit_without_saving(&mut session, &mut tx);
    let rev = tx.revision();
    tx.undo(Source::Hand, rev, session.journal()).unwrap();
    let state = tx.state().clone();
    // The app dies: no autosave, the session simply goes.
    drop(session);

    let recovery = recover(&root);
    assert_eq!(recovery.pending.len(), 3);
    assert!(recovery.can_discard());
    assert!(recovery.damage.is_none());
    let Opened {
        session,
        transactions: tx,
    } = recovery.restore().unwrap();
    assert_eq!(tx.state(), &state);
    assert_eq!(tx.revision(), 3);
    assert!(!session.unsaved(&tx));
    assert_eq!(fs::read_to_string(journal_path(&root)).unwrap(), "");
    drop(session);
    assert_eq!(ready(&root).transactions.state(), &state);
}

/// F-800, AD-13: a target change is an edit like any other. A crash
/// loses neither the values it pinned nor which target is the default.
#[test]
fn a_crash_loses_no_target() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("car");
    Project::create_for(&root, "car", Some(("pla", json!({ "material": "pla" })))).unwrap();
    let Opened {
        mut session,
        transactions: mut tx,
    } = ready(&root);
    assert_eq!(tx.state().default_target(), Some("pla"));
    let change = ChangeSet::default()
        .set_target("petg", json!({ "material": "petg" }))
        .set_default_target(Some("petg"))
        .remove_target("pla");
    tx.edit(Source::Hand, "PETG", change, 0, session.journal())
        .unwrap();
    drop(session);

    let Opened {
        session,
        transactions: tx,
    } = recover(&root).restore().unwrap();
    assert_eq!(tx.state().default_target(), Some("petg"));
    drop(session);
    // Restoring saved the files, which hold the same.
    let state = ready(&root).transactions.state().clone();
    assert_eq!(&state, tx.state());
    let names: Vec<&str> = state.targets().map(|(name, _)| name).collect();
    assert_eq!(names, ["petg"]);
}

#[test]
fn discard_keeps_the_saved_files_and_revisions_go_on() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let Opened {
        mut session,
        transactions: mut tx,
    } = ready(&root);
    let saved = tx.state().clone();
    edit_without_saving(&mut session, &mut tx);
    drop(session);

    let Opened {
        mut session,
        transactions: mut tx,
    } = recover(&root).discard().unwrap();
    assert_eq!(tx.state(), &saved);
    // A new edit does not reuse a revision the dropped edits had.
    assert_eq!(tx.revision(), 2);
    let rev = tx.revision();
    tx.edit(
        Source::Hand,
        "New",
        ChangeSet::default().set_parameter("w", "3 mm"),
        rev,
        session.journal(),
    )
    .unwrap();
    assert_eq!(tx.revision(), 3);
    drop(session);
    // The new edit is pending on its own; the dropped ones stay dropped.
    let recovery = recover(&root);
    assert_eq!(recovery.pending.len(), 1);
    assert_eq!(recovery.pending[0].revision, 3);
}

/// The edits a crash kept from the files are decided before anything new
/// can happen, so a new edit cannot overwrite them.
#[test]
fn no_edit_is_possible_until_recovery_is_decided() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let Opened {
        mut session,
        transactions: mut tx,
    } = ready(&root);
    edit_without_saving(&mut session, &mut tx);
    drop(session);
    // Opening gives a Recovery and no session: nothing to edit with.
    let recovery = recover(&root);
    drop(recovery);
    // Still pending after the next open: nothing was lost.
    assert_eq!(recover(&root).pending.len(), 2);
}

#[test]
fn a_torn_or_broken_journal_still_opens() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let Opened {
        mut session,
        transactions: mut tx,
    } = ready(&root);
    edit_without_saving(&mut session, &mut tx);
    drop(session);
    // The crash hit in the middle of a third append.
    let path = journal_path(&root);
    let mut text = fs::read_to_string(&path).unwrap();
    text.push_str("{\"schema_version\":1,\"revision\":3,\"ki");
    fs::write(&path, &text).unwrap();
    let recovery = recover(&root);
    assert_eq!(recovery.pending.len(), 2);
    assert!(recovery.damage.is_none());
    let cut = fs::read_to_string(&path).unwrap();
    assert!(cut.ends_with('\n') && cut.lines().count() == 2, "{cut}");
    drop(recovery);

    // Blank lines are skipped; a broken line ends the readable part, and
    // the project opens all the same.
    let lines: Vec<&str> = cut.lines().collect();
    fs::write(&path, format!("{}\n\n{{}}\n{}\n", lines[0], lines[1])).unwrap();
    let recovery = recover(&root);
    assert_eq!(recovery.pending.len(), 1);
    let damage = recovery.damage.clone().unwrap();
    assert!(damage.starts_with("line 3"), "{damage}");
    // Restoring keeps what could be read, and the journal starts clean.
    let opened = recovery.restore().unwrap();
    assert_eq!(
        opened.transactions.state().params().source("base_t"),
        Some("4 mm")
    );
    drop(opened);
    ready(&root);
}

#[test]
fn entries_the_files_already_hold_are_not_pending() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let Opened {
        mut session,
        transactions: mut tx,
    } = ready(&root);
    edit_without_saving(&mut session, &mut tx);
    let journal = fs::read_to_string(journal_path(&root)).unwrap();
    session.autosave(&tx).unwrap();
    drop(session);
    // A crash between recording the saved revision and emptying the journal.
    fs::write(journal_path(&root), journal).unwrap();
    ready(&root);
}

/// A save cut off in the middle leaves files half old and half new; only
/// restoring makes them whole, so discarding is refused.
#[test]
fn an_interrupted_save_can_only_be_restored() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let Opened {
        mut session,
        transactions: mut tx,
    } = ready(&root);
    edit_without_saving(&mut session, &mut tx);
    let state = tx.state().clone();
    drop(session);
    // The crash came after the marker and part of the files: params.toml
    // holds the new value, the part file and intents are missing.
    fs::write(
        root.join(".acw/session.json"),
        "{\n  \"saved_revision\": 0,\n  \"saving_revision\": 2,\n  \"schema_version\": 1\n}\n",
    )
    .unwrap();
    fs::write(
        root.join("params.toml"),
        "schema_version = 1\n\n[parameters]\nbase_t = \"7 mm\"\n",
    )
    .unwrap();

    let recovery = recover(&root);
    assert!(recovery.interrupted_save);
    assert!(!recovery.can_discard());
    drop(recovery);
    let err = recover_discard(&root);
    assert!(
        err.to_string().contains("restore the edits instead"),
        "{err}"
    );
    let opened = recover(&root).restore().unwrap();
    assert_eq!(opened.transactions.state(), &state);
    drop(opened);
    ready(&root);
}

fn recover_discard(root: &Path) -> Error {
    match recover(root).discard() {
        Err(err) => err,
        Ok(_) => panic!("discard should be refused"),
    }
}

#[test]
fn a_second_instance_cannot_open_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let first = ready(&root);
    let err = Session::open(&root).err().unwrap();
    assert!(matches!(err, Error::Locked { .. }), "{err:?}");
    assert!(err.to_string().contains("open in another window"), "{err}");
    // Closing, or a crash, releases the lock.
    drop(first);
    ready(&root);
}

#[test]
fn the_lock_comes_before_any_migration() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let first = ready(&root);
    // A file the second instance would migrate: it must stay untouched.
    let old = "schema_version = 0\nname = \"car\"\nunits = \"mm\"\n";
    fs::write(root.join("project.toml"), old).unwrap();
    assert!(matches!(Session::open(&root), Err(Error::Locked { .. })));
    assert_eq!(fs::read_to_string(root.join("project.toml")).unwrap(), old);
    assert!(!root.join(".acw/backup").exists());
    drop(first);
    assert!(matches!(
        Session::open(dir.path()),
        Err(Error::NotAProject { .. })
    ));
}

#[test]
fn a_removed_part_loses_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let Opened {
        mut session,
        transactions: mut tx,
    } = ready(&root);
    edit_without_saving(&mut session, &mut tx);
    session.autosave(&tx).unwrap();
    fs::write(root.join("parts/motor_mount.py"), "# generated\n").unwrap();
    let rev = tx.revision();
    tx.edit(
        Source::Hand,
        "Delete the motor mount",
        ChangeSet::default().remove_part("motor_mount"),
        rev,
        session.journal(),
    )
    .unwrap();
    session.autosave(&tx).unwrap();
    assert!(!root.join("parts/motor_mount.feat.json").exists());
    assert!(!root.join("parts/motor_mount.py").exists());
    assert_eq!(load_state(session.project()).unwrap(), *tx.state());
}

#[test]
fn autosave_is_due_every_60_seconds_with_unsaved_edits() {
    assert_eq!(AUTOSAVE_EVERY, Duration::from_secs(60));
    let start = Instant::now();
    let mut clock = AutosaveClock::new(start);
    assert!(!clock.due(start + Duration::from_secs(59), true));
    assert!(clock.due(start + Duration::from_secs(60), true));
    assert!(!clock.due(start + Duration::from_secs(600), false));
    clock.saved(start + Duration::from_secs(60));
    assert!(!clock.due(start + Duration::from_secs(90), true));
    assert!(clock.due(start + Duration::from_secs(120), true));
}

#[test]
fn a_session_without_edits_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let params = fs::read(root.join("params.toml")).unwrap();
    let Opened {
        mut session,
        transactions,
    } = ready(&root);
    session.autosave(&transactions).unwrap();
    assert_eq!(fs::read(root.join("params.toml")).unwrap(), params);
    assert!(!root.join(".acw/session.json").exists());
}

fn print(part: &str, result: PrintResult) -> PrintRecord {
    PrintRecord {
        part: part.into(),
        name: Some("Motor mount".into()),
        version: "0123456789abcdef".repeat(4),
        target: "p1s_pla".into(),
        pinned: json!({"material": {"id": "pla", "name": "PLA"}}),
        result,
        note: (result == PrintResult::Failed).then(|| "Warped corner".into()),
        at: "2026-12-22T15:00:00Z".into(),
        pieces: None,
        drawn_mm: BTreeMap::from([("inserts".into(), 4.404)]),
        fit: (result == PrintResult::Ok).then(|| FitReport {
            features: vec![FeatureFit {
                feature: "inserts".into(),
                fit: Verdict::TooTight,
                measured_mm: Some(3.9),
            }],
            at: "2026-12-23T09:00:00Z".into(),
        }),
        outdated_by: (result == PrintResult::Failed).then(|| "Set wall to 3 mm".into()),
        test_piece: false,
        failure: (result == PrintResult::Failed).then(|| Failure {
            cause: Cause::CornerLifted,
            photo: Some(format!("{}.jpg", "ab".repeat(32))),
        }),
        answers: (result == PrintResult::Ok).then_some(1),
    }
}

/// F-903, D-15: print records go to prints.jsonl, one per line, and come
/// back as they were, also from the journal after a crash.
#[test]
fn print_records_are_saved_to_prints_jsonl_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let Opened {
        mut session,
        transactions: mut tx,
    } = ready(&root);
    let rev = tx.revision();
    tx.edit(
        Source::Hand,
        "Mark motor_mount as printed",
        ChangeSet::default()
            .add_print(1, print("motor_mount", PrintResult::Failed))
            .add_print(2, print("motor_mount", PrintResult::Ok)),
        rev,
        session.journal(),
    )
    .unwrap();
    session.autosave(&tx).unwrap();
    let text = fs::read_to_string(root.join("prints.jsonl")).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    assert!(
        lines[0].starts_with(r#"{"schema_version":1,"id":1,"part":"motor_mount""#),
        "{text}"
    );
    assert!(lines[0].contains(r#""note":"Warped corner""#), "{text}");
    assert!(!lines[1].contains("note"), "{text}");
    let state = tx.state().clone();

    // A crash after one more record: the journal brings it back.
    let rev = tx.revision();
    tx.edit(
        Source::Hand,
        "Mark motor_mount as printed",
        ChangeSet::default().add_print(3, print("motor_mount", PrintResult::Ok)),
        rev,
        session.journal(),
    )
    .unwrap();
    let after = tx.state().clone();
    drop(session);
    let recovery = recover(&root);
    assert_eq!(recovery.pending.len(), 1);
    let opened = recovery.restore().unwrap();
    assert_eq!(opened.transactions.state(), &after);
    assert_eq!(opened.transactions.state().prints().count(), 3);
    drop(opened);

    // Restoring saved the files, so they alone give the same records.
    let project = Project::open(&root).unwrap();
    assert_eq!(load_state(&project).unwrap(), after);
    assert_eq!(state.prints().count(), 2);
    assert_eq!(after.print(1), state.print(1));
}

/// A part that is the mirror image of another one is written as that link
/// alone, and comes back with the features of the other one, from the files,
/// from the journal and from a kept version.
#[test]
fn a_mirrored_part_is_saved_as_its_link_and_read_back_whole() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let file = root.join("parts/pod_right.feat.json");
    let left = |features: serde_json::Value| {
        json!({ "schema_version": 1, "part": "pod_left", "bodies": ["main"],
                "features": features })
    };
    let link: acw_core::Mirrored =
        serde_json::from_value(json!({ "of": "pod_left", "plane": "XZ", "intent": "i1" })).unwrap();
    let both = ChangeSet::default()
        .set_part("pod_left", left(json!([{ "id": "plate" }])))
        .set_part(
            "pod_right",
            acw_core::mirrored::graph("pod_right", None, &link),
        );
    let whole = {
        let Opened {
            mut session,
            mut transactions,
        } = ready(&root);
        transactions
            .edit(Source::Hand, "Edit", both, 0, session.journal())
            .unwrap();
        session.autosave(&transactions).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(
            text.contains("\"mirrored\"") && !text.contains("plate"),
            "{text}"
        );
        assert_eq!(
            load_state(&Project::open(&root).unwrap()).unwrap(),
            *transactions.state()
        );
        // An edit of the one that was journalled and not saved.
        let holed = left(json!([{ "id": "plate" }, { "id": "hole" }]));
        let change = ChangeSet::default().set_part("pod_left", holed);
        transactions
            .edit(Source::Hand, "Edit", change, 1, session.journal())
            .unwrap();
        transactions.state().clone()
    };
    let opened = recover(&root).restore().unwrap();
    assert_eq!(*opened.transactions.state(), whole);
    let right = whole.part("pod_right").unwrap();
    assert_eq!(right["features"][1]["id"], "hole");
    assert_eq!(right["features"][2]["type"], "mirror_image");

    let about = acw_store::versions::About {
        at: "2026-12-29T10:00:00Z".into(),
        name: None,
        reason: acw_store::versions::Reason::Kept,
        variant: None,
        prints: BTreeMap::new(),
    };
    let kept = acw_store::versions::keep(&root, about, &whole).unwrap();
    let design = acw_store::versions::design(&root, &kept.id).unwrap();
    assert_eq!(whole.with_design(&design).unwrap(), whole);
}

/// The joints stand beside the placements they link, and a project that never
/// had one keeps its file as it was (NF-22).
#[test]
fn the_joints_are_saved_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let assembly = root.join(layout::ASSEMBLY);
    let text = || fs::read_to_string(&assembly).unwrap();
    let wheel: Placement = serde_json::from_value(serde_json::json!({
        "part": "wheel", "on": {"skeleton": "front_axle"}
    }))
    .unwrap();
    let spin: MovingJoint = serde_json::from_value(serde_json::json!({
        "kind": "revolute", "moves": "wheel_fl", "at": {"face": "bore[a].wall"},
        "lowest": "-lock", "highest": "lock"
    }))
    .unwrap();
    {
        let Opened {
            mut session,
            mut transactions,
        } = ready(&root);
        let placed = ChangeSet::default().set_placement("wheel_fl", wheel);
        let joined = ChangeSet::default().set_joint("spin_fl", spin.clone());
        for (change, joints) in [(placed, false), (joined, true)] {
            let revision = transactions.revision();
            transactions
                .edit(Source::Hand, "Edit", change, revision, session.journal())
                .unwrap();
            session.autosave(&transactions).unwrap();
            assert_eq!(text().contains("joints"), joints);
        }
        assert_eq!(
            load_state(&Project::open(&root).unwrap())
                .unwrap()
                .joint("spin_fl"),
            Some(&spin)
        );
        // It is one step to undo, and the file is again what it was before.
        let revision = transactions.revision();
        transactions
            .undo(Source::Hand, revision, session.journal())
            .unwrap();
        session.autosave(&transactions).unwrap();
        assert!(!text().contains("joints"));
        assert!(transactions.state().placement("wheel_fl").is_some());
    }
    assert_eq!(ready(&root).transactions.state().joints().count(), 0);
}

#[test]
fn the_skeleton_and_the_placements_are_saved_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let (skeleton, assembly) = (root.join(layout::SKELETON), root.join(layout::ASSEMBLY));
    let axle: Element = serde_json::from_value(serde_json::json!({
        "kind": "axis", "axis": "Y", "through": ["wheelbase / 2", "0 mm", "axle_h"]
    }))
    .unwrap();
    let wheel: Placement = serde_json::from_value(serde_json::json!({
        "part": "wheel", "anchor": {"axis": "Z"}, "on": {"skeleton": "front_axle"},
        "offset": ["0 mm", "track / 2", "0 mm"]
    }))
    .unwrap();
    {
        let Opened {
            mut session,
            mut transactions,
        } = ready(&root);
        // A project without a layout has no files for one (NF-22): this is
        // what every project from before them looks like.
        let first = ChangeSet::default().set_parameter("track", "160 mm");
        let mut edit = |change: ChangeSet, transactions: &mut Transactions| {
            let revision = transactions.revision();
            transactions
                .edit(Source::Hand, "Edit", change, revision, session.journal())
                .unwrap();
            session.autosave(transactions).unwrap();
        };
        edit(first, &mut transactions);
        assert!(!skeleton.exists() && !assembly.exists());
        edit(
            ChangeSet::default()
                .set_element("front_axle", axle.clone())
                .set_placement("wheel_fl", wheel.clone()),
            &mut transactions,
        );
        // The clearance is there only while the user asks for one (F-112).
        let clearance = || {
            fs::read_to_string(&assembly)
                .unwrap()
                .contains("clearance_mm")
        };
        assert!(!clearance());
        edit(
            ChangeSet::default().set_clearance(Some(0.5)),
            &mut transactions,
        );
        assert!(clearance());
    }
    assert_eq!(ready(&root).transactions.state().clearance_mm(), Some(0.5));
    {
        // A cable comes back as it was, also one that ends nowhere (F-406).
        let lead: Cable = serde_json::from_value(json!({
            "from": { "place": "wheel_fl" }, "to": { "place": "gone", "item": "esc" },
            "margin_pct": 20.0
        }))
        .unwrap();
        let keep = |cable: ChangeSet| {
            let mut opened = ready(&root);
            let revision = opened.transactions.revision();
            let journal = opened.session.journal();
            opened
                .transactions
                .edit(Source::Hand, "Edit", cable, revision, journal)
                .unwrap();
            opened.session.autosave(&opened.transactions).unwrap();
        };
        keep(ChangeSet::default().set_cable("lead", lead.clone()));
        let opened = ready(&root);
        assert_eq!(opened.transactions.state().cable("lead"), Some(&lead));
        drop(opened);
        keep(ChangeSet::default().remove_cable("lead"));
    }
    {
        let mut opened = ready(&root);
        let revision = opened.transactions.revision();
        let none = ChangeSet::default().set_clearance(None);
        opened
            .transactions
            .edit(
                Source::Hand,
                "Edit",
                none,
                revision,
                opened.session.journal(),
            )
            .unwrap();
        opened.session.autosave(&opened.transactions).unwrap();
    }
    assert_eq!(
        fs::read_to_string(&assembly).unwrap(),
        "{\n  \"placements\": {\n    \"wheel_fl\": {\n      \"anchor\": {\n        \"axis\": \"Z\"\n      },\n      \"offset\": [\n        \"0 mm\",\n        \"track / 2\",\n        \"0 mm\"\n      ],\n      \"on\": {\n        \"skeleton\": \"front_axle\"\n      },\n      \"part\": \"wheel\"\n    }\n  },\n  \"schema_version\": 1\n}\n"
    );
    let Opened {
        mut session,
        mut transactions,
    } = ready(&root);
    let state = transactions.state();
    assert_eq!(state.skeleton_element("front_axle"), Some(&axle));
    assert_eq!(state.placement("wheel_fl"), Some(&wheel));
    // The last one gone leaves an empty file, not the old one.
    let revision = transactions.revision();
    let gone = ChangeSet::default()
        .remove_element("front_axle")
        .remove_placement("wheel_fl");
    transactions
        .edit(Source::Hand, "Edit", gone, revision, session.journal())
        .unwrap();
    session.autosave(&transactions).unwrap();
    assert_eq!(
        fs::read_to_string(&skeleton).unwrap(),
        "{\n  \"elements\": {},\n  \"schema_version\": 1\n}\n"
    );
}

/// F-702, NF-09: the export resolution is pinned in the project file, and a
/// project at the finest one has the file it always had.
#[test]
fn the_export_resolution_is_saved_read_back_and_left_out_at_the_finest() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let manifest = || fs::read_to_string(root.join(layout::PROJECT)).unwrap();
    let untouched = manifest();
    let set = |resolution: Resolution| {
        let mut opened = ready(&root);
        let revision = opened.transactions.revision();
        opened
            .transactions
            .edit(
                Source::Hand,
                "Edit",
                ChangeSet::default().set_export_resolution(resolution),
                revision,
                opened.session.journal(),
            )
            .unwrap();
        opened.session.autosave(&opened.transactions).unwrap();
        drop(opened);
        ready(&root).transactions.state().export_resolution()
    };
    assert_eq!(
        ready(&root).transactions.state().export_resolution(),
        Resolution::Fine
    );
    assert_eq!(set(Resolution::Coarse), Resolution::Coarse);
    let line = "export_resolution = \"coarse\"\n";
    assert_eq!(manifest().replace(line, ""), untouched);
    assert!(manifest().contains(line));
    assert_eq!(set(Resolution::Fine), Resolution::Fine);
    assert_eq!(manifest(), untouched);
}

/// F-118: an interface is saved, read back, and kept through a crash.
#[test]
fn the_interfaces_are_saved_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let file = root.join(layout::INTERFACES);
    let mount: Interface = serde_json::from_value(json!({
        "on": { "skeleton": "deck" }, "at": ["wheelbase / 2", "0 mm"],
        "holes": [{ "id": "a", "at": ["-15 mm", "10 mm"] }],
        "joint": { "kind": "screws", "size": "M3x5.7", "into": "heat_insert" },
        "outline": { "circle": { "d": "30 mm" } }
    }))
    .unwrap();
    let edit = |change: ChangeSet, opened: &mut Opened| {
        let revision = opened.transactions.revision();
        opened
            .transactions
            .edit(
                Source::Hand,
                "Edit",
                change,
                revision,
                opened.session.journal(),
            )
            .unwrap();
    };
    {
        let mut opened = ready(&root);
        edit(
            ChangeSet::default().set_parameter("track", "160 mm"),
            &mut opened,
        );
        opened.session.autosave(&opened.transactions).unwrap();
        assert!(!file.exists());
        edit(
            ChangeSet::default().set_interface("motor_mount", mount.clone()),
            &mut opened,
        );
        // Gone without a save: the journal has it (NF-08).
    }
    let opened = recover(&root).restore().unwrap();
    let state = opened.transactions.state();
    assert_eq!(state.interface("motor_mount"), Some(&mount));
    drop(opened);
    let text = fs::read_to_string(&file).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&text).unwrap(),
        json!({ "schema_version": 1, "interfaces": { "motor_mount": mount } })
    );
    let mut opened = ready(&root);
    let state = opened.transactions.state();
    assert_eq!(state.interface("motor_mount"), Some(&mount));
    edit(
        ChangeSet::default().remove_interface("motor_mount"),
        &mut opened,
    );
    opened.session.autosave(&opened.transactions).unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "{\n  \"interfaces\": {},\n  \"schema_version\": 1\n}\n"
    );
}

/// F-700, F-709, F-704, F-103: what is known of a file the project brought
/// in, a blueprint of it and the project's scale are saved and read back,
/// and a crash loses none of them.
#[test]
fn files_blueprints_and_the_scale_are_saved_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let file = format!("{}.png", "ab".repeat(32));
    let record: ReferenceFile = serde_json::from_value(json!({
        "name": "side view.png", "bytes": 2048, "pixels": [1600, 600],
        "source": "Drawn by me", "license": "My own"
    }))
    .unwrap();
    let blueprint: Blueprint = serde_json::from_value(json!({
        "file": file, "plane": "XZ", "from_px": [300, 420], "to_px": [1300.5, 420.25],
        "apart_mm": 3600, "full_size": true, "opacity_pct": 60
    }))
    .unwrap();
    let edit = |change: ChangeSet, opened: &mut Opened| {
        let revision = opened.transactions.revision();
        opened
            .transactions
            .edit(
                Source::Hand,
                "Edit",
                change,
                revision,
                opened.session.journal(),
            )
            .unwrap();
    };
    let mut opened = ready(&root);
    // A project without them has no files for them (NF-22): this is what
    // every project from before them looks like.
    edit(
        ChangeSet::default().set_parameter("track", "160 mm"),
        &mut opened,
    );
    opened.session.autosave(&opened.transactions).unwrap();
    for name in [layout::REFERENCES_LOCK, layout::BLUEPRINTS, "references"] {
        assert!(!root.join(name).exists(), "{name}");
    }
    let change = ChangeSet::default()
        .set_scale(1.0 / 7.0)
        .set_reference(&file, record.clone())
        .set_blueprint("side", blueprint.clone());
    edit(change, &mut opened);
    drop(opened);
    let opened = recover(&root).restore().unwrap();
    drop(opened);
    let mut opened = ready(&root);
    let state = opened.transactions.state();
    assert!((state.scale() * 7.0 - 1.0).abs() < 1e-12);
    assert_eq!(state.reference(&file), Some(&record));
    assert_eq!(state.blueprint("side"), Some(&blueprint));
    // Nobody said the image may be passed on, so git leaves it out.
    let ignored = fs::read_to_string(root.join("references/.gitignore")).unwrap();
    assert!(ignored.contains("/*.png\n"), "{ignored}");
    assert!(!ignored.contains(&file), "{ignored}");
    // Saving what was read writes the same bytes.
    let read = |name: &str| fs::read_to_string(root.join(name)).unwrap();
    let names = [layout::PROJECT, layout::REFERENCES_LOCK, layout::BLUEPRINTS];
    let before = names.map(read);
    edit(
        ChangeSet::default().set_parameter("track", "161 mm"),
        &mut opened,
    );
    opened.session.autosave(&opened.transactions).unwrap();
    assert_eq!(names.map(read), before);
    // Gone, they leave empty files, not the old ones.
    let gone = ChangeSet::default()
        .remove_blueprint("side")
        .remove_reference(&file);
    edit(gone, &mut opened);
    opened.session.autosave(&opened.transactions).unwrap();
    assert_eq!(
        read(layout::REFERENCES_LOCK),
        "{\n  \"files\": {},\n  \"schema_version\": 1\n}\n"
    );
    assert_eq!(
        read(layout::BLUEPRINTS),
        "{\n  \"blueprints\": {},\n  \"schema_version\": 1\n}\n"
    );
    assert!(!read("references/.gitignore").contains(&file));
}

/// F-402: the spec of a component stands beside the project, whole, so a
/// change in the library or another computer does not move a size.
#[test]
fn the_components_are_saved_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let lock = root.join(layout::COMPONENTS);
    let spec = json!({ "id": "esc", "title": "ESC", "body": { "shape": "box" } });
    let edit = |change: ChangeSet, opened: &mut Opened| {
        let revision = opened.transactions.revision();
        opened
            .transactions
            .edit(
                Source::Hand,
                "Edit",
                change,
                revision,
                opened.session.journal(),
            )
            .unwrap();
    };
    let mut opened = ready(&root);
    // A project without a component has no file for one (NF-22): this is what
    // every project from before them looks like.
    edit(
        ChangeSet::default().set_parameter("track", "160 mm"),
        &mut opened,
    );
    opened.session.autosave(&opened.transactions).unwrap();
    assert!(!lock.exists());
    // A crash loses no component.
    edit(
        ChangeSet::default().set_component("esc", spec.clone()),
        &mut opened,
    );
    drop(opened);
    assert!(!lock.exists());
    let opened = recover(&root).restore().unwrap();
    assert_eq!(opened.transactions.state().component("esc"), Some(&spec));
    drop(opened);
    assert_eq!(
        fs::read_to_string(&lock).unwrap(),
        "{\n  \"components\": {\n    \"esc\": {\n      \"body\": {\n        \"shape\": \"box\"\n      },\n      \"id\": \"esc\",\n      \"title\": \"ESC\"\n    }\n  },\n  \"schema_version\": 1\n}\n"
    );
    let mut opened = ready(&root);
    assert_eq!(opened.transactions.state().component("esc"), Some(&spec));
    // The last one gone leaves an empty file, not the old one.
    edit(ChangeSet::default().remove_component("esc"), &mut opened);
    opened.session.autosave(&opened.transactions).unwrap();
    assert_eq!(
        fs::read_to_string(&lock).unwrap(),
        "{\n  \"components\": {},\n  \"schema_version\": 1\n}\n"
    );
}

/// F-901: the project plan is kept with the project, also through a crash.
#[test]
fn the_project_plan_is_saved_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let file = root.join(layout::PLAN);
    let plan: acw_core::ProjectPlan = serde_json::from_value(json!({
        "items": [
            { "id": "floor", "note": "3 mm thick" },
            { "id": "wing", "name": "Front wing", "needs": ["floor"] }
        ],
        "questions": [
            { "id": "motor", "question": "Which motor?", "proposal": "A 3650", "blocks": ["wing"] }
        ]
    }))
    .unwrap();
    let edit = |change: ChangeSet, opened: &mut Opened| {
        let revision = opened.transactions.revision();
        let journal = opened.session.journal();
        opened
            .transactions
            .edit(Source::Hand, "Edit", change, revision, journal)
            .unwrap();
    };
    let mut opened = ready(&root);
    // A project without a plan has no file for one (NF-22): this is what
    // every project from before them looks like.
    edit(
        ChangeSet::default().set_parameter("track", "160 mm"),
        &mut opened,
    );
    opened.session.autosave(&opened.transactions).unwrap();
    assert!(!file.exists());
    edit(ChangeSet::default().set_plan(plan.clone()), &mut opened);
    drop(opened);
    let opened = recover(&root).restore().unwrap();
    assert_eq!(opened.transactions.state().plan(), &plan);
    drop(opened);
    let text = fs::read_to_string(&file).unwrap();
    let expected = json!({ "schema_version": 1, "plan": plan });
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&text).unwrap(),
        expected
    );
    let mut opened = ready(&root);
    assert_eq!(opened.transactions.state().plan(), &plan);
    // The last entry gone leaves an empty file, not the old one.
    edit(
        ChangeSet::default().set_plan(acw_core::ProjectPlan::default()),
        &mut opened,
    );
    opened.session.autosave(&opened.transactions).unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "{\n  \"plan\": {},\n  \"schema_version\": 1\n}\n"
    );
}

/// F-413: the layout a project started from is kept with it, also through a
/// crash.
#[test]
fn the_layout_is_saved_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let file = root.join(layout::LAYOUT);
    let started: acw_core::Layout = serde_json::from_value(json!({
        "id": "rc_car", "name": "RC car",
        "slots": [{ "id": "motor", "name": "Motor", "kinds": ["motor_brushless"],
                    "place": { "part": "motor", "on": { "skeleton": "motor_axis" } } }],
        "rules": [{ "id": "width", "text": "The wheels stay within the width.",
                    "checks": [{ "kind": "size", "value": "track", "most": "200 mm" }] }]
    }))
    .unwrap();
    let edit = |change: ChangeSet, opened: &mut Opened| {
        let revision = opened.transactions.revision();
        let journal = opened.session.journal();
        opened
            .transactions
            .edit(Source::Hand, "Edit", change, revision, journal)
            .unwrap();
    };
    let mut opened = ready(&root);
    let track = ChangeSet::default().set_parameter("track", "160 mm");
    edit(track, &mut opened);
    opened.session.autosave(&opened.transactions).unwrap();
    // A project that started empty has no file for one (NF-22).
    assert!(!file.exists());
    edit(
        ChangeSet::default().set_layout(started.clone()),
        &mut opened,
    );
    drop(opened);
    let opened = recover(&root).restore().unwrap();
    assert_eq!(opened.transactions.state().layout(), &started);
    drop(opened);
    let text = fs::read_to_string(&file).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&text).unwrap(),
        json!({ "schema_version": 1, "layout": started })
    );
    let mut opened = ready(&root);
    assert_eq!(opened.transactions.state().layout(), &started);
    // Gone by an undo, it leaves an empty file and not the old one.
    let none = ChangeSet::default().set_layout(acw_core::Layout::default());
    edit(none, &mut opened);
    opened.session.autosave(&opened.transactions).unwrap();
    drop(opened);
    let opened = ready(&root);
    assert!(opened.transactions.state().layout().is_empty());
}

/// F-212: the user's decisions are kept with the project, also through a
/// crash.
#[test]
fn the_decisions_are_saved_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let file = root.join(layout::DECISIONS);
    let list: Vec<acw_core::Decision> = serde_json::from_value(json!([
        { "decision": "Always M3 in heat inserts", "why": "One key for all",
          "made": "2026-12-26T10:00:00Z" },
        { "decision": "PLA only", "made": "2026-12-26T11:00:00Z" }
    ]))
    .unwrap();
    let edit = |change: ChangeSet, opened: &mut Opened| {
        let revision = opened.transactions.revision();
        let journal = opened.session.journal();
        opened
            .transactions
            .edit(Source::Hand, "Edit", change, revision, journal)
            .unwrap();
    };
    let mut opened = ready(&root);
    // A project without one has no file (NF-22), as every project from
    // before.
    edit(
        ChangeSet::default().set_parameter("track", "160 mm"),
        &mut opened,
    );
    opened.session.autosave(&opened.transactions).unwrap();
    assert!(!file.exists());
    edit(
        ChangeSet::default().set_decisions(list.clone()),
        &mut opened,
    );
    drop(opened);
    let opened = recover(&root).restore().unwrap();
    assert_eq!(opened.transactions.state().decisions(), list);
    drop(opened);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&fs::read_to_string(&file).unwrap()).unwrap(),
        json!({ "schema_version": 1, "decisions": list })
    );
    let mut opened = ready(&root);
    assert_eq!(opened.transactions.state().decisions(), list);
    // The last one gone leaves an empty file, not the old one.
    edit(ChangeSet::default().set_decisions(Vec::new()), &mut opened);
    opened.session.autosave(&opened.transactions).unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "{\n  \"decisions\": [],\n  \"schema_version\": 1\n}\n"
    );
}

/// F-114: which variant is open is kept with the project, also through a
/// crash, and undo brings back the one before.
#[test]
fn the_variants_are_saved_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let file = root.join(layout::VARIANTS);
    let variants: Variants = serde_json::from_value(json!({
        "open": "short",
        "original": "2026-12-27T17-20-11Z",
        "variants": { "short": { "name": "Short nose", "from": "2026-12-27T17-20-11Z" } }
    }))
    .unwrap();
    let mut opened = ready(&root);
    // No variant, no file: every project from before looks like this.
    opened.session.autosave(&opened.transactions).unwrap();
    assert!(!file.exists());
    let revision = opened.transactions.revision();
    let change = ChangeSet::default().set_variants(variants.clone());
    let journal = opened.session.journal();
    opened
        .transactions
        .edit(Source::Hand, "Variant", change, revision, journal)
        .unwrap();
    drop(opened);
    let opened = recover(&root).restore().unwrap();
    assert_eq!(opened.transactions.state().variants(), &variants);
    drop(opened);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&fs::read_to_string(&file).unwrap()).unwrap(),
        json!({ "schema_version": 1, "variants": variants })
    );
    assert_eq!(ready(&root).transactions.state().variants(), &variants);
}

/// F-511: what lies on which plate is kept with the project, also through a
/// crash, and undo brings back what lay there before.
#[test]
fn the_plates_are_saved_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let file = root.join(layout::PLATES);
    let edit = |plates: Plates, opened: &mut Opened| {
        let revision = opened.transactions.revision();
        let journal = opened.session.journal();
        let change = ChangeSet::default().set_plates(plates);
        opened
            .transactions
            .edit(Source::Hand, "Plates", change, revision, journal)
            .unwrap();
    };
    let plates: Plates = serde_json::from_value(json!([
        { "number": 1, "locked": true, "pieces": [
            { "part": "wheel", "copy": 1, "x_mm": 40.125, "y_mm": 60.0 },
            { "part": "wheel", "copy": 2, "x_mm": 128.0, "y_mm": 60.0, "turn_deg": 90 }
        ] },
        { "number": 2, "pieces": [{ "part": "nose", "copy": 1, "x_mm": 128.0, "y_mm": 128.0 }] }
    ]))
    .unwrap();
    let mut opened = ready(&root);
    // Nothing on a plate, no file: every project from before looks like this.
    opened.session.autosave(&opened.transactions).unwrap();
    assert!(!file.exists());
    edit(plates.clone(), &mut opened);
    drop(opened);
    let opened = recover(&root).restore().unwrap();
    assert_eq!(opened.transactions.state().plates(), &plates);
    drop(opened);
    let text = fs::read_to_string(&file).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&text).unwrap(),
        json!({ "plates": plates, "schema_version": 1 })
    );
    let mut opened = ready(&root);
    assert_eq!(opened.transactions.state().plates(), &plates);
    edit(Plates::default(), &mut opened);
    let revision = opened.transactions.revision();
    let journal = opened.session.journal();
    opened
        .transactions
        .undo(Source::Hand, revision, journal)
        .unwrap();
    assert_eq!(opened.transactions.state().plates(), &plates);
    let revision = opened.transactions.revision();
    let journal = opened.session.journal();
    opened
        .transactions
        .redo(Source::Hand, revision, journal)
        .unwrap();
    opened.session.autosave(&opened.transactions).unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "{\n  \"plates\": [],\n  \"schema_version\": 1\n}\n"
    );
}

/// F-409: the prices are kept with the project, also through a crash.
#[test]
fn the_prices_are_saved_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let file = root.join(layout::PRICES);
    let edit = |prices: Prices, opened: &mut Opened| {
        let revision = opened.transactions.revision();
        let journal = opened.session.journal();
        let change = ChangeSet::default().set_prices(prices);
        opened
            .transactions
            .edit(Source::Hand, "Price", change, revision, journal)
            .unwrap();
    };
    let prices: Prices = serde_json::from_value(json!({
        "currency": "CHF",
        "items": {
            "bearing.608": { "price": 1.9, "supplier": "Lager, Köln" },
            "screw.M3.8": { "price": 4.35, "pack": 50 }
        }
    }))
    .unwrap();
    let mut opened = ready(&root);
    // No price, no file: every project from before them looks like this.
    opened.session.autosave(&opened.transactions).unwrap();
    assert!(!file.exists());
    edit(prices.clone(), &mut opened);
    drop(opened);
    let opened = recover(&root).restore().unwrap();
    assert_eq!(opened.transactions.state().prices(), &prices);
    drop(opened);
    let text = fs::read_to_string(&file).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&text).unwrap(),
        json!({ "prices": prices, "schema_version": 1 })
    );
    let mut opened = ready(&root);
    assert_eq!(opened.transactions.state().prices(), &prices);
    edit(Prices::default(), &mut opened);
    opened.session.autosave(&opened.transactions).unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "{\n  \"prices\": {},\n  \"schema_version\": 1\n}\n"
    );
}

#[test]
fn a_broken_layout_file_names_the_file_and_the_problem() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    for (file, text, expected) in [
        (
            layout::SKELETON,
            r#"{"elements": {}}"#,
            "schema_version is missing",
        ),
        (
            layout::SKELETON,
            r#"{"schema_version": 2, "elements": {}, "new": 1}"#,
            "written by a newer app",
        ),
        (
            layout::SKELETON,
            r#"{"schema_version": 1, "elements": {"deck": {"kind": "plane", "plane": "XY", "tilt": "1 deg"}}}"#,
            "tilt",
        ),
        (
            layout::SKELETON,
            r#"{"schema_version": 1, "elements": {"Deck": {"kind": "plane", "plane": "XY"}}}"#,
            "skeleton element \"Deck\"",
        ),
        (
            layout::INTERFACES,
            r#"{"schema_version": 1, "interfaces": {"mount": {"on": {"skeleton": "deck"}}}}"#,
            "interface \"mount\": it needs holes, an outline or both",
        ),
        (
            layout::INTERFACES,
            r#"{"schema_version": 1, "interfaces": {"mount": {"on": {"skeleton": "deck"}, "hole": []}}}"#,
            "hole",
        ),
        (
            layout::ASSEMBLY,
            r#"{"schema_version": 1, "placements": {"4": {"part": "a", "on": {"skeleton": "b"}}}}"#,
            "placement \"4\"",
        ),
        (
            layout::ASSEMBLY,
            r#"{"schema_version": 1, "placements": {"a": {"part": "a"}}}"#,
            "missing field `on`",
        ),
        (
            layout::ASSEMBLY,
            r#"{"schema_version": 1, "placements": {}, "clearance_mm": 0}"#,
            "above 0 mm",
        ),
        (
            layout::ASSEMBLY,
            r#"{"schema_version": 1, "placements": {}, "joints": {"a": {"kind": "ball", "moves": "b"}}}"#,
            "moving joint \"a\": it needs at",
        ),
        (
            layout::ASSEMBLY,
            r#"{"schema_version": 1, "placements": {}, "joints": {"a": {"kind": "screw", "moves": "b"}}}"#,
            "unknown variant `screw`",
        ),
        (
            layout::COMPONENTS,
            r#"{"components": {}}"#,
            "schema_version is missing",
        ),
        (
            layout::COMPONENTS,
            r#"{"schema_version": 1, "components": {"ESC 60A": {}}}"#,
            "component \"ESC 60A\"",
        ),
        (
            layout::COMPONENTS,
            r#"{"schema_version": 1, "components": {"esc": 3}}"#,
            "component \"esc\"",
        ),
        (
            layout::COMPONENTS,
            r#"{"schema_version": 1, "components": {}, "from": "a shop"}"#,
            "from",
        ),
        (
            layout::REFERENCES_LOCK,
            r#"{"schema_version": 2, "files": {}}"#,
            "written by a newer app",
        ),
        (
            layout::REFERENCES_LOCK,
            r#"{"schema_version": 1, "files": {"../../x.step": {"name": "x.step", "bytes": 9}}}"#,
            "named by its SHA-256",
        ),
        (
            layout::BLUEPRINTS,
            r#"{"schema_version": 1, "blueprints": {"side": {"file": "x.png", "plane": "XZ",
                "from_px": [0, 0], "to_px": [900, 0], "apart_mm": 3600, "opacity_pct": 100}}}"#,
            "blueprint \"side\"",
        ),
        (layout::PLAN, r#"{"plan": {}}"#, "schema_version is missing"),
        (
            layout::PLAN,
            r#"{"schema_version": 1, "plan": {"items": [{"id": "a", "status": "printed"}]}}"#,
            "status",
        ),
        (
            layout::PLAN,
            r#"{"schema_version": 1, "plan": {"items": [{"id": "a", "needs": ["b"]}]}}"#,
            "\"b\", which is not in the plan",
        ),
        (
            layout::DECISIONS,
            r#"{"decisions": []}"#,
            "schema_version is missing",
        ),
        (
            layout::DECISIONS,
            r#"{"schema_version": 1, "decisions": [{"decision": "M3", "by": "you"}]}"#,
            "by",
        ),
        (
            layout::DECISIONS,
            r#"{"schema_version": 1, "decisions": [{"decision": "M3"}, {"decision": "m3"}]}"#,
            "decisions 1 and 2 say the same",
        ),
        (
            layout::PRICES,
            r#"{"prices": {}}"#,
            "schema_version is missing",
        ),
        (
            layout::PRICES,
            r#"{"schema_version": 1, "prices": {"items": {"nut.M3": {"price": 1, "shop": "x"}}}}"#,
            "shop",
        ),
        (
            layout::PRICES,
            r#"{"schema_version": 1, "prices": {"items": {"nut.M3": {"price": -1}}}}"#,
            "\"nut.M3\": a price is from 0",
        ),
        (
            layout::PLATES,
            r#"{"schema_version": 1, "plates": [{"number": 1, "pieces": [], "name": "x"}]}"#,
            "name",
        ),
        (
            layout::PLATES,
            r#"{"schema_version": 1, "plates": [{"number": 1, "pieces": []}]}"#,
            "plate 1 is empty",
        ),
        (
            layout::VARIANTS,
            r#"{"schema_version": 1, "variants": {}, "by": "you"}"#,
            "by",
        ),
        (
            layout::VARIANTS,
            r#"{"schema_version": 1, "variants": {"open": "short"}}"#,
            "the open variant \"short\" is not there",
        ),
    ] {
        fs::write(root.join(file), text).unwrap();
        let err = match Session::open(&root) {
            Ok(_) => panic!("{text}"),
            Err(err) => err.to_string(),
        };
        assert!(err.contains(file), "{err}");
        assert!(err.contains(expected), "{text}: {err}");
        fs::remove_file(root.join(file)).unwrap();
    }
}

/// A prints.jsonl that someone edited into a record the core cannot keep is
/// refused with the line, not read in part.
#[test]
fn a_broken_print_record_is_refused_with_its_line() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let good = serde_json::to_string(&json!({
        "schema_version": 1, "id": 1, "part": "lid",
        "version": "0123456789abcdef".repeat(4), "target": "p1s_pla",
        "pinned": {}, "result": "ok", "at": "2026-12-22T15:00:00Z"
    }))
    .unwrap();
    let second = good.replace(r#""id":1"#, r#""id":2"#);
    let cases = [
        (
            second.replace(r#""result":"ok""#, r#""result":"fine""#),
            "line 3",
        ),
        (second.replace("0123456789abcdef", "0123"), "version"),
        (good.clone(), "line 3: a second print record 1"),
        (
            second.replace(r#""schema_version":1"#, r#""schema_version":9"#),
            "line 3: schema version 9 is not 1",
        ),
        // A newer app's line is named as such, even with values this app
        // does not know.
        (
            second
                .replace(r#""schema_version":1"#, r#""schema_version":2"#)
                .replace(r#""result":"ok""#, r#""result":"partial""#),
            "line 3: schema version 2 is not 1",
        ),
        // A field the record does not have is refused, not dropped.
        (
            second.replace(r#""result":"ok""#, r#""result":"ok","notes":"warped""#),
            "unknown field `notes`",
        ),
        (
            second.replace(r#""id":2"#, r#""id":0"#),
            "line 3: id is missing",
        ),
        (
            second.replace(r#""id":2"#, r#""id":"2""#),
            "line 3: id is missing",
        ),
        ("[1, 2]".to_string(), "line 3"),
    ];
    for (line, expected) in cases {
        fs::write(root.join("prints.jsonl"), format!("{good}\n\n{line}\n")).unwrap();
        let project = Project::open(&root).unwrap();
        let err = load_state(&project).unwrap_err().to_string();
        assert!(err.contains("prints.jsonl"), "{err}");
        assert!(err.contains(expected), "{expected}: {err}");
    }
    fs::write(root.join("prints.jsonl"), format!("{good}\n")).unwrap();
    let project = Project::open(&root).unwrap();
    assert_eq!(load_state(&project).unwrap().prints().count(), 1);
}

//! ACW-32 (F-115, NF-08, NF-10): autosave and crash recovery through the
//! journal, and the project lock.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use acw_core::{Author, ChangeSet, Intent, Source, Transactions};
use acw_store::session::{AUTOSAVE_EVERY, load_state};
use acw_store::{AutosaveClock, Error, Project, Session};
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

#[test]
fn autosave_writes_the_files_and_empties_the_journal() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let opened = Session::open(&root).unwrap();
    assert!(opened.pending.is_empty());
    let (mut session, mut tx) = (opened.session, opened.transactions);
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
    // The files hold the state.
    let params = fs::read_to_string(root.join("params.toml")).unwrap();
    assert!(params.contains("base_t = \"7 mm\""), "{params}");
    assert!(root.join("parts/motor_mount.feat.json").is_file());
    let intents = fs::read_to_string(root.join("intent.jsonl")).unwrap();
    assert!(intents.contains("\"id\":\"i1\""), "{intents}");
    let state = tx.state().clone();
    drop(session);

    // A clean reopen: the same state, nothing pending, the same revision.
    let opened = Session::open(&root).unwrap();
    assert!(opened.pending.is_empty());
    assert_eq!(opened.transactions.state(), &state);
    assert_eq!(opened.transactions.revision(), 2);
}

/// NF-08: after an app crash, the next start offers the edits the files do
/// not hold, and restoring them gives the state back.
#[test]
fn a_crash_loses_no_edit() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let opened = Session::open(&root).unwrap();
    let (mut session, mut tx) = (opened.session, opened.transactions);
    edit_without_saving(&mut session, &mut tx);
    let rev = tx.revision();
    tx.undo(Source::Hand, rev, session.journal()).unwrap();
    let state = tx.state().clone();
    // The app dies: no autosave, the session simply goes.
    drop(session);

    let opened = Session::open(&root).unwrap();
    assert_eq!(opened.pending.len(), 3);
    assert_ne!(opened.transactions.state(), &state);
    let (mut session, mut tx) = (opened.session, opened.transactions);
    session.restore(&mut tx, &opened.pending).unwrap();
    assert_eq!(tx.state(), &state);
    assert_eq!(tx.revision(), 3);
    assert!(!session.unsaved(&tx));
    assert_eq!(fs::read_to_string(journal_path(&root)).unwrap(), "");
    drop(session);
    // Restored means saved: the next start finds it in the files.
    let opened = Session::open(&root).unwrap();
    assert!(opened.pending.is_empty());
    assert_eq!(opened.transactions.state(), &state);
}

#[test]
fn discard_keeps_the_saved_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let opened = Session::open(&root).unwrap();
    let (mut session, mut tx) = (opened.session, opened.transactions);
    let saved = tx.state().clone();
    edit_without_saving(&mut session, &mut tx);
    drop(session);

    let opened = Session::open(&root).unwrap();
    let mut session = opened.session;
    session.discard().unwrap();
    assert_eq!(opened.transactions.state(), &saved);
    drop(session);
    assert!(Session::open(&root).unwrap().pending.is_empty());
}

#[test]
fn a_torn_last_line_is_dropped_and_a_broken_one_refused() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let opened = Session::open(&root).unwrap();
    let (mut session, mut tx) = (opened.session, opened.transactions);
    edit_without_saving(&mut session, &mut tx);
    drop(session);
    // The crash hit in the middle of a third append.
    let path = journal_path(&root);
    let mut text = fs::read_to_string(&path).unwrap();
    text.push_str("{\"schema_version\":1,\"revision\":3,\"ki");
    fs::write(&path, &text).unwrap();

    let opened = Session::open(&root).unwrap();
    assert_eq!(opened.pending.len(), 2);
    let cut = fs::read_to_string(&path).unwrap();
    assert!(cut.ends_with('\n') && cut.lines().count() == 2, "{cut}");
    drop(opened);

    // A broken line in the middle is not a torn append: refuse it.
    let mut lines: Vec<&str> = cut.lines().collect();
    lines.insert(0, "{not json}");
    fs::write(&path, lines.join("\n") + "\n").unwrap();
    let err = Session::open(&root).err().unwrap();
    assert!(matches!(err, Error::Json { .. }), "{err:?}");
    assert!(err.to_string().contains("line 1"), "{err}");
}

#[test]
fn entries_the_files_already_hold_are_not_pending() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let opened = Session::open(&root).unwrap();
    let (mut session, mut tx) = (opened.session, opened.transactions);
    edit_without_saving(&mut session, &mut tx);
    let journal = fs::read_to_string(journal_path(&root)).unwrap();
    session.autosave(&tx).unwrap();
    drop(session);
    // A crash between saving the files and emptying the journal.
    fs::write(journal_path(&root), journal).unwrap();
    let opened = Session::open(&root).unwrap();
    assert!(opened.pending.is_empty());
}

#[test]
fn a_second_instance_cannot_open_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let first = Session::open(&root).unwrap();
    let err = Session::open(&root).err().unwrap();
    assert!(matches!(err, Error::Locked { .. }), "{err:?}");
    assert!(err.to_string().contains("open in another window"), "{err}");
    // Closing, or a crash, releases the lock.
    drop(first);
    assert!(Session::open(&root).is_ok());
}

#[test]
fn a_removed_part_loses_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = new_project(&dir);
    let opened = Session::open(&root).unwrap();
    let (mut session, mut tx) = (opened.session, opened.transactions);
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
    let opened = Session::open(&root).unwrap();
    let mut session = opened.session;
    session.autosave(&opened.transactions).unwrap();
    assert_eq!(fs::read(root.join("params.toml")).unwrap(), params);
    assert!(!root.join(".acw/session.json").exists());
}

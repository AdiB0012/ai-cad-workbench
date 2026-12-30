//! ACW-27 (F-105, AC-05): undo and redo for every action; one AI turn is one
//! undo step, and undoing it restores the exact state before the turn.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use acw_core::rebuild::part_version;
use acw_core::transaction::{Kind, NoJournal};
use acw_core::{
    Author, ChangeSet, Error, Intent, Journal, JournalEntry, PrintRecord, PrintResult,
    ProjectState, Source, Transactions,
};
use serde_json::json;

/// Keeps every entry, or refuses them all.
#[derive(Default)]
struct Log {
    entries: Vec<JournalEntry>,
    refuse: bool,
}

impl Journal for Log {
    fn append(&mut self, entries: &[JournalEntry]) -> Result<(), String> {
        if self.refuse {
            return Err("disk full".into());
        }
        self.entries.extend_from_slice(entries);
        Ok(())
    }
}

fn intent(text: &str, author: Author) -> Intent {
    Intent {
        part: Some("motor_mount".into()),
        feature: Some("base".into()),
        text: text.into(),
        author,
        at: "2026-12-17T10:00:00Z".into(),
    }
}

/// The motor mount from the UI mockup: a base 4 mm thick.
fn motor_mount() -> Transactions {
    let mut state = ProjectState::new();
    state
        .apply(
            &ChangeSet::default()
                .set_parameter("base_t", "4 mm")
                .set_parameter("plate_h", "50 mm")
                .set_part(
                    "motor_mount",
                    json!({"features": [{"id": "base", "type": "extrude"}]}),
                )
                .add_intent("i1", intent("Base plate for the motor", Author::User)),
        )
        .unwrap();
    Transactions::new(state, 128)
}

#[test]
fn an_ai_turn_is_one_undo_step_and_undo_restores_everything() {
    let mut tx = motor_mount();
    let mut log = Log::default();
    let before = tx.state().clone();

    // "Make the base 3 mm thicker": three tool calls in one turn.
    tx.begin(Source::AiTurn, 128).unwrap();
    tx.stage(ChangeSet::default().set_parameter("base_t", "7 mm"))
        .unwrap();
    tx.stage(ChangeSet::default().set_parameter("axis_h", "base_t + plate_h / 2"))
        .unwrap();
    tx.stage(ChangeSet::default().add_intent(
        "i2",
        intent("Thicker base so the motor axis clears the gear", Author::Ai),
    ))
    .unwrap();
    // The preview shows the staged state; the committed one is untouched.
    assert_eq!(tx.view().params().source("base_t"), Some("7 mm"));
    assert_eq!(tx.state(), &before);

    let revision = tx.accept("Make the base 3 mm thicker", &mut log).unwrap();
    assert_eq!(revision, Some(129));
    assert_eq!(
        tx.undo_labels().collect::<Vec<_>>(),
        ["Make the base 3 mm thicker"]
    );
    assert_eq!(log.entries.len(), 1);
    let entry = &log.entries[0];
    assert_eq!(
        (entry.kind, entry.source, entry.revision),
        (Kind::Commit, Source::AiTurn, 129)
    );
    assert_eq!(entry.change.parameters.len(), 2);
    assert!(entry.change.intents.contains_key("i2"));

    // Undo restores the exact state before the turn: parameters and intents.
    let after = tx.state().clone();
    assert_eq!(tx.undo(Source::Hand, tx.revision(), &mut log).unwrap(), 130);
    assert_eq!(tx.state(), &before);
    assert!(tx.state().intent("i2").is_none());
    assert_eq!(tx.state().params().source("axis_h"), None);
    // Redo brings the turn back.
    assert_eq!(tx.redo(Source::Hand, tx.revision(), &mut log).unwrap(), 131);
    assert_eq!(tx.state(), &after);
    let kinds: Vec<Kind> = log.entries.iter().map(|e| e.kind).collect();
    assert_eq!(kinds, [Kind::Commit, Kind::Undo, Kind::Redo]);
}

/// F-804: what an undo or a redo brought back is told from an edit that comes
/// to the same values.
#[test]
fn a_state_says_whether_an_undo_or_a_redo_led_to_it() {
    let mut tx = motor_mount();
    let mut log = Log::default();
    let mut thicker = |tx: &mut Transactions| {
        let change = ChangeSet::default().set_parameter("base_t", "7 mm");
        let at = tx.revision();
        tx.edit(Source::Hand, "Thicker", change, at, &mut log)
            .unwrap();
    };
    assert!(!tx.is_replayed());
    thicker(&mut tx);
    assert!(!tx.is_replayed());
    let mut log = Log::default();
    tx.undo(Source::Hand, tx.revision(), &mut log).unwrap();
    assert!(tx.is_replayed());
    tx.redo(Source::Hand, tx.revision(), &mut log).unwrap();
    assert!(tx.is_replayed());
    tx.undo(Source::Hand, tx.revision(), &mut log).unwrap();
    thicker(&mut tx);
    assert!(!tx.is_replayed());
}

#[test]
fn hand_edits_ai_turns_and_recovery_share_one_history() {
    let mut tx = motor_mount();
    let mut log = Log::default();
    tx.edit(
        Source::Hand,
        "Base thickness 4 → 5 mm",
        ChangeSet::default().set_parameter("base_t", "5 mm"),
        128,
        &mut log,
    )
    .unwrap();
    tx.begin(Source::AiTurn, 129).unwrap();
    tx.stage(ChangeSet::default().set_parameter("plate_h", "60 mm"))
        .unwrap();
    tx.accept("Taller plate", &mut log).unwrap();
    tx.edit(
        Source::Recovery,
        "Recovery: smaller fillet",
        ChangeSet::default().set_part("motor_mount", json!({"features": []})),
        130,
        &mut log,
    )
    .unwrap();
    assert_eq!(
        tx.undo_labels().collect::<Vec<_>>(),
        [
            "Recovery: smaller fillet",
            "Taller plate",
            "Base thickness 4 → 5 mm"
        ]
    );
    // Undo all three, newest first.
    for _ in 0..3 {
        tx.undo(Source::Hand, tx.revision(), &mut log).unwrap();
    }
    assert_eq!(tx.state(), motor_mount().state());
    assert!(matches!(
        tx.undo(Source::Hand, tx.revision(), &mut log),
        Err(Error::NothingToUndo)
    ));
    assert_eq!(tx.redo_labels().count(), 3);
}

#[test]
fn a_new_step_clears_redo() {
    let mut tx = motor_mount();
    let mut log = Log::default();
    tx.edit(
        Source::Hand,
        "a",
        ChangeSet::default().set_parameter("a", "1 mm"),
        128,
        &mut log,
    )
    .unwrap();
    tx.undo(Source::Hand, tx.revision(), &mut log).unwrap();
    assert_eq!(tx.redo_labels().count(), 1);
    tx.edit(
        Source::Hand,
        "b",
        ChangeSet::default().set_parameter("b", "2 mm"),
        130,
        &mut log,
    )
    .unwrap();
    assert_eq!(tx.redo_labels().count(), 0);
    assert!(matches!(
        tx.redo(Source::Hand, tx.revision(), &mut log),
        Err(Error::NothingToRedo)
    ));
}

#[test]
fn a_savepoint_steps_back_one_tool_call() {
    let mut tx = motor_mount();
    tx.begin(Source::AiTurn, 128).unwrap();
    tx.stage(ChangeSet::default().set_parameter("base_t", "7 mm"))
        .unwrap();
    let before_fillet = tx.savepoint().unwrap();
    tx.stage(ChangeSet::default().set_part("motor_mount", json!({"features": ["broken"]})))
        .unwrap();
    // Guided recovery steps back over the failed call only (F-214).
    tx.rollback_to(before_fillet).unwrap();
    assert_eq!(tx.view().params().source("base_t"), Some("7 mm"));
    assert_eq!(
        tx.view().part("motor_mount"),
        motor_mount().state().part("motor_mount")
    );
    tx.accept("Thicker base", &mut NoJournal).unwrap();
    assert_eq!(tx.state().params().source("base_t"), Some("7 mm"));
}

#[test]
fn reject_drops_the_workspace() {
    let mut tx = motor_mount();
    let mut log = Log::default();
    tx.begin(Source::McpClient, 128).unwrap();
    tx.stage(ChangeSet::default().remove_part("motor_mount"))
        .unwrap();
    assert!(tx.view().part("motor_mount").is_none());
    tx.reject().unwrap();
    assert_eq!(tx.state(), motor_mount().state());
    assert_eq!((tx.revision(), tx.undo_labels().count()), (128, 0));
    assert!(log.entries.is_empty());
    assert!(matches!(tx.reject(), Err(Error::NoWorkspace)));
    let _ = &mut log;
}

#[test]
fn hand_edits_undo_and_redo_wait_while_a_turn_is_open() {
    let mut tx = motor_mount();
    let mut log = Log::default();
    tx.edit(
        Source::Hand,
        "a",
        ChangeSet::default().set_parameter("a", "1 mm"),
        128,
        &mut log,
    )
    .unwrap();
    tx.begin(Source::AiTurn, 129).unwrap();
    let busy = |e: Error| {
        matches!(
            e,
            Error::Busy {
                source: Source::AiTurn
            }
        )
    };
    assert!(busy(
        tx.edit(Source::Hand, "b", ChangeSet::default(), 129, &mut log)
            .unwrap_err()
    ));
    assert!(busy(
        tx.undo(Source::Hand, tx.revision(), &mut log).unwrap_err()
    ));
    assert!(busy(
        tx.redo(Source::Hand, tx.revision(), &mut log).unwrap_err()
    ));
    assert!(busy(tx.begin(Source::Script, 129).unwrap_err()));
    let err = tx.undo(Source::Hand, tx.revision(), &mut log).unwrap_err();
    assert!(err.to_string().starts_with("an AI turn is open"), "{err}");
}

#[test]
fn a_stale_command_is_refused() {
    let mut tx = motor_mount();
    let mut log = Log::default();
    tx.edit(
        Source::Hand,
        "a",
        ChangeSet::default().set_parameter("a", "1 mm"),
        128,
        &mut log,
    )
    .unwrap();
    let err = tx
        .edit(
            Source::Hand,
            "b",
            ChangeSet::default().set_parameter("b", "1 mm"),
            128,
            &mut log,
        )
        .unwrap_err();
    assert_eq!(
        err,
        Error::Stale {
            based_on: 128,
            current: 129
        }
    );
    assert!(matches!(
        tx.begin(Source::AiTurn, 127),
        Err(Error::Stale { .. })
    ));
}

#[test]
fn nothing_is_applied_when_the_journal_refuses() {
    let mut tx = motor_mount();
    let mut log = Log {
        refuse: true,
        ..Log::default()
    };
    let err = tx
        .edit(
            Source::Hand,
            "a",
            ChangeSet::default().set_parameter("a", "1 mm"),
            128,
            &mut log,
        )
        .unwrap_err();
    assert!(matches!(err, Error::Journal { .. }), "{err:?}");
    assert_eq!(tx.state(), motor_mount().state());
    assert_eq!((tx.revision(), tx.undo_labels().count()), (128, 0));

    // The same for undo: the step stays where it was.
    log.refuse = false;
    tx.edit(
        Source::Hand,
        "a",
        ChangeSet::default().set_parameter("a", "1 mm"),
        128,
        &mut log,
    )
    .unwrap();
    log.refuse = true;
    assert!(matches!(
        tx.undo(Source::Hand, tx.revision(), &mut log),
        Err(Error::Journal { .. })
    ));
    assert_eq!(tx.state().params().source("a"), Some("1 mm"));
    assert_eq!(tx.undo_labels().count(), 1);
}

#[test]
fn a_turn_or_edit_that_changes_nothing_adds_no_step() {
    let mut tx = motor_mount();
    let mut log = Log::default();
    tx.begin(Source::AiTurn, 128).unwrap();
    tx.stage(ChangeSet::default().set_parameter("base_t", "7 mm"))
        .unwrap();
    tx.stage(ChangeSet::default().set_parameter("base_t", "4 mm"))
        .unwrap();
    assert_eq!(tx.accept("Nothing in the end", &mut log).unwrap(), None);
    assert!(!tx.is_staging());
    assert_eq!(
        tx.edit(
            Source::Hand,
            "same",
            ChangeSet::default().set_parameter("base_t", "4 mm"),
            128,
            &mut log
        )
        .unwrap(),
        None
    );
    assert_eq!((tx.revision(), tx.undo_labels().count()), (128, 0));
    assert!(log.entries.is_empty());
}

#[test]
fn a_refused_tool_call_leaves_the_workspace_as_it_was() {
    let mut tx = motor_mount();
    tx.begin(Source::AiTurn, 128).unwrap();
    tx.stage(ChangeSet::default().set_parameter("base_t", "7 mm"))
        .unwrap();
    let err = tx
        .stage(ChangeSet::default().set_parameter("axis_h", "base_t +"))
        .unwrap_err();
    assert!(matches!(err, Error::Parse { .. }));
    assert_eq!(tx.view().params().source("axis_h"), None);
    assert_eq!(tx.view().params().source("base_t"), Some("7 mm"));
}

/// The journal replays to the same state (NF-08, NF-09): its entries, in
/// order, over the start state give the state the session ended with.
#[test]
fn replaying_the_journal_gives_the_same_state() {
    let mut tx = motor_mount();
    let mut log = Log::default();
    tx.edit(
        Source::Hand,
        "a",
        ChangeSet::default().set_parameter("a", "1 mm"),
        128,
        &mut log,
    )
    .unwrap();
    tx.begin(Source::AiTurn, 129).unwrap();
    tx.stage(ChangeSet::default().set_part("bracket", json!({"features": []})))
        .unwrap();
    tx.accept("Bracket", &mut log).unwrap();
    tx.undo(Source::Hand, tx.revision(), &mut log).unwrap();
    tx.edit(
        Source::Hand,
        "b",
        ChangeSet::default().remove_parameter("plate_h"),
        131,
        &mut log,
    )
    .unwrap();

    let mut replayed = motor_mount().state().clone();
    for entry in &log.entries {
        replayed.apply(&entry.change).unwrap();
    }
    assert_eq!(&replayed, tx.state());
    assert_eq!(log.entries.last().unwrap().revision, tx.revision());
    // Entries serialise with sorted keys, the same bytes every time.
    let text = serde_json::to_string(&log.entries).unwrap();
    assert_eq!(text, serde_json::to_string(&log.entries.clone()).unwrap());
}

/// A savepoint whose edits a rollback dropped, or one from another
/// workspace, is refused rather than keeping the wrong edits.
#[test]
fn a_stale_savepoint_is_refused() {
    let mut tx = motor_mount();
    tx.begin(Source::AiTurn, 128).unwrap();
    tx.stage(ChangeSet::default().set_parameter("a", "1 mm"))
        .unwrap();
    let s1 = tx.savepoint().unwrap();
    tx.stage(ChangeSet::default().set_parameter("b", "2 mm"))
        .unwrap();
    let s2 = tx.savepoint().unwrap();
    tx.rollback_to(s1).unwrap();
    tx.stage(ChangeSet::default().set_parameter("c", "3 mm"))
        .unwrap();
    assert_eq!(tx.rollback_to(s2), Err(Error::UnknownSavepoint));
    assert_eq!(tx.view().params().source("c"), Some("3 mm"));
    // s1 still holds: its edits are still there.
    tx.rollback_to(s1).unwrap();
    assert_eq!(tx.view().params().source("c"), None);
    assert_eq!(tx.view().params().source("a"), Some("1 mm"));

    let start = tx.savepoint().unwrap();
    tx.reject().unwrap();
    tx.begin(Source::AiTurn, 128).unwrap();
    assert_eq!(tx.rollback_to(start), Err(Error::UnknownSavepoint));
    let fresh = tx.savepoint().unwrap();
    assert_eq!(tx.rollback_to(fresh), Ok(()));
}

/// Undo and redo name the revision they were based on (AD-16), and the
/// journal records who asked for them.
#[test]
fn undo_and_redo_are_commands_like_any_other() {
    let mut tx = motor_mount();
    let mut log = Log::default();
    tx.begin(Source::AiTurn, 128).unwrap();
    tx.stage(ChangeSet::default().set_parameter("a", "1 mm"))
        .unwrap();
    tx.accept("AI turn", &mut log).unwrap();
    // A client that saw revision 128 cannot undo the turn it did not see.
    assert_eq!(
        tx.undo(Source::McpClient, 128, &mut log),
        Err(Error::Stale {
            based_on: 128,
            current: 129
        })
    );
    tx.undo(Source::Hand, 129, &mut log).unwrap();
    assert_eq!(
        tx.redo(Source::Hand, 129, &mut log),
        Err(Error::Stale {
            based_on: 129,
            current: 130
        })
    );
    tx.redo(Source::Hand, 130, &mut log).unwrap();
    let who: Vec<(Kind, Source)> = log.entries.iter().map(|e| (e.kind, e.source)).collect();
    assert_eq!(
        who,
        [
            (Kind::Commit, Source::AiTurn),
            (Kind::Undo, Source::Hand),
            (Kind::Redo, Source::Hand)
        ]
    );
}

/// A plate whose thickness is the parameter `t`, with a hole and a print of
/// it, all committed.
fn printed_plate(log: &mut Log) -> Transactions {
    let graph = json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"], "aliases": {},
        "features": [
            { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "20 mm" } }] },
            { "type": "extrude", "id": "body", "intent": "i-1", "profile": "outline",
              "distance": "t", "operation": "new" },
        ]
    });
    let mut state = ProjectState::new();
    let change = ChangeSet::default()
        .set_parameter("t", "4 mm")
        .set_parameter("unused", "1 mm")
        .set_part("plate", graph)
        .add_intent("i-1", intent("A plate", Author::User));
    state.apply(&change).unwrap();
    let mut tx = Transactions::new(state, 1);
    let record = PrintRecord {
        part: "plate".into(),
        name: None,
        version: version_of(tx.state()),
        target: "p1s_pla".into(),
        pinned: json!({}),
        result: PrintResult::Ok,
        note: None,
        at: "2026-12-23T10:00:00Z".into(),
        pieces: None,
        drawn_mm: std::collections::BTreeMap::new(),
        fit: None,
        outdated_by: None,
        test_piece: false,
        failure: None,
        answers: None,
    };
    let change = ChangeSet::default().add_print(1, record);
    tx.edit(Source::Hand, "Mark plate as printed", change, 1, log)
        .unwrap();
    tx
}

fn version_of(state: &ProjectState) -> String {
    part_version(state, "plate", &state.params().evaluate())
        .unwrap()
        .unwrap()
}

/// F-905: the reprint list names the edit that made a print outdated. Undo
/// takes the edit and its name back together, and redo brings both.
#[test]
fn a_print_keeps_the_edit_that_took_its_part_away() {
    let mut log = Log::default();
    let mut tx = printed_plate(&mut log);
    let printed = tx.state().clone();
    let cause = |tx: &Transactions| tx.state().print(1).unwrap().outdated_by.clone();
    assert_eq!(cause(&tx), None);

    // An edit elsewhere leaves the part, and so the print, alone.
    let change = ChangeSet::default().set_parameter("unused", "2 mm");
    tx.edit(Source::Hand, "Set unused", change, 2, &mut log)
        .unwrap();
    assert_eq!(cause(&tx), None);

    let change = ChangeSet::default().set_parameter("t", "5 mm");
    tx.edit(Source::Hand, "Set t to 5 mm", change, 3, &mut log)
        .unwrap();
    assert_eq!(cause(&tx).as_deref(), Some("Set t to 5 mm"));
    // The first edit away from the print is the one that counts.
    let change = ChangeSet::default().set_parameter("t", "6 mm");
    tx.edit(Source::Hand, "Set t to 6 mm", change, 4, &mut log)
        .unwrap();
    assert_eq!(cause(&tx).as_deref(), Some("Set t to 5 mm"));

    let outdated = tx.state().clone();
    tx.undo(Source::Hand, 5, &mut log).unwrap();
    assert_eq!(cause(&tx).as_deref(), Some("Set t to 5 mm"));
    tx.undo(Source::Hand, 6, &mut log).unwrap();
    assert_eq!(cause(&tx), None);
    tx.undo(Source::Hand, 7, &mut log).unwrap();
    assert_eq!(tx.state(), &printed);
    for revision in 8..11 {
        tx.redo(Source::Hand, revision, &mut log).unwrap();
    }
    assert_eq!(tx.state(), &outdated);

    // The journal alone gives the same state back (NF-08).
    let mut replayed = printed_plate(&mut Log::default()).state().clone();
    for entry in &log.entries[1..] {
        replayed.apply(&entry.change).unwrap();
    }
    assert_eq!(&replayed, tx.state());

    // An edit back to the printed size makes the print current again.
    let change = ChangeSet::default().set_parameter("t", "4 mm");
    tx.edit(Source::Hand, "Set t to 4 mm", change, 11, &mut log)
        .unwrap();
    assert_eq!(cause(&tx), None);
}

/// A build of the assistant is one step with one name, and what ran before
/// the app kept causes, or no edit did, has none.
#[test]
fn a_build_names_the_cause_and_an_unknown_one_stays_unknown() {
    let mut log = Log::default();
    let mut tx = printed_plate(&mut log);
    tx.begin(Source::AiTurn, 2).unwrap();
    for t in ["5 mm", "7 mm"] {
        tx.stage(ChangeSet::default().set_parameter("t", t))
            .unwrap();
    }
    // A preview changes no record: nothing is committed yet.
    assert_eq!(tx.view().print(1).unwrap().outdated_by, None);
    tx.accept("Make the plate thicker", &mut log).unwrap();
    let record = tx.state().print(1).unwrap().clone();
    assert_eq!(
        record.outdated_by.as_deref(),
        Some("Make the plate thicker")
    );

    // A record of a version the part did not have before the edit.
    let older = PrintRecord {
        version: "0".repeat(64),
        outdated_by: None,
        test_piece: false,
        failure: None,
        answers: None,
        ..record
    };
    let change = ChangeSet::default().add_print(2, older);
    tx.edit(Source::Hand, "Add an old print", change, 3, &mut log)
        .unwrap();
    let change = ChangeSet::default().set_parameter("t", "8 mm");
    tx.edit(Source::Hand, "Set t to 8 mm", change, 4, &mut log)
        .unwrap();
    assert_eq!(tx.state().print(2).unwrap().outdated_by, None);

    // A part that is deleted has no version either.
    let mut tx = printed_plate(&mut log);
    let change = ChangeSet::default().remove_part("plate");
    tx.edit(Source::Hand, "Delete plate", change, 2, &mut log)
        .unwrap();
    let cause = tx.state().print(1).unwrap().outdated_by.as_deref();
    assert_eq!(cause, Some("Delete plate"));
}

/// F-215: a run is accepted stage by stage, and what the user leaves out is
/// gone with the workspace.
#[test]
fn some_steps_of_a_workspace_are_kept_each_as_an_undo_step() {
    let mut tx = motor_mount();
    let mut log = Log::default();
    let before = tx.state().clone();
    tx.begin(Source::AiTurn, 128).unwrap();
    let marks: Vec<ProjectState> = [("axle_d", "5 mm"), ("lid_t", "2 mm"), ("rib_h", "9 mm")]
        .into_iter()
        .map(|(name, value)| {
            let mark = tx.savepoint().unwrap();
            tx.stage(ChangeSet::default().set_parameter(name, value))
                .unwrap();
            tx.staged_at(mark).unwrap()
        })
        .collect();
    let end = tx.view().clone();
    let step = |label: &str, from: &ProjectState, to: &ProjectState| (label.into(), from.diff(to));
    let kept = [
        step("Axle", &marks[0], &marks[1]),
        // It came to nothing.
        step("Nothing", &marks[1], &marks[1]),
        step("Rib", &marks[2], &end),
    ];

    // Nothing is kept when the journal takes nothing.
    log.refuse = true;
    let refused = tx.accept_steps(&kept, &mut log).unwrap_err();
    assert!(matches!(refused, Error::Journal { .. }), "{refused:?}");
    assert_eq!((tx.state(), tx.revision()), (&before, 128));
    assert_eq!(tx.view(), &end);

    log.refuse = false;
    let revisions = tx.accept_steps(&kept, &mut log).unwrap();
    assert_eq!(revisions, [Some(129), None, Some(130)]);
    assert!(!tx.is_staging());
    assert_eq!(tx.undo_labels().collect::<Vec<_>>(), ["Rib", "Axle"]);
    let written: Vec<(u64, &str)> = log
        .entries
        .iter()
        .map(|entry| (entry.revision, entry.label.as_str()))
        .collect();
    assert_eq!(written, [(129, "Axle"), (130, "Rib")]);
    let params = tx.state().params();
    assert_eq!(params.source("axle_d"), Some("5 mm"));
    assert_eq!(params.source("lid_t"), None);
    assert_eq!(params.source("rib_h"), Some("9 mm"));

    // One undo takes back one of them, and two all.
    tx.undo(Source::Hand, 130, &mut log).unwrap();
    assert_eq!(tx.state().params().source("axle_d"), Some("5 mm"));
    assert_eq!(tx.state().params().source("rib_h"), None);
    tx.undo(Source::Hand, 131, &mut log).unwrap();
    assert_eq!(tx.state(), &before);
}

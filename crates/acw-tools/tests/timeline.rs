//! ACW-135 (F-213, AC-05): the timeline tells what every session of a
//! project did, read back from the logs the sessions wrote.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use std::path::Path;

use acw_core::prints::{PrintRecord, PrintResult};
use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, ProjectState, Source, Transactions};
use acw_tools::log::{to_line, to_line_from};
use acw_tools::spec::Effect;
use acw_tools::timeline::{Entry, KeptVersion, Page, PlatePrint, Reach, Touched, What};
use acw_tools::{
    ActionLog, Actor, CommandPath, Context, CoreExecutor, Event, FileActionLog, Past, Phase,
    Registry, Request, Sinks, Timeline, Unchecked,
};
use serde_json::{Value, json};

fn at(n: u32) -> String {
    format!("2026-12-17T10:{:02}:{:02}Z", n / 60, n % 60)
}

/// A session of a project with one plate, whose events go to its log and to
/// the timeline of the open project.
struct Session {
    path: CommandPath,
    log: Log,
}

struct Log {
    file: FileActionLog,
    timeline: Timeline,
    /// The conversation the assistant's turns come from.
    chat: Option<&'static str>,
}

impl ActionLog for Log {
    fn record(&mut self, event: &Event) {
        let ends = matches!(event, Event::Accept { .. } | Event::Reject { .. });
        let line = to_line_from(event, self.chat.filter(|_| ends));
        self.file.write(&line);
        self.timeline.line(&line);
    }
}

impl Session {
    fn start(project: &Path, name: &str, revision: u64) -> Self {
        let mut state = ProjectState::new();
        let extrude = |id: &str, by: &str| json!({ "id": id, "type": "extrude", "distance": by });
        let plate = json!({ "features": [extrude("base", "base_t"), extrude("rib", "rib_h")] });
        state
            .apply(
                &ChangeSet::default()
                    .set_parameter("base_t", "4 mm")
                    .set_parameter("rib_h", "9 mm")
                    .set_part("plate", plate),
            )
            .unwrap();
        Self {
            path: CommandPath::new(
                Registry::new(),
                Box::new(CoreExecutor),
                Box::new(Unchecked),
                Transactions::new(state, revision),
            ),
            log: Log {
                file: FileActionLog::create(project, name),
                timeline: Timeline::new(revision << 8),
                chat: None,
            },
        }
    }

    fn revision(&self) -> u64 {
        self.path.transactions().revision()
    }

    fn hand(&mut self, tool: &str, input: Value, label: &str, n: u32) -> bool {
        let (revision, at) = (self.revision(), at(n));
        let request = Request {
            tool,
            input: &input,
            confirmation: None,
            at: &at,
        };
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut self.log,
        };
        self.path.hand(request, label, revision, &mut sinks).ok
    }

    fn set(&mut self, name: &str, value: &str, n: u32) -> bool {
        let input = json!({ "name": name, "value": value });
        self.hand("set_parameter", input, &format!("{name} = {value}"), n)
    }

    /// An assistant's turn with one call for each input, which stays open.
    fn turn(&mut self, calls: &[(&str, Value)], n: u32) {
        let agent = Context::agent(Phase::Act);
        let (revision, at) = (self.revision(), at(n));
        self.path
            .begin(&agent, revision, &at, &mut self.log)
            .unwrap();
        for (tool, input) in calls {
            let request = Request {
                tool,
                input,
                confirmation: None,
                at: &at,
            };
            self.path.call(&agent, request, &mut self.log);
        }
    }

    fn step_back(&mut self, n: u32) {
        let agent = Context::agent(Phase::Act);
        self.path.step_back(&agent, &at(n), &mut self.log).unwrap();
    }

    fn accept(&mut self, label: &str, n: u32) {
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut self.log,
        };
        self.path
            .accept(&Context::user(), label, &at(n), &mut sinks)
            .unwrap();
    }

    fn undo(&mut self, n: u32) {
        let revision = self.revision();
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut self.log,
        };
        self.path
            .undo(Actor::User, revision, &at(n), &mut sinks)
            .unwrap();
    }

    fn redo(&mut self, n: u32) {
        let revision = self.revision();
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut self.log,
        };
        self.path
            .redo(Actor::User, revision, &at(n), &mut sinks)
            .unwrap();
    }

    fn page(&self) -> Page {
        self.log.timeline.page(None)
    }
}

fn set(name: &str, value: &str) -> (&'static str, Value) {
    ("set_parameter", json!({ "name": name, "value": value }))
}

fn labels(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.label.as_str()).collect()
}

fn part(name: &str, features: &[&str]) -> Touched {
    Touched {
        part: name.into(),
        features: features.iter().map(ToString::to_string).collect(),
    }
}

/// What the log in `project` tells after a restart.
fn after_restart(project: &Path, prints: &[PrintRecord]) -> Page {
    let open = FileActionLog::create(project, "2026-12-18T10:00:00Z");
    let mut timeline = Timeline::new(1 << 40);
    assert!(timeline.page(None).reading);
    timeline.add_past(Past::read(project, open.path(), prints, Vec::new()));
    timeline.page(None)
}

#[test]
fn a_step_is_one_entry_and_undo_marks_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::start(dir.path(), "2026-12-17T10:00:00Z", 7);
    assert!(session.set("base_t", "5 mm", 1));
    // Refused, so nothing changed.
    assert!(!session.set("no name", "1 mm", 2));
    session.log.chat = Some("2026-12-17T10-00-03Z");
    session.turn(&[set("base_t", "7 mm"), set("rib_h", "12 mm")], 3);
    session.step_back(4);
    session.accept("Thicker base", 5);
    // A turn the user rejected is no step.
    session.turn(&[set("base_t", "1 mm")], 6);
    session
        .path
        .reject(&Context::user(), &at(7), &mut session.log)
        .unwrap();

    let page = session.page();
    assert_eq!(labels(&page.entries), ["base_t = 5 mm", "Thicker base"]);
    let [first, build] = page.entries.as_slice() else {
        panic!("{page:?}")
    };
    assert_eq!((first.by, build.by), (Source::Hand, Source::AiTurn));
    assert_eq!(first.at, at(1));
    assert_eq!(first.what, What::Change);
    assert_eq!(first.parameters, ["base_t"]);
    // The base is as thick as the parameter says.
    assert_eq!(first.parts, [part("plate", &["base"])]);
    assert_eq!(first.chat, None);
    // The call that was stepped back over is not in it.
    assert_eq!(build.parameters, ["base_t"]);
    assert_eq!(build.chat.as_deref(), Some("2026-12-17T10-00-03Z"));
    assert_eq!(first.step, Some(Reach::Undo));

    session.undo(8);
    session.undo(9);
    let timeline = &session.log.timeline;
    let entries = timeline.page(None).entries;
    assert_eq!(entries[0].undone.as_deref(), Some(at(9).as_str()));
    assert_eq!(entries[1].undone.as_deref(), Some(at(8).as_str()));
    assert_eq!(entries[1].step, Some(Reach::Redo));
    assert_eq!(timeline.redos_to(entries[1].id), Some(2));
    assert_eq!(timeline.redos_to(entries[0].id), Some(1));
    assert_eq!(timeline.undos_to(entries[0].id), None);

    session.redo(10);
    let stamp = session.log.timeline.stamp();
    let entries = session.page().entries;
    assert_eq!(
        (entries[0].step, &entries[0].undone),
        (Some(Reach::Undo), &None)
    );
    // A new step lets go of what redo could make again: it stays undone.
    assert!(session.set("rib_h", "8 mm", 11));
    let page = session.log.timeline.page(Some(stamp));
    assert!(!page.whole);
    assert_eq!(labels(&page.entries), ["Thicker base", "rib_h = 8 mm"]);
    assert_eq!(page.entries[0].step, None);
    assert_eq!(page.entries[0].undone.as_deref(), Some(at(8).as_str()));
    let timeline = &session.log.timeline;
    assert_eq!(timeline.undos_to(page.entries[1].id), Some(1));
    assert_eq!(timeline.undos_to(entries[0].id), Some(2));
    assert_eq!(timeline.undos_to(3), None);
    // Nothing new, and a stamp of another project's timeline.
    assert_eq!(timeline.page(Some(page.stamp)).entries, []);
    assert!(timeline.page(Some(12)).whole);
}

#[test]
fn after_a_restart_every_session_is_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut first = Session::start(dir.path(), "2026-12-17T10:00:00Z", 0);
    assert!(first.set("base_t", "5 mm", 1));
    assert!(first.set("base_t", "6 mm", 2));
    first.undo(3);
    // Another session of the same second, and ten of them sort by number.
    for n in 2..12 {
        let mut next = Session::start(dir.path(), "2026-12-17T10:00:00Z", u64::from(n));
        assert!(next.set("rib_h", &format!("{n}.5 mm"), n + 2));
    }
    // What only read writes no entry, and what is no log is not read.
    std::fs::create_dir_all(dir.path().join("logs/agent/chats")).unwrap();
    std::fs::write(dir.path().join("logs/agent/notes.txt"), "no").unwrap();

    let page = after_restart(dir.path(), &[]);
    assert!(page.whole && !page.reading);
    assert_eq!(page.broken, 0);
    let expected: Vec<String> = ["base_t = 5 mm", "base_t = 6 mm"]
        .map(String::from)
        .into_iter()
        .chain((2..12).map(|n| format!("rib_h = {n}.5 mm")))
        .collect();
    assert_eq!(labels(&page.entries), expected);
    // Undo reaches none of them, and what was undone stays so.
    assert!(page.entries.iter().all(|entry| entry.step.is_none()));
    assert_eq!(page.entries[0].undone, None);
    assert_eq!(page.entries[1].undone.as_deref(), Some(at(3).as_str()));
    let ids: Vec<u64> = page.entries.iter().map(|entry| entry.id).collect();
    assert!(ids.is_sorted());
}

#[test]
fn the_open_session_goes_on_while_the_past_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let mut past = Session::start(dir.path(), "2026-12-17T10:00:00Z", 0);
    assert!(past.set("base_t", "5 mm", 1));
    let mut open = Session::start(dir.path(), "2026-12-17T11:00:00Z", 1);
    assert!(open.set("base_t", "6 mm", 2));
    let before = open.page();
    assert!(before.reading);
    let read = Past::read(dir.path(), open.log.file.path(), &[], Vec::new());
    open.log.timeline.add_past(read);
    let page = open.log.timeline.page(Some(before.stamp));
    assert!(!page.whole && !page.reading);
    assert_eq!(labels(&page.entries), ["base_t = 5 mm"]);
    // It stands before what the window has.
    assert!(page.entries[0].id < before.entries[0].id);
    assert_eq!(
        open.log.timeline.undos_to(before.entries[0].id),
        Some(1),
        "undo still finds its step"
    );
}

#[test]
fn what_a_crash_took_is_marked_as_lost() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::start(dir.path(), "2026-12-17T10:00:00Z", 10);
    assert!(session.set("base_t", "5 mm", 1));
    assert!(session.set("base_t", "6 mm", 2));
    session.undo(3);
    // The files hold revision 12; the undo and the next edit are lost.
    assert!(session.set("rib_h", "8 mm", 4));

    let mut open = Session::start(dir.path(), "2026-12-17T11:00:00Z", 14);
    open.log.record(&Event::Dropped {
        at: at(5),
        after: 12,
    });
    assert!(open.set("rib_h", "7 mm", 6));
    let read = Past::read(dir.path(), open.log.file.path(), &[], Vec::new());
    open.log.timeline.add_past(read);
    let kept = |entries: &[Entry]| {
        let told = entries.iter();
        told.map(|e| (e.label.clone(), e.lost, e.undone.is_some()))
            .collect::<Vec<_>>()
    };
    let expected = [
        ("base_t = 5 mm".to_string(), false, false),
        ("base_t = 6 mm".to_string(), false, false),
        ("rib_h = 8 mm".to_string(), true, false),
        ("rib_h = 7 mm".to_string(), false, false),
    ];
    assert_eq!(kept(&open.page().entries), expected);
    // And so it stays at the next start.
    assert_eq!(kept(&after_restart(dir.path(), &[]).entries), expected);
}

fn edit(tool: &str, input: Value, result: Value, revision: Option<u64>, n: u32) -> Event {
    Event::Edit {
        at: at(n),
        tool: format!("{tool}@1"),
        label: format!("{tool} {n}"),
        input,
        confirmed: false,
        based_on: 0,
        result,
        revision,
    }
}

fn read(events: &[Event]) -> Vec<Entry> {
    let mut timeline = Timeline::new(0);
    for event in events {
        timeline.line(&to_line(event));
    }
    timeline.page(None).entries
}

#[test]
fn an_entry_names_what_the_step_changed() {
    let ok = |change: Value, measure: Value, affected: &[&str]| json!({ "ok": true, "change": change, "measure": measure, "warnings": [], "affected": affected, "error": null });
    let about = |part: &str, feature: &str| json!({ "part": part, "feature": feature, "text": "Why", "author": "user", "at": at(1) });
    let entries = read(&[
        edit(
            "add_fillet",
            json!({ "part": "mount", "id": "rim" }),
            ok(
                json!({ "parts": { "mount": { "features": [] } }, "intents": { "i1": about("mount", "rim") } }),
                json!({}),
                &["mount"],
            ),
            Some(1),
            1,
        ),
        // A joint makes features in both parts.
        edit(
            "add_joint",
            json!({ "a": { "part": "front" }, "b": { "part": "rear" }, "id": "seam" }),
            ok(
                json!({ "parts": { "front": {}, "rear": {} } }),
                json!({ "added": [
                    { "part": "front", "features": ["seam_lugs", "seam_holes"] },
                    { "part": "rear", "features": ["seam_inserts"] },
                ] }),
                &["front", "rear"],
            ),
            Some(2),
            2,
        ),
        edit(
            "report_fit",
            json!({ "record": 1, "fits": [{ "feature": "bore", "fit": "too_tight" }] }),
            ok(json!({ "prints": {} }), json!({}), &["mount"]),
            Some(3),
            3,
        ),
        // A place moves a part that stays as it is.
        edit(
            "set_skeleton",
            json!({ "name": "front_axle" }),
            json!({ "ok": true, "change": { "skeleton": {} }, "affected": [],
                    "moves": [{ "place": "wheel_fl", "part": "wheel" }] }),
            Some(4),
            4,
        ),
        // A parameter changes the features it is a size of.
        edit(
            "set_parameter",
            json!({ "name": "rim_r", "value": "2 mm" }),
            ok(
                json!({ "parameters": { "rim_r": "2 mm" } }),
                json!({ "used_by": ["mount/rim", "lid/rim"] }),
                &["mount", "lid"],
            ),
            Some(5),
            5,
        ),
        // One that changed nothing.
        edit(
            "set_target",
            json!({}),
            ok(Value::Null, json!({}), &[]),
            None,
            6,
        ),
    ]);
    let parts: Vec<&[Touched]> = entries.iter().map(|e| e.parts.as_slice()).collect();
    assert_eq!(
        parts,
        [
            &[part("mount", &["rim"])][..],
            &[
                part("front", &["seam_lugs", "seam_holes"]),
                part("rear", &["seam_inserts"])
            ],
            &[part("mount", &["bore"])],
            &[part("wheel", &[])],
            &[part("mount", &["rim"]), part("lid", &["rim"])],
        ]
    );
    assert_eq!(entries[4].parameters, ["rim_r"]);
}

#[test]
fn a_part_a_build_made_counts_as_a_whole() {
    let call = |tool: &str, input: Value, n: u32| Event::Call {
        at: at(n),
        actor: Actor::Agent,
        phase: Some(Phase::Act),
        read_outside_text: false,
        tool: format!("{tool}@1"),
        input: input.clone(),
        confirmed: false,
        result: json!({ "ok": true, "change": {}, "affected": [input["part"]] }),
    };
    let entries = read(&[
        Event::Begin {
            at: at(1),
            source: Source::AiTurn,
            based_on: 0,
            read_outside_text: false,
        },
        call("create_part", json!({ "part": "lid" }), 2),
        call("add_extrude", json!({ "part": "lid", "id": "top" }), 3),
        call("add_hole", json!({ "part": "mount", "id": "bore" }), 4),
        call(
            "add_ready_part",
            json!({ "ready_part": "wheel", "part": "front" }),
            4,
        ),
        call("add_hole", json!({ "part": "front", "id": "valve" }), 4),
        Event::Accept {
            at: at(5),
            by: Actor::User,
            label: "A lid".into(),
            revision: Some(1),
        },
    ]);
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].at,
        at(5),
        "a build counts from when it was accepted"
    );
    assert_eq!(
        entries[0].parts,
        [
            part("lid", &[]),
            part("mount", &["bore"]),
            part("front", &[])
        ]
    );
}

#[test]
fn prints_and_exports_stand_at_their_time() {
    let print = |result: &str, note: Option<&str>, n: u32| {
        let mut input = json!({ "part": "mount", "result": result });
        if let Some(note) = note {
            input["note"] = note.into();
        }
        let answer = json!({ "ok": true, "change": { "prints": {} }, "affected": ["mount"],
                             "measure": { "version": "1a2b3c4d" } });
        edit("record_print", input, answer, Some(u64::from(n)), n)
    };
    let written = json!({ "ok": true, "change": null, "affected": ["mount"],
                          "measure": { "file": "exports/mount.step" } });
    let agent = Event::Call {
        at: at(3),
        actor: Actor::Agent,
        phase: Some(Phase::Act),
        read_outside_text: false,
        tool: "export@1".into(),
        input: json!({ "part": "mount", "format": "step" }),
        confirmed: true,
        result: written.clone(),
    };
    let begin = Event::Begin {
        at: at(2),
        source: Source::AiTurn,
        based_on: 1,
        read_outside_text: false,
    };
    let reject = Event::Reject {
        at: at(4),
        by: Actor::Agent,
    };
    let mut timeline = Timeline::new(0);
    for line in [
        to_line(&print("failed", Some("Came off the plate"), 1)),
        to_line(&begin),
        to_line(&agent),
        to_line_from(&reject, Some("talk")),
        to_line(&edit(
            "set_feature",
            json!({ "part": "mount", "id": "base" }),
            json!({ "ok": true, "change": {}, "affected": ["mount"] }),
            Some(5),
            5,
        )),
        to_line(&print("ok", None, 6)),
    ] {
        timeline.line(&line);
    }
    let entries = timeline.page(None).entries;
    let what: Vec<&What> = entries.iter().map(|e| &e.what).collect();
    let printed = |result, note: Option<&str>| What::Print {
        result,
        note: note.map(str::to_owned),
        version: "1a2b3c4d".into(),
        pieces: None,
    };
    assert_eq!(
        what,
        [
            &printed(PrintResult::Failed, Some("Came off the plate")),
            &What::Export {
                tool: "export".into(),
                format: Some("step".into()),
                file: Some("exports/mount.step".into()),
                slicer: None,
            },
            &What::Change,
            &printed(PrintResult::Ok, None),
        ]
    );
    // The assistant's export says where it came from, and undo passes it by.
    assert_eq!(entries[1].chat.as_deref(), Some("talk"));
    assert_eq!((entries[1].by, entries[1].step), (Source::AiTurn, None));
    assert_eq!(timeline.undos_to(entries[0].id), Some(3));
    let shown = serde_json::to_value(&entries[0]).unwrap();
    assert_eq!(shown["kind"], "print");
    assert_eq!(shown["result"], "failed");
}

/// A plate of several parts is one entry, as it is one undo step, and its
/// records make no entries of their own after a restart (F-511).
#[test]
fn a_printed_plate_is_one_entry() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::start(dir.path(), "2026-12-17T10:00:00Z", 0);
    let came_out = |part: &str, result: &str, pieces: u32| {
        json!({ "record": 1, "part": part, "version": "1a2b3c4d", "target": "p1s_pla",
                "result": result, "piece_count": pieces })
    };
    session.log.record(&edit(
        "record_plate",
        json!({ "plate": 2, "failed": [{ "part": "wheel", "copy": 3 }], "note": "Came loose" }),
        json!({ "ok": true, "change": { "prints": {} }, "affected": ["mount", "wheel"],
                "measure": { "plate": 2, "prints": [
                    came_out("mount", "ok", 1),
                    came_out("wheel", "failed", 1),
                    came_out("wheel", "ok", 3),
                ] } }),
        Some(1),
        1,
    ));
    let record = |part: &str, result| PrintRecord {
        part: part.into(),
        name: None,
        version: "1a2b3c4d5e6f".into(),
        target: "p1s_pla".into(),
        pinned: json!({}),
        result,
        note: None,
        at: at(1),
        pieces: Some(1),
        drawn_mm: Default::default(),
        fit: None,
        outdated_by: None,
        test_piece: false,
        failure: None,
        answers: None,
    };
    let prints = [
        record("mount", PrintResult::Ok),
        record("wheel", PrintResult::Failed),
        record("wheel", PrintResult::Ok),
    ];
    let entries = after_restart(dir.path(), &prints).entries;
    assert_eq!(entries.len(), 1, "{entries:?}");
    let print = |part: &str, result, pieces| PlatePrint {
        part: part.into(),
        result,
        pieces,
        version: "1a2b3c4d".into(),
    };
    assert_eq!(
        entries[0].what,
        What::Plate {
            plate: 2,
            prints: vec![
                print("mount", PrintResult::Ok, 1),
                print("wheel", PrintResult::Failed, 1),
                print("wheel", PrintResult::Ok, 3),
            ],
            note: Some("Came loose".into()),
        }
    );
    assert_eq!(entries[0].parts, [part("mount", &[]), part("wheel", &[])]);
    let shown = serde_json::to_value(&entries[0]).unwrap();
    assert_eq!(shown["kind"], "plate");
    assert_eq!(shown["prints"][2]["pieces"], 3);
}

/// A test piece says so, also where only its record is left of it (F-513).
#[test]
fn a_test_piece_is_told_from_a_print_of_the_part() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::start(dir.path(), "2026-12-17T10:00:00Z", 0);
    session.log.record(&edit(
        "record_test_piece",
        json!({ "part": "mount", "feature": "seat", "note": "Clean" }),
        json!({ "ok": true, "change": { "prints": {} }, "affected": ["mount"],
                "measure": { "records": [] } }),
        Some(1),
        1,
    ));
    let record = |n: u32| PrintRecord {
        part: "mount".into(),
        name: None,
        version: "1a2b3c4d5e6f".into(),
        target: "p1s_pla".into(),
        pinned: json!({}),
        result: PrintResult::Ok,
        note: Some("Clean".into()),
        at: at(n),
        pieces: None,
        drawn_mm: Default::default(),
        fit: None,
        outdated_by: None,
        test_piece: true,
        failure: None,
        answers: None,
    };
    let entries = after_restart(dir.path(), &[record(1), record(2)]).entries;
    let test_piece = What::TestPiece {
        note: Some("Clean".into()),
    };
    let what: Vec<&What> = entries.iter().map(|e| &e.what).collect();
    assert_eq!(what, [&test_piece, &test_piece]);
    let shown = serde_json::to_value(&entries[0]).unwrap();
    assert_eq!(shown["kind"], "test_piece");
}

#[test]
fn a_print_without_its_log_stands_at_its_time() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::start(dir.path(), "2026-12-17T10:00:00Z", 0);
    assert!(session.set("base_t", "5 mm", 1));
    let known = edit(
        "record_print",
        json!({ "part": "plate", "result": "ok" }),
        json!({ "ok": true, "affected": ["plate"], "measure": { "version": "aaaaaaaa" } }),
        Some(2),
        2,
    );
    session.log.record(&known);
    assert!(session.set("base_t", "6 mm", 9));
    let record = |n: u32, result| PrintRecord {
        part: "plate".into(),
        name: None,
        version: "0123456789abcdef".into(),
        target: "p1s_pla".into(),
        pinned: json!({}),
        result,
        note: Some("Warped".into()),
        at: at(n),
        pieces: None,
        drawn_mm: Default::default(),
        fit: None,
        outdated_by: None,
        test_piece: false,
        failure: None,
        answers: None,
    };
    let prints = [
        record(2, PrintResult::Ok),
        record(5, PrintResult::Failed),
        record(12, PrintResult::Ok),
    ];
    let entries = after_restart(dir.path(), &prints).entries;
    let times: Vec<&str> = entries.iter().map(|e| e.at.as_str()).collect();
    assert_eq!(times, [at(1), at(2), at(5), at(9), at(12)]);
    let ids: Vec<u64> = entries.iter().map(|e| e.id).collect();
    assert_eq!(ids, [0, 1, 2, 3, 4]);
    assert_eq!(
        entries[2].what,
        What::Print {
            result: PrintResult::Failed,
            note: Some("Warped".into()),
            version: "01234567".into(),
            pieces: None,
        }
    );
    assert_eq!(entries[2].parts, [part("plate", &[])]);
}

#[test]
fn a_line_that_cannot_be_read_leaves_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::start(dir.path(), "2026-12-17T10:00:00Z", 0);
    assert!(session.set("base_t", "5 mm", 1));
    let path = session.log.file.path().to_path_buf();
    let mut bytes = std::fs::read(&path).unwrap();
    let line = bytes.clone();
    bytes.extend_from_slice(b"{\"schema_version\":1,\"event\":\"edit\"\n");
    bytes.extend_from_slice(b"\xff\xfe\n\n");
    bytes.extend_from_slice(b"{\"schema_version\":2,\"event\":\"edit\"}\n");
    // What a later version may add is no fault.
    bytes.extend_from_slice(b"{\"schema_version\":1,\"event\":\"dream\"}\n");
    bytes.extend_from_slice(&line);
    // The crash cut this one off.
    bytes.extend_from_slice(b"{\"schema_version\":1,\"ev");
    std::fs::write(&path, bytes).unwrap();
    let page = after_restart(dir.path(), &[]);
    assert_eq!(labels(&page.entries), ["base_t = 5 mm", "base_t = 5 mm"]);
    assert_eq!(page.broken, 3);
    // A project without logs has an empty timeline.
    let bare = tempfile::tempdir().unwrap();
    assert_eq!(after_restart(bare.path(), &[]).entries, []);
}

/// The timeline knows the tools that write files by their names.
#[test]
fn every_tool_that_writes_a_file_makes_an_entry() {
    let registry = Registry::new();
    let io: Vec<&str> = registry
        .entries()
        .filter(|entry| entry.spec.effect == Effect::Io)
        .map(|entry| entry.spec.name)
        .collect();
    assert!(!io.is_empty());
    for tool in io {
        let done = json!({ "ok": true, "affected": ["mount"], "measure": {} });
        let entries = read(&[edit(tool, json!({ "part": "mount" }), done, None, 1)]);
        assert!(
            matches!(&entries[0].what, What::Export { tool: t, .. } if t == tool),
            "{tool}"
        );
    }
}

/// F-114: no log tells of a kept version, so its file does: one from an
/// earlier session stands at its time, and one kept now comes last.
#[test]
fn a_kept_version_stands_at_its_time() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::start(dir.path(), "2026-12-17T10:00:00Z", 7);
    assert!(session.set("base_t", "5 mm", 1));
    assert!(session.set("base_t", "6 mm", 3));
    drop(session);
    let kept = |id: &str, at: String, name: &str| KeptVersion {
        id: id.into(),
        at,
        name: name.into(),
    };
    let before = kept("v1", "2026-12-16T09:00:00Z".into(), "The first");
    let between = kept("v2", at(2), "Before the change");
    let open = FileActionLog::create(dir.path(), "2026-12-18T10:00:00Z");
    let mut timeline = Timeline::new(1 << 40);
    let now = kept("v3", "2026-12-18T10:00:05Z".into(), "Now");
    timeline.kept(now);
    timeline.add_past(Past::read(
        dir.path(),
        open.path(),
        &[],
        vec![before, between],
    ));
    let entries = timeline.page(None).entries;
    let names: Vec<Option<&str>> = entries
        .iter()
        .map(|entry| match &entry.what {
            What::Version { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        names,
        [
            Some("The first"),
            None,
            Some("Before the change"),
            None,
            Some("Now")
        ]
    );
    assert!(entries.windows(2).all(|two| two[0].id < two[1].id));
    let shown = serde_json::to_value(&entries[2]).unwrap();
    assert_eq!(shown["kind"], "version");
    assert_eq!(shown["version"], "v2");
    // It is no step: undo does not know it.
    assert_eq!(entries[4].step, None);
}

//! ACW-65 (F-903, F-900, AD-14): `record_print@1` on the command path.
//! The user's click records the part's version and the target it was
//! printed with; undo takes it back; no model may call it; and an edit
//! that changes the part makes the record outdated.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use acw_core::prints::{self, Cause, PrintResult};
use acw_core::rebuild::part_version;
use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_tools::{
    Actor, CommandPath, Confirmation, Context, CoreExecutor, Envelope, ErrorCode, Geometry,
    MemoryLog, Phase, Registry, Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-22T10:00:00Z";
const LATER: &str = "2026-12-23T08:30:00Z";
const PLA: &str = "bambu_lab_p1s_0_4_stainless_steel_textured_pei_pla";
const PETG: &str = "bambu_lab_p1s_0_4_stainless_steel_textured_pei_petg";

/// A stand-in for the worker: every part has a body but one with no
/// features, and a plate 99 mm thick meets a kernel failure.
struct Worker;

impl Geometry for Worker {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let features = request["features"].as_array().cloned().unwrap_or_default();
        if features
            .iter()
            .any(|f| f.get("distance_mm") == Some(&json!(99.0)))
        {
            return Err(
                ToolError::new(ErrorCode::KernelFailed, "the extrude fails").at_feature("body")
            );
        }
        let bodies = if features.is_empty() {
            json!({})
        } else {
            json!({ "main": { "volume_mm3": 1256.6 } })
        };
        Ok(json!({ "part": request["part"], "bodies": bodies }))
    }
}

/// A round plate `d` across, 20 mm, of thickness `t`, 4 mm, made for no
/// printer yet. `target` is the part's own target, if any.
fn project(target: Option<&str>) -> CommandPath {
    project_with(target, "4 mm")
}

/// As [`project`], with the plate `thickness` thick.
fn project_with(target: Option<&str>, thickness: &str) -> CommandPath {
    let mut graph = json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"], "aliases": {},
        "features": [
            { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "d" } }] },
            { "type": "extrude", "id": "body", "intent": "i-1", "profile": "outline",
              "distance": "t", "operation": "new" },
        ]
    });
    if let Some(target) = target {
        graph["target"] = json!(target);
    }
    let record = Intent {
        part: Some("plate".into()),
        feature: None,
        text: "Why".into(),
        author: Author::User,
        at: AT.into(),
    };
    let mut state = ProjectState::new();
    state
        .apply(
            &ChangeSet::default()
                .set_parameter("t", thickness)
                .set_parameter("d", "20 mm")
                .set_part("plate", graph)
                .add_intent("i-1", record),
        )
        .unwrap();
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Worker),
        Transactions::new(state, 1),
    )
}

/// The plate, made for PLA on a P1S.
fn made_for_pla() -> CommandPath {
    pla(project(None))
}

/// `path`'s project, made for PLA on a P1S.
fn pla(mut path: CommandPath) -> CommandPath {
    let set = hand(
        &mut path,
        "set_target",
        &json!({ "printer": "bambu-lab-p1s", "material": "pla" }),
        AT,
    );
    assert!(set.ok, "{set:?}");
    path
}

/// The user's own change at `at`, with their click on the confirmation
/// where the tool asks for one.
fn hand(path: &mut CommandPath, tool: &str, input: &Value, at: &str) -> Envelope {
    let confirmation = path
        .registry()
        .check(&Context::user(), tool, input)
        .ok()
        .map(|checked| Confirmation::user_clicked(&checked));
    let revision = path.transactions().revision();
    path.hand(
        Request {
            tool,
            input,
            confirmation: confirmation.as_ref(),
            at,
        },
        "Mark as printed",
        revision,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    )
}

fn record(path: &mut CommandPath, input: Value) -> Envelope {
    let envelope = hand(path, "record_print", &input, LATER);
    if envelope.ok {
        path.registry().conforms("record_print", &envelope).unwrap();
    }
    envelope
}

fn state(path: &CommandPath) -> &ProjectState {
    path.transactions().state()
}

/// The plate's version as the model has it now.
fn version(path: &CommandPath) -> String {
    let model = state(path);
    part_version(model, "plate", &model.params().evaluate())
        .unwrap()
        .unwrap()
}

fn undo(path: &mut CommandPath) {
    let revision = path.transactions().revision();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    path.undo(Actor::User, revision, AT, &mut sinks).unwrap();
}

fn redo(path: &mut CommandPath) {
    let revision = path.transactions().revision();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    path.redo(Actor::User, revision, AT, &mut sinks).unwrap();
}

fn refused(envelope: &Envelope) -> (ErrorCode, Option<String>, String) {
    let err = envelope.error.as_ref().unwrap();
    (err.code, err.field.clone(), err.message.clone())
}

#[test]
fn the_users_click_records_the_version_and_the_target_it_was_printed_with() {
    let mut path = made_for_pla();
    let now = version(&path);
    let envelope = record(
        &mut path,
        json!({ "part": "plate", "result": "ok", "note": "Slight stringing" }),
    );
    assert!(envelope.ok, "{envelope:?}");
    // The measure names the version as file names do, by its first 8 digits.
    assert_eq!(
        envelope.measure,
        json!({ "record": 1, "part": "plate", "version": &now[..8], "target": PLA, "result": "ok",
                "piece_count": 1 })
        .as_object()
        .unwrap()
        .clone()
    );
    assert_eq!(envelope.affected, ["plate"]);

    let model = state(&path);
    let kept = model.print(1).unwrap();
    assert_eq!(kept.part, "plate");
    assert_eq!(kept.version, now);
    assert_eq!(kept.target, PLA);
    assert_eq!(kept.result, PrintResult::Ok);
    assert_eq!(kept.note.as_deref(), Some("Slight stringing"));
    // How many the project needs now, since that may change later (F-511).
    assert_eq!(kept.pieces, Some(1));
    // The command path stamps the time; the tool has no clock (NF-09).
    assert_eq!(kept.at, LATER);
    // AD-13: the record holds every value targets.lock pins, not the name alone.
    assert_eq!(&kept.pinned, model.target(PLA).unwrap());
    assert_eq!(kept.pinned["material"]["id"], "pla");
    assert_eq!(prints::printed(model, "plate", &now).unwrap().0, 1);

    // A second print of the same version is a record of its own.
    let again = record(&mut path, json!({ "part": "plate", "result": "ok" }));
    assert_eq!(again.measure["record"], 2);
    let second = state(&path).print(2).unwrap();
    assert_eq!(second.note, None);
    assert_eq!(prints::printed(state(&path), "plate", &now).unwrap().0, 2);
}

#[test]
fn a_record_is_one_undo_step() {
    let mut path = made_for_pla();
    let before = state(&path).clone();
    assert!(record(&mut path, json!({ "part": "plate", "result": "ok" })).ok);
    let after = state(&path).clone();
    undo(&mut path);
    assert_eq!(state(&path), &before);
    assert_eq!(state(&path).prints().count(), 0);
    redo(&mut path);
    assert_eq!(state(&path), &after);
    // Undo freed the id; the next record after an undo takes it again.
    undo(&mut path);
    let again = record(&mut path, json!({ "part": "plate", "result": "failed" }));
    assert_eq!(again.measure["record"], 1);
}

#[test]
fn an_edit_makes_the_record_outdated_and_undo_makes_it_current_again() {
    let mut path = made_for_pla();
    let printed = version(&path);
    assert!(record(&mut path, json!({ "part": "plate", "result": "ok" })).ok);

    // A parameter the part uses changes its geometry, so its version.
    let thicker = hand(
        &mut path,
        "set_parameter",
        &json!({ "name": "t", "value": "5 mm" }),
        AT,
    );
    assert!(thicker.ok, "{thicker:?}");
    let now = version(&path);
    assert_ne!(now, printed);
    let kept = state(&path).print(1).unwrap();
    assert!(kept.is_outdated(Some(&now)));
    assert!(prints::printed(state(&path), "plate", &now).is_none());
    // The record itself is untouched: outdated is derived (AD-14).
    assert_eq!(kept.version, printed);

    undo(&mut path);
    assert_eq!(version(&path), printed);
    assert!(!state(&path).print(1).unwrap().is_outdated(Some(&printed)));
    assert!(prints::printed(state(&path), "plate", &printed).is_some());
}

#[test]
fn a_failed_print_is_kept_but_counts_for_nothing() {
    let mut path = made_for_pla();
    let now = version(&path);
    let envelope = record(
        &mut path,
        json!({ "part": "plate", "result": "failed", "note": "Warped off the plate" }),
    );
    assert!(envelope.ok, "{envelope:?}");
    assert_eq!(envelope.measure["result"], "failed");
    assert_eq!(state(&path).print(1).unwrap().result, PrintResult::Failed);
    assert!(prints::printed(state(&path), "plate", &now).is_none());
}

/// F-907: what the user sees and the photo go into the record, and the core
/// names the failed print that the next one answers.
#[test]
fn the_next_print_names_the_failed_one_it_answers() {
    let mut path = made_for_pla();
    let photo = format!("{}.jpg", "a".repeat(64));
    let failure = json!({ "cause": "corner_lifted", "photo": photo });
    let first = record(
        &mut path,
        json!({ "part": "plate", "result": "failed", "failure": failure }),
    );
    assert!(first.ok, "{first:?}");
    assert_eq!(first.measure.get("answers"), None);
    let kept = state(&path).print(1).unwrap().failure.clone().unwrap();
    assert_eq!((kept.cause, kept.photo), (Cause::CornerLifted, Some(photo)));

    // One go is what was recorded at one time, such as a whole build plate.
    let good = json!({ "part": "plate", "result": "ok" });
    let second = hand(&mut path, "record_print", &good, "2026-12-24T08:30:00Z");
    path.registry().conforms("record_print", &second).unwrap();
    assert_eq!(second.measure["answers"], 1);
    assert_eq!(state(&path).print(2).unwrap().answers, Some(1));
    let third = hand(&mut path, "record_print", &good, "2026-12-25T08:30:00Z");
    assert_eq!(third.measure.get("answers"), None);
}

fn report(path: &mut CommandPath, input: Value) -> Envelope {
    let envelope = hand(path, "report_failure", &input, LATER);
    if envelope.ok {
        path.registry()
            .conforms("report_failure", &envelope)
            .unwrap();
    }
    envelope
}

/// F-907: a part can break a week after it came out, and what does not fit
/// did come out.
#[test]
fn what_went_wrong_can_be_said_later_and_said_again() {
    let mut path = made_for_pla();
    let now = version(&path);
    let input = json!({ "part": "plate", "result": "ok", "note": "Looks good" });
    record(&mut path, input);
    assert!(prints::printed(state(&path), "plate", &now).is_some());

    let photo = format!("{}.jpg", "b".repeat(64));
    let broke = report(
        &mut path,
        json!({ "record": 1, "cause": "broke_along_layer", "photo": photo }),
    );
    assert_eq!(
        Value::Object(broke.measure),
        json!({ "record": 1, "part": "plate", "cause": "broke_along_layer", "result": "failed" })
    );
    let print = state(&path).print(1).unwrap();
    assert_eq!(print.result, PrintResult::Failed);
    assert_eq!(print.note.as_deref(), Some("Looks good"));
    assert_eq!(print.at, LATER, "the print is not another one");
    assert!(prints::printed(state(&path), "plate", &now).is_none());

    // Said again without a photo, the record keeps none.
    let input = json!({ "record": 1, "cause": "broke_elsewhere", "note": "At the hole" });
    assert!(report(&mut path, input).ok);
    let print = state(&path).print(1).unwrap();
    let failure = print.failure.clone().unwrap();
    assert_eq!(
        (failure.cause, failure.photo),
        (Cause::BrokeElsewhere, None)
    );
    assert_eq!(print.note.as_deref(), Some("At the hole"));

    // An empty note takes the one there is away.
    let input = json!({ "record": 1, "cause": "broke_elsewhere", "note": "" });
    assert!(report(&mut path, input).ok);
    assert_eq!(state(&path).print(1).unwrap().note, None);
    let input = json!({ "record": 1, "cause": "broke_elsewhere", "note": "x".repeat(301) });
    let (code, field, _) = refused(&report(&mut path, input));
    assert_eq!(
        (code, field.as_deref()),
        (ErrorCode::InvalidInput, Some("note"))
    );

    let fits = report(&mut path, json!({ "record": 1, "cause": "does_not_fit" }));
    assert_eq!(fits.measure["result"], "ok");
    let print = state(&path).print(1).unwrap();
    assert_eq!((print.result, &print.failure), (PrintResult::Ok, &None));
    assert!(prints::printed(state(&path), "plate", &now).is_some());

    // Each word is one undo step.
    undo(&mut path);
    let print = state(&path).print(1).unwrap();
    assert_eq!(print.failure.as_ref().unwrap().cause, Cause::BrokeElsewhere);
}

#[test]
fn what_went_wrong_needs_a_print_that_failed_and_a_photo_of_the_project() {
    let mut path = made_for_pla();
    let mut said = |input: Value| {
        let envelope = hand(&mut path, "record_print", &input, LATER);
        refused(&envelope)
    };
    let sagged = json!({ "cause": "sagged" });
    let (code, field, _) = said(json!({ "part": "plate", "result": "ok", "failure": sagged }));
    assert_eq!(
        (code, field.as_deref()),
        (ErrorCode::InvalidInput, Some("failure"))
    );
    for photo in [
        "C:/photos/print.jpg",
        "../print.jpg",
        "print.jpg",
        "part.step",
    ] {
        let failure = json!({ "cause": "sagged", "photo": photo });
        let (code, field, _) =
            said(json!({ "part": "plate", "result": "failed", "failure": failure }));
        assert_eq!(
            (code, field.as_deref()),
            (ErrorCode::InvalidInput, Some("failure.photo"))
        );
    }

    record(&mut path, json!({ "part": "plate", "result": "ok" }));
    let mut said = |input: Value| {
        let envelope = hand(&mut path, "report_failure", &input, LATER);
        let (code, field, _) = refused(&envelope);
        assert_eq!(code, ErrorCode::InvalidInput);
        field.unwrap()
    };
    assert_eq!(said(json!({ "record": 2, "cause": "sagged" })), "record");
    let photo = format!("{}.jpg", "a".repeat(64));
    let input = json!({ "record": 1, "cause": "does_not_fit", "photo": photo });
    assert_eq!(said(input), "photo");
    let input = json!({ "record": 1, "cause": "sagged", "photo": "print.jpg" });
    assert_eq!(said(input), "photo");
}

#[test]
fn a_part_printed_in_another_material_records_that_target() {
    let mut path = made_for_pla();
    let own = hand(
        &mut path,
        "set_target",
        &json!({ "part": "plate", "material": "petg" }),
        AT,
    );
    assert!(own.ok, "{own:?}");
    let envelope = record(&mut path, json!({ "part": "plate", "result": "ok" }));
    assert_eq!(envelope.measure["target"], PETG);
    let kept = state(&path).print(1).unwrap();
    assert_eq!(kept.pinned["material"]["id"], "petg");

    // The part follows the project again: PETG leaves targets.lock, and
    // the record keeps what it was printed with.
    let back = hand(
        &mut path,
        "set_target",
        &json!({ "part": "plate", "follow_default": true }),
        AT,
    );
    assert!(back.ok, "{back:?}");
    assert!(state(&path).target(PETG).is_none());
    let kept = state(&path).print(1).unwrap();
    assert_eq!(kept.target, PETG);
    assert_eq!(kept.pinned["material"]["id"], "petg");
}

#[test]
fn no_model_may_record_a_print() {
    let mut path = made_for_pla();
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Act);
    let revision = path.transactions().revision();
    path.begin(&agent, revision, AT, &mut log).unwrap();
    let input = json!({ "part": "plate", "result": "ok" });
    let envelope = path.call(
        &agent,
        Request {
            tool: "record_print",
            input: &input,
            confirmation: None,
            at: AT,
        },
        &mut log,
    );
    assert_eq!(refused(&envelope).0, ErrorCode::Denied);
    assert_eq!(path.transactions().view().prints().count(), 0);
}

#[test]
fn a_part_made_for_nothing_has_nothing_to_record() {
    let mut path = project(None);
    let envelope = record(&mut path, json!({ "part": "plate", "result": "ok" }));
    let (code, field, message) = refused(&envelope);
    assert_eq!(code, ErrorCode::InvalidInput);
    assert_eq!(field.as_deref(), Some("part"));
    assert!(message.contains("set a target first"), "{message}");
    assert_eq!(envelope.error.unwrap().part.as_deref(), Some("plate"));
    assert_eq!(state(&path).prints().count(), 0);
}

#[test]
fn a_target_that_cannot_be_read_is_set_again_first() {
    let mut path = project(Some("gone"));
    let envelope = record(&mut path, json!({ "part": "plate", "result": "ok" }));
    let (code, field, message) = refused(&envelope);
    assert_eq!(code, ErrorCode::InvalidInput);
    assert_eq!(field.as_deref(), Some("part"));
    assert!(message.contains("\"gone\""), "{message}");
    assert!(message.contains("set the target again"), "{message}");
    assert_eq!(state(&path).prints().count(), 0);
}

#[test]
fn an_unknown_part_and_a_bad_input_are_refused() {
    let mut path = made_for_pla();
    let missing = record(&mut path, json!({ "part": "lid", "result": "ok" }));
    let (code, field, message) = refused(&missing);
    assert_eq!(code, ErrorCode::InvalidInput);
    assert_eq!(field.as_deref(), Some("part"));
    assert!(message.contains("\"lid\""), "{message}");

    let long = "x".repeat(301);
    for input in [
        json!({ "part": "plate", "result": "maybe" }),
        json!({ "part": "plate" }),
        json!({ "part": "plate", "result": "ok", "note": "" }),
        json!({ "part": "plate", "result": "ok", "note": long }),
        json!({ "part": "plate", "result": "ok", "version": "1a2b3c4d" }),
    ] {
        let envelope = record(&mut path, input.clone());
        assert_eq!(refused(&envelope).0, ErrorCode::InvalidInput, "{input}");
    }
    assert_eq!(state(&path).prints().count(), 0);
}

#[test]
fn a_part_that_does_not_rebuild_or_has_no_body_was_not_printed() {
    // The kernel cannot make the plate 99 mm thick, though its features
    // resolve and so it has a version.
    let mut path = pla(project_with(None, "99 mm"));
    let envelope = record(&mut path, json!({ "part": "plate", "result": "ok" }));
    let (code, field, message) = refused(&envelope);
    assert_eq!(code, ErrorCode::InvalidInput);
    assert_eq!(field.as_deref(), Some("part"));
    assert!(message.contains("does not rebuild"), "{message}");
    assert!(message.contains("the extrude fails"), "{message}");
    let err = envelope.error.unwrap();
    assert_eq!(err.part.as_deref(), Some("plate"));
    assert_eq!(err.feature.as_deref(), Some("body"));
    assert_eq!(state(&path).prints().count(), 0);

    // A new part has no body yet.
    let mut path = made_for_pla();
    let lid = hand(&mut path, "create_part", &json!({ "part": "lid" }), AT);
    assert!(lid.ok, "{lid:?}");
    let envelope = record(&mut path, json!({ "part": "lid", "result": "ok" }));
    let (code, _, message) = refused(&envelope);
    assert_eq!(code, ErrorCode::InvalidInput);
    assert!(message.contains("no body"), "{message}");
    assert_eq!(state(&path).prints().count(), 0);
}

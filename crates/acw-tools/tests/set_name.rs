//! ACW-116 (D-03, F-107): `set_name@1` and the names of new parts on the
//! command path. A rename is one undo step and changes no version, so the
//! part's prints and status stay; two parts never share a name; and the
//! file names of exports, the print records and the model summary say what
//! a part is called.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use acw_core::rebuild::part_version;
use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions, display};
use acw_tools::geometry::FileLabel;
use acw_tools::tools::export::{Exported, Format};
use acw_tools::{
    Actor, CommandPath, Confirmation, Context, CoreExecutor, Envelope, ErrorCode, Geometry,
    MemoryLog, Phase, Registry, Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-24T12:00:00Z";
const LONG: &str = "This name goes on and on and on until it is one longer than 60";

/// A stand-in for the worker: every part has a body, and an export answers
/// with the name its file would get.
struct Worker;

impl Geometry for Worker {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let bodies = json!({ "main": { "volume_mm3": 1000.0, "bbox_mm": { "min": [0, 0, 0], "max": [9, 9, 9] } } });
        Ok(json!({ "part": request["part"], "bodies": bodies, "faces": [] }))
    }

    fn export(
        &mut self,
        _: &Value,
        format: Format,
        label: &FileLabel,
    ) -> Result<Exported, ToolError> {
        Ok(Exported {
            file: format!("{}-{}.{}", label.name, label.version, format.extension()),
            version: label.version.clone(),
            bytes: 10,
            triangles: None,
            volume_mm3: Some(1000.0),
            outline: None,
        })
    }

    fn export_for_slicer(
        &mut self,
        _: &Value,
        layout: &Value,
        label: &FileLabel,
    ) -> Result<Exported, ToolError> {
        assert_eq!(layout["metadata"]["part"], "motor_mount");
        Ok(Exported {
            // What the slicer lists the part as, then the file's own name.
            file: format!(
                "{}|{}",
                layout["metadata"]["name"].as_str().unwrap(),
                label.name
            ),
            version: label.version.clone(),
            bytes: 10,
            triangles: Some(12),
            volume_mm3: Some(1000.0),
            outline: None,
        })
    }
}

/// A motor mount of one plate, and an empty lid, both without names, as
/// every project before this had them, made for PLA on a P1S.
fn project() -> CommandPath {
    let mount = json!({
        "schema_version": 1, "part": "motor_mount", "bodies": ["main"],
        "features": [
            { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "20 mm" } }] },
            { "type": "extrude", "id": "base_plate", "intent": "i-1", "profile": "outline",
              "distance": "4 mm", "operation": "new" },
        ]
    });
    let lid = json!({ "schema_version": 1, "part": "lid", "bodies": [], "features": [] });
    let record = Intent {
        part: Some("motor_mount".into()),
        feature: None,
        text: "Why".into(),
        author: Author::User,
        at: AT.into(),
    };
    let mut state = ProjectState::new();
    state
        .apply(
            &ChangeSet::default()
                .set_part("motor_mount", mount)
                .set_part("lid", lid)
                .add_intent("i-1", record),
        )
        .unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Worker),
        Transactions::new(state, 1),
    );
    let pla = json!({ "printer": "bambu-lab-p1s", "material": "pla" });
    ok(hand(&mut path, "set_target", &pla));
    path
}

fn hand(path: &mut CommandPath, tool: &str, input: &Value) -> Envelope {
    let checked = path.registry().check(&Context::user(), tool, input).ok();
    let confirmation = checked.as_ref().map(Confirmation::user_clicked);
    let revision = path.transactions().revision();
    let answer = path.hand(
        Request {
            tool,
            input,
            confirmation: confirmation.as_ref(),
            at: AT,
        },
        "Rename",
        revision,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    );
    if answer.ok {
        path.registry().conforms(tool, &answer).unwrap();
    }
    answer
}

type Step = fn(&mut CommandPath, Actor, u64, &str, &mut Sinks<'_>) -> Result<u64, ToolError>;

/// Undo or redo, by the user.
fn step(path: &mut CommandPath, step: Step) {
    let revision = path.transactions().revision();
    let sinks = &mut Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    step(path, Actor::User, revision, AT, sinks).unwrap();
}

fn ok(answer: Envelope) -> Envelope {
    assert!(answer.ok, "{answer:?}");
    answer
}

fn refused(answer: Envelope, field: &str, says: &str) {
    let err = answer.error.unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.field.as_deref(), Some(field), "{}", err.message);
    assert!(err.message.contains(says), "{}", err.message);
}

fn version(path: &CommandPath, part: &str) -> Option<String> {
    let state = path.transactions().state();
    part_version(state, part, &state.params().evaluate()).unwrap()
}

fn called(path: &CommandPath, part: &str) -> String {
    display::of_part(path.transactions().state(), part)
}

#[test]
fn a_rename_is_one_undo_step_and_keeps_the_version() {
    let mut path = project();
    let before = version(&path, "motor_mount");
    let steps = path.transactions().undo_labels().count();
    assert_eq!(called(&path, "motor_mount"), "Motor mount");

    let done = ok(hand(
        &mut path,
        "set_name",
        &json!({ "part": "motor_mount", "name": "  Halter für den Motor " }),
    ));
    assert_eq!(
        Value::Object(done.measure),
        json!({ "name": "Halter für den Motor", "was": "Motor mount" })
    );
    assert_eq!(done.affected, ["motor_mount"]);
    assert_eq!(called(&path, "motor_mount"), "Halter für den Motor");
    assert_eq!(version(&path, "motor_mount"), before);
    assert_eq!(path.transactions().undo_labels().count(), steps + 1);

    step(&mut path, CommandPath::undo);
    assert_eq!(called(&path, "motor_mount"), "Motor mount");
    step(&mut path, CommandPath::redo);
    assert_eq!(called(&path, "motor_mount"), "Halter für den Motor");

    // Without a name it is called after its id again, and the file is as it
    // was before it had one.
    ok(hand(
        &mut path,
        "set_name",
        &json!({ "part": "motor_mount" }),
    ));
    let state = path.transactions().state();
    assert!(state.part("motor_mount").unwrap().get("name").is_none());
}

#[test]
fn a_feature_has_a_name_too_and_an_edit_keeps_it() {
    let mut path = project();
    let before = version(&path, "motor_mount");
    let name = json!({ "part": "motor_mount", "id": "base_plate", "name": "Grundplatte" });
    let done = ok(hand(&mut path, "set_name", &name));
    assert_eq!(
        Value::Object(done.measure),
        json!({ "name": "Grundplatte", "was": "Base plate" })
    );
    assert_eq!(version(&path, "motor_mount"), before);

    // Two features may be called the same: their part shows both.
    let same = json!({ "part": "motor_mount", "id": "outline", "name": "Grundplatte" });
    ok(hand(&mut path, "set_name", &same));

    let thicker = json!({
        "part": "motor_mount", "id": "base_plate", "set": { "distance_mm": 6 }
    });
    ok(hand(&mut path, "set_feature", &thicker));
    let graph = path
        .transactions()
        .state()
        .part("motor_mount")
        .unwrap()
        .clone();
    assert_eq!(graph["features"][1]["name"], "Grundplatte");
    assert_eq!(graph["features"][1]["distance"], "6 mm");

    // A name is no input of the feature.
    let named = json!({
        "part": "motor_mount", "id": "base_plate", "set": { "name": "Boden" }
    });
    refused(
        hand(&mut path, "set_feature", &named),
        "set.name",
        "unknown field",
    );
}

#[test]
fn two_parts_never_share_a_name() {
    let mut path = project();
    for (name, says) in [
        ("Lid", "part \"lid\" has this name already"),
        ("LID", "part \"lid\" has this name"),
        (" lid ", "part \"lid\" has this name"),
    ] {
        let taken = json!({ "part": "motor_mount", "name": name });
        refused(hand(&mut path, "set_name", &taken), "name", says);
    }
    // Its own name, written another way, is free.
    let own = json!({ "part": "lid", "name": "LID" });
    ok(hand(&mut path, "set_name", &own));

    // Once the lid is called something else, its old name is free, and then
    // the lid cannot go back to it.
    ok(hand(
        &mut path,
        "set_name",
        &json!({ "part": "lid", "name": "Cover" }),
    ));
    ok(hand(
        &mut path,
        "set_name",
        &json!({ "part": "motor_mount", "name": "Lid" }),
    ));
    refused(
        hand(&mut path, "set_name", &json!({ "part": "lid" })),
        "name",
        "part \"motor_mount\" has this name",
    );
}

#[test]
fn a_new_part_gets_a_name_that_is_free() {
    let mut path = project();
    let german = json!({ "part": "front_wing", "name": "Frontflügel" });
    ok(hand(&mut path, "create_part", &german));
    assert_eq!(called(&path, "front_wing"), "Frontflügel");
    ok(hand(
        &mut path,
        "create_part",
        &json!({ "part": "rear_wing" }),
    ));
    assert_eq!(called(&path, "rear_wing"), "Rear wing");

    for input in [
        json!({ "part": "wing", "name": "Rear Wing" }),
        // `rear__wing` reads as "Rear wing" too.
        json!({ "part": "rear__wing" }),
    ] {
        refused(
            hand(&mut path, "create_part", &input),
            "name",
            "\"rear_wing\"",
        );
    }
}

#[test]
fn a_name_that_is_not_plain_text_is_refused_and_so_is_what_is_not_there() {
    let mut path = project();
    for (input, field, says) in [
        (
            json!({ "part": "lid", "name": " " }),
            "name",
            "at least one",
        ),
        (json!({ "part": "lid", "name": LONG }), "name", "at most 60"),
        (
            json!({ "part": "lid", "name": "a\u{202E}b" }),
            "name",
            "U+202E",
        ),
        (json!({ "part": "door", "name": "Door" }), "part", "no part"),
        (
            json!({ "part": "lid", "id": "rim", "name": "Rim" }),
            "id",
            "no feature",
        ),
    ] {
        refused(hand(&mut path, "set_name", &input), field, says);
    }
}

#[test]
fn exports_prints_and_the_summary_say_what_a_part_is_called() {
    let mut path = project();
    let input = json!({ "part": "motor_mount", "format": "step" });
    let short = version(&path, "motor_mount").unwrap()[..8].to_string();
    let file = |path: &mut CommandPath| ok(hand(path, "export", &input)).measure["file"].clone();
    assert_eq!(file(&mut path), format!("Motor mount-{short}.step"));

    let print = json!({ "part": "motor_mount", "result": "ok" });
    ok(hand(&mut path, "record_print", &print));
    let name = json!({ "part": "motor_mount", "name": "Mount 1/2: rear" });
    ok(hand(&mut path, "set_name", &name));
    let feature = json!({ "part": "motor_mount", "id": "base_plate", "name": "Floor" });
    ok(hand(&mut path, "set_name", &feature));
    assert_eq!(file(&mut path), format!("Mount 1-2- rear-{short}.step"));
    let slicer = ok(hand(
        &mut path,
        "export_slicer_3mf",
        &json!({ "part": "motor_mount" }),
    ));
    assert_eq!(slicer.measure["file"], "Mount 1/2: rear|Mount 1-2- rear");

    // The print keeps the name the part had, and stays current.
    let state = path.transactions().state();
    let (_, printed) = state.prints_of("motor_mount").next().unwrap();
    assert_eq!(printed.called(), "Motor mount");
    assert!(!printed.is_outdated(version(&path, "motor_mount").as_deref()));

    // The summary names what was named, and leaves the rest to the ids.
    let mut read = |detail: &str| {
        path.core_read("get_model_summary", &json!({ "detail": detail }))
            .measure
    };
    let parts = read("features")["parts"].clone();
    assert_eq!(parts[0], json!({ "part": "lid", "features": [] }));
    assert_eq!(parts[1]["name"], "Mount 1/2: rear");
    assert_eq!(parts[1]["feature_names"], json!({ "base_plate": "Floor" }));
    let outline = json!({ "part": "motor_mount", "name": "Mount 1/2: rear" });
    assert_eq!(read("outline")["parts"][1], outline);
}

/// The assistant names things while it builds, never while it plans.
#[test]
fn the_assistant_has_the_tool_while_it_builds() {
    let registry = Registry::new();
    let input = json!({ "part": "lid", "name": "Deckel" });
    let check = |phase| registry.check(&Context::agent(phase), "set_name", &input);
    assert!(check(Phase::Act).is_ok());
    assert_eq!(check(Phase::Plan).unwrap_err().code, ErrorCode::Denied);
}

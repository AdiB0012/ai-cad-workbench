//! ACW-112 (F-507, F-501, AD-04, AD-13): `suggest_joints` and `add_joint` on
//! the command path. One call builds both sides of a joint, in one undo
//! step; every clearance comes from the parts' fit tables; and a kind that
//! does not fit the cut is refused with the reason. The kernel's own answers
//! are tested in `crates/acw-app/tests/joint_halves.rs`.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_tools::{
    Actor, CommandPath, Confirmation, Context, CoreExecutor, Envelope, ErrorCode, Geometry,
    MemoryLog, Registry, Request, Sinks, ToolError, Unchecked,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-23T10:00:00Z";
/// The two plates: 90 mm along the seam, 6 mm thick, 60 mm deep each.
const HALF: f64 = 45.0;
const THICK: f64 = 6.0;
const DEEP: f64 = 60.0;

/// What the stand-in answers to a query in place of the plates.
type Answer = Arc<Mutex<Option<Result<Value, ToolError>>>>;

/// A stand-in for the worker: `front` ends at x = 0 and `rear` starts
/// there. A feature names one face at each of its points, and an extrude
/// its two caps.
#[derive(Clone, Default)]
struct Kernel {
    instead: Answer,
}

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let mut made = Vec::new();
        let mut bodies = json!({});
        for feature in request["features"].as_array().unwrap() {
            let id = feature["id"].as_str().unwrap();
            let mut names = Vec::new();
            match feature["type"].as_str().unwrap() {
                "extrude" => {
                    bodies = json!({ "main": { "volume_mm3": 32400.0, "bbox_mm": {
                        "min": [0.0, 0.0, 0.0], "max": [1.0, 1.0, 1.0], "size": [1.0, 1.0, 1.0] } } });
                    names = vec![format!("{id}.start"), format!("{id}.end")];
                }
                "sketch" => {}
                _ => {
                    for point in feature["points"].as_array().into_iter().flatten() {
                        names.push(format!("{id}[{}].wall", point["id"].as_str().unwrap()));
                    }
                }
            }
            made.push(json!({ "id": id, "faces_made": names }));
        }
        Ok(json!({ "part": request["part"], "bodies": bodies, "features": made, "references": [] }))
    }

    fn query(&mut self, request: &Value) -> Result<Value, ToolError> {
        if let Some(answer) = self.instead.lock().unwrap().clone() {
            return answer;
        }
        // The front's face looks along +X: its frame is (Y, Z). The rear's
        // looks along -X: its frame is (Y, -Z).
        let front = request["part"] == "front";
        let (low, high) = if front { (0.0, THICK) } else { (-THICK, 0.0) };
        let measure = &request["measure"];
        assert_eq!(measure["refs"][0]["expect"], "all");
        if measure["what"] == "outline" {
            let (sign, from) = if front { (1.0, -DEEP) } else { (-1.0, 0.0) };
            return Ok(json!({ "outline": {
                "origin_mm": [0.0, 0.0, 0.0], "x": [0.0, 1.0, 0.0], "y": [0.0, 0.0, sign],
                "normal": [sign, 0.0, 0.0],
                "loops_mm": [[[-HALF, low], [HALF, low], [HALF, high], [-HALF, high]]],
                "body": "main",
                "bbox_mm": { "min": [from, -HALF, 0.0], "max": [from + DEEP, HALF, THICK] }
            } }));
        }
        let answers = |field: &str, least: f64| -> Vec<bool> {
            let points = measure[field].as_array().unwrap().iter();
            points
                .map(|p| {
                    let at = |i: usize| p[i].as_f64().unwrap();
                    let across = at(0).abs() < HALF && at(1) > low && at(1) < high;
                    across && at(2) < least && at(2) > -DEEP
                })
                .collect()
        };
        // A line into the piece meets it from anywhere before its end.
        Ok(json!({ "inside": answers("points_mm", 0.0),
                   "onward": answers("onward_mm", f64::INFINITY) }))
    }
}

fn hand(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let confirmation = path
        .registry()
        .check(&Context::user(), tool, &input)
        .ok()
        .map(|checked| Confirmation::user_clicked(&checked));
    let based_on = path.transactions().revision();
    path.hand(
        Request {
            tool,
            input: &input,
            confirmation: confirmation.as_ref(),
            at: AT,
        },
        tool,
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    )
}

fn read(path: &mut CommandPath, tool: &str, input: &Value) -> Envelope {
    path.read(
        Request {
            tool,
            input,
            confirmation: None,
            at: AT,
        },
        &mut MemoryLog::default(),
    )
}

/// How the two plates are made: for PLA on a P1S or for nothing, with the
/// default fit table or one measured on the user's printer.
#[derive(Clone, Copy, PartialEq)]
enum Made {
    Untargeted,
    OnDefaults,
    Calibrated,
}

fn plates(made: Made, kernel: &Kernel) -> CommandPath {
    let mut state = ProjectState::new();
    let why = Intent {
        part: None,
        feature: None,
        text: "Half a floor".into(),
        author: Author::User,
        at: AT.into(),
    };
    let mut change = ChangeSet::default().add_intent("i", why);
    for part in ["front", "rear"] {
        let direction = if part == "front" { "reverse" } else { "normal" };
        change = change.set_part(
            part,
            json!({ "schema_version": 1, "part": part, "bodies": ["main"], "features": [
                { "type": "sketch", "id": "section", "intent": "i", "on": { "plane": "YZ" },
                  "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "3 mm"], "d": "6 mm" } }] },
                { "type": "extrude", "id": "base", "intent": "i", "profile": "section",
                  "distance": "60 mm", "direction": direction, "operation": "new" }
            ] }),
        );
    }
    state.apply(&change).unwrap();
    if made != Made::Untargeted {
        let mut path = CommandPath::new(
            Registry::new(),
            Box::new(CoreExecutor),
            Box::new(Unchecked),
            Transactions::new(state, 0),
        );
        let target = json!({ "printer": "bambu-lab-p1s", "material": "pla" });
        assert!(hand(&mut path, "set_target", target).ok);
        state = path.transactions().state().clone();
    }
    if made == Made::Calibrated {
        let name = state.default_target().unwrap().to_string();
        let mut pinned = state.target(&name).unwrap().clone();
        pinned["fit_table"]["calibration"] = json!("calibrated");
        pinned["fit_table"]["sliding_mm"] = json!(0.15);
        state
            .apply(&ChangeSet::default().set_target(&name, pinned))
            .unwrap();
    }
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(kernel.clone()),
        Transactions::new(state, 1),
    )
}

/// An `add_joint` call on the seam, with `fields` on top.
fn seam(kind: &str, fields: Value) -> Value {
    let mut input = json!({
        "id": "seam", "intent": "Holds the floor together", "kind": kind,
        "a": { "part": "front", "face": "base.start" },
        "b": { "part": "rear", "face": "base.start" }
    });
    for (key, value) in fields.as_object().unwrap() {
        input[key] = value.clone();
    }
    input
}

fn pieces() -> Value {
    json!({ "a": { "part": "front", "face": "base.start" },
            "b": { "part": "rear", "face": "base.start" } })
}

fn features(path: &CommandPath, part: &str) -> Vec<Value> {
    let graph = path.transactions().state().part(part).unwrap();
    graph["features"].as_array().unwrap()[2..].to_vec()
}

fn error(envelope: Envelope) -> ToolError {
    assert!(!envelope.ok);
    envelope.error.unwrap()
}

#[test]
fn every_kind_is_listed_with_what_it_takes_and_one_is_recommended() {
    let mut path = plates(Made::OnDefaults, &Kernel::default());
    let before = path.transactions().revision();
    let found = read(&mut path, "suggest_joints", &pieces());
    assert!(found.ok, "{:?}", found.error);
    assert_eq!(found.measure["thickness_mm"], json!(6.0));
    assert_eq!(found.measure["length_mm"], json!(90.0));
    assert_eq!(found.measure["in_place"], json!(true));
    let joints = found.measure["joints"].as_array().unwrap();
    assert_eq!(joints.len(), 12);
    let of = |kind: &str| joints.iter().find(|j| j["kind"] == kind).unwrap();
    let best: Vec<&Value> = joints.iter().filter(|j| j["recommended"] == true).collect();
    assert_eq!(best.len(), 1);
    assert_eq!(best[0]["kind"], "screw_flange");
    assert_eq!(best[0]["strength"], json!(3));
    assert_eq!(best[0]["comes_apart"], json!(true));
    assert_eq!(of("lap")["glue"], "needed");
    // A kind that does not fit says why, and from what size it would.
    let v = of("v_guide");
    assert_eq!(v["fits"], json!(false));
    assert_eq!(v["why_not"], "too_thin");
    assert!(v["least_mm"].as_f64().unwrap() > THICK);
    assert!(v.get("count").is_none());
    assert_eq!(of("tongue_groove")["avoid"], json!(true));
    // A read changes nothing.
    assert_eq!(path.transactions().revision(), before);

    // A seam that may be glued for good gets a glued joint.
    let mut glued = pieces();
    glued["comes_apart"] = json!(false);
    let found = read(&mut path, "suggest_joints", &glued);
    let joints = found.measure["joints"].as_array().unwrap();
    let best = joints.iter().find(|j| j["recommended"] == true).unwrap();
    assert_eq!(best["kind"], "scarf");
}

#[test]
fn one_call_builds_both_sides_in_one_undo_step() {
    let mut path = plates(Made::OnDefaults, &Kernel::default());
    let steps = path.transactions().undo_labels().count();
    let made = hand(&mut path, "add_joint", seam("screw_flange", json!({})));
    assert!(made.ok, "{:?}", made.error);
    assert_eq!(made.measure["count"], json!(2));
    assert_eq!(made.measure["glue"], "none");
    assert_eq!(
        made.measure["added"],
        json!([
            { "part": "front", "features": ["seam_head_lugs", "seam_screw_holes", "seam_pins"] },
            { "part": "rear", "features": ["seam_insert_lugs", "seam_inserts", "seam_pin_holes"] }
        ])
    );
    assert_eq!(
        made.measure["buy"],
        json!([{ "what": "screw", "size": "M3x10", "count": 2 },
               { "what": "heat_insert", "size": "M3x5.7", "count": 2 }])
    );
    assert_eq!(
        made.measure["fit_sources"],
        json!(["default:bambu-lab-p1s/pla"])
    );
    // F-501: a default table is flagged once for each part.
    let flags: Vec<_> = made
        .warnings
        .iter()
        .filter(|w| w.code == "FIT_UNCALIBRATED")
        .map(|w| (w.part.as_deref().unwrap(), w.feature.as_deref().unwrap()))
        .collect();
    assert_eq!(
        flags,
        [("front", "seam_screw_holes"), ("rear", "seam_inserts")]
    );

    // The graph keeps the layout and the fit class; the pins and their holes
    // are the same places, seen from either side.
    let find = |part: &str, id: &str| {
        let all = features(&path, part);
        all.into_iter().find(|f| f["id"] == id).unwrap()
    };
    let (pins, holes) = (find("front", "seam_pins"), find("rear", "seam_pin_holes"));
    assert_eq!(pins["diameter"], holes["diameter"]);
    assert_eq!(pins["length"], holes["length"]);
    assert_eq!(
        (&pins["fit"], &holes["fit"]),
        (&json!("sliding"), &json!("sliding"))
    );
    for (pin, hole) in pins["at"]
        .as_array()
        .unwrap()
        .iter()
        .zip(holes["at"].as_array().unwrap())
    {
        let mm = |v: &Value| -> f64 {
            v.as_str()
                .unwrap()
                .strip_suffix(" mm")
                .unwrap()
                .parse()
                .unwrap()
        };
        assert_eq!(pin["id"], hole["id"]);
        assert_eq!(mm(&pin["at"][0]), mm(&hole["at"][0]));
        assert_eq!(mm(&pin["at"][1]), -mm(&hole["at"][1]));
    }
    // Every feature has a reason of its own (rule 6).
    let state = path.transactions().state();
    for (part, ids) in [("front", 3), ("rear", 3)] {
        let all = features(&path, part);
        assert_eq!(all.len(), ids);
        for feature in all {
            let record = state.intent(feature["intent"].as_str().unwrap()).unwrap();
            assert_eq!(record.text, "Holds the floor together");
            assert_eq!(record.feature.as_deref(), feature["id"].as_str());
        }
    }

    assert_eq!(path.transactions().undo_labels().count(), steps + 1);
    let revision = path.transactions().revision();
    path.undo(
        Actor::User,
        revision,
        AT,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    )
    .unwrap();
    assert!(features(&path, "front").is_empty() && features(&path, "rear").is_empty());
}

#[test]
fn a_bow_tie_brings_its_key_as_a_part_of_its_own() {
    let mut path = plates(Made::OnDefaults, &Kernel::default());
    let made = hand(
        &mut path,
        "add_joint",
        seam("bow_tie", json!({ "count": 2 })),
    );
    assert!(made.ok, "{:?}", made.error);
    assert_eq!(
        made.measure["print"],
        json!([{ "part": "seam_key", "count": 2 }])
    );
    let key = path.transactions().state().part("seam_key").unwrap();
    assert_eq!(key["features"].as_array().unwrap().len(), 2);
    // Its id is taken now, so the same joint again needs another one.
    let mut again = seam("bow_tie", json!({}));
    again["id"] = json!("seam");
    let err = error(hand(&mut path, "add_joint", again));
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.field.as_deref(), Some("id"), "{}", err.message);
}

#[test]
fn a_calibrated_table_gives_the_fit_without_a_flag() {
    let mut path = plates(Made::Calibrated, &Kernel::default());
    let made = hand(&mut path, "add_joint", seam("lap", json!({})));
    assert!(made.ok, "{:?}", made.error);
    assert!(made.warnings.is_empty(), "{:?}", made.warnings);
    assert_eq!(
        made.measure["fit_sources"],
        json!(["calibrated:bambu-lab-p1s/pla"])
    );
}

/// A part of a joint is a feature like any other: `set_feature` changes one
/// side of it, and the core keeps the rules of its shape.
#[test]
fn one_side_of_a_joint_can_be_changed_by_itself() {
    let mut path = plates(Made::OnDefaults, &Kernel::default());
    assert!(hand(&mut path, "add_joint", seam("lap", json!({}))).ok);
    let set = |fields: Value| json!({ "part": "rear", "id": "seam_socket", "set": fields });
    let changed = hand(&mut path, "set_feature", set(json!({ "fit": "loose" })));
    assert!(changed.ok, "{:?}", changed.error);
    let socket = &features(&path, "rear")[0];
    assert_eq!(socket["fit"], "loose");
    assert_eq!(socket["shape"], "lap");
    let err = error(hand(&mut path, "set_feature", set(json!({ "wall_mm": 2 }))));
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert!(err.message.contains("takes no wall"), "{}", err.message);
}

#[test]
fn a_joint_that_does_not_fit_is_refused_with_the_reason() {
    let kernel = Kernel::default();
    let mut path = plates(Made::OnDefaults, &kernel);
    for (kind, fields, field, says) in [
        ("v_guide", json!({}), "kind", "needs a cut at least"),
        ("finger", json!({ "count": 12 }), "kind", "no room for"),
        ("lap", json!({ "count": 2 }), "count", "takes no count"),
        (
            "pins",
            json!({ "screw": "M3" }),
            "screw",
            "only a screw_flange",
        ),
        ("screw_flange", json!({ "screw": "M99" }), "screw", "M99"),
        (
            "pins",
            json!({ "b": { "part": "front", "face": "base.end" } }),
            "b.face",
            "a joint connects two pieces",
        ),
        (
            "pins",
            json!({ "b": { "part": "roof", "face": "base.end" } }),
            "b.part",
            "there is no part \"roof\"",
        ),
    ] {
        let err = error(hand(&mut path, "add_joint", seam(kind, fields.clone())));
        assert_eq!(err.code, ErrorCode::InvalidInput, "{kind} {fields}");
        assert_eq!(err.field.as_deref(), Some(field), "{kind}: {}", err.message);
        assert!(err.message.contains(says), "{kind}: {}", err.message);
    }
    assert!(features(&path, "front").is_empty() && features(&path, "rear").is_empty());

    // Without a target there is no fit table to take a clearance from.
    let mut untargeted = plates(Made::Untargeted, &kernel);
    for (tool, input) in [
        ("add_joint", seam("lap", json!({}))),
        ("suggest_joints", pieces()),
    ] {
        let err = error(if tool == "add_joint" {
            hand(&mut untargeted, tool, input)
        } else {
            read(&mut untargeted, tool, &input)
        });
        assert_eq!(err.field.as_deref(), Some("a.part"));
        assert!(err.message.contains("set_target"), "{}", err.message);
    }
}

#[test]
fn a_face_the_worker_cannot_measure_is_the_pieces_fault_and_no_joint_is_built() {
    let kernel = Kernel::default();
    let mut path = plates(Made::OnDefaults, &kernel);
    let mut ask = |answer: Result<Value, ToolError>| {
        *kernel.instead.lock().unwrap() = Some(answer);
        error(read(&mut path, "suggest_joints", &pieces()))
    };
    let err = ask(Err(ToolError::new(
        ErrorCode::KernelFailed,
        "the face base.start is not flat",
    )));
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.field.as_deref(), Some("a.face"));
    assert!(err.message.contains("is not flat"), "{}", err.message);
    // A name that is gone stays what it is, so the model can look it up.
    let err = ask(Err(ToolError::new(
        ErrorCode::RefNotFound,
        "no feature made a face with this name",
    )
    .at_reference("base.start")));
    assert_eq!(err.code, ErrorCode::RefNotFound);
    assert_eq!(err.part.as_deref(), Some("front"));
    // An answer without its fields breaks the worker's protocol.
    let err = ask(Ok(json!({ "outline": { "loops_mm": [] } })));
    assert_eq!(err.code, ErrorCode::WorkerCrashed);
}

//! ACW-101 (F-900, AD-17, AD-18): `accept_warning@1` on the command path.
//! The user accepts a warning of a print check; a failure stays one. It is
//! one undo step, no model may call it, and it holds for that finding
//! alone: a worse value, a new face or another target brings it back.
//!
//! ACW-281 (F-900, F-504): `print_with_supports@1` says of the whole part that
//! it prints with supports. That covers what supports hold, also a place that
//! starts in mid-air, and nothing else.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use acw_checks::{Check, Status};
use acw_core::rebuild::part_version;
use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_tools::geometry::FileLabel;
use acw_tools::tools::submit_plan::SubmitPlanInput;
use acw_tools::verify::{self, Depth};
use acw_tools::{
    Actor, CommandPath, Confirmation, Context, CoreExecutor, Envelope, ErrorCode, Geometry,
    MemoryLog, Phase, Registry, Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-23T10:00:00Z";
const PLA: &str = "bambu_lab_p1s_0_4_stainless_steel_textured_pei_pla";
const SUPPORTS: &str = "Print it with supports";

/// A stand-in for the worker: a round plate whose thickness decides what
/// its checks find ([`Worker::check`]).
struct Worker;

fn thickness(request: &Value) -> f64 {
    request["features"][1]["distance_mm"].as_f64().unwrap()
}

impl Geometry for Worker {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let t = thickness(request);
        if t == 99.0 {
            return Err(
                ToolError::new(ErrorCode::KernelFailed, "the extrude fails").at_feature("body")
            );
        }
        let circle = &request["features"][0]["entities"][0]["circle"];
        // Any other outline is as wide as the widest disc.
        let r = circle["d_mm"].as_f64().unwrap_or(250.0) / 2.0;
        Ok(
            json!({ "features": [], "bodies": { "main": { "volume_mm3": 100.0 * t,
            "bbox_mm": { "min": [-r, -r, 0.0], "max": [r, r, t] } } } }),
        )
    }

    /// At 4 mm the ledge leans out by 60 degrees and a rib is 0.6 mm thick.
    /// At 5 mm the ledge is steeper, at 3 mm flatter; at 6 mm the nose hangs
    /// over too; at 7 mm a tooth starts in mid-air; at 8 mm nothing is wrong;
    /// at 9 mm a hole on its side joins the ledge, at 10 mm a face no
    /// feature named.
    fn check(&mut self, request: &Value) -> Result<Value, ToolError> {
        let t = thickness(request);
        if t == 98.0 {
            return Err(ToolError::new(ErrorCode::WorkerCrashed, "it is gone"));
        }
        let (angle, over): (f64, &[&str]) = match t {
            3.0 => (50.0, &["ledge.start"]),
            5.0 => (75.0, &["ledge.start"]),
            6.0 => (60.0, &["ledge.start", "nose.start"]),
            8.0 => (0.0, &[]),
            _ => (60.0, &["ledge.start"]),
        };
        let islands: &[&str] = if t == 7.0 { &["tooth.start"] } else { &[] };
        let holes: &[&str] = if t == 9.0 { &["bore.side[c]"] } else { &[] };
        let (thinnest, ribs): (f64, &[&str]) = if t == 8.0 {
            (4.0, &[])
        } else {
            (0.6, &["rib.side[a]"])
        };
        Ok(json!({
            "overhang": { "angle_deg": angle, "faces": over, "unnamed": u32::from(t == 10.0) },
            "horizontal_hole": { "widest_mm": if t == 9.0 { json!(13.0) } else { json!(null) },
                                 "faces": holes, "unnamed": 0 },
            "bridge": { "longest_mm": null, "faces": [], "unnamed": 0 },
            "island": { "count": islands.len(), "faces": islands, "unnamed": 0 },
            "trapped_volume": { "count": 0, "faces": [], "unnamed": 0 },
            "min_wall": { "thinnest_mm": thinnest, "faces": ribs, "unnamed": 0 },
            "smallest_feature": { "thinnest_mm": thinnest, "faces": [], "unnamed": 0 }
        }))
    }

    fn export_for_slicer(
        &mut self,
        _: &Value,
        _: &Value,
        label: &FileLabel,
    ) -> Result<acw_tools::tools::export::Exported, ToolError> {
        Ok(acw_tools::tools::export::Exported {
            file: format!("exports/{}-{}-print.3mf", label.name, label.version),
            version: label.version.clone(),
            bytes: 10,
            triangles: Some(12),
            volume_mm3: Some(1000.0),
            outline: None,
        })
    }
}

/// A round plate `d` across, 20 mm, of thickness `t`, 4 mm, made for PLA on
/// a P1S.
fn made_for_pla() -> CommandPath {
    plate("4 mm")
}

/// The same plate, `thickness` thick from the start.
fn plate(thickness: &str) -> CommandPath {
    let graph = json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"], "aliases": {},
        "features": [
            { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "d" } }] },
            { "type": "extrude", "id": "body", "intent": "i-1", "profile": "outline",
              "distance": "t", "operation": "new" },
        ]
    });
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
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Worker),
        Transactions::new(state, 1),
    );
    set_material(&mut path, "pla");
    path
}

/// The user's own change, with their click on the confirmation.
fn hand(path: &mut CommandPath, tool: &str, input: &Value) -> Envelope {
    let confirmation = path
        .registry()
        .check(&Context::user(), tool, input)
        .ok()
        .map(|checked| Confirmation::user_clicked(&checked));
    let revision = path.transactions().revision();
    let envelope = path.hand(
        Request {
            tool,
            input,
            confirmation: confirmation.as_ref(),
            at: AT,
        },
        "An edit",
        revision,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    );
    if envelope.ok {
        path.registry().conforms(tool, &envelope).unwrap();
    }
    envelope
}

fn set_material(path: &mut CommandPath, material: &str) {
    let target = json!({ "printer": "bambu-lab-p1s", "material": material });
    let set = hand(path, "set_target", &target);
    assert!(set.ok, "{set:?}");
}

fn set(path: &mut CommandPath, name: &str, value: &str) {
    let edit = hand(
        path,
        "set_parameter",
        &json!({ "name": name, "value": value }),
    );
    assert!(edit.ok, "{edit:?}");
}

fn accept(path: &mut CommandPath, check: &str) -> Envelope {
    let input = json!({ "part": "plate", "check": check, "reason": SUPPORTS });
    hand(path, "accept_warning", &input)
}

/// The checks whose warning is accepted on the plate as it is now.
fn accepted(path: &mut CommandPath) -> Vec<Check> {
    let checked = path.part_checks("plate", &Check::ALL, true).unwrap();
    checked.accepted.iter().map(|a| a.check).collect()
}

/// The code, the field and the words of a refusal.
fn refused(envelope: &Envelope) -> (ErrorCode, &str, &str) {
    let err = envelope.error.as_ref().unwrap();
    (
        err.code,
        err.field.as_deref().unwrap_or_default(),
        &err.message,
    )
}

fn undo(path: &mut CommandPath) {
    let revision = path.transactions().revision();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    path.undo(Actor::User, revision, AT, &mut sinks).unwrap();
}

fn graph(path: &CommandPath) -> &Value {
    path.transactions().state().part("plate").unwrap()
}

fn version(path: &CommandPath) -> String {
    let model = path.transactions().state();
    part_version(model, "plate", &model.params().evaluate())
        .unwrap()
        .unwrap()
}

#[test]
fn the_user_accepts_a_warning_in_one_step_that_undo_takes_back() {
    let mut path = made_for_pla();
    path.part_checks("plate", &Check::ALL, true).unwrap();
    let (before, was) = (path.transactions().state().clone(), version(&path));
    let envelope = accept(&mut path, "overhang");
    assert!(envelope.ok, "{envelope:?}");
    let finding = json!({ "check": "overhang", "status": "warn", "angle_deg": 60.0,
        "limit_deg": 45.0, "faces": ["ledge.start"] });
    let measure = json!({ "check": "overhang", "target": PLA, "accepted": true,
        "finding": finding });
    assert_eq!(Value::Object(envelope.measure), measure);
    assert_eq!(envelope.affected, ["plate"]);

    // The project keeps the check, the target, the faces, the value and the
    // reason. It is no geometry, so the version stays (AD-14).
    assert_eq!(
        graph(&path)["accepted"],
        json!([{ "check": "overhang", "target": PLA, "reason": SUPPORTS,
            "found": { "angle_deg": 60.0, "limit_deg": 45.0, "faces": ["ledge.start"] } }])
    );
    assert_eq!(version(&path), was);

    // The check still warns; the other warning is not accepted with it.
    let checked = path.part_checks("plate", &Check::ALL, false).unwrap();
    assert!(checked.waiting.is_empty(), "nothing is checked again");
    assert_eq!(checked.checks.results[0].status, Status::Warn);
    let [covered] = &checked.accepted[..] else {
        panic!("{:?}", checked.accepted);
    };
    assert_eq!(covered.check, Check::Overhang);
    assert_eq!(covered.reason.as_deref(), Some(SUPPORTS));

    undo(&mut path);
    assert_eq!(path.transactions().state(), &before);
    assert!(accepted(&mut path).is_empty());
}

/// AD-18: a model that accepts a warning would pass its own work.
#[test]
fn no_model_may_accept_a_warning() {
    let mut path = made_for_pla();
    let input = json!({ "part": "plate", "check": "overhang" });
    let based_on = path.transactions().revision();
    let mut log = MemoryLog::default();
    for ctx in [Context::agent(Phase::Act), Context::mcp_client()] {
        assert!(
            !path
                .registry()
                .offered(&ctx)
                .iter()
                .any(|s| s.name == "accept_warning")
        );
        let checked = path.registry().check(&ctx, "accept_warning", &input);
        assert_eq!(checked.err().unwrap().code, ErrorCode::Denied);
        path.begin(&ctx, based_on, AT, &mut log).unwrap();
        let request = Request {
            tool: "accept_warning",
            input: &input,
            confirmation: None,
            at: AT,
        };
        let envelope = path.call(&ctx, request, &mut log);
        assert_eq!(refused(&envelope).0, ErrorCode::Denied);
        path.reject(&ctx, AT, &mut log).unwrap();
    }
    assert!(accepted(&mut path).is_empty());
}

#[test]
fn it_holds_for_that_finding_alone() {
    let mut path = made_for_pla();
    assert!(accept(&mut path, "overhang").ok);
    assert_eq!(accepted(&mut path), [Check::Overhang]);
    for (t, why, holds) in [
        ("3 mm", "a flatter ledge is no worse", true),
        ("5 mm", "a steeper one is", false),
        ("6 mm", "the nose is new", false),
        ("8 mm", "nothing hangs over", false),
        // An edit elsewhere keeps it: the ledge is as it was.
        ("9 mm", "the hole is another check's", true),
        ("10 mm", "a face without a name is new", false),
        ("4 mm", "back as it was", true),
    ] {
        set(&mut path, "t", t);
        assert_eq!(accepted(&mut path) == [Check::Overhang], holds, "{why}");
    }

    // Another target is another question, and back on this one it holds.
    set_material(&mut path, "petg");
    assert!(accepted(&mut path).is_empty());
    assert!(accept(&mut path, "overhang").ok);
    assert_eq!(accepted(&mut path), [Check::Overhang]);
    assert_eq!(graph(&path)["accepted"].as_array().unwrap().len(), 2);
    set_material(&mut path, "pla");
    assert_eq!(accepted(&mut path), [Check::Overhang]);
}

/// A worse finding the user accepts takes the old one's place.
#[test]
fn accepting_again_replaces_what_was_accepted() {
    let mut path = made_for_pla();
    assert!(accept(&mut path, "overhang").ok);
    assert!(accept(&mut path, "min_wall").ok);
    set(&mut path, "t", "5 mm");
    assert_eq!(accepted(&mut path), [Check::MinWall]);
    let again = json!({ "part": "plate", "check": "overhang" });
    assert!(hand(&mut path, "accept_warning", &again).ok);
    assert_eq!(accepted(&mut path), [Check::Overhang, Check::MinWall]);
    let entries = graph(&path)["accepted"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    let overhang = entries.iter().find(|e| e["check"] == "overhang").unwrap();
    assert_eq!(overhang["found"]["angle_deg"], 75.0);
    assert_eq!(overhang.get("reason"), None);
}

#[test]
fn only_a_warning_can_be_accepted() {
    let mut path = made_for_pla();
    let says = |path: &mut CommandPath, check: &str, field: &str, words: &str| {
        let envelope = accept(path, check);
        let (code, at, message) = refused(&envelope);
        assert_eq!((code, at), (ErrorCode::InvalidInput, field), "{message}");
        assert!(message.contains(words), "{message}");
        assert_eq!(graph(path).get("accepted"), None);
    };
    // One that passes, one that only notes and was not asked for.
    says(&mut path, "bridge", "check", "no warning to accept");
    says(&mut path, "sharp_corner", "check", "no warning to accept");

    // A failure does not print, whichever check gives it.
    set(&mut path, "t", "7 mm");
    says(&mut path, "island", "check", "fails");
    set(&mut path, "d", "300 mm");
    says(&mut path, "build_volume", "check", "fails");
    set(&mut path, "d", "20 mm");

    // A check that could not run has no finding, and neither has a part
    // that does not rebuild.
    set(&mut path, "t", "98 mm");
    let crashed = accept(&mut path, "overhang");
    assert_eq!(refused(&crashed).0, ErrorCode::WorkerCrashed);
    let broken = accept(&mut plate("99 mm"), "overhang");
    assert_eq!(refused(&broken).0, ErrorCode::InvalidInput);
    assert!(refused(&broken).2.contains("does not rebuild"));

    let nobody = json!({ "part": "lid", "check": "overhang" });
    let envelope = hand(&mut path, "accept_warning", &nobody);
    assert_eq!(refused(&envelope).1, "part");
}

/// F-802: a box in the way of an exclusion zone is a warning, so it can be
/// accepted. The check sees the box alone, and a square in it reaches the
/// corner a disc clears, so any edit asks again.
#[test]
fn a_zone_of_the_plate_can_be_accepted_for_the_part_as_it_is() {
    let mut path = made_for_pla();
    set(&mut path, "d", "250 mm");
    let envelope = accept(&mut path, "build_volume");
    assert!(envelope.ok, "{envelope:?}");
    let zone_accepted = |path: &mut CommandPath| accepted(path).contains(&Check::BuildVolume);
    assert!(zone_accepted(&mut path));
    let outline = graph(&path)["accepted"][0]["outline"].clone();
    assert_eq!(outline, version(&path));

    // The box is the same, the outline is not.
    let square = json!({ "part": "plate", "id": "outline", "upsert": [{ "id": "c",
        "rect": { "centre_mm": [0, 0], "length_mm": 250, "width_mm": 250 } }] });
    let edit = hand(&mut path, "edit_sketch", &square);
    assert!(edit.ok, "{edit:?}");
    assert!(!zone_accepted(&mut path));
    undo(&mut path);
    assert!(zone_accepted(&mut path));

    // Neither is it for a part that lies another way.
    let over = json!({ "part": "plate", "up": "-Z" });
    let laid = hand(&mut path, "set_orientation", &over);
    assert!(laid.ok, "{laid:?}");
    assert!(!zone_accepted(&mut path));
}

#[test]
fn the_user_takes_an_acceptance_back() {
    let mut path = made_for_pla();
    let withdraw = json!({ "part": "plate", "check": "overhang", "withdraw": true });
    let envelope = hand(&mut path, "accept_warning", &withdraw);
    let (code, field, message) = refused(&envelope);
    assert_eq!((code, field), (ErrorCode::InvalidInput, "check"));
    assert!(message.contains("nothing to take back"), "{message}");

    assert!(accept(&mut path, "overhang").ok);
    let envelope = hand(&mut path, "accept_warning", &withdraw);
    assert!(envelope.ok, "{envelope:?}");
    let measure = json!({ "check": "overhang", "target": PLA, "accepted": false });
    assert_eq!(Value::Object(envelope.measure), measure);
    // The field goes with its last entry (Appendix B, section 2).
    assert_eq!(graph(&path).get("accepted"), None);
    assert!(accepted(&mut path).is_empty());

    // A reason says why a warning is accepted, not why it is not.
    let both = json!({ "part": "plate", "check": "overhang", "withdraw": true,
        "reason": SUPPORTS });
    let envelope = hand(&mut path, "accept_warning", &both);
    assert_eq!(refused(&envelope).1, "reason");
}

/// AD-18: Verify's `checks_pass` fails on a warning, and holds once the
/// user accepted each one.
#[test]
fn verify_passes_a_warning_only_the_user_accepted() {
    let mut path = made_for_pla();
    let plan: SubmitPlanInput = serde_json::from_value(json!({
        "steps": ["A plate"],
        "assertions": [{ "id": "checks", "kind": "checks_pass", "part": "plate" }]
    }))
    .unwrap();
    let verdict = |path: &mut CommandPath| {
        let check = path.verify(&plan, Depth::Full, None).checks.remove(0);
        (check.status, check.detail.unwrap_or_default())
    };
    let (status, said) = verdict(&mut path);
    assert_eq!(status, verify::Status::Failed);
    assert!(said.contains("overhang warns") && said.contains("min_wall warns"));

    assert!(accept(&mut path, "overhang").ok);
    let (status, said) = verdict(&mut path);
    assert_eq!(status, verify::Status::Failed);
    assert!(!said.contains("overhang"), "{said}");

    assert!(accept(&mut path, "min_wall").ok);
    let (status, said) = verdict(&mut path);
    assert_eq!(status, verify::Status::Passed);
    assert_eq!(
        said,
        "overhang warns: 60.0 degrees from the vertical, past 45.0, on ledge.start, accepted by \
         the user; min_wall warns: 0.60 mm, under 0.84 mm, on rib.side[a], accepted by the user"
    );

    // What a build makes worse is not accepted.
    set(&mut path, "t", "5 mm");
    assert_eq!(verdict(&mut path).0, verify::Status::Failed);
}

/// The assistant sees which warnings hold nothing any more, and the file
/// for the slicer says to turn supports on.
#[test]
fn the_checks_and_the_slicer_file_say_what_was_accepted() {
    let mut path = made_for_pla();
    let read = |path: &mut CommandPath, tool: &str| {
        let envelope = hand(path, tool, &json!({ "part": "plate" }));
        assert!(envelope.ok, "{envelope:?}");
        envelope.measure
    };
    // Whether to turn them on, and the threshold angle to set there.
    let supports = |path: &mut CommandPath| {
        let file = read(path, "export_slicer_3mf");
        let angle = file.get("support_angle_deg").cloned();
        file.get("supports").cloned().zip(angle)
    };
    assert_eq!(read(&mut path, "check_printability").get("accepted"), None);
    assert_eq!(supports(&mut path), None);

    // Support does not help a thin wall.
    assert!(accept(&mut path, "min_wall").ok);
    let checked = read(&mut path, "check_printability");
    assert_eq!(checked["accepted"], json!(["min_wall"]));
    assert_eq!(supports(&mut path), None);

    assert!(accept(&mut path, "overhang").ok);
    let checked = read(&mut path, "check_printability");
    assert_eq!(checked["accepted"], json!(["overhang", "min_wall"]));
    assert_eq!(supports(&mut path), Some((json!(true), json!(44))));

    // The ledge is gone, and with it the need, though the entry stays.
    set(&mut path, "t", "8 mm");
    assert_eq!(supports(&mut path), None);
}

/// The user prints the plate with supports, or takes that back.
fn with_supports(path: &mut CommandPath, supports: bool) -> Envelope {
    let input = json!({ "part": "plate", "supports": supports });
    hand(path, "print_with_supports", &input)
}

/// ACW-281: a part printed with supports has no open finding left that
/// supports hold, also no place that starts in mid-air, whatever it measures.
/// One undo takes the word back.
#[test]
fn supports_answer_for_all_that_they_hold() {
    let mut path = made_for_pla();
    set(&mut path, "t", "7 mm");
    let before = path.transactions().state().clone();
    let was = version(&path);
    let envelope = with_supports(&mut path, true);
    assert!(envelope.ok, "{envelope:?}");
    let measure = json!({ "supports": true, "parts": ["plate"] });
    assert_eq!(Value::Object(envelope.measure), measure);
    assert_eq!(envelope.affected, ["plate"]);
    // It is no geometry, so the version stays (AD-14).
    assert_eq!(graph(&path)["supports"], json!(true));
    assert_eq!(version(&path), was);

    // The findings stay what they are, and readable.
    let checked = path.part_checks("plate", &Check::ALL, true).unwrap();
    let status = |check: Check| {
        let mut results = checked.checks.results.iter();
        results.find(|r| r.check == check).unwrap().status
    };
    assert_eq!(status(Check::Island), Status::Fail);
    assert_eq!(status(Check::Overhang), Status::Warn);
    let covered: Vec<_> = checked
        .accepted
        .iter()
        .map(|a| (a.check, a.whole_part))
        .collect();
    assert_eq!(covered, [(Check::Overhang, true), (Check::Island, true)]);
    // A thin wall is as thin with supports.
    assert_eq!(accepted_of(&mut path), (2, Some(Status::Warn)));
    assert!(accept(&mut path, "min_wall").ok);
    assert_eq!(accepted_of(&mut path), (3, Some(Status::Note)));

    undo(&mut path);
    undo(&mut path);
    assert_eq!(path.transactions().state(), &before);
    assert!(accepted(&mut path).is_empty());
}

/// How many findings the user answered for, and the worst that is left.
fn accepted_of(path: &mut CommandPath) -> (usize, Option<Status>) {
    let checked = path.part_checks("plate", &Check::ALL, true).unwrap();
    let accepted: Vec<Check> = checked.accepted.iter().map(|a| a.check).collect();
    let worst = acw_checks::worst(&checked.checks.results, &accepted);
    (accepted.len(), worst)
}

/// The word is of the part and not of a finding, so it holds through edits,
/// for another material, and beside a warning the user accepted.
#[test]
fn the_word_holds_through_edits() {
    let mut path = made_for_pla();
    assert!(accept(&mut path, "overhang").ok);
    assert!(with_supports(&mut path, true).ok);
    // The warning keeps the reason the user gave for it.
    let checked = path.part_checks("plate", &Check::ALL, true).unwrap();
    assert_eq!(checked.accepted[0].reason.as_deref(), Some(SUPPORTS));
    assert!(!checked.accepted[0].whole_part);
    for (t, holds) in [
        ("5 mm", vec![Check::Overhang]),
        ("6 mm", vec![Check::Overhang]),
        ("7 mm", vec![Check::Overhang, Check::Island]),
        ("8 mm", vec![]),
        ("9 mm", vec![Check::Overhang, Check::HorizontalHole]),
    ] {
        set(&mut path, "t", t);
        assert_eq!(accepted(&mut path), holds, "{t}");
    }
    set_material(&mut path, "petg");
    let holds = [Check::Overhang, Check::HorizontalHole];
    assert_eq!(accepted(&mut path), holds);

    // Taken back, each counts again, and the field goes.
    let back = with_supports(&mut path, false);
    assert_eq!(back.measure["supports"], json!(false));
    assert_eq!(graph(&path).get("supports"), None);
    assert!(accepted(&mut path).is_empty());
}

#[test]
fn what_says_nothing_new_or_of_nobody_is_refused() {
    let mut path = made_for_pla();
    let says = |envelope: Envelope, field: &str, words: &str| {
        let (code, at, message) = refused(&envelope);
        assert_eq!((code, at), (ErrorCode::InvalidInput, field), "{message}");
        assert!(message.contains(words), "{message}");
    };
    says(with_supports(&mut path, false), "supports", "nobody said");
    assert!(with_supports(&mut path, true).ok);
    says(with_supports(&mut path, true), "supports", "already");
    let nobody = json!({ "part": "lid", "supports": true });
    let none = hand(&mut path, "print_with_supports", &nobody);
    says(none, "part", "there is no part");

    // What is bought is not printed.
    let bought = json!({ "part": "plate", "bought": true });
    assert!(hand(&mut path, "set_target", &bought).ok);
    let envelope = with_supports(&mut path, false);
    assert_eq!(refused(&envelope).1, "part");
}

/// The slicer file says to turn supports on where the part has a place for
/// them, and Verify and the checks count what they hold as answered for.
#[test]
fn a_part_printed_with_supports_says_so_everywhere() {
    let mut path = made_for_pla();
    set(&mut path, "t", "7 mm");
    assert!(accept(&mut path, "min_wall").ok);
    let plan: SubmitPlanInput = serde_json::from_value(json!({
        "steps": ["A plate"],
        "assertions": [{ "id": "checks", "kind": "checks_pass", "part": "plate" }]
    }))
    .unwrap();
    let verdict = |path: &mut CommandPath| {
        let check = path.verify(&plan, Depth::Full, None).checks.remove(0);
        (check.status, check.detail.unwrap_or_default())
    };
    let (status, said) = verdict(&mut path);
    assert_eq!(status, verify::Status::Failed);
    assert!(said.contains("island fails"), "{said}");

    assert!(with_supports(&mut path, true).ok);
    let (status, said) = verdict(&mut path);
    assert_eq!(status, verify::Status::Passed, "{said}");
    let says = "and the user prints the part with supports";
    assert_eq!(said.matches(says).count(), 2, "{said}");
    assert!(said.contains("min_wall warns") && said.contains("accepted by the user"));

    let plate = json!({ "part": "plate" });
    let checked = hand(&mut path, "check_printability", &plate);
    let all = json!(["overhang", "island", "min_wall"]);
    assert_eq!(checked.measure["accepted"], all);
    let file = hand(&mut path, "export_slicer_3mf", &plate);
    assert_eq!(file.measure["supports"], json!(true));
    // Nothing hangs over at 8 mm, so the slicer needs none.
    set(&mut path, "t", "8 mm");
    let file = hand(&mut path, "export_slicer_3mf", &plate);
    assert_eq!(file.measure.get("supports"), None);
}

/// AD-18: as with a warning, a model that could say it would pass its own
/// work.
#[test]
fn no_model_may_say_that_a_part_prints_with_supports() {
    let path = made_for_pla();
    let input = json!({ "part": "plate", "supports": true });
    for ctx in [Context::agent(Phase::Act), Context::mcp_client()] {
        let offered = path.registry().offered(&ctx);
        assert!(!offered.iter().any(|s| s.name == "print_with_supports"));
        let checked = path.registry().check(&ctx, "print_with_supports", &input);
        assert_eq!(checked.err().unwrap().code, ErrorCode::Denied);
    }
}

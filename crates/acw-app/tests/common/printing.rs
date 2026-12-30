//! `golden/printing` on the real geometry worker, for the tests of the print
//! checks and of the fixes for what they find.

// Each of these tests is a program of its own and uses a part of this one.
#![allow(dead_code)]

use acw_core::transaction::NoJournal;
use acw_tools::{Actor, CommandPath, Context, Envelope, FixCall, MemoryLog, Request, Sinks};
use serde_json::{Map, Value, json};

use crate::common::open;

pub const AT: &str = "2026-12-23T10:00:00Z";

/// `golden/printing` made for PLA on a P1S with a 0.4 mm nozzle.
pub fn printing(scratch: &std::path::Path) -> CommandPath {
    let mut path = open("printing", scratch);
    let target = json!({ "printer": "bambu-lab-p1s", "material": "pla" });
    let made = hand(&mut path, "set_target", &target);
    assert!(made.ok, "{made:?}");
    path
}

/// The user's own change, with their click.
pub fn hand(path: &mut CommandPath, tool: &str, input: &Value) -> Envelope {
    let click = path.user_clicked(&Context::user(), tool, input);
    let based_on = path.transactions().revision();
    path.hand(
        Request {
            tool,
            input,
            confirmation: click.as_ref(),
            at: AT,
        },
        "An edit",
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    )
}

/// What `check_printability` answers for `input`.
pub fn checked(path: &mut CommandPath, input: &Value) -> Map<String, Value> {
    let envelope = path.read(
        Request {
            tool: "check_printability",
            input,
            confirmation: None,
            at: AT,
        },
        &mut MemoryLog::default(),
    );
    path.registry()
        .conforms("check_printability", &envelope)
        .unwrap();
    assert!(envelope.ok, "{input}: {:?}", envelope.error);
    envelope.measure
}

/// The results of `measure` that found something, each with its status and
/// its faces.
pub fn found(measure: &Map<String, Value>) -> Vec<(String, String, Vec<String>)> {
    let text = |v: &Value| v.as_str().unwrap().to_owned();
    measure["results"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|result| result["status"] != "pass")
        .map(|result| {
            let faces = result["faces"].as_array().unwrap();
            (
                text(&result["check"]),
                text(&result["status"]),
                faces.iter().map(text).collect(),
            )
        })
        .collect()
}

/// One entry of [`found`].
pub fn finding(check: &str, status: &str, faces: &[&str]) -> (String, String, Vec<String>) {
    let faces = faces.iter().map(|&face| face.to_owned()).collect();
    (check.to_owned(), status.to_owned(), faces)
}

/// The number `key` of the result of `check`.
pub fn number(measure: &Map<String, Value>, check: &str, key: &str) -> f64 {
    let results = measure["results"].as_array().unwrap();
    let result = results.iter().find(|r| r["check"] == check).unwrap();
    result[key].as_f64().unwrap()
}

/// Makes `calls` as one change of the user's, named `label`.
pub fn make(path: &mut CommandPath, label: &str, calls: &[FixCall]) {
    let user = Context::user();
    let clicks: Vec<_> = calls
        .iter()
        .map(|call| path.user_clicked(&user, &call.tool, &call.input))
        .collect();
    let requests: Vec<Request<'_>> = calls
        .iter()
        .zip(&clicks)
        .map(|(call, click)| Request {
            tool: &call.tool,
            input: &call.input,
            confirmation: click.as_ref(),
            at: AT,
        })
        .collect();
    let based_on = path.transactions().revision();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    for made in path.hand_all(&requests, label, based_on, AT, &mut sinks) {
        assert!(made.ok, "{label}: {:?}", made.error);
    }
}

/// Takes the last change back.
pub fn undo(path: &mut CommandPath) {
    let based_on = path.transactions().revision();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    path.undo(Actor::User, based_on, AT, &mut sinks).unwrap();
}

/// Adds a part of a plate of 40 x 20 x 8 mm, and `features` of it.
pub fn plate(path: &mut CommandPath, part: &str, features: &[(&str, Value)]) {
    let outline =
        json!({ "id": "r", "rect": { "centre_mm": [20, 10], "length_mm": 40, "width_mm": 20 } });
    body(path, part, ("plate", "XY", 8, outline), features);
}

/// Adds a part with a body `(id, plane, distance_mm, outline)`, and
/// `features` of it.
pub fn body(
    path: &mut CommandPath,
    part: &str,
    (id, plane, distance_mm, outline): (&str, &str, u32, Value),
    features: &[(&str, Value)],
) {
    let mut calls = vec![
        ("create_part", json!({})),
        (
            "add_sketch",
            json!({ "id": "outline", "intent": "The body", "on": { "plane": plane },
                    "entities": [outline] }),
        ),
        (
            "add_extrude",
            json!({ "id": id, "intent": "The body", "profile": "outline",
                    "distance_mm": distance_mm, "operation": "new" }),
        ),
    ];
    calls.extend(features.iter().cloned());
    for (tool, mut input) in calls {
        input["part"] = json!(part);
        let made = hand(path, tool, &input);
        assert!(made.ok, "{part}: {tool}: {:?}", made.error);
    }
}

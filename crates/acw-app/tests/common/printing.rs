//! `golden/printing` on the real geometry worker, for the tests of the print
//! checks and of the fixes for what they find.

use acw_core::transaction::NoJournal;
use acw_tools::{CommandPath, Context, Envelope, MemoryLog, Request, Sinks};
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

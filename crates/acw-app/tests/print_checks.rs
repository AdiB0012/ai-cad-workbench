//! The print checks through the core on the real geometry worker (F-504):
//! each part of `golden/printing`, made for PLA on a P1S, gets the result
//! it was drawn for. For each limit there is a part that keeps it exactly
//! and one just past it.
//!
//! The tests need the geometry worker's Python in `ACW_PYTHON`, as those of
//! `rebuild.rs` do.

// Tests may unwrap (.claude/rules/rust.md).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use acw_core::transaction::NoJournal;
use acw_tools::{CommandPath, Context, MemoryLog, Request, Sinks};
use common::open;
use serde_json::{Map, Value, json};

const AT: &str = "2026-12-23T10:00:00Z";

/// `golden/printing` made for PLA on a P1S with a 0.4 mm nozzle.
fn printing(scratch: &std::path::Path) -> CommandPath {
    let mut path = open("printing", scratch);
    let target = json!({ "printer": "bambu-lab-p1s", "material": "pla" });
    let click = path.user_clicked(&Context::user(), "set_target", &target);
    let based_on = path.transactions().revision();
    let made = path.hand(
        Request {
            tool: "set_target",
            input: &target,
            confirmation: click.as_ref(),
            at: AT,
        },
        "Target",
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    );
    assert!(made.ok, "{made:?}");
    path
}

/// What `check_printability` answers for `input`.
fn checked(path: &mut CommandPath, input: &Value) -> Map<String, Value> {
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
fn found(measure: &Map<String, Value>) -> Vec<(String, String, Vec<String>)> {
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
fn finding(check: &str, status: &str, faces: &[&str]) -> (String, String, Vec<String>) {
    let faces = faces.iter().map(|&face| face.to_owned()).collect();
    (check.to_owned(), status.to_owned(), faces)
}

/// The number `key` of the result of `check`.
fn number(measure: &Map<String, Value>, check: &str, key: &str) -> f64 {
    let results = measure["results"].as_array().unwrap();
    let result = results.iter().find(|r| r["check"] == check).unwrap();
    result[key].as_f64().unwrap()
}

/// F-504, the acceptance of ACW-100: for each check, the part at the limit
/// passes every check, and the one just past it has that finding alone, by
/// the names of its faces.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn each_print_check_passes_at_its_limit_and_finds_what_is_past_it() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let over = [
        (
            "hole",
            vec![finding("horizontal_hole", "warn", &["bore.side[rim]"])],
        ),
        (
            "bridge",
            vec![finding("bridge", "warn", &["tunnel.side[t2]"])],
        ),
        (
            "overhang",
            vec![finding("overhang", "warn", &["arm.side[e2]"])],
        ),
        (
            "island",
            vec![finding("island", "fail", &["tooth.side[k0]"])],
        ),
        // The roof of the hollow is a bridge that is too long, and what
        // holds it while it prints stays inside.
        (
            "hollow",
            vec![
                finding("bridge", "warn", &["hollow.side[h2]"]),
                finding("trapped_volume", "warn", &["hollow.side[h2]"]),
            ],
        ),
        (
            "corner",
            vec![finding(
                "sharp_corner",
                "note",
                &["post.side[e2]", "post.side[e3]"],
            )],
        ),
    ];
    for (name, want) in over {
        let ok = checked(&mut path, &json!({ "part": format!("{name}_ok") }));
        assert_eq!(found(&ok), [], "{name}");
        assert!(!ok.contains_key("not_checked"), "{name}: {ok:?}");
        let past = checked(&mut path, &json!({ "part": format!("{name}_over") }));
        assert_eq!(found(&past), want, "{name}");
    }

    // The measured sizes, a hair either side of the limits.
    let close = |got: f64, want: f64| assert!((got - want).abs() < 1e-6, "{got} for {want}");
    for (part, check, key, value, limit) in [
        ("hole", "horizontal_hole", "value_mm", [6.35, 6.4], 6.35),
        ("bridge", "bridge", "value_mm", [10.0, 10.1], 10.0),
        (
            "overhang",
            "overhang",
            "angle_deg",
            [45.0, 46.123_303],
            45.0,
        ),
    ] {
        for (which, value) in ["ok", "over"].into_iter().zip(value) {
            let measure = checked(&mut path, &json!({ "part": format!("{part}_{which}") }));
            close(number(&measure, check, key), value);
            let limit_key = key.replace("value", "limit").replace("angle", "limit");
            close(number(&measure, check, &limit_key), limit);
        }
    }
}

/// F-504, the acceptance of ACW-100: the motor bracket of the app's review
/// has its bore named, and neither its screw holes nor anything else.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_motor_bracket_has_a_finding_for_its_bore_alone() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = printing(scratch.path());
    let bracket = checked(&mut path, &json!({ "part": "motor_bracket" }));
    let bore = [finding("horizontal_hole", "warn", &["bore.side[rim]"])];
    assert_eq!(found(&bracket), bore);
    assert!((number(&bracket, "horizontal_hole", "value_mm") - 13.0).abs() < 1e-6);
    // Nobody named its main load, so its corners are no question yet.
    let checks: Vec<&Value> = bracket["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|result| &result["check"])
        .collect();
    assert!(!checks.contains(&&json!("sharp_corner")), "{checks:?}");
    assert!(!bracket.contains_key("not_checked"));
    let asked = json!({ "part": "motor_bracket", "checks": ["sharp_corner"] });
    let corners = checked(&mut path, &asked);
    assert_eq!(corners["results"], json!([]));
    assert_eq!(corners["not_checked"][0]["check"], "sharp_corner");
}

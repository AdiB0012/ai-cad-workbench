//! ACW-206 (F-204, AD-18): `correct_checks` gives a check of the plan
//! another range or another face, under the rules the plan was held to. It
//! never drops a check.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use acw_tools::tools::correct_checks::CorrectedCheck;
use acw_tools::tools::submit_plan::{Assertion, SubmitPlanInput};
use acw_tools::{Context, ErrorCode, Phase, Registry};
use serde_json::{Value, json};

/// The checks the three builds of 2026-12-24 failed on, each beside one that
/// was right.
fn plan() -> SubmitPlanInput {
    serde_json::from_value(json!({
        "steps": ["Build it"],
        "assertions": [
            { "id": "length_x", "kind": "size", "part": "wishbone", "axis": "X",
              "min_mm": 74.9, "max_mm": 75.1 },
            { "id": "arm_hole_ok", "kind": "hole", "part": "upright", "feature": "arm_hole",
              "hole_kind": "clearance", "size": "M3" },
            { "id": "inset", "kind": "clearance", "part": "upright",
              "ref": "arm_hole[arm_c].wall", "to": "arm.side[outline.north]", "min_mm": 3.4 },
            { "id": "no_gap", "kind": "clearance", "part": "nose", "ref": "body.start",
              "to": "wall.end", "min_mm": 0, "max_mm": 0.01 },
            { "id": "eye", "kind": "hole", "part": "wishbone", "feature": "eyes",
              "hole_kind": "plain", "min_mm": 3.15, "max_mm": 3.25 },
            { "id": "front", "kind": "position", "part": "wheel", "place": "wheel_fl",
              "axis": "X", "min_mm": 149.9, "max_mm": 150.1 },
            { "id": "checks", "kind": "checks_pass", "part": "wishbone" },
            { "id": "fits", "kind": "fits_target", "part": "nose" },
            { "id": "free", "kind": "no_collisions", "min_mm": 2 },
            { "id": "whole", "kind": "can_be_assembled" }
        ]
    }))
    .unwrap()
}

fn correct(id: &str, fields: Value) -> Result<Value, String> {
    let mut input = json!({ "id": id, "reason": "I left out the eyes at both ends" });
    for (field, value) in fields.as_object().unwrap() {
        input[field] = value.clone();
    }
    let correction: CorrectedCheck = serde_json::from_value(input).unwrap();
    plan()
        .corrected(&correction)
        .map(|assertion: Assertion| serde_json::to_value(assertion).unwrap())
}

#[test]
fn a_range_is_replaced_whole_and_the_rest_stays() {
    assert_eq!(
        correct("length_x", json!({ "min_mm": 80.9, "max_mm": 81.1 })).unwrap(),
        json!({ "id": "length_x", "kind": "size", "part": "wishbone", "axis": "X",
                "min_mm": 80.9, "max_mm": 81.1 })
    );
    let least = correct("length_x", json!({ "min_mm": 80.9 })).unwrap();
    assert_eq!(least.get("max_mm"), None);
    // Where a part stands: only the range was wrong (ACW-186).
    assert_eq!(
        correct("front", json!({ "min_mm": -150.1, "max_mm": -149.9 })).unwrap(),
        json!({ "id": "front", "kind": "position", "part": "wheel", "place": "wheel_fl",
                "axis": "X", "min_mm": -150.1, "max_mm": -149.9 })
    );
    let eye = correct("eye", json!({ "min_mm": 3.9, "max_mm": 4.1 })).unwrap();
    assert_eq!((&eye["min_mm"], &eye["max_mm"]), (&json!(3.9), &json!(4.1)));
}

#[test]
fn a_distance_gets_another_face_or_the_middle_of_a_hole() {
    // The nose's back against a face that is the bulkhead's.
    assert_eq!(
        correct("no_gap", json!({ "to_part": "bulkhead" })).unwrap(),
        json!({ "id": "no_gap", "kind": "clearance", "part": "nose", "ref": "body.start",
                "to": "wall.end", "to_part": "bulkhead", "min_mm": 0.0, "max_mm": 0.01 })
    );
    let faces = correct("no_gap", json!({ "ref": "body.end", "to": "tip.start" })).unwrap();
    assert_eq!(
        (&faces["ref"], &faces["to"]),
        (&json!("body.end"), &json!("tip.start"))
    );
    // The upright's hole is 5 mm from the arm's end by its middle.
    let middle = json!({ "kind": "axis_distance", "min_mm": 4.95, "max_mm": 5.05 });
    let middle = correct("inset", middle).unwrap();
    assert_eq!(middle["kind"], "axis_distance");
    assert_eq!(middle["ref"], "arm_hole[arm_c].wall");
    // The part of the check itself is no other part.
    let why = correct("no_gap", json!({ "to_part": "nose" })).unwrap_err();
    assert!(why.contains("as the plan has it"), "{why}");
}

#[test]
fn a_correction_follows_the_rules_of_a_plan() {
    for (id, fields, says) in [
        // AD-04: a range to the wall of a hole the app sizes is a guess, in
        // a correction too.
        (
            "inset",
            json!({ "min_mm": 3.0, "max_mm": 3.2 }),
            "axis_distance",
        ),
        (
            "arm_hole_ok",
            json!({ "min_mm": 3.7, "max_mm": 3.9 }),
            "only a plain hole",
        ),
        (
            "length_x",
            json!({ "min_mm": 81.1, "max_mm": 80.9 }),
            "above max_mm",
        ),
        ("no_gap", json!({ "max_mm": 1 }), "needs min_mm"),
        // A field of another kind of check.
        ("length_x", json!({ "ref": "arm.end" }), "does not belong"),
        (
            "length_x",
            json!({ "kind": "axis_distance" }),
            "only a clearance",
        ),
        ("front", json!({ "ref": "bore.wall" }), "does not belong"),
        // What collides does so whatever the plan says (F-112).
        ("free", json!({ "min_mm": 0 }), "move the parts"),
        ("whole", json!({ "min_mm": 1 }), "cannot be put in"),
        // Nothing to correct: neither a range nor a face.
        ("checks", json!({ "min_mm": 1 }), "Only the user can accept"),
        ("fits", json!({ "max_mm": 256 }), "fix the part"),
        ("length_x", json!({}), "as the plan has it"),
        (
            "length_x",
            json!({ "min_mm": 74.9, "max_mm": 75.1 }),
            "as the plan has it",
        ),
        // The core's own checks are not in the plan.
        ("reach", json!({ "min_mm": 1 }), "its checks are length_x"),
    ] {
        let why = correct(id, fields.clone()).unwrap_err();
        assert!(why.contains(says), "{id} {fields}: {why}");
    }
}

#[test]
fn a_call_names_each_check_once_and_says_why() {
    let registry = Registry::new();
    let act = Context::agent(Phase::Act);
    let call = |input: Value| registry.check(&act, "correct_checks", &input).map(|_| ());
    let one = json!({ "id": "a", "min_mm": 1, "reason": "I added it up wrong" });
    assert!(call(json!({ "checks": [one] })).is_ok());
    for (input, field) in [
        (json!({ "checks": [] }), "checks"),
        (json!({ "checks": [one, one] }), "checks[1].id"),
        (
            json!({ "checks": [{ "id": "a", "min_mm": 1 }] }),
            "checks[0]",
        ),
        (
            json!({ "checks": [{ "id": "a", "drop": true, "reason": "I do not need it" }] }),
            "checks[0]",
        ),
    ] {
        let err = call(input.clone()).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{input}");
        assert!(
            err.field.as_deref().unwrap_or_default().starts_with(field),
            "{input}: {err:?}"
        );
    }
    // Only the act phase has a build whose plan can be corrected.
    let input = json!({ "checks": [one] });
    for ctx in [
        Context::agent(Phase::Clarify),
        Context::agent(Phase::Plan),
        Context::user(),
        Context::mcp_client(),
    ] {
        let Err(err) = registry.check(&ctx, "correct_checks", &input) else {
            panic!("{ctx:?} has no build");
        };
        assert_eq!(err.code, ErrorCode::Denied);
        assert!(err.message.contains("act phase"), "{}", err.message);
    }
}

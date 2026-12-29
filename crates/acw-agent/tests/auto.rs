//! What Auto picks (F-215, ACW-239): Assistant for a simple task and Agent
//! for a complex one, by the plan and not by the words of the request.

#![allow(clippy::unwrap_used)]

use acw_agent::mode::{LONG_PLAN, Mode, Why, pick};
use acw_agent::{Limits, MAX_TOOL_CALLS, PlanInput};
use serde_json::{Value, json};

/// A plan of stages with these calls each; without stages for one number.
fn plan(calls: &[u32]) -> PlanInput {
    let mut plan = json!({
        "steps": ["Build it"],
        "assertions": [
            { "id": "long", "kind": "size", "part": "one", "axis": "X", "min_mm": 1 }
        ]
    });
    match calls {
        [whole] => plan["call_count"] = json!(whole),
        stages => {
            plan["stages"] = stages
                .iter()
                .enumerate()
                .map(|(n, calls)| {
                    json!({ "id": format!("stage_{n}"), "builds": "A piece", "call_count": calls })
                })
                .collect();
        }
    }
    serde_json::from_value(plan).unwrap()
}

/// Example requests with the plans they lead to: the calls are those of the
/// evaluation's reference solutions, or of builds of that size.
#[test]
fn auto_goes_by_how_complex_the_task_is() {
    let examples: [(&str, &[u32], Why); 14] = [
        ("Make the holes of the plate 3.4 mm.", &[1], Why::OnePiece),
        ("A bracket for a servo.", &[9], Why::OnePiece),
        ("A box with a lid.", &[7, 6], Why::Short),
        ("A wheel and the axle it turns on.", &[8, 6], Why::Short),
        ("The floor of the car.", &[18], Why::OnePiece),
        (
            "A tray around a battery, a motor and a receiver.",
            &[20],
            Why::OnePiece,
        ),
        ("Three spacers in three heights.", &[3, 3, 3], Why::Short),
        (
            "A hinge of two halves with its pin.",
            &[9, 9, 4],
            Why::Short,
        ),
        // A build of 83 calls in one piece, 2026-12-23: long, but nothing
        // splits it. The user can still ask for stages on the card.
        ("A watering can.", &[83], Why::OnePiece),
        (
            "A watering can, body, spout and handle.",
            &[30, 32, 21],
            Why::Long,
        ),
        (
            "A gearbox housing with two bearing seats.",
            &[14, 12, 9, 8],
            Why::Long,
        ),
        ("The front suspension.", &[10, 14, 12, 12, 9], Why::Long),
        (
            "A trailer with a frame, a bed and a hitch.",
            &[8, 12, 10, 10],
            Why::Long,
        ),
        (
            "The whole car, part after part.",
            &[20, 40, 40, 30, 30, 25],
            Why::Long,
        ),
    ];
    for (request, calls, why) in examples {
        assert_eq!(pick(&plan(calls)), why, "{request}");
    }
    assert_eq!(Why::Long.mode(), Mode::Agent);
    assert_eq!(Why::Short.mode(), Mode::Assistant);
    assert_eq!(Why::OnePiece.mode(), Mode::Assistant);
    assert_eq!(Mode::default(), Mode::Auto, "Andrei's choice (ACW-239)");
}

/// The number is where one request would come to its usual limit with the
/// repairs a build needs (F-209).
#[test]
fn a_long_plan_is_one_that_fills_a_request() {
    let calls = |calls: u32| Limits::DEFAULT.for_plan(&plan(&[calls])).tool_calls;
    assert_eq!(calls(LONG_PLAN), Limits::DEFAULT.tool_calls);
    assert!(calls(LONG_PLAN + 5) > Limits::DEFAULT.tool_calls);
    // The stages' calls count together, and a plan holds no more than a turn
    // may take.
    assert_eq!(plan(&[600, 600]).calls_needed(), MAX_TOOL_CALLS);
    assert_eq!(pick(&plan(&[14, 15])), Why::Short);
    assert_eq!(pick(&plan(&[15, 15])), Why::Long);
}

/// A plan names each stage once, and builds it on earlier ones alone.
#[test]
fn a_stage_builds_on_earlier_ones() {
    use acw_tools::registry::Validate;
    let with = |stages: Value| {
        let mut input = serde_json::to_value(plan(&[5])).unwrap();
        input["stages"] = stages;
        let input: PlanInput = serde_json::from_value(input).unwrap();
        input.validate().map_err(|problem| problem.field)
    };
    let stage = |id: &str, needs: &[&str], calls: u32| json!({ "id": id, "builds": "A piece", "needs": needs, "call_count": calls });
    let (hub, arm) = (stage("hub", &[], 5), stage("arm", &["hub"], 5));
    assert_eq!(with(json!([hub, arm])), Ok(()));
    assert_eq!(with(json!([arm, hub])), Err("stages[0].needs".into()));
    assert_eq!(with(json!([hub, hub])), Err("stages[1].id".into()));
    assert_eq!(
        with(json!([stage("hub", &["hub"], 5)])),
        Err("stages[0].needs".into())
    );
    assert_eq!(
        with(json!([stage("hub", &[], 0)])),
        Err("stages[0].call_count".into())
    );
}

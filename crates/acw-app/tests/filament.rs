//! Which filament suits a part (F-502, ACW-155), as the UI's mocked core
//! answers it. The mock ranks by the rules in a checked-in file, which this
//! test writes together with the core's own answers to a few questions; a
//! test of the UI holds the mock to them. Run with `ACW_UPDATE_GOLDEN=1` to
//! write the file, then check the diff.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use std::path::Path;

use acw_core::ProjectState;
use acw_rules::filament::FilamentRules;
use acw_tools::{Context, CoreExecutor, Executor, Registry};
use serde_json::{Value, json};

/// Questions that reach each rule: every need, a temperature, what a
/// printer or nozzle cannot print, and a printer nobody named.
fn questions() -> Vec<Value> {
    let p1s = |mut question: Value, nozzle: f64, material: &str| {
        question["printer"] = json!("bambu-lab-p1s");
        question["nozzle_mm"] = json!(nozzle);
        question["nozzle_material"] = json!(material);
        question
    };
    let stock = |question| p1s(question, 0.4, "stainless_steel");
    vec![
        stock(json!({ "needs": ["heat", "stiff"] })),
        stock(json!({ "needs": ["flexible", "rubbing", "knocks"] })),
        stock(json!({ "needs": ["sun", "lightweight"] })),
        stock(json!({ "needs": ["load", "knocks", "rubbing"] })),
        stock(json!({ "needs": ["heat"], "temperature_c": 60.0 })),
        stock(json!({ "temperature_c": 200.0 })),
        p1s(json!({ "needs": ["load", "heat"] }), 0.6, "hardened_steel"),
        p1s(json!({ "needs": ["knocks"] }), 0.2, "stainless_steel"),
        json!({
            "needs": ["heat"], "printer": "bambu-lab-p1p",
            "nozzle_mm": 0.4, "nozzle_material": "hardened_steel"
        }),
        json!({ "needs": ["load", "stiff"] }),
        // What nobody knows of a filament keeps it from being the best.
        stock(json!({ "needs": ["flexible"], "temperature_c": 150.0 })),
        p1s(
            json!({ "needs": ["heat", "knocks", "stiff", "sun"] }),
            0.4,
            "hardened_steel",
        ),
    ]
}

fn answer(input: &Value) -> Value {
    let user = Context::user();
    let checked = Registry::new()
        .check(&user, "suggest_material", input)
        .unwrap();
    let outcome = CoreExecutor.run(checked.call(), &user, &ProjectState::new());
    Value::Object(outcome.unwrap().measure)
}

/// `value` without where each number was published.
fn uncited(mut value: Value) -> Value {
    fn strip(value: &mut Value) {
        if let Some(fields) = value.as_object_mut() {
            fields.remove("cite");
            fields.values_mut().for_each(strip);
        }
    }
    strip(&mut value);
    value
}

#[test]
fn the_ui_mock_ranks_filaments_by_the_core_s_rules() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/lib/core/mock-filament.json");
    let rules = FilamentRules::builtin().unwrap();
    let file = json!({
        "limits": uncited(serde_json::to_value(&rules.limits).unwrap()),
        "filament": uncited(serde_json::to_value(&rules.filament).unwrap()),
        "answers": questions()
            .into_iter()
            .map(|input| json!({ "measure": answer(&input), "input": input }))
            .collect::<Vec<_>>(),
    });
    let mut text = serde_json::to_string_pretty(&file).unwrap();
    text.push('\n');
    if std::env::var("ACW_UPDATE_GOLDEN").is_ok_and(|v| v == "1") {
        std::fs::write(&path, &text).unwrap();
        return;
    }
    let stored = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        stored == text,
        "{} is out of date: run with ACW_UPDATE_GOLDEN=1 and check the diff",
        path.display()
    );
}

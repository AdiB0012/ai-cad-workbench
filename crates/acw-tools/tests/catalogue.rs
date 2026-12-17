//! ACW-34 (F-201, NF-24): the catalogue in `schemas/tools.json` is generated
//! from the Rust definitions and agrees with Appendix A.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use acw_tools::catalogue::{self, input_document, measure_document};
use acw_tools::{Context, Registry};
use serde_json::Value;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn the_committed_catalogue_is_current() {
    let registry = Registry::new();
    let text = catalogue::text(&registry);
    let path = repo_root().join(catalogue::PATH);
    if std::env::var_os("ACW_UPDATE_SCHEMAS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &text).unwrap();
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == text,
        "{} is out of date: run ACW_UPDATE_SCHEMAS=1 cargo test -p acw-tools",
        catalogue::PATH
    );
}

fn appendix_a() -> Value {
    let text = std::fs::read_to_string(repo_root().join("docs/appendix-a/tools-v1.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn validator(schema: &Value) -> jsonschema::Validator {
    jsonschema::draft202012::new(schema).expect("a valid 2020-12 schema")
}

/// Every tool's definition agrees with Appendix A, field by field.
#[test]
fn each_tool_matches_its_appendix_a_definition() {
    let appendix = appendix_a();
    let generated = catalogue::generate(&Registry::new());
    for tool in generated["tools"].as_array().unwrap() {
        let name = tool["name"].as_str().unwrap();
        let spec = appendix["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == name && t["version"] == tool["version"])
            .unwrap_or_else(|| panic!("{name} is not in Appendix A"));
        for field in [
            "group",
            "effect",
            "risk",
            "executor",
            "summary",
            "requirements",
            "errors",
        ] {
            assert_eq!(tool[field], spec[field], "{name}: {field}");
        }
        let fit_critical = spec["fit_critical"].as_bool().unwrap_or(false);
        assert_eq!(tool["fit_critical"], fit_critical, "{name}: fit_critical");
        // The same fields, the same required ones.
        for part in ["input", "measure"] {
            let keys = |schema: &Value| {
                let mut keys: Vec<String> = schema["properties"]
                    .as_object()
                    .unwrap()
                    .keys()
                    .cloned()
                    .collect();
                keys.sort();
                keys
            };
            let required = |schema: &Value| {
                let mut req: Vec<String> = schema["required"]
                    .as_array()
                    .map(|r| r.iter().map(|v| v.as_str().unwrap().to_string()).collect())
                    .unwrap_or_default();
                req.sort();
                req
            };
            assert_eq!(
                keys(&tool[part]),
                keys(&spec[part]),
                "{name}: {part} fields"
            );
            assert_eq!(
                required(&tool[part]),
                required(&spec[part]),
                "{name}: {part} required"
            );
            assert_eq!(tool[part]["additionalProperties"], false, "{name}: {part}");
        }
    }
}

/// "The generated schemas must accept the examples in this appendix"
/// (Appendix A), and so must the Rust checks.
#[test]
fn appendix_a_examples_pass_the_schema_and_the_registry() {
    let appendix = appendix_a();
    let registry = Registry::new();
    let generated = catalogue::generate(&registry);
    for tool in generated["tools"].as_array().unwrap() {
        let id = tool["id"].as_str().unwrap();
        let name = tool["name"].as_str().unwrap();
        let spec = appendix["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == name)
            .unwrap();
        let inputs = validator(&input_document(&generated, id).unwrap());
        let measures = validator(&measure_document(&generated, id).unwrap());
        for example in [&spec["example"], &tool["example"]] {
            let input = &example["input"];
            let errors: Vec<String> = inputs.iter_errors(input).map(|e| e.to_string()).collect();
            assert!(errors.is_empty(), "{id} input schema: {errors:?}");
            let checked = registry.check(&Context::user(), id, input);
            assert!(checked.is_ok(), "{id} registry: {checked:?}");
            let errors: Vec<String> = measures
                .iter_errors(&example["measure"])
                .map(|e| e.to_string())
                .collect();
            assert!(errors.is_empty(), "{id} measure schema: {errors:?}");
        }
        // The tool's own example is Appendix A's.
        assert_eq!(tool["example"]["input"], spec["example"]["input"], "{id}");
        assert_eq!(
            tool["example"]["measure"], spec["example"]["measure"],
            "{id}"
        );
    }
}

/// The generated schema and the Rust checks say the same about inputs at
/// the edges.
#[test]
fn the_schema_and_the_rust_checks_agree() {
    use serde_json::json;
    let registry = Registry::new();
    let generated = catalogue::generate(&registry);
    let extrude = json!({
        "part": "chassis", "id": "rail", "intent": "Servo rail, right side",
        "profile": "rail_sketch", "distance_mm": 6, "operation": "add"
    });
    let hole = json!({
        "part": "chassis", "id": "servo_inserts", "intent": "M3 inserts for the tray",
        "on": { "face": "rail.end" }, "at": [{ "id": "rear", "at_mm": [30, -34] }],
        "kind": "heat_insert", "size": "M3"
    });
    let with = |base: &Value, key: &str, value: Value| {
        let mut v = base.clone();
        v[key] = value;
        v
    };
    let without = |base: &Value, key: &str| {
        let mut v = base.clone();
        v.as_object_mut().unwrap().remove(key);
        v
    };
    let cases: Vec<(&str, Value, bool)> = vec![
        ("add_extrude@1", extrude.clone(), true),
        (
            "add_extrude@1",
            with(&extrude, "distance_mm", json!(0)),
            false,
        ),
        (
            "add_extrude@1",
            with(&extrude, "distance_mm", json!(-3)),
            false,
        ),
        (
            "add_extrude@1",
            with(&extrude, "distance_mm", json!({"expr": "h * 2"})),
            true,
        ),
        (
            "add_extrude@1",
            with(&extrude, "distance_mm", json!({"expr": ""})),
            false,
        ),
        (
            "add_extrude@1",
            with(&extrude, "distance_mm", json!("6 mm")),
            false,
        ),
        (
            "add_extrude@1",
            with(&extrude, "direction", json!("symmetric")),
            true,
        ),
        (
            "add_extrude@1",
            with(&extrude, "direction", json!("sideways")),
            false,
        ),
        (
            "add_extrude@1",
            with(&extrude, "operation", json!("union")),
            false,
        ),
        ("add_extrude@1", with(&extrude, "id", json!("Rail")), false),
        (
            "add_extrude@1",
            with(&extrude, "intent", json!("ab")),
            false,
        ),
        (
            "add_extrude@1",
            with(&extrude, "colour", json!("red")),
            false,
        ),
        ("add_extrude@1", without(&extrude, "profile"), false),
        ("add_hole@1", hole.clone(), true),
        ("add_hole@1", with(&hole, "depth_mm", json!(5)), false),
        ("add_hole@1", with(&hole, "diameter_mm", json!(4.1)), false),
        ("add_hole@1", without(&hole, "size"), false),
        ("add_hole@1", with(&hole, "size", json!("M 3")), false),
        ("add_hole@1", with(&hole, "kind", json!("clearance")), true),
        (
            "add_hole@1",
            with(
                &with(&hole, "kind", json!("clearance")),
                "depth_mm",
                json!("through"),
            ),
            true,
        ),
        (
            "add_hole@1",
            with(
                &with(&hole, "kind", json!("clearance")),
                "depth_mm",
                json!("deep"),
            ),
            false,
        ),
        (
            "add_hole@1",
            with(
                &without(&with(&hole, "kind", json!("plain")), "size"),
                "diameter_mm",
                json!(3.2),
            ),
            true,
        ),
        ("add_hole@1", with(&hole, "kind", json!("plain")), false),
        ("add_hole@1", with(&hole, "at", json!([])), false),
        (
            "add_hole@1",
            with(&hole, "at", json!({"sketch": "hole_points"})),
            true,
        ),
        (
            "add_hole@1",
            with(&hole, "at", json!([{"id": "a", "at_mm": [1]}])),
            false,
        ),
        (
            "add_hole@1",
            with(&hole, "on", json!({"face": "rail end"})),
            false,
        ),
        (
            "add_hole@1",
            with(&hole, "on", json!({"face": "rail.end", "expect": "all"})),
            true,
        ),
        (
            "set_parameter@1",
            json!({"name": "floor_t", "value": "3 mm"}),
            true,
        ),
        (
            "set_parameter@1",
            json!({"name": "floor_t", "value": ""}),
            false,
        ),
        (
            "set_parameter@1",
            json!({"name": "Floor", "value": "3 mm"}),
            false,
        ),
        ("get_model_summary@1", json!({}), true),
        (
            "get_model_summary@1",
            json!({"detail": "everything"}),
            false,
        ),
    ];
    for (id, input, valid) in cases {
        let schema = validator(&input_document(&generated, id).unwrap());
        let by_schema = schema.is_valid(&input);
        let by_rust = registry.check(&Context::user(), id, &input).is_ok();
        assert_eq!(by_schema, valid, "schema, {id}: {input}");
        assert_eq!(by_rust, valid, "rust, {id}: {input}");
    }
}

#[test]
fn every_error_code_is_documented() {
    let generated = catalogue::generate(&Registry::new());
    let errors = generated["errors"].as_object().unwrap();
    assert_eq!(errors.len(), 8);
    for (code, doc) in errors {
        assert!(
            doc["meaning"].as_str().is_some_and(|s| !s.is_empty()),
            "{code}"
        );
        assert!(
            doc["recovery"].as_str().is_some_and(|s| !s.is_empty()),
            "{code}"
        );
    }
}

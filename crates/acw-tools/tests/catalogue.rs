//! ACW-34 (F-201, NF-24): the catalogue in `schemas/tools.json` is generated
//! from the Rust definitions and agrees with Appendix A.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use acw_tools::catalogue::{self, inlined_input, input_document, measure_document};
use acw_tools::{Context, Phase, Registry};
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
            // Only a build under way has a plan whose checks to correct.
            let ctx = match name {
                "correct_checks" => Context::agent(Phase::Act),
                _ => Context::user(),
            };
            let checked = registry.check(&ctx, id, input);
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

/// A model's tool list carries each input with its definitions in place:
/// no `$ref` is left, so the definitions hold no cycle, and the schema
/// takes the same examples as the full document.
#[test]
fn a_model_gets_each_input_with_its_definitions_in_place() {
    let appendix = appendix_a();
    let generated = catalogue::generate(&Registry::new());
    for tool in generated["tools"].as_array().unwrap() {
        let id = tool["id"].as_str().unwrap();
        let inlined = inlined_input(&generated, id).unwrap();
        let text = inlined.to_string();
        assert!(!text.contains("$ref"), "{id}: {text}");
        assert!(inlined.get("$defs").is_none(), "{id}");
        let spec = appendix["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == tool["name"])
            .unwrap();
        let inputs = validator(&inlined);
        let errors: Vec<String> = inputs
            .iter_errors(&spec["example"]["input"])
            .map(|e| e.to_string())
            .collect();
        assert!(errors.is_empty(), "{id} inlined schema: {errors:?}");
    }
    assert_eq!(inlined_input(&generated, "no_such_tool@1"), None);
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
    let roof = json!({ "shape": "teardrop", "toward_deg": 90 });
    let hole = json!({
        "part": "chassis", "id": "servo_inserts", "intent": "M3 inserts for the tray",
        "on": { "face": "rail.end" }, "at": [{ "id": "rear", "at_mm": [30, -34] }],
        "kind": "heat_insert", "size": "M3"
    });
    let screw = json!({
        "part": "chassis", "id": "screws", "intent": "The screws that hold the tray",
        "on": { "face": "tray.end" }, "at": [{ "id": "rear", "at_mm": [30, -34] }],
        "kind": "screw", "size": "M3", "length_mm": 8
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
        ("add_hole@1", with(&hole, "roof", roof.clone()), false),
        ("add_hole@1", with(&hole, "bridge", json!(true)), false),
        (
            "add_hole@1",
            with(
                &with(&hole, "kind", json!("captive_nut")),
                "roof",
                roof.clone(),
            ),
            true,
        ),
        (
            "add_hole@1",
            with(
                &with(&hole, "kind", json!("clearance")),
                "roof",
                json!({"shape": "teardrop"}),
            ),
            false,
        ),
        (
            "add_hole@1",
            with(
                &with(&hole, "kind", json!("bearing_seat")),
                "bridge",
                json!(true),
            ),
            true,
        ),
        (
            "add_hole@1",
            with(&with(&hole, "kind", json!("bearing_seat")), "roof", roof),
            false,
        ),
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
        // A standard part's kind decides its style and its length (F-401).
        ("add_standard_part@1", screw.clone(), true),
        (
            "add_standard_part@1",
            with(&screw, "style", json!("countersunk")),
            true,
        ),
        (
            "add_standard_part@1",
            with(&screw, "style", json!("thin")),
            false,
        ),
        ("add_standard_part@1", without(&screw, "length_mm"), false),
        (
            "add_standard_part@1",
            with(&screw, "length_mm", json!(0)),
            false,
        ),
        (
            "add_standard_part@1",
            with(&screw, "kind", json!("bearing")),
            false,
        ),
        (
            "add_standard_part@1",
            with(&screw, "at", json!({ "hole": "servo_inserts" })),
            true,
        ),
        (
            "add_standard_part@1",
            with(&screw, "at", json!({ "hole": "a", "sketch": "b" })),
            false,
        ),
        ("add_standard_part@1", with(&screw, "at", json!({})), false),
        (
            "add_standard_part@1",
            with(&screw, "on", json!({ "plane": "XY", "offset_mm": -2 })),
            true,
        ),
        (
            "add_standard_part@1",
            with(&screw, "body", json!("main")),
            false,
        ),
        (
            "add_standard_part@1",
            with(&screw, "size", json!("M3 x 8")),
            false,
        ),
        ("get_model_summary@1", json!({}), true),
        (
            "get_model_summary@1",
            json!({"detail": "everything"}),
            false,
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "tools": ["add_loft", "add_magic"],
                   "assertions": [{"id": "a", "kind": "fits_target", "part": "c"}]}),
            false,
        ),
        // No model starts a print, so no plan can ask for it (F-810).
        (
            "submit_plan@1",
            json!({"steps": ["Print it"], "tools": ["start_print"],
                   "assertions": [{"id": "a", "kind": "fits_target", "part": "c"}]}),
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

/// The same agreement for the other tools of Appendix A: bounded lists and
/// text, sketch entities, axes, pattern layouts, edits.
#[test]
fn the_schema_and_the_rust_checks_agree_on_every_tool() {
    use serde_json::json;
    let registry = Registry::new();
    let generated = catalogue::generate(&registry);
    let sketch = |entities: Value, on: Value| json!({"part": "c", "id": "s", "intent": "A test sketch", "on": on, "entities": entities});
    let revolve = |axis: Value| json!({"part": "h", "id": "b", "intent": "Hub body", "profile": "p", "axis": axis, "operation": "new"});
    let pattern = |layout: Value| {
        let mut input =
            json!({"part": "c", "id": "v", "intent": "Vents in a row", "features": ["vent"]});
        for (k, v) in layout.as_object().unwrap() {
            input[k] = v.clone();
        }
        input
    };
    let xy = json!({"plane": "XY"});
    let cases: Vec<(&str, Value, bool)> = vec![
        ("ask_questions@1", json!({"questions": []}), false),
        (
            "ask_questions@1",
            json!({"questions": [{"question": "Which motor?", "default": "3650"}]}),
            true,
        ),
        (
            "ask_questions@1",
            json!({"questions": [{"question": "Why?", "default": "x"}]}),
            false,
        ),
        (
            "ask_questions@1",
            json!({"questions": [{"question": "Which motor?", "default": ""}]}),
            false,
        ),
        (
            "ask_questions@1",
            json!({"questions": [{"question": "Which motor?", "default": "a", "options": ["a", "b", "c", "d", "e", "f"]}]}),
            false,
        ),
        (
            "ask_questions@1",
            json!({"questions": [
                {"question": "Which motor?", "default": "a"},
                {"question": "Which servo?", "default": "b"},
                {"question": "Which wheel?", "default": "c"},
                {"question": "Which tyre?", "default": "d"}
            ]}),
            false,
        ),
        (
            "submit_plan@1",
            json!({"steps": ["The sizes"], "parameters": [{"name": "length", "value": "400 mm"}],
                   "tools": ["set_parameter"], "assertions": []}),
            true,
        ),
        (
            "submit_plan@1",
            json!({"steps": ["ab"], "assertions": [{"id": "a", "kind": "size"}]}),
            false,
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "weight"}]}),
            false,
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "hole", "part": "c", "feature": "inserts", "size": "M3"}]}),
            true,
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "hole", "part": "c", "feature": "inserts", "hole_kind": "press_fit"}]}),
            false,
        ),
        (
            "submit_plan@1",
            json!({"summary": "x".repeat(1200), "steps": ["Floor"],
                   "assertions": [{"id": "a", "kind": "fits_target", "part": "c", "material": "asa"}]}),
            true,
        ),
        (
            "mass_properties@1",
            json!({"part": "chassis", "infill_pct": 100}),
            true,
        ),
        (
            "mass_properties@1",
            json!({"part": "chassis", "infill_pct": 101}),
            false,
        ),
        (
            "mass_properties@1",
            json!({"part": "chassis", "infill_pct": -1}),
            false,
        ),
        (
            "measure@1",
            json!({"part": "chassis", "what": "bbox"}),
            true,
        ),
        (
            "measure@1",
            json!({"part": "c", "what": "distance", "refs": [{"face": "a.b"}, {"edge": ["a.b", "c.d"]}]}),
            true,
        ),
        (
            "measure@1",
            json!({"part": "c", "what": "area", "refs": [{"face": "a.b"}, {"face": "a.c"}, {"face": "a.d"}]}),
            false,
        ),
        (
            "measure@1",
            json!({"part": "c", "what": "area", "refs": [{"edge": ["a.b"]}]}),
            false,
        ),
        ("measure@1", json!({"part": "c", "what": "volume"}), false),
        (
            "find_faces@1",
            json!({"part": "c", "normal": "+Z", "role": "end"}),
            true,
        ),
        ("find_faces@1", json!({"part": "c", "normal": "Z"}), false),
        ("find_faces@1", json!({"part": "c", "role": "End"}), false),
        (
            "find_faces@1",
            json!({"part": "c", "near_mm": [1, 2]}),
            false,
        ),
        (
            "find_faces@1",
            json!({"part": "c", "near_mm": [1, 2, {"expr": "h"}]}),
            true,
        ),
        (
            "add_sketch@1",
            sketch(
                json!([{"id": "a", "circle": {"centre_mm": [0, 0], "d_mm": 5}}]),
                xy.clone(),
            ),
            true,
        ),
        (
            "add_sketch@1",
            sketch(
                json!([{"id": "a", "circle": {"centre_mm": [0, 0], "d_mm": 0}}]),
                xy.clone(),
            ),
            false,
        ),
        (
            "add_sketch@1",
            sketch(json!([{"id": "a"}]), xy.clone()),
            false,
        ),
        ("add_sketch@1", sketch(json!([]), xy.clone()), false),
        (
            "add_sketch@1",
            sketch(
                json!([{"id": "a", "point": {"at_mm": [0, 0]}, "line": {"from_mm": [0, 0], "to_mm": [1, 1]}}]),
                xy.clone(),
            ),
            false,
        ),
        (
            "add_sketch@1",
            sketch(
                json!([{"id": "a", "point": {"at_mm": [0, 0]}}]),
                json!({"plane": "XW"}),
            ),
            false,
        ),
        (
            "add_sketch@1",
            sketch(
                json!([{"id": "a", "arc": {"from_mm": [0, 0], "through_mm": [1, 1], "to_mm": [2, 0]}}]),
                json!({"face": "floor.end", "expect": "one"}),
            ),
            true,
        ),
        (
            "add_sketch@1",
            sketch(
                json!([{"id": "a", "point": {"at_mm": [0, 0]}}]),
                json!({"plane": "XY", "offset_mm": -2}),
            ),
            true,
        ),
        (
            "add_sketch@1",
            sketch(
                json!([
                    {"id": "a", "rect": {"centre_mm": [0, 0], "length_mm": 60, "width_mm": {"expr": "w"},
                                         "corner_radius_mm": 5, "angle_deg": -30}},
                    {"id": "b", "slot": {"centre_mm": [0, 0], "between_centres_mm": 8, "width_mm": 3.4}},
                    {"id": "e", "slot": {"from_mm": [0, 25], "to_mm": [{"expr": "w"}, 0], "width_mm": 6}},
                    {"id": "c", "polygon": {"centre_mm": [0, 0], "sides": 6, "across_flats_mm": 5.5}},
                    {"id": "d", "polygon": {"centre_mm": [0, 0], "sides": {"expr": "n"},
                                            "across_corners_mm": 9, "angle_deg": 30}}
                ]),
                xy.clone(),
            ),
            true,
        ),
        (
            "add_sketch@1",
            sketch(
                json!([{"id": "a", "rect": {"centre_mm": [0, 0], "length_mm": 60}}]),
                xy.clone(),
            ),
            false,
        ),
        (
            "add_sketch@1",
            sketch(
                json!([{"id": "a", "rect": {"centre_mm": [0, 0], "length_mm": 60, "width_mm": 40, "corner_radius_mm": 0}}]),
                xy.clone(),
            ),
            false,
        ),
        (
            "add_sketch@1",
            sketch(
                json!([{"id": "a", "slot": {"centre_mm": [0, 0], "between_centres_mm": 0, "width_mm": 3.4}}]),
                xy.clone(),
            ),
            false,
        ),
        (
            "add_sketch@1",
            sketch(
                json!([{"id": "a", "slot": {"from_mm": [0, 0], "width_mm": 3.4}}]),
                xy.clone(),
            ),
            false,
        ),
        (
            "add_sketch@1",
            sketch(
                json!([{"id": "a", "slot": {"from_mm": [0, 0], "to_mm": [9, 0], "width_mm": 3.4, "angle_deg": 5}}]),
                xy.clone(),
            ),
            false,
        ),
        (
            "add_sketch@1",
            sketch(
                json!([{"id": "a", "slot": {"centre_mm": [0, 0], "between_centres_mm": 8, "width_mm": 3.4, "to_mm": [9, 0]}}]),
                xy.clone(),
            ),
            false,
        ),
        (
            "add_sketch@1",
            sketch(
                json!([{"id": "a", "polygon": {"centre_mm": [0, 0], "sides": 6}}]),
                xy.clone(),
            ),
            false,
        ),
        (
            "add_sketch@1",
            sketch(
                json!([{"id": "a", "polygon": {"centre_mm": [0, 0], "sides": 6, "across_flats_mm": 5, "across_corners_mm": 6}}]),
                xy.clone(),
            ),
            false,
        ),
        (
            "add_sketch@1",
            sketch(
                json!([{"id": "a", "polygon": {"centre_mm": [0, 0], "sides": 2, "across_flats_mm": 5}}]),
                xy.clone(),
            ),
            false,
        ),
        (
            "add_sketch@1",
            sketch(
                json!([{"id": "a", "polygon": {"centre_mm": [0, 0], "sides": 101, "across_flats_mm": 5}}]),
                xy.clone(),
            ),
            false,
        ),
        (
            "add_revolve@1",
            revolve(json!({"sketch_line": "p.axis", "reverse": true})),
            true,
        ),
        (
            "add_revolve@1",
            revolve(json!({"sketch_line": "p.plate.south"})),
            true,
        ),
        (
            "add_revolve@1",
            revolve(json!({"sketch_line": "p.plate.south.x"})),
            false,
        ),
        (
            "add_revolve@1",
            revolve(json!({"sketch_line": "axis"})),
            false,
        ),
        (
            "add_revolve@1",
            revolve(json!({"edge": ["a.b", "c.d"]})),
            true,
        ),
        ("add_revolve@1", revolve(json!({"axis": "W"})), false),
        (
            "add_revolve@1",
            revolve(json!({"axis": "Z", "edge": ["a.b", "c.d"]})),
            false,
        ),
        (
            "add_pattern@1",
            pattern(json!({"polar": {"axis": {"axis": "Z"}, "count": 6}})),
            true,
        ),
        ("add_pattern@1", pattern(json!({})), false),
        (
            "add_pattern@1",
            pattern(json!({
                "polar": {"axis": {"axis": "Z"}, "count": 6},
                "linear": {"direction": {"axis": "X"}, "count": 2, "spacing_mm": 3}
            })),
            false,
        ),
        (
            "add_pattern@1",
            pattern(json!({"linear": {"direction": {"axis": "X"}, "count": 0, "spacing_mm": 3}})),
            false,
        ),
        (
            "add_pattern@1",
            pattern(json!({"linear": {"direction": {"axis": "X"}, "count": 2.5, "spacing_mm": 3}})),
            false,
        ),
        (
            "add_pattern@1",
            pattern(json!({"polar": {"axis": {"axis": "Z"}, "count": 4, "angle_deg": 0}})),
            false,
        ),
        (
            "add_fillet@1",
            json!({"part": "c", "id": "r", "intent": "Round the nose", "edges": [], "radius_mm": 1}),
            false,
        ),
        (
            "add_fillet@1",
            json!({"part": "c", "id": "r", "intent": "Round the nose", "edges": [{"id": "e", "edge": ["a.b", "c d"]}], "radius_mm": 1}),
            false,
        ),
        (
            "add_chamfer@1",
            json!({"part": "c", "id": "r", "intent": "Lead-in chamfer",
                   "edges": [{"id": "e", "edge": ["a.b", "c.d"], "expect": "all"}], "distance_mm": 0.4, "distance2_mm": 0.8}),
            true,
        ),
        (
            "add_shell@1",
            json!({"part": "c", "id": "h", "intent": "Hollow box", "open": [{"face": "body.end"}], "thickness_mm": 2, "direction": "sideways"}),
            false,
        ),
        (
            "add_shell@1",
            json!({"part": "c", "id": "h", "intent": "Hollow box", "open": [], "thickness_mm": 2}),
            false,
        ),
        (
            "add_mirror@1",
            json!({"part": "c", "id": "m", "intent": "Left rail", "features": ["rail"], "plane": {"face": "a.b"}}),
            true,
        ),
        (
            "add_mirror@1",
            json!({"part": "c", "id": "m", "intent": "Left rail", "features": ["rail"], "plane": {}}),
            false,
        ),
        (
            "set_feature@1",
            json!({"part": "c", "id": "floor", "set": {"distance_mm": 3.5}}),
            true,
        ),
        (
            "set_feature@1",
            json!({"part": "c", "id": "floor", "suppressed": true}),
            true,
        ),
        (
            "set_feature@1",
            json!({"part": "c", "id": "floor", "set": {}}),
            false,
        ),
        (
            "set_feature@1",
            json!({"part": "c", "id": "floor", "move_after": "start"}),
            true,
        ),
        (
            "edit_sketch@1",
            json!({"part": "c", "id": "s", "delete": ["a"]}),
            true,
        ),
        (
            "edit_sketch@1",
            json!({"part": "c", "id": "s", "upsert": [{"id": "a", "point": {"at_mm": [1, 1]}}]}),
            true,
        ),
        ("export@1", json!({"part": "c", "format": "3mf"}), true),
        ("export@1", json!({"part": "c", "format": "obj"}), false),
        (
            "check_printability@1",
            json!({"part": "c", "checks": ["overhang"], "orientation": "best"}),
            true,
        ),
        (
            "check_printability@1",
            json!({"part": "c", "checks": ["colour"]}),
            false,
        ),
    ];
    for (id, input, valid) in cases {
        let schema = validator(&input_document(&generated, id).unwrap());
        let by_schema = schema.is_valid(&input);
        let by_rust = registry.check(&Context::user(), id, &input);
        assert_eq!(by_schema, valid, "schema, {id}: {input}");
        assert_eq!(by_rust.is_ok(), valid, "rust, {id}: {input} -> {by_rust:?}");
    }
}

/// The rules across fields that a schema cannot say: Rust refuses these
/// although the schema lets them through. Each is listed so the difference
/// is deliberate.
#[test]
fn rules_only_rust_can_check() {
    use serde_json::json;
    let registry = Registry::new();
    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "add_hole@1",
            json!({"part": "c", "id": "h", "intent": "Two inserts", "on": {"face": "a.b"},
                   "at": [{"id": "a", "at_mm": [0, 0]}, {"id": "a", "at_mm": [1, 0]}], "kind": "heat_insert", "size": "M3"}),
            "at[1].id",
        ),
        (
            "add_sketch@1",
            json!({"part": "c", "id": "s", "intent": "A test sketch", "on": {"plane": "XY"},
                   "entities": [{"id": "a", "point": {"at_mm": [0, 0]}}, {"id": "a", "point": {"at_mm": [1, 0]}}]}),
            "entities[1].id",
        ),
        (
            "add_fillet@1",
            json!({"part": "c", "id": "r", "intent": "Round two edges", "radius_mm": 1,
                   "edges": [{"id": "e", "edge": ["a.b", "c.d"]}, {"id": "e", "edge": ["a.b", "c.e"]}]}),
            "edges[1].id",
        ),
        // Only a plan that just sets sizes may have nothing to measure.
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": []}),
            "assertions",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["The sizes"], "parameters": [{"name": "length", "value": "400 mm"}],
                   "assertions": []}),
            "assertions",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["The sizes"], "parameters": [{"name": "length", "value": "400 mm"}],
                   "tools": ["set_parameter", "create_part"], "assertions": []}),
            "assertions",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["The sizes"], "tools": ["set_parameter"], "assertions": []}),
            "assertions",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "size", "part": "c", "axis": "X", "min_mm": 5, "max_mm": 4}]}),
            "assertions[0].min_mm",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [
                {"id": "a", "kind": "fits_target", "part": "c"},
                {"id": "a", "kind": "checks_pass", "part": "c"}
            ]}),
            "assertions[1].id",
        ),
        (
            "submit_plan@1",
            json!({"parameters": [{"name": "t", "value": "3 mm"}, {"name": "t", "value": "4 mm"}],
                   "steps": ["Floor"], "assertions": [{"id": "a", "kind": "fits_target", "part": "c"}]}),
            "parameters[1].name",
        ),
        (
            "submit_plan@1",
            json!({"parameters": [{"name": "mm", "value": "3 mm"}],
                   "steps": ["Floor"], "assertions": [{"id": "a", "kind": "fits_target", "part": "c"}]}),
            "parameters[0].name",
        ),
        (
            "submit_plan@1",
            json!({"parameters": [{"name": "through", "value": "3 mm"}],
                   "steps": ["Floor"], "assertions": [{"id": "a", "kind": "fits_target", "part": "c"}]}),
            "parameters[0].name",
        ),
        (
            "submit_plan@1",
            json!({"parameters": [{"name": "t", "value": "3 mm +"}],
                   "steps": ["Floor"], "assertions": [{"id": "a", "kind": "fits_target", "part": "c"}]}),
            "parameters[0].value",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "checks_pass", "part": "c", "material": "asa"}]}),
            "assertions[0].material",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "fits_target", "part": "c", "material": " "}]}),
            "assertions[0].material",
        ),
        (
            "split_part@1",
            json!({"part": "c", "pieces": ["rear", "front", "rear"]}),
            "pieces[2]",
        ),
        (
            "split_part@1",
            json!({"part": "c", "cuts": [], "pieces": ["rear"]}),
            "pieces",
        ),
        ("get_model_summary@1", json!({"feature": "floor"}), "part"),
        (
            "get_model_summary@1",
            json!({"part": "c", "feature": "floor", "detail": "outline"}),
            "detail",
        ),
        ("set_feature@1", json!({"part": "c", "id": "floor"}), ""),
        (
            "set_feature@1",
            json!({"part": "c", "id": "floor", "move_after": "floor"}),
            "move_after",
        ),
        (
            "add_pattern@1",
            json!({"part": "c", "id": "v", "intent": "Vents in a row", "features": ["v"],
                   "polar": {"axis": {"axis": "Z"}, "count": 6}}),
            "features[0]",
        ),
        (
            "add_mirror@1",
            json!({"part": "c", "id": "m", "intent": "Left rail", "features": ["a", "a"], "plane": {"plane": "XZ"}}),
            "features[1]",
        ),
        (
            "edit_sketch@1",
            json!({"part": "c", "id": "s", "delete": ["a", "a"]}),
            "delete[1]",
        ),
        (
            "add_fillet@1",
            json!({"part": "c", "id": "r", "intent": "Round the nose", "radius_mm": 1,
                   "edges": [{"id": "e", "edge": ["a.b", "a.b"]}]}),
            "edges[0].edge",
        ),
        (
            "measure@1",
            json!({"part": "c", "what": "distance"}),
            "refs",
        ),
        (
            "measure@1",
            json!({"part": "c", "what": "radius", "refs": [{"face": "a.b"}, {"face": "a.c"}]}),
            "refs",
        ),
        (
            "check_printability@1",
            json!({"part": "c", "checks": []}),
            "checks",
        ),
        (
            "check_printability@1",
            json!({"part": "c", "checks": ["overhang", "overhang"]}),
            "checks[1]",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "size", "part": "c"}]}),
            "assertions[0].axis",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "size", "part": "c", "axis": "X"}]}),
            "assertions[0]",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "hole", "part": "c"}]}),
            "assertions[0].feature",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "hole", "part": "c", "feature": "h", "hole_kind": "plain", "size": "M3", "max_mm": 3.6}]}),
            "assertions[0].size",
        ),
        // AD-04: the rules engine sizes a screw's hole, so a plan names no
        // diameter for it, nor one for a hole whose kind it leaves out.
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "hole", "part": "c", "feature": "h", "hole_kind": "clearance", "size": "M3", "min_mm": 3, "max_mm": 3.6}]}),
            "assertions[0].min_mm",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "hole", "part": "c", "feature": "h", "max_mm": 3.6}]}),
            "assertions[0].max_mm",
        ),
        // AD-04 again: how deep the hole goes, too (ACW-185).
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [
                {"id": "a", "kind": "hole", "part": "c", "feature": "h", "hole_kind": "tapped", "size": "M3"},
                {"id": "b", "kind": "clearance", "part": "c", "ref": "h[a].floor", "to": "f.start", "min_mm": 11.99, "max_mm": 12.01}
            ]}),
            "assertions[1].max_mm",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "hole", "part": "c", "feature": "h", "size": "M3", "ref": "h[a].wall"}]}),
            "assertions[0].ref",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "clearance", "part": "c", "ref": "a.end", "min_mm": 1}]}),
            "assertions[0].to",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "clearance", "part": "c", "ref": "a.end", "to": "b.start"}]}),
            "assertions[0].min_mm",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "size", "part": "c", "axis": "X", "max_mm": 3, "feature": "h"}]}),
            "assertions[0].feature",
        ),
        // Where a part stands (ACW-186): along an axis, within a range.
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "position", "part": "c", "place": "front", "min_mm": 3}]}),
            "assertions[0].axis",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "position", "part": "c", "place": "front", "axis": "X"}]}),
            "assertions[0]",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "position", "place": "front", "axis": "X", "min_mm": 3}]}),
            "assertions[0].part",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "position", "part": "c", "axis": "X", "min_mm": 3, "ref": "f.end"}]}),
            "assertions[0].ref",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "size", "part": "c", "place": "front", "axis": "X", "min_mm": 3}]}),
            "assertions[0].place",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "checks_pass", "part": "c", "min_mm": 3}]}),
            "assertions[0].min_mm",
        ),
        (
            "submit_plan@1",
            json!({"steps": ["Floor"], "assertions": [{"id": "a", "kind": "fits_target"}]}),
            "assertions[0].part",
        ),
        (
            "set_feature@1",
            json!({"part": "c", "id": "floor", "set": {"id": "base"}}),
            "set.id",
        ),
        ("edit_sketch@1", json!({"part": "c", "id": "s"}), ""),
        (
            "edit_sketch@1",
            json!({"part": "c", "id": "s", "upsert": [{"id": "a", "point": {"at_mm": [1, 1]}}], "delete": ["a"]}),
            "delete[0]",
        ),
    ];
    for (id, input, field) in cases {
        let err = registry.check(&Context::user(), id, &input).unwrap_err();
        assert_eq!(err.field.as_deref(), Some(field), "{id}: {input} -> {err}");
    }
}

/// F-120, AC-23: the right-click menu may offer only tools a model may call
/// too, and gets each with its input schema in place.
#[test]
fn the_menu_gets_the_propose_and_read_tools_a_model_may_call() {
    use acw_core::{ProjectState, Transactions};
    use acw_tools::catalogue::menu_tools;
    use acw_tools::spec::Effect;
    use acw_tools::{CommandPath, CoreExecutor, MemoryLog, NoWorker, Phase, Request, policy};
    let registry = Registry::new();
    let listed = menu_tools(&registry);
    let ids: Vec<&str> = listed.iter().map(|t| t["id"].as_str().unwrap()).collect();
    for id in [
        "add_fillet@1",
        "add_chamfer@1",
        "add_shell@1",
        "set_feature@1",
        "delete_feature@1",
        "delete_part@1",
        "find_faces@1",
        "measure@1",
    ] {
        assert!(ids.contains(&id), "{id} is missing from {ids:?}");
    }
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted, "in name order");
    for tool in &listed {
        let id = tool["id"].as_str().unwrap();
        let spec = registry.find(id).unwrap().spec;
        assert!(
            tool["effect"] == "propose" || tool["effect"] == "read",
            "{id}"
        );
        assert_ne!(tool["risk"], "never_ai", "{id}");
        // A model may call it while it builds.
        assert!(policy::offered(spec, &Context::agent(Phase::Act)), "{id}");
        assert!(!tool["input"].to_string().contains("$ref"), "{id}");
        assert_eq!(tool["input"]["type"], "object", "{id}");
    }
    // No tool that only the user may call, none that acts outside the
    // model, such as export, and none that only an AI turn can use.
    for id in [
        "export@1",
        "ask_questions@1",
        "submit_plan@1",
        "correct_checks@1",
    ] {
        assert!(!ids.contains(&id), "{id} in {ids:?}");
    }
    // A tool is listed exactly when this build runs it: one without an
    // executor would only be refused.
    for entry in registry.entries() {
        let id = entry.spec.id();
        let mut path = CommandPath::new(
            Registry::new(),
            Box::new(CoreExecutor),
            Box::new(NoWorker),
            Transactions::new(ProjectState::new(), 1),
        );
        let input = entry.example().input;
        let request = Request {
            tool: &id,
            input: &input,
            confirmation: None,
            at: "2026-12-22T10:00:00Z",
        };
        let answer = match entry.spec.effect {
            Effect::Read => path.read(request, &mut MemoryLog::default()),
            Effect::Propose => path.preview(request, 1),
            Effect::Io => continue,
        };
        let missing = answer
            .error
            .is_some_and(|e| e.message.contains("has no executor"));
        if missing {
            assert!(!ids.contains(&id.as_str()), "{id} does not run");
        }
    }
    assert_eq!(
        listed.iter().find(|t| t["id"] == "delete_part@1").unwrap()["risk"],
        "confirm"
    );
}

/// The mocked core of the UI's tests offers the menu the core's own list
/// (F-120), so the forms the browser tests fill in come from the real
/// schemas. The click path of AC-23 makes a hole, so `add_hole@1` must be
/// on it.
#[test]
fn the_ui_mock_offers_the_core_s_menu_tools() {
    let registry = Registry::new();
    let tools = catalogue::menu_tools(&registry);
    assert!(tools.iter().any(|t| t["id"] == "add_hole@1"));
    // One tool a line: short enough to read, and a diff names the tool.
    let lines: Vec<String> = tools
        .iter()
        .map(|t| format!("  {}", serde_json::to_string(t).unwrap()))
        .collect();
    let text = format!("[\n{}\n]\n", lines.join(",\n"));
    let path = repo_root().join("ui/src/lib/core/mock-tools.json");
    if std::env::var_os("ACW_UPDATE_SCHEMAS").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == text,
        "{} is out of date: run ACW_UPDATE_SCHEMAS=1 cargo test -p acw-tools",
        path.display()
    );
}

/// F-900, NF-19: the window's tests put the inputs of every feature of the
/// golden projects into words, as the properties panel shows them.
#[test]
fn the_ui_tests_read_the_inputs_of_every_golden_feature() {
    let mut projects: Vec<_> = std::fs::read_dir(repo_root().join("golden"))
        .unwrap()
        .map(|entry| entry.unwrap().path().join("project/parts"))
        .filter(|parts| parts.is_dir())
        .collect();
    projects.sort();
    let mut lines = Vec::new();
    for parts in projects {
        let mut files: Vec<_> = std::fs::read_dir(&parts)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|file| file.to_string_lossy().ends_with(".feat.json"))
            .collect();
        files.sort();
        for file in files {
            let part: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
            for feature in part["features"].as_array().unwrap() {
                let shown = serde_json::json!({
                    "part": part["part"],
                    "kind": feature["type"],
                    "inputs": acw_tools::edit::to_input(feature),
                });
                lines.push(format!("  {shown}"));
            }
        }
    }
    assert!(lines.len() > 300, "{}", lines.len());
    let text = format!("[\n{}\n]\n", lines.join(",\n"));
    let path = repo_root().join("ui/src/lib/edit/golden-inputs.json");
    if std::env::var_os("ACW_UPDATE_SCHEMAS").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == text,
        "{} is out of date: run ACW_UPDATE_SCHEMAS=1 cargo test -p acw-tools",
        path.display()
    );
}

/// F-307: the plan phase offers no tool that builds, so the plan's schema
/// names them all, whichever the app gets later. A plan that lists a tool
/// that reads is no mistake: every build has those.
#[test]
fn a_plan_can_name_every_tool_a_build_may_call() {
    use acw_tools::Phase;
    use acw_tools::spec::Effect;
    use serde_json::json;
    let registry = Registry::new();
    let generated = catalogue::generate(&registry);
    let schema = catalogue::inlined_input(&generated, "submit_plan@1").unwrap();
    let named = schema["properties"]["tools"]["items"]["enum"]
        .as_array()
        .unwrap();
    for spec in registry.offered(&Context::agent(Phase::Act)) {
        assert_eq!(
            named.contains(&json!(spec.name)),
            spec.effect != Effect::Read,
            "{}",
            spec.name
        );
        let plan = json!({ "steps": ["Floor"], "tools": [spec.name],
            "assertions": [{ "id": "a", "kind": "fits_target", "part": "c" }] });
        let read = registry.check(&Context::agent(Phase::Plan), "submit_plan", &plan);
        assert!(read.is_ok(), "{}", spec.name);
    }
    let plan = json!({ "steps": ["Floor"], "tools": ["add_extrude", "add_magic"],
        "assertions": [{ "id": "a", "kind": "fits_target", "part": "c" }] });
    let refused = registry
        .check(&Context::agent(Phase::Plan), "submit_plan", &plan)
        .unwrap_err();
    assert_eq!(refused.field.as_deref(), Some("tools[1]"));
    assert!(refused.message.contains("add_loft"), "{}", refused.message);
}

/// AD-04, ACW-185: a plan may ask for the material left under a hole whose
/// depth the rules engine decides, and never says how deep the hole goes.
#[test]
fn a_plan_never_guesses_a_depth_the_app_decides() {
    use acw_tools::Phase;
    use serde_json::json;
    let registry = Registry::new();
    let submit = |kind: &str, of: &str, face: &str, bounds: &Value| {
        let mut left = json!({ "id": "left", "kind": "clearance", "part": "block",
            "ref": "base.start", "to": face });
        for (field, value) in bounds.as_object().unwrap() {
            left[field] = value.clone();
        }
        let hole = json!({ "id": "hole", "kind": "hole", "part": of, "feature": "bolt",
            "hole_kind": kind });
        let plan = json!({ "steps": ["A block with a hole"], "assertions": [left, hole] });
        registry
            .check(&Context::agent(Phase::Plan), "submit_plan", &plan)
            .map(|_| ())
    };
    let exact = json!({ "min_mm": 11.99, "max_mm": 12.01 });
    for (kind, face, says) in [
        ("tapped", "bolt[a].floor", "bolt is a tapped hole"),
        // The name the model of 2026-12-23 made up for the same floor.
        ("tapped", "bolt.holes[a].floor", "bolt is a tapped hole"),
        (
            "heat_insert",
            "bolt[a].floor",
            "bolt is a heat insert's hole",
        ),
        (
            "captive_nut",
            "bolt[a].nut",
            "bolt is a captive nut's pocket",
        ),
        ("bearing_seat", "bolt[a].seat", "bolt is a bearing seat"),
        ("tapped", "row[2]/bolt[a].floor", "bolt is a tapped hole"),
    ] {
        let refused = submit(kind, "block", face, &exact).unwrap_err();
        assert_eq!(refused.field.as_deref(), Some("assertions[0].max_mm"));
        assert!(
            refused.message.contains(says) && refused.message.contains("to the face below"),
            "{}",
            refused.message
        );
        // The material the user wants under the hole.
        let least = json!({ "min_mm": 2 });
        assert!(submit(kind, "block", face, &least).is_ok(), "{face}");
    }
    // Any other distance keeps both limits: how deep a hole goes whose depth
    // the plan decides, how wide a plain one is, and other features' floors.
    for (kind, of, face) in [
        ("plain", "block", "bolt[a].wall"),
        ("clearance", "block", "bolt[a].floor"),
        ("plain", "block", "bolt[a].floor"),
        ("tapped", "block", "bolts[a].floor"),
        ("tapped", "block", "pocket.end"),
        ("tapped", "lid", "bolt[a].floor"),
    ] {
        let read = submit(kind, of, face, &exact);
        assert!(read.is_ok(), "{kind} {of} {face}: {read:?}");
    }
}

/// AD-04, ACW-206: nor does a plan guess how wide such a hole is. The plan
/// of 2026-12-24 wanted 3.4 to 3.6 mm from the wall of an M3 hole to the
/// arm's end, and the app's hole is 3.8 mm wide. It measures to the hole's
/// middle, or names the least that has to stay.
#[test]
fn a_plan_never_guesses_a_width_the_app_decides() {
    use acw_tools::Phase;
    use serde_json::json;
    let registry = Registry::new();
    let submit = |kind: &str, check: Value| {
        let hole = json!({ "id": "arm_hole_ok", "kind": "hole", "part": "upright",
            "feature": "arm_hole", "hole_kind": kind });
        let mut inset = json!({ "id": "inset", "part": "upright" });
        for (field, value) in check.as_object().unwrap() {
            inset[field] = value.clone();
        }
        let plan = json!({ "steps": ["An upright"], "assertions": [hole, inset] });
        registry
            .check(&Context::agent(Phase::Plan), "submit_plan", &plan)
            .map(|_| ())
    };
    let wall = json!({ "kind": "clearance", "ref": "arm_hole[arm_c].wall",
        "to": "arm.side[outline.north]", "min_mm": 3.4, "max_mm": 3.6 });
    for kind in [
        "clearance",
        "heat_insert",
        "tapped",
        "captive_nut",
        "bearing_seat",
    ] {
        let refused = submit(kind, wall.clone()).unwrap_err();
        assert_eq!(
            refused.field.as_deref(),
            Some("assertions[1].max_mm"),
            "{kind}"
        );
        assert!(
            refused.message.contains("axis_distance"),
            "{}",
            refused.message
        );
    }
    // The wall may be the face it measures to, and the hole one of the other
    // part's.
    let mut turned = wall.clone();
    (turned["ref"], turned["to"]) = (wall["to"].clone(), wall["ref"].clone());
    assert!(submit("clearance", turned.clone()).is_err());
    turned["to_part"] = json!("chassis");
    assert!(submit("clearance", turned.clone()).is_ok());
    turned["part"] = json!("chassis");
    turned["to_part"] = json!("upright");
    assert!(submit("clearance", turned).is_err());
    // The least alone, and the distance to the middle.
    let mut least = wall.clone();
    least.as_object_mut().unwrap().remove("max_mm");
    assert!(submit("clearance", least).is_ok());
    let mut middle = wall;
    middle["kind"] = json!("axis_distance");
    (middle["min_mm"], middle["max_mm"]) = (json!(4.95), json!(5.05));
    assert!(submit("clearance", middle.clone()).is_ok());
    // It needs a range and two faces, like any other.
    for (field, at) in [("ref", "assertions[1].ref"), ("to", "assertions[1].to")] {
        let mut without = middle.clone();
        without.as_object_mut().unwrap().remove(field);
        let refused = submit("clearance", without).unwrap_err();
        assert_eq!(refused.field.as_deref(), Some(at));
    }
    middle.as_object_mut().unwrap().remove("min_mm");
    assert!(submit("clearance", middle.clone()).is_ok());
    middle.as_object_mut().unwrap().remove("max_mm");
    assert!(submit("clearance", middle).is_err());
}

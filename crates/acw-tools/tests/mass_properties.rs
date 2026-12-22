//! ACW-51 (F-600): `mass_properties@1` weighs a part's bodies, as the
//! kernel measured them, with the material, walls and infill of the target
//! the part is made for. Standard parts are references and weigh nothing.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_print::{Catalog, Target};
use acw_tools::{
    CommandPath, CoreExecutor, Envelope, ErrorCode, Geometry, MemoryLog, Registry, Request,
    ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-22T10:00:00Z";

/// A stand-in for the worker. `plate` is a 40 × 20 × 6 mm box from the
/// origin, with a screw beside it; `screws` holds the screw alone;
/// `broken` fails at its feature `round`.
#[derive(Clone, Default)]
struct Scale;

fn box_body(a: f64, b: f64, c: f64) -> Value {
    let v = a * b * c;
    let centre = [a / 2.0, b / 2.0, c / 2.0];
    json!({
        "volume_mm3": v,
        "area_mm2": 2.0 * (a * b + a * c + b * c),
        "bbox_mm": { "min": [0.0, 0.0, 0.0], "max": [a, b, c] },
        "solids": 1, "faces": 6, "edges": 12,
        "centre_mm": centre,
        "inertia_mm5": [v * (b * b + c * c) / 12.0, v * (a * a + c * c) / 12.0,
                        v * (a * a + b * b) / 12.0, 0.0, 0.0, 0.0],
        "area_centre_mm": centre,
        "area_inertia_mm4": [1.0, 2.0, 3.0, 0.0, 0.0, 0.0],
    })
}

impl Geometry for Scale {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let screw = json!({ "volume_mm3": 150.0, "centre_mm": [60.0, 0.0, 0.0] });
        match request["part"].as_str().unwrap() {
            "plate" => Ok(json!({
                "bodies": { "main": box_body(40.0, 20.0, 6.0) },
                "standard_parts": { "screw": screw },
                "features": {},
            })),
            "screws" => Ok(json!({
                "bodies": {},
                "standard_parts": { "screw": screw },
                "features": {},
            })),
            "broken" => Err(
                ToolError::new(ErrorCode::KernelFailed, "the fillet does not fit")
                    .at_feature("round"),
            ),
            other => panic!("no part {other} expected"),
        }
    }
}

fn target(material: &str) -> Target {
    let catalog = Catalog::builtin().unwrap();
    let mut selection = catalog.default_selection("bambu-lab-p1s").unwrap();
    selection.material = material.into();
    catalog.resolve(&selection).unwrap()
}

/// A part's file: a circle drawn and extruded. What the stand-in for the
/// worker makes of it depends only on the part's id.
fn part(id: &str, feature: &str) -> Value {
    json!({
        "schema_version": 1, "part": id, "bodies": ["main"], "aliases": {},
        "features": [
            { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "20 mm" } }] },
            { "type": "extrude", "id": feature, "intent": "i-1", "profile": "outline",
              "distance": "6 mm", "operation": "new" },
        ]
    })
}

/// A project with the three parts, made for `target` when there is one.
fn project(target: Option<&Target>) -> CommandPath {
    let mut change = ChangeSet::default();
    for (id, feature) in [("plate", "block"), ("screws", "screw"), ("broken", "round")] {
        change = change.set_part(id, part(id, feature)).add_intent(
            "i-1",
            Intent {
                part: Some(id.into()),
                feature: None,
                text: "Why".into(),
                author: Author::User,
                at: AT.into(),
            },
        );
    }
    if let Some(target) = target {
        let name = target.name();
        change = change
            .set_target(&name, serde_json::to_value(target).unwrap())
            .set_default_target(Some(&name));
    }
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Scale),
        Transactions::new(state, 16),
    )
}

fn weigh(path: &mut CommandPath, input: Value) -> Envelope {
    let envelope = path.read(
        Request {
            tool: "mass_properties",
            input: &input,
            confirmation: None,
            at: AT,
        },
        &mut MemoryLog::default(),
    );
    Registry::new()
        .conforms("mass_properties", &envelope)
        .unwrap();
    envelope
}

#[test]
fn a_part_weighs_with_its_targets_material_walls_and_infill() {
    let petg = target("petg");
    let mut path = project(Some(&petg));
    let envelope = weigh(&mut path, json!({ "part": "plate" }));
    assert!(envelope.ok, "{envelope:?}");
    let m = &envelope.measure;
    // The screw is a reference: the volume is the box's alone.
    assert_eq!(m["volume_mm3"], 4800.0);
    // Two walls of 0.42 mm under every face, 15 % infill inside.
    assert_eq!(m["wall_count"], 2);
    assert_eq!(m["line_width_mm"], 0.42);
    assert_eq!(m["infill_pct"], 15.0);
    assert_eq!(m["material_source"], "default:petg");
    let rho = petg.material.density.g_per_cm3 * 1e-3;
    let want = rho * (0.15 * 4800.0 + 0.85 * 0.84 * 2320.0);
    assert!((m["mass_g"].as_f64().unwrap() - want).abs() < 1e-9);
    let centre: Vec<f64> = serde_json::from_value(m["centre_of_mass_mm"].clone()).unwrap();
    for (got, want) in centre.iter().zip([20.0, 10.0, 3.0]) {
        assert!((got - want).abs() < 1e-9, "{centre:?}");
    }
    assert_eq!(m["inertia_g_mm2"].as_array().unwrap().len(), 6);
    assert_eq!(envelope.affected, ["plate"]);
    assert!(envelope.change.is_none());
}

#[test]
fn the_calls_infill_and_the_material_change_the_mass() {
    let mut path = project(Some(&target("petg")));
    let solid = weigh(&mut path, json!({ "part": "plate", "infill_pct": 100 }));
    let petg = target("petg").material.density.g_per_cm3;
    assert!((solid.measure["mass_g"].as_f64().unwrap() - 4.8 * petg).abs() < 1e-9);
    assert_eq!(solid.measure["infill_pct"], 100.0);
    let pla = target("pla");
    let mut path = project(Some(&pla));
    let solid = weigh(&mut path, json!({ "part": "plate", "infill_pct": 100 }));
    let want = 4.8 * pla.material.density.g_per_cm3;
    assert!((solid.measure["mass_g"].as_f64().unwrap() - want).abs() < 1e-9);
    assert_eq!(solid.measure["material_source"], "default:pla");
}

#[test]
fn a_density_the_user_entered_is_named_as_such() {
    // The user's edit of PETG, pinned by set_target (AD-13): it cites
    // nothing.
    let mut edited = target("petg");
    edited.material.density.g_per_cm3 = 1.5;
    edited.material.density.cite.clear();
    let mut path = project(Some(&edited));
    let solid = weigh(&mut path, json!({ "part": "plate", "infill_pct": 100 }));
    assert_eq!(solid.measure["material_source"], "edited:petg");
    assert!((solid.measure["mass_g"].as_f64().unwrap() - 7.2).abs() < 1e-9);
}

#[test]
fn what_cannot_be_weighed_says_why() {
    let mut path = project(Some(&target("petg")));
    let refused = |envelope: Envelope| {
        assert!(!envelope.ok);
        envelope.error.unwrap()
    };
    let err = refused(weigh(&mut path, json!({ "part": "nowhere" })));
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert!(err.message.contains("no part"), "{}", err.message);
    // Standard parts alone are no body to weigh.
    let err = refused(weigh(&mut path, json!({ "part": "screws" })));
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert!(err.message.contains("no body"), "{}", err.message);
    // A part that does not rebuild: invalid input at its feature, since the
    // tool's errors hold no kernel failure.
    let err = refused(weigh(&mut path, json!({ "part": "broken" })));
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.part.as_deref(), Some("broken"));
    assert_eq!(err.feature.as_deref(), Some("round"));
    assert!(err.message.contains("does not rebuild"), "{}", err.message);
    // Without a target there is no material.
    let mut path = project(None);
    let err = refused(weigh(&mut path, json!({ "part": "plate" })));
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert!(err.message.contains("set_target"), "{}", err.message);
}

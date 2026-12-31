//! A part rebuilds through the core and the real geometry worker (F-104,
//! NF-09). How long it takes is measured on its own, in `rebuild_time.rs`
//! (NF-02).
//!
//! The tests need the geometry worker's Python, named by `ACW_PYTHON`: a
//! runtime staged with `workers/stage_runtime.py`. CI runs them in the
//! installer job on Linux, which stages one. Locally, from the repository's
//! folder (cargo runs the tests in the crate's folder, so the path is
//! absolute):
//!
//! ```text
//! ACW_PYTHON=$PWD/target/python-runtime/python/bin/python3 \
//!     cargo test -p acw-app --test rebuild -- --ignored --nocapture
//! ```

// Tests may unwrap (.claude/rules/rust.md).
#![allow(clippy::unwrap_used, clippy::expect_used)]
// The test prints what it measured to its own output; the app's lines
// pass the redaction filter (NF-13, crates/acw-app/clippy.toml).
#![allow(clippy::disallowed_macros)]

mod common;

use std::f64::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use acw_app::geometry::{WorkerGeometry, worker_spec};
use acw_app::selection::{FeatureId, Target, resolve};
use acw_app::workbench::{MeshState, PartMesh, Workbench};
use acw_core::Transactions;
use acw_core::transaction::NoJournal;
use acw_store::session::load_state;
use acw_store::{Project, layout};
use acw_tools::{
    CommandPath, Context, CoreExecutor, Envelope, ErrorCode, MemoryLog, Registry, Request, Sinks,
};
use acw_workers::Supervisor;
use common::{copy_dir, golden, open};
use serde_json::{Map, Value, json};

fn set(path: &mut CommandPath, name: &str, value: &str) -> Envelope {
    let input = json!({ "name": name, "value": value });
    let based_on = path.transactions().revision();
    path.hand(
        Request {
            tool: "set_parameter",
            input: &input,
            confirmation: None,
            at: "2026-12-18T10:00:00Z",
        },
        "edit",
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    )
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn an_edit_that_breaks_the_part_is_refused_at_the_feature() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("fifty", scratch.path());
    // A corner radius wider than half the deck: the fillet fails.
    let refused = set(&mut path, "corner_r", "60 mm");
    assert!(!refused.ok);
    let err = refused.error.unwrap();
    assert_eq!(err.code, ErrorCode::KernelFailed, "{err}");
    assert_eq!(err.part.as_deref(), Some("deck"));
    assert_eq!(err.feature.as_deref(), Some("corners"));
    assert_eq!(path.transactions().revision(), 1);
    // The core stops a request it cannot make before the worker sees it.
    let refused = set(&mut path, "standoff_h", "0 mm");
    let err = refused.error.unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput, "{err}");
    assert_eq!(err.part.as_deref(), Some("deck"));
    assert_eq!(err.feature.as_deref(), Some("standoff0"));
    assert_eq!(err.field.as_deref(), Some("distance"));
    // And a good edit still goes through.
    let edit = set(&mut path, "corner_r", "8 mm");
    assert!(edit.ok, "{edit:?}");
    assert_eq!(path.transactions().revision(), 2);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_shape_keeps_its_fillets_when_its_size_changes() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("shapes", scratch.path());
    // A larger corner radius and a longer slot: the fillets beside them
    // stay, and no reference moves (F-101, F-106).
    for (name, value) in [("corner_r", "8 mm"), ("slot_l", "14 mm")] {
        let edit = set(&mut path, name, value);
        assert!(edit.ok, "{name}: {edit:?}");
        assert_eq!(edit.warnings, [], "{name}");
    }
    assert_eq!(path.transactions().revision(), 3);
    // A radius that does not fit names the largest that does. So does a
    // plate that gets too narrow for its corners.
    for (name, value, part, largest) in [
        ("corner_r", "13.5 mm", "rounded_plate_wider", "20 mm"),
        ("plate_w", "28 mm", "rounded_plate_wider", "14 mm"),
        ("plate_w", "15 mm", "rounded_plate", "7.5 mm"),
    ] {
        let err = set(&mut path, name, value).error.unwrap();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{err}");
        assert_eq!(err.part.as_deref(), Some(part), "{err}");
        assert_eq!(err.feature.as_deref(), Some("outline"));
        assert_eq!(err.field.as_deref(), Some("entities[0].rect.corner_radius"));
        let says = format!("the largest that fits is {largest}");
        assert!(err.message.contains(&says), "{err}");
        assert_eq!(path.transactions().revision(), 3);
    }
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_groove_that_splits_the_top_is_reported_as_a_moved_reference() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("split", scratch.path());
    let moved = |envelope: &Envelope| -> Vec<String> {
        assert!(envelope.ok, "{envelope:?}");
        envelope
            .warnings
            .iter()
            .map(|w| {
                assert_eq!(w.code, "REF_MOVED");
                assert_eq!(w.part.as_deref(), Some("grooved"));
                format!(
                    "{} {}: {}",
                    w.feature.as_deref().unwrap(),
                    w.reference.as_deref().unwrap(),
                    w.message.as_deref().unwrap()
                )
            })
            .collect()
    };
    // The groove runs out at the back, so the top is two faces now, and the
    // chamfer of its front edges takes both (F-106; Appendix B, 5.4).
    let longer = set(&mut path, "slot_l", "45 mm");
    assert_eq!(
        moved(&longer),
        ["edge base.end: it resolved to 1 face before this change and to 2 faces now"]
    );
    // A groove that is only deeper moves no reference.
    let deeper = set(&mut path, "slot_depth", "3 mm");
    assert!(moved(&deeper).is_empty());
    let shorter = set(&mut path, "slot_l", "30 mm");
    assert_eq!(
        moved(&shorter),
        ["edge base.end: it resolved to 2 faces before this change and to 1 face now"]
    );
    assert_eq!(path.transactions().revision(), 4);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_hand_edit_of_a_feature_is_measured_on_the_worker_s_rebuild() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("split", scratch.path());
    let based_on = path.transactions().revision();
    // F-107: the slot's own depth, not the parameter it was built with.
    let edited = path.hand(
        Request {
            tool: "set_feature",
            input: &json!({ "part": "grooved", "id": "slot", "set": { "distance_mm": 3 } }),
            confirmation: None,
            at: "2026-12-18T10:00:00Z",
        },
        "edit",
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    );
    assert!(edited.ok, "{edited:?}");
    // The 60 x 40 x 6 mm plate loses a 4 x 29 x 3 mm slot and the 0.5 mm
    // chamfer of its front edge either side of the slot: 14400 - 348 - 7.
    // The golden part, with a 2 mm slot, is 14161 mm³.
    let close = |key: &str, want: f64| {
        let got = edited.measure[key].as_f64().unwrap();
        assert!((got - want).abs() <= 14_400.0 * 1e-4, "{key}: {got}");
    };
    close("volume_mm3", 14_045.0);
    close("volume_change_mm3", -116.0);
    let size: Vec<f64> = edited.measure["bbox_mm"]["size"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    for (got, want) in size.iter().zip([60.0, 40.0, 6.0]) {
        assert!((got - want).abs() <= want * 1e-4, "size {size:?}");
    }
    // A deeper slot keeps its names, so the edit made none.
    assert_eq!(edited.measure["faces_made"], json!([]));
    let graph = path.transactions().state().part("grooved").unwrap();
    assert_eq!(graph["features"][3]["distance"], "3 mm");
}

/// A golden project made for PETG on a P1S, as `set_target` pins it.
fn made_for_petg(name: &str, scratch: &Path) -> (CommandPath, f64) {
    let catalog = acw_print::Catalog::builtin().unwrap();
    let mut selection = catalog.default_selection("bambu-lab-p1s").unwrap();
    selection.material = "petg".into();
    let target = catalog.resolve(&selection).unwrap();
    let density = target.material.density.g_per_cm3;
    let change = acw_core::ChangeSet::default()
        .set_target(&target.name(), serde_json::to_value(&target).unwrap())
        .set_default_target(Some(&target.name()));
    (common::open_with(name, scratch, &change), density)
}

fn weigh(path: &mut CommandPath, input: Value) -> Envelope {
    let envelope = path.read(
        Request {
            tool: "mass_properties",
            input: &input,
            confirmation: None,
            at: "2026-12-22T10:00:00Z",
        },
        &mut MemoryLog::default(),
    );
    assert!(envelope.ok, "{envelope:?}");
    envelope
}

/// ACW-51, "Done when": `mass_properties` weighs a part on the worker's
/// rebuild, with the material's density and the infill, and standard parts
/// weigh nothing (F-600, F-401).
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_part_is_weighed_on_the_worker_s_rebuild() {
    let scratch = tempfile::tempdir().unwrap();
    let (mut path, density) = made_for_petg("split", scratch.path());
    let number = |e: &Envelope, key: &str| e.measure[key].as_f64().unwrap();
    // The golden plate with its slot and chamfer: 14161 mm³, 60 × 40 × 6 mm.
    let solid = weigh(&mut path, json!({ "part": "grooved", "infill_pct": 100 }));
    let volume = number(&solid, "volume_mm3");
    assert!((volume - 14_161.0).abs() <= 14_161.0 * 1e-4, "{volume}");
    assert!((number(&solid, "mass_g") - density * volume * 1e-3).abs() < 1e-9);
    let centre = &solid.measure["centre_of_mass_mm"];
    // The slot and the chamfer take a little from the front and the top.
    for (axis, middle) in [(0, 30.0), (1, 20.0), (2, 3.0)] {
        let got = centre[axis].as_f64().unwrap();
        assert!((got - middle).abs() < 1.0, "{centre}");
    }
    // The plate's inertia about its own centre: close to a solid box's.
    let izz = solid.measure["inertia_g_mm2"][2].as_f64().unwrap();
    let mass = number(&solid, "mass_g");
    let box_izz = mass * (60.0_f64.powi(2) + 40.0_f64.powi(2)) / 12.0;
    assert!(
        (izz - box_izz).abs() < box_izz * 0.02,
        "{izz} against {box_izz}"
    );
    // With the profile's walls and infill it weighs less, and says what it
    // assumed.
    let printed = weigh(&mut path, json!({ "part": "grooved" }));
    assert!(number(&printed, "mass_g") < mass);
    assert_eq!(printed.measure["wall_count"], 2);
    assert_eq!(printed.measure["infill_pct"], 15.0);
    assert_eq!(printed.measure["material_source"], "default:petg");

    // Screws, nuts, inserts and a bearing stand in the axle plate as
    // references: the volume is the plate's alone.
    let (mut path, _) = made_for_petg("standard-parts", scratch.path());
    let plate = weigh(
        &mut path,
        json!({ "part": "axle_plate", "infill_pct": 100 }),
    );
    let volume = number(&plate, "volume_mm3");
    assert!((volume - 39_319.575).abs() <= 39_319.575 * 1e-4, "{volume}");
}

/// ACW-52, "Done when": exports land in the project's `exports/`, through
/// the same path as the window's command and the agent's call (F-702).
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_part_exports_to_the_project_in_every_format() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("split", scratch.path());
    let root = scratch.path().join("split");
    let mut export = |format: &str| {
        let input = json!({ "part": "grooved", "format": format });
        let envelope = path.hand(
            Request {
                tool: "export",
                input: &input,
                confirmation: None,
                at: "2026-12-22T10:00:00Z",
            },
            "export",
            1,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        );
        path.registry().conforms("export", &envelope).unwrap();
        assert!(envelope.ok, "{envelope:?}");
        assert!(envelope.warnings.is_empty(), "{envelope:?}");
        envelope.measure
    };
    let mut versions = Vec::new();
    for (format, start) in [
        ("step", b"ISO-10303-21;".as_slice()),
        ("3mf", b"PK\x03\x04".as_slice()),
        ("stl", b"".as_slice()),
    ] {
        let measure = export(format);
        let version = measure["version"].as_str().unwrap().to_owned();
        let file = measure["file"].as_str().unwrap();
        assert_eq!(file, format!("exports/Grooved-{version}.{format}"));
        let data = std::fs::read(root.join(file)).unwrap();
        assert!(data.starts_with(start), "{format}");
        assert_eq!(measure["bytes"], data.len());
        // The golden part's volume, within 0.01% (NF-09).
        let volume = measure["volume_mm3"].as_f64().unwrap();
        assert!((volume - 14_161.0).abs() <= 14_161.0 * 1e-4, "{volume}");
        // Only a mesh has triangles.
        assert_eq!(measure.contains_key("triangles"), format != "step");
        // The same part again is the same file (NF-09).
        assert_eq!(export(format), measure);
        versions.push(version);
    }
    versions.dedup();
    assert_eq!(versions.len(), 1, "one part, one version: {versions:?}");
    let files = std::fs::read_dir(root.join(layout::EXPORTS)).unwrap();
    assert_eq!(files.count(), 3);
    assert_eq!(path.transactions().revision(), 1);
}

/// ACW-156 (F-702, NF-09): a coarser export of a version stands beside the
/// finest one, which stays byte for byte what it was, and STEP knows no
/// resolution. The same choice gives the same file again.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_coarser_export_is_another_file_of_the_same_version() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("standard-parts", scratch.path());
    made_for_pla(&mut path);
    let root = scratch.path().join("standard-parts");
    let mut call = |tool: &str, input: Value| {
        let based_on = path.transactions().revision();
        let envelope = path.hand(
            Request {
                tool,
                input: &input,
                confirmation: None,
                at: "2026-12-27T10:00:00Z",
            },
            tool,
            based_on,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        );
        assert!(envelope.ok, "{envelope:?}");
        envelope.measure
    };
    let read = |measure: &Map<String, Value>| {
        let file = measure["file"].as_str().unwrap();
        std::fs::read(root.join(file)).unwrap()
    };
    let part = json!({ "part": "axle_plate" });
    let as_a = |format: &str| json!({ "part": "axle_plate", "format": format });
    let fine = call("export", as_a("stl"));
    let version = fine["version"].as_str().unwrap().to_owned();
    let bytes = read(&fine);
    let step = call("export", as_a("step"));
    let mut triangles = vec![fine["triangles"].as_u64().unwrap()];
    for name in ["standard", "coarse"] {
        call("set_export_resolution", json!({ "resolution": name }));
        let stl = call("export", as_a("stl"));
        let file = |end: &str| format!("exports/Axle plate-{version}-{name}{end}");
        assert_eq!(stl["file"], file(".stl"));
        assert_eq!(read(&call("export", as_a("stl"))), read(&stl));
        // 84 bytes and 50 for each triangle: the file is the coarser one.
        triangles.push(stl["triangles"].as_u64().unwrap());
        assert_eq!(
            read(&stl).len() as u64,
            84 + 50 * triangles[triangles.len() - 1]
        );
        let print = call("export_slicer_3mf", part.clone());
        assert_eq!(print["file"], file("-print.3mf"));
        assert_eq!(print["triangles"], stl["triangles"]);
        assert_eq!(call("export", as_a("step")), step);
    }
    assert!(triangles.is_sorted_by(|a, b| a > b), "{triangles:?}");
    call("set_export_resolution", json!({ "resolution": "fine" }));
    assert_eq!(call("export", as_a("stl")), fine);
    assert_eq!(read(&fine), bytes);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_menu_and_the_ai_make_the_same_fillet_and_chamfer() {
    // AC-23: a fillet and a chamfer, once by hand with the input the
    // right-click menu's form sends and once in an AI turn, on edges whose
    // two faces have names of their own.
    for (tool, field, value, side) in [
        ("add_fillet", "radius_mm", json!(1), "plate.side[e_front]"),
        (
            "add_chamfer",
            "distance_mm",
            json!(0.5),
            "plate.side[e_back]",
        ),
    ] {
        let scratch = tempfile::tempdir().unwrap();
        let mut path = open("bracket", scratch.path());
        let input = |id: &str, why: &str| {
            json!({ "part": "base_plate", "id": id, "intent": why, field: value,
                    "edges": [{ "id": "e1", "edge": ["plate.start", side] }] })
        };
        same_by_hand_and_by_ai(&mut path, tool, &input, ".face");
    }
}

/// The golden bracket made for PLA on a P1S, whose default fit table gives
/// the numbers (sliding 0.2 mm), with its plate 8 mm thick, so holes and
/// slots a few millimetres deep have a floor.
fn bracket_for_pla(scratch: &Path) -> CommandPath {
    let mut path = open("bracket", scratch);
    made_for_pla(&mut path);
    let thicker = set(&mut path, "plate_t", "8 mm");
    assert!(thicker.ok, "{thicker:?}");
    path
}

/// Makes the project's parts for PLA on a P1S.
fn made_for_pla(path: &mut CommandPath) {
    let target = json!({ "printer": "bambu-lab-p1s", "material": "pla" });
    let confirmation = path
        .registry()
        .check(&acw_tools::Context::user(), "set_target", &target)
        .ok()
        .map(|checked| acw_tools::Confirmation::user_clicked(&checked));
    let targeted = by_hand(path, "set_target", &target, confirmation.as_ref());
    assert!(targeted.ok, "{targeted:?}");
}

/// Calls `tool` as the window does, as one undo step.
fn by_hand(
    path: &mut CommandPath,
    tool: &str,
    input: &Value,
    confirmation: Option<&acw_tools::Confirmation>,
) -> Envelope {
    let based_on = path.transactions().revision();
    path.hand(
        Request {
            tool,
            input,
            confirmation,
            at: "2026-12-22T10:00:00Z",
        },
        tool,
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    )
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_menu_and_the_ai_make_the_same_pin_hole() {
    // AC-23 for add_pin (ACW-56, F-503): the hole for a 3 mm pin, 5 mm long,
    // with a sliding fit, as the menu's form sends it. The fit table makes
    // it 0.2 mm wider on each side and 0.2 mm deeper.
    let scratch = tempfile::tempdir().unwrap();
    let mut path = bracket_for_pla(scratch.path());
    let input = |id: &str, why: &str| {
        json!({ "part": "base_plate", "id": id, "intent": why,
                "on": { "face": "plate.end" }, "end": "hole", "fit": "sliding",
                "diameter_mm": 3, "length_mm": 5,
                "at": [{ "id": "p1", "at_mm": [20, 14] }] })
    };
    let measure = same_by_hand_and_by_ai(&mut path, "add_pin", &input, "[p1].wall");
    assert_eq!(measure["d_mm"], json!(3.4));
    assert_eq!(measure["length_mm"], json!(5.2));
    assert_eq!(measure["fit_source"], json!("default:bambu-lab-p1s/pla"));
    let cylinder = PI / 4.0 * 3.4_f64.powi(2) * 5.2;
    let change = -measure["volume_change_mm3"].as_f64().unwrap();
    assert!(
        (change - cylinder).abs() < cylinder * 1e-4,
        "{change} vs {cylinder}"
    );
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn an_alignment_pin_and_a_dovetail_slot_are_built_as_their_rules_size_them() {
    // F-503: an ISO 8734 pin of 4 mm with its 0.63 mm chamfer stands on the
    // plate's top, and a dovetail slot for a tail 2 mm deep runs 20 mm along
    // it, clear of the pocket, the slot and the boss.
    use acw_tools::{Context, Phase};
    let scratch = tempfile::tempdir().unwrap();
    let mut path = bracket_for_pla(scratch.path());
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Act);
    let at = "2026-12-22T10:00:00Z";
    path.begin(&agent, path.transactions().revision(), at, &mut log)
        .unwrap();
    let mut call = |tool: &str, input: Value| {
        let envelope = path.call(
            &agent,
            Request {
                tool,
                input: &input,
                confirmation: None,
                at,
            },
            &mut log,
        );
        assert!(envelope.ok, "{tool}: {envelope:?}");
        envelope.measure
    };
    let measured =
        |measure: &serde_json::Map<String, Value>, what: &str| measure[what].as_f64().unwrap();

    let pin = call(
        "add_alignment_pin",
        json!({ "part": "base_plate", "id": "locator", "intent": "Locates the cover",
            "on": { "face": "plate.end" }, "end": "pin", "fit": "sliding",
            "diameter_mm": 4, "length_mm": 5, "at": [{ "id": "p1", "at_mm": [-25, 15] }] }),
    );
    assert_eq!(pin["chamfer_mm"], json!(0.63));
    assert_eq!(pin["fit_source"], json!("input"));
    // A cylinder up to the chamfer, then a 45 degree cone cut short.
    let (r, c) = (2.0_f64, 0.63_f64);
    let tip = r - c;
    let solid = PI * r * r * (5.0 - c) + PI * c / 3.0 * (r * r + r * tip + tip * tip);
    let added = measured(&pin, "volume_change_mm3");
    assert!((added - solid).abs() < solid * 1e-4, "{added} vs {solid}");
    let radius = call(
        "measure",
        json!({ "part": "base_plate", "what": "radius", "refs": [{ "face": "locator[p1].outer" }] }),
    );
    assert!(
        (measured(&radius, "radius_mm") - r).abs() < 1e-6,
        "{radius:?}"
    );
    // The pin stands 5 mm on the 8 mm plate. The plate's top has a hole
    // under the pin, so the height is taken from the plate's bottom.
    let high = call(
        "measure",
        json!({ "part": "base_plate", "what": "distance",
            "refs": [{ "face": "locator[p1].top" }, { "face": "plate.start" }] }),
    );
    assert!(
        (measured(&high, "distance_mm") - 13.0).abs() < 1e-6,
        "{high:?}"
    );

    let slot = call(
        "add_dovetail",
        json!({ "part": "base_plate", "id": "rail", "intent": "Takes the cover's tail",
            "on": { "face": "plate.end" }, "end": "slot", "fit": "sliding",
            "from_mm": [0, -14], "to_mm": [20, -14], "depth_mm": 2 }),
    );
    // The neck grows by 2 c / sin 60 and the depth by c; the flanks lean at
    // 60 degrees; the slot runs c past each end.
    assert_eq!(slot["neck_mm"], json!(8.462));
    assert_eq!(slot["depth_mm"], json!(2.2));
    assert_eq!(slot["wide_mm"], json!(11.002));
    assert_eq!(slot["extend_mm"], json!(0.2));
    assert_eq!(slot["fit_source"], json!("default:bambu-lab-p1s/pla"));
    let prism = (8.462 + 11.002) / 2.0 * 2.2 * (20.0 + 2.0 * 0.2);
    let removed = -measured(&slot, "volume_change_mm3");
    assert!(
        (removed - prism).abs() < prism * 1e-4,
        "{removed} vs {prism}"
    );
    let deep = call(
        "measure",
        json!({ "part": "base_plate", "what": "distance",
            "refs": [{ "face": "rail.floor" }, { "face": "plate.end" }] }),
    );
    assert!(
        (measured(&deep, "distance_mm") - 2.2).abs() < 1e-6,
        "{deep:?}"
    );
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_snap_fits_hook_and_catch_are_built_as_their_rules_size_them() {
    // F-503: a hook 15 mm to its barb, 6 mm wide, with a 1.2 mm undercut,
    // stands on the plate's top, its barb pointing along +Y; PLA's strain
    // limit makes its arm 1.704 mm thick. A catch for the same hook, with
    // a sliding fit, is cut into the plate clear of the pocket.
    use acw_tools::{Context, Phase};
    let scratch = tempfile::tempdir().unwrap();
    let mut path = bracket_for_pla(scratch.path());
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Act);
    let at = "2026-12-22T10:00:00Z";
    path.begin(&agent, path.transactions().revision(), at, &mut log)
        .unwrap();
    let mut call = |tool: &str, input: Value| {
        let envelope = path.call(
            &agent,
            Request {
                tool,
                input: &input,
                confirmation: None,
                at,
            },
            &mut log,
        );
        assert!(envelope.ok, "{tool}: {envelope:?}");
        envelope.measure
    };
    let measured =
        |measure: &serde_json::Map<String, Value>, what: &str| measure[what].as_f64().unwrap();
    let snap = |id: &str, end: &str, toward: f64, point: [f64; 2]| {
        json!({ "part": "base_plate", "id": id, "intent": "Holds the cover shut",
            "on": { "face": "plate.end" }, "end": end, "toward_deg": toward,
            "length_mm": 15, "width_mm": 6, "undercut_mm": 1.2, "use": "once",
            "fit": "sliding", "at": [{ "id": "p1", "at_mm": point }] })
    };

    let hook = call("add_snap_fit", snap("clip", "hook", 90.0, [-24.0, -14.0]));
    assert_eq!(hook["thickness_mm"], json!(1.704));
    assert_eq!(hook["root_fillet_mm"], json!(0.852));
    assert_eq!(hook["lead_mm"], json!(2.078));
    assert_eq!(hook["fit_source"], json!("material:pla"));
    // The arm to its tip, the barb's triangle, and the root's two fillets.
    let (t, w, l, u, lead, r) = (1.704, 6.0, 15.0, 1.2, 2.078, 0.852);
    let solid = t * w * (l + lead) + u * lead / 2.0 * w + 2.0 * r * r * (1.0 - PI / 4.0) * w;
    let added = measured(&hook, "volume_change_mm3");
    assert!((added - solid).abs() < solid * 1e-4, "{added} vs {solid}");
    let distance =
        |call: &mut dyn FnMut(&str, Value) -> serde_json::Map<String, Value>, a: &str, b: &str| {
            let m = call(
                "measure",
                json!({ "part": "base_plate", "what": "distance",
                "refs": [{ "face": a }, { "face": b }] }),
            );
            m["distance_mm"].as_f64().unwrap()
        };
    // The barb's underside stands 15 mm above the plate's top, and the
    // arm is as thick as the rules say.
    let under = distance(&mut call, "clip[p1].under", "plate.end");
    assert!((under - l).abs() < 1e-6, "{under}");
    let thick = distance(&mut call, "clip[p1].side[front]", "clip[p1].side[back]");
    assert!((thick - t).abs() < 1e-6, "{thick}");

    let catch = call("add_snap_fit", snap("keeper", "catch", 0.0, [22.0, 10.0]));
    // The barb grown by 0.2 mm on each side, and its undercut by 0.2 mm.
    assert_eq!(catch["width_mm"], json!(6.4));
    assert_eq!(catch["length_mm"], json!(2.478));
    assert_eq!(catch["depth_mm"], json!(1.4));
    assert_eq!(catch["fit_source"], json!("default:bambu-lab-p1s/pla"));
    let pocket = 6.4 * 2.478 * 1.4;
    let removed = -measured(&catch, "volume_change_mm3");
    assert!(
        (removed - pocket).abs() < pocket * 1e-4,
        "{removed} vs {pocket}"
    );
    let deep = distance(&mut call, "keeper[p1].floor", "plate.end");
    assert!((deep - 1.4).abs() < 1e-6, "{deep}");
    let wide = distance(&mut call, "keeper[p1].side[right]", "keeper[p1].side[left]");
    assert!((wide - 6.4).abs() < 1e-6, "{wide}");
    let long = distance(&mut call, "keeper[p1].side[front]", "keeper[p1].side[back]");
    assert!((long - 2.478).abs() < 1e-6, "{long}");
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_menu_and_the_ai_make_the_same_insert_hole() {
    // AC-23 for add_hole (ACW-56): an M3 heat insert at a typed position on
    // the plate's top, with the input the menu's form sends. The 6.7 mm deep
    // insert hole has a floor in the 8 mm plate.
    let scratch = tempfile::tempdir().unwrap();
    let mut path = bracket_for_pla(scratch.path());
    let input = |id: &str, why: &str| {
        json!({ "part": "base_plate", "id": id, "intent": why,
                "on": { "face": "plate.end" }, "kind": "heat_insert", "size": "M3",
                "at": [{ "id": "p1", "at_mm": [20, 14] }] })
    };
    let measure = same_by_hand_and_by_ai(&mut path, "add_hole", &input, "[p1].wall");
    assert_eq!(measure["hole_d_mm"], json!(4.404));
    assert_eq!(measure["hole_depth_mm"], json!(6.7));
    assert_eq!(measure["fit_source"], json!("default:bambu-lab-p1s/pla"));
    // The kernel's volume: a cylinder of the hole's diameter and depth.
    let cylinder = PI / 4.0 * 4.404_f64.powi(2) * 6.7;
    let change = -measure["volume_change_mm3"].as_f64().unwrap();
    assert!(
        (change - cylinder).abs() < cylinder * 1e-4,
        "{change} vs {cylinder}"
    );
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_menu_and_the_ai_make_the_same_text() {
    // AC-23 for add_text (ACW-99): letters 6 mm high, 0.6 mm deep, in the
    // bracket's top. The letters come from the app's own lettering.
    let scratch = tempfile::tempdir().unwrap();
    let mut path = bracket_for_pla(scratch.path());
    let input = |id: &str, why: &str| {
        json!({ "part": "base_plate", "id": id, "intent": why,
                "on": { "face": "plate.end" }, "text": "L", "style": "engraved",
                "height_mm": 6, "depth_mm": 0.6, "at_mm": [20, 14] })
    };
    let measure = same_by_hand_and_by_ai(&mut path, "add_text", &input, ".floor");
    // The catalogue's example is this text.
    let example = Registry::new().find("add_text").unwrap().example().measure;
    for key in ["width_mm", "detail_mm"] {
        assert_eq!(measure[key], example[key], "{key}");
    }
    let (change, known) = (
        measure["volume_change_mm3"].as_f64().unwrap(),
        example["volume_change_mm3"].as_f64().unwrap(),
    );
    assert!((change - known).abs() < 0.05, "{change} vs {known}");
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_tool_bar_and_the_ai_make_the_same_features() {
    // AC-23 for the tools only the Design tool bar has a form for (ACW-113):
    // each with the input its form sends, on sketches and a hole that are
    // there. Every one cuts into the 8 mm plate, clear of its other features.
    let scratch = tempfile::tempdir().unwrap();
    let mut path = bracket_for_pla(scratch.path());
    let circle = |centre: [f64; 2], d: f64| json!([{ "id": "c", "circle": { "centre_mm": centre, "d_mm": d } }]);
    let notch = json!([
        line("n_in", [26.0, 6.0], [26.0, 9.0]),
        line("n_top", [26.0, 9.0], [29.0, 9.0]),
        line("n_out", [29.0, 9.0], [29.0, 6.0]),
        line("n_bottom", [29.0, 6.0], [26.0, 6.0]),
    ]);
    for (tool, id, more) in [
        (
            "add_sketch",
            "wide",
            json!({ "on": { "face": "plate.end" }, "entities": circle([22.0, 13.0], 5.0) }),
        ),
        (
            "add_sketch",
            "narrow",
            json!({ "on": { "plane": "XY", "offset_mm": 4 }, "entities": circle([22.0, 13.0], 2.0) }),
        ),
        (
            "add_sketch",
            "notch",
            json!({ "on": { "plane": "XZ" }, "entities": notch }),
        ),
        (
            "add_hole",
            "screw",
            json!({ "on": { "face": "plate.end" }, "kind": "plain", "diameter_mm": 3, "depth_mm": "through",
                    "at": [{ "id": "p1", "at_mm": [22, 13] }] }),
        ),
    ] {
        let mut input =
            json!({ "part": "base_plate", "id": id, "intent": "What the forms work on" });
        input
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let based_on = path.transactions().revision();
        let made = path.hand(
            Request {
                tool,
                input: &input,
                confirmation: None,
                at: "2026-12-23T10:00:00Z",
            },
            id,
            based_on,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        );
        assert!(made.ok, "{id}: {made:?}");
    }

    let corner = json!(["plate.side[e_right]", "plate.side[e_back]"]);
    let mut volumes = Vec::new();
    for (tool, more, made) in [
        // Out of the face the sketch lies on, a cut has to go backward.
        (
            "add_extrude",
            json!({ "profile": "wide", "distance_mm": 3, "operation": "cut", "direction": "reverse" }),
            ".side[c]",
        ),
        (
            "add_revolve",
            json!({ "profile": "notch", "axis": { "axis": "Z" }, "operation": "cut", "angle_deg": 90 }),
            ".side[n_in]",
        ),
        (
            "add_loft",
            json!({ "profiles": ["narrow", "wide"], "operation": "cut", "ruled": false }),
            ".",
        ),
        (
            "add_pattern",
            json!({ "features": ["screw"],
                    "linear": { "direction": { "axis": "X", "reverse": true }, "count": 2, "spacing_mm": 6 } }),
            "[1]/screw[p1].wall",
        ),
        (
            "add_pattern",
            json!({ "features": ["screw"], "polar": { "axis": { "edge": corner }, "count": 2, "angle_deg": 30 } }),
            "[1]/screw[p1].wall",
        ),
        (
            "add_mirror",
            json!({ "features": ["screw"], "plane": { "plane": "YZ", "offset_mm": 2 } }),
            "[1]/screw[p1].wall",
        ),
    ] {
        let input = |id: &str, why: &str| {
            let mut input = json!({ "part": "base_plate", "id": id, "intent": why });
            input
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            input
        };
        let measure = same_by_hand_and_by_ai(&mut path, tool, &input, made);
        volumes.push(-measure["volume_change_mm3"].as_f64().unwrap());
        let revision = path.transactions().revision();
        path.undo(
            acw_tools::Actor::User,
            revision,
            "2026-12-23T10:00:00Z",
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        )
        .unwrap();
    }
    // Each copy of the 3 mm hole goes through the plate too.
    let hole = PI / 4.0 * 9.0 * 8.0;
    for copy in &volumes[3..] {
        assert!((copy - hole).abs() < hole * 1e-4, "{copy} vs {hole}");
    }
}

/// Calls `tool` once by hand and once in an AI turn, on `path` as it is,
/// and checks that both make the same feature and the same measurements,
/// apart from the feature's id and reason. Each makes the face
/// `<id><made>` and takes material away. Returns the measurements, with
/// `<id>` for the feature's id.
fn same_by_hand_and_by_ai(
    path: &mut CommandPath,
    tool: &str,
    input: &dyn Fn(&str, &str) -> Value,
    made: &str,
) -> Value {
    use acw_tools::{Actor, Context, Phase};
    let at = "2026-12-22T10:00:00Z";
    let part = input("x", "x")["part"].as_str().unwrap().to_string();
    let feature = |path: &CommandPath, id: &str| {
        let graph = path.transactions().state().part(&part).unwrap().clone();
        let mut feature = graph["features"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .clone();
        assert_eq!(feature["id"], id);
        feature["id"] = Value::Null;
        feature["intent"] = Value::Null;
        feature
    };
    let measured = |envelope: &Envelope, id: &str| {
        assert!(envelope.ok, "{tool}: {envelope:?}");
        let faces = envelope.measure["faces_made"].to_string();
        assert!(faces.contains(&format!("{id}{made}")), "{faces}");
        assert!(envelope.measure["volume_change_mm3"].as_f64().unwrap() < -0.1);
        let text = json!(envelope.measure).to_string().replace(id, "<id>");
        serde_json::from_str::<Value>(&text).unwrap()
    };
    let mut log = MemoryLog::default();
    let based_on = path.transactions().revision();
    let by_hand = path.hand(
        Request {
            tool,
            input: &input("by_hand_1", "By hand"),
            confirmation: None,
            at,
        },
        &format!("Add {part}.by_hand_1"),
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut log,
        },
    );
    let hand_measure = measured(&by_hand, "by_hand_1");
    let hand_feature = feature(path, "by_hand_1");
    let revision = path.transactions().revision();
    path.undo(
        Actor::User,
        revision,
        at,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut log,
        },
    )
    .unwrap();

    let agent = Context::agent(Phase::Act);
    path.begin(&agent, path.transactions().revision(), at, &mut log)
        .unwrap();
    let by_ai = path.call(
        &agent,
        Request {
            tool,
            input: &input("by_ai", "The user asked for it"),
            confirmation: None,
            at,
        },
        &mut log,
    );
    let ai_measure = measured(&by_ai, "by_ai");
    path.accept(
        &Context::user(),
        "The AI's",
        at,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut log,
        },
    )
    .unwrap();
    assert_eq!(hand_feature, feature(path, "by_ai"), "{tool}");
    assert_eq!(hand_measure, ai_measure, "{tool}");
    hand_measure
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_rebuild_writes_the_part_s_mesh_to_the_project_s_cache() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("fifty", scratch.path());
    let meshes = layout::mesh_dir(&scratch.path().join("fifty"));
    let files = || -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = std::fs::read_dir(&meshes)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        found.sort();
        found
    };
    let edit = set(&mut path, "deck_t", "4.5 mm");
    assert!(edit.ok, "{edit:?}");
    // The first edit after opening also rebuilds the state before it, for
    // the reference check: one mesh for each state of the deck's body.
    let written = files();
    assert_eq!(written.len(), 2, "{written:?}");
    for file in &written {
        let bytes = std::fs::read(file).unwrap();
        assert_eq!(&bytes[..4], b"ACWM");
        // Named after its bytes (AD-05): 64 hex digits.
        let name = file.file_stem().unwrap().to_str().unwrap();
        assert_eq!(name.len(), 64);
        assert!(name.bytes().all(|b| b.is_ascii_hexdigit()));
    }
    // Going back to a state the deck held writes nothing new.
    let back = set(&mut path, "deck_t", "4 mm");
    assert!(back.ok, "{back:?}");
    assert_eq!(files(), written);
}

/// The golden project `name` opened as the app opens it, and what its
/// viewport shows once every part is built.
fn viewed(name: &str, scratch: &Path) -> (PathBuf, Vec<PartMesh>) {
    let python = std::env::var_os("ACW_PYTHON").expect("set ACW_PYTHON to the worker's Python");
    let root = scratch.join(name);
    copy_dir(&golden(name), &root);
    let runtime = tauri::async_runtime::handle().inner().clone();
    let supervisor = {
        let _entered = runtime.enter();
        let mut spec = worker_spec(PathBuf::from(python), None);
        spec.call_limit = Duration::from_secs(180);
        Arc::new(Supervisor::new([spec]))
    };
    let mut wb = Workbench::new();
    wb.set_geometry(Arc::new(move |project: &Path| {
        Box::new(
            WorkerGeometry::new(Arc::clone(&supervisor), runtime.clone())
                .with_meshes(&layout::mesh_dir(project)),
        )
    }));
    wb.open(&root, "2026-12-18T10:00:00Z").unwrap();
    wb.publish();
    assert!(wb.view_waiting());
    while wb.build_view() {}
    wb.publish();
    let meshes = wb.snapshot().slices.meshes;
    for part in &meshes {
        assert_eq!(part.state, MeshState::Ready, "{:?}", part.error);
    }
    (root, meshes)
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn standard_parts_show_beside_the_bodies() {
    let scratch = tempfile::tempdir().unwrap();
    let (_, meshes) = viewed("standard-parts", scratch.path());
    let plate = meshes.iter().find(|m| m.part == "axle_plate").unwrap();
    assert_eq!(plate.error, None);
    let shown: Vec<(&str, bool)> = plate
        .bodies
        .iter()
        .map(|b| (b.body.as_str(), b.standard_part))
        .collect();
    assert_eq!(
        shown,
        [
            ("main", false),
            ("bearing", true),
            ("bolts", true),
            ("inserts", true),
            ("nut", true),
            ("screw", true),
            ("shaft", true),
        ]
    );
    // A click on the bearing names its face, as on a body (F-110).
    let bearing = &plate.bodies[1];
    let outer = bearing
        .faces
        .iter()
        .position(|names| names.iter().any(|n| n == "bearing[c].outer"))
        .unwrap();
    let picked = resolve(
        &Target::Face {
            handle: bearing.handle.clone(),
            face: outer,
            part: None,
        },
        &meshes,
    )
    .unwrap();
    assert_eq!(
        picked[0].reference,
        Some(json!({ "face": "bearing[c].outer" }))
    );
    // The project panel's list selects all that a feature placed.
    let bolts = Target::Features(vec![FeatureId {
        part: "axle_plate".into(),
        feature: "bolts".into(),
    }]);
    let picked = resolve(&bolts, &meshes).unwrap();
    assert_eq!(picked[0].reference, Some(json!({ "feature": "bolts" })));
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn components_show_beside_the_bodies() {
    // ACW-106: a motor under its mount shows as what it is, bought.
    let scratch = tempfile::tempdir().unwrap();
    let (_, meshes) = viewed("components", scratch.path());
    let mount = meshes.iter().find(|m| m.part == "motor_mount").unwrap();
    let shown: Vec<(&str, bool)> = mount
        .bodies
        .iter()
        .map(|b| (b.body.as_str(), b.standard_part))
        .collect();
    assert_eq!(shown, [("main", false), ("motor", true)]);
    // A click on the motor names the feature that holds it (F-110).
    let motor = &mount.bodies[1];
    let shaft = motor
        .faces
        .iter()
        .position(|names| names.iter().any(|n| n == "motor.side[shaft]"))
        .unwrap();
    let picked = resolve(
        &Target::Face {
            handle: motor.handle.clone(),
            face: shaft,
            part: None,
        },
        &meshes,
    )
    .unwrap();
    assert_eq!(
        picked[0].reference,
        Some(json!({ "face": "motor.side[shaft]" }))
    );
}

/// The motor of these tests: 36 mm round, with six M3 holes on a 25.4 mm
/// circle, 60 degrees apart, and a 3.175 mm shaft.
const MOTOR: &str = "hobbywing-quicrun-3652sl-g2";

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_window_and_the_ai_put_a_motor_s_holes_where_the_motor_has_them() {
    // ACW-106, "Done when": a mount for my motor takes its holes from the
    // library. The plate of the golden mount, plain again, gets the motor
    // on its top and then the holes for the motor's screws.
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("components", scratch.path());
    made_for_pla(&mut path);
    for id in ["screws", "bore", "motor"] {
        let gone = json!({ "part": "motor_mount", "id": id });
        let gone = by_hand(&mut path, "delete_feature", &gone, None);
        assert!(gone.ok, "{id}: {gone:?}");
    }
    let motor = json!({ "part": "motor_mount", "id": "motor", "intent": "The motor to hold",
        "component": MOTOR, "on": { "face": "plate.end" } });
    let done = by_hand(&mut path, "add_component", &motor, None);
    assert!(done.ok, "{done:?}");
    // It is bought: nothing of the part changes, and the sizes nobody has
    // measured are said.
    assert_eq!(done.measure.get("volume_change_mm3"), None, "{done:?}");
    assert!(
        done.warnings
            .iter()
            .any(|w| w.code == "COMPONENT_UNMEASURED"),
        "{:?}",
        done.warnings
    );
    let holes = done.measure["holes"].as_array().unwrap();
    assert_eq!(holes.len(), 1);
    assert_eq!(holes[0]["ids"].as_array().unwrap().len(), 6);

    let input = |id: &str, why: &str| {
        json!({ "part": "motor_mount", "id": id, "intent": why,
                "on": { "face": "plate.end" }, "kind": "clearance", "size": "M3",
                "at": { "component": "motor", "item": "mount.holes" } })
    };
    let measure = same_by_hand_and_by_ai(&mut path, "add_hole", &input, "[m1].wall");
    assert_eq!(measure["faces_made"].as_array().unwrap().len(), 6);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn verify_holds_a_mount_s_holes_against_the_motor_s_own() {
    // ACW-106, "Done when": Verify checks the hole pattern against the spec,
    // without a word of it in the plan.
    use acw_agent::{Depth, PlanInput, Status};
    use acw_tools::Phase;

    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("components", scratch.path());
    let plan: PlanInput = serde_json::from_value(json!({
        "steps": ["A mount for the motor"],
        "assertions": [{ "id": "thick", "kind": "size", "part": "motor_mount", "axis": "Z",
            "min_mm": 4.99, "max_mm": 5.01 }]
    }))
    .unwrap();
    let agent = Context::agent(Phase::Act);
    let mut log = MemoryLog::default();
    let revision = path.transactions().revision();
    path.begin(&agent, revision, "2026-12-24T10:00:00Z", &mut log)
        .unwrap();
    let mut change = |path: &mut CommandPath, id: &str, set: Value| {
        let done = path.call(
            &agent,
            Request {
                tool: "set_feature",
                input: &json!({ "part": "motor_mount", "id": id, "set": set }),
                confirmation: None,
                at: "2026-12-24T10:00:00Z",
            },
            &mut log,
        );
        assert!(done.ok, "{done:?}");
        let checks = path.verify(&plan, Depth::Full, None).checks;
        assert_eq!(checks[0].status, Status::Passed, "{checks:?}");
        let found = checks
            .iter()
            .find(|c| c.id == "components.motor_mount.motor")
            .unwrap_or_else(|| panic!("no check of the motor: {checks:?}"));
        (found.status, found.detail.clone().unwrap_or_default())
    };

    let (status, said) = change(&mut path, "screws", json!({ "diameter_mm": 3.5 }));
    assert_eq!(status, Status::Passed, "{said}");
    // It passes, and still says that nobody has measured the motor.
    assert!(said.contains("measured"), "{said}");

    // Too narrow for an M3 screw.
    let (status, said) = change(&mut path, "screws", json!({ "diameter_mm": 2.9 }));
    assert_eq!(status, Status::Failed, "{said}");

    // Typed positions a millimetre further out than the motor has them.
    let round = |k: f64| {
        let (sin, cos) = (k * PI / 3.0).sin_cos();
        json!({ "id": format!("t{k}"), "at_mm": [13.7 * cos, 13.7 * sin] })
    };
    let typed: Vec<Value> = (0..6).map(|k| round(f64::from(k))).collect();
    let (status, said) = change(
        &mut path,
        "screws",
        json!({ "diameter_mm": 3.4, "at": typed }),
    );
    assert_eq!(status, Status::Failed, "{said}");

    // Its own positions again, and the motor turned round into the plate,
    // then 3 mm too deep, then far above it.
    let own = json!({ "at": { "component": "motor", "item": "mount.holes" } });
    let (status, said) = change(&mut path, "screws", own);
    assert_eq!(status, Status::Passed, "{said}");
    for (set, why) in [
        (json!({ "reverse": true }), "where the body goes"),
        (
            json!({ "reverse": false, "offset_mm": -3 }),
            "where the body goes",
        ),
        (
            json!({ "offset_mm": 20 }),
            "the part starts 20 mm below its mounting face",
        ),
    ] {
        let (status, said) = change(&mut path, "motor", set);
        assert_eq!(status, Status::Failed, "{said}");
        assert!(said.contains(why), "{said}");
    }
    let (status, said) = change(&mut path, "motor", json!({ "offset_mm": 0 }));
    assert_eq!(status, Status::Passed, "{said}");
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn an_opened_part_is_built_for_the_view_and_its_mesh_is_served() {
    use acw_app::mesh;

    let scratch = tempfile::tempdir().unwrap();
    let (root, meshes) = viewed("fifty", scratch.path());
    assert_eq!(meshes.len(), 1);
    let body = &meshes[0].bodies[0];
    assert!(body.triangles > 0);
    assert!(body.faces.iter().any(|names| !names.is_empty()));
    // The viewport loads it through the scheme, as bytes.
    let (status, bytes) = mesh::serve(Some(&root), &format!("/{}", body.handle));
    assert_eq!(status, tauri::http::StatusCode::OK);
    assert_eq!(&bytes[..4], b"ACWM");
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_part_is_measured_on_the_worker_from_its_named_faces() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("bracket", scratch.path());
    let mut measure = |input: Value| {
        path.read(
            Request {
                tool: "measure",
                input: &input,
                confirmation: None,
                at: "2026-12-18T10:00:00Z",
            },
            &mut MemoryLog::default(),
        )
    };
    let close = |got: &Value, want: f64| {
        let got = got.as_f64().unwrap();
        assert!((got - want).abs() < 1e-6, "{got} is not {want}");
    };
    // F-109: the plate is plate_t thick, and the pocket's wall is a 10 mm circle.
    let thick = measure(json!({ "part": "base_plate", "what": "distance",
        "refs": [{ "face": "plate.start" }, { "face": "plate.end" }] }));
    assert!(thick.ok, "{thick:?}");
    close(&thick.measure["distance_mm"], 4.0);
    let wall = measure(json!({ "part": "base_plate", "what": "radius",
        "refs": [{ "face": "pocket.side[c]" }] }));
    assert!(wall.ok, "{wall:?}");
    close(&wall.measure["radius_mm"], 5.0);
    let flat = measure(json!({ "part": "base_plate", "what": "radius",
        "refs": [{ "face": "plate.start" }] }));
    let err = flat.error.unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.reference.as_deref(), Some("plate.start"));
    assert_eq!(err.tool.as_deref(), Some("measure@1"));
}

/// ACW-109, "Done when" (F-109, F-902): on the mount the first-run guide
/// asks for, the hole spacings of 16 and 19 mm and the 50 mm edge read
/// exactly, and the window and the assistant get the same answer.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_guide_s_mount_measures_as_it_was_asked_for() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = bracket_for_pla(scratch.path());
    let mut hand = |tool: &str, input: &Value| {
        let based_on = path.transactions().revision();
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        };
        let request = Request {
            tool,
            input,
            confirmation: None,
            at: "2026-12-24T10:00:00Z",
        };
        let envelope = path.hand(request, tool, based_on, &mut sinks);
        assert!(envelope.ok, "{tool} {input}: {envelope:?}");
    };
    // The evaluation suite's own solution builds the mount.
    let written = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval/reference");
    let solution = std::fs::read_to_string(written.join("first-mount.json")).unwrap();
    let solution: Value = serde_json::from_str(&solution).unwrap();
    let calls = solution["replies"][1]["calls"].as_array().unwrap();
    for call in calls {
        hand(call["tool"].as_str().unwrap(), &call["input"]);
    }
    // A second mount beside the first, with a gap of 0.4 mm, and one on top.
    hand(
        "set_skeleton",
        &json!({ "name": "bench", "plane": { "plane": "XY", "offset_mm": 0 } }),
    );
    for (place, offset) in [
        ("mount", [0.0, 0.0, 0.0]),
        ("beside", [50.4, 0.0, 0.0]),
        ("on_top", [0.0, 0.0, 4.0]),
    ] {
        hand(
            "place_part",
            &json!({ "part": "mount", "place": place, "on": { "skeleton": "bench" },
                     "offset_mm": offset }),
        );
    }

    let agent = Context::agent(acw_tools::Phase::Plan);
    let mut log = MemoryLog::default();
    let mut measure = |mut input: Value| {
        input["part"] = json!("mount");
        let request = || Request {
            tool: "measure",
            input: &input,
            confirmation: None,
            at: "2026-12-24T10:00:00Z",
        };
        let window = path.read(request(), &mut log);
        let now = path.transactions().revision();
        path.begin(&agent, now, "2026-12-24T10:00:00Z", &mut log)
            .unwrap();
        let assistant = path.call(&agent, request(), &mut log);
        path.reject(&agent, "2026-12-24T10:00:00Z", &mut log)
            .unwrap();
        assert!(window.ok, "{input}: {window:?}");
        assert_eq!(window, assistant, "{input}");
        assert_eq!(window.warnings, [], "{input}");
        Value::Object(window.measure)
    };
    let screw = |point: &str| json!({ "face": format!("motor_screws[{point}].wall") });
    let rim = |point: &str| json!({ "edge": ["plate.end", format!("motor_screws[{point}].wall")] });
    // Exactly: not a digit off, so nothing is rounded for show.
    for (refs, along) in [
        (json!([screw("left"), screw("right")]), [16.0, 0.0, 0.0]),
        (json!([rim("front"), rim("back")]), [0.0, 19.0, 0.0]),
    ] {
        assert_eq!(
            measure(json!({ "what": "axis_distance", "refs": refs })),
            json!({ "distance_mm": along[0] + along[1], "along_mm": along })
        );
    }
    assert_eq!(
        measure(json!({ "what": "length",
            "refs": [{ "edge": ["plate.end", "plate.side[front]"] }] })),
        json!({ "length_mm": 50.0 })
    );
    assert_eq!(
        measure(json!({ "what": "diameter", "refs": [{ "face": "shaft[shaft].wall" }] })),
        json!({ "diameter_mm": 7.0, "depth_mm": 4.0 })
    );
    // Between two places of the part.
    for (place, gap) in [("beside", 0.4), ("on_top", 0.0)] {
        let apart = measure(json!({ "what": "distance", "place": "mount", "to_place": place }));
        let mm = apart["distance_mm"].as_f64().unwrap();
        assert!((mm - gap).abs() < 1e-9, "{place}: {mm} is not {gap}");
    }
    assert_eq!(
        measure(
            json!({ "what": "axis_distance", "place": "mount", "to_place": "beside",
            "refs": [screw("right"), screw("left")] })
        ),
        json!({ "distance_mm": 34.4, "along_mm": [34.4, 0.0, 0.0] })
    );
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn standard_parts_give_the_clearances_of_their_holes_and_seats() {
    use acw_tools::{Context, Phase};
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("standard-parts", scratch.path());
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Act);
    path.begin(&agent, 1, "2026-12-22T10:00:00Z", &mut log)
        .unwrap();
    let mut call = |tool: &str, input: Value| {
        let envelope = path.call(
            &agent,
            Request {
                tool,
                input: &input,
                confirmation: None,
                at: "2026-12-22T10:00:00Z",
            },
            &mut log,
        );
        assert!(envelope.ok, "{tool}: {envelope:?}");
        envelope.measure
    };
    // One more screw through the tool, at a point of its own.
    let spare = call(
        "add_standard_part",
        json!({ "part": "axle_plate", "id": "spare", "kind": "screw", "style": "button_head",
            "size": "M4", "length_mm": 10, "on": { "face": "top" },
            "at": [{ "id": "s", "at_mm": [-24, -24] }],
            "intent": "A spare screw to measure" }),
    );
    assert!(
        spare["faces_made"]
            .as_array()
            .unwrap()
            .contains(&json!("spare[s].shank")),
        "{spare:?}"
    );
    let shank = call(
        "measure",
        json!({ "part": "axle_plate", "what": "radius", "refs": [{ "face": "spare[s].shank" }] }),
    );
    assert!(
        (shank["radius_mm"].as_f64().unwrap() - 2.0).abs() < 1e-6,
        "{shank:?}"
    );
    for (a, b, want) in [
        // The 608 bearing, 22 mm wide, stands on the floor of its 22.1 mm seat.
        ("bearing[c].outer", "seat[c].wall", 0.05),
        ("bearing[c].bottom", "seat[c].floor", 0.0),
        // An M3 screw in a 3.4 mm hole, and its nut on the far side of the
        // 12 mm plate.
        ("screw[a].shank", "bolt[a].wall", 0.2),
        ("screw[a].under", "nut[a].bottom", 12.0),
        // ISO 7380-1: an M4 button head is 2.2 mm high.
        ("spare[s].top", "plate.end", 2.2),
    ] {
        let got = call(
            "measure",
            json!({ "part": "axle_plate", "what": "distance",
                "refs": [{ "face": a }, { "face": b }] }),
        );
        let mm = got["distance_mm"].as_f64().unwrap();
        assert!((mm - want).abs() < 1e-6, "{a} to {b}: {mm} is not {want}");
    }
}

/// The golden bracket project with an empty part `block` added, on the
/// real worker.
fn open_with_block(scratch: &Path) -> CommandPath {
    let python = std::env::var_os("ACW_PYTHON").expect("set ACW_PYTHON to the worker's Python");
    let root = scratch.join("bracket");
    copy_dir(&golden("bracket"), &root);
    let mut state = load_state(&Project::open(&root).unwrap()).unwrap();
    state
        .apply(&acw_core::ChangeSet::default().set_part(
            "block",
            json!({ "schema_version": 1, "part": "block", "bodies": [], "features": [] }),
        ))
        .unwrap();
    let runtime = tauri::async_runtime::handle().inner().clone();
    let supervisor = {
        let _entered = runtime.enter();
        let mut spec = worker_spec(PathBuf::from(python), None);
        spec.call_limit = Duration::from_secs(180);
        Supervisor::new([spec])
    };
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(WorkerGeometry::new(Arc::new(supervisor), runtime)),
        Transactions::new(state, 1),
    )
}

fn line(id: &str, from: [f64; 2], to: [f64; 2]) -> Value {
    json!({ "id": id, "line": { "from_mm": from, "to_mm": to } })
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_core_measures_a_sketch_as_the_worker_builds_it() {
    // Appendix A, 2.2: the area the core gives a sketch is the area the
    // worker's extrude sweeps. The outline has an arc that bulges out, one
    // bitten in and a shallow one; a bore makes a hole in it.
    use acw_tools::{Context, Phase};
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open_with_block(scratch.path());
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Act);
    path.begin(&agent, 1, "2026-12-19T10:00:00Z", &mut log)
        .unwrap();
    let mut call = |tool: &str, input: Value| {
        let envelope = path.call(
            &agent,
            Request {
                tool,
                input: &input,
                confirmation: None,
                at: "2026-12-19T10:00:00Z",
            },
            &mut log,
        );
        assert!(envelope.ok, "{tool}: {envelope:?}");
        envelope.measure
    };
    let arc = |id: &str, from: [f64; 2], through: [f64; 2], to: [f64; 2]| json!({ "id": id, "arc": { "from_mm": from, "through_mm": through, "to_mm": to } });
    let sketch = call(
        "add_sketch",
        json!({
            "part": "block", "id": "outline", "intent": "A plate with round ends and a bore",
            "on": { "plane": "XY" },
            "entities": [
                line("e_front", [-20.0, -10.0], [20.0, -10.0]),
                arc("e_round", [20.0, -10.0], [30.0, 0.0], [20.0, 10.0]),
                line("e_back_r", [20.0, 10.0], [5.0, 10.0]),
                arc("e_bite", [5.0, 10.0], [0.0, 5.0], [-5.0, 10.0]),
                line("e_back_l", [-5.0, 10.0], [-20.0, 10.0]),
                arc("e_flat", [-20.0, 10.0], [-22.0, 0.0], [-20.0, -10.0]),
                { "id": "bore", "circle": { "centre_mm": [12.0, 0.0], "d_mm": 6.0 } }
            ]
        }),
    );
    assert_eq!(
        (&sketch["closed_loops"], &sketch["open_chains"]),
        (&json!(2), &json!(0))
    );
    let area = sketch["area_mm2"].as_f64().unwrap();
    let plate = call(
        "add_extrude",
        json!({
            "part": "block", "id": "plate", "intent": "The plate", "profile": "outline",
            "distance_mm": 5, "operation": "new"
        }),
    );
    let volume = plate["volume_mm3"].as_f64().unwrap();
    assert!(
        (volume - 5.0 * area).abs() <= volume * 1e-7,
        "the worker swept {volume} mm³, the core measured {area} mm²"
    );
}

/// ACW-270: a cut that runs out of the part takes nothing away, and the
/// change says so. Turned round it cuts, and says nothing.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_cut_that_misses_the_part_warns_until_it_is_turned_round() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open_with_block(scratch.path());
    let mut hand = |tool: &str, input: Value| {
        let based_on = path.transactions().revision();
        let envelope = path.hand(
            Request {
                tool,
                input: &input,
                confirmation: None,
                at: "2026-12-31T10:00:00Z",
            },
            "edit",
            based_on,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        );
        assert!(envelope.ok, "{tool}: {envelope:?}");
        envelope
    };
    hand("create_part", json!({ "part": "plate" }));
    let ring = |d: f64| json!([{ "id": "c", "circle": { "centre_mm": [0, 0], "d_mm": d } }]);
    let disc = json!({ "part": "plate", "id": "outline", "intent": "The disc",
                       "on": { "plane": "XY" }, "entities": ring(40.0) });
    hand("add_sketch", disc);
    let body = json!({ "part": "plate", "id": "disc", "intent": "The disc", "profile": "outline",
                       "operation": "new", "distance_mm": 6 });
    hand("add_extrude", body);
    let round = json!({ "part": "plate", "id": "round", "intent": "The pocket",
                        "on": { "face": "disc.end" }, "entities": ring(8.0) });
    hand("add_sketch", round);
    let missed = hand(
        "add_extrude",
        json!({ "part": "plate", "id": "pocket", "intent": "The pocket", "profile": "round",
                "operation": "cut", "distance_mm": 3 }),
    );
    let [warning] = missed.warnings.as_slice() else {
        panic!("{missed:?}")
    };
    assert_eq!(warning.code, "CUTS_NOTHING");
    assert_eq!(warning.feature.as_deref(), Some("pocket"));
    // A change of something else does not say it again.
    let higher = hand(
        "set_feature",
        json!({ "part": "plate", "id": "disc", "set": { "distance_mm": 7 } }),
    );
    assert_eq!(higher.warnings, []);
    let turned = hand(
        "set_feature",
        json!({ "part": "plate", "id": "pocket", "set": { "direction": "reverse" } }),
    );
    assert_eq!(turned.warnings, []);
    assert!(turned.measure["volume_change_mm3"].as_f64().unwrap() < -100.0);
}

/// ACW-188: a tube with one profile out of line swings out in the straight
/// run beside it. The loft says so, with the place and the number, and the
/// same tube without that profile does not.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_loft_with_a_sharp_turn_warns_and_a_calm_one_does_not() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open_with_block(scratch.path());
    let mut hand = |tool: &str, input: Value| {
        let based_on = path.transactions().revision();
        let envelope = path.hand(
            Request {
                tool,
                input: &input,
                confirmation: None,
                at: "2026-12-23T10:00:00Z",
            },
            "edit",
            based_on,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        );
        assert!(envelope.ok, "{tool}: {envelope:?}");
        envelope
    };
    hand("create_part", json!({ "part": "tube" }));
    let ring = |x: f64| json!([{ "id": "c", "circle": { "centre_mm": [x, 0], "d_mm": 20 } }]);
    for i in 0..7 {
        let x = if i == 1 { 20.0 } else { 0.0 };
        hand(
            "add_sketch",
            json!({ "part": "tube", "id": format!("s{i}"), "intent": "A section",
                    "on": { "plane": "XY", "offset_mm": 30 * i }, "entities": ring(x) }),
        );
    }
    let turned = hand(
        "add_loft",
        json!({ "part": "tube", "id": "body", "intent": "The tube", "operation": "new",
                "profiles": ["s0", "s1", "s2", "s3", "s4", "s5", "s6"] }),
    );
    let [warning] = turned.warnings.as_slice() else {
        panic!("{turned:?}")
    };
    assert_eq!(warning.code, "LOFT_SWINGS");
    assert_eq!(warning.part.as_deref(), Some("tube"));
    assert_eq!(warning.feature.as_deref(), Some("body"));
    let message = warning.message.as_deref().unwrap();
    assert!(message.contains("between s2 and s3"), "{message}");
    assert_eq!(turned.measure["stray_between"], json!(["s2", "s3"]));
    let mm = turned.measure["stray_mm"].as_f64().unwrap();
    assert!((1.8..1.9).contains(&mm), "{mm}");
    assert!(message.contains(&format!("{mm:.2} mm")), "{message}");

    // The section goes into line: the loft that runs through it is calm.
    let calm = hand(
        "edit_sketch",
        json!({ "part": "tube", "id": "s1", "upsert": ring(0.0) }),
    );
    assert_eq!(calm.warnings, []);
    let back = hand(
        "edit_sketch",
        json!({ "part": "tube", "id": "s1", "upsert": ring(20.0) }),
    );
    assert_eq!(back.warnings.len(), 1, "{back:?}");
    let without = hand(
        "set_feature",
        json!({ "part": "tube", "id": "body",
                "set": { "profiles": ["s0", "s2", "s3", "s4", "s5", "s6"] } }),
    );
    assert_eq!(without.warnings, []);
    let mm = without.measure["stray_mm"].as_f64().unwrap();
    assert!(mm < 0.01, "{mm}");
}

/// ACW-189, "Done when": a bent tube through five tilted sections builds
/// without a helper block, and its parameter bends it.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_parameter_bends_a_tube_through_tilted_sections() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open_with_block(scratch.path());
    let mut hand = |tool: &str, input: Value| {
        let based_on = path.transactions().revision();
        let envelope = path.hand(
            Request {
                tool,
                input: &input,
                confirmation: None,
                at: "2026-12-30T10:00:00Z",
            },
            "edit",
            based_on,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        );
        assert!(envelope.ok, "{tool}: {envelope:?}");
        assert_eq!(envelope.warnings, [], "{tool}");
        envelope
    };
    for (name, value) in [("bend", "90 deg"), ("bend_r", "40 mm"), ("tube_d", "16 mm")] {
        let input = json!({ "name": name, "value": value, "intent": "A size of the pipe" });
        hand("set_parameter", input);
    }
    hand("create_part", json!({ "part": "elbow" }));
    let ring =
        json!([{ "id": "c", "circle": { "centre_mm": [0, 0], "d_mm": { "expr": "tube_d" } } }]);
    let ids: Vec<String> = (0..5).map(|i| format!("s{i}")).collect();
    for (i, id) in ids.iter().enumerate() {
        let tilt = json!({ "about": "Y", "angle_deg": { "expr": format!("{i} * bend / 4") },
                           "hinge_mm": { "expr": "bend_r" } });
        hand(
            "add_sketch",
            json!({ "part": "elbow", "id": id, "intent": "A section of the bend",
                    "on": { "plane": "XY", "tilt": tilt }, "entities": ring }),
        );
    }
    let bent = hand(
        "add_loft",
        json!({ "part": "elbow", "id": "tube", "intent": "The bend", "operation": "new",
                "profiles": ids }),
    );
    // Pappus: the middle of the section goes round the bend.
    let ring_mm3 = |degrees: f64| 64.0 * PI * 40.0 * degrees.to_radians();
    let volume = |of: &Envelope| of.measure["volume_mm3"].as_f64().unwrap();
    let off = volume(&bent) / ring_mm3(90.0) - 1.0;
    assert!(off.abs() < 1e-3, "{off}");
    hand(
        "set_parameter",
        json!({ "name": "bend", "value": "60 deg" }),
    );
    let bent = hand(
        "set_feature",
        json!({ "part": "elbow", "id": "tube", "set": { "operation": "new" } }),
    );
    let off = volume(&bent) / ring_mm3(60.0) - 1.0;
    assert!(off.abs() < 1e-3, "{off}");
}

/// ACW-201, "Done when": a hole, a sketch and `place_part` work on the flat
/// side of a smooth side pod, though the loft makes it as a spline surface.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_flat_side_of_a_smooth_side_pod_takes_a_hole_a_sketch_and_a_place() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open_with_block(scratch.path());
    let mut hand = |tool: &str, input: Value| {
        let based_on = path.transactions().revision();
        let envelope = path.hand(
            Request {
                tool,
                input: &input,
                confirmation: None,
                at: "2026-12-26T10:00:00Z",
            },
            "edit",
            based_on,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        );
        assert!(envelope.ok, "{tool}: {envelope:?}");
        Value::Object(envelope.measure)
    };
    hand("create_part", json!({ "part": "pod" }));
    for (i, (z, width)) in [(0, 20), (40, 36), (75, 42), (110, 32)].iter().enumerate() {
        hand(
            "add_sketch",
            json!({ "part": "pod", "id": format!("s{i}"), "intent": "A section",
                    "on": { "plane": "XY", "offset_mm": z },
                    "entities": [{ "id": "r", "rect": { "centre_mm": [0, 0],
                        "length_mm": width, "width_mm": 50, "corner_radius_mm": 6 } }] }),
        );
    }
    hand(
        "add_loft",
        json!({ "part": "pod", "id": "body", "intent": "The pod", "operation": "new",
                "profiles": ["s0", "s1", "s2", "s3"] }),
    );
    let side = json!({ "face": "body.side[r.south]" });
    let near = |change: &Value, volume: f64| {
        let change = change["volume_change_mm3"].as_f64().unwrap();
        // The kernel's volume of a whole loft is good to some millionths.
        assert!((change - volume).abs() < 0.5, "{change} vs {volume}");
    };
    let hole = hand(
        "add_hole",
        json!({ "part": "pod", "id": "screw", "intent": "Holds the pod to the floor",
                "on": side, "kind": "plain", "diameter_mm": 5, "depth_mm": 6,
                "at": [{ "id": "p1", "at_mm": [0, 30] }] }),
    );
    near(&hole, -PI / 4.0 * 25.0 * 6.0);
    hand(
        "add_sketch",
        json!({ "part": "pod", "id": "lug_outline", "intent": "The lug's outline", "on": side,
                "entities": [{ "id": "c", "circle": { "centre_mm": [0, 60], "d_mm": 10 } }] }),
    );
    let lug = hand(
        "add_extrude",
        json!({ "part": "pod", "id": "lug", "intent": "A lug on the flat side",
                "profile": "lug_outline", "distance_mm": 4, "operation": "add" }),
    );
    near(&lug, PI / 4.0 * 100.0 * 4.0);

    // The flat side, 25 mm from the pod's middle, goes against a plane at
    // Y = -60 that looks along -Y: the pod reaches 50 mm from there, and only
    // the lug to the other side of it.
    hand(
        "set_skeleton",
        json!({ "name": "flank", "plane": { "plane": "XZ", "offset_mm": 60 } }),
    );
    let placed = hand(
        "place_part",
        json!({ "part": "pod", "place": "pod_left", "on": { "skeleton": "flank" }, "anchor": side }),
    );
    for (at, y) in [
        (&placed["origin_mm"], -85.0),
        (&placed["bbox_mm"]["min"], -110.0),
        (&placed["bbox_mm"]["max"], -56.0),
    ] {
        assert!((at[1].as_f64().unwrap() - y).abs() < 1e-5, "{placed}");
    }
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn an_agent_turn_starts_a_part_lofts_sweeps_cuts_names_and_deletes() {
    // F-202: create_part, add_loft, add_sweep, add_boolean, set_alias and
    // delete_feature in one AI turn on the real worker.
    use acw_tools::{Context, Phase};
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open_with_block(scratch.path());
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Act);
    path.begin(&agent, 1, "2026-12-19T10:00:00Z", &mut log)
        .unwrap();
    let mut call = |tool: &str, input: Value| {
        let envelope = path.call(
            &agent,
            Request {
                tool,
                input: &input,
                confirmation: None,
                at: "2026-12-19T10:00:00Z",
            },
            &mut log,
        );
        assert!(envelope.ok, "{tool}: {envelope:?}");
        envelope
    };
    let square = |id: &str, half: f64, on: Value| {
        json!({
            "part": "pod", "id": id, "intent": format!("The {id} section"), "on": on,
            "entities": [
                line("e_front", [-half, -half], [half, -half]),
                line("e_right", [half, -half], [half, half]),
                line("e_back", [half, half], [-half, half]),
                line("e_left", [-half, half], [-half, -half]),
            ]
        })
    };

    let made = call("create_part", json!({ "part": "pod" }));
    assert_eq!(made.measure["part"], json!("pod"));
    call("add_sketch", square("base", 10.0, json!({ "plane": "XY" })));
    call(
        "add_sketch",
        square("top", 5.0, json!({ "plane": "XY", "offset_mm": 10 })),
    );
    let pod = call(
        "add_loft",
        json!({ "part": "pod", "id": "body", "intent": "A frustum from base to top",
                "profiles": ["base", "top"], "ruled": true, "operation": "new" }),
    );
    // A frustum: h / 3 (A1 + A2 + sqrt(A1 A2)) = 10 / 3 (400 + 100 + 200).
    let volume = pod.measure["volume_mm3"].as_f64().unwrap();
    assert!((volume - 7000.0 / 3.0).abs() < 1e-3, "{volume}");
    let faces = pod.measure["faces_made"].as_array().unwrap();
    assert!(faces.contains(&json!("body.side[e_front]")), "{faces:?}");
    assert!(faces.contains(&json!("body.end")), "{faces:?}");

    // A rod swept across the top as a cutter body, then cut into the pod.
    call(
        "add_sketch",
        json!({ "part": "pod", "id": "rod_section", "intent": "The groove's section",
                "on": { "plane": "XZ", "offset_mm": 6 },
                "entities": [{ "id": "g_ring", "circle": { "centre_mm": [0, 10], "d_mm": 2 } }] }),
    );
    call(
        "add_sketch",
        json!({ "part": "pod", "id": "rod_path", "intent": "The groove's route",
                "on": { "plane": "XY" },
                "entities": [line("r_1", [0.0, -6.0], [0.0, 6.0])] }),
    );
    let rod = call(
        "add_sweep",
        json!({ "part": "pod", "id": "rod", "intent": "The groove's cutter", "body": "cutter",
                "profile": "rod_section", "path": "rod_path", "operation": "new" }),
    );
    assert!(
        rod.measure["faces_made"]
            .as_array()
            .unwrap()
            .contains(&json!("rod.side[g_ring]")),
        "{rod:?}"
    );
    call(
        "set_alias",
        json!({ "part": "pod", "alias": "rod_start", "face": "rod.start" }),
    );
    let groove = call(
        "add_boolean",
        json!({ "part": "pod", "id": "groove", "intent": "Cut the groove across the top",
                "operation": "cut", "tool": "cutter" }),
    );
    // The used-up cutter no longer counts, and the pod lost half a 1 mm
    // rod across its 10 mm top, a little more where the sides slope out
    // below it.
    let cut = groove.measure["volume_change_mm3"].as_f64().unwrap();
    let rod_volume = rod.measure["volume_change_mm3"].as_f64().unwrap();
    assert!((rod_volume - PI * 12.0).abs() < 1e-6, "{rod_volume}");
    let groove_volume = 7000.0 / 3.0 - groove.measure["volume_mm3"].as_f64().unwrap();
    assert!((14.0..20.0).contains(&groove_volume), "{groove_volume}");
    assert!((cut + rod_volume + groove_volume).abs() < 1e-6, "{cut}");
    assert_eq!(groove.measure["faces_made"], json!([]));
    let top = call(
        "set_alias",
        json!({ "part": "pod", "alias": "top", "face": "body.end" }),
    );
    assert_eq!(top.measure["face"], json!("body.end"));

    // The sides of the loft carry the base's entities.
    let sides = call(
        "find_faces",
        json!({ "part": "pod", "feature": "body", "role": "side" }),
    );
    let names: Vec<&str> = sides.measure["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "body.side[e_back]",
            "body.side[e_front]",
            "body.side[e_left]",
            "body.side[e_right]"
        ]
    );

    // Taking the groove out puts the material back; taking the rod out
    // takes its alias and its body with it.
    let ungrooved = call("delete_feature", json!({ "part": "pod", "id": "groove" }));
    let back = ungrooved.measure["volume_change_mm3"].as_f64().unwrap();
    assert!((back + cut).abs() < 1e-6, "{back} vs {cut}");
    let unrodded = call(
        "delete_feature",
        json!({ "part": "pod", "id": "rod", "intent": "No groove after all" }),
    );
    assert_eq!(unrodded.warnings.len(), 1, "{:?}", unrodded.warnings);
    assert_eq!(unrodded.warnings[0].code, "ALIAS_REMOVED");

    path.accept(
        &Context::user(),
        "A pod",
        "2026-12-19T10:00:00Z",
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut log,
        },
    )
    .unwrap();
    let pod = path.transactions().state().part("pod").unwrap().clone();
    assert_eq!(pod["bodies"], json!(["main"]));
    assert_eq!(pod["aliases"], json!({ "top": "body.end" }));
    let ids: Vec<&str> = pod["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["base", "top", "body", "rod_section", "rod_path"]);
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn an_agent_turn_models_a_part_with_every_modeling_tool() {
    // F-202: each modeling tool of Appendix A, 3.3 with a full definition,
    // and the query tools, in one AI turn on the real worker.
    use acw_tools::{Context, Phase};
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open_with_block(scratch.path());
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Act);
    path.begin(&agent, 1, "2026-12-19T10:00:00Z", &mut log)
        .unwrap();
    let mut call = |tool: &str, input: Value| {
        let envelope = path.call(
            &agent,
            Request {
                tool,
                input: &input,
                confirmation: None,
                at: "2026-12-19T10:00:00Z",
            },
            &mut log,
        );
        assert!(envelope.ok, "{tool}: {envelope:?}");
        envelope.measure
    };
    let close = |got: &Value, want: f64| {
        let got = got.as_f64().unwrap();
        assert!(
            (got - want).abs() <= want.abs().max(1.0) * 1e-4,
            "{got} is not {want}"
        );
    };

    let outline = call(
        "add_sketch",
        json!({
            "part": "block", "id": "outline", "intent": "The block's footprint",
            "on": { "plane": "XY" },
            "entities": [
                line("e_front", [-20.0, -10.0], [20.0, -10.0]),
                line("e_right", [20.0, -10.0], [20.0, 10.0]),
                line("e_back", [20.0, 10.0], [-20.0, 10.0]),
                line("e_left", [-20.0, 10.0], [-20.0, -10.0]),
            ]
        }),
    );
    assert_eq!(outline["closed_loops"], json!(1));
    close(&outline["area_mm2"], 800.0);
    let block = call(
        "add_extrude",
        json!({
            "part": "block", "id": "block", "intent": "The block", "profile": "outline",
            "distance_mm": 10, "operation": "new"
        }),
    );
    close(&block["volume_mm3"], 8000.0);
    assert!(
        block["faces_made"]
            .as_array()
            .unwrap()
            .contains(&json!("block.side[e_back]"))
    );

    // A pointed right end: e_right changes, e_tip is new.
    let tip = call(
        "edit_sketch",
        json!({
            "part": "block", "id": "outline",
            "upsert": [line("e_right", [20.0, -10.0], [24.0, 0.0]), line("e_tip", [24.0, 0.0], [20.0, 10.0])]
        }),
    );
    close(&tip["volume_change_mm3"], 400.0);
    assert_eq!(tip["faces_made"], json!(["block.side[e_tip]"]));

    let shell = call(
        "add_shell",
        json!({
            "part": "block", "id": "hollow", "intent": "Hollow from below",
            "open": [{ "face": "block.start" }], "thickness_mm": 1.5
        }),
    );
    assert!(
        shell["volume_change_mm3"].as_f64().unwrap() < -4000.0,
        "{shell:?}"
    );
    assert!(
        shell["faces_made"]
            .as_array()
            .unwrap()
            .contains(&json!("hollow.inner[block.end]"))
    );

    let bevel = call(
        "add_chamfer",
        json!({
            "part": "block", "id": "bevel", "intent": "Bevel the front top edge",
            "edges": [{ "id": "front", "edge": ["block.end", "block.side[e_front]"] }],
            "distance_mm": 0.5
        }),
    );
    // A 0.5 mm bevel along the 40 mm edge, mitred where it meets the tip.
    let cut = bevel["volume_change_mm3"].as_f64().unwrap();
    assert!((cut + 0.125 * 40.0).abs() < 0.05, "{cut}");
    assert_eq!(
        bevel["faces_made"],
        json!(["bevel.face", "bevel.face[front]"])
    );
    let round = call(
        "add_fillet",
        json!({
            "part": "block", "id": "round", "intent": "Round the back top edge",
            "edges": [{ "id": "back", "edge": ["block.end", "block.side[e_back]"] }],
            "radius_mm": 0.5
        }),
    );
    assert!(
        round["volume_change_mm3"].as_f64().unwrap() < 0.0,
        "{round:?}"
    );

    let boss_sketch = call(
        "add_sketch",
        json!({
            "part": "block", "id": "boss_s", "intent": "Where the first boss stands",
            "on": { "face": "block.end" },
            "entities": [{ "id": "c", "circle": { "centre_mm": [-12, 0], "d_mm": 4 } }]
        }),
    );
    close(&boss_sketch["area_mm2"], std::f64::consts::PI * 4.0);
    let boss = call(
        "add_extrude",
        json!({
            "part": "block", "id": "boss", "intent": "A boss for a screw", "profile": "boss_s",
            "distance_mm": 3, "operation": "add"
        }),
    );
    close(&boss["volume_change_mm3"], std::f64::consts::PI * 4.0 * 3.0);
    let bosses = call(
        "add_pattern",
        json!({
            "part": "block", "id": "bosses", "intent": "A second boss beside the first",
            "features": ["boss"],
            "linear": { "direction": { "axis": "X" }, "count": 2, "spacing_mm": 8 }
        }),
    );
    assert_eq!(bosses["copies"], json!(1));
    assert!(
        bosses["faces_made"]
            .as_array()
            .unwrap()
            .contains(&json!("bosses[1]/boss.side[c]"))
    );
    let flip = call(
        "add_mirror",
        json!({
            "part": "block", "id": "flip", "intent": "The same bosses on the right",
            "features": ["boss", "bosses"], "plane": { "plane": "YZ" }
        }),
    );
    close(
        &flip["volume_change_mm3"],
        2.0 * std::f64::consts::PI * 4.0 * 3.0,
    );

    call(
        "add_sketch",
        json!({
            "part": "block", "id": "ring_s", "intent": "The ring's cross-section",
            "on": { "plane": "XZ" },
            "entities": [
                line("r_in", [0.5, 9.0], [0.5, 12.0]),
                line("r_top", [0.5, 12.0], [1.5, 12.0]),
                line("r_out", [1.5, 12.0], [1.5, 9.0]),
                line("r_bottom", [1.5, 9.0], [0.5, 9.0]),
            ]
        }),
    );
    let ring = call(
        "add_revolve",
        json!({
            "part": "block", "id": "ring", "intent": "A centring ring on top",
            "profile": "ring_s", "axis": { "axis": "Z" }, "operation": "add"
        }),
    );
    assert!(
        ring["volume_change_mm3"].as_f64().unwrap() > 0.0,
        "{ring:?}"
    );
    assert!(
        ring["faces_made"]
            .as_array()
            .unwrap()
            .contains(&json!("ring.side[r_out]"))
    );

    // The query group reads the staged part.
    let up = call(
        "find_faces",
        json!({ "part": "block", "surface": "plane", "normal": "+Z" }),
    );
    let names: Vec<&str> = up["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert!(
        names.contains(&"block.end") && names.contains(&"boss.end"),
        "{names:?}"
    );
    let walls = call(
        "find_faces",
        json!({ "part": "block", "feature": "boss", "role": "side" }),
    );
    assert_eq!(walls["faces"][0]["name"], json!("boss.side[c]"));
    assert_eq!(walls["faces"][0]["surface"], json!("cylinder"));
    // The ring splits the top in two, so the top is named with expect all.
    let tall = call(
        "measure",
        json!({ "part": "block", "what": "distance",
        "refs": [{ "face": "block.start" }, { "face": "block.end", "expect": "all" }] }),
    );
    close(&tall["distance_mm"], 10.0);

    let revision = path
        .accept(
            &Context::user(),
            "Block",
            "2026-12-19T10:00:00Z",
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut log,
            },
        )
        .unwrap();
    assert_eq!(revision, Some(2));
    let graph = path.transactions().state().part("block").unwrap();
    assert_eq!(graph["features"].as_array().unwrap().len(), 11);
    assert_eq!(graph["bodies"], json!(["main"]));
}

/// ACW-37: Verify measures a plan on the staged build with the real
/// kernel: a plate's thickness, the diameter of holes cut from circles and
/// a distance between two faces, all named before the plate existed
/// (F-204, AD-18).
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn verify_measures_a_plan_on_the_staged_build_with_the_kernel() {
    use acw_agent::{Depth, PlanInput, Status};
    use acw_tools::{Context, Phase};

    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("fifty", scratch.path());
    let plan: PlanInput = serde_json::from_value(json!({
        "steps": ["A plate 30 x 20 mm, 4 mm thick", "Two 3.4 mm holes through it"],
        "assertions": [
            { "id": "thick", "kind": "size", "part": "plate", "axis": "Z",
              "min_mm": 3.99, "max_mm": 4.01 },
            { "id": "holes", "kind": "hole", "part": "plate", "feature": "holes",
              "hole_kind": "plain", "min_mm": 3.3, "max_mm": 3.5 },
            { "id": "floor", "kind": "clearance", "part": "plate", "ref": "base.end",
              "to": "base.start", "min_mm": 3.99, "max_mm": 4.01 },
            { "id": "narrow", "kind": "hole", "part": "plate", "feature": "holes",
              "point": "b", "max_mm": 3.0 }
        ]
    }))
    .unwrap();

    let agent = Context::agent(Phase::Act);
    let mut log = MemoryLog::default();
    let revision = path.transactions().revision();
    path.begin(&agent, revision, "2026-12-19T10:00:00Z", &mut log)
        .unwrap();
    let line = |e: &str, a: [f64; 2], b: [f64; 2]| json!({ "id": e, "line": { "from_mm": a, "to_mm": b } });
    let calls = [
        ("create_part", json!({ "part": "plate" })),
        (
            "add_sketch",
            json!({ "part": "plate", "id": "outline", "intent": "The outline", "on": { "plane": "XY" },
                "entities": [
                    line("e_front", [0.0, 0.0], [30.0, 0.0]),
                    line("e_right", [30.0, 0.0], [30.0, 20.0]),
                    line("e_back", [30.0, 20.0], [0.0, 20.0]),
                    line("e_left", [0.0, 20.0], [0.0, 0.0]),
                ] }),
        ),
        (
            "add_extrude",
            json!({ "part": "plate", "id": "base", "intent": "The plate", "profile": "outline",
                "distance_mm": 4, "operation": "new" }),
        ),
        (
            "add_sketch",
            json!({ "part": "plate", "id": "circles", "intent": "The holes", "on": { "face": "base.end" },
                "entities": [
                    { "id": "a", "circle": { "centre_mm": [8, 10], "d_mm": 3.4 } },
                    { "id": "b", "circle": { "centre_mm": [22, 10], "d_mm": 3.4 } },
                ] }),
        ),
        (
            "add_extrude",
            json!({ "part": "plate", "id": "holes", "intent": "Two holes", "profile": "circles",
                "distance_mm": 4, "operation": "cut", "direction": "reverse" }),
        ),
    ];
    for (tool, input) in calls {
        let request = Request {
            tool,
            input: &input,
            confirmation: None,
            at: "2026-12-19T10:00:00Z",
        };
        let done = path.call(&agent, request, &mut log);
        assert!(done.ok, "{tool}: {done:?}");
    }

    let verdict = path.verify(&plan, Depth::Full, None);
    let statuses: Vec<(&str, Status)> = verdict
        .checks
        .iter()
        .map(|c| (c.id.as_str(), c.status))
        .collect();
    assert_eq!(
        statuses,
        [
            ("thick", Status::Passed),
            ("holes", Status::Passed),
            ("floor", Status::Passed),
            ("narrow", Status::Failed),
        ],
        "{verdict:?}"
    );
    let measured = |n: usize| verdict.checks[n].measured_mm.unwrap();
    assert!((measured(0) - 4.0).abs() < 1e-6);
    assert!((measured(1) - 3.4).abs() < 1e-6);
    assert!((measured(2) - 4.0).abs() < 1e-6);
    assert_eq!(
        verdict.checks[3].detail.as_deref(),
        Some("the diameter of holes.side[b] is 3.4 mm; the plan wants at most 3 mm")
    );
}

/// ACW-58, "Done when" (AC-04): the file for the slicer lands in
/// `exports/`, made for the part's target, through the same path as the
/// window's command and the agent's call (F-509). The worker's tests check
/// where the part sits in it; opening it in the slicers is checked by hand.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_part_goes_to_the_slicer_made_for_its_target() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("split", scratch.path());
    let root = scratch.path().join("split");
    let mut call = |tool: &str, input: Value, based_on: u64| {
        // Setting the target asks the user first (F-209): this is the click.
        let click = path.user_clicked(&Context::user(), tool, &input);
        let envelope = path.hand(
            Request {
                tool,
                input: &input,
                confirmation: click.as_ref(),
                at: "2026-12-22T10:00:00Z",
            },
            tool,
            based_on,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        );
        path.registry().conforms(tool, &envelope).unwrap();
        envelope
    };
    let part = json!({ "part": "grooved" });
    // The golden project is made for no printer, so the file has no plate.
    let refused = call("export_slicer_3mf", part.clone(), 1);
    let error = refused.error.expect("refused");
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert!(error.message.contains("set_target"), "{}", error.message);
    let set = call(
        "set_target",
        json!({ "printer": "bambu-lab-p1s", "material": "pla" }),
        1,
    );
    assert!(set.ok, "{set:?}");
    let exported = call("export_slicer_3mf", part.clone(), 2);
    assert!(exported.ok, "{exported:?}");
    let measure = &exported.measure;
    let version = measure["version"].as_str().unwrap();
    let file = measure["file"].as_str().unwrap();
    assert_eq!(file, format!("exports/Grooved-{version}-print.3mf"));
    let data = std::fs::read(root.join(file)).unwrap();
    assert!(data.starts_with(b"PK\x03\x04"));
    assert_eq!(measure["bytes"], data.len());
    assert_eq!(
        measure["target"],
        "bambu_lab_p1s_0_4_stainless_steel_textured_pei_pla"
    );
    assert_eq!(
        measure["made_for"],
        "Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate"
    );
    let volume = measure["volume_mm3"].as_f64().unwrap();
    assert!((volume - 14_161.0).abs() <= 14_161.0 * 1e-4, "{volume}");
    // The P1S profile's settings for its 0.4 mm nozzle (ACW-51), and a part
    // that fits the plate.
    assert_eq!(measure["settings"]["layer_height_mm"], 0.2);
    assert_eq!(measure["settings"]["wall_count"], 2);
    assert!(exported.warnings.is_empty(), "{exported:?}");
    // The same part again is the same file (NF-09), beside a plain 3MF.
    assert_eq!(call("export_slicer_3mf", part, 2).measure, *measure);
    let plain = call("export", json!({ "part": "grooved", "format": "3mf" }), 2);
    assert!(plain.ok, "{plain:?}");
    assert_ne!(
        std::fs::read(root.join(plain.measure["file"].as_str().unwrap())).unwrap(),
        data
    );
    let files = std::fs::read_dir(root.join(layout::EXPORTS)).unwrap();
    assert_eq!(files.count(), 2);
    assert_eq!(path.transactions().revision(), 2);
}

/// F-506, the acceptance of ACW-88: a wing section extruded along Y stands
/// on its end after one click and passes the overhang check, its file for
/// the slicer holds it standing, and an edit that takes the end away says so.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_wing_section_stands_on_its_end_after_one_click() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("split", scratch.path());
    let root = scratch.path().join("split");
    let mut call = |tool: &str, input: Value| {
        let click = path.user_clicked(&Context::user(), tool, &input);
        let request = Request {
            tool,
            input: &input,
            confirmation: click.as_ref(),
            at: "2026-12-23T10:00:00Z",
        };
        let read = ["score_orientations", "check_printability"].contains(&tool);
        let envelope = if read {
            path.read(request, &mut MemoryLog::default())
        } else {
            let based_on = path.transactions().revision();
            let mut sinks = Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            };
            path.hand(request, tool, based_on, &mut sinks)
        };
        path.registry().conforms(tool, &envelope).unwrap();
        assert!(envelope.ok, "{tool}: {envelope:?}");
        envelope
    };
    // A section 60 mm deep and about 9 mm thick, with a trailing edge 1 mm
    // thick.
    let points = [
        (0.0, 0.0),
        (2.0, 3.0),
        (8.0, 5.0),
        (20.0, 6.0),
        (40.0, 4.0),
        (60.0, 0.5),
        (60.0, -0.5),
        (40.0, -2.0),
        (20.0, -2.5),
        (8.0, -2.0),
    ];
    let lines: Vec<Value> = (0..points.len())
        .map(|i| {
            let (from, to) = (points[i], points[(i + 1) % points.len()]);
            line(&format!("e{i}"), [from.0, from.1], [to.0, to.1])
        })
        .collect();
    let part = json!({ "part": "wing" });
    call(
        "set_target",
        json!({ "printer": "bambu-lab-p1s", "material": "pla" }),
    );
    call("create_part", part.clone());
    call(
        "add_sketch",
        json!({ "part": "wing", "id": "section", "intent": "The wing's section",
                "on": { "plane": "XZ" }, "entities": lines }),
    );
    call(
        "add_extrude",
        json!({ "part": "wing", "id": "wing", "intent": "The wing", "profile": "section",
                "distance_mm": 180, "operation": "new" }),
    );

    // As modeled the wing lies on its curved underside.
    let overhang = |checked: &Envelope| checked.measure["results"][0].clone();
    let modeled = call("check_printability", part.clone());
    assert_eq!(overhang(&modeled)["check"], "overhang");
    assert_eq!(overhang(&modeled)["status"], "warn");

    // The best way is on an end, and the same each time (NF-09).
    let scores = call("score_orientations", part.clone());
    assert_eq!(call("score_orientations", part.clone()), scores);
    let ways = scores.measure["ways"].as_array().unwrap();
    println!("the ways to print the wing: {ways:#?}");
    let best = &ways[0];
    assert_eq!(best["face"], "wing.end");
    assert_eq!(best["support_mm3"], 0.0);
    let now = ways.iter().find(|way| way["chosen"] == true).unwrap();
    assert_eq!(now["up"], "+Z");
    assert!(best["score"].as_f64().unwrap() > now["score"].as_f64().unwrap() + 20.0);

    // One click.
    call(
        "set_orientation",
        json!({ "part": "wing", "face": best["face"] }),
    );
    let standing = call("check_printability", part.clone());
    let results = standing.measure["results"].as_array().unwrap();
    for result in results {
        assert_eq!(result["status"], "pass", "{result}");
    }
    assert_eq!(standing.measure["version"], modeled.measure["version"]);
    let size = results.last().unwrap()["size_mm"].as_array().unwrap();
    assert!((size[2].as_f64().unwrap() - 180.0).abs() < 1e-6, "{size:?}");

    // The file for the slicer, beside one of the wing as modeled.
    let sent = call("export_slicer_3mf", part.clone());
    assert!(sent.warnings.is_empty(), "{sent:?}");
    let file = |envelope: &Envelope| envelope.measure["file"].as_str().unwrap().to_owned();
    let version = sent.measure["version"].as_str().unwrap();
    let laid = acw_tools::tools::export::laid_tag("face:wing.end");
    assert_eq!(
        file(&sent),
        format!("exports/Wing-{version}{laid}-print.3mf")
    );
    let as_modeled = json!({ "part": "wing", "orientation": "as_modeled" });
    let flat = call("export_slicer_3mf", as_modeled);
    assert_eq!(file(&flat), format!("exports/Wing-{version}-print.3mf"));
    let bytes = |name: String| std::fs::read(root.join(name)).unwrap();
    assert_ne!(bytes(file(&sent)), bytes(file(&flat)));

    // An edit elsewhere keeps the orientation.
    let longer = call(
        "set_feature",
        json!({ "part": "wing", "id": "wing", "set": { "distance_mm": 200 },
                "intent": "A longer wing" }),
    );
    assert!(longer.warnings.is_empty(), "{longer:?}");
    // A cut over the whole tip takes the end away.
    call(
        "add_sketch",
        json!({ "part": "wing", "id": "tip", "intent": "The tip to cut off",
                "on": { "plane": "XZ", "offset_mm": 150 }, "entities": [
                    line("a", [-10.0, -20.0], [80.0, -20.0]),
                    line("b", [80.0, -20.0], [80.0, 20.0]),
                    line("c", [80.0, 20.0], [-10.0, 20.0]),
                    line("d", [-10.0, 20.0], [-10.0, -20.0]),
                ] }),
    );
    let cut = call(
        "add_extrude",
        json!({ "part": "wing", "id": "cut", "intent": "Cut the tip off", "profile": "tip",
                "distance_mm": 60, "operation": "cut" }),
    );
    assert_eq!(cut.warnings.len(), 1, "{cut:?}");
    assert_eq!(cut.warnings[0].code, "ORIENTATION_LOST");
    let why = cut.warnings[0].message.as_deref().unwrap();
    assert!(why.contains("removed by feature 'cut'"), "{why}");
    // The other end still stands, and the new one is a way again.
    call(
        "set_orientation",
        json!({ "part": "wing", "face": "wing.start" }),
    );
    let again = call("check_printability", part);
    assert_eq!(overhang(&again)["status"], "pass");
}

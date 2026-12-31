//! ACW-52 (F-702) and ACW-140 (F-703): `export@1` on the command path. The
//! geometry writes the file; the core names the version (AD-14) and keeps the
//! tool's contract. A glTF file the core writes itself, from the meshes of the
//! rebuilds.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, ReferenceFile, Resolution, Transactions};
use acw_tools::geometry::FileLabel;
use acw_tools::tools::export::{
    Exported, Format, NOT_A_PLATE, NOT_PLACED, Outline, VERSION_DIGITS,
};
use acw_tools::{
    Actor, CommandPath, Context, CoreExecutor, Envelope, ErrorCode, Geometry, MemoryLog, Phase,
    Registry, Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-22T10:00:00Z";

/// A stand-in for the worker: it notes each export, and fails with the
/// error it was given, if any.
#[derive(Clone, Default)]
struct Files {
    asked: Arc<Mutex<Vec<(Value, Format, String)>>>,
    /// How fine each export was asked for.
    fine: Arc<Mutex<Vec<Resolution>>>,
    fails: Option<ToolError>,
    /// The faces whose outline was asked for.
    faces: Arc<Mutex<Vec<String>>>,
    /// How thick the part is below them, when that is one length.
    thick: Option<f64>,
    /// The parts that were rebuilt, one after the other.
    rebuilt: Arc<Mutex<Vec<String>>>,
    /// The meshes that a rebuild wrote, and what the core saved.
    cache: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    saved: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
}

/// A mesh file of one triangle that is `size` mm wide.
fn mesh(size: f32) -> Vec<u8> {
    let mut bytes = b"ACWM".to_vec();
    for word in [2_u32, 3, 1, 1, 0, 0, 0] {
        bytes.extend(word.to_le_bytes());
    }
    let points = [[0.0, 0.0, 0.0], [size, 0.0, 0.0], [0.0, size, 0.0]];
    for number in points.iter().chain(&[[0.0, 0.0, 1.0]; 3]).flatten() {
        bytes.extend(number.to_le_bytes());
    }
    // The triangle, where the face starts and ends, and no edge.
    for word in [0_u32, 1, 2, 0, 1, 0] {
        bytes.extend(word.to_le_bytes());
    }
    bytes
}

impl Geometry for Files {
    /// A part's body, and one thing for each feature that stands in it.
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let part = request["part"].as_str().unwrap();
        self.rebuilt.lock().unwrap().push(part.to_owned());
        let made = |name: &str, size: f32| {
            let handle = format!("{part}.{name}");
            let mut cache = self.cache.lock().unwrap();
            cache.insert(handle.clone(), mesh(size));
            json!({ "mesh": { "handle": handle } })
        };
        let mut beside = json!({});
        let mut bodies = json!({});
        for feature in request["features"].as_array().unwrap() {
            let id = feature["id"].as_str().unwrap();
            match feature["type"].as_str().unwrap() {
                // As large as it is long, and the copies as the first one.
                "standard_part" | "pattern" => {
                    let long = feature["nominal"]["length_mm"].as_f64().unwrap_or(3.0);
                    beside[id] = made(id, long as f32);
                }
                "import" => {
                    beside[id] = made(id, 9.0);
                    beside[id]["imported"] = json!(true);
                }
                "extrude" => bodies["main"] = made("main", 20.0),
                _ => {}
            }
        }
        Ok(json!({ "part": part, "bodies": bodies, "standard_parts": beside }))
    }

    fn mesh(&mut self, handle: &str) -> Option<Vec<u8>> {
        self.cache.lock().unwrap().get(handle).cloned()
    }

    fn save_export(
        &mut self,
        name: &str,
        extension: &str,
        bytes: &[u8],
    ) -> Result<(String, u64), ToolError> {
        let file = format!("exports/{name}.{extension}");
        let mut saved = self.saved.lock().unwrap();
        saved.insert(file.clone(), bytes.to_vec());
        Ok((file, bytes.len() as u64))
    }

    fn export_outline(
        &mut self,
        request: &Value,
        face: &str,
        format: Format,
        label: &FileLabel,
    ) -> Result<Exported, ToolError> {
        self.faces.lock().unwrap().push(face.to_owned());
        Ok(Exported {
            triangles: None,
            volume_mm3: None,
            outline: Some(Outline {
                size_mm: [20.0, 20.0],
                holes: 0,
                thickness_mm: self.thick,
            }),
            ..self.export(request, format, label)?
        })
    }

    fn export(
        &mut self,
        request: &Value,
        format: Format,
        label: &FileLabel,
    ) -> Result<Exported, ToolError> {
        self.asked
            .lock()
            .unwrap()
            .push((request.clone(), format, label.version.clone()));
        self.fine.lock().unwrap().push(label.resolution);
        if let Some(err) = &self.fails {
            return Err(err.clone());
        }
        Ok(Exported {
            file: format!(
                "exports/{}-{}.{}",
                label.name,
                label.version,
                format.extension()
            ),
            version: label.version.clone(),
            bytes: 10,
            triangles: (format != Format::Step).then_some(12),
            volume_mm3: Some(1000.0),
            outline: None,
        })
    }
}

/// A round plate of thickness `t`, 4 mm, at revision 1.
fn project(files: &Files) -> CommandPath {
    let graph = json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"],
        "aliases": { "top": "body.end" },
        "features": [
            { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "20 mm" } }] },
            { "type": "extrude", "id": "body", "intent": "i-1", "profile": "outline",
              "distance": "t", "operation": "new" },
        ]
    });
    let record = Intent {
        part: Some("plate".into()),
        feature: None,
        text: "Why".into(),
        author: Author::User,
        at: AT.into(),
    };
    let mut state = ProjectState::new();
    state
        .apply(
            &ChangeSet::default()
                .set_parameter("t", "4 mm")
                .set_part("plate", graph)
                .add_intent("i-1", record),
        )
        .unwrap();
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(files.clone()),
        Transactions::new(state, 1),
    )
}

fn hand(path: &mut CommandPath, tool: &str, input: &Value) -> Envelope {
    let based_on = path.transactions().revision();
    let envelope = path.hand(
        Request {
            tool,
            input,
            confirmation: None,
            at: AT,
        },
        "edit",
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    );
    path.registry().conforms(tool, &envelope).unwrap();
    envelope
}

fn step() -> Value {
    json!({ "part": "plate", "format": "step" })
}

#[test]
fn an_export_names_the_part_s_version_and_makes_no_undo_step() {
    let files = Files::default();
    let mut path = project(&files);
    let mut versions = Vec::new();
    for t in ["4 mm", "5 mm", "4 mm"] {
        let set = hand(
            &mut path,
            "set_parameter",
            &json!({ "name": "t", "value": t }),
        );
        assert!(set.ok, "{set:?}");
        let revision = path.transactions().revision();
        let undo = path.transactions().undo_labels().count();
        let done = hand(&mut path, "export", &step());
        assert!(done.ok && done.change.is_none(), "{done:?}");
        let version = done.measure["version"].as_str().unwrap().to_owned();
        assert_eq!(version.len(), VERSION_DIGITS);
        assert_eq!(
            done.measure["file"],
            format!("exports/Plate-{version}.step")
        );
        assert_eq!(done.affected, ["plate"]);
        assert_eq!(path.transactions().revision(), revision);
        assert_eq!(path.transactions().undo_labels().count(), undo);
        versions.push(version);
    }
    // Back at the first thickness, the part is its first version again.
    assert_eq!(versions[0], versions[2]);
    assert_ne!(versions[0], versions[1]);
    assert_eq!(
        files.asked.lock().unwrap()[1].0["features"][1]["distance_mm"],
        5.0
    );
}

/// F-702, AD-14: the project's export resolution is one undo step, reaches
/// every export from then on, and is no part of a part's version. The
/// assistant exports at it too and cannot set it.
#[test]
fn the_project_s_resolution_goes_with_every_export_and_changes_no_version() {
    let files = Files::default();
    let mut path = project(&files);
    let stl = json!({ "part": "plate", "format": "stl" });
    let fine = hand(&mut path, "export", &stl);
    let coarse = json!({ "resolution": "coarse" });
    let set = hand(&mut path, "set_export_resolution", &coarse);
    assert!(set.ok && set.warnings.is_empty(), "{set:?}");
    assert_eq!(set.measure["max_error_mm"], 0.1);
    assert!(set.affected.is_empty(), "no part is another: {set:?}");
    assert_eq!(path.transactions().undo_labels().count(), 1);
    let done = hand(&mut path, "export", &stl);
    assert_eq!(done.measure["version"], fine.measure["version"]);

    let agent = Context::agent(Phase::Act);
    let mut log = MemoryLog::default();
    path.begin(&agent, 2, AT, &mut log).unwrap();
    let mut call = |tool: &str, input: &Value| {
        let request = Request {
            tool,
            input,
            confirmation: None,
            at: AT,
        };
        path.call(&agent, request, &mut log)
    };
    assert!(call("export", &stl).ok);
    let refused = call("set_export_resolution", &json!({ "resolution": "fine" }));
    assert_eq!(refused.error.unwrap().code, ErrorCode::Denied);
    path.reject(&agent, AT, &mut log).unwrap();

    let revision = path.transactions().revision();
    let sinks = &mut Sinks {
        journal: &mut NoJournal,
        log: &mut log,
    };
    path.undo(Actor::User, revision, AT, sinks).unwrap();
    assert!(hand(&mut path, "export", &stl).ok);
    let asked = files.fine.lock().unwrap().clone();
    let (fine, coarse) = (Resolution::Fine, Resolution::Coarse);
    assert_eq!(asked, [fine, coarse, coarse, fine]);

    // Picking what is set already is no step.
    let again = hand(
        &mut path,
        "set_export_resolution",
        &json!({ "resolution": "fine" }),
    );
    assert!(again.ok, "{again:?}");
    assert_eq!(path.transactions().undo_labels().count(), 0);
    let unknown = json!({ "resolution": "finest" });
    let refused = hand(&mut path, "set_export_resolution", &unknown);
    assert_eq!(refused.error.unwrap().code, ErrorCode::InvalidInput);
}

#[test]
fn a_turn_exports_what_it_built_and_the_window_what_is_saved() {
    let files = Files::default();
    let mut path = project(&files);
    let agent = Context::agent(Phase::Act);
    let mut log = MemoryLog::default();
    path.begin(&agent, 1, AT, &mut log).unwrap();
    assert_eq!(agent.actor, Actor::Agent);
    let mut call = |path: &mut CommandPath, tool: &str, input: &Value| {
        let request = Request {
            tool,
            input,
            confirmation: None,
            at: AT,
        };
        path.call(&agent, request, &mut log)
    };
    let set = json!({ "name": "t", "value": "7 mm", "intent": "Stiffer" });
    assert!(call(&mut path, "set_parameter", &set).ok);
    let staged = call(&mut path, "export", &step());
    assert!(staged.ok, "{staged:?}");
    let saved = hand(&mut path, "export", &step());
    assert_ne!(staged.measure["version"], saved.measure["version"]);
    let asked = files.asked.lock().unwrap();
    let thickness: Vec<_> = asked
        .iter()
        .map(|(request, ..)| request["features"][1]["distance_mm"].clone())
        .collect();
    assert_eq!(thickness, [json!(7.0), json!(4.0)]);
}

#[test]
fn inputs_the_app_cannot_export_are_refused_before_the_worker() {
    let files = Files::default();
    let mut path = project(&files);
    for input in [
        json!({ "part": "wing", "format": "stl" }),
        // The best way to print a part is the one for its target (F-506),
        // and the plate has none.
        json!({ "part": "plate", "format": "3mf", "orientation": "best" }),
    ] {
        let err = hand(&mut path, "export", &input).error.unwrap();
        assert_eq!(err.code, ErrorCode::InvalidInput);
        assert_eq!(err.field.as_deref(), Some("part"));
    }
    assert!(files.asked.lock().unwrap().is_empty());
    let modeled = json!({ "part": "plate", "format": "3mf", "orientation": "as_modeled" });
    assert!(hand(&mut path, "export", &modeled).ok);
}

/// `hand` checks each error against the tool's own list (Appendix A).
#[test]
fn failures_keep_to_the_tool_s_error_codes() {
    use ErrorCode::*;
    let feature = |code| ToolError::new(code, "why").at_feature("body");
    for (fails, code, at) in [
        (feature(KernelFailed), InvalidInput, Some("body")),
        (feature(RefNotFound), InvalidInput, Some("body")),
        (feature(RefAmbiguous), InvalidInput, Some("body")),
        // The part rebuilt; its file did not come out (AC-04).
        (ToolError::new(KernelFailed, "why"), CheckFailed, None),
        (ToolError::new(InvalidInput, "why"), InvalidInput, None),
        (ToolError::new(LimitExceeded, "why"), LimitExceeded, None),
        (ToolError::new(WorkerCrashed, "why"), WorkerCrashed, None),
    ] {
        let mut path = project(&Files {
            fails: Some(fails),
            ..Files::default()
        });
        let err = hand(&mut path, "export", &step()).error.unwrap();
        assert_eq!((err.code, err.feature.as_deref()), (code, at));
        assert_eq!(err.part.as_deref(), Some("plate"));
        assert!(err.message.ends_with("why"), "{}", err.message);
    }
}

// ---- Outlines (F-703) --------------------------------------------------------

/// ACW-140: the outline of the face that is named, by an alias too, at the
/// part's version. The export resolution is no matter of it.
#[test]
fn an_outline_is_of_one_face_and_says_how_thick_the_part_is() {
    let files = Files {
        thick: Some(4.0),
        ..Files::default()
    };
    let mut path = project(&files);
    let whole = hand(&mut path, "export", &step());
    for (face, format) in [("body.end", "dxf"), ("top", "svg")] {
        let input = json!({ "part": "plate", "format": format, "face": face });
        let done = hand(&mut path, "export", &input);
        assert!(done.ok && done.change.is_none(), "{done:?}");
        assert!(done.warnings.is_empty(), "{done:?}");
        assert_eq!(done.affected, ["plate"]);
        assert_eq!(done.measure["version"], whole.measure["version"]);
        let shown = json!({ "size_mm": [20.0, 20.0], "holes": 0, "thickness_mm": 4.0 });
        assert_eq!(done.measure["outline"], shown);
        assert_eq!(done.measure.get("triangles"), None);
    }
    assert_eq!(*files.faces.lock().unwrap(), ["body.end", "body.end"]);
}

/// ACW-140: whoever cuts such a part from a sheet gets another one.
#[test]
fn the_outline_of_a_part_that_is_no_plate_says_so() {
    let mut path = project(&Files::default());
    let input = json!({ "part": "plate", "format": "dxf", "face": "top" });
    let done = hand(&mut path, "export", &input);
    let [warning] = done.warnings.as_slice() else {
        panic!("one warning: {done:?}");
    };
    assert_eq!(warning.code, NOT_A_PLATE);
    assert_eq!(warning.part.as_deref(), Some("plate"));
    assert_eq!(warning.reference.as_deref(), Some("top"));
}

/// ACW-140: a face that is not there is named as such, and a part that does
/// not rebuild is another fault.
#[test]
fn a_face_that_is_gone_is_told_from_a_part_that_does_not_rebuild() {
    let gone = ToolError::new(ErrorCode::RefNotFound, "why").at_reference("body.top");
    for (fails, code) in [
        (gone.clone(), ErrorCode::RefNotFound),
        (gone.at_feature("body"), ErrorCode::InvalidInput),
        (
            ToolError::new(ErrorCode::InvalidInput, "why").at_reference("body.side"),
            ErrorCode::InvalidInput,
        ),
    ] {
        let mut path = project(&Files {
            fails: Some(fails.clone()),
            ..Files::default()
        });
        let input = json!({ "part": "plate", "format": "dxf", "face": "body.top" });
        let err = hand(&mut path, "export", &input).error.unwrap();
        assert_eq!((err.code, err.part.as_deref()), (code, Some("plate")));
        assert_eq!(err.reference, fails.reference);
    }
}

#[test]
fn a_call_that_mixes_a_solid_with_an_outline_is_refused() {
    let mut path = project(&Files::default());
    for (input, field) in [
        (json!({ "part": "plate", "format": "dxf" }), "face"),
        (
            json!({ "part": "plate", "format": "step", "face": "top" }),
            "face",
        ),
        (
            json!({ "part": "plate", "format": "glb", "face": "top" }),
            "face",
        ),
        (json!({ "format": "stl" }), "part"),
        (json!({ "format": "svg", "face": "top" }), "part"),
        (
            json!({ "part": "plate", "format": "glb", "orientation": "best" }),
            "orientation",
        ),
        (
            json!({ "part": "plate", "format": "dxf", "face": "top", "orientation": "as_modeled" }),
            "orientation",
        ),
    ] {
        let err = hand(&mut path, "export", &input).error.unwrap();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{input}");
        assert_eq!(err.field.as_deref(), Some(field), "{input}");
    }
}

// ---- glTF (F-703) --------------------------------------------------------------

/// What the glTF file `name` describes.
fn described(files: &Files, name: &Value) -> Value {
    let saved = files.saved.lock().unwrap();
    let bytes = &saved[name.as_str().unwrap()];
    let long = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&bytes[20..20 + long]).unwrap()
}

/// The numbers of a colour, with three digits.
fn color_of(scene: &Value, mesh: usize, piece: usize) -> Vec<i64> {
    let material = &scene["meshes"][mesh]["primitives"][piece]["material"];
    let number = usize::try_from(material.as_u64().unwrap()).unwrap();
    let color = &scene["materials"][number]["pbrMetallicRoughness"]["baseColorFactor"];
    let all = color.as_array().unwrap().iter();
    all.map(|one| (one.as_f64().unwrap() * 1000.0).round() as i64)
        .collect()
}

/// A part of one 8 mm disc, then `more`.
fn block(part: &str, more: Vec<Value>) -> Value {
    let mut features = vec![
        json!({ "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
                "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "20 mm" } }] }),
        json!({ "type": "extrude", "id": "body", "intent": "i-1", "profile": "outline",
                "distance": "8 mm", "operation": "new" }),
    ];
    features.extend(more);
    json!({ "schema_version": 1, "part": part, "bodies": ["main"], "aliases": {},
            "features": features })
}

/// The project with `more` in it.
fn project_and(files: &Files, more: &ChangeSet) -> CommandPath {
    let mut state = project(files).transactions().state().clone();
    state.apply(more).unwrap();
    CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(files.clone()),
        Transactions::new(state, 1),
    )
}

/// A second part, a holder with a screw, and a third that stands nowhere.
fn car(files: &Files) -> CommandPath {
    let screw = json!({ "type": "standard_part", "id": "bolt", "intent": "i-1", "kind": "screw",
        "style": "socket_head", "size": "M3", "length": "10 mm", "on": { "face": "body.end" },
        "at": [{ "id": "a", "at": ["0 mm", "0 mm"] }] });
    let parts = ChangeSet::default()
        .set_part("holder", block("holder", vec![screw]))
        .set_part("spare", block("spare", Vec::new()));
    project_and(files, &parts)
}

fn place(path: &mut CommandPath, part: &str, place: &str, at: [f64; 3]) {
    let input = json!({ "part": part, "place": place, "on": { "skeleton": "floor" },
                        "offset_mm": at, "intent": "Its place" });
    let done = hand(path, "place_part", &input);
    assert!(done.ok, "{done:?}");
}

/// F-709: a file the user brought in is not passed on, neither with its part
/// nor with the whole assembly.
#[test]
fn a_file_the_user_brought_in_is_in_no_gltf() {
    let files = Files::default();
    let file = format!("{}.step", "ab".repeat(32));
    let motor = json!({ "type": "import", "id": "motor", "intent": "i-1", "file": file,
                        "on": { "face": "body.end" } });
    let brought = ReferenceFile {
        name: "motor.step".into(),
        bytes: 1200,
        pixels: None,
        source: None,
        license: None,
        may_share: false,
    };
    let mount = ChangeSet::default()
        .set_part("mount", block("mount", vec![motor]))
        .set_reference(&file, brought);
    let mut path = project_and(&files, &mount);
    let floor = json!({ "name": "floor", "plane": { "plane": "XY" } });
    assert!(hand(&mut path, "set_skeleton", &floor).ok);
    place(&mut path, "mount", "mount", [0.0; 3]);
    for call in [
        json!({ "format": "glb" }),
        json!({ "part": "mount", "format": "glb" }),
    ] {
        let done = hand(&mut path, "export", &call);
        assert!(done.ok, "{done:?}");
        assert!(files.cache.lock().unwrap().contains_key("mount.motor"));
        assert_eq!(done.measure["triangles"], 1, "{call}");
        // The answer still says that the part was built round it.
        let codes: Vec<_> = done.warnings.iter().map(|w| w.code.as_str()).collect();
        assert!(codes.contains(&"REFERENCE_LICENSE"), "{codes:?}");
    }
}

/// ACW-140: one part is its own bodies, where they were modeled.
#[test]
fn a_part_as_gltf_is_its_own_bodies() {
    let files = Files::default();
    let mut path = car(&files);
    let input = json!({ "part": "holder", "format": "glb" });
    let done = hand(&mut path, "export", &input);
    assert!(done.ok && done.warnings.is_empty(), "{done:?}");
    let version = done.measure["version"].as_str().unwrap();
    assert_eq!(
        done.measure["file"],
        format!("exports/Holder-{version}.glb")
    );
    assert_eq!(done.measure["triangles"], 1);
    let scene = described(&files, &done.measure["file"]);
    assert_eq!(scene["nodes"][1], json!({ "name": "Holder", "mesh": 0 }));
    // Without its screw, as in every other export (F-401).
    assert_eq!(
        scene["meshes"][0]["primitives"].as_array().unwrap().len(),
        1
    );
    // The first part of the project has the first colour of the section view.
    assert_eq!(color_of(&scene, 0, 0), [6, 376, 296, 1000]);
}

/// ACW-140: every part where it stands, each place a node of its own, with
/// what was bought.
#[test]
fn the_whole_assembly_holds_every_place_and_what_was_bought() {
    let files = Files::default();
    let mut path = car(&files);
    let whole = json!({ "format": "glb" });
    let refused = hand(&mut path, "export", &whole).error.unwrap();
    assert_eq!(refused.code, ErrorCode::InvalidInput);
    assert_eq!(refused.field.as_deref(), Some("part"));

    let floor = json!({ "name": "floor", "plane": { "plane": "XY" } });
    assert!(hand(&mut path, "set_skeleton", &floor).ok);
    place(&mut path, "plate", "plate", [0.0, 0.0, 0.0]);
    place(&mut path, "holder", "holder", [0.0, 0.0, 4.0]);
    place(&mut path, "holder", "holder_right", [50.0, 0.0, 4.0]);
    files.rebuilt.lock().unwrap().clear();
    let done = hand(&mut path, "export", &whole);
    assert!(done.ok, "{done:?}");
    assert_eq!(done.affected, ["holder", "plate"]);
    let version = done.measure["version"].as_str().unwrap().to_owned();
    assert_eq!(version.len(), VERSION_DIGITS);
    assert_eq!(
        done.measure["file"],
        format!("exports/assembly-{version}.glb")
    );
    // The holder's body and its screw twice, and the plate.
    assert_eq!(done.measure["triangles"], 5);
    // The part that stands nowhere is left out, and the answer says so.
    let [warning] = done.warnings.as_slice() else {
        panic!("one warning: {done:?}");
    };
    assert_eq!(warning.code, NOT_PLACED);
    assert!(warning.message.as_ref().unwrap().contains("spare"));

    let scene = described(&files, &done.measure["file"]);
    let nodes = scene["nodes"].as_array().unwrap();
    let names: Vec<_> = nodes.iter().map(|node| &node["name"]).collect();
    assert_eq!(names, ["assembly", "Holder", "holder_right", "Plate"]);
    assert_eq!(scene["nodes"][1]["mesh"], scene["nodes"][2]["mesh"]);
    assert_eq!(scene["nodes"][2]["matrix"][12], 50.0);
    assert_eq!(scene["nodes"][2]["matrix"][14], 4.0);
    assert_eq!(scene["meshes"].as_array().unwrap().len(), 2);
    assert_eq!(
        scene["meshes"][0]["primitives"].as_array().unwrap().len(),
        2
    );
    assert_eq!(color_of(&scene, 0, 1), [133, 162, 212, 1000]);
    assert_ne!(color_of(&scene, 0, 0), color_of(&scene, 1, 0));

    // A part that moves makes another version, and one put back the first
    // again.
    place(&mut path, "holder", "holder_right", [60.0, 0.0, 4.0]);
    let moved = hand(&mut path, "export", &whole);
    assert_ne!(moved.measure["version"], version.as_str());
    place(&mut path, "holder", "holder_right", [50.0, 0.0, 4.0]);
    let back = hand(&mut path, "export", &whole);
    assert_eq!(back.measure, done.measure);
    // Nothing was rebuilt for it that was kept.
    assert_eq!(files.rebuilt.lock().unwrap().len(), 0);
}

/// A project whose files hold a place of `part` on `element`, there or not.
fn stands(changes: ChangeSet, part: &str, element: &str) -> ChangeSet {
    let on = json!({ "part": part, "on": { "skeleton": element } });
    changes.set_placement(part, serde_json::from_value(on).unwrap())
}

/// ACW-140: a part whose only place is lost is not in the file at all, not
/// even as a mesh that no place uses, and the answer does not count it.
#[test]
fn a_part_whose_place_is_lost_is_in_no_file() {
    let files = Files::default();
    let floor = serde_json::from_value(json!({ "kind": "plane", "plane": "XY" })).unwrap();
    let parts = ChangeSet::default()
        .set_part("holder", block("holder", Vec::new()))
        .set_element("floor", floor);
    let parts = stands(stands(parts, "plate", "floor"), "holder", "gone");
    let mut path = project_and(&files, &parts);
    let done = hand(&mut path, "export", &json!({ "format": "glb" }));
    assert!(done.ok, "{done:?}");
    assert_eq!(done.affected, ["plate"]);
    let [warning] = done.warnings.as_slice() else {
        panic!("one warning: {done:?}");
    };
    assert_eq!(warning.code, NOT_PLACED);
    assert!(warning.message.as_ref().unwrap().contains("holder"));
    let scene = described(&files, &done.measure["file"]);
    let [mesh] = scene["meshes"].as_array().unwrap().as_slice() else {
        panic!("one mesh: {scene:#}");
    };
    assert_eq!(mesh["name"], "Plate");
}

/// ACW-140: the copies of a screw have its colour, and another screw makes
/// another version of the file, though the part's own version stays.
#[test]
fn a_bought_part_counts_with_its_copies_and_in_the_version() {
    let exported = |length: &str| {
        let screw = json!({ "type": "standard_part", "id": "bolt", "intent": "i-1",
            "kind": "screw", "style": "socket_head", "size": "M3", "length": length,
            "on": { "face": "body.end" }, "at": [{ "id": "a", "at": ["-5 mm", "0 mm"] }] });
        let row = json!({ "type": "pattern", "id": "row", "intent": "i-1", "features": ["bolt"],
            "linear": { "direction": { "axis": "X" }, "spacing": "10 mm", "count": 2 } });
        let floor = serde_json::from_value(json!({ "kind": "plane", "plane": "XY" })).unwrap();
        let parts = ChangeSet::default()
            .set_part("holder", block("holder", vec![screw, row]))
            .set_element("floor", floor);
        let files = Files::default();
        let mut path = project_and(&files, &stands(parts, "holder", "floor"));
        let done = hand(&mut path, "export", &json!({ "format": "glb" }));
        assert!(done.ok, "{done:?}");
        let alone = json!({ "part": "holder", "format": "glb" });
        let alone = hand(&mut path, "export", &alone).measure["version"].clone();
        let scene = described(&files, &done.measure["file"]);
        (done.measure["version"].clone(), alone, scene)
    };
    let (version, alone, scene) = exported("10 mm");
    assert_eq!(color_of(&scene, 0, 1), [133, 162, 212, 1000]);
    assert_eq!(color_of(&scene, 0, 2), color_of(&scene, 0, 1));
    let (other, same, _) = exported("12 mm");
    assert_eq!(alone, same);
    assert_ne!(version, other);
}

/// ACW-140: the cache may be cleared while the rebuilds are kept.
#[test]
fn a_mesh_that_is_gone_is_made_again() {
    let files = Files::default();
    let mut path = car(&files);
    let input = json!({ "part": "plate", "format": "glb" });
    let first = hand(&mut path, "export", &input);
    files.cache.lock().unwrap().clear();
    files.rebuilt.lock().unwrap().clear();
    let again = hand(&mut path, "export", &input);
    assert_eq!(again.measure, first.measure);
    assert_eq!(*files.rebuilt.lock().unwrap(), ["plate"]);
}

//! Files the user brings into a project, as the app does it: a STEP or STL
//! file as a reference body, an image as a blueprint, and what is kept of
//! where each comes from (F-700, F-704, F-709, F-103).
//!
//! The tests that read a model need the geometry worker's Python, named by
//! `ACW_PYTHON` (see `rebuild.rs`). The files are those of the golden
//! project `imports`, drawn for this repository.

// Tests may unwrap (.claude/rules/rust.md).
#![allow(clippy::unwrap_used, clippy::expect_used)]

// The other tests use the rest of it.
#[allow(dead_code)]
mod common;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use acw_app::geometry::{session, worker_spec};
use acw_app::imports::{self, Looker, Picked};
use acw_app::resolution::{ExportSize, Sizes};
use acw_app::turn::Halt;
use acw_app::workbench::{EditCall, EditResult, MeshState, Slices, Workbench};
use acw_core::Resolution;
use acw_core::reference::Format;
use acw_store::references;
use common::golden;
use serde_json::{Value, json};

const AT: &str = "2026-12-26T10:00:00Z";

/// The golden file of `format`, as its bytes and the name the user has it
/// under.
fn file_of(format: Format) -> (String, Vec<u8>) {
    let folder = golden("imports").join("references");
    let path = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| Format::of(&path.file_name().unwrap().to_string_lossy()) == Some(format))
        .unwrap();
    let name = match format {
        Format::Step => "motor.step",
        Format::Stl => "wheel.STL",
        _ => "side view.png",
    };
    (name.to_string(), std::fs::read(path).unwrap())
}

/// An open project of its own, and what looks at the files picked for it.
struct App {
    wb: Workbench,
    looker: Looker,
    root: PathBuf,
    _dir: tempfile::TempDir,
}

impl App {
    /// Without the geometry worker.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Räder & Flügel");
        let mut wb = Workbench::new();
        wb.create(&root, AT).unwrap();
        wb.publish();
        Self {
            wb,
            looker: Looker::default(),
            root,
            _dir: dir,
        }
    }

    /// With the real one.
    fn with_worker() -> Self {
        let python = std::env::var_os("ACW_PYTHON").expect("set ACW_PYTHON to the worker's Python");
        let mut spec = worker_spec(PathBuf::from(python), None);
        // The first rebuild waits for the kernel to load.
        spec.call_limit = Duration::from_secs(180);
        let (supervisor, make) = session(spec, 1, Halt::default());
        let mut app = Self::new();
        app.wb.set_geometry(make);
        app.looker.set(supervisor);
        app.open_again();
        app
    }

    /// With the real one and the golden project open.
    fn with_golden() -> Self {
        let mut app = Self::with_worker();
        app.wb.close().unwrap();
        app.root = app.root.with_file_name("golden");
        common::copy_dir(&golden("imports"), &app.root);
        app.wb.open(&app.root, AT).unwrap();
        app
    }

    fn open_again(&mut self) {
        self.wb.close().unwrap();
        self.wb.open(&self.root, AT).unwrap();
        self.settle();
    }

    /// What the window shows once every part is rebuilt and checked.
    fn settle(&mut self) -> Slices {
        let started = Instant::now();
        self.wb.publish();
        while self.wb.build_view() || self.wb.build_checks() {
            self.wb.publish();
            assert!(started.elapsed() < Duration::from_secs(300));
        }
        self.wb.publish();
        self.wb.snapshot().slices
    }

    fn pick(&self, name: &str, bytes: &[u8]) -> Result<Picked, &'static str> {
        tauri::async_runtime::block_on(imports::take(
            &self.looker,
            self.root.clone(),
            name.to_string(),
            bytes.to_vec(),
        ))
        .map_err(|failure| failure.code)
    }

    fn pick_golden(&self, format: Format) -> Picked {
        let (name, bytes) = file_of(format);
        self.pick(&name, &bytes).unwrap()
    }

    fn revision(&self) -> u64 {
        self.wb.snapshot().slices.project.unwrap().revision
    }

    fn edit(&mut self, calls: &[(&str, Value)]) -> EditResult {
        let calls: Vec<EditCall> = calls
            .iter()
            .map(|(tool, input)| EditCall {
                tool: (*tool).to_string(),
                input: input.clone(),
            })
            .collect();
        let based_on = self.revision();
        let done = self.wb.edit_all(&calls, "Import", based_on, AT).unwrap();
        self.wb.publish();
        done
    }

    fn kept(&self, file: &str) -> bool {
        references::folder(&self.root).join(file).is_file()
    }
}

/// What the form sends to bring `picked` in.
fn keep(picked: &Picked) -> (&'static str, Value) {
    let mut input = json!({ "file": picked.file, "name": picked.name, "bytes": picked.bytes,
        "source": "Drawn for this repository", "license": "Apache-2.0", "may_share": true });
    if let Some(size) = picked.size_px {
        input["size_px"] = json!(size);
    }
    ("keep_reference", input)
}

/// The side view of a car, on the plane it is seen on, scaled by its
/// wheelbase of 3600 mm between the middles of its wheels.
fn side_view(picked: &Picked) -> (&'static str, Value) {
    (
        "set_blueprint",
        json!({ "id": "side_view", "blueprint": { "file": picked.file, "plane": "XZ",
            "from_px": [200, 220], "to_px": [700, 220], "apart_mm": 3600, "full_size": true,
            "opacity_pct": 60 } }),
    )
}

fn motor(picked: &Picked, id: &str) -> (&'static str, Value) {
    (
        "add_import",
        json!({ "part": "mount", "id": id, "intent": "The motor this mount holds",
            "file": picked.file, "on": { "plane": "XY" }, "origin": "base" }),
    )
}

fn new_part() -> (&'static str, Value) {
    ("create_part", json!({ "part": "mount" }))
}

#[test]
fn a_blueprint_scaled_by_the_wheelbase_puts_both_axles_in_their_places() {
    let mut app = App::new();
    let picked = app.pick_golden(Format::Png);
    assert_eq!(picked.size_px, Some([900, 300]));
    assert_eq!(picked.model, None);
    // Nothing of the project changed for the look.
    assert!(!app.kept(&picked.file));
    assert!(app.wb.snapshot().slices.imports.files.is_empty());

    let done = app.edit(&[
        ("set_scale", json!({ "one_to": 7 })),
        keep(&picked),
        side_view(&picked),
    ]);
    assert!(done.ok, "{:?}", done.error);
    assert!(app.kept(&picked.file));
    let view = app.wb.snapshot().slices.imports;
    assert_eq!(view.one_to, 7.0);
    assert_eq!(view.files[0].name, "side view.png");
    assert!(!view.files[0].missing);
    // F-103: 1:7 of a wheelbase of 3600 mm. The ticket asks for 0.5 mm.
    let sheet = view.blueprints[0].sheet;
    let front = sheet.place([200.0, 220.0]);
    let rear = sheet.place([700.0, 220.0]);
    assert!(front.iter().all(|c| c.abs() < 1e-9), "{front:?}");
    assert!((rear[0] - 3600.0 / 7.0).abs() < 1e-9, "{rear:?}");
    assert!(rear[1].abs() < 1e-9 && rear[2].abs() < 1e-9);

    // The window gets the image through the scheme, and only an image.
    let (status, body) = acw_app::mesh::serve(Some(&app.root), &format!("/image/{}", picked.file));
    assert_eq!(status.as_u16(), 200);
    assert_eq!(body, file_of(Format::Png).1);

    // One undo takes all three back, and the file waits for a redo.
    let based_on = app.revision();
    app.wb.undo(based_on, AT).unwrap();
    app.wb.publish();
    assert_eq!(
        app.wb.snapshot().slices.imports,
        imports::ImportsView::default()
    );
    let based_on = app.revision();
    app.wb.redo(based_on, AT).unwrap();
    app.wb.publish();
    assert_eq!(app.wb.snapshot().slices.imports, view);
    // And it is all there again after the app was closed.
    app.open_again();
    assert_eq!(app.wb.snapshot().slices.imports, view);
}

/// The calls the window's forms make, which `ui/src/lib/menu/imports.test.ts`
/// holds them to.
fn by_hand(what: &str) -> Vec<EditCall> {
    let text = include_str!("../../../ui/tests/imported-by-hand.json");
    let mut all: Value = serde_json::from_str(text).unwrap();
    serde_json::from_value(all[what].take()).unwrap()
}

/// F-704, F-205: while the user fills the form in, the view shows the image
/// as it would lie, and nothing is kept yet.
#[test]
fn a_blueprint_shows_in_its_form_before_it_is_laid() {
    let mut app = App::new();
    app.pick_golden(Format::Png);
    let calls = by_hand("side_view");
    let draft = app.wb.preview_all(&calls, app.revision(), AT).unwrap();
    assert!(draft.result.ok, "{:?}", draft.result.error);
    let shown = draft.preview.unwrap().blueprints.unwrap();
    assert_eq!(shown.len(), 1);
    let rear = shown[0].sheet.place([700.0, 220.0]);
    for (is, wanted) in rear.into_iter().zip([3600.0 / 7.0, -80.0, 47.0]) {
        assert!((is - wanted).abs() < 1e-9, "{rear:?}");
    }
    app.wb.publish();
    assert_eq!(
        app.wb.snapshot().slices.imports,
        imports::ImportsView::default()
    );

    let based_on = app.revision();
    let done = app.wb.edit_all(&calls, "Lay", based_on, AT).unwrap();
    assert!(done.ok, "{:?}", done.error);
    app.wb.publish();
    let laid = app.wb.snapshot().slices.imports.blueprints;
    assert_eq!(laid, shown);
    // A change of something else says nothing of the blueprints.
    let mut license = calls[1].clone();
    license.input["license"] = json!("MIT");
    let draft = app.wb.preview_all(&[license], app.revision(), AT).unwrap();
    assert!(draft.result.ok, "{:?}", draft.result.error);
    assert_eq!(draft.preview.unwrap().blueprints, None);
}

#[test]
fn what_is_not_imported_leaves_no_file_in_the_project() {
    let mut app = App::new();
    let picked = app.pick_golden(Format::Png);
    let (_, mut wrong) = side_view(&picked);
    wrong["blueprint"]["to_px"] = json!([201, 220]);
    let done = app.edit(&[keep(&picked), ("set_blueprint", wrong)]);
    assert!(!done.ok);
    assert!(!app.kept(&picked.file));
    assert!(app.wb.snapshot().slices.imports.files.is_empty());
    // It waits as before, so the corrected form goes through.
    assert!(app.edit(&[keep(&picked), side_view(&picked)]).ok);
    assert!(app.kept(&picked.file));

    // One the cache has forgotten is refused with a reason, and nothing of
    // the edit happens.
    let gone = Picked {
        file: format!("{}.png", "0".repeat(64)),
        ..picked
    };
    let calls = [EditCall {
        tool: "keep_reference".into(),
        input: keep(&gone).1,
    }];
    let based_on = app.revision();
    let failed = app.wb.edit_all(&calls, "x", based_on, AT).unwrap_err();
    assert_eq!(failed.code, "import_unreadable");
    assert_eq!(app.revision(), based_on);
}

#[test]
fn a_file_the_project_lacks_is_named_and_comes_back_when_it_is_picked_again() {
    let mut app = App::new();
    let picked = app.pick_golden(Format::Png);
    assert!(app.edit(&[keep(&picked), side_view(&picked)]).ok);
    app.wb.close().unwrap();
    // As after a clone that left the file out.
    std::fs::remove_file(references::folder(&app.root).join(&picked.file)).unwrap();
    std::fs::remove_dir_all(references::waiting(&app.root)).unwrap();
    app.wb.open(&app.root, AT).unwrap();
    app.wb.publish();
    assert!(app.wb.snapshot().slices.imports.files[0].missing);

    let revision = app.revision();
    let (name, bytes) = file_of(Format::Png);
    let other = app
        .pick(&name, &[bytes.as_slice(), b"\0"].concat())
        .unwrap();
    assert!(!app.wb.import_back(&other.file).unwrap());
    let again = app.pick(&name, &bytes).unwrap();
    assert!(app.wb.import_back(&again.file).unwrap());
    app.wb.publish();
    assert!(!app.wb.snapshot().slices.imports.files[0].missing);
    assert!(app.kept(&picked.file));
    // It is no change of the model.
    assert_eq!(app.revision(), revision);
}

#[test]
fn a_file_that_was_changed_counts_as_missing_and_is_mended_by_picking_it_again() {
    let mut app = App::new();
    let picked = app.pick_golden(Format::Png);
    assert!(app.edit(&[keep(&picked), side_view(&picked)]).ok);
    app.wb.close().unwrap();
    // As a tool that turns line ends, or one that syncs folders, may leave it.
    let kept = references::folder(&app.root).join(&picked.file);
    std::fs::write(&kept, b"changed").unwrap();
    std::fs::remove_dir_all(references::waiting(&app.root)).unwrap();
    app.wb.open(&app.root, AT).unwrap();
    app.wb.publish();
    assert!(app.wb.snapshot().slices.imports.files[0].missing);

    let again = app.pick_golden(Format::Png);
    assert!(app.wb.import_back(&again.file).unwrap());
    app.wb.publish();
    assert!(!app.wb.snapshot().slices.imports.files[0].missing);
    assert_eq!(std::fs::read(&kept).unwrap(), file_of(Format::Png).1);
}

#[test]
fn a_missing_file_whose_import_was_removed_comes_in_like_any_other() {
    let mut app = App::new();
    let picked = app.pick_golden(Format::Png);
    assert!(app.edit(&[keep(&picked), side_view(&picked)]).ok);
    app.wb.close().unwrap();
    std::fs::remove_file(references::folder(&app.root).join(&picked.file)).unwrap();
    std::fs::remove_dir_all(references::waiting(&app.root)).unwrap();
    app.wb.open(&app.root, AT).unwrap();
    let removed = app.edit(&[("set_blueprint", json!({ "id": "side_view" }))]);
    assert!(removed.ok, "{:?}", removed.error);

    // Nothing holds it now, so the form shows, and the folder does not get it yet.
    let again = app.pick_golden(Format::Png);
    assert!(!app.wb.import_back(&again.file).unwrap());
    assert!(!app.kept(&again.file));
    assert!(app.edit(&[keep(&again), side_view(&again)]).ok);
    let files = app.wb.snapshot().slices.imports.files;
    assert_eq!(files.len(), 1);
    assert!(!files[0].missing && app.kept(&again.file));
}

#[test]
fn a_file_of_another_kind_is_refused_before_anything_reads_it() {
    let app = App::new();
    for (name, bytes, code) in [
        ("notes.txt", b"hello".as_slice(), "import_kind"),
        ("motor.step", b"hello", "import_kind"),
        ("view.png", b"\x89PNG\r\n\x1a\nnothing", "import_broken"),
        ("drawing.pdf", b"%PDF-1.7", "import_kind"),
        // Without the worker there is no look at a model.
        ("part.stl", b"solid x", "no_geometry"),
    ] {
        assert_eq!(app.pick(name, bytes), Err(code), "{name}");
    }
}

#[test]
fn a_file_larger_than_a_project_takes_is_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("huge.step");
    std::fs::File::create(&path)
        .unwrap()
        .set_len(acw_core::reference::MAX_BYTES + 1)
        .unwrap();
    assert_eq!(imports::read(&path).unwrap_err().code, "import_bytes");
    let gone = imports::read(&dir.path().join("none.step")).unwrap_err();
    assert_eq!(gone.code, "import_unreadable");
    // Why it cannot be read names no folder of the user (NF-13).
    assert!(!gone.detail.contains("none"), "{}", gone.detail);
}

/// The ticket: "a STEP file of a motor shows at its real size, and a hole's
/// radius in it can be measured".
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_motor_from_a_step_file_has_its_real_size_and_its_holes_measure() {
    let mut app = App::with_worker();
    let picked = app.pick_golden(Format::Step);
    let found = picked.model.clone().unwrap();
    assert_eq!(found.size_mm, [28.0, 28.0, 38.0]);
    assert_eq!(found.solids, 1);

    let done = app.edit(&[new_part(), keep(&picked), motor(&picked, "motor")]);
    assert!(done.ok, "{:?}", done.error);
    let slices = app.settle();
    let mesh = &slices.meshes[0];
    assert_eq!((mesh.state, &mesh.error), (MeshState::Ready, &None));
    assert_eq!(mesh.bodies.len(), 1);
    assert!(mesh.bodies[0].standard_part);
    assert_eq!(slices.imports.files[0].parts, ["mount"]);
    // A reference is nothing to print and weighs nothing.
    assert_eq!(slices.parts[0].weight, None);

    // Its faces are named by their place in the file, and a hole's wall says
    // its radius.
    let faces = mesh.bodies[0].faces.concat();
    assert!(faces.iter().all(|name| name.starts_with("motor.face[")));
    let radii: Vec<f64> = faces
        .iter()
        .filter_map(|face| {
            let input = json!({ "part": "mount", "what": "radius", "refs": [{ "face": face }] });
            let read = app.wb.read("measure", &input, AT).unwrap();
            read.measure.get("radius_mm")?.as_f64()
        })
        .collect();
    let of = |radius: f64| radii.iter().filter(|r| (*r - radius).abs() < 1e-6).count();
    assert_eq!((of(1.5), of(14.0)), (5, 1), "{radii:?}");
}

/// What the import form sends, on the real files: a motor on its side in the
/// middle of its plate's height, and a wheel whose file is in metres.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_forms_calls_bring_the_files_in() {
    let mut app = App::with_worker();
    for (what, format) in [("motor", Format::Step), ("wheel", Format::Stl)] {
        app.pick_golden(format);
        let based_on = app.revision();
        let done = app
            .wb
            .edit_all(&by_hand(what), "Import", based_on, AT)
            .unwrap();
        assert!(done.ok, "{what}: {:?}", done.error);
        app.wb.publish();
    }
    let slices = app.settle();
    let names: Vec<&str> = slices.meshes.iter().map(|m| m.part.as_str()).collect();
    assert_eq!(names, ["mount", "reference"]);
    assert!(slices.meshes.iter().all(|m| m.state == MeshState::Ready));
}

/// The ticket: "a broken or huge file gives a message and leaves the project
/// as it was".
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_broken_file_gives_a_message_and_leaves_the_project_as_it_was() {
    let mut app = App::with_worker();
    let before = app.wb.snapshot().slices;
    let (name, whole) = file_of(Format::Step);
    let (_, stl) = file_of(Format::Stl);
    // An entity that others refer to is gone: the kernel ends the worker.
    let text = String::from_utf8(whole.clone()).unwrap();
    let torn = text.replacen("#40 =", "#999940 =", 1);
    assert_ne!(torn, text);
    for (name, bytes, code) in [
        (name.as_str(), &whole[..whole.len() / 2], "import_broken"),
        (
            "x.step",
            b"ISO-10303-21;\nHEADER;\nnothing".as_slice(),
            "import_broken",
        ),
        ("x.step", torn.as_bytes(), "import_broken"),
        ("x.stl", b"not a file of ours", "import_broken"),
        ("x.stl", &stl[..stl.len() / 2], "import_broken"),
        ("x.stl", b"solid x\nendsolid x\n", "import_empty"),
    ] {
        assert_eq!(app.pick(name, bytes), Err(code), "{name}");
    }
    app.wb.publish();
    let mut after = app.wb.snapshot().slices;
    after.rebuild = before.rebuild.clone();
    assert!(after == before);
    assert!(!references::folder(&app.root).exists());
    // The worker takes the next file.
    assert!(app.pick_golden(Format::Step).model.is_some());
}

/// The golden project opens with its imports in their places, and a sketch
/// on the motor's face still finds it.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_project_with_imports_opens_and_shows_them_at_its_scale() {
    let mut app = App::with_golden();
    let slices = app.settle();
    for mesh in &slices.meshes {
        assert_eq!(
            (mesh.state, &mesh.error),
            (MeshState::Ready, &None),
            "{}",
            mesh.part
        );
    }
    assert!(slices.imports.files.iter().all(|file| !file.missing));

    // A tyre 660 mm high in a file of metres: its radius at 1:7, then at
    // 1:10. The motor, at the size of the model, stays as it is.
    let radius = |app: &mut App| {
        let input = json!({ "part": "wheel", "feature": "tyre", "surface": "cylinder" });
        let faces = app.wb.read("find_faces", &input, AT).unwrap();
        assert!(faces.ok, "{:?}", faces.error);
        let faces = faces.measure["faces"].as_array().unwrap();
        let area = |face: &&Value| face["area_mm2"].as_f64().unwrap();
        let tread = faces.iter().max_by(|a, b| area(a).total_cmp(&area(b)));
        let face = tread.unwrap()["name"].clone();
        let input = json!({ "part": "wheel", "what": "radius", "refs": [{ "face": face }] });
        let read = app.wb.read("measure", &input, AT).unwrap();
        read.measure["radius_mm"].as_f64().unwrap()
    };
    assert!((radius(&mut app) - 330.0 / 7.0).abs() < 1e-3);
    let motor = slices
        .meshes
        .iter()
        .find(|mesh| mesh.part == "mount")
        .cloned();
    let done = app.edit(&[("set_scale", json!({ "one_to": 10 }))]);
    assert!(done.ok, "{:?}", done.error);
    let slices = app.settle();
    assert_eq!(slices.imports.one_to, 10.0);
    assert!((radius(&mut app) - 33.0).abs() < 1e-3);
    assert_eq!(
        slices
            .meshes
            .iter()
            .find(|mesh| mesh.part == "mount")
            .cloned(),
        motor
    );
    let sheet = slices.imports.blueprints[0].sheet;
    assert!((sheet.place([700.0, 220.0])[0] - 360.0).abs() < 1e-9);
}

/// ACW-156 (F-702): what the settings say a part's files come to is what
/// its exports then hold, also for a part that stands on an imported motor.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_sizes_the_settings_show_are_those_of_the_exports() {
    let mut app = App::with_golden();
    app.settle();
    let sizes = Sizes::default();
    let of = |app: &App, part: &str| -> Result<Vec<ExportSize>, &'static str> {
        let (root, request) = app.wb.to_size(part).map_err(|failure| failure.code)?;
        tauri::async_runtime::block_on(sizes.of(&app.looker, &root, &request))
            .map_err(|failure| failure.code)
    };
    let shown = of(&app, "mount").unwrap();
    assert_eq!(shown.len(), Resolution::ALL.len());
    for size in &shown {
        let done = app.edit(&[(
            "set_export_resolution",
            json!({ "resolution": size.id.name() }),
        )]);
        assert!(done.ok, "{:?}", done.error);
        for (format, bytes) in [("3mf", size.bytes.three_mf), ("stl", size.bytes.stl)] {
            let input = json!({ "part": "mount", "format": format });
            let made = app
                .wb
                .export("export", &input, "Export", false, AT)
                .unwrap();
            assert!(made.ok, "{:?}", made.error);
            assert_eq!(made.measure["triangles"], size.triangles, "{size:?}");
            assert_eq!(made.measure["bytes"], bytes, "{size:?} {format}");
        }
        assert!(size.max_error_mm <= size.id.max_error_mm(), "{size:?}");
    }
    // Asked again, the answer is the kept one: the resolution in use is no
    // part of the request.
    assert_eq!(of(&app, "mount").unwrap(), shown);
    // A part that is only a file has nothing to export.
    assert_eq!(of(&app, "wheel"), Err("export_sizes"));
    assert_eq!(of(&app, "nothing"), Err("export_sizes"));
}

/// A cover, drawn for this test: an arch 120 mm long that is widest and
/// highest in its middle, as a skin without an underside. A fin 1 mm thick
/// stands on it, and a plate 1 mm thick runs through it from side to side.
fn cover_stl() -> Vec<u8> {
    type P = [f32; 3];
    let place = |i: i32, k: i32| -> P {
        let x = i as f32 * 3.0;
        let swell = (std::f32::consts::PI * x / 120.0).sin();
        let turn = std::f32::consts::PI * k as f32 / 36.0;
        [
            x,
            (20.0 + 12.0 * swell) * turn.cos(),
            (18.0 + 8.0 * swell) * turn.sin(),
        ]
    };
    let mut triangles: Vec<[P; 3]> = Vec::new();
    let mut quad = |a: P, b: P, c: P, d: P| triangles.extend([[a, b, c], [a, c, d]]);
    for i in 0..40 {
        for k in 0..36 {
            quad(
                place(i, k),
                place(i + 1, k),
                place(i + 1, k + 1),
                place(i, k + 1),
            );
        }
    }
    for ([x0, y0, z0], [x1, y1, z1]) in [
        ([60.0, -0.5, 20.0], [100.0, 0.5, 45.0]),
        ([40.0, -60.0, 10.0], [70.0, 60.0, 11.0]),
    ] {
        quad([x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]);
        quad([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]);
        quad([x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]);
        quad([x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]);
        quad([x0, y0, z0], [x0, y1, z0], [x0, y1, z1], [x0, y0, z1]);
        quad([x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]);
    }
    let mut bytes = vec![0; 80];
    bytes.extend(u32::try_from(triangles.len()).unwrap().to_le_bytes());
    for triangle in triangles {
        bytes.extend([0; 12]);
        bytes.extend(triangle.iter().flatten().flat_map(|c| c.to_le_bytes()));
        bytes.extend([0; 2]);
    }
    bytes
}

/// F-704, F-101, F-709: a body of our own over a model the user brought in,
/// with the real worker. It is hollow and open underneath, follows the model
/// without its fin and its plate, and stays when the model goes.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_hollow_body_is_laid_over_a_model_and_stays_without_it() {
    let mut app = App::with_worker();
    let picked = app.pick("cover.stl", &cover_stl()).unwrap();
    let mut import = motor(&picked, "model");
    import.1["origin"] = json!("file");
    assert!(app.edit(&[new_part(), keep(&picked), import]).ok);

    let over = json!({ "part": "mount", "id": "skin", "over": "model", "along": "X",
        "intent": "The outside of the cover", "flat_at_mm": 1, "wall_mm": 1.6 });
    let done = app.edit(&[("add_body_over", over)]);
    assert!(done.ok, "{:?}", done.error);
    assert!(done.warnings.is_empty(), "{:?}", done.warnings);
    let mm = |key: &str| done.measure[key].as_f64().unwrap();
    assert_eq!(done.measure["body"], "main");
    // From end to end in twenty steps, and three walls the finest detail.
    assert_eq!(done.measure["section_count"], 21);
    assert_eq!((mm("from_mm"), mm("to_mm")), (0.0, 120.0));
    assert_eq!(mm("detail_mm"), 4.8);
    // The arch alone, 64 mm wide and 26 mm high in its middle. The fin stood
    // 19 mm above it and the plate 28 mm beside it on either side.
    let size = &done.measure["bbox_mm"]["size"];
    for (i, mm) in [(0, 120.0), (1, 64.0), (2, 25.0)] {
        let is = size[i].as_f64().unwrap();
        assert!((is - mm).abs() < 1.5, "{size}");
    }
    assert!(mm("off_mm") < 0.1, "{:?}", done.measure);
    assert!(mm("most_off_mm") < 1.5, "{:?}", done.measure);
    // A shell of 1.6 mm over about 10,000 mm², and nothing underneath.
    assert!((14_000.0..18_000.0).contains(&mm("volume_mm3")));

    // The body keeps its shape without the model, and the file is known for
    // its license alone: nobody asks for it when it is gone.
    let gone = app.edit(&[("delete_feature", json!({ "part": "mount", "id": "model" }))]);
    assert!(gone.ok, "{:?}", gone.error);
    let volume = |measure: &Value| measure["volume_mm3"].as_f64().unwrap();
    let was = volume(&Value::Object(done.measure.clone()));
    assert!((volume(&Value::Object(gone.measure)) - was).abs() < 1e-6);
    std::fs::remove_file(references::folder(&app.root).join(&picked.file)).unwrap();
    app.open_again();
    let slices = app.settle();
    let file = &slices.imports.files[0];
    assert_eq!(
        (file.missing, &file.parts[..]),
        (false, &["mount".to_string()][..])
    );
    assert_eq!(slices.meshes[0].state, MeshState::Ready);
}

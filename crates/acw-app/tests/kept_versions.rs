//! ACW-134 (F-114, F-209, D-03): kept versions and variants, as the window
//! has them: the list, the comparison, going back, changing over, and the
//! version of a print.
//!
//! The tests that build a model need the geometry worker's Python, named by
//! `ACW_PYTHON` (see `rebuild.rs`).

// Tests may unwrap (.claude/rules/rust.md).
#![allow(clippy::unwrap_used, clippy::expect_used)]

// The other tests use the rest of it.
#[allow(dead_code)]
mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use acw_app::geometry::{session, worker_spec};
use acw_app::turn::Halt;
use acw_app::versions::{Also, Held, VersionView, VersionsView};
use acw_app::workbench::{EditResult, Slices, Workbench};
use acw_store::versions::Reason;
use acw_tools::{ErrorCode, Geometry, ToolError};
use common::golden;
use serde_json::{Value, json};

/// A clock of the test's own: each call comes ten seconds after the last.
struct Clock(u32);

impl Clock {
    fn tick(&mut self) -> String {
        self.0 += 10;
        let (minutes, seconds) = (self.0 / 60, self.0 % 60);
        format!("2026-12-27T10:{minutes:02}:{seconds:02}Z")
    }
}

/// A stand-in for the geometry worker: every part rebuilds, to one block,
/// while the worker is not `down`.
#[derive(Clone, Default)]
struct Blocks {
    down: Arc<AtomicBool>,
}

impl Geometry for Blocks {
    fn rebuild_part(&mut self, _: &Value) -> Result<Value, ToolError> {
        if self.down.load(Ordering::Relaxed) {
            return Err(ToolError::new(ErrorCode::WorkerCrashed, "it died"));
        }
        Ok(json!({ "bodies": { "main": {
            "volume_mm3": 1000.0,
            "bbox_mm": { "min": [0.0, 0.0, 0.0], "max": [20.0, 10.0, 5.0] },
        } } }))
    }
}

fn blocks(worker: Blocks) -> Workbench {
    let mut wb = Workbench::new();
    wb.set_geometry(Arc::new(move |_: &Path| Box::new(worker.clone())));
    wb
}

/// The golden nose cone, open in the app.
struct App {
    wb: Workbench,
    root: PathBuf,
    clock: Clock,
    _dir: tempfile::TempDir,
}

impl App {
    /// With a stand-in for the geometry worker, for which every part is a
    /// block.
    fn new() -> Self {
        Self::with(blocks(Blocks::default()))
    }

    /// With the real one.
    fn with_worker() -> Self {
        let python = std::env::var_os("ACW_PYTHON").expect("set ACW_PYTHON to the worker's Python");
        let mut spec = worker_spec(PathBuf::from(python), None);
        // The first rebuild waits for the kernel to load.
        spec.call_limit = Duration::from_secs(180);
        let (_, make) = session(spec, 1, Halt::default());
        let mut wb = Workbench::new();
        wb.set_geometry(make);
        Self::with(wb)
    }

    fn with(wb: Workbench) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Räder & Flügel");
        common::copy_dir(&golden("shells"), &root);
        let mut app = Self {
            wb,
            root,
            clock: Clock(0),
            _dir: dir,
        };
        let at = app.clock.tick();
        app.wb.open(&app.root, &at).unwrap();
        app.wb.publish();
        app
    }

    /// The app is closed and started again.
    fn restart(&mut self) {
        self.wb.close().unwrap();
        self.wb.publish();
        assert_eq!(self.versions(), VersionsView::default());
        let at = self.clock.tick();
        self.wb.open(&self.root, &at).unwrap();
        self.wb.publish();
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

    fn slices(&self) -> Slices {
        self.wb.snapshot().slices
    }

    fn versions(&self) -> VersionsView {
        self.slices().versions
    }

    fn revision(&self) -> u64 {
        self.slices().project.unwrap().revision
    }

    fn try_edit(&mut self, tool: &str, input: &Value) -> EditResult {
        let (based_on, at) = (self.revision(), self.clock.tick());
        let done = self.wb.edit(tool, input, tool, true, based_on, &at);
        self.wb.publish();
        done.unwrap()
    }

    fn edit(&mut self, tool: &str, input: Value) -> EditResult {
        let done = self.try_edit(tool, &input);
        assert!(done.ok, "{tool} {input}: {:?}", done.error);
        done
    }

    fn set(&mut self, name: &str, value: &str) {
        self.edit("set_parameter", json!({ "name": name, "value": value }));
    }

    /// The project is made for a printer and a filament.
    fn for_a_printer(&mut self) {
        let input = json!({ "printer": "bambu-lab-p1s", "material": "pla" });
        self.edit("set_target", input);
    }

    /// The expression of the parameter `name`.
    fn value(&self, name: &str) -> String {
        let parameters = self.slices().parameters;
        let of = |p: &&acw_app::workbench::ParameterView| p.name == name;
        parameters.iter().find(of).unwrap().expression.clone()
    }

    /// Keeps the project under `name`, and answers the version's id.
    fn keep(&mut self, name: &str) -> String {
        let at = self.clock.tick();
        self.wb.version_keep(name, &at).unwrap();
        self.wb.publish();
        self.versions().versions[0].id.clone()
    }

    fn named(&self, name: &str) -> VersionView {
        let versions = self.versions().versions;
        let of = |v: &&VersionView| v.name.as_deref() == Some(name);
        versions.iter().find(of).unwrap().clone()
    }

    fn compare(&mut self, id: &str) {
        let at = self.clock.tick();
        self.wb.version_compare(id, &at).unwrap();
        self.wb.publish();
    }

    /// Goes back to the version that is compared.
    fn accept(&mut self) {
        let at = self.clock.tick();
        self.wb.version_accept("Go back", &at).unwrap();
        self.wb.publish();
    }

    /// The variants by name, each with whether it is open.
    fn variants(&self) -> Vec<(Option<String>, bool)> {
        let variants = self.versions().variants.into_iter();
        variants.map(|v| (v.name, v.open)).collect()
    }

    /// The export `tool` writes of the nose, by its name in the project.
    fn export(&mut self, tool: &str, input: &Value) -> (String, Vec<u8>) {
        let at = self.clock.tick();
        let done = self.wb.export(tool, input, "Export", true, &at).unwrap();
        self.wb.publish();
        assert!(done.ok, "{:?}", done.error);
        let file = done.measure["file"].as_str().unwrap().to_string();
        let bytes = std::fs::read(self.root.join(&file)).unwrap();
        (file, bytes)
    }
}

/// Every file of the kept versions, with its bytes.
fn files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut all = BTreeMap::new();
    let mut folders = vec![root.join("versions")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                all.insert(path.clone(), std::fs::read(path).unwrap());
            }
        }
    }
    all
}

fn printed(result: &str) -> Value {
    json!({ "part": "nose", "result": result })
}

#[test]
fn a_version_is_kept_by_name_and_compared_without_a_change() {
    let mut app = App::new();
    assert_eq!(app.versions(), VersionsView::default());
    let first = app.keep("  Before the wings ");
    let kept = app.named("Before the wings");
    assert_eq!(kept.reason, Some(Reason::Kept));
    assert!(kept.same);
    app.set("nose_l", "110 mm");
    app.edit("set_scale", json!({ "one_to": 8 }));
    assert!(!app.named("Before the wings").same);

    let before = app.revision();
    app.compare(&first);
    let slices = app.slices();
    let comparing = slices.versions.comparing.unwrap();
    assert_eq!(
        (comparing.id.as_str(), &*comparing.also),
        (&*first, &[Also::Scale][..])
    );
    let preview = slices.preview.unwrap();
    let length = &preview.parameters[0];
    assert_eq!(length.name, "nose_l");
    let shown = |v: &Option<_>| {
        let v: &acw_app::preview::Valued = v.as_ref().unwrap();
        v.expression.clone()
    };
    assert_eq!(shown(&length.before), "110 mm");
    assert_eq!(shown(&length.after), "90 mm");
    // The project is as it was, and no edit goes past the comparison.
    assert_eq!(app.revision(), before);
    assert_eq!(app.value("nose_l"), "110 mm");
    let input = json!({ "name": "nose_l", "value": "120 mm" });
    let refused = app.wb.edit(
        "set_parameter",
        &input,
        "x",
        false,
        before,
        "2026-12-27T11:00:00Z",
    );
    assert_eq!(refused.unwrap_err().code, "version_waiting");
    let undo = app.wb.undo(before, "2026-12-27T11:00:00Z").unwrap_err();
    assert_eq!(undo.code, "version_waiting");

    let at = app.clock.tick();
    app.wb.version_back(&at).unwrap();
    app.wb.publish();
    let slices = app.slices();
    assert_eq!(slices.versions.comparing, None);
    assert!(slices.preview.is_none());
    assert_eq!((app.revision(), &*app.value("nose_l")), (before, "110 mm"));
    app.set("nose_l", "120 mm");
}

/// F-209: what going back takes the place of is kept, and undo has it too.
#[test]
fn going_back_is_one_step_and_keeps_what_it_replaces() {
    let mut app = App::new();
    let first = app.keep("First");
    app.set("nose_l", "110 mm");
    app.set("wall_t", "2 mm");
    app.compare(&first);
    app.accept();
    assert_eq!(
        (&*app.value("nose_l"), &*app.value("wall_t")),
        ("90 mm", "1.6 mm")
    );
    let versions = app.versions().versions;
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0].reason, Some(Reason::Replaced));
    assert!(versions[1].same && !versions[0].same);

    let (based_on, at) = (app.revision(), app.clock.tick());
    app.wb.undo(based_on, &at).unwrap();
    app.wb.publish();
    assert_eq!(
        (&*app.value("nose_l"), &*app.value("wall_t")),
        ("110 mm", "2 mm")
    );
    assert!(app.versions().versions[0].same);

    // A version holds this state already, so none more is made.
    app.compare(&first);
    app.accept();
    assert_eq!(app.versions().versions.len(), 2);
    app.restart();
    assert_eq!(app.value("nose_l"), "90 mm");
    let replaced = app.versions().versions[0].id.clone();
    app.compare(&replaced);
    app.accept();
    assert_eq!(
        (&*app.value("nose_l"), &*app.value("wall_t")),
        ("110 mm", "2 mm")
    );
}

#[test]
fn variants_are_changed_over_and_the_versions_they_are_in_stay() {
    let mut app = App::new();
    app.edit("start_variant", json!({ "name": "Long" }));
    let original = app.versions().versions[0].clone();
    assert_eq!(original.reason, Some(Reason::Left));
    assert_eq!(original.held, Some(Held::Variant));
    app.set("nose_l", "130 mm");
    let long = |open: bool| vec![(None, !open), (Some("Long".into()), open)];
    assert_eq!(app.variants(), long(true));

    app.edit("open_variant", json!({}));
    assert_eq!(
        (app.variants(), &*app.value("nose_l")),
        (long(false), "90 mm")
    );
    let left = app.versions().versions[0].clone();
    assert_eq!(left.variant.as_deref(), Some("Long"));
    let at = app.clock.tick();
    let refused = app.wb.version_delete(&left.id, &at).unwrap_err();
    assert_eq!(refused.code, "version_held");

    // An open one that nothing changed makes no version more.
    app.edit("open_variant", json!({ "variant": "long" }));
    assert_eq!(app.value("nose_l"), "130 mm");
    assert_eq!(app.versions().versions.len(), 2);
    // Undo can still open the original, so its version stays.
    app.edit("open_variant", json!({}));
    app.edit(
        "change_variant",
        json!({ "variant": "long", "remove": true }),
    );
    assert!(app.variants().is_empty());
    assert_eq!(app.versions().versions[0].held, Some(Held::Undo));
    app.restart();
    assert_eq!(app.versions().versions[0].held, None);
    let id = app.versions().versions[0].id.clone();
    app.wb.version_delete(&id, "2026-12-27T11:00:00Z").unwrap();
    app.wb.publish();
    assert_eq!(app.versions().versions.len(), 1);
}

#[test]
fn a_call_that_is_refused_keeps_nothing() {
    let mut app = App::new();
    app.edit("start_variant", json!({ "name": "Long" }));
    app.set("nose_l", "130 mm");
    let before = files(&app.root);
    for (tool, input) in [
        ("start_variant", json!({ "name": "long" })),
        ("open_variant", json!({ "variant": "wide" })),
        ("open_version", json!({ "version": "2020-01-01T00-00-00Z" })),
        ("record_print", json!({ "part": "wing", "result": "ok" })),
    ] {
        assert!(!app.try_edit(tool, &input).ok, "{tool}");
        assert_eq!(files(&app.root), before, "{tool}");
    }
}

/// F-114: a printed part's version is kept by itself.
#[test]
fn a_print_keeps_its_version_and_a_second_one_shares_it() {
    let mut app = App::new();
    app.for_a_printer();
    let done = app.edit("record_print", printed("ok"));
    assert!(done.warnings.is_empty(), "{:?}", done.warnings);
    app.edit("record_print", printed("failed"));
    let versions = app.versions().versions;
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].reason, Some(Reason::Printed));
    assert_eq!(versions[0].printed, ["Nose"]);
    // One the user kept takes the print too.
    app.set("nose_l", "110 mm");
    app.keep("Longer");
    app.edit("record_print", printed("ok"));
    assert_eq!(app.versions().versions.len(), 2);
    assert_eq!(app.named("Longer").printed, ["Nose"]);
}

/// An undo gives the id of a print free, so the next one takes it: a version
/// must not claim what was printed later from another.
#[test]
fn a_print_that_was_undone_leaves_its_version() {
    let mut app = App::new();
    app.for_a_printer();
    app.keep("Short");
    app.edit("record_print", printed("ok"));
    assert_eq!(app.named("Short").printed, ["Nose"]);
    let (based_on, at) = (app.revision(), app.clock.tick());
    app.wb.undo(based_on, &at).unwrap();
    app.wb.publish();
    assert!(app.named("Short").printed.is_empty());
    app.set("nose_l", "110 mm");
    app.keep("Long");
    app.edit("record_print", printed("ok"));
    assert_eq!(app.named("Long").printed, ["Nose"]);
    assert!(app.named("Short").printed.is_empty());
}

/// The version that holds a design was changed from outside, as by a program
/// that formats JSON: the design must not be left in one nobody can open.
#[test]
fn a_design_is_never_left_in_a_version_that_does_not_open() {
    let mut app = App::new();
    let first = app.keep("First");
    let length = app.value("nose_l");
    for (path, bytes) in files(&app.root) {
        if path.parent().unwrap().ends_with("parts") {
            std::fs::write(path, [&bytes[..], b"\n"].concat()).unwrap();
        }
    }
    app.edit("start_variant", json!({ "name": "Long" }));
    assert_eq!(app.versions().versions.len(), 2);
    let left = app.versions().variants[0].version.clone().unwrap();
    assert_ne!(left, first);
    app.set("nose_l", "110 mm");
    app.edit("open_variant", json!({}));
    assert_eq!(app.value("nose_l"), length);
}

/// A worker that died says nothing about the version: the next try may do.
#[test]
fn a_comparison_that_fails_does_not_blame_the_version() {
    let worker = Blocks::default();
    let mut app = App::with(blocks(worker.clone()));
    let first = app.keep("First");
    app.set("nose_l", "110 mm");
    let before = app.revision();
    app.restart();
    worker.down.store(true, Ordering::Relaxed);
    let at = app.clock.tick();
    let failed = app.wb.version_compare(&first, &at).unwrap_err();
    assert_eq!(failed.code, "compare_failed", "{}", failed.detail);
    let gone = app.wb.version_compare("2020-01-01T00-00-00Z", &at);
    assert_eq!(gone.unwrap_err().code, "version_unreadable");
    app.wb.publish();
    assert_eq!(app.versions().comparing, None);
    assert_eq!(app.value("nose_l"), "110 mm");
    worker.down.store(false, Ordering::Relaxed);
    app.compare(&first);
    app.accept();
    assert_ne!(app.value("nose_l"), "110 mm");
    assert!(app.revision() > before);
}

/// The print happened, so it is recorded also when the disk is full.
#[test]
fn a_print_counts_when_its_version_cannot_be_kept() {
    let mut app = App::new();
    app.for_a_printer();
    // A file where the folder belongs refuses every version.
    std::fs::write(app.root.join("versions"), b"").unwrap();
    let done = app.edit("record_print", printed("ok"));
    let codes: Vec<&str> = done.warnings.iter().map(|w| w.code.as_str()).collect();
    assert_eq!(codes, ["VERSION_NOT_KEPT"]);
    // Leaving a design no version holds would lose it.
    let (based_on, at) = (app.revision(), app.clock.tick());
    let input = json!({ "name": "Long" });
    let refused = app
        .wb
        .edit("start_variant", &input, "x", true, based_on, &at);
    assert_eq!(refused.unwrap_err().code, "version_not_kept");
    let failed = app.wb.version_keep("Now", &at).unwrap_err();
    assert_eq!(failed.code, "version_not_kept");
}

/// A crash while a version is kept (done when, c): what was half written is
/// no version, and neither the project nor the versions before lose a thing.
#[test]
fn a_crash_while_a_version_is_kept_loses_neither_state() {
    let mut app = App::new();
    let first = app.keep("First");
    app.set("nose_l", "110 mm");
    app.keep("Second");
    let second = app
        .root
        .join("versions")
        .join(format!("{}.json", app.named("Second").id));
    // As the crash leaves it: the parts are there and the version is not.
    let whole = std::fs::read(&second).unwrap();
    std::fs::remove_file(&second).unwrap();
    std::fs::write(second.with_extension("json.tmp"), &whole[..whole.len() / 2]).unwrap();
    // The app is gone without closing the project.
    drop(std::mem::replace(&mut app.wb, blocks(Blocks::default())));
    app.wb.open(&app.root, "2026-12-27T11:00:00Z").unwrap();
    app.wb.publish();
    if app.slices().recovery.is_some() {
        app.wb.recover(true, "2026-12-27T11:00:00Z").unwrap();
        app.wb.publish();
    }
    assert_eq!(app.value("nose_l"), "110 mm");
    let versions = app.versions().versions;
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].error, None);
    app.compare(&first);
    app.accept();
    assert_eq!(app.value("nose_l"), "90 mm");
}

/// Done when, a: two variants of a nose cone are made, compared and one is
/// kept, with the app started again in between.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn two_variants_of_a_nose_cone_are_compared_and_one_is_kept() {
    let mut app = App::with_worker();
    app.edit("start_variant", json!({ "name": "Long and thin" }));
    app.set("nose_l", "130 mm");
    app.set("nose_h", "38 mm");
    app.edit(
        "start_variant",
        json!({ "name": "Short", "from": app.versions().versions[0].id }),
    );
    app.set("nose_l", "70 mm");
    app.restart();
    assert_eq!(
        app.variants(),
        [
            (None, false),
            (Some("Long and thin".into()), false),
            (Some("Short".into()), true)
        ]
    );
    app.settle();

    // The short one is open; the long one is held against it.
    let long = app.versions().variants[1].version.clone().unwrap();
    app.compare(&long);
    let slices = app.settle();
    let preview = slices.preview.unwrap();
    let names: Vec<&str> = preview.parameters.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["nose_h", "nose_l"]);
    let nose = preview.parts.iter().find(|p| p.part == "nose").unwrap();
    let height = |part: &Option<acw_app::preview::Measured>| part.as_ref().unwrap().size_mm[2];
    let (now, then) = (height(&nose.before), height(&nose.after));
    assert!(
        (now - 70.0).abs() < 0.01 && (then - 130.0).abs() < 0.01,
        "{now} {then}"
    );
    // The view has the other one's ghost, and its checks are there.
    assert!(
        preview
            .meshes
            .iter()
            .any(|m| m.part == "nose" && m.error.is_none())
    );
    assert!(preview.checks.iter().any(|c| c.part == "nose"));

    // The long one wins: it goes into the original, and the others go.
    let at = app.clock.tick();
    app.wb.version_back(&at).unwrap();
    app.wb.publish();
    app.edit("open_variant", json!({}));
    app.compare(&long);
    app.accept();
    for gone in ["long_and_thin", "short"] {
        app.edit("change_variant", json!({ "variant": gone, "remove": true }));
    }
    app.restart();
    assert!(app.variants().is_empty());
    assert_eq!(
        (&*app.value("nose_l"), &*app.value("nose_h")),
        ("130 mm", "38 mm")
    );
}

/// Done when, b: a printed version from ten edits ago opens and exports the
/// same files.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_printed_version_from_ten_edits_ago_exports_the_same_file() {
    let mut app = App::with_worker();
    let exports = [
        ("export_slicer_3mf", json!({ "part": "nose" })),
        ("export", json!({ "part": "nose", "format": "stl" })),
        ("export", json!({ "part": "nose", "format": "step" })),
    ];
    app.for_a_printer();
    app.set("nose_l", "93.7 mm");
    app.edit("set_export_resolution", json!({ "resolution": "standard" }));
    let was: Vec<_> = exports
        .iter()
        .map(|(tool, input)| app.export(tool, input))
        .collect();
    app.edit("record_print", printed("ok"));
    for edit in 0..10 {
        app.set("nose_l", &format!("{} mm", 80 + edit));
    }
    app.edit("set_export_resolution", json!({ "resolution": "coarse" }));
    std::fs::remove_dir_all(app.root.join("exports")).unwrap();
    app.restart();

    let of = app.versions().versions[0].clone();
    assert_eq!(
        (of.reason, &*of.printed),
        (Some(Reason::Printed), &["Nose".to_string()][..])
    );
    app.compare(&of.id);
    app.accept();
    let again: Vec<_> = exports
        .iter()
        .map(|(tool, input)| app.export(tool, input))
        .collect();
    for (was, again) in was.iter().zip(&again) {
        assert_eq!(was.0, again.0);
        assert!(was.1 == again.1, "{} is another file", was.0);
    }
}

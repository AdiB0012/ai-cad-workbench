//! The files the user brings into the open project (F-700, F-701, F-704,
//! F-709, F-103; architecture, "Files brought in").
//!
//! The user picks a file in the system's dialog. The core reads it, puts a
//! copy into the project's `.cache/import/` and looks at it: a model or a
//! drawing on the second geometry worker, whose crash or time-out costs the
//! project nothing, and an image here. Only then does the window show the
//! form, which asks where the file comes from and where it goes. Nothing of
//! the project changes before the user adds it.
//!
//! The file's name, its source and its license are text from outside: the
//! window shows them, and no model reads them (NF-12).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use acw_agent::context::image_size;
use acw_core::ProjectState;
use acw_core::blueprint::{Blueprint, Sheet};
use acw_core::graph::Traced;
use acw_core::reference::{self, Format, MAX_AREA, MAX_BYTES, MAX_PIXELS};
use acw_store::references;
use acw_tools::geometry::guided::Kept;
use acw_tools::traced::{self, Line};
use acw_workers::{Supervisor, WorkerError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::geometry::{CHECKS, KERNEL_WAIT, Kernel, OUTLINES, files_dirs, kernel_state};
use crate::workbench::Failure;

/// The worker's method that says what a file with a model holds.
pub const LOOK: &str = "read_import";

/// How long a file may take to read. A rebuild has 60 seconds, and one with
/// the file in it reads it too: what fits here leaves room for the part.
pub const LOOK_LIMIT: Duration = Duration::from_secs(45);

/// How often a look that another call's stop ended is tried again: a print
/// check nobody needs any more stops whatever the second worker does.
const LOOKS: u32 = 5;

/// The extensions the file dialog offers.
pub const EXTENSIONS: [&str; 11] = [
    "step", "stp", "stl", "3mf", "obj", "svg", "dxf", "png", "jpg", "jpeg", "webp",
];

/// A file the user picked, as the form shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Picked {
    /// Its name in the project: the SHA-256 of its bytes and what it is.
    pub file: String,
    /// What it is called on the user's disk, without the folder.
    pub name: String,
    pub bytes: u64,
    /// An image's width and height.
    pub size_px: Option<[u32; 2]>,
    /// What a file with a model holds.
    pub model: Option<Model>,
    /// The outlines of an SVG or DXF file.
    pub drawing: Option<Drawing>,
    /// It is a file the project lists and did not have: it is back in its
    /// place, and there is nothing left to ask.
    pub restored: bool,
}

/// What a file with a model holds, at the size its numbers say.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Model {
    /// Along the file's own X, Y and Z. An STL or OBJ file has no unit: this
    /// takes its numbers for millimetres.
    pub size_mm: [f64; 3],
    pub solids: u64,
    pub faces: u64,
    pub triangles: u64,
}

/// The closed outlines of an SVG or DXF file as the worker found them, which
/// `add_drawing@1` puts into a sketch (F-701).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Drawing {
    /// How wide and how high they are, in the units of the file.
    pub size: [f64; 2],
    /// The same without the outline that goes round all others, where there is
    /// one.
    pub inside: Option<[f64; 2]>,
    /// How long a unit of the file is in mm, where the file says so.
    pub unit_mm: Option<f64>,
    /// How many lines, arcs and circles they are made of.
    pub curves: u64,
    /// Each of them, as a sketch keeps it (`acw_core::graph::Drawing`).
    pub loops: Vec<String>,
    /// What cannot be used and still has a place, such as an open line, for
    /// the picture.
    pub left: Vec<String>,
    /// How many things of each kind cannot be used, such as `text`.
    pub left_out: BTreeMap<String, u64>,
}

/// What the project brought in, for the window.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ImportsView {
    /// How large the project is beside the real thing: 7 for 1:7 (F-103).
    pub one_to: f64,
    /// Whether a size of the model follows it, so that another one moves more
    /// than what was brought in.
    pub followed: bool,
    pub files: Vec<FileView>,
    pub blueprints: Vec<BlueprintView>,
    /// The lines the user traced on them, by part.
    pub traces: Vec<TraceView>,
}

impl Default for ImportsView {
    fn default() -> Self {
        Self {
            one_to: 1.0,
            followed: false,
            files: Vec::new(),
            blueprints: Vec::new(),
            traces: Vec::new(),
        }
    }
}

/// A file of `references.lock` (F-709).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FileView {
    pub file: String,
    pub name: String,
    pub bytes: u64,
    pub size_px: Option<[u32; 2]>,
    pub source: Option<String>,
    pub license: Option<String>,
    pub may_share: bool,
    /// The project's folder lacks it, as after a clone of one that leaves
    /// out what may not be passed on.
    pub missing: bool,
    /// The parts that hold an import of it.
    pub parts: Vec<String>,
}

/// A blueprint, with where its image lies (F-700).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BlueprintView {
    pub id: String,
    /// Its values as `set_blueprint@1` takes them.
    pub blueprint: Blueprint,
    pub sheet: Sheet,
}

/// A line the user traced on a blueprint: an edge of a body (F-700, F-101).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TraceView {
    pub part: String,
    /// Its sketch.
    pub feature: String,
    pub edge: Traced,
    /// The blueprint to draw it anew on: one with the image it was traced on,
    /// in its plane. None once that is gone.
    pub blueprint: Option<String>,
    /// The places it runs through, in pixels of that image.
    pub points_px: Vec<[f64; 2]>,
    /// Places all along it, in the part, to draw it by.
    pub curve_mm: Vec<[f64; 3]>,
    /// The bodies that follow it.
    pub bodies: Vec<TracedBody>,
    /// Whether a body has its shape from it. One in the front view gives the
    /// sections their outline, so no distance belongs to it.
    pub followed: bool,
}

/// How near a body stays to a line it follows.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TracedBody {
    /// Its loft.
    pub feature: String,
    /// The largest distance between the two.
    pub off_mm: f64,
    /// Where on the line that is.
    pub at_mm: [f64; 3],
}

/// The slice of `model`, whose folder lacks the files `missing` and whose
/// traced lines are `traces`.
pub fn view(
    model: &ProjectState,
    followed: bool,
    missing: &BTreeSet<String>,
    traces: Vec<TraceView>,
) -> ImportsView {
    // Most projects bring in no file, and then no part is looked through.
    let parts = model
        .part_ids()
        .filter(|_| model.references().next().is_some());
    let holds: Vec<(&str, Vec<&str>)> = parts
        .map(|part| (part, acw_tools::references::imported(model, part)))
        .collect();
    ImportsView {
        one_to: model.one_to(),
        followed,
        files: model
            .references()
            .map(|(file, known)| FileView {
                file: file.to_string(),
                name: known.name.clone(),
                bytes: known.bytes,
                size_px: known.pixels,
                source: known.source.clone(),
                license: known.license.clone(),
                may_share: known.may_share,
                missing: missing.contains(file) && acw_tools::references::is_shown(model, file),
                parts: holds
                    .iter()
                    .filter(|(_, files)| files.contains(&file))
                    .map(|(part, _)| (*part).to_string())
                    .collect(),
            })
            .collect(),
        blueprints: blueprints(model),
        traces,
    }
}

/// The lines traced in `model`, each with its part.
pub fn lines(model: &ProjectState) -> Vec<(String, Line)> {
    let of = |part| {
        let lines = traced::lines(model, part).into_iter();
        lines.map(move |line| (part.to_owned(), line))
    };
    model.part_ids().flat_map(of).collect()
}

/// The `lines` of `model` for the window. `kept` says how near the lofts of a
/// part stay to theirs, as its rebuild measured it.
pub fn traces<'k>(
    model: &ProjectState,
    lines: &[(String, Line)],
    kept: impl Fn(&str) -> &'k [Kept],
) -> Vec<TraceView> {
    if lines.is_empty() {
        return Vec::new();
    }
    let sheets = blueprints(model);
    let trace = |(part, line): &(String, Line)| {
        let sheet = sheets.iter().find(|sheet| {
            let laid = &sheet.blueprint;
            line.file.as_deref() == Some(&laid.file) && line.plane == laid.plane
        });
        let pixels = sheet.map(|sheet| {
            let on = |at: &[f64; 2]| sheet.sheet.pixel(line.place(*at));
            line.points.iter().map(on).collect()
        });
        let bodies = kept(part).iter().filter(|kept| kept.line == line.feature);
        let bodies = bodies.filter_map(|kept| {
            Some(TracedBody {
                feature: kept.feature.clone(),
                off_mm: kept.off_mm,
                at_mm: line.beside(kept.side, kept.at_mm)?,
            })
        });
        TraceView {
            part: part.clone(),
            feature: line.feature.clone(),
            edge: line.edge,
            blueprint: sheet.map(|sheet| sheet.id.clone()),
            points_px: pixels.unwrap_or_default(),
            curve_mm: line.curve.iter().map(|at| line.place(*at)).collect(),
            bodies: bodies.collect(),
            followed: line.followed,
        }
    };
    lines.iter().map(trace).collect()
}

/// The blueprints of `model`, each with where its image lies.
pub fn blueprints(model: &ProjectState) -> Vec<BlueprintView> {
    model
        .blueprints()
        .map(|(id, blueprint)| BlueprintView {
            id: id.to_string(),
            blueprint: blueprint.clone(),
            sheet: blueprint.sheet(model.scale()),
        })
        .collect()
}

/// Brings `references/` of the project at `root` in line with the files its
/// lock lists, and says which of them it lacks. A folder that cannot be read
/// says so in the log and lacks what is not seen in it. What a kept version
/// uses stays too, so going back to it finds the file (F-114).
pub fn missing(root: &Path, listed: &BTreeSet<String>) -> BTreeSet<String> {
    match references::tidy(root, listed) {
        Ok(missing) => missing.into_iter().collect(),
        Err(err) => {
            crate::report!("the files the project brought in are not tidied: {err}");
            let listed = listed.iter().map(String::as_str);
            let missing = references::missing(root, listed);
            missing.into_iter().map(str::to_string).collect()
        }
    }
}

/// The files that `calls` bring into the project and it does not list yet:
/// what an import or a blueprint uses, and the photo of a print (F-907). A
/// photo that a record names already is among them where the project at
/// `root` has it, such as one the user picked again after a clone.
pub fn brought<'c>(
    root: &Path,
    calls: impl Iterator<Item = (&'c str, &'c Value)>,
    model: &ProjectState,
) -> Vec<&'c str> {
    let photos: BTreeSet<&str> = photos(model).collect();
    let is_there = |file: &str| references::read(root, file).is_ok_and(|bytes| bytes.is_some());
    calls
        .filter_map(|(tool, input)| match tool {
            "keep_reference" => input.get("file"),
            "record_print" => input.get("failure")?.get("photo"),
            "report_failure" => input.get("photo"),
            _ => None,
        })
        .filter_map(Value::as_str)
        .filter(|file| model.reference(file).is_none())
        .filter(|file| !photos.contains(file) || is_there(file))
        .collect()
}

/// The photos of the project's print records (F-907).
pub fn photos(model: &ProjectState) -> impl Iterator<Item = &str> {
    model
        .prints()
        .filter_map(|(_, print)| print.failure.as_ref()?.photo.as_deref())
}

/// Puts `files` into `references/` before the edit that uses them runs, so
/// its rebuild and a crash after it find them. The answer names those that
/// were not there yet, which go back when the edit is refused.
pub fn keep(root: &Path, files: &[&str]) -> Result<Vec<String>, Failure> {
    let mut kept: Vec<String> = Vec::new();
    for file in files {
        match references::keep(root, file) {
            Ok(true) => kept.push((*file).to_string()),
            Ok(false) => {}
            Err(err) => {
                put_back(root, &kept);
                return Err(Failure::new("import_unreadable", err.to_string()));
            }
        }
    }
    Ok(kept)
}

/// Takes what [`keep`] put there out again.
pub fn put_back(root: &Path, kept: &[String]) {
    for file in kept {
        if let Err(err) = references::put_back(root, file) {
            // The next time the project opens it goes (`references::tidy`).
            crate::report!("a file that was not imported stays for now: {err}");
        }
    }
}

/// The file at `path` with the name the window shows. One that is larger
/// than a project takes is not read (F-700).
pub fn read(path: &Path) -> Result<(String, Vec<u8>), Failure> {
    let io = |err: std::io::Error| Failure::new("import_unreadable", err.kind().to_string());
    let name = path
        .file_name()
        .and_then(|n| reference::tidy(&n.to_string_lossy()))
        .unwrap_or_else(|| "?".into());
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(io)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(Failure::new(
            "import_bytes",
            format!("a file may have {} MB at most", MAX_BYTES / 1024 / 1024),
        ));
    }
    Ok((name, bytes))
}

/// What `bytes` are. What the file says of itself counts, and its extension
/// only for a kind that may start with anything, such as an STL file.
pub fn format_of(name: &str, bytes: &[u8]) -> Result<Format, Failure> {
    let head = &bytes[..bytes.len().min(1024)];
    let extension = name.rsplit_once('.').map(|(_, ending)| ending);
    let is = |ending: &str| extension.is_some_and(|e| e.eq_ignore_ascii_case(ending));
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok(Format::Png)
    } else if head.starts_with(&[0xff, 0xd8, 0xff]) {
        Ok(Format::Jpg)
    } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        Ok(Format::Webp)
    } else if head.windows(12).any(|w| w == b"ISO-10303-21") {
        Ok(Format::Step)
    } else if head.windows(4).any(|w| w == b"<svg") {
        Ok(Format::Svg)
    } else if head.starts_with(b"PK\x03\x04") {
        // Every packed file starts so, such as one of a word processor.
        is("3mf").then_some(Format::ThreeMf).ok_or_else(other_kind)
    } else {
        let by_name = [
            ("stl", Format::Stl),
            ("obj", Format::Obj),
            ("svg", Format::Svg),
            ("dxf", Format::Dxf),
        ];
        let named = by_name.into_iter().find(|(ending, _)| is(ending));
        named.map(|(_, format)| format).ok_or_else(other_kind)
    }
}

fn other_kind() -> Failure {
    Failure::new(
        "import_kind",
        "the file is no STEP, STL, 3MF, OBJ, SVG or DXF file and no PNG, JPEG or WebP image",
    )
}

/// An image's width and height as it is shown: a photo a camera took on its
/// side says so, and the window turns it (EXIF).
pub fn image(bytes: &[u8]) -> Result<[u32; 2], Failure> {
    let Some((wide, high)) = image_size(bytes).filter(|(w, h)| *w > 0 && *h > 0) else {
        return Err(Failure::new(
            "import_broken",
            "the image does not say how wide and high it is",
        ));
    };
    if wide.max(high) > MAX_PIXELS || u64::from(wide) * u64::from(high) > MAX_AREA {
        return Err(Failure::new(
            "import_pixels",
            format!("the image has {wide} x {high} pixels"),
        ));
    }
    Ok(if on_its_side(bytes) {
        [high, wide]
    } else {
        [wide, high]
    })
}

/// Whether a JPEG's EXIF data says that it is shown turned by a quarter:
/// tag 0x0112 of its first directory, with a value of 5 to 8.
fn on_its_side(bytes: &[u8]) -> bool {
    orientation(bytes).is_some_and(|turned| (5..=8).contains(&turned))
}

fn orientation(bytes: &[u8]) -> Option<u16> {
    const EXIF: &[u8] = b"Exif\0\0";
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    let mut at = 2;
    // The segments before the image data: a marker, then its length, which
    // counts itself.
    let exif = loop {
        let [0xff, marker, a, b] = *bytes.get(at..at + 4)?.first_chunk::<4>()? else {
            return None;
        };
        if marker == 0xda || marker == 0xd9 {
            return None;
        }
        let length = usize::from(u16::from_be_bytes([a, b]));
        let segment = bytes.get(at + 4..at + 2 + length)?;
        if marker == 0xe1 && segment.starts_with(EXIF) {
            break &segment[EXIF.len()..];
        }
        at += 2 + length;
    };
    let little = match exif.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let two = |at: usize| -> Option<u16> {
        let raw = *exif.get(at..at.checked_add(2)?)?.first_chunk::<2>()?;
        Some(if little {
            u16::from_le_bytes(raw)
        } else {
            u16::from_be_bytes(raw)
        })
    };
    let four = |at: usize| -> Option<usize> {
        let raw = *exif.get(at..at.checked_add(4)?)?.first_chunk::<4>()?;
        let value = if little {
            u32::from_le_bytes(raw)
        } else {
            u32::from_be_bytes(raw)
        };
        usize::try_from(value).ok()
    };
    let directory = four(4)?;
    let entries = usize::from(two(directory)?);
    (0..entries)
        .map(|n| directory + 2 + 12 * n)
        .find(|entry| two(*entry) == Some(0x0112))
        .and_then(|entry| two(entry + 8))
}

/// Looks at files on the second geometry worker, so that no rebuild waits
/// for a large one, and a file the kernel crashes on takes nothing of the
/// project with it (NF-05, NF-08). What else the window asks of that worker
/// goes the same way ([`crate::resolution`]).
#[derive(Default)]
pub struct Looker {
    supervisor: OnceLock<Arc<Supervisor>>,
    /// The app's own cache folder, for a file of no project (F-403).
    folder: OnceLock<PathBuf>,
    /// Held while such a file is read.
    pub(crate) alone: tokio::sync::Mutex<()>,
}

impl Looker {
    /// Set once the geometry workers' supervisor runs; a second call changes
    /// nothing.
    pub fn set(&self, supervisor: Arc<Supervisor>) {
        let _ = self.supervisor.set(supervisor);
    }

    /// Where a file of no project waits while the worker reads it: the app's
    /// own cache folder, which the worker was started with.
    pub fn set_folder(&self, folder: PathBuf) {
        let _ = self.folder.set(folder);
    }

    pub(crate) fn folder(&self) -> Result<&Path, Failure> {
        self.folder
            .get()
            .map(PathBuf::as_path)
            .ok_or_else(|| Failure::new("io", "the system gives the app no folder for its cache"))
    }

    /// The closed outlines of the drawing `file`, which waits in the project
    /// at `root`, and what no sketch can use of it.
    pub async fn outlines(&self, root: &Path, file: &str) -> Result<Drawing, Failure> {
        let request = json!({ "file": file, "files_dirs": files_dirs(root) });
        let found = self.look_with(OUTLINES, &request).await;
        let found = found.map_err(|failure| match failure.code {
            // What a model has too many of are faces.
            "import_faces" => Failure::new("import_curves", failure.detail),
            _ => failure,
        })?;
        serde_json::from_value(found)
            .map_err(|_| Failure::new("import_broken", "the worker did not say what was drawn"))
    }

    /// What the file `file` with a model, which waits in the project at
    /// `root`, holds.
    pub async fn look(&self, root: &Path, file: &str) -> Result<Model, Failure> {
        let request = json!({ "file": file, "files_dirs": files_dirs(root) });
        let found = self.look_with(LOOK, &request).await?;
        model(&found).ok_or_else(|| {
            Failure::new(
                "import_broken",
                "the worker did not say what the file holds",
            )
        })
    }

    /// What the second worker finds with `method` in a file the user brought.
    /// It is tried once: a file the kernel fails on would stop every rebuild
    /// of a part that holds it.
    pub(crate) async fn look_with(&self, method: &str, request: &Value) -> Result<Value, Failure> {
        self.ask(method, request, LOOK_LIMIT)
            .await?
            .map_err(|err| refused(&err))
    }

    /// The second worker's answer to `method`, within `limit` once its
    /// kernel is there. A call that another one's stop ended is made again.
    /// Fails when the worker does not run; its own refusal is an answer.
    pub(crate) async fn ask(
        &self,
        method: &str,
        request: &Value,
        limit: Duration,
    ) -> Result<Result<Value, WorkerError>, Failure> {
        let supervisor = self.supervisor.get().ok_or_else(|| {
            Failure::new(
                "no_geometry",
                "the geometry worker did not start in this session",
            )
        })?;
        let mut left = LOOKS;
        loop {
            left -= 1;
            ready(supervisor).await?;
            let answer = supervisor
                .call_with_limit(CHECKS, method, request.clone(), limit)
                .await;
            match answer {
                Err(WorkerError::Cancelled { .. }) if left > 0 => {}
                answer => return Ok(answer),
            }
        }
    }
}

/// Waits until the second worker's kernel has loaded: the first start after
/// an install takes longer than a file may.
async fn ready(supervisor: &Supervisor) -> Result<(), Failure> {
    let started = std::time::Instant::now();
    loop {
        let health = supervisor
            .call_with_limit(CHECKS, "health", json!({}), KERNEL_WAIT)
            .await;
        let state = match &health {
            // Another call's stop: the worker starts again.
            Err(WorkerError::Cancelled { .. }) => Ok(Kernel::Loading),
            Err(err) => return Err(Failure::new("no_geometry", err.to_string())),
            Ok(health) => kernel_state(health),
        };
        match state {
            Ok(Kernel::Ready) => return Ok(()),
            Ok(Kernel::Loading) if started.elapsed() < KERNEL_WAIT => {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Ok(Kernel::Loading) => {
                return Err(Failure::new("no_geometry", "the kernel did not load"));
            }
            Ok(Kernel::Failed(why)) => return Err(Failure::new("no_geometry", why)),
            Err(err) => return Err(Failure::new("no_geometry", err.to_string())),
        }
    }
}

/// Why a file cannot be used, for the window. The worker says it in one
/// word (`why`), and quotes nothing of the file.
fn refused(err: &WorkerError) -> Failure {
    let (code, detail) = match err {
        WorkerError::Rpc {
            data: Some(data),
            message,
            ..
        } => {
            let code = match data.get("why").and_then(Value::as_str) {
                Some("empty") => "import_empty",
                Some("large") => "import_faces",
                Some("size") => "import_size",
                Some("missing") => "import_unreadable",
                Some("locked") => "import_locked",
                Some("binary") => "import_binary",
                Some(_) => "import_broken",
                None => "no_geometry",
            };
            (code, message.clone())
        }
        WorkerError::TimedOut { .. } => (
            "import_slow",
            format!("it takes longer than {} s to read", LOOK_LIMIT.as_secs()),
        ),
        // A kernel that crashes on a file crashes on it again.
        WorkerError::Crashed { .. } | WorkerError::Protocol { .. } => (
            "import_broken",
            "the geometry worker stopped at this file".to_string(),
        ),
        other => ("no_geometry", other.to_string()),
    };
    Failure::new(code, detail)
}

/// What the worker found, or `None` when the answer is no such thing.
fn model(found: &Value) -> Option<Model> {
    let size = found.get("bbox_mm")?.get("size")?.as_array()?;
    let side = |i: usize| size.get(i)?.as_f64();
    let count = |key: &str| found.get(key)?.as_u64();
    Some(Model {
        size_mm: [side(0)?, side(1)?, side(2)?],
        solids: count("solids")?,
        faces: count("faces")?,
        triangles: count("triangles")?,
    })
}

/// The `bytes` of the file called `name`, put where the project's imports
/// wait, and looked at.
pub async fn take(
    looker: &Looker,
    root: PathBuf,
    name: String,
    bytes: Vec<u8>,
) -> Result<Picked, Failure> {
    let format = format_of(&name, &bytes)?;
    let size_px = if format.is_image() {
        Some(image(&bytes)?)
    } else {
        None
    };
    let count = bytes.len() as u64;
    let folder = root.clone();
    let file =
        tauri::async_runtime::spawn_blocking(move || references::stage(&folder, format, &bytes))
            .await
            .map_err(|err| Failure::new("io", err.to_string()))??;
    let model = if format.is_model() {
        Some(looker.look(&root, &file).await?)
    } else {
        None
    };
    let drawing = if format.is_drawing() {
        Some(looker.outlines(&root, &file).await?)
    } else {
        None
    };
    Ok(Picked {
        file,
        name,
        bytes: count,
        size_px,
        model,
        drawing,
        restored: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A JPEG that says it is `wide` by `high` pixels, and `turned` in its
    /// EXIF data, with the smaller byte first or last.
    fn jpeg(wide: u16, high: u16, turned: u16, little: bool) -> Vec<u8> {
        let two = |v: u16| {
            if little {
                v.to_le_bytes()
            } else {
                v.to_be_bytes()
            }
        };
        let four = |v: u32| {
            if little {
                v.to_le_bytes()
            } else {
                v.to_be_bytes()
            }
        };
        let mut exif = b"Exif\0\0".to_vec();
        exif.extend(if little { b"II" } else { b"MM" });
        exif.extend(two(42));
        exif.extend(four(8));
        // A directory of two entries: its make, then how it is turned.
        exif.extend(two(2));
        for (tag, value) in [(0x010f, 1), (0x0112, turned)] {
            exif.extend(two(tag));
            exif.extend(two(3));
            exif.extend(four(1));
            exif.extend(two(value));
            exif.extend(two(0));
        }
        let mut out = vec![0xff, 0xd8, 0xff, 0xe1];
        out.extend((exif.len() as u16 + 2).to_be_bytes());
        out.extend(exif);
        out.extend([0xff, 0xc0, 0, 17, 8]);
        out.extend(high.to_be_bytes());
        out.extend(wide.to_be_bytes());
        out.extend([3; 10]);
        out
    }

    #[test]
    fn a_photo_is_as_wide_as_it_is_shown() {
        for little in [true, false] {
            assert_eq!(image(&jpeg(400, 300, 1, little)).unwrap(), [400, 300]);
            assert_eq!(image(&jpeg(400, 300, 3, little)).unwrap(), [400, 300]);
            for turned in 5..=8 {
                assert_eq!(image(&jpeg(400, 300, turned, little)).unwrap(), [300, 400]);
            }
        }
        // One cut off in its EXIF data says nothing, and stops nothing.
        let whole = jpeg(400, 300, 6, true);
        for end in 0..whole.len() {
            let _ = image(&whole[..end]);
        }
        assert_eq!(
            image(&jpeg(0, 300, 1, true)).unwrap_err().code,
            "import_broken"
        );
        let large = image(&jpeg(20_000, 300, 1, true)).unwrap_err();
        assert_eq!(large.code, "import_pixels");
        let many = image(&jpeg(16_000, 16_000, 1, true)).unwrap_err();
        assert_eq!(many.code, "import_pixels");
    }

    #[test]
    fn a_file_is_what_it_says_and_not_what_it_is_called() {
        let step = b"ISO-10303-21;\nHEADER;".as_slice();
        let png = b"\x89PNG\r\n\x1a\n....".as_slice();
        for (name, bytes, is) in [
            ("motor.step", step, Some(Format::Step)),
            ("motor.STP", step, Some(Format::Step)),
            ("view.jpg", png, Some(Format::Png)),
            ("view.jpeg", b"\xff\xd8\xff\xe0", Some(Format::Jpg)),
            ("view.webp", b"RIFF\0\0\0\0WEBPVP8 ", Some(Format::Webp)),
            ("wheel.StL", b"\0\0\0\0", Some(Format::Stl)),
            ("wheel", b"solid x", None),
            ("motor.step", b"PK\x03\x04", None),
            ("letter.docx", b"PK\x03\x04", None),
            ("motor.3MF", b"PK\x03\x04", Some(Format::ThreeMf)),
            ("motor.3mf", b"solid x", None),
            ("horn.obj", b"# a horn\nv 0 0 0", Some(Format::Obj)),
            ("logo.svg", b"<svg/>", Some(Format::Svg)),
            (
                "logo.xml",
                b"<?xml version='1.0'?>\n<svg/>",
                Some(Format::Svg),
            ),
            (
                "logo.SVG",
                b"<?xml version='1.0'?><!-- long -->",
                Some(Format::Svg),
            ),
            ("plate.dxf", b"  0\r\nSECTION\r\n", Some(Format::Dxf)),
            ("plate.txt", b"  0\r\nSECTION\r\n", None),
            ("", b"", None),
        ] {
            assert_eq!(format_of(name, bytes).ok(), is, "{name}");
        }
    }

    #[test]
    fn why_a_file_cannot_be_used_is_a_word_of_the_worker() {
        let says = |why: Value| WorkerError::Rpc {
            worker: CHECKS.into(),
            method: LOOK.into(),
            code: -32000,
            message: "the STEP file holds no shape".into(),
            data: Some(json!({ "code": "INVALID_INPUT", "why": why })),
        };
        let (worker, method) = (CHECKS.to_string(), LOOK.to_string());
        for (err, code) in [
            (says(json!("empty")), "import_empty"),
            (says(json!("large")), "import_faces"),
            (says(json!("size")), "import_size"),
            (says(json!("missing")), "import_unreadable"),
            (says(json!("locked")), "import_locked"),
            (says(json!("binary")), "import_binary"),
            (says(json!("broken")), "import_broken"),
            (says(json!("something new")), "import_broken"),
            // The kernel did not load: nothing is wrong with the file.
            (says(Value::Null), "no_geometry"),
            (
                WorkerError::TimedOut {
                    worker: worker.clone(),
                    method: method.clone(),
                    limit: LOOK_LIMIT,
                },
                "import_slow",
            ),
            (
                WorkerError::Crashed {
                    worker: worker.clone(),
                    method,
                    code: None,
                    signal: Some(11),
                },
                "import_broken",
            ),
            (WorkerError::Stopped { worker }, "no_geometry"),
        ] {
            assert_eq!(refused(&err).code, code, "{err}");
        }
    }

    #[test]
    fn a_project_starts_as_large_as_the_real_thing() {
        assert_eq!(ImportsView::default().one_to, 1.0);
    }
}

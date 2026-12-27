//! A new component from its maker's files (F-403, F-709; architecture, "A
//! component from its files").
//!
//! While the form of a new component is open, the user picks or drops a
//! STEP file, a datasheet or both. The second geometry worker measures the
//! one and reads the other at once, on this computer. The assistant reads
//! the datasheet only when the user says so, since its pages then go to the
//! model's provider and may cost money. It does so in a conversation of its
//! own ([`acw_agent::datasheet`]), on the user's limits and budget (F-209,
//! F-305).
//!
//! The rules engine puts both side by side ([`reading`]) and the window
//! fills in the form with that. Nothing enters the library before the user
//! saves, and [`crate::components::Components::save`] decides then which
//! values still name the files as their source.
//!
//! The files stay where the user has them (F-709): the app holds a copy only
//! while the worker reads it, and keeps the values and their pages.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use acw_agent::datasheet::{End, Picture, Reader, Step, Terms, to_picture};
use acw_agent::{Limit, Reached};
use acw_gateway::{GatewayError, Provider};
use acw_rules::component::reading::{self, Field, Filled, Found, Measured, MeasuredSide, RowFrom};
use acw_store::waiting::{Waiting, page_folder};
use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Runtime};

use crate::commands::{Bench, blocking};
use crate::imports::{self, Looker};
use crate::models::ModelKey;
use crate::workbench::{Bill, Failure};

/// The extensions the file dialog offers.
pub const EXTENSIONS: [&str; 3] = ["step", "stp", "pdf"];

/// The worker's method that measures a STEP file.
const MEASURE: &str = "measure_component";
/// Its method that reads a datasheet, or draws pages of it.
const READ: &str = "read_datasheet";

/// The slice: the files of the component that is being added.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ComponentFilesView {
    /// The form of a new component is open and takes files.
    pub open: bool,
    /// The user holds files over the window.
    pub over: bool,
    pub step_file: Option<StepFileView>,
    pub datasheet: Option<DatasheetView>,
    /// The last file that could not be taken.
    pub refused: Option<RefusedView>,
    /// The form's fields as the files fill them in. A row of holes is named by
    /// where it is from, such as `mount.s1-0-2.count`: see [`Files::view`].
    pub fields: Vec<Field>,
    /// What the datasheet says and no field takes.
    pub loose: Vec<Found>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StepFileView {
    /// What it is called on the user's disk, without the folder.
    pub name: String,
    /// `reading`, `read` or `failed`.
    pub state: &'static str,
    pub error: Option<Failure>,
    /// The sides the component could be mounted by, the likeliest first.
    pub sides: Vec<MeasuredSide>,
    /// Which of them the form shows.
    pub side: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DatasheetView {
    pub name: String,
    /// `opening`, `closed`: it cannot be opened, `waiting` for the user to
    /// have it read, `reading`, `read`, `stopped`, `limit` or `failed`.
    pub state: &'static str,
    pub error: Option<Failure>,
    pub pages: usize,
    /// The model that reads it, or read it last.
    pub read_by: Option<String>,
    /// How many values were found in it.
    pub found: usize,
    /// The limit that ended the reading.
    pub limit: Option<crate::chat::ReachedView>,
}

/// A file the form did not take, and why.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RefusedView {
    pub name: String,
    pub error: Failure,
}

/// Which of the two files is meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Which {
    StepFile,
    Datasheet,
}

/// The files of the open form, as the workbench holds them.
#[derive(Default)]
pub struct Files {
    open: bool,
    over: bool,
    /// Numbers the files, so what comes in for one that is gone since
    /// changes nothing.
    last: u64,
    step_file: Option<StepFile>,
    datasheet: Option<Datasheet>,
    refused: Option<RefusedView>,
    filled: Filled,
}

struct StepFile {
    id: u64,
    name: String,
    measured: Option<Result<Measured, Failure>>,
    side: usize,
}

struct Datasheet {
    id: u64,
    name: String,
    state: SheetState,
    pages: Vec<String>,
    pictures: Vec<Picture>,
    read_by: Option<String>,
    found: Vec<Found>,
    /// `found` is of an earlier reading: the one under way has none yet.
    earlier: bool,
}

enum SheetState {
    Opening,
    /// It cannot be opened.
    Closed(Failure),
    Waiting,
    /// The assistant reads it. The task is there once it has started.
    Reading(Option<Task>),
    Read,
    Stopped,
    Limit(Reached),
    Failed(Failure),
}

/// The task that reads a datasheet, and what has to be told that it ended.
struct Task {
    task: tauri::async_runtime::JoinHandle<()>,
    provider: Arc<dyn Provider>,
}

impl Task {
    fn stop(self) {
        self.task.abort();
        self.provider.end_turn();
    }
}

/// What a file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Step,
    Pdf,
}

impl Kind {
    /// What `bytes` are, whatever the file is called.
    fn of(bytes: &[u8]) -> Result<Self, Failure> {
        let head = &bytes[..bytes.len().min(1024)];
        let holds = |mark: &[u8]| head.windows(mark.len()).any(|w| w == mark);
        if holds(b"ISO-10303-21") {
            Ok(Self::Step)
        } else if holds(b"%PDF-") {
            Ok(Self::Pdf)
        } else {
            Err(Failure::new(
                "component_file_kind",
                "the file is no STEP file and no PDF",
            ))
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Step => "step",
            Self::Pdf => "pdf",
        }
    }
}

/// A file the user brought, read from their disk.
#[derive(Debug)]
struct Brought {
    kind: Kind,
    name: String,
    bytes: Vec<u8>,
}

impl Files {
    /// What the window shows. The number of a row of holes means other holes
    /// once the user takes another side or another file, so the window gets
    /// a name for each: `s<file>-<side>-<group>` for holes the STEP file has,
    /// and `d<group>` for those only the datasheet has. What the user decided
    /// about a row then stays with its holes.
    pub fn view(&self) -> ComponentFilesView {
        let named = |field: &Field| {
            let mut field = field.clone();
            let from = field.name.strip_prefix("mount.").and_then(|rest| {
                let (row, key) = rest.split_once('.')?;
                Some((*self.filled.rows.get(row.parse::<usize>().ok()?)?, key))
            });
            match (from, &self.step_file) {
                (Some((RowFrom::File(group), key)), Some(file)) => {
                    field.name = format!("mount.s{}-{}-{group}.{key}", file.id, file.side);
                }
                (Some((RowFrom::Datasheet(group), key)), _) => {
                    field.name = format!("mount.d{group}.{key}");
                }
                _ => {}
            }
            field
        };
        ComponentFilesView {
            open: self.open,
            over: self.over,
            step_file: self.step_file.as_ref().map(StepFile::view),
            datasheet: self.datasheet.as_ref().map(Datasheet::view),
            refused: self.refused.clone(),
            fields: self.filled.fields.iter().map(named).collect(),
            loose: self.filled.loose.clone(),
        }
    }

    /// The form of a new component opened, or closed with `false`. Either way
    /// the files of the one before are forgotten.
    pub fn open(&mut self, open: bool) {
        self.stop();
        *self = Self {
            open,
            last: self.last,
            ..Self::default()
        };
    }

    /// Whether the form takes files now.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The user holds files over the window, or no longer.
    pub fn over(&mut self, over: bool) {
        self.over = over && self.open;
    }

    /// The fields as they are filled in, once a file was read.
    pub fn filled(&self) -> Option<&Filled> {
        (self.open && !self.filled.fields.is_empty()).then_some(&self.filled)
    }

    /// The user picks or dropped `brought` and `refused`. Answers the number
    /// each file has from now on.
    fn take(&mut self, brought: &[Brought], refused: Option<RefusedView>) -> Vec<u64> {
        self.over = false;
        self.refused = refused;
        let ids = brought
            .iter()
            .map(|file| {
                self.last += 1;
                let (id, name) = (self.last, file.name.clone());
                match file.kind {
                    Kind::Step => {
                        self.step_file = Some(StepFile {
                            id,
                            name,
                            measured: None,
                            side: 0,
                        });
                    }
                    Kind::Pdf => {
                        self.stop();
                        self.datasheet = Some(Datasheet {
                            id,
                            name,
                            state: SheetState::Opening,
                            pages: Vec::new(),
                            pictures: Vec::new(),
                            read_by: None,
                            found: Vec::new(),
                            earlier: false,
                        });
                    }
                }
                id
            })
            .collect();
        self.fill();
        ids
    }

    /// Takes one of the files out of the form.
    pub fn remove(&mut self, which: Which) {
        match which {
            Which::StepFile => self.step_file = None,
            Which::Datasheet => {
                self.stop();
                self.datasheet = None;
            }
        }
        self.fill();
    }

    /// The user says which side the component is mounted by.
    pub fn choose_side(&mut self, side: usize) {
        if let Some(file) = &mut self.step_file
            && side < file.sides().len()
        {
            file.side = side;
            self.fill();
        }
    }

    fn measured(&mut self, id: u64, measured: Result<Measured, Failure>) {
        if let Some(file) = self.step_file.as_mut().filter(|file| file.id == id) {
            file.measured = Some(measured);
            self.fill();
        }
    }

    fn opened(&mut self, id: u64, opened: Result<(Vec<String>, Vec<Picture>), Failure>) {
        let Some(sheet) = self.datasheet.as_mut().filter(|sheet| sheet.id == id) else {
            return;
        };
        match opened {
            Ok((pages, pictures)) => {
                sheet.pages = pages;
                sheet.pictures = pictures;
                sheet.state = SheetState::Waiting;
            }
            Err(why) => sheet.state = SheetState::Closed(why),
        }
    }

    /// The assistant starts on the datasheet, as `model`. Answers its number,
    /// its pages and their pictures. What an earlier reading found stays
    /// until this one finds something or is done, so a reading that fails
    /// costs the user nothing.
    pub fn start(&mut self, model: &str) -> Result<(u64, Vec<String>, Vec<Picture>), Failure> {
        let none = || Failure::new("component_no_datasheet", "no datasheet waits to be read");
        let sheet = self.datasheet.as_mut().ok_or_else(none)?;
        match sheet.state {
            SheetState::Opening | SheetState::Closed(_) | SheetState::Reading(_) => {
                return Err(none());
            }
            SheetState::Waiting
            | SheetState::Read
            | SheetState::Stopped
            | SheetState::Limit(_)
            | SheetState::Failed(_) => {}
        }
        sheet.state = SheetState::Reading(None);
        sheet.read_by = Some(model.to_string());
        sheet.earlier = true;
        Ok((sheet.id, sheet.pages.clone(), sheet.pictures.clone()))
    }

    fn runs(&mut self, id: u64, task: Task) {
        match self.reading(id) {
            Some(sheet) => sheet.state = SheetState::Reading(Some(task)),
            None => task.stop(),
        }
    }

    /// The datasheet `id`, while the assistant reads it.
    fn reading(&mut self, id: u64) -> Option<&mut Datasheet> {
        self.datasheet
            .as_mut()
            .filter(|sheet| sheet.id == id && matches!(sheet.state, SheetState::Reading(_)))
    }

    pub fn found(&mut self, id: u64, found: Vec<Found>) {
        if let Some(sheet) = self.reading(id)
            && !(sheet.earlier && found.is_empty())
        {
            sheet.found = found;
            sheet.earlier = false;
            self.fill();
        }
    }

    /// The assistant is done with the datasheet `id`. A stop came first when
    /// it is no longer read.
    pub fn ended(&mut self, id: u64, end: End) {
        if let Some(sheet) = self.reading(id) {
            if matches!(end, End::Read) && std::mem::take(&mut sheet.earlier) {
                sheet.found.clear();
            }
            sheet.state = match end {
                End::Read => SheetState::Read,
                End::Limit(reached) => SheetState::Limit(reached),
                End::Failed(err) => SheetState::Failed(Failure::new(err.code(), err.to_string())),
            };
            self.fill();
        }
    }

    /// Stops the assistant, if it reads. What it found stays.
    pub fn stop(&mut self) {
        let Some(sheet) = &mut self.datasheet else {
            return;
        };
        if matches!(sheet.state, SheetState::Reading(_))
            && let SheetState::Reading(Some(task)) =
                std::mem::replace(&mut sheet.state, SheetState::Stopped)
        {
            task.stop();
        }
    }

    /// Puts both files side by side again.
    fn fill(&mut self) {
        let side = self
            .step_file
            .as_ref()
            .and_then(|file| file.sides().get(file.side));
        let found = self.datasheet.as_ref().map_or(&[][..], |d| &d.found);
        self.filled = reading::fill(side, found);
    }
}

impl StepFile {
    fn sides(&self) -> &[MeasuredSide] {
        match &self.measured {
            Some(Ok(measured)) => &measured.sides,
            _ => &[],
        }
    }

    fn view(&self) -> StepFileView {
        StepFileView {
            name: self.name.clone(),
            state: match &self.measured {
                None => "reading",
                Some(Ok(_)) => "read",
                Some(Err(_)) => "failed",
            },
            error: self.measured.as_ref().and_then(|m| m.clone().err()),
            sides: self.sides().to_vec(),
            side: self.side,
        }
    }
}

impl Datasheet {
    fn view(&self) -> DatasheetView {
        let (state, error, limit) = match &self.state {
            SheetState::Opening => ("opening", None, None),
            SheetState::Closed(why) => ("closed", Some(why.clone()), None),
            SheetState::Waiting => ("waiting", None, None),
            SheetState::Reading(_) => ("reading", None, None),
            SheetState::Read => ("read", None, None),
            SheetState::Stopped => ("stopped", None, None),
            SheetState::Limit(reached) => ("limit", None, Some(crate::chat::reached(reached))),
            SheetState::Failed(why) => ("failed", Some(why.clone()), None),
        };
        DatasheetView {
            name: self.name.clone(),
            state,
            error,
            pages: self.pages.len(),
            read_by: self.read_by.clone(),
            found: match self.state {
                // Of the reading under way.
                SheetState::Reading(_) if self.earlier => 0,
                _ => self.found.len(),
            },
            limit,
        }
    }
}

// ---- Reading the files -------------------------------------------------------

/// Reads the files at `paths` for the open form: the first STEP file and the
/// first PDF among them. Each shows in the form at once, and again when the
/// worker is done with it.
pub async fn take<R: Runtime>(
    app: &AppHandle<R>,
    bench: &Bench,
    looker: &Looker,
    paths: Vec<PathBuf>,
) -> Result<(), Failure> {
    let (brought, refused) = blocking(move || from_disk(&paths)).await?;
    let (window, wb) = (app.clone(), bench.clone());
    let files = blocking(move || {
        wb.change_with(&window, |wb, _| {
            let files = wb.component_files();
            if !files.is_open() {
                return Ok(Vec::new());
            }
            let ids = files.take(&brought, refused);
            Ok(ids.into_iter().zip(brought).collect())
        })
    })
    .await??
    .0;
    for (id, file) in files {
        let kind = file.kind;
        let read = looker.read(file).await;
        let (window, wb) = (app.clone(), bench.clone());
        blocking(move || {
            wb.change(&window, |wb, _| {
                let files = wb.component_files();
                match (kind, read) {
                    (_, Ok(Contents::Step(measured))) => files.measured(id, Ok(measured)),
                    (_, Ok(Contents::Pdf(pages, drawn))) => files.opened(id, Ok((pages, drawn))),
                    (Kind::Step, Err(why)) => files.measured(id, Err(why)),
                    (Kind::Pdf, Err(why)) => files.opened(id, Err(why)),
                }
                Ok(())
            })
        })
        .await??;
    }
    Ok(())
}

/// The files at `paths` that can be used, the datasheet first since it takes
/// less time, and the first one that cannot.
fn from_disk(paths: &[PathBuf]) -> (Vec<Brought>, Option<RefusedView>) {
    let mut brought: Vec<Brought> = Vec::new();
    let mut refused = None;
    for path in paths {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        let read = imports::read(path).and_then(|(name, bytes)| {
            let kind = Kind::of(&bytes)?;
            if brought.iter().any(|file| file.kind == kind) {
                return Err(Failure::new(
                    "component_file_second",
                    "a component has one STEP file and one datasheet",
                ));
            }
            Ok(Brought { kind, name, bytes })
        });
        match read {
            Ok(file) => brought.push(file),
            Err(error) if refused.is_none() => {
                refused = Some(RefusedView {
                    name: name.unwrap_or_else(|| "?".into()),
                    error,
                });
            }
            Err(_) => {}
        }
    }
    brought.sort_by_key(|file| file.kind == Kind::Step);
    (brought, refused)
}

/// What a file holds.
#[derive(Debug)]
enum Contents {
    Step(Measured),
    Pdf(Vec<String>, Vec<Picture>),
}

impl Looker {
    /// Has the second worker read `file`, with a copy of it in the app's cache
    /// folder until it has.
    async fn read(&self, file: Brought) -> Result<Contents, Failure> {
        let root = self.folder()?;
        // One at a time: two forms could hold the same file.
        let _alone = self.alone.lock().await;
        let kind = file.kind;
        let folder = root.to_path_buf();
        let copy = blocking(move || Waiting::put(&folder, kind.extension(), &file.bytes)).await??;
        let request = json!({
            "file": copy.file(),
            "files_dirs": [copy.folder().display().to_string()],
        });
        match kind {
            Kind::Step => {
                let found = self.look_with(MEASURE, &request).await?;
                let measured: Measured = serde_json::from_value(found).map_err(unread)?;
                if measured.sides.is_empty() {
                    return Err(Failure::new(
                        "import_empty",
                        "the STEP file holds no body that can be measured",
                    ));
                }
                Ok(Contents::Step(measured))
            }
            Kind::Pdf => {
                #[derive(serde::Deserialize)]
                struct Pages {
                    pages: Vec<String>,
                }
                let found = self.look_with(READ, &request).await?;
                let Pages { pages } = serde_json::from_value(found).map_err(unread)?;
                let pictures = match self.pictures(root, request, &to_picture(&pages)).await {
                    Ok(pictures) => pictures,
                    Err(why) => {
                        // The text alone may do.
                        crate::report!("a datasheet's pages were not drawn: {}", why.detail);
                        Vec::new()
                    }
                };
                Ok(Contents::Pdf(pages, pictures))
            }
        }
    }

    /// The pages `numbers` of the datasheet `request` names, as pictures.
    async fn pictures(
        &self,
        root: &Path,
        mut request: Value,
        numbers: &[u32],
    ) -> Result<Vec<Picture>, Failure> {
        #[derive(serde::Deserialize)]
        struct Drawn {
            pictures: Vec<String>,
        }
        if numbers.is_empty() {
            return Ok(Vec::new());
        }
        let folder = page_folder(root)?;
        request["pictures"] = json!(numbers);
        request["picture_dir"] = json!(folder.display().to_string());
        let answer = self.look_with(READ, &request).await?;
        let Drawn { pictures } = serde_json::from_value(answer).map_err(unread)?;
        let numbers = numbers.to_vec();
        blocking(move || {
            let mut read = Vec::new();
            for (page, handle) in numbers.into_iter().zip(pictures) {
                // A handle is the hash of the picture: nothing else may name a
                // file.
                if handle.is_empty() || !handle.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(unread("a picture has no name of one"));
                }
                let path = folder.join(format!("{handle}.png"));
                let bytes = std::fs::read(&path).map_err(unread)?;
                // One that stays goes with the next datasheet, a day later.
                let _ = std::fs::remove_file(&path);
                read.push(Picture {
                    page,
                    bytes: bytes.into(),
                });
            }
            Ok(read)
        })
        .await?
    }
}

fn unread(why: impl std::fmt::Display) -> Failure {
    Failure::new("import_broken", why.to_string())
}

// ---- The assistant reads the datasheet ---------------------------------------

/// What the workbench hands over for the assistant to read a datasheet
/// ([`crate::workbench::Workbench::datasheet_start`]).
pub struct Start {
    pub id: u64,
    pub pages: Vec<String>,
    pub pictures: Vec<Picture>,
    /// A connection of its own: the conversation of the assistant panel may
    /// have a reply under way on the other.
    pub provider: Arc<dyn Provider>,
    pub terms: Terms,
    pub bill: Arc<Bill>,
    /// The model to load first, when its server names its window only then
    /// (F-307).
    pub loads: Option<ModelKey>,
}

/// Has the assistant read the datasheet of the open form, once the user said
/// so. It goes on in a task of its own.
pub async fn read<R: Runtime>(app: &AppHandle<R>, bench: &Bench) -> Result<u64, Failure> {
    bench.detect_before_turn(app).await;
    let (window, wb) = (app.clone(), bench.clone());
    let ((), applied) = blocking(move || {
        let (app, bench) = (window.clone(), wb.clone());
        wb.change_with(&window, |wb, at| {
            let start = wb.datasheet_start(at)?;
            let (id, provider) = (start.id, Arc::clone(&start.provider));
            // It starts while the workbench is held, so a stop that follows
            // finds it.
            let task = tauri::async_runtime::spawn(go(app, bench, start));
            wb.component_files().runs(id, Task { task, provider });
            Ok(())
        })
    })
    .await??;
    Ok(applied.revision)
}

/// Asks the model until it is done, and hands each reply's tokens and values
/// to the workbench as they come.
async fn go<R: Runtime>(app: AppHandle<R>, bench: Bench, start: Start) {
    let (id, provider) = (start.id, Arc::clone(&start.provider));
    let minutes = start.terms.limits.minutes;
    let limit = Duration::from_secs(u64::from(minutes) * 60);
    let end = tokio::time::timeout(limit, ask(&app, &bench, start))
        .await
        .unwrap_or(Ok(End::Limit(Reached {
            limit: Limit::Time,
            allowed: f64::from(minutes),
            used: f64::from(minutes),
        })));
    provider.end_turn();
    let ended = match end {
        Ok(end) => {
            blocking(move || {
                bench.change(&app, |wb, _| {
                    wb.datasheet_ended(id, end);
                    Ok(())
                })
            })
            .await
        }
        Err(why) => Err(why),
    };
    if let Err(why) | Ok(Err(why)) = ended {
        crate::report!("the datasheet's reading did not end: {}", why.detail);
    }
}

async fn ask<R: Runtime>(app: &AppHandle<R>, bench: &Bench, start: Start) -> Result<End, Failure> {
    let Start {
        id,
        pages,
        pictures,
        provider,
        mut terms,
        bill,
        loads,
    } = start;
    if let Some(key) = loads {
        let answer = provider.load().await;
        if let Err(err @ GatewayError::Network(_)) = answer {
            return Ok(End::Failed(err));
        }
        let (app, bench) = (app.clone(), bench.clone());
        terms.abilities =
            blocking(move || bench.change_with(&app, |wb, _| Ok(wb.datasheet_loaded(key, answer))))
                .await??
                .0;
    }
    let mut reader = Reader::new(pages, pictures, terms);
    loop {
        let request = reader.request();
        // Nobody reads what it writes: only its calls count.
        let reply = provider.chat(&request, &mut |_| {}).await;
        let usage = match &reply {
            Ok(reply) => Some(reply.usage),
            Err(GatewayError::BadCall { usage, .. }) => Some(*usage),
            Err(_) => None,
        };
        let step = reader.replied(reply);
        let found = reader.found().to_vec();
        let (app, bench, bill) = (app.clone(), bench.clone(), Arc::clone(&bill));
        blocking(move || {
            bench.change(&app, |wb, at| {
                wb.datasheet_replied(id, &bill, usage.unwrap_or_default(), found, at);
                Ok(())
            })
        })
        .await??;
        match step {
            Step::Ask => {}
            Step::Again(again) => tokio::time::sleep(Duration::from_secs(again.wait_s)).await,
            Step::Done(end) => return Ok(end),
        }
    }
}

// ---- Files dropped on the window ---------------------------------------------

/// The user drags files over the window and drops them. The core hears of
/// it itself: the window names no path (F-810). Outside the form of a new
/// component nothing happens.
pub fn on_window_event<R: Runtime>(window: &tauri::Window<R>, event: &tauri::WindowEvent) {
    let tauri::WindowEvent::DragDrop(event) = event else {
        return;
    };
    let (app, bench) = (
        window.app_handle().clone(),
        window.state::<Bench>().inner().clone(),
    );
    match event {
        tauri::DragDropEvent::Enter { .. } => held(&app, bench, true),
        tauri::DragDropEvent::Leave => held(&app, bench, false),
        tauri::DragDropEvent::Drop { paths, .. } => dropped(&app, bench, paths.clone()),
        _ => {}
    }
}

fn held<R: Runtime>(app: &AppHandle<R>, bench: Bench, over: bool) {
    if !takes_files(&bench) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        bench.change(&app, |wb, _| {
            wb.component_files().over(over);
            Ok(())
        })
    });
}

/// Takes the files the user dropped at `paths`, if the form is open.
pub fn dropped<R: Runtime>(app: &AppHandle<R>, bench: Bench, paths: Vec<PathBuf>) {
    if !takes_files(&bench) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let looker = app.state::<Looker>();
        if let Err(why) = take(&app, &bench, &looker, paths).await {
            crate::report!("the dropped files were not read: {}", why.detail);
        }
    });
}

/// Whether the form is open, as the window shows it: a drag must not wait for
/// a rebuild.
fn takes_files(bench: &Bench) -> bool {
    bench.snapshot().slices.component_files.open
}

#[cfg(test)]
mod tests;

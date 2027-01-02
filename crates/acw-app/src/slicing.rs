//! What a part or a whole build plate takes to print, as the slicer works it
//! out: time, filament, support and cost (F-510, F-511; architecture, "Print
//! time and cost").
//!
//! The app runs the user's slicer without a window on the file of each part
//! that prints, and of each plate, once the checks are done, and reads the
//! numbers from the G-code. The slicer is a program of its own (NF-25), it gets a folder
//! of its own to write to, and nothing here prints (F-810).
//!
//! This module holds three things: what the workbench keeps of it
//! ([`Slicing`]), what the window shows ([`SlicingView`]), and [`slice`],
//! which runs the slicer on a thread that holds no model. A slicer that
//! fails is a note beside the part: it blocks nothing, and the app's own
//! estimate of the mass stays.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use acw_checks::{Kept, Status, support_angle_deg};
use acw_print::Target;
use acw_print::open::{Installed, SlicerApp};
use acw_print::slice::{Job, PART, Profile, Sliced, Unsuited};
use acw_print::slicer::Places;
use acw_tools::geometry::{PlateNow, PlateToSlice, ToSlice};
use acw_tools::shopping::PrintTimes;
use acw_tools::test_piece::Asked;
use serde::Serialize;

use crate::checks::{ChecksState, Of, PartChecksView};
use crate::print_dialog::{FILE, Packed};
use crate::settings::PrintingSettings;

/// How long a slicer may take for a part or a plate. A plate full of supports takes a
/// slow computer some minutes.
pub const LIMIT: Duration = Duration::from_secs(300);

/// How long the model has been left alone before a slicer starts, so that a
/// slider that is dragged does not start one at each step.
pub const QUIET: Duration = Duration::from_secs(1);

/// How often a running slicer is looked at.
const LOOK: Duration = Duration::from_millis(25);

/// How many results are kept.
const ROOM: usize = 256;

/// The slicing slice.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SlicingView {
    /// Whether the app slices in the background, as the user set it.
    pub on: bool,
    /// The currency of the prices.
    pub currency: String,
    /// What a kilogram of each material costs, by the material's id.
    pub prices: std::collections::BTreeMap<String, f64>,
    /// The parts of the committed model that a slicer slices, in the model's
    /// order. A part that is made for nothing or does not rebuild is not
    /// among them, and no part is without a slicer.
    pub parts: Vec<PartSlicing>,
    /// The build plates that a slicer slices, by number. A plate that cannot
    /// be printed as it is is not among them.
    pub plates: Vec<PlateSlicing>,
    /// The test piece whose form is open (F-513). `None` for none, and while
    /// nothing slices it.
    pub test_piece: Option<TestPieceSlicing>,
}

impl SlicingView {
    /// What the window shows of `parts`, `plates` and `test_piece` with the
    /// user's settings.
    pub fn new(
        printing: &PrintingSettings,
        parts: Vec<PartSlicing>,
        plates: Vec<PlateSlicing>,
        test_piece: Option<TestPieceSlicing>,
    ) -> Self {
        Self {
            on: printing.slices,
            currency: printing.currency.clone(),
            prices: printing.prices_per_kg.clone(),
            parts,
            plates,
            test_piece,
        }
    }
}

impl Default for SlicingView {
    fn default() -> Self {
        Self::new(&PrintingSettings::default(), Vec::new(), Vec::new(), None)
    }
}

/// What a slicer says of one part. While neither `sliced` nor `not_sliced`
/// is there, the part waits for it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PartSlicing {
    pub part: String,
    /// Whether it is sliced with support, since a print check says that it
    /// needs some.
    pub supports: bool,
    pub sliced: Option<SlicedView>,
    pub not_sliced: Option<NotSliced>,
}

/// What a slicer says of a build plate, as [`PartSlicing`] of a part.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlateSlicing {
    pub plate: u32,
    /// Whether it is sliced with support, since a part on it needs some.
    pub supports: bool,
    pub sliced: Option<SlicedView>,
    pub not_sliced: Option<NotSliced>,
}

/// What a slicer says of a test piece, as [`PartSlicing`] of a part.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TestPieceSlicing {
    /// Whether it is sliced with support, since a block hangs over.
    pub supports: bool,
    pub sliced: Option<SlicedView>,
    pub not_sliced: Option<NotSliced>,
}

/// The numbers for a part or a plate, and what they were worked out with.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SlicedView {
    #[serde(flatten)]
    pub sliced: Sliced,
    pub profile: Profile,
    /// What its filament costs. `None` until the user enters the material's
    /// price.
    pub cost: Option<Cost>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Cost {
    pub amount: f64,
    pub currency: String,
}

/// Why a part has no numbers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NotSliced {
    /// One of `too_big`, `no_file`, `unknown_slicer`, `no_presets`,
    /// `no_printer`, `no_filament`, `presets_unreadable`, `not_started`,
    /// `failed` and `too_slow`, and in the print dialog `no_slicer` and
    /// `not_for_connect`.
    pub code: &'static str,
    /// The slicer's name.
    pub slicer: Option<String>,
    /// What went wrong, where the code does not say it: the slicer's own
    /// words, or the kind of a system error. It names no path (NF-13).
    pub detail: Option<String>,
}

impl NotSliced {
    fn new(code: &'static str, slicer: Option<&Installed>, detail: Option<String>) -> Self {
        Self {
            code,
            slicer: slicer.map(|s| s.name.clone()),
            detail,
        }
    }

    fn unsuited(slicer: &Installed, why: Unsuited) -> Self {
        let (code, detail) = match why {
            Unsuited::Unknown => ("unknown_slicer", None),
            Unsuited::NoPresets => ("no_presets", None),
            Unsuited::Printer => ("no_printer", None),
            Unsuited::Filament => ("no_filament", None),
            Unsuited::Unreadable { detail } => ("presets_unreadable", Some(detail)),
            Unsuited::NotForConnect => ("not_for_connect", None),
        };
        Self::new(code, Some(slicer), detail)
    }
}

/// A result as it is kept.
#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    pub sliced: Sliced,
    pub profile: Profile,
    /// The file for the printer, for an [`Order`] to print.
    pub packed: Option<Arc<Packed>>,
}

/// What a slicer is asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subject {
    Part(String),
    /// The build plate with this number (F-511).
    Plate(u32),
    /// The test piece whose form is open (F-513).
    TestPiece(Asked),
}

/// A part or a build plate that is to be sliced.
#[derive(Debug, Clone, PartialEq)]
pub struct Order {
    pub subject: Subject,
    /// Names the result: the file, the target and whether it gets support.
    pub key: String,
    /// Its 3MF in the project's cache, and the key the gate knows it
    /// by ([`ToSlice::key`]).
    pub file: PathBuf,
    pub file_key: String,
    pub target: Target,
    pub supports: bool,
    /// Whether the print dialog waits for it (F-807), so its result comes
    /// with the file for the printer.
    pub print: bool,
}

/// A part of the model or of a waiting change, or a plate of the model, as
/// far as its slicing goes.
#[derive(Debug, Clone, PartialEq)]
struct Wanted {
    of: Of,
    subject: Subject,
    supports: bool,
    key: String,
    to_slice: ToSlice,
    print: bool,
}

/// What the slicers said of a file so far. Both are `None` while it waits.
struct Known {
    sliced: Option<SlicedView>,
    not_sliced: Option<NotSliced>,
}

/// What the workbench knows of the slicing.
#[derive(Debug, Default)]
pub struct Slicing {
    /// The slicers that are there, the one to try first at the front. The
    /// results are theirs.
    by: Vec<Installed>,
    kept: Kept<NotSliced, Done>,
    /// What can be sliced now, the one to slice first at the front.
    wanted: Vec<Wanted>,
    /// What the window shows of the model, and of a waiting change.
    model: Vec<PartSlicing>,
    ghost: Vec<PartSlicing>,
    plates: Vec<PlateSlicing>,
    test_piece: Option<TestPieceSlicing>,
    /// What came of the job for the print dialog, by its key. One is kept at
    /// a time, since each has a large file.
    print: Option<(String, Result<Done, NotSliced>)>,
    /// The key of each part's result, or `None` while its checks run. A part
    /// whose two keys differ is one the waiting change alters.
    keys: Vec<(Of, String, Option<String>)>,
}

impl Slicing {
    /// Forgets what the parts are, as their project closes. The results
    /// stay: they are kept by what a part is.
    pub fn clear(&mut self) {
        self.wanted.clear();
        self.model.clear();
        self.ghost.clear();
        self.plates.clear();
        self.test_piece = None;
        self.keys.clear();
    }

    /// The slicers to slice with from now on. What others said does not
    /// count for them.
    pub fn use_slicers(&mut self, by: Vec<Installed>) {
        if self.by != by {
            self.by = by;
            self.again();
        }
    }

    /// Whether there is anything to slice with.
    pub fn has_slicer(&self) -> bool {
        !self.by.is_empty()
    }

    /// The slicers to try for `order`, the first one first.
    pub fn slicers_for(&self, order: &Order) -> Vec<Installed> {
        if order.print {
            self.packers().cloned().collect()
        } else {
            self.by.clone()
        }
    }

    /// The slicers that write a plate as Bambu Connect takes it.
    fn packers(&self) -> impl Iterator<Item = &Installed> {
        let packs = |s: &&Installed| s.app.is_some_and(SlicerApp::packs_for_connect);
        self.by.iter().filter(packs)
    }

    /// What came of the job for the print dialog, of which `to_slice` is what
    /// the slicer gets. `None` while it waits: it is then sliced before
    /// anything else.
    pub fn follow_print(
        &mut self,
        subject: Subject,
        to_slice: ToSlice,
        supports: bool,
    ) -> Option<Result<Done, NotSliced>> {
        if let Some(why) = not_for_a_slicer(&to_slice) {
            return Some(Err(why));
        }
        if self.packers().next().is_none() {
            return Some(Err(NotSliced::new("no_slicer", None, None)));
        }
        let key = format!("{PRINT}{}", key(&to_slice, supports));
        let there = |done: &Result<Done, NotSliced>| match done {
            Ok(done) => done.packed.as_ref().is_some_and(|packed| packed.is_there()),
            Err(_) => true,
        };
        if let Some((_, done)) = (self.print.as_ref()).filter(|(k, done)| *k == key && there(done))
        {
            return Some(done.clone());
        }
        self.print = None;
        self.wanted.push(Wanted {
            of: Of::Saved,
            subject,
            supports,
            key,
            to_slice,
            print: true,
        });
        None
    }

    /// Lets go of the job for the print dialog, and of its file.
    pub fn forget_print(&mut self) {
        self.print = None;
    }

    /// Brings the parts up to the model. `checks` are those of `of`, and
    /// `to_slice` gives a part as the slicer gets it.
    pub fn follow(
        &mut self,
        of: Of,
        checks: &[PartChecksView],
        printing: &PrintingSettings,
        mut to_slice: impl FnMut(&str) -> Option<ToSlice>,
    ) {
        for checked in checks {
            let Some(view) = self.part(of, checked, printing, &mut to_slice) else {
                continue;
            };
            match of {
                Of::Saved => self.model.push(view),
                Of::Staged => self.ghost.push(view),
            }
        }
    }

    /// Brings the build `plates` of the model up to it. `to_slice` gives a
    /// plate as the slicer gets it, or `None` while a rebuild or a check of
    /// a part on it waits. It comes after the parts' [`Slicing::follow`].
    pub fn follow_plates(
        &mut self,
        plates: &[PlateNow],
        printing: &PrintingSettings,
        mut to_slice: impl FnMut(u32) -> Option<PlateToSlice>,
    ) {
        for plate in plates.iter().filter(|plate| plate.is_printable()) {
            let mut view = PlateSlicing {
                plate: plate.number,
                supports: plate.supports() == Some(true),
                sliced: None,
                not_sliced: None,
            };
            if let Some(ready) = to_slice(plate.number) {
                view.supports = ready.supports;
                let key = key(&ready.plate, ready.supports);
                let subject = Subject::Plate(plate.number);
                let known = self.known(
                    Of::Saved,
                    subject,
                    key,
                    ready.supports,
                    ready.plate,
                    printing,
                );
                view.sliced = known.sliced;
                view.not_sliced = known.not_sliced;
            }
            self.plates.push(view);
        }
    }

    /// Follows the test piece `asked` for, of which `to_slice` is what the
    /// slicer gets, and whether it prints with supports.
    pub fn follow_test_piece(
        &mut self,
        asked: &Asked,
        printing: &PrintingSettings,
        to_slice: Option<(ToSlice, bool)>,
    ) {
        let Some((to_slice, supports)) = to_slice else {
            return;
        };
        let key = key(&to_slice, supports);
        let subject = Subject::TestPiece(asked.clone());
        let known = self.known(Of::Saved, subject, key, supports, to_slice, printing);
        self.test_piece = Some(TestPieceSlicing {
            supports,
            sliced: known.sliced,
            not_sliced: known.not_sliced,
        });
    }

    fn part(
        &mut self,
        of: Of,
        checked: &PartChecksView,
        printing: &PrintingSettings,
        to_slice: &mut impl FnMut(&str) -> Option<ToSlice>,
    ) -> Option<PartSlicing> {
        let mut view = PartSlicing {
            part: checked.part.clone(),
            supports: needs_support(checked),
            sliced: None,
            not_sliced: None,
        };
        match checked.state {
            // Whether it needs support is not known yet.
            ChecksState::Checking => {
                self.keys.push((of, checked.part.clone(), None));
                return Some(view);
            }
            ChecksState::Unchecked => return None,
            ChecksState::Checked if checked.error.is_some() => return None,
            ChecksState::Checked => {}
        }
        let to_slice = to_slice(&checked.part)?;
        let key = key(&to_slice, view.supports);
        self.keys
            .push((of, checked.part.clone(), Some(key.clone())));
        let subject = Subject::Part(checked.part.clone());
        let known = self.known(of, subject, key, view.supports, to_slice, printing);
        view.sliced = known.sliced;
        view.not_sliced = known.not_sliced;
        Some(view)
    }

    /// What is known of `subject`, which is wanted from here on while nothing
    /// is.
    fn known(
        &mut self,
        of: Of,
        subject: Subject,
        key: String,
        supports: bool,
        to_slice: ToSlice,
        printing: &PrintingSettings,
    ) -> Known {
        let not = |not_sliced| Known {
            sliced: None,
            not_sliced: Some(not_sliced),
        };
        if let Some(why) = not_for_a_slicer(&to_slice) {
            return not(why);
        }
        match self.kept.get(&key) {
            Some(Ok(done)) => {
                return Known {
                    sliced: Some(SlicedView {
                        cost: printing.cost(&to_slice.target.material.id, done.sliced.grams),
                        sliced: done.sliced,
                        profile: done.profile,
                    }),
                    not_sliced: None,
                };
            }
            Some(Err(why)) => return not(why),
            // A part a waiting change leaves alone is there already.
            None if self.wanted.iter().any(|w| w.key == key) => {}
            None => self.wanted.push(Wanted {
                of,
                subject,
                supports,
                key,
                to_slice,
                print: false,
            }),
        }
        Known {
            sliced: None,
            not_sliced: None,
        }
    }

    /// Puts what the user looks at first: the test piece whose form is open
    /// and the parts a waiting change adds or alters, then the altered ones
    /// as they are, then the `selected` ones, then the build plates.
    pub fn sort(&mut self, selected: &[String]) {
        let keys = &self.keys;
        let key = |of: Of, part: &str| keys.iter().find(|k| k.0 == of && k.1 == part).map(|k| &k.2);
        let altered = |part: &str| {
            let now = key(Of::Staged, part);
            now.is_some() && now != key(Of::Saved, part)
        };
        self.wanted.sort_by_key(|w| match (&w.subject, w.of) {
            _ if w.print => 0,
            (Subject::TestPiece(_), _) => 0,
            (_, Of::Staged) => 0,
            (Subject::Part(part), Of::Saved) if altered(part) => 1,
            (Subject::Part(part), Of::Saved) if selected.contains(part) => 2,
            (Subject::Plate(_), Of::Saved) => 3,
            (Subject::Part(_), Of::Saved) => 4,
        });
    }

    /// What the window shows of the parts of `of`.
    pub fn parts(&self, of: Of) -> &[PartSlicing] {
        match of {
            Of::Saved => &self.model,
            Of::Staged => &self.ghost,
        }
    }

    /// What the window shows of the build plates.
    pub fn plates(&self) -> &[PlateSlicing] {
        &self.plates
    }

    /// What the window shows of the test piece.
    pub fn test_piece(&self) -> Option<&TestPieceSlicing> {
        self.test_piece.as_ref()
    }

    /// How long one piece of each part of the committed model prints, in
    /// seconds, for the shopping list (F-706).
    pub fn times(&self) -> PrintTimes {
        let timed =
            |row: &PartSlicing| Some((row.part.clone(), row.sliced.as_ref()?.sliced.time_s));
        self.model.iter().filter_map(timed).collect()
    }

    /// What may be sliced now: while the print dialog waits for its job,
    /// nothing else.
    fn due(&self) -> &[Wanted] {
        let print = self.wanted.iter().find(|w| w.print);
        print.map_or(self.wanted.as_slice(), std::slice::from_ref)
    }

    /// Whether the print dialog waits for a file for the slicer.
    pub fn print_wants_file(&self) -> bool {
        self.due()
            .iter()
            .any(|w| w.print && w.to_slice.file.is_none())
    }

    /// What the next file is to be written for.
    pub fn wants_file(&self) -> Option<(Of, &Subject)> {
        let next = self.due().iter().find(|w| w.to_slice.file.is_none())?;
        Some((next.of, &next.subject))
    }

    /// What to slice next, whose file is in the folder `files`.
    pub fn next(&self, files: &Path) -> Option<Order> {
        self.due().iter().find_map(|w| {
            let Some(Ok(file)) = &w.to_slice.file else {
                return None;
            };
            Some(Order {
                subject: w.subject.clone(),
                key: w.key.clone(),
                file: files.join(file),
                file_key: w.to_slice.key.clone(),
                target: w.to_slice.target.clone(),
                supports: w.supports,
                print: w.print,
            })
        })
    }

    /// Whether a file is there and nobody sliced it yet.
    pub fn is_ready(&self) -> bool {
        self.due()
            .iter()
            .any(|w| matches!(w.to_slice.file, Some(Ok(_))))
    }

    /// Whether `order` is still to be sliced. One the user only gets numbers
    /// from gives way to one they wait for to print.
    pub fn wants(&self, order: &Order) -> bool {
        self.due().iter().any(|w| w.key == order.key)
    }

    /// Keeps what came of `order`.
    pub fn done(&mut self, order: &Order, outcome: Result<Done, NotSliced>) {
        if !order.print {
            self.kept.put(order.key.clone(), outcome, ROOM);
            return;
        }
        // Its numbers are those the slicer in use gives without the file.
        if let (Ok(done), Some(key)) = (&outcome, order.key.strip_prefix(PRINT))
            && self.by.first().and_then(|slicer| slicer.app) == Some(done.profile.slicer)
        {
            let numbers = Done {
                packed: None,
                ..done.clone()
            };
            self.kept.put(key.to_owned(), Ok(numbers), ROOM);
        }
        // Another one may be wanted meanwhile, or none.
        if self.wants(order) {
            self.print = Some((order.key.clone(), outcome));
        }
    }

    /// Lets go of what the slicers said, so that every part is sliced again:
    /// the user may have changed the slicer's own settings.
    pub fn again(&mut self) {
        self.kept = Kept::default();
        self.print = None;
    }
}

/// What the key of a job for the print dialog starts with.
const PRINT: &str = "print ";

/// Why `to_slice` goes to no slicer.
fn not_for_a_slicer(to_slice: &ToSlice) -> Option<NotSliced> {
    if !to_slice.fits {
        return Some(NotSliced::new("too_big", None, None));
    }
    let Some(Err(err)) = &to_slice.file else {
        return None;
    };
    // The worker's own words may name a path (NF-13).
    let code = err.code.as_str().to_owned();
    Some(NotSliced::new("no_file", None, Some(code)))
}

/// What names the result of `to_slice`. The target is part of it with every
/// value, since an update of a target keeps its name.
fn key(to_slice: &ToSlice, supports: bool) -> String {
    let target = serde_json::to_string(&to_slice.target).unwrap_or_default();
    format!("{} {supports} {target}", to_slice.key)
}

/// Whether the part prints only with support: a check found a place that
/// hangs over, whether or not the user accepted it.
pub fn needs_support(checked: &PartChecksView) -> bool {
    checked
        .results
        .iter()
        .any(|result| result.check.hangs() && matches!(result.status, Status::Warn | Status::Fail))
}

/// How a command ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    /// By itself, well or not: what it wrote says which.
    Itself,
    /// It was stopped, since nobody needs its answer any more.
    Stopped,
    /// It was stopped at the time limit.
    TooSlow,
    /// It did not start: the kind of the error.
    NotStarted(String),
}

/// Runs a command until it ends, the time is up or `needed` says no, and
/// leaves nothing of it running: [`run`], or a test's stand-in.
pub type Runner = Arc<dyn Fn(Command, Duration, &dyn Fn() -> bool) -> Ended + Send + Sync>;

/// What the slicing needs of this computer.
pub struct Workshop {
    /// Where the slicers keep their settings.
    pub places: Places,
    /// The folder the app may write to. The job's folder is made in it and
    /// goes with the job.
    pub cache: PathBuf,
    pub run: Runner,
    /// How long a slicer may take, as [`LIMIT`], and how long it waits, as
    /// [`QUIET`].
    pub limit: Duration,
    pub quiet: Duration,
}

/// Slices `order` with the first of the slicers `by` that has presets for
/// its target. `None` when `needed` says no meanwhile.
///
/// It runs for seconds to minutes and holds nothing of the app.
pub fn slice(
    order: &Order,
    by: &[Installed],
    workshop: &Workshop,
    needed: &dyn Fn() -> bool,
) -> Option<Result<Done, NotSliced>> {
    let mut why = None;
    for slicer in by {
        if !needed() {
            return None;
        }
        // A check said that it needs them, so the checks' rules are there.
        let supports = order.supports.then(support_angle_deg).flatten();
        let job = Job::new(slicer, &workshop.places, &order.target, supports);
        let job = if order.print {
            job.and_then(Job::to_print)
        } else {
            job
        };
        match job {
            Ok(job) => return run_job(order, slicer, &job, workshop, needed),
            // The slicer in use says why, not one the user may not know of.
            Err(unsuited) => {
                why.get_or_insert_with(|| NotSliced::unsuited(slicer, unsuited));
            }
        }
    }
    why.map(Err)
}

fn run_job(
    order: &Order,
    slicer: &Installed,
    job: &Job,
    workshop: &Workshop,
    needed: &dyn Fn() -> bool,
) -> Option<Result<Done, NotSliced>> {
    let refused =
        |code, detail: String| Some(Err(NotSliced::new(code, Some(slicer), Some(detail))));
    clear_left_behind(&workshop.cache, SystemTime::now());
    let folder = Folder(
        workshop
            .cache
            .join(format!("{FOLDER}{}", std::process::id())),
    );
    // One a crash of the app left behind, under the same process id.
    let _ = std::fs::remove_dir_all(&folder.0);
    if let Err(err) = job.write(&folder.0) {
        return refused("failed", err.kind().to_string());
    }
    // The slicer gets a copy, so it never reads the project's folder.
    if let Err(err) = std::fs::copy(&order.file, folder.0.join(PART)) {
        return refused("no_file", err.kind().to_string());
    }
    let command = job.command(&slicer.program, &folder.0);
    match (workshop.run)(command, workshop.limit, needed) {
        Ended::Itself => {}
        Ended::Stopped => return None,
        Ended::TooSlow => {
            return Some(Err(NotSliced::new("too_slow", Some(slicer), None)));
        }
        Ended::NotStarted(kind) => return refused("not_started", kind),
    }
    let sliced = match job.read(&folder.0) {
        Ok(sliced) => sliced,
        Err(detail) => return refused("failed", detail),
    };
    let mut done = Done {
        sliced,
        profile: job.profile.clone(),
        packed: None,
    };
    if order.print {
        match Packed::new(job, &folder.0, &order.target, &workshop.cache) {
            Ok(packed) => done.packed = Some(Arc::new(packed)),
            Err(detail) => return refused("failed", detail),
        }
    }
    Some(Ok(done))
}

/// What the name of a job's folder starts with. The app's process id
/// follows, since the app may be open twice.
const FOLDER: &str = "slice-";

/// The age from which a job's folder is of no running app: many times what
/// a slicer may take.
const LEFT_BEHIND: Duration = Duration::from_secs(60 * 60);

/// The age from which the file of a print dialog is of no running app. One
/// that a dialog still shows is sliced again.
const PRINT_LEFT_BEHIND: Duration = Duration::from_secs(24 * 60 * 60);

/// Removes the jobs' folders and files that a crash of the app left in
/// `cache` long before `now`. A large part's G-code takes a hundred
/// megabytes.
fn clear_left_behind(cache: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(cache) else {
        return;
    };
    for entry in entries.flatten() {
        let older = |than: Duration| {
            let written = entry.metadata().ok()?.modified().ok()?;
            Some(now.duration_since(written).ok()? > than)
        };
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(FOLDER) && older(LEFT_BEHIND) == Some(true) {
            let _ = std::fs::remove_dir_all(entry.path());
        } else if name.starts_with(FILE) && older(PRINT_LEFT_BEHIND) == Some(true) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// A folder that goes with its owner.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        // On Windows a virus scanner may still hold a file: the next job
        // clears the folder first.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// How much a slicer gives way to the other programs on Linux, from 0 to 19.
#[cfg(unix)]
const NICE: i32 = 10;

/// Runs `command` in the background, behind the user's other programs, as
/// [`Runner`] says.
pub fn run(mut command: Command, limit: Duration, needed: &dyn Fn() -> bool) -> Ended {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    crate::outside::without_the_apps_own(&mut command);
    // It leads a group of its own, so stopping it stops what it started,
    // such as the program under a launcher script.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        std::os::windows::process::CommandExt::creation_flags(
            &mut command,
            CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS,
        );
    }
    let started = Instant::now();
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => return Ended::NotStarted(err.kind().to_string()),
    };
    #[cfg(unix)]
    let group = i32::try_from(child.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw);
    #[cfg(unix)]
    if let Some(group) = group {
        let _ = rustix::process::setpriority_process(Some(group), NICE);
    }
    let ended = loop {
        match child.try_wait() {
            Ok(Some(_)) => break Ended::Itself,
            Ok(None) if !needed() => break Ended::Stopped,
            Ok(None) if started.elapsed() >= limit => break Ended::TooSlow,
            Ok(None) => std::thread::sleep(LOOK),
            Err(err) => break Ended::NotStarted(err.kind().to_string()),
        }
    };
    // What it started goes too, also when it ended by itself.
    #[cfg(unix)]
    if let Some(group) = group {
        let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
    }
    if ended != Ended::Itself {
        let _ = child.kill();
        let _ = child.wait();
    }
    ended
}

#[cfg(test)]
mod tests {
    use super::*;
    use acw_print::open::SlicerApp;
    use acw_print::{Catalog, SelectionChange};

    /// Never says that its answer is not needed any more.
    fn always() -> bool {
        true
    }

    /// This test program, which then runs only [`a_program_that_takes_long`].
    fn takes(seconds: &str) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", "slicing::tests::a_program_that_takes_long"])
            .env("ACW_TEST_TAKES_S", seconds);
        command
    }

    /// No test by itself: a program that takes as long as it is told.
    #[test]
    fn a_program_that_takes_long() {
        if let Ok(seconds) = std::env::var("ACW_TEST_TAKES_S") {
            std::thread::sleep(Duration::from_secs(seconds.parse().unwrap()));
        }
    }

    #[test]
    fn a_program_ends_by_itself_at_the_limit_or_once_nobody_needs_it() {
        let long = Duration::from_secs(60);
        assert_eq!(run(takes("0"), long, &always), Ended::Itself);
        let started = Instant::now();
        assert_eq!(
            run(takes("50"), Duration::from_millis(50), &always),
            Ended::TooSlow
        );
        let until = Instant::now() + Duration::from_millis(50);
        assert_eq!(
            run(takes("50"), long, &|| Instant::now() < until),
            Ended::Stopped
        );
        assert!(started.elapsed() < Duration::from_secs(20));
        let missing = Command::new("acw-no-such-program");
        assert!(matches!(
            run(missing, long, &always),
            Ended::NotStarted(kind) if kind.contains("not found")
        ));
    }

    /// An AppImage and Flatpak start the slicer as a program of its own.
    #[cfg(unix)]
    #[test]
    fn what_a_program_started_goes_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut command = Command::new("sh");
        command
            .args(["-c", "sleep 50 & echo $! > child; wait"])
            .current_dir(dir.path());
        let child = || std::fs::read_to_string(dir.path().join("child")).unwrap_or_default();
        let ended = run(command, Duration::from_secs(20), &|| {
            !child().ends_with('\n')
        });
        assert_eq!(ended, Ended::Stopped);
        let pid = child().trim().parse().unwrap();
        let pid = rustix::process::Pid::from_raw(pid).unwrap();
        let since = Instant::now();
        // Whoever takes in the orphan may leave it as a zombie for a moment.
        while rustix::process::test_kill_process(pid).is_ok() && !is_zombie(pid) {
            assert!(since.elapsed() < Duration::from_secs(5), "it goes on");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Whether the process ended and only its entry is left.
    #[cfg(unix)]
    fn is_zombie(pid: rustix::process::Pid) -> bool {
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", pid.as_raw_nonzero()));
        stat.is_ok_and(|stat| stat.contains(") Z "))
    }

    /// The made-up presets of `acw-print`'s tests.
    fn places() -> Places {
        Places {
            config: Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../acw-print/tests/slicer")),
            home: None,
        }
    }

    fn installed(app: Option<SlicerApp>, name: &str) -> Installed {
        Installed {
            app,
            name: name.into(),
            program: acw_print::open::Program::File(name.into()),
        }
    }

    fn order(dir: &Path) -> Order {
        let catalog = Catalog::builtin().unwrap();
        let change = SelectionChange {
            printer: Some("bambu-lab-p1s".into()),
            material: Some("pla".into()),
            ..SelectionChange::default()
        };
        let file = dir.join("wedge.3mf");
        std::fs::write(&file, "a 3MF").unwrap();
        Order {
            subject: Subject::Part("wedge".into()),
            key: "k".into(),
            file,
            file_key: "f".into(),
            target: catalog
                .resolve(&catalog.select(None, &change).unwrap())
                .unwrap(),
            supports: false,
            print: false,
        }
    }

    /// A slicer that ends as `ended` and leaves `gcode`, if any.
    fn workshop(dir: &Path, ended: Ended, gcode: Option<&'static str>) -> Workshop {
        Workshop {
            places: places(),
            cache: dir.join("cache"),
            run: Arc::new(move |command: Command, _, _: &dyn Fn() -> bool| {
                let folder = command.get_current_dir().unwrap();
                assert_eq!(std::fs::read(folder.join(PART)).unwrap(), b"a 3MF");
                if let Some(gcode) = gcode {
                    std::fs::write(folder.join("out/plate_1.gcode"), gcode).unwrap();
                }
                ended.clone()
            }),
            limit: LIMIT,
            quiet: Duration::ZERO,
        }
    }

    const GCODE: &str = "; total estimated time: 58m 3s\n; total filament weight [g] : 18.90\n";

    #[test]
    fn the_first_slicer_with_presets_for_the_target_slices() {
        let dir = tempfile::tempdir().unwrap();
        let order = order(dir.path());
        let own = installed(None, "My slicer");
        let bambu = installed(Some(SlicerApp::BambuStudio), "Bambu Studio");
        let works = workshop(dir.path(), Ended::Itself, Some(GCODE));
        let by = [own.clone(), bambu.clone()];
        let done = slice(&order, &by, &works, &always).unwrap().unwrap();
        assert_eq!((done.sliced.time_s, done.sliced.grams), (3483, 18.9));
        assert_eq!(done.profile.slicer, SlicerApp::BambuStudio);
        assert_eq!(done.profile.printer, "Bambu Lab P1S 0.4 nozzle");
        // Nothing of the job stays.
        assert_eq!(
            std::fs::read_dir(dir.path().join("cache")).unwrap().count(),
            0
        );

        // Without one that can, the slicer in use says why.
        let why = |by: &[Installed]| slice(&order, by, &works, &always).unwrap().unwrap_err();
        let unknown = why(&[own]);
        assert_eq!(unknown.code, "unknown_slicer");
        assert_eq!(unknown.slicer.as_deref(), Some("My slicer"));
        let prusa = installed(Some(SlicerApp::PrusaSlicer), "PrusaSlicer");
        assert_eq!(why(&[prusa]).code, "no_presets");
        assert_eq!(slice(&order, &[bambu], &works, &|| false), None);
    }

    /// F-807: a job to print comes with the file for the printer, which goes
    /// with the job, and with a picture of what is in it.
    #[test]
    fn a_job_to_print_comes_with_its_file_and_its_picture() {
        const MOVES: &str = "; total estimated time: 58m 3s\n; total filament weight [g] : 18.90\n\
             M83\n; Z_HEIGHT: 0.2\n; LAYER_HEIGHT: 0.2\nG1 X118 Y118 F9000\n\
             ; FEATURE: Outer wall\n; LINE_WIDTH: 0.42\nG1 X138 Y118 E1\nG1 X138 Y138 E1\n";
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache");
        let mut order = order(dir.path());
        order.print = true;
        let packs = |packed: bool| Workshop {
            run: Arc::new(move |command: Command, _, _: &dyn Fn() -> bool| {
                let folder = command.get_current_dir().unwrap();
                let args: Vec<_> = command.get_args().collect();
                let name = args.iter().position(|arg| *arg == "--export-3mf").unwrap() + 1;
                std::fs::write(folder.join("out/plate_1.gcode"), MOVES).unwrap();
                if packed {
                    let file = std::fs::File::create(folder.join("out").join(args[name])).unwrap();
                    let mut zip = zip::ZipWriter::new(file);
                    let options = zip::write::SimpleFileOptions::default();
                    for name in ["Metadata/plate_1.gcode", "Metadata/slice_info.config"] {
                        zip.start_file(name, options).unwrap();
                    }
                    zip.finish().unwrap();
                }
                Ended::Itself
            }),
            ..workshop(dir.path(), Ended::Itself, None)
        };
        let bambu = installed(Some(SlicerApp::BambuStudio), "Bambu Studio");
        let files = || std::fs::read_dir(&cache).unwrap().count();

        let by = std::slice::from_ref(&bambu);
        let done = slice(&order, by, &packs(true), &always).unwrap().unwrap();
        assert_eq!(done.sliced.time_s, 3483);
        let packed = done.packed.unwrap();
        assert!(packed.is_there());
        assert_eq!(packed.id.len(), acw_tools::tools::start_print::JOB_LEN);
        assert!(packed.png.as_ref().unwrap().starts_with(b"\x89PNG"));
        assert_eq!(files(), 1);
        drop(packed);
        assert_eq!(files(), 0);

        // Without the file there is nothing to print, whatever the numbers
        // say, and PrusaSlicer has none that Bambu Connect takes.
        let why = |by: Installed, shop: &Workshop| {
            slice(&order, &[by], shop, &always).unwrap().unwrap_err()
        };
        assert_eq!(why(bambu, &packs(false)).code, "failed");
        assert_eq!(files(), 0);
    }

    /// F-807: what the user waits for in the print dialog is sliced before
    /// everything else, and stops what is being sliced for its numbers. Only
    /// a slicer whose file Bambu Connect takes slices it.
    #[test]
    fn a_job_for_the_print_dialog_goes_before_everything_else() {
        let dir = tempfile::tempdir().unwrap();
        let target = order(dir.path()).target;
        let to_slice = |part: &str, written: bool| ToSlice {
            key: part.to_string(),
            target: target.clone(),
            fits: true,
            file: written.then(|| Ok(format!("{part}.3mf"))),
        };
        let printing = PrintingSettings::default();
        let bambu = installed(Some(SlicerApp::BambuStudio), "Bambu Studio");
        let prusa = installed(Some(SlicerApp::PrusaSlicer), "PrusaSlicer");
        let mut slicing = Slicing::default();
        // The app follows the dialog first, then the parts.
        let follow = |slicing: &mut Slicing, written: bool| {
            slicing.clear();
            let subject = Subject::Part("b".into());
            let job = slicing.follow_print(subject, to_slice("b", written), false);
            let parts = ["a", "b"].map(checked);
            slicing.follow(Of::Saved, &parts, &printing, |p| Some(to_slice(p, true)));
            slicing.sort(&["a".into()]);
            job
        };
        slicing.use_slicers(vec![prusa.clone()]);
        let why = follow(&mut slicing, true).unwrap().unwrap_err();
        assert_eq!(why.code, "no_slicer");
        let running = slicing.next(dir.path()).unwrap();
        assert!(slicing.wants(&running) && !running.print);

        slicing.use_slicers(vec![bambu.clone(), prusa.clone()]);
        assert_eq!(follow(&mut slicing, false), None);
        assert!(!slicing.wants(&running));
        assert!(slicing.print_wants_file() && !slicing.is_ready());
        assert_eq!(slicing.next(dir.path()), None);
        assert_eq!(follow(&mut slicing, true), None);
        let job = slicing.next(dir.path()).unwrap();
        assert!(job.print && slicing.wants(&job));
        assert_eq!(slicing.slicers_for(&job), [bambu]);

        // Its numbers are the part's, too, and its file stays with the job.
        let profile = Profile {
            slicer: SlicerApp::BambuStudio,
            printer: "P".into(),
            process: "Q".into(),
            filament: "F".into(),
            layer_height_mm: 0.2,
            adjusted: false,
            support_angle_deg: None,
        };
        let sliced = Sliced {
            time_s: 60,
            grams: 1.0,
            support_grams: 0.0,
            support_cm3: 0.0,
        };
        let done = Done {
            sliced,
            profile,
            packed: Some(Packed::stand_in(dir.path(), "a job")),
        };
        slicing.done(&job, Ok(done.clone()));
        assert_eq!(follow(&mut slicing, true), Some(Ok(done)));
        let b = &slicing.parts(Of::Saved)[1];
        assert_eq!(b.sliced.as_ref().unwrap().sliced.time_s, 60);
        assert_eq!(slicing.next(dir.path()).unwrap().subject, running.subject);

        // One that comes after the dialog closed is let go of, and so is one
        // whose file somebody removed.
        std::fs::remove_dir_all(dir.path()).unwrap();
        assert_eq!(follow(&mut slicing, true), None);
        slicing.forget_print();
        slicing.clear();
        slicing.done(&job, Err(NotSliced::new("failed", None, None)));
        assert_eq!(slicing.print, None);
    }

    /// The checks of `part`, done and passed.
    fn checked(part: &str) -> PartChecksView {
        PartChecksView {
            part: part.into(),
            state: ChecksState::Checked,
            made_for: None,
            results: Vec::new(),
            accepted: Vec::new(),
            with_supports: false,
            not_checked: Vec::new(),
            worst: None,
            error: None,
            fits: None,
            waiting_corrections: Vec::new(),
            components: Vec::new(),
            orientation: Default::default(),
        }
    }

    /// F-205: what the user waits for goes first: the part the change
    /// alters, that part as it is, then the selected one.
    #[test]
    fn a_waiting_change_goes_first_then_its_part_as_it_is_then_the_selected_one() {
        let dir = tempfile::tempdir().unwrap();
        let target = order(dir.path()).target;
        let parts: Vec<PartChecksView> = ["a", "b", "c", "d"].map(checked).into();
        let printing = PrintingSettings::default();
        let mut slicing = Slicing::default();
        for (of, version) in [(Of::Saved, 1), (Of::Staged, 2)] {
            slicing.follow(of, &parts, &printing, |part| {
                // The change alters `c` alone.
                let version = if part == "c" { version } else { 1 };
                Some(ToSlice {
                    key: format!("{part}-{version}"),
                    target: target.clone(),
                    fits: true,
                    file: Some(Ok(format!("{part}-{version}.3mf"))),
                })
            });
        }
        slicing.sort(&["b".into()]);
        let mut files = Vec::new();
        while let Some(next) = slicing.next(Path::new("")) {
            files.push(next.file.to_string_lossy().into_owned());
            slicing.wanted.retain(|w| w.key != next.key);
        }
        assert_eq!(
            files,
            ["c-2.3mf", "c-1.3mf", "b-1.3mf", "a-1.3mf", "d-1.3mf"]
        );
    }

    #[test]
    fn a_job_a_crash_left_behind_goes_and_that_of_another_window_stays() {
        let cache = tempfile::tempdir().unwrap();
        for folder in ["slice-1/out", "brep"] {
            std::fs::create_dir_all(cache.path().join(folder)).unwrap();
        }
        let is_there = |folder: &str| cache.path().join(folder).exists();
        let now = SystemTime::now();
        clear_left_behind(cache.path(), now + LIMIT);
        assert!(is_there("slice-1"));
        std::fs::write(cache.path().join("print-1-0123"), "a job").unwrap();
        clear_left_behind(cache.path(), now + 2 * LEFT_BEHIND);
        assert!(!is_there("slice-1") && is_there("brep"));
        // A dialog may be open for hours.
        assert!(is_there("print-1-0123"));
        clear_left_behind(cache.path(), now + 2 * PRINT_LEFT_BEHIND);
        assert!(!is_there("print-1-0123") && is_there("brep"));
    }

    #[test]
    fn a_slicer_that_fails_says_so_and_names_no_path() {
        let dir = tempfile::tempdir().unwrap();
        let mut order = order(dir.path());
        let bambu = [installed(Some(SlicerApp::BambuStudio), "Bambu Studio")];
        let ends = |ended, gcode, order: &Order| {
            let shop = workshop(dir.path(), ended, gcode);
            slice(order, &bambu, &shop, &always).map(|done| done.unwrap_err())
        };
        assert_eq!(ends(Ended::Stopped, None, &order), None);
        for (ended, gcode, code, detail) in [
            (Ended::TooSlow, None, "too_slow", None),
            (
                Ended::NotStarted("permission denied".into()),
                None,
                "not_started",
                Some("permission denied"),
            ),
            (Ended::Itself, None, "failed", Some("it wrote no G-code")),
        ] {
            let why = ends(ended, gcode, &order).unwrap();
            assert_eq!((why.code, why.detail.as_deref()), (code, detail));
            assert_eq!(why.slicer.as_deref(), Some("Bambu Studio"));
        }
        order.file = dir.path().join("gone.3mf");
        let why = ends(Ended::Itself, None, &order).unwrap();
        assert_eq!(why.code, "no_file");
        assert_eq!(why.detail.as_deref(), Some("entity not found"));
    }
}

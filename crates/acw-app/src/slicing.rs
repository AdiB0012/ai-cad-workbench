//! What a part takes to print, as the slicer works it out: time, filament,
//! support and cost (F-510; architecture, "Print time and cost").
//!
//! The app runs the user's slicer without a window on the file of each part
//! that prints, once the part's checks are done, and reads the numbers from
//! the G-code. The slicer is a program of its own (NF-25), it gets a folder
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
use std::time::{Duration, Instant};

use acw_checks::{Check, Kept, Status};
use acw_print::Target;
use acw_print::open::Installed;
use acw_print::slice::{Job, PART, Profile, Sliced, Unsuited};
use acw_print::slicer::Places;
use acw_tools::geometry::ToSlice;
use serde::Serialize;

use crate::checks::{ChecksState, Of, PartChecksView};
use crate::settings::PrintingSettings;

/// How long a slicer may take for a part. A plate full of supports takes a
/// slow computer some minutes.
pub const LIMIT: Duration = Duration::from_secs(300);

/// How long the model has been left alone before a slicer starts, so that a
/// slider that is dragged does not start one at each step.
pub const QUIET: Duration = Duration::from_secs(1);

/// How often a running slicer is looked at.
const LOOK: Duration = Duration::from_millis(25);

/// How many parts' results are kept.
const ROOM: usize = 256;

/// The slicing slice.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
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

/// The numbers for a part, and what they were worked out with.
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
    /// `failed` and `too_slow`.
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
        };
        Self::new(code, Some(slicer), detail)
    }
}

/// A result as it is kept.
#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    pub sliced: Sliced,
    pub profile: Profile,
}

/// A part that is to be sliced.
#[derive(Debug, Clone, PartialEq)]
pub struct Order {
    pub part: String,
    /// Names the result: the file, the target and whether it gets support.
    pub key: String,
    /// The part's 3MF in the project's cache.
    pub file: PathBuf,
    pub target: Target,
    pub supports: bool,
}

/// A part of the model or of a waiting change, as far as its slicing goes.
#[derive(Debug, Clone, PartialEq)]
struct Wanted {
    of: Of,
    supports: bool,
    key: String,
    part: String,
    to_slice: ToSlice,
}

/// What the workbench knows of the slicing.
#[derive(Debug, Default)]
pub struct Slicing {
    /// The slicers that are there, the one to try first at the front. The
    /// results are theirs.
    by: Vec<Installed>,
    kept: Kept<NotSliced, Done>,
    /// The parts that can be sliced now, the one to slice first at the
    /// front.
    wanted: Vec<Wanted>,
    /// What the window shows of the model, and of a waiting change.
    model: Vec<PartSlicing>,
    ghost: Vec<PartSlicing>,
}

impl Slicing {
    /// Forgets what the parts are, as their project closes. The results
    /// stay: they are kept by what a part is.
    pub fn clear(&mut self) {
        self.wanted.clear();
        self.model.clear();
        self.ghost.clear();
    }

    /// The slicers to slice with from now on. What others said does not
    /// count for them.
    pub fn use_slicers(&mut self, by: Vec<Installed>) {
        if self.by != by {
            self.by = by;
            self.kept = Kept::default();
        }
    }

    /// Whether there is anything to slice with.
    pub fn has_slicer(&self) -> bool {
        !self.by.is_empty()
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
            ChecksState::Checking => return Some(view),
            ChecksState::Unchecked => return None,
            ChecksState::Checked if checked.error.is_some() => return None,
            ChecksState::Checked => {}
        }
        let to_slice = to_slice(&checked.part)?;
        if !to_slice.fits {
            view.not_sliced = Some(NotSliced::new("too_big", None, None));
            return Some(view);
        }
        if let Some(Err(err)) = &to_slice.file {
            view.not_sliced = Some(NotSliced::new("no_file", None, Some(err.message.clone())));
            return Some(view);
        }
        // The target is part of the key with every value, since an update of
        // a target keeps its name.
        let target = serde_json::to_string(&to_slice.target).unwrap_or_default();
        let key = format!("{} {} {target}", to_slice.key, view.supports);
        match self.kept.get(&key) {
            Some(Ok(done)) => {
                view.sliced = Some(SlicedView {
                    cost: printing.cost(&to_slice.target.material.id, done.sliced.grams),
                    sliced: done.sliced,
                    profile: done.profile,
                });
            }
            Some(Err(why)) => view.not_sliced = Some(why),
            // A part a waiting change leaves alone is there already.
            None if self.wanted.iter().any(|w| w.key == key) => {}
            None => self.wanted.push(Wanted {
                of,
                supports: view.supports,
                key,
                part: checked.part.clone(),
                to_slice,
            }),
        }
        Some(view)
    }

    /// Puts what the user looks at first: the parts of a waiting change,
    /// then the same parts as they are, then the `selected` ones.
    pub fn sort(&mut self, selected: &[String]) {
        let ghost: Vec<String> = self.ghost.iter().map(|p| p.part.clone()).collect();
        self.wanted.sort_by_key(|w| {
            if w.of == Of::Staged {
                0
            } else if ghost.contains(&w.part) {
                1
            } else if selected.contains(&w.part) {
                2
            } else {
                3
            }
        });
    }

    /// What the window shows of the parts of `of`.
    pub fn parts(&self, of: Of) -> &[PartSlicing] {
        match of {
            Of::Saved => &self.model,
            Of::Staged => &self.ghost,
        }
    }

    /// The part whose file is to be written next.
    pub fn wants_file(&self) -> Option<(Of, &str)> {
        let next = self.wanted.iter().find(|w| w.to_slice.file.is_none())?;
        Some((next.of, &next.part))
    }

    /// The part to slice next, whose file is in the folder `files`.
    pub fn next(&self, files: &Path) -> Option<Order> {
        self.wanted.iter().find_map(|w| {
            let Some(Ok(file)) = &w.to_slice.file else {
                return None;
            };
            Some(Order {
                part: w.part.clone(),
                key: w.key.clone(),
                file: files.join(file),
                target: w.to_slice.target.clone(),
                supports: w.supports,
            })
        })
    }

    /// Whether a part's file is there and nobody sliced it yet.
    pub fn is_ready(&self) -> bool {
        self.wanted
            .iter()
            .any(|w| matches!(w.to_slice.file, Some(Ok(_))))
    }

    /// Whether `order` is still to be sliced.
    pub fn wants(&self, order: &Order) -> bool {
        self.wanted.iter().any(|w| w.key == order.key)
    }

    /// Keeps what came of `order`.
    pub fn done(&mut self, order: &Order, outcome: Result<Done, NotSliced>) {
        self.kept.put(order.key.clone(), outcome, ROOM);
    }

    /// Lets go of what the slicers said, so that every part is sliced again:
    /// the user may have changed the slicer's own settings.
    pub fn again(&mut self) {
        self.kept = Kept::default();
    }
}

/// Whether the part prints only with support: a check found a place that
/// hangs over, whether or not the user accepted it. The window's own list is
/// `SUPPORT` in `ui/src/lib/analyze.ts`.
fn needs_support(checked: &PartChecksView) -> bool {
    checked.results.iter().any(|result| {
        let hangs = result.check.needs_support()
            || matches!(result.check, Check::Island | Check::TrappedVolume);
        hangs && matches!(result.status, Status::Warn | Status::Fail)
    })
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
    pub limit: Duration,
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
        match Job::new(slicer, &workshop.places, &order.target, order.supports) {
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
    let folder = Folder(workshop.cache.join(format!("slice-{}", std::process::id())));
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
    match job.read(&folder.0) {
        Ok(sliced) => Some(Ok(Done {
            sliced,
            profile: job.profile.clone(),
        })),
        Err(detail) => refused("failed", detail),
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
